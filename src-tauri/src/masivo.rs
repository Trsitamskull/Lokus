use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use chrono::{Datelike, Local, NaiveDate};
use quick_xml::events::Event;
use quick_xml::Reader;
use regex::Regex;
use serde::{Deserialize, Serialize};
use tauri::Emitter;
use tokio::sync::Semaphore;

use crate::ai::{
    extraer_datos_audiencia_con_contexto_y_fuente, preparar_contexto_extraccion_defensor,
    preorganizar_bloque_masivo_con_llm_con_settings, segmentar_texto_masivo_con_llm_con_settings,
    AiAudienciaOutput, AudienciaPreorganizada, ContextoExtraccionDefensor,
};
use crate::aprendizaje::{
    cargar_ejemplos_no_audiencia, coincide_con_ejemplo_no_audiencia,
    registrar_confirmacion_duplicado, registrar_confirmacion_duplicado_en,
    registrar_descarte_falta_info, registrar_descarte_falta_info_en,
    registrar_descarte_no_audiencia, registrar_descarte_no_audiencia_en,
    registrar_resultado_con_rl_en, registrar_resultado_ia_rl, ruta_memoria, EjemploNoAudiencia,
    PrediccionLocalResumen,
};
use crate::config::{estado_desde_settings, AppSettings};
use crate::excel::{
    actualizar_audiencia_por_huella, actualizar_audiencia_por_huella_en_con_anterior,
    calcular_huella_audiencia, eliminar_registro_por_huella,
    eliminar_registro_por_huella_en_con_anterior, escribir_planilla_fusionada_en,
    guardar_nueva_audiencia, leer_archivo_completo, leer_archivo_en, obtener_capacidad_planilla,
    obtener_capacidad_planilla_en, ruta_archivo, CapacidadPlanilla,
};
use crate::models::{
    buscar_posible_duplicado, equiv_cui, extraer_numeros_radicado, normalizar_texto_sin_tildes,
    validar_audiencia, validar_fecha_hora_opcional, AudienciaInput, DuplicadoDetectado,
    RegistroAudiencia, TotalesExcel,
};

const MAX_CONCURRENCIA_MASIVO: usize = 4;
const ARCHIVO_LOTE_ACTIVO: &str = "lote_masivo_activo.json";
static MASIVO_SEQ: AtomicU64 = AtomicU64::new(1);
static BLOQUEO_LOTE: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CasoMasivo {
    pub id: String,
    pub indice: usize,
    pub texto_original: String,
    #[serde(default)]
    pub fuente_documento: Option<String>,
    #[serde(default)]
    pub fecha_orden: Option<String>,
    /// `"pendiente" | "procesando" | "por_revisar" | "falta_info" | "enviado" | "descartado" | "descartado_duplicado" | "descartado_no_audiencia" | "error"`
    pub estado: String,
    pub prediccion: Option<AudienciaInput>,
    pub prediccion_original: Option<AudienciaInput>,
    pub aprendizaje_registrado: bool,
    pub raw_llm: Option<AudienciaInput>,
    pub reglas_inyectadas: Vec<String>,
    pub heuristicas_aplicadas: Vec<String>,
    pub prediccion_local: Option<PrediccionLocalResumen>,
    pub confianza_porcentaje: u8,
    pub confianza_por_campo: BTreeMap<String, f64>,
    pub campos_dudosos: Vec<String>,
    pub prob_subible: f64,
    pub posible_falta_info: bool,
    pub pregunta_falta_info: String,
    pub posible_duplicado: Option<DuplicadoDetectado>,
    pub comentario_usuario: String,
    pub editado_manualmente: bool,
    pub huella_excel: Option<String>,
    pub archivo_destino: String,
    pub error_msg: Option<String>,
    pub procesado_en: String,
    pub verificado_100: bool,
    pub banda_confianza: String,
    pub razones_incertidumbre: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LoteMasivo {
    pub id: String,
    pub creado: String,
    pub archivo_destino: String,
    pub defensor: String,
    pub fuente_nombre: String,
    pub total_casos: usize,
    pub procesados: usize,
    pub ediciones_desde_ultima_reevaluacion: usize,
    pub casos: Vec<CasoMasivo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProgresoMasivoEvento {
    pub lote_id: String,
    pub procesados: usize,
    pub total: usize,
    pub por_revisar: usize,
    pub falta_info: usize,
    pub errores: usize,
    pub terminado: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProgresoPreparacionMasivoEvento {
    pub fase: String,
    pub mensaje: String,
    pub bloque_actual: usize,
    pub total_bloques: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchivoMasivoInput {
    pub nombre: String,
    pub contenido_b64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResultadoEnvioMasivo {
    pub lote: LoteMasivo,
    pub totales: TotalesExcel,
    pub capacidad: CapacidadPlanilla,
}

fn nuevo_id(prefijo: &str) -> String {
    let ts = Local::now().format("%Y%m%d%H%M%S").to_string();
    let seq = MASIVO_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{}-{}-{}", prefijo, ts, seq)
}

fn ruta_lote_activo() -> PathBuf {
    let base_dir = ruta_memoria()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    base_dir.join(ARCHIVO_LOTE_ACTIVO)
}

fn cargar_lote_en(ruta: &Path) -> Option<LoteMasivo> {
    if !ruta.exists() {
        return None;
    }
    let contenido = fs::read_to_string(ruta).ok()?;
    serde_json::from_str::<LoteMasivo>(&contenido).ok()
}

fn guardar_lote_en(ruta: &Path, lote: &LoteMasivo) -> Result<(), String> {
    if let Some(parent) = ruta.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("No se pudo crear carpeta de lotes: {}", e))?;
    }
    let tmp = ruta.with_extension("json.tmp");
    let json = serde_json::to_string_pretty(lote)
        .map_err(|e| format!("Error serializando lote masivo: {}", e))?;
    fs::write(&tmp, json).map_err(|e| format!("Error escribiendo temporal de lote: {}", e))?;
    fs::rename(&tmp, ruta).map_err(|e| format!("Error guardando lote masivo: {}", e))?;
    Ok(())
}

pub fn obtener_lote_masivo_activo() -> Option<LoteMasivo> {
    let _guard = BLOQUEO_LOTE.lock().unwrap_or_else(|e| e.into_inner());
    cargar_lote_en(&ruta_lote_activo())
}

pub fn limpiar_lote_masivo() -> Result<(), String> {
    let _guard = BLOQUEO_LOTE.lock().unwrap_or_else(|e| e.into_inner());
    let ruta = ruta_lote_activo();
    if ruta.exists() {
        fs::remove_file(&ruta).map_err(|e| format!("No se pudo limpiar el lote activo: {}", e))?;
    }
    Ok(())
}

fn decodificar_b64_limpio(contenido_b64: &str) -> Result<Vec<u8>, String> {
    let limpio = contenido_b64.trim();
    let payload = if let Some(pos) = limpio.find("base64,") {
        &limpio[pos + "base64,".len()..]
    } else {
        limpio
    };
    let sin_espacios: String = payload.chars().filter(|c| !c.is_whitespace()).collect();
    BASE64
        .decode(sin_espacios)
        .map_err(|e| format!("No se pudo decodificar el archivo en base64: {}", e))
}

pub fn extraer_texto_desde_docx_bytes(bytes: &[u8]) -> Result<String, String> {
    let reader = Cursor::new(bytes);
    let mut zip = zip::ZipArchive::new(reader)
        .map_err(|e| format!("El archivo .docx no es un documento válido: {}", e))?;
    let mut doc_file = zip
        .by_name("word/document.xml")
        .map_err(|_| "El documento Word (.docx) no contiene word/document.xml.".to_string())?;
    let mut xml_str = String::new();
    doc_file
        .read_to_string(&mut xml_str)
        .map_err(|e| format!("No se pudo leer el contenido XML del Word: {}", e))?;

    let mut xml = Reader::from_str(&xml_str);
    xml.config_mut().trim_text(false);
    let mut buf = Vec::new();
    let mut salida = String::new();
    let mut en_texto = false;
    let mut tabla_depth = 0usize;
    let mut en_celda = false;
    let mut celda_idx_en_fila = 0usize;
    let mut parrafo_idx_en_celda = 0usize;
    let mut fila_tiene_texto = false;

    loop {
        match xml.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let local = e.local_name();
                match local.as_ref() {
                    b"tbl" => {
                        if !salida.is_empty() && !salida.ends_with('\n') {
                            salida.push('\n');
                        }
                        tabla_depth += 1;
                    }
                    b"tr" if tabla_depth > 0 => {
                        celda_idx_en_fila = 0;
                        fila_tiene_texto = false;
                    }
                    b"tc" if tabla_depth > 0 => {
                        en_celda = true;
                        parrafo_idx_en_celda = 0;
                        if celda_idx_en_fila > 0 {
                            salida.push_str(" | ");
                        }
                        celda_idx_en_fila += 1;
                    }
                    b"p" => {
                        if en_celda {
                            if parrafo_idx_en_celda > 0 && !salida.ends_with([' ', '|']) {
                                salida.push(' ');
                            }
                            parrafo_idx_en_celda += 1;
                        }
                    }
                    b"t" => en_texto = true,
                    b"br" | b"cr" => {
                        if en_celda {
                            if !salida.ends_with([' ', '|']) {
                                salida.push(' ');
                            }
                        } else {
                            salida.push('\n');
                        }
                    }
                    b"tab" => {
                        if !salida.ends_with(' ') {
                            salida.push(' ');
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => {
                let local = e.local_name();
                match local.as_ref() {
                    b"br" | b"cr" => {
                        if en_celda {
                            if !salida.ends_with([' ', '|']) {
                                salida.push(' ');
                            }
                        } else {
                            salida.push('\n');
                        }
                    }
                    b"tab" => {
                        if !salida.ends_with(' ') {
                            salida.push(' ');
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::End(e)) => {
                let local = e.local_name();
                match local.as_ref() {
                    b"t" => en_texto = false,
                    b"tc" if tabla_depth > 0 => {
                        en_celda = false;
                    }
                    b"tr" if tabla_depth > 0 => {
                        if fila_tiene_texto && !salida.ends_with('\n') {
                            salida.push('\n');
                        } else if !fila_tiene_texto {
                            // Limpiar separadores vacíos acumulados de una fila sin contenido
                            while salida.ends_with([' ', '|']) {
                                salida.pop();
                            }
                        }
                    }
                    b"tbl" => {
                        tabla_depth = tabla_depth.saturating_sub(1);
                        if !salida.is_empty() && !salida.ends_with('\n') {
                            salida.push('\n');
                        }
                    }
                    b"p" if !en_celda => {
                        if !salida.is_empty() && !salida.ends_with("\n\n") {
                            salida.push('\n');
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(e)) => {
                if en_texto {
                    let txt = e
                        .unescape()
                        .map_err(|err| format!("Error leyendo texto del Word: {}", err))?;
                    if !txt.trim().is_empty() {
                        fila_tiene_texto = true;
                    }
                    salida.push_str(&txt);
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(format!("Error interpretando XML del documento Word: {}", e));
            }
            _ => {}
        }
        buf.clear();
    }

    Ok(salida.trim().to_string())
}

fn decodificar_texto_bytes(bytes: &[u8]) -> String {
    match String::from_utf8(bytes.to_vec()) {
        Ok(s) => s,
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    }
}

fn limpiar_texto_pdf(crudo: &str) -> String {
    let normalizado = crudo
        .replace('\u{000c}', "\n\n")
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let mut lineas = Vec::new();
    let mut saltos_seguidos = 0usize;
    for linea in normalizado.lines() {
        let limpia: String = linea
            .chars()
            .filter(|&c| c == '\t' || !c.is_control())
            .collect();
        let trim_end = limpia.trim_end();
        if trim_end.trim().is_empty() {
            saltos_seguidos += 1;
            if saltos_seguidos <= 1 && !lineas.is_empty() {
                lineas.push(String::new());
            }
        } else {
            saltos_seguidos = 0;
            lineas.push(trim_end.to_string());
        }
    }
    lineas.join("\n").trim().to_string()
}

pub fn extraer_texto_desde_pdf_bytes(bytes: &[u8]) -> Result<String, String> {
    let resultado = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        pdf_extract::extract_text_from_mem(bytes)
    }));
    let texto_crudo = match resultado {
        Ok(Ok(txt)) => txt,
        Ok(Err(err)) => {
            return Err(format!("No se pudo leer el archivo PDF: {}", err));
        }
        Err(_) => {
            return Err("No se pudo interpretar la estructura interna del PDF.".to_string());
        }
    };
    let limpio = limpiar_texto_pdf(&texto_crudo);
    let alnum = limpio.chars().filter(|c| c.is_alphanumeric()).count();
    if alnum < 15 {
        return Err(
            "El PDF no contiene texto seleccionable (puede estar escaneado como imagen). Copia el texto o usa un PDF con texto."
                .to_string(),
        );
    }
    Ok(limpio)
}

pub fn extraer_texto_fuente(
    texto_directo: Option<&str>,
    archivo_nombre: Option<&str>,
    archivo_b64: Option<&str>,
) -> Result<(String, String), String> {
    if let Some(txt) = texto_directo {
        let t = txt.trim();
        if !t.is_empty() && archivo_b64.is_none_or(|b| b.trim().is_empty()) {
            return Ok((t.to_string(), "Texto pegado".to_string()));
        }
    }
    let nombre = archivo_nombre
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("archivo.txt");
    let b64 = archivo_b64
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            "Pega el texto de las audiencias o adjunta un archivo (.pdf, .docx, .txt o .csv)."
                .to_string()
        })?;
    let bytes = decodificar_b64_limpio(b64)?;
    if bytes.is_empty() {
        return Err("El archivo adjunto está vacío.".to_string());
    }
    let lower = nombre.to_lowercase();
    let texto = if lower.ends_with(".pdf") {
        extraer_texto_desde_pdf_bytes(&bytes)?
    } else if lower.ends_with(".docx") {
        extraer_texto_desde_docx_bytes(&bytes)?
    } else if lower.ends_with(".txt") || lower.ends_with(".csv") {
        decodificar_texto_bytes(&bytes)
    } else if lower.ends_with(".doc") {
        return Err(
            "El formato antiguo .doc no es compatible. Guárdalo en Word como .docx o copia el texto aquí."
                .to_string(),
        );
    } else {
        decodificar_texto_bytes(&bytes)
    };
    let limpio = texto.trim().to_string();
    if limpio.is_empty() {
        return Err("No se encontró texto legible en el documento.".to_string());
    }
    Ok((limpio, nombre.to_string()))
}

fn limpiar_celda_markdown_tabla(celda: &str) -> String {
    let sin_md = celda
        .replace("**", " ")
        .replace("__", " ")
        .replace('•', " · ");
    sin_md.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn es_fila_separadora_pipes(celdas: &[String]) -> bool {
    !celdas.is_empty()
        && celdas.iter().all(|c| {
            let t = c.trim();
            t.is_empty() || t.chars().all(|ch| ch == '-' || ch == ':' || ch == '=')
        })
}

fn es_encabezado_tabla_judicial(celdas: &[String]) -> bool {
    if celdas.is_empty()
        || celdas.iter().any(|c| c.chars().count() > 45)
        || celdas
            .iter()
            .any(|c| c.chars().filter(|ch| ch.is_ascii_digit()).count() >= 4)
    {
        return false;
    }
    let joined = normalizar_texto_sin_tildes(&celdas.join(" | ")).to_lowercase();
    if joined.chars().count() > 180 {
        return false;
    }
    let pistas = [
        "audiencia",
        "fecha",
        "hora",
        "procesado",
        "radicado",
        "delito",
        "juzgado",
        "despacho",
        "realizo",
        "realizada",
        "observacion",
    ];
    let matches = pistas.iter().filter(|p| joined.contains(*p)).count();
    matches >= 2
}

fn es_linea_tabla_pipes(linea: &str) -> bool {
    let l = linea.trim();
    l.contains('|') && l.chars().filter(|&c| c == '|').count() >= 2
}

fn segmentar_tabla_pipes_bloque(texto: &str, permitir_unico_con_encabezado: bool) -> Vec<String> {
    let mut filas: Vec<Vec<String>> = Vec::new();
    for linea in texto.lines() {
        let l = linea.trim();
        if !es_linea_tabla_pipes(l) {
            continue;
        }
        let trimmed = l.trim_start_matches('|').trim_end_matches('|');
        let celdas: Vec<String> = trimmed
            .split('|')
            .map(limpiar_celda_markdown_tabla)
            .collect();
        if es_fila_separadora_pipes(&celdas) || celdas.iter().all(|c| c.is_empty()) {
            continue;
        }
        filas.push(celdas);
    }
    if filas.len() < 2 {
        return Vec::new();
    }

    let (mut encabezados, inicio) = if es_encabezado_tabla_judicial(&filas[0]) {
        (Some(filas[0].clone()), 1usize)
    } else {
        (None, 0usize)
    };

    let mut casos = Vec::new();
    for row in &filas[inicio..] {
        if es_encabezado_tabla_judicial(row) {
            encabezados = Some(row.clone());
            continue;
        }
        let mut partes = Vec::new();
        for (col_idx, val) in row.iter().enumerate() {
            if val.is_empty() {
                continue;
            }
            if let Some(ref hdrs) = encabezados {
                if let Some(h) = hdrs.get(col_idx).filter(|s| !s.is_empty()) {
                    partes.push(format!("{}: {}", h, val));
                    continue;
                }
            }
            partes.push(val.clone());
        }
        let unido = partes.join(" | ");
        if unido.chars().count() >= 18 {
            casos.push(unido);
        }
    }
    if casos.len() >= 2 || (permitir_unico_con_encabezado && encabezados.is_some() && !casos.is_empty()) {
        casos
    } else {
        Vec::new()
    }
}

fn segmentar_tabla_pipes(texto: &str) -> Vec<String> {
    segmentar_tabla_pipes_bloque(texto, false)
}

fn segmentar_mixto_tablas_y_narrativa(texto: &str) -> Vec<String> {
    let mut bloques: Vec<(bool, Vec<&str>)> = Vec::new();
    for linea in texto.lines() {
        let es_pipe = es_linea_tabla_pipes(linea);
        if es_pipe {
            if let Some((true, ref mut ls)) = bloques.last_mut() {
                ls.push(linea);
            } else {
                bloques.push((true, vec![linea]));
            }
        } else if linea.trim().is_empty() {
            // Mantener líneas vacías dentro del bloque narrativo (separadores de párrafos),
            // pero no romper una tabla si hay una línea en blanco accidental en medio? No, en Markdown
            // una línea vacía separa tablas consecutivas con encabezados distintos.
            if let Some((false, ref mut ls)) = bloques.last_mut() {
                ls.push(linea);
            } else {
                bloques.push((false, vec![linea]));
            }
        } else if let Some((false, ref mut ls)) = bloques.last_mut() {
            ls.push(linea);
        } else {
            bloques.push((false, vec![linea]));
        }
    }

    if !bloques.iter().any(|(es_t, _)| *es_t) {
        return Vec::new();
    }

    let mut hubo_tabla_valida = false;
    let mut salida = Vec::new();
    for (es_tabla, lineas) in bloques {
        let trozo = lineas.join("\n");
        let trimmed = trozo.trim();
        if trimmed.is_empty() {
            continue;
        }
        if es_tabla {
            let casos_tbl = segmentar_tabla_pipes_bloque(trimmed, true);
            if !casos_tbl.is_empty() {
                hubo_tabla_valida = true;
                salida.extend(casos_tbl);
            }
        } else {
            let lineas_limpias: Vec<&str> = trimmed
                .lines()
                .filter(|l| !es_encabezado_documento_puro(l))
                .collect();
            let limpio = lineas_limpias.join("\n");
            let limpio_t = limpio.trim();
            if limpio_t.chars().count() < 18 {
                continue;
            }
            let segs = segmentar_sin_tablas(limpio_t);
            for s in segs {
                let st = s.trim();
                if st.chars().count() >= 18
                    && !es_encabezado_documento_puro(st)
                    && (parece_parrafo_caso_judicial(st) || st.chars().count() >= 28)
                {
                    salida.push(st.to_string());
                }
            }
        }
    }

    if hubo_tabla_valida {
        salida
    } else {
        Vec::new()
    }
}

fn normalizar_cortes_inline_telegraficos(texto: &str) -> String {
    let mut s = texto.to_string();
    // Separar notas editoriales inline ("... 2027. Los turnu URI no van. NOVIEMBRE 10.- ...")
    if let Ok(re_nota_uri) = Regex::new(
        r"(?i)([.!?])[ \t]+(los\s+turn[ou]s?\s+u\.?r\.?i\.?\s+no\s+van\.?)[ \t]*",
    ) {
        s = re_nota_uri.replace_all(&s, "$1\n\n$2\n\n").into_owned();
    }
    // Separar inicios telegráficos con fecha compacta pegados tras puntuación de fin de oración
    if let Ok(re_fecha_inline) = Regex::new(
        r"(?i)([.!?])[ \t]+((?:enero|feber(?:er)?o|febrero|m\s*arzo|abril|mayo|junio|julio|agosto|sept\s*iembre|setiembre|oct\s*ubre|nov\s*iembre|dic\s*iembre)\s+\d{1,2}\s*\.-)",
    ) {
        s = re_fecha_inline.replace_all(&s, "$1\n\n$2").into_owned();
    }
    s
}

fn es_nota_exclusion_turnos_uri(texto: &str) -> bool {
    let norm = normalizar_texto_sin_tildes(texto)
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    Regex::new(r"\blos\s+turn[ou]s?\s+u\s*r\s*i\s+no\s+(?:van|se\s+incluyen|cuentan)\b")
        .ok()
        .is_some_and(|re| re.is_match(&norm))
}

fn es_encabezado_turno_uri_seccion(texto: &str) -> Option<String> {
    let nucleo = quitar_prefijo_contexto(texto).trim();
    let re = Regex::new(
        r"(?i)^((?:enero|feber(?:er)?o|febrero|m\s*arzo|abril|mayo|junio|julio|agosto|sept\s*iembre|setiembre|oct\s*ubre|nov\s*iembre|dic\s*iembre)\s+\d{1,2})?\s*\.?-?\s*turno\s+u\.?r\.?i\.?\s*\.?$",
    )
    .ok()?;
    let caps = re.captures(nucleo)?;
    Some(
        caps.get(1)
            .map(|m| m.as_str().trim().to_string())
            .unwrap_or_default(),
    )
}

fn es_marcador_actividad_no_audiencia(texto: &str) -> bool {
    let nucleo = quitar_prefijo_contexto(texto).trim();
    if nucleo.is_empty() {
        return false;
    }
    let norm = normalizar_texto_sin_tildes(nucleo)
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if Regex::new(r"^barra\s+academica$")
        .ok()
        .is_some_and(|re| re.is_match(&norm))
    {
        return true;
    }
    if es_encabezado_turno_uri_seccion(nucleo).is_some() {
        return true;
    }
    if Regex::new(r"^los\s+turn[ou]s?\s+u\s*r\s*i\s+no\s+(?:van|se\s+incluyen|cuentan)$")
        .ok()
        .is_some_and(|re| re.is_match(&norm))
    {
        return true;
    }
    if Regex::new(r"^reportaron\s+(?:\d+|dos|tres|cuatro|una|varias)\s+capturas\b")
        .ok()
        .is_some_and(|re| re.is_match(&norm))
        && !texto_tiene_senales_audiencia_real(nucleo)
    {
        return true;
    }
    false
}

fn es_fila_listado_sin_actuacion(texto: &str) -> bool {
    let nucleo = quitar_prefijo_contexto(texto).trim();
    if nucleo.is_empty() {
        return false;
    }
    if es_linea_tabla_pipes(nucleo) || nucleo.contains('|') {
        let partes: Vec<&str> = nucleo.split('|').map(str::trim).collect();
        if partes.len() >= 2 {
            let resto = partes[1..].join(" ").trim().to_string();
            let resto_sin_cc = resto
                .trim_matches(|c: char| matches!(c, ' ' | '\t' | '.' | ',' | '-' | ';'))
                .to_string();
            if resto_sin_cc.is_empty() {
                return true;
            }
        }
    }
    let norm = normalizar_texto_sin_tildes(nucleo)
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let tiene_evento_audiencia = clasificar_realizacion_texto(nucleo, &norm).is_some()
        || [
            "audiencia",
            "juicio",
            "preparatoria",
            "acusacion",
            "imputacion",
            "concentrada",
            "preclusion",
            "legalizacion",
            "sentencia",
            "fallo",
            "preacuerdo",
            "reprogram",
            "fracas",
            "suspend",
            "aplaz",
            "se realizo",
            "no se realizo",
        ]
        .iter()
        .any(|kw| norm.contains(kw));
    if !tiene_evento_audiencia {
        if [
            "revisada la plataforma del inpec",
            "revisado el expediente observamos que este usuario ya tiene asignado",
            "me entrego el expediente electronico",
        ]
        .iter()
        .any(|kw| norm.contains(kw))
        {
            return true;
        }
        // Fila de listado reducida sin columnas de actuación: "[N.] Nombre Apellido. [C.C.] [cédula] [CUI]."
        let re_solo_persona_cui = Regex::new(
            r"(?i)^(?:\d{1,3}\.\s+)?[a-zñáéíóúü\s\.]{6,90}(?:c\.?\s*c\.?\s*)?(?:[\d\.]{5,14}\s+)?(?:cui\s*[:.]?\s*)?\d{18,23}\.?$",
        )
        .ok();
        if re_solo_persona_cui.is_some_and(|re| re.is_match(nucleo)) {
            return true;
        }
    }
    false
}

fn es_encabezado_documento_puro(s: &str) -> bool {
    let t = s.trim();
    if es_encabezado_turno_uri_seccion(t).is_some() {
        return false;
    }
    if t.is_empty() || t.chars().count() >= 180 {
        return true && t.is_empty();
    }
    let norm = normalizar_texto_sin_tildes(t).to_lowercase();
    let prefijos_doc = [
        "lo que le mandan en texto",
        "relacion de actuaciones",
        "relacion de actividades",
        "relacion de audiencias",
        "avance en la ejecucion del contrato",
        "actividades desarrolladas",
        "defensoria del pueblo",
    ];
    if prefijos_doc.iter().any(|p| norm.contains(p)) && !norm.contains("radicado") && !norm.contains("juzgado") {
        return true;
    }
    // Títulos cortos sin números ni palabras judiciales clave (ej. "JOSE TÁMARA")
    if t.chars().count() < 55
        && !t.chars().any(|c| c.is_ascii_digit())
        && !norm.contains("audiencia")
        && !norm.contains("juzgado")
        && !norm.contains("fiscal")
        && !norm.contains("fracas")
    {
        return true;
    }
    false
}

fn segmentar_whatsapp(texto: &str) -> Vec<String> {
    let re_wa = Regex::new(
        r"(?im)^\s*\[\d{1,2}:\d{2}\s*(?:AM|PM|a\.?\s*m\.?|p\.?\s*m\.?)?,\s*\d{1,2}/\d{1,2}/\d{2,4}\][^:\n]{1,45}:\s*",
    )
    .expect("re_wa");
    let inicios: Vec<(usize, usize)> = re_wa
        .find_iter(texto)
        .map(|m| (m.start(), m.end()))
        .collect();
    if inicios.is_empty() {
        return Vec::new();
    }

    let re_blank = Regex::new(r"\n\s*\n+").expect("re_blank_wa");
    let mut salida = Vec::new();
    for i in 0..inicios.len() {
        let (_, msg_ini) = inicios[i];
        let msg_fin = if i + 1 < inicios.len() {
            inicios[i + 1].0
        } else {
            texto.len()
        };
        if msg_ini >= msg_fin {
            continue;
        }
        let cuerpo = texto[msg_ini..msg_fin].trim();
        for trozo in re_blank.split(cuerpo) {
            let t = trozo.trim();
            if t.chars().count() >= 18 && !es_encabezado_documento_puro(t) {
                let sub = segmentar_por_encabezados_o_radicados(t);
                if sub.len() >= 2 {
                    salida.extend(sub);
                } else {
                    salida.push(t.to_string());
                }
            }
        }
    }
    salida
}

fn segmentar_por_fecha_encabezado(texto: &str) -> Vec<String> {
    let re_fecha_inicio = Regex::new(
        r"^\s*\d{1,2}\s*[-/]\s*\d{1,2}\s*[-/]\s*(?:\d{2}\s*-\s*)?\d{2,4}(?:\s|$|\.|,|-|:)",
    )
    .expect("re_fecha_inicio");
    let lineas: Vec<&str> = texto.lines().collect();
    let idx_fechas: Vec<usize> = lineas
        .iter()
        .enumerate()
        .filter(|(_, l)| {
            let t = l.trim();
            re_fecha_inicio.is_match(t)
                && (t.chars().count() >= 25
                    || t.to_lowercase().contains("hora")
                    || t.to_lowercase().contains("rad")
                    || t.to_lowercase().contains("aud")
                    || t.to_lowercase().contains("juzgado"))
        })
        .map(|(i, _)| i)
        .collect();
    if idx_fechas.len() < 3 {
        return Vec::new();
    }

    let mut out = Vec::new();
    for pos in 0..idx_fechas.len() {
        let ini = idx_fechas[pos];
        let fin = if pos + 1 < idx_fechas.len() {
            idx_fechas[pos + 1]
        } else {
            lineas.len()
        };
        let unido = lineas[ini..fin]
            .iter()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty() && !es_encabezado_documento_puro(l))
            .collect::<Vec<_>>()
            .join("\n");
        if unido.chars().count() >= 18 {
            out.push(unido);
        }
    }
    if out.len() >= 2 {
        out
    } else {
        Vec::new()
    }
}

fn parece_parrafo_caso_judicial(linea: &str) -> bool {
    let t = linea.trim();
    if t.chars().count() < 16 || es_encabezado_documento_puro(t) || es_marcador_actividad_no_audiencia(t) {
        return false;
    }
    let norm = normalizar_texto_sin_tildes(t).to_lowercase();
    norm.contains("audiencia")
        || norm.contains("acompanamiento")
        || norm.contains("radicado")
        || norm
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| matches!(w, "cui" | "nunc" | "ptoria" | "ptroria" | "pretoria" | "juicico" | "concentrada" | "atendi" | "alegatos"))
        || norm.contains("juzgado")
        || norm.contains("tribunal")
        || norm.contains("legalizacion")
        || norm.contains("imputacion")
        || norm.contains("acusacion")
        || norm.contains("juicio oral")
        || norm.contains("inicia juicio")
        || norm.contains("continua juicio")
        || norm.contains("continuya juicio")
        || norm.contains("continuacion juicio")
        || norm.contains("lectura fallo")
        || norm.contains("preparatoria")
        || norm.contains("el dia ")
        || norm.contains("fracas")
        || norm.contains("realizo")
        || norm.contains("procesado:")
        || clasificar_realizacion_texto(t, &norm).is_some()
        || Regex::new(r"(?i)^j(?:\d{1,3}|pm)[a-z]{0,8}\d{0,2}\b")
            .ok()
            .is_some_and(|re| re.is_match(t))
        || Regex::new(r"(?i)\b(?:\d{1,3}\s*cto(?:ezado)?|\d{1,3}\s*ezado|t\s+superior|c\s+de\s+g)\b")
            .ok()
            .is_some_and(|re| re.is_match(&norm))
        || Regex::new(r"\b\d{10,23}\b")
            .ok()
            .is_some_and(|re| re.is_match(t))
}

fn es_inicio_caso_previo_adicional(linea: &str) -> bool {
    let t = linea.trim();
    if t.chars().count() < 16 || es_encabezado_documento_puro(t) {
        return false;
    }
    let norm = normalizar_texto_sin_tildes(t).to_lowercase();
    norm.starts_with("audiencia")
        || norm.starts_with("acompanamiento")
        || norm.contains("radicado")
        || norm.contains("procesado:")
        || norm
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| matches!(w, "cui" | "nunc"))
        || Regex::new(r"(?i)^j(?:\d{1,3}|pm)[a-z]{0,8}\b")
            .ok()
            .is_some_and(|re| re.is_match(t))
        || Regex::new(r"\b\d{10,23}\b")
            .ok()
            .is_some_and(|re| re.is_match(t))
}

fn etiqueta_campo_ficha(linea: &str) -> Option<String> {
    let (antes, _) = linea.trim().split_once(':')?;
    let norm = normalizar_texto_sin_tildes(antes).to_lowercase();
    let colapsado = norm.split_whitespace().collect::<Vec<_>>().join(" ");
    if colapsado.is_empty() {
        None
    } else {
        Some(colapsado)
    }
}

fn es_encabezado_fecha_etiquetado(linea: &str) -> bool {
    matches!(etiqueta_campo_ficha(linea).as_deref(), Some("fecha" | "dia"))
}

fn es_campo_ficha_etiquetado(linea: &str) -> bool {
    etiqueta_campo_ficha(linea).is_some_and(|e| {
        matches!(
            e.as_str(),
            "fecha"
                | "dia"
                | "hora"
                | "lugar"
                | "delito"
                | "tipo"
                | "tipo de audiencia"
                | "clase de audiencia"
                | "audiencia"
                | "juzgado"
                | "despacho"
                | "despacho judicial"
                | "realizada"
                | "se realizo"
                | "estado"
                | "motivo"
                | "observacion"
                | "observaciones"
                | "nota"
                | "notas"
                | "resultado"
                | "comentario"
                | "comentarios"
                | "proxima audiencia"
        )
    })
}

fn es_cabecera_sujeto_solo(linea: &str) -> bool {
    let t = linea.trim();
    let Some((_, despues)) = t.split_once(':') else {
        return false;
    };
    if !matches!(
        etiqueta_campo_ficha(t).as_deref(),
        Some("procesado" | "acusado" | "victima")
    ) {
        return false;
    }
    let resto_norm = normalizar_texto_sin_tildes(despues).to_lowercase();
    let tiene_detalle_caso = resto_norm.contains("radicado")
        || resto_norm.contains("cui")
        || resto_norm.contains("nunc")
        || resto_norm.contains("delito")
        || resto_norm.contains("audiencia")
        || resto_norm.contains("juicio")
        || resto_norm.contains("acusacion")
        || resto_norm.contains("imputacion")
        || resto_norm.contains("preparatoria")
        || clasificar_realizacion_texto(despues, &resto_norm).is_some()
        || Regex::new(r"\b\d{10,23}\b")
            .ok()
            .is_some_and(|re| re.is_match(despues));
    !tiene_detalle_caso
}

fn es_cabecera_radicado_ficha(linea: &str) -> bool {
    let t = linea.trim();
    if Regex::new(
        r"(?i)^(?:(?:radicado|rad\.?|cui|nunc)\s*[:#]?\s*)?[0-9][0-9\-\s]{5,32}\.?$",
    )
    .ok()
    .is_some_and(|re| re.is_match(t))
    {
        return true;
    }
    let Some((_, despues)) = t.split_once(':') else {
        return false;
    };
    if !matches!(
        etiqueta_campo_ficha(t).as_deref(),
        Some("radicado" | "rad" | "rad." | "cui" | "nunc")
    ) {
        return false;
    }
    let resto_norm = normalizar_texto_sin_tildes(despues).to_lowercase();
    let tiene_tipo_en_resto = resto_norm.contains("audiencia")
        || resto_norm.contains("acompanamiento")
        || resto_norm.contains("legalizacion")
        || resto_norm.contains("imputacion")
        || resto_norm.contains("acusacion")
        || resto_norm.contains("juicio oral")
        || resto_norm.contains("preparatoria");
    !tiene_tipo_en_resto && clasificar_realizacion_texto(despues, &resto_norm).is_none()
}

fn es_cuerpo_audiencia_completa(linea: &str) -> bool {
    let t = linea.trim();
    if t.chars().count() < 16 || es_encabezado_documento_puro(t) {
        return false;
    }
    let norm = normalizar_texto_sin_tildes(t).to_lowercase();
    let tiene_ancla_proceso = norm.contains("radicado")
        || norm.contains("cui")
        || norm.contains("nunc")
        || norm.contains("juzgado")
        || norm.contains("tribunal")
        || norm.contains("procesado")
        || Regex::new(r"(?i)^j(?:\d{1,3}|pm)[a-z]{0,8}\b")
            .ok()
            .is_some_and(|re| re.is_match(t))
        || Regex::new(r"\b\d{10,23}\b")
            .ok()
            .is_some_and(|re| re.is_match(t));
    let tiene_audiencia = norm.contains("audiencia")
        || norm.contains("acompanamiento")
        || norm.contains("legalizacion")
        || norm.contains("imputacion")
        || norm.contains("acusacion")
        || norm.contains("juicio")
        || norm.contains("preparatoria")
        || norm.contains("preacuerdo")
        || norm.contains("principio de oportunidad");
    let tiene_resultado = clasificar_realizacion_texto(t, &norm).is_some();
    (tiene_ancla_proceso
        && (tiene_audiencia
            || norm.contains("el dia ")
            || norm.contains("delito")
            || tiene_resultado))
        || (tiene_audiencia && tiene_resultado)
}

fn es_parrafo_independiente_para_segmentar(linea: &str) -> bool {
    let t = linea.trim();
    !es_campo_ficha_etiquetado(t)
        && !es_cabecera_sujeto_solo(t)
        && !es_cabecera_radicado_ficha(t)
        && es_cuerpo_audiencia_completa(t)
}

fn es_linea_inicio_caso_independiente(linea: &str) -> bool {
    let t = linea.trim();
    if !parece_parrafo_caso_judicial(t) || es_campo_ficha_etiquetado(t) {
        return false;
    }
    let norm = normalizar_texto_sin_tildes(t).to_lowercase();
    Regex::new(r"(?i)^(?:j(?:\d{1,3}|pm)[a-z]{0,8}\b|juzgado\b|tribunal\b|procesado\s*:)")
        .ok()
        .is_some_and(|re| re.is_match(&t.to_lowercase()))
        || norm.contains("radicado")
        || norm.contains("cui")
        || norm.contains("nunc")
        || !cuis_largos_de_texto(t).is_empty()
        || Regex::new(r"\b\d{15,23}\b")
            .ok()
            .is_some_and(|re| re.is_match(t))
}

fn segmentar_por_parrafos_judiciales(texto: &str) -> Vec<String> {
    // Solo se excluyen antes de agrupar líneas inequívocas de total/resumen (patrón positivo estricto),
    // para conservar observaciones legítimas (ej. "porcentaje de rebaja") pegadas a su audiencia.
    let lineas_no_vacias: Vec<&str> = texto
        .lines()
        .map(str::trim)
        .filter(|l| {
            !l.is_empty() && !es_encabezado_documento_puro(l) && !es_fila_resumen_sin_audiencia(l)
        })
        .collect();
    if lineas_no_vacias.len() < 3 {
        return Vec::new();
    }
    if lineas_no_vacias
        .iter()
        .any(|l| es_cabecera_radicado_ficha(l) || es_cabecera_sujeto_solo(l))
    {
        return Vec::new();
    }

    let mut etiquetas_no_fecha = BTreeSet::new();
    for l in &lineas_no_vacias {
        if es_campo_ficha_etiquetado(l) && !es_encabezado_fecha_etiquetado(l) {
            if let Some(etq) = etiqueta_campo_ficha(l) {
                etiquetas_no_fecha.insert(etq);
            }
        }
    }

    let etiqueta_repetida_permitida: Option<String> = if etiquetas_no_fecha.len() > 1 {
        return Vec::new();
    } else if let Some(etq) = etiquetas_no_fecha.into_iter().next() {
        if !matches!(
            etq.as_str(),
            "audiencia" | "juzgado" | "despacho" | "despacho judicial"
        ) {
            return Vec::new();
        }
        let coincidentes: Vec<&&str> = lineas_no_vacias
            .iter()
            .filter(|l| etiqueta_campo_ficha(l).as_deref() == Some(etq.as_str()))
            .collect();
        if coincidentes.len() < 3 || !coincidentes.iter().all(|l| es_cuerpo_audiencia_completa(l)) {
            return Vec::new();
        }
        Some(etq)
    } else {
        None
    };

    let indices_inicio: Vec<usize> = lineas_no_vacias
        .iter()
        .enumerate()
        .filter(|(_, l)| {
            es_parrafo_independiente_para_segmentar(l)
                || etiqueta_repetida_permitida.as_deref().is_some_and(|etq| {
                    etiqueta_campo_ficha(l).as_deref() == Some(etq)
                        && es_cuerpo_audiencia_completa(l)
                })
        })
        .map(|(i, _)| i)
        .collect();

    if indices_inicio.len() < 3 || indices_inicio.len() * 2 < lineas_no_vacias.len() {
        return Vec::new();
    }
    let fecha_headers = lineas_no_vacias
        .iter()
        .filter(|l| es_encabezado_fecha_etiquetado(l))
        .count();
    if fecha_headers > 0
        && (fecha_headers >= indices_inicio.len()
            || lineas_no_vacias
                .last()
                .is_some_and(|ultima| es_encabezado_fecha_etiquetado(ultima)))
    {
        return Vec::new();
    }

    let mut casos = Vec::with_capacity(indices_inicio.len() + 1);
    let mut contexto_previo: Vec<&str> = Vec::new();
    if indices_inicio[0] > 0 {
        for &l in &lineas_no_vacias[..indices_inicio[0]] {
            if es_encabezado_fecha_etiquetado(l) {
                continue;
            }
            let inicia_caso_previo = if casos.is_empty() {
                parece_parrafo_caso_judicial(l)
            } else {
                es_inicio_caso_previo_adicional(l)
            };
            if inicia_caso_previo {
                if !contexto_previo.is_empty() {
                    let mut con_ctx = String::from(l);
                    con_ctx.push_str("\nContexto del documento: ");
                    con_ctx.push_str(&contexto_previo.join(" | "));
                    casos.push(con_ctx);
                    contexto_previo.clear();
                } else {
                    casos.push(l.to_string());
                }
            } else if let Some(ultimo_previo) = casos.last_mut() {
                ultimo_previo.push('\n');
                ultimo_previo.push_str(l);
            } else {
                contexto_previo.push(l);
            }
        }
    }

    for pos in 0..indices_inicio.len() {
        let ini = indices_inicio[pos];
        let fin = indices_inicio
            .get(pos + 1)
            .copied()
            .unwrap_or(lineas_no_vacias.len());
        let bloque = if pos == 0 && !contexto_previo.is_empty() {
            let mut con_ctx = lineas_no_vacias[ini..fin].join("\n");
            con_ctx.push_str("\nContexto del documento: ");
            con_ctx.push_str(&contexto_previo.join(" | "));
            con_ctx
        } else {
            lineas_no_vacias[ini..fin].join("\n")
        };
        if !bloque.is_empty() {
            casos.push(bloque);
        }
    }
    casos
}

pub fn es_acta_judicial_unica(texto: &str) -> bool {
    let trimmed = texto.trim();
    if trimmed.is_empty()
        || !segmentar_tabla_pipes(trimmed).is_empty()
        || !segmentar_whatsapp(trimmed).is_empty()
    {
        return false;
    }

    let re_rad = Regex::new(
        r"\b\d{5}[ \t]*-[ \t]*\d{2}[ \t]*-[ \t]*\d{5}[ \t]*-[ \t]*\d{4,9}(?:[ \t]*-[ \t]*\d{2,5})?\b|\b\d{21,23}\b",
    )
    .expect("re_rad_acta");
    let mut radicados_unicos = BTreeSet::new();
    for m in re_rad.find_iter(trimmed) {
        let digits: String = m.as_str().chars().filter(|c| c.is_ascii_digit()).collect();
        if (21..=23).contains(&digits.len()) {
            let canon = if digits.len() == 23 && digits.ends_with("00") {
                digits[..21].to_string()
            } else {
                digits
            };
            radicados_unicos.insert(canon);
        }
    }
    if radicados_unicos.len() > 1 {
        return false;
    }

    let norm = normalizar_texto_sin_tildes(trimmed).to_lowercase();
    let norm_compacto = norm.split_whitespace().collect::<Vec<_>>().join(" ");
    let pistas = [
        "acta audiencia",
        "acta de audiencia",
        "constancia secretarial",
        "rama judicial del poder publico",
        "distrito judicial",
        "s e c r e t a r i a",
        "secretaria.-",
        "paso al despacho",
        "se pasa al despacho",
        "desarrollo de la audiencia",
        "asistentes",
        "republica de colombia",
    ];
    let indicadores = pistas
        .iter()
        .filter(|p| norm_compacto.contains(*p))
        .count();

    indicadores >= 2
        || (radicados_unicos.len() == 1 && indicadores >= 1 && trimmed.chars().count() >= 500)
}

pub fn segmentar_casos_determinista(texto: &str) -> Vec<String> {
    let normalizado = texto.replace("\r\n", "\n").replace('\r', "\n");
    let pre = normalizar_cortes_inline_telegraficos(&normalizado);
    let trimmed = pre.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }

    // Actas / constancias secretariales completas (ej. PDF del juzgado): conservar como 1 caso íntegro
    if es_acta_judicial_unica(trimmed) {
        return vec![trimmed.to_string()];
    }

    // 0a) Bloques separados explícitamente por líneas divisorias (`---`, `===`, `***`)
    let por_separador = dividir_por_regla_horizontal(trimmed);
    if !por_separador.is_empty() {
        let mut salida = Vec::new();
        for sub in por_separador {
            let sub_segs = segmentar_casos_determinista(&sub);
            if sub_segs.is_empty() {
                salida.push(sub);
            } else {
                salida.extend(sub_segs);
            }
        }
        return salida;
    }

    // 0) Documentos mixtos (párrafos narrativos + una o más tablas Markdown/Word con pipes)
    let por_mixto = segmentar_mixto_tablas_y_narrativa(trimmed);
    if !por_mixto.is_empty() {
        return por_mixto;
    }

    // Respaldo tabular clásico si las filas con pipes estaban intercaladas con líneas sin pipes
    let por_tabla = segmentar_tabla_pipes(trimmed);
    if !por_tabla.is_empty() {
        return por_tabla;
    }

    segmentar_sin_tablas(trimmed)
}

fn dividir_por_regla_horizontal(texto: &str) -> Vec<String> {
    let mut bloques = Vec::new();
    let mut actual = Vec::new();
    let mut tuvo_separador = false;
    for linea in texto.lines() {
        let t = linea.trim();
        let es_sep = !t.is_empty()
            && !t.contains('|')
            && (3..=24).contains(&t.len())
            && (t.chars().all(|c| c == '-')
                || t.chars().all(|c| c == '=')
                || t.chars().all(|c| c == '*'));
        if es_sep {
            tuvo_separador = true;
            let bloque = actual.join("\n").trim().to_string();
            if !bloque.is_empty() {
                bloques.push(bloque);
            }
            actual.clear();
        } else {
            actual.push(linea);
        }
    }
    let ultimo = actual.join("\n").trim().to_string();
    if !ultimo.is_empty() {
        bloques.push(ultimo);
    }
    if tuvo_separador
        && bloques.len() >= 2
        && bloques.iter().all(|b| b.chars().count() >= 18)
    {
        bloques
    } else {
        Vec::new()
    }
}

fn segmentar_sin_tablas(trimmed: &str) -> Vec<String> {

    // 1) Mensajes reenviados de WhatsApp `[HH:MM AM/PM, DD/MM/YYYY] Remitente: ...`
    let por_wa = segmentar_whatsapp(trimmed);
    if !por_wa.is_empty() {
        return por_wa;
    }

    let limpiar_bloques = |v: Vec<String>| -> Vec<String> {
        v.into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| {
                (s.chars().count() >= 18 || es_encabezado_turno_uri_seccion(s).is_some())
                    && !es_encabezado_documento_puro(s)
            })
            .collect()
    };

    // 2) Bloques encabezados por fecha al inicio de párrafo + párrafos narrativos de seguimiento
    let por_fecha_hdr = segmentar_por_fecha_encabezado(trimmed);
    if !por_fecha_hdr.is_empty() {
        return por_fecha_hdr;
    }

    // 3) Separadores explícitos (`---`, `===`, `***`, `___`)
    let re_sep = Regex::new(r"(?m)^\s*(?:-{3,}|={3,}|\*{3,}|_{3,})\s*$").expect("re_sep");
    let por_sep = limpiar_bloques(re_sep.split(trimmed).map(str::to_string).collect());
    if por_sep.len() >= 2 {
        return expandir_subbloques_si_es_necesario(por_sep);
    }

    // 4) Bloques separados por una o más líneas en blanco
    let re_blank = Regex::new(r"\n\s*\n+").expect("re_blank");
    let por_blank = limpiar_bloques(re_blank.split(trimmed).map(str::to_string).collect());
    if por_blank.len() >= 2 {
        return expandir_subbloques_si_es_necesario(por_blank);
    }

    // 5) Párrafos independientes por audiencia en informes de actividades Word
    let por_parrafos = segmentar_por_parrafos_judiciales(trimmed);
    if !por_parrafos.is_empty() {
        return por_parrafos;
    }

    // 6) Encabezados numerados / etiquetados al inicio de línea o línea por radicado largo
    let por_lineas = segmentar_por_encabezados_o_radicados(trimmed);
    if por_lineas.len() >= 2 {
        return por_lineas;
    }

    // 7) CSV / una línea por caso cuando varias líneas comparten estructura tabular
    let lineas_csv: Vec<String> = trimmed
        .lines()
        .map(str::trim)
        .filter(|l| l.chars().count() >= 20)
        .map(str::to_string)
        .collect();
    if lineas_csv.len() >= 2 && lineas_csv.iter().filter(|l| l.contains(';') || l.contains(',')).count() >= 2 {
        let inicio = if lineas_csv[0].to_lowercase().contains("radicado")
            && (lineas_csv[0].to_lowercase().contains("juzgado")
                || lineas_csv[0].to_lowercase().contains("tipo"))
        {
            1
        } else {
            0
        };
        let datos = limpiar_bloques(lineas_csv[inicio..].to_vec());
        if datos.len() >= 2 {
            return datos;
        }
    }

    vec![trimmed.to_string()]
}

fn segmentar_por_encabezados_o_radicados(bloque: &str) -> Vec<String> {
    let re_header = Regex::new(
        r"(?i)^\s*(?:\d{1,3}[\.\)\-]\s+\S|(?:caso|audiencia|proceso|diligencia|registro)\s*(?:#|n[°ºo.]?)?\s*\d{1,3}\s*[:\-])",
    )
    .expect("re_header");
    let re_radicado_inicio = Regex::new(r"^\s*(?:rad(?:icado)?\.?\s*[:#]?\s*)?\d{18,23}\b")
        .expect("re_radicado_inicio");

    let lineas: Vec<&str> = bloque.lines().collect();
    let mut indices_corte = Vec::new();
    let mut usa_header = 0usize;
    let mut usa_radicado = 0usize;

    for (idx, linea) in lineas.iter().enumerate() {
        let l = linea.trim();
        if l.is_empty() {
            continue;
        }
        if re_header.is_match(l) {
            usa_header += 1;
        } else if re_radicado_inicio.is_match(&normalizar_texto_sin_tildes(l)) {
            usa_radicado += 1;
        }
        if re_header.is_match(l) || (usa_header == 0 && re_radicado_inicio.is_match(&normalizar_texto_sin_tildes(l))) {
            indices_corte.push(idx);
        }
    }

    if usa_header >= 2 || (usa_header == 0 && usa_radicado >= 2) {
        let mut out = Vec::new();
        let cortes: Vec<usize> = if usa_header >= 2 {
            lineas
                .iter()
                .enumerate()
                .filter(|(_, l)| re_header.is_match(l.trim()))
                .map(|(i, _)| i)
                .collect()
        } else {
            indices_corte
        };
        for pos in 0..cortes.len() {
            let ini = cortes[pos];
            let fin = if pos + 1 < cortes.len() {
                cortes[pos + 1]
            } else {
                lineas.len()
            };
            let fragmento = lineas[ini..fin].join("\n").trim().to_string();
            if fragmento.chars().count() >= 18 {
                out.push(fragmento);
            }
        }
        if out.len() >= 2 {
            return out;
        }
    }
    Vec::new()
}

fn expandir_subbloques_si_es_necesario(bloques: Vec<String>) -> Vec<String> {
    let mut salida = Vec::new();
    for b in bloques {
        if b.chars().count() >= 320 {
            let sub = segmentar_por_encabezados_o_radicados(&b);
            if sub.len() >= 2 {
                salida.extend(sub);
                continue;
            }
        }
        let lineas_indep: Vec<String> = b
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && es_linea_inicio_caso_independiente(l))
            .map(str::to_string)
            .collect();
        let lineas_no_vacias = b
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !es_encabezado_documento_puro(l))
            .count();
        if lineas_indep.len() >= 2 && lineas_indep.len() * 2 >= lineas_no_vacias {
            salida.extend(lineas_indep);
            continue;
        }
        salida.push(b);
    }
    salida
}

fn dividir_texto_por_anclas(texto: &str, anclas: &[String]) -> Vec<String> {
    if anclas.len() < 2 {
        return Vec::new();
    }
    let lower_txt = texto.to_lowercase();
    let mut posiciones = Vec::new();
    let mut cursor = 0usize;
    for ancla in anclas {
        let a = ancla.trim();
        if a.chars().count() < 8 {
            continue;
        }
        let prefijo: String = a.chars().take(28).collect::<String>().to_lowercase();
        if let Some(rel) = lower_txt[cursor..].find(&prefijo) {
            let abs = cursor + rel;
            if posiciones.last().is_none_or(|&prev| abs > prev + 12) {
                posiciones.push(abs);
                cursor = abs + 1;
            }
        }
    }
    if posiciones.len() < 2 {
        return Vec::new();
    }
    let mut salida = Vec::new();
    for i in 0..posiciones.len() {
        let ini = posiciones[i];
        let fin = if i + 1 < posiciones.len() {
            posiciones[i + 1]
        } else {
            texto.len()
        };
        if ini < fin && texto.is_char_boundary(ini) && texto.is_char_boundary(fin) {
            let trozo = texto[ini..fin].trim().to_string();
            if trozo.chars().count() >= 18 {
                salida.push(trozo);
            }
        }
    }
    salida
}

pub async fn segmentar_casos_hibrido_con_settings(
    texto: &str,
    settings: Option<&AppSettings>,
) -> Vec<String> {
    let normalizado = texto.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = normalizado.trim();
    if !trimmed.is_empty() && es_acta_judicial_unica(trimmed) {
        return vec![trimmed.to_string()];
    }
    let etapa_a = segmentar_casos_determinista(texto);
    let tiene_llm_config = settings.is_some_and(|s| {
        !s.openai_api_key.trim().is_empty() || !s.gemini_api_key.trim().is_empty()
    });
    if !tiene_llm_config {
        return etapa_a;
    }
    let requiere_llm = (etapa_a.len() == 1 && texto.chars().count() >= 320)
        || etapa_a.iter().any(|b| b.chars().count() >= 900);
    if !requiere_llm {
        return etapa_a;
    }

    let mut salida = Vec::new();
    for bloque in &etapa_a {
        if bloque.chars().count() >= 320 {
            if let Ok(anclas) = segmentar_texto_masivo_con_llm_con_settings(bloque, settings).await
            {
                let sub = dividir_texto_por_anclas(bloque, &anclas);
                if sub.len() >= 2 {
                    salida.extend(sub);
                    continue;
                }
            }
        }
        salida.push(bloque.clone());
    }
    if salida.is_empty() {
        etapa_a
    } else {
        salida
    }
}

pub async fn segmentar_casos_hibrido(texto: &str) -> Vec<String> {
    let settings = crate::config::cargar_settings();
    segmentar_casos_hibrido_con_settings(texto, Some(&settings)).await
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct VentanaDocumento {
    texto: String,
    contexto_encabezados: Option<String>,
}

fn mes_espanol_a_num(mes: &str) -> Option<u32> {
    let compacto: String = normalizar_texto_sin_tildes(mes)
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    match compacto.as_str() {
        "enero" => Some(1),
        "febrero" | "febero" => Some(2),
        "marzo" => Some(3),
        "abril" => Some(4),
        "mayo" => Some(5),
        "junio" => Some(6),
        "julio" => Some(7),
        "agosto" => Some(8),
        "septiembre" | "setiembre" => Some(9),
        "octubre" => Some(10),
        "noviembre" => Some(11),
        "diciembre" => Some(12),
        _ => None,
    }
}

fn recortar_antes_de_observacion(texto: &str) -> &str {
    if let Ok(re_obs) = Regex::new(
        r"(?i)(?:como\s+observaci[oó]n|\bcontexto\s+del\s+documento\s*:|\|\s*observaci[oó]n(?:es)?\s*:|\bobs\.?\s*:|\bse\s+fija(?:n|ron)?\s+(?:como\s+)?(?:nueva\s+)?fecha\b|\bfija(?:n|ron)?\s+(?:nueva\s+)?fecha\b|\bse\s+fij[oó]\s+(?:como\s+)?(?:nueva\s+)?fecha\b|\bfij(?:a|[oó]|an|aron)\s+(?:el\s+(?:d[ií]a\s+)?|e\s+d[ií]a\s+)|\bse\s+fij[oó]\s+(?:[a-záéíóúñ]+\s+){0,3}para\b|\bse\s+suspend(?:e|i[oó])\s+para\b|\bse\s+hab[ií]a\s+proferido\b|\bse\s+se[ñn]ala\s+nuevamente\b|\bpr[oó]xima\s+(?:audiencia|fecha)\b|\bnueva\s+fecha\b|\bfue\s+re[-\s]*programad[ao]\b|\bre[-\s]*programad[ao](?:para)?\b|\b(?:se|la|lo)\s+re[-\s]*program(?:a|[oó])\b|\bser[aá]\s+re[-\s]*programad[ao]\b|\bser[aá]\s+presentad[ao]\b|\bpara\s+veri-?\s*ficaci[oó]n\b)",
    ) {
        if let Some(m) = re_obs.find_iter(texto).find(|m| m.start() >= 15) {
            return texto[..m.start()].trim();
        }
    }
    texto.trim()
}

fn inferir_anio_sin_anio_en(mes: u32, hoy: NaiveDate) -> i32 {
    if hoy.month() == 1 && mes == 12 {
        hoy.year() - 1
    } else {
        hoy.year()
    }
}

fn formatear_fecha_iso_valida(y: i32, m: u32, d: u32) -> Option<String> {
    if !(2018..=2050).contains(&y) {
        return None;
    }
    NaiveDate::from_ymd_opt(y, m, d).map(|dt| dt.format("%Y-%m-%d").to_string())
}

fn extraer_anio_etiquetado(raw: &str) -> Option<i32> {
    Regex::new(r"(?i)\ba[ñn]o(?:\s+documento)?\s*:\s*(20\d{2})\b")
        .ok()
        .and_then(|re| re.captures(raw))
        .and_then(|c| c[1].parse::<i32>().ok())
        .filter(|y| (2018..=2050).contains(y))
}

fn normalizar_fecha_iso(raw: &str) -> String {
    normalizar_fecha_iso_con_referencia(raw, Local::now().date_naive())
}

fn extraer_todas_fechas_iso_explicita(raw: &str) -> Vec<String> {
    let raw_trim = raw.trim();
    if raw_trim.is_empty() {
        return Vec::new();
    }
    let mut candidatos: Vec<(usize, String)> = Vec::new();

    if let Ok(re_iso) = Regex::new(r"\b(20\d{2})[-/](0?[1-9]|1[0-2])[-/](0?[1-9]|[12]\d|3[01])\b") {
        for c in re_iso.captures_iter(raw_trim) {
            let y: i32 = c[1].parse().unwrap_or(0);
            let m: u32 = c[2].parse().unwrap_or(0);
            let d: u32 = c[3].parse().unwrap_or(0);
            if let (Some(iso), Some(mat)) = (formatear_fecha_iso_valida(y, m, d), c.get(0)) {
                candidatos.push((mat.start(), iso));
            }
        }
    }
    if let Ok(re_lat) = Regex::new(r"\b(0?[1-9]|[12]\d|3[01])\s*[-/]\s*(0?[1-9]|1[0-2])\s*[-/]\s*(20\d{2})\b") {
        for c in re_lat.captures_iter(raw_trim) {
            let d: u32 = c[1].parse().unwrap_or(0);
            let m: u32 = c[2].parse().unwrap_or(0);
            let y: i32 = c[3].parse().unwrap_or(0);
            if let (Some(iso), Some(mat)) = (formatear_fecha_iso_valida(y, m, d), c.get(0)) {
                candidatos.push((mat.start(), iso));
            }
        }
    }
    if let Ok(re_txt) = Regex::new(
        r"(?i)(?:\b|\()([12]\d|3[01]|[o0]?[1-9])\)?\s+(?:de\s+)?(enero|feber(?:er)?o|febrero|m\s*arzo|abril|mayo|junio|julio|agosto|sept\s*iembre|setiembre|oct\s*ubre|nov\s*iembre|dic\s*iembre)\s+(?:de(?:l)?\s+)?(?:(?:a[ñn]o|dos\s+mil(?:\s+[a-záéíóúñ]+){0,4})\s+)?\(?(2\.?0\d{2})\)?",
    ) {
        for c in re_txt.captures_iter(raw_trim) {
            if c.get(3)
                .is_some_and(|ym| anio_es_parte_de_radicado(raw_trim, ym.end()))
            {
                continue;
            }
            let d: u32 = c[1].replace(['O', 'o'], "0").parse().unwrap_or(0);
            let m: u32 = mes_espanol_a_num(&c[2]).unwrap_or(0);
            let y: i32 = c[3].replace('.', "").parse().unwrap_or(0);
            if let (Some(iso), Some(mat)) = (formatear_fecha_iso_valida(y, m, d), c.get(0)) {
                candidatos.push((mat.start(), iso));
            }
        }
    }
    if let Ok(re_txt_md) = Regex::new(
        r"(?i)\b(enero|feber(?:er)?o|febrero|m\s*arzo|abril|mayo|junio|julio|agosto|sept\s*iembre|setiembre|oct\s*ubre|nov\s*iembre|dic\s*iembre)\s+\(?([12]\d|3[01]|[o0]?[1-9])\)?\s*(?:,|[-/])?\s*(?:de(?:l)?\s+)?(?:(?:a[ñn]o|dos\s+mil(?:\s+[a-záéíóúñ]+){0,4})\s+)?\(?(2\.?0\d{2})\)?",
    ) {
        for c in re_txt_md.captures_iter(raw_trim) {
            if c.get(3)
                .is_some_and(|ym| anio_es_parte_de_radicado(raw_trim, ym.end()))
            {
                continue;
            }
            let m: u32 = mes_espanol_a_num(&c[1]).unwrap_or(0);
            let d: u32 = c[2].replace(['O', 'o'], "0").parse().unwrap_or(0);
            let y: i32 = c[3].replace('.', "").parse().unwrap_or(0);
            if let (Some(iso), Some(mat)) = (formatear_fecha_iso_valida(y, m, d), c.get(0)) {
                candidatos.push((mat.start(), iso));
            }
        }
    }

    candidatos.sort_by_key(|(pos, _)| *pos);
    let mut unicas = Vec::new();
    for (_, iso) in candidatos {
        if !unicas.contains(&iso) {
            unicas.push(iso);
        }
    }
    unicas
}

fn anio_es_parte_de_radicado(raw: &str, year_end: usize) -> bool {
    let resto = raw.get(year_end..).unwrap_or("");
    let bytes = resto.as_bytes();
    bytes.first().is_some_and(|&b| b == b'-')
        && bytes.get(1).is_some_and(|b| b.is_ascii_digit())
}

fn normalizar_fecha_iso_explicita(raw: &str) -> String {
    extraer_todas_fechas_iso_explicita(raw)
        .into_iter()
        .next()
        .unwrap_or_default()
}

fn extraer_todas_dia_mes_sin_anio(raw: &str) -> Vec<(usize, u32, u32)> {
    let raw_trim = raw.trim();
    if raw_trim.is_empty() {
        return Vec::new();
    }
    let re_anio_siguiente = Regex::new(
        r"(?i)^\s*(?:(?:de(?:l)?\s+)?(?:(?:a[ñn]o|dos\s+mil(?:\s+[a-záéíóúñ]+){0,4})\s+)?\(?(2\.?0\d{2})\)?|[-/]\s*(20\d{2})\b)",
    )
    .ok();
    let mut candidatos: Vec<(usize, u32, u32)> = Vec::new();

    if let Ok(re_dm) = Regex::new(
        r"(?i)(?:\b|\()([12]\d|3[01]|[o0]?[1-9])\)?\s+(?:de\s+)?(enero|feber(?:er)?o|febrero|m\s*arzo|abril|mayo|junio|julio|agosto|sept\s*iembre|setiembre|oct\s*ubre|nov\s*iembre|dic\s*iembre)\b",
    ) {
        for c in re_dm.captures_iter(raw_trim) {
            let d: u32 = c[1].replace(['O', 'o'], "0").parse().unwrap_or(0);
            let m: u32 = mes_espanol_a_num(&c[2]).unwrap_or(0);
            if NaiveDate::from_ymd_opt(2028, m, d).is_some() {
                if let Some(mat) = c.get(0) {
                    let sufijo = &raw_trim[mat.end()..];
                    if re_anio_siguiente.as_ref().is_some_and(|re| {
                        re.captures(sufijo).is_some_and(|cap| {
                            cap.get(1)
                                .or_else(|| cap.get(2))
                                .is_some_and(|ym| !anio_es_parte_de_radicado(sufijo, ym.end()))
                        })
                    }) {
                        continue;
                    }
                    candidatos.push((mat.start(), m, d));
                }
            }
        }
    }
    if let Ok(re_md) = Regex::new(
        r"(?i)\b(enero|feber(?:er)?o|febrero|m\s*arzo|abril|mayo|junio|julio|agosto|sept\s*iembre|setiembre|oct\s*ubre|nov\s*iembre|dic\s*iembre)\s+\(?([12]\d|3[01]|[o0]?[1-9])\)?(?:[^0-9]|$)",
    ) {
        for c in re_md.captures_iter(raw_trim) {
            let m: u32 = mes_espanol_a_num(&c[1]).unwrap_or(0);
            let d: u32 = c[2].replace(['O', 'o'], "0").parse().unwrap_or(0);
            if NaiveDate::from_ymd_opt(2028, m, d).is_some() {
                if let (Some(mat), Some(dia_mat)) = (c.get(0), c.get(2)) {
                    let mut fin_dia = dia_mat.end();
                    if raw_trim[fin_dia..].starts_with(')') {
                        fin_dia += 1;
                    }
                    let sufijo = &raw_trim[fin_dia..];
                    if re_anio_siguiente.as_ref().is_some_and(|re| {
                        re.captures(sufijo).is_some_and(|cap| {
                            cap.get(1)
                                .or_else(|| cap.get(2))
                                .is_some_and(|ym| !anio_es_parte_de_radicado(sufijo, ym.end()))
                        })
                    }) {
                        continue;
                    }
                    candidatos.push((mat.start(), m, d));
                }
            }
        }
    }

    candidatos.sort_by_key(|(pos, _, _)| *pos);
    candidatos
}

fn extraer_dia_mes_sin_anio(raw: &str) -> Option<(u32, u32)> {
    extraer_todas_dia_mes_sin_anio(raw)
        .into_iter()
        .next()
        .map(|(_, m, d)| (m, d))
}

fn extraer_todas_fechas_iso_con_referencia(raw: &str, hoy: NaiveDate) -> Vec<String> {
    let mut salidas = extraer_todas_fechas_iso_explicita(raw);
    let anio_etiquetado = extraer_anio_etiquetado(raw);
    for (_, m, d) in extraer_todas_dia_mes_sin_anio(raw) {
        let y = anio_etiquetado.unwrap_or_else(|| inferir_anio_sin_anio_en(m, hoy));
        if let Some(iso) = formatear_fecha_iso_valida(y, m, d) {
            if !salidas.contains(&iso) {
                salidas.push(iso);
            }
        }
    }
    salidas
}

fn normalizar_fecha_iso_con_referencia(raw: &str, hoy: NaiveDate) -> String {
    let explicita = normalizar_fecha_iso_explicita(raw);
    if !explicita.is_empty() {
        return explicita;
    }

    let anio_etiquetado = extraer_anio_etiquetado(raw);
    if let Some((m, d)) = extraer_dia_mes_sin_anio(raw) {
        let y = anio_etiquetado.unwrap_or_else(|| inferir_anio_sin_anio_en(m, hoy));
        if let Some(iso) = formatear_fecha_iso_valida(y, m, d) {
            return iso;
        }
    }

    String::new()
}

fn extraer_todas_horas_24(raw: &str) -> Vec<String> {
    let t = raw.trim().to_lowercase();
    if t.is_empty() || t.contains("por fijar") {
        return Vec::new();
    }
    let mut halladas: Vec<(usize, String)> = Vec::new();
    let mut rangos_cubiertos: Vec<(usize, usize)> = Vec::new();

    // 1) Horas con AM / PM explícito (tolera punto "2.00 PM"/"2:00.p.m", minuto de 1 dígito tras ':' "2:5 pm", espacio "8: 00 a.m" y "P. M.")
    if let Ok(re_ampm) = Regex::new(
        r"(?i)\b([01]?\d|2[0-3])\s*(?::\s*([0-5]?\d)|[,\.]\s*([0-5]\d))[\s\.]*(a\.?\s*m\.?|p\.?\s*m\.?)(?:[^a-z]|$)",
    ) {
        for c in re_ampm.captures_iter(&t) {
            let Some(mat) = c.get(0) else { continue };
            let Some(min_match) = c.get(2).or_else(|| c.get(3)) else {
                continue;
            };
            let mut h: u32 = c[1].parse().unwrap_or(99);
            let m: u32 = min_match.as_str().parse().unwrap_or(99);
            let suf = c[4].chars().next().unwrap_or('a');
            if h <= 12 && m < 60 {
                if suf == 'p' && h < 12 {
                    h += 12;
                } else if suf == 'a' && h == 12 {
                    h = 0;
                }
                rangos_cubiertos.push((mat.start(), mat.end()));
                halladas.push((mat.start(), format!("{:02}:{:02}", h, m)));
            }
        }
    }

    // 1b) Horas sin minutos seguidas de AM/PM (ej. "8: am", "10 a. m.", "2 p. m.", "3pm")
    if let Ok(re_sin_min) =
        Regex::new(r"(?i)\b(1[0-2]|0?[1-9])(?:\s*:\s*|\s*)(a\.?\s*m\.?|p\.?\s*m\.?)(?:[^a-z]|$)")
    {
        for c in re_sin_min.captures_iter(&t) {
            let Some(mat) = c.get(0) else { continue };
            let prev = t[..mat.start()].trim_end();
            if prev.ends_with(':') || prev.ends_with(',') || prev.ends_with('.') {
                let antes_sep = prev[..prev.len() - 1].trim_end();
                if antes_sep
                    .chars()
                    .last()
                    .is_some_and(|ch| ch.is_ascii_digit())
                {
                    continue;
                }
            }
            if rangos_cubiertos
                .iter()
                .any(|(s, e)| mat.start() < *e && *s < mat.end())
            {
                continue;
            }
            let mut h: u32 = c[1].parse().unwrap_or(99);
            let suf = c[2].chars().next().unwrap_or('a');
            if h <= 12 {
                if suf == 'p' && h < 12 {
                    h += 12;
                } else if suf == 'a' && h == 12 {
                    h = 0;
                }
                rangos_cubiertos.push((mat.start(), mat.end()));
                halladas.push((mat.start(), format!("{:02}:00", h)));
            }
        }
    }

    // 2) Horas coloquiales ("10,30 de la mañana" / "2:30 de la tarde")
    if let Ok(re_col) = Regex::new(
        r"(?i)\b(1[0-2]|0?[1-9])\s*[:,]\s*([0-5]\d)\s*(?:de\s+la\s+(ma[ñn]ana|tarde|noche))\b",
    ) {
        for c in re_col.captures_iter(&t) {
            let Some(mat) = c.get(0) else { continue };
            if rangos_cubiertos
                .iter()
                .any(|(s, e)| mat.start() < *e && *s < mat.end())
            {
                continue;
            }
            let mut h: u32 = c[1].parse().unwrap_or(99);
            let m: u32 = c[2].parse().unwrap_or(99);
            let per = c[3].to_lowercase();
            if h <= 12 && m < 60 {
                if (per.contains("tarde") || per.contains("noche")) && h < 12 {
                    h += 12;
                } else if per.contains("ma") && h == 12 {
                    h = 0;
                }
                rangos_cubiertos.push((mat.start(), mat.end()));
                halladas.push((mat.start(), format!("{:02}:{:02}", h, m)));
            }
        }
    }

    // 3) Formato 24h o simple sin sufijo explícito
    if let Ok(re_24) = Regex::new(r"\b([01]?\d|2[0-3])\s*:\s*([0-5]\d)\b") {
        for c in re_24.captures_iter(&t) {
            let Some(mat) = c.get(0) else { continue };
            if rangos_cubiertos
                .iter()
                .any(|(s, e)| mat.start() < *e && *s < mat.end())
            {
                continue;
            }
            let h: u32 = c[1].parse().unwrap_or(99);
            let m: u32 = c[2].parse().unwrap_or(99);
            if h < 24 && m < 60 {
                halladas.push((mat.start(), format!("{:02}:{:02}", h, m)));
            }
        }
    }

    halladas.sort_by_key(|(pos, _)| *pos);
    let mut unicas = Vec::new();
    for (_, h) in halladas {
        if !unicas.contains(&h) {
            unicas.push(h);
        }
    }
    unicas
}

fn normalizar_hora_24(raw: &str) -> String {
    extraer_todas_horas_24(raw)
        .into_iter()
        .next()
        .unwrap_or_default()
}

fn extraer_fecha_hora_orden_fallback(texto: &str) -> (String, String) {
    let principal = recortar_antes_de_observacion(texto);
    let mut f = normalizar_fecha_iso(principal);
    if f.is_empty() {
        f = normalizar_fecha_iso(texto);
    }
    let mut h = normalizar_hora_24(principal);
    if h.is_empty() {
        h = normalizar_hora_24(texto);
    }
    (f, h)
}

fn es_encabezado_fecha_seccion(linea: &str) -> bool {
    let t = linea.trim();
    let len = t.chars().count();
    if !(6..=60).contains(&len) || t.contains('|') {
        return false;
    }
    if es_encabezado_turno_uri_seccion(t).is_some() {
        return false;
    }
    // Gramática positiva estricta: la línea completa (sin contar viñetas/etiqueta/día de semana)
    // debe ser exclusivamente una fecha válida. Conservamos puntuación para distinguir '-' y '/'.
    let re_num = Regex::new(
        r"(?i)^(?:[#*\-•\s]+)?(?:(?:fecha|d[ií]a|agenda(?:\s+del?\s+d[ií]a)?)\s*[:.\-]?\s*)?(?:(?:lunes|martes|mi[eé]rcoles|jueves|viernes|s[aá]bado|domingo)\s*,?\s*)?(?:(?:el\s+)?(?:d[ií]a\s+)?)?(?:\d{1,2}\s*[-/]\s*\d{1,2}\s*[-/]\s*20\d{2}|20\d{2}\s*[-/]\s*\d{1,2}\s*[-/]\s*\d{1,2})[\s.*:\-]*$",
    )
    .ok();
    if re_num.is_some_and(|re| re.is_match(t)) {
        return !normalizar_fecha_iso(t).is_empty();
    }
    let re_mes = Regex::new(
        r"(?i)^(?:[#*\-•\s]+)?(?:(?:fecha|d[ií]a|agenda(?:\s+del?\s+d[ií]a)?)\s*[:.\-]?\s*)?(?:(?:lunes|martes|mi[eé]rcoles|jueves|viernes|s[aá]bado|domingo)\s*,?\s*)?(?:(?:el\s+)?(?:d[ií]a\s+)?)?(?:(?:[12]\d|3[01]|0?[1-9])\s*(?:de\s+)?(?:enero|feber(?:er)?o|febrero|m\s*arzo|abril|mayo|junio|julio|agosto|sept\s*iembre|setiembre|oct\s*ubre|nov\s*iembre|dic\s*iembre)(?:\s+(?:de(?:l)?\s+)?(?:a[ñn]o\s+)?2\.?0\d{2})?|(?:enero|feber(?:er)?o|febrero|m\s*arzo|abril|mayo|junio|julio|agosto|sept\s*iembre|setiembre|oct\s*ubre|nov\s*iembre|dic\s*iembre)\s+(?:[12]\d|3[01]|0?[1-9])(?:\s*(?:,|\bde(?:l)?\b)\s*2\.?0\d{2})?)[\s.*:\-]*$",
    )
    .ok();
    re_mes.is_some_and(|re| re.is_match(t))
}

fn es_encabezado_tabla_linea(linea: &str) -> bool {
    if !es_linea_tabla_pipes(linea) {
        return false;
    }
    let trimmed = linea.trim().trim_start_matches('|').trim_end_matches('|');
    let celdas: Vec<String> = trimmed
        .split('|')
        .map(limpiar_celda_markdown_tabla)
        .collect();
    es_encabezado_tabla_judicial(&celdas)
}

fn es_limite_seguro_entre_casos(linea: &str, previa_vacia: bool, previa_fue_encabezado: bool) -> bool {
    let t = linea.trim();
    if t.is_empty() || previa_fue_encabezado {
        return false;
    }
    if es_linea_tabla_pipes(t) || es_encabezado_fecha_seccion(t) {
        return true;
    }
    if (3..=24).contains(&t.len())
        && (t.chars().all(|c| c == '-') || t.chars().all(|c| c == '=') || t.chars().all(|c| c == '*'))
    {
        return true;
    }
    if Regex::new(r"^\d{1,3}[\.\)]\s+\S")
        .ok()
        .is_some_and(|re| re.is_match(t))
    {
        return true;
    }
    if previa_vacia && (es_linea_inicio_caso_independiente(t) || es_encabezado_turno_uri_seccion(t).is_some()) {
        return true;
    }
    let norm = normalizar_texto_sin_tildes(t).to_lowercase();
    if previa_vacia && norm.starts_with("procesado") {
        return true;
    }
    if previa_vacia
        && (Regex::new(
            r"(?i)^(?:enero|feber(?:er)?o|febrero|m\s*arzo|abril|mayo|junio|julio|agosto|sept\s*iembre|setiembre|oct\s*ubre|nov\s*iembre|dic\s*iembre)\s+\d{1,2}\s*\.-",
        )
        .ok()
        .is_some_and(|re| re.is_match(t))
            || Regex::new(
                r"^(?:ptoria|ptroria|pretoria|juicico|inicia\s+juicio|continua\s+(?:juicio|pretor|prepar)|continuacion\s+(?:de\s+)?juicio|lectura\s+fallo|concentrada|alegatos|atendi)\b",
            )
            .ok()
            .is_some_and(|re| re.is_match(&norm)))
    {
        return true;
    }
    if Regex::new(r"^(?:radicado|cui|nunc|caso\s*#?\d|\d{10,})")
        .ok()
        .is_some_and(|re| re.is_match(&norm))
    {
        return true;
    }
    // Un encabezado de despacho abreviado (ej. "J2PCA ...") solo inicia caso sin línea vacía
    // cuando la línea ya es suficientemente completa (evita partir fichas multilínea tras "Radicado:").
    (previa_vacia || t.chars().count() >= 45)
        && Regex::new(r"^j(?:\d{1,3}|pm)[a-z]{0,8}\b")
            .ok()
            .is_some_and(|re| re.is_match(&norm))
}

fn construir_contexto_ventana(
    encabezado_general: &str,
    primera_linea_ventana: &str,
    fecha_heredada: &str,
    tabla_heredada: &str,
    turno_uri_heredado: bool,
) -> Option<String> {
    let lt = primera_linea_ventana.trim();
    let es_fecha_sec = es_encabezado_fecha_seccion(lt);
    let es_tabla_hdr = es_encabezado_tabla_linea(lt);
    let es_turno_uri_linea = es_encabezado_turno_uri_seccion(lt).is_some();
    let inicia_fecha_compacta = !es_turno_uri_linea
        && Regex::new(
            r"(?i)^\s*(?:enero|feber(?:er)?o|febrero|m\s*arzo|abril|mayo|junio|julio|agosto|sept\s*iembre|setiembre|oct\s*ubre|nov\s*iembre|dic\s*iembre)\s+\d{1,2}\s*\.-",
        )
        .ok()
        .is_some_and(|re| re.is_match(lt));
    let mut ctx_parts: Vec<String> = Vec::new();
    if !encabezado_general.is_empty() {
        ctx_parts.push(encabezado_general.to_string());
    }
    if turno_uri_heredado && !es_fecha_sec && !inicia_fecha_compacta && !es_turno_uri_linea {
        ctx_parts.push("Sección vigente al inicio de ventana: TURNO URI".to_string());
    }
    if !es_fecha_sec && !fecha_heredada.is_empty() {
        ctx_parts.push(format!("Fecha de sección vigente: {}", fecha_heredada));
    }
    if es_linea_tabla_pipes(lt) && !es_tabla_hdr && !tabla_heredada.is_empty() {
        ctx_parts.push(format!("Columnas de tabla vigentes: {}", tabla_heredada));
    }
    if ctx_parts.is_empty() {
        None
    } else {
        Some(ctx_parts.join("\n"))
    }
}

fn dividir_documento_en_ventanas_contextuales(
    texto: &str,
    max_chars: usize,
) -> Vec<VentanaDocumento> {
    let normalizado_raw = texto.replace("\r\n", "\n").replace('\r', "\n");
    let normalizado = normalizar_cortes_inline_telegraficos(&normalizado_raw);
    let trimmed = normalizado.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let max_c = max_chars.max(1200);
    let umbral_corte_fecha = (max_c * 60) / 100;
    let umbral_retroceso = (max_c * 25) / 100;
    let limite_duro_desborde = max_c + 2500;

    let re_fecha_cabecera_linea = Regex::new(
        r"^\s*\d{1,2}\s*[-/]\s*\d{1,2}\s*[-/]\s*(?:\d{2}\s*-\s*)?\d{2,4}(?:\s|$|\.|,|-|:)",
    )
    .ok();
    let total_cabeceras_fecha_linea = re_fecha_cabecera_linea
        .as_ref()
        .map(|re| {
            trimmed
                .lines()
                .filter(|l| {
                    let t = l.trim();
                    re.is_match(t)
                        && (t.chars().count() >= 25
                            || t.to_lowercase().contains("hora")
                            || t.to_lowercase().contains("rad")
                            || t.to_lowercase().contains("aud")
                            || t.to_lowercase().contains("juzgado"))
                })
                .count()
        })
        .unwrap_or(0);
    let modo_cabeceras_fecha = total_cabeceras_fecha_linea >= 3;

    let mut general_lines: Vec<String> = Vec::new();
    let mut capturar_general = true;
    for linea in trimmed.lines() {
        let lt = linea.trim();
        if lt.is_empty() {
            continue;
        }
        if es_linea_tabla_pipes(lt)
            || es_encabezado_fecha_seccion(lt)
            || es_limite_seguro_entre_casos(lt, true, false)
            || !cuis_largos_de_texto(lt).is_empty()
            || general_lines.len() >= 3
        {
            capturar_general = false;
        }
        if !capturar_general {
            break;
        }
        let cur_gen_len: usize = general_lines.iter().map(|s| s.chars().count() + 1).sum();
        if cur_gen_len + lt.chars().count() <= 320 {
            general_lines.push(lt.to_string());
        } else {
            break;
        }
    }
    let excluye_uri_doc = es_nota_exclusion_turnos_uri(trimmed);
    if excluye_uri_doc {
        general_lines.push("Nota del documento: Los turnos URI no se incluyen.".to_string());
    }
    let encabezado_general = general_lines.join("\n");

    let mut ventanas: Vec<VentanaDocumento> = Vec::new();
    let mut cur_lines: Vec<&str> = Vec::new();
    let mut cur_chars = 0usize;
    let mut cur_ctx: Option<String> = if excluye_uri_doc {
        Some("Nota del documento: Los turnos URI no se incluyen.".to_string())
    } else {
        None
    };
    let re_compacta_linea = Regex::new(
        r"(?i)^\s*((?:enero|feber(?:er)?o|febrero|m\s*arzo|abril|mayo|junio|julio|agosto|sept\s*iembre|setiembre|oct\s*ubre|nov\s*iembre|dic\s*iembre)\s+\d{1,2})\s*\.-",
    )
    .ok();
    let mut ultimo_encabezado_fecha = String::new();
    let mut ultimo_encabezado_tabla = String::new();
    let mut en_turno_uri_activo = false;
    // (indice en cur_lines, chars antes de ese indice, fecha vigente antes, tabla vigente antes, turno_uri antes)
    let mut ultimo_corte_seguro: Option<(usize, usize, String, String, bool)> = None;
    let mut previa_vacia = true;
    let mut previa_fue_encabezado = false;

    for linea in trimmed.lines() {
        let lt = linea.trim();
        let line_len = linea.chars().count() + 1;
        let es_fecha_sec = es_encabezado_fecha_seccion(lt);
        let es_tabla_hdr = es_encabezado_tabla_linea(lt);
        let es_seguro_aqui = if modo_cabeceras_fecha {
            es_linea_tabla_pipes(lt)
                || ((3..=24).contains(&lt.len())
                    && (lt.chars().all(|c| c == '-')
                        || lt.chars().all(|c| c == '=')
                        || lt.chars().all(|c| c == '*')))
                || re_fecha_cabecera_linea.as_ref().is_some_and(|re| {
                    re.is_match(lt)
                        && (lt.chars().count() >= 25
                            || lt.to_lowercase().contains("hora")
                            || lt.to_lowercase().contains("rad")
                            || lt.to_lowercase().contains("aud")
                            || lt.to_lowercase().contains("juzgado"))
                })
        } else {
            es_limite_seguro_entre_casos(lt, previa_vacia, previa_fue_encabezado)
        };

        let excede_max = !cur_lines.is_empty() && cur_chars + line_len > max_c;
        let corte_fecha_limpio = !cur_lines.is_empty() && cur_chars >= umbral_corte_fecha && es_fecha_sec;

        if corte_fecha_limpio || (excede_max && es_seguro_aqui) {
            let body = cur_lines.join("\n").trim().to_string();
            if !body.is_empty() {
                ventanas.push(VentanaDocumento {
                    texto: body,
                    contexto_encabezados: cur_ctx.take(),
                });
            }
            cur_lines.clear();
            cur_chars = 0;
            ultimo_corte_seguro = None;
            cur_ctx = construir_contexto_ventana(
                &encabezado_general,
                lt,
                &ultimo_encabezado_fecha,
                &ultimo_encabezado_tabla,
                en_turno_uri_activo,
            );
        } else if excede_max {
            // Evitar partir una audiencia narrativa multilínea por la mitad:
            // retroceder al último límite seguro si deja una ventana razonable, o esperar hasta limite_duro_desborde.
            let puede_retroceder = ultimo_corte_seguro.as_ref().is_some_and(|(idx, chars_pref, _, _, _)| {
                *idx > 0 && *chars_pref >= umbral_retroceso && (cur_chars - *chars_pref + line_len) <= max_c
            });
            if puede_retroceder {
                let (cut_idx, _, fecha_corte, tabla_corte, uri_corte) = ultimo_corte_seguro.take().unwrap();
                let prefix = cur_lines[..cut_idx].join("\n").trim().to_string();
                let carried: Vec<&str> = cur_lines[cut_idx..].to_vec();
                if !prefix.is_empty() {
                    ventanas.push(VentanaDocumento {
                        texto: prefix,
                        contexto_encabezados: cur_ctx.take(),
                    });
                }
                let first_carried = carried
                    .iter()
                    .copied()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or(linea);
                cur_ctx = construir_contexto_ventana(
                    &encabezado_general,
                    first_carried,
                    &fecha_corte,
                    &tabla_corte,
                    uri_corte,
                );
                cur_lines = carried;
                cur_chars = cur_lines.iter().map(|l| l.chars().count() + 1).sum();
            } else if cur_chars + line_len > limite_duro_desborde {
                let body = cur_lines.join("\n").trim().to_string();
                if !body.is_empty() {
                    ventanas.push(VentanaDocumento {
                        texto: body,
                        contexto_encabezados: cur_ctx.take(),
                    });
                }
                cur_lines.clear();
                cur_chars = 0;
                ultimo_corte_seguro = None;
                cur_ctx = construir_contexto_ventana(
                    &encabezado_general,
                    lt,
                    &ultimo_encabezado_fecha,
                    &ultimo_encabezado_tabla,
                    en_turno_uri_activo,
                );
            }
        }

        if !cur_lines.is_empty() && es_seguro_aqui {
            ultimo_corte_seguro = Some((
                cur_lines.len(),
                cur_chars,
                ultimo_encabezado_fecha.clone(),
                ultimo_encabezado_tabla.clone(),
                en_turno_uri_activo,
            ));
        }

        cur_lines.push(linea);
        cur_chars += line_len;
        if let Some(fecha_uri) = es_encabezado_turno_uri_seccion(lt) {
            en_turno_uri_activo = true;
            if !fecha_uri.is_empty() {
                ultimo_encabezado_fecha = fecha_uri;
            }
        } else if es_fecha_sec {
            en_turno_uri_activo = false;
            ultimo_encabezado_fecha = lt.to_string();
        } else if let Some(caps) = re_compacta_linea.as_ref().and_then(|re| re.captures(lt)) {
            en_turno_uri_activo = false;
            ultimo_encabezado_fecha = caps[1].trim().to_string();
        }
        if es_tabla_hdr {
            ultimo_encabezado_tabla = lt.to_string();
        }
        previa_vacia = lt.is_empty();
        if !lt.is_empty() {
            previa_fue_encabezado = es_fecha_sec || es_tabla_hdr;
        }
    }

    let ultimo = cur_lines.join("\n").trim().to_string();
    if !ultimo.is_empty() {
        ventanas.push(VentanaDocumento {
            texto: ultimo,
            contexto_encabezados: cur_ctx,
        });
    }
    ventanas
}

fn normalizar_fecha_hora_item_con_referencia(
    mut item: AudienciaPreorganizada,
    hoy: NaiveDate,
) -> AudienciaPreorganizada {
    let principal_norm = recortar_antes_de_observacion(&item.texto_normalizado);
    let principal_fuente = recortar_antes_de_observacion(&item.fuente_literal);

    let f_llm = normalizar_fecha_iso_con_referencia(&item.fecha_orden, hoy);
    let f_norm = normalizar_fecha_iso_con_referencia(principal_norm, hoy);
    let fechas_fuente_exp = extraer_todas_fechas_iso_explicita(principal_fuente);
    let fechas_fuente = extraer_todas_fechas_iso_con_referencia(principal_fuente, hoy);

    let f = if !fechas_fuente_exp.is_empty() {
        if !f_llm.is_empty() && fechas_fuente_exp.contains(&f_llm) {
            f_llm
        } else if !f_norm.is_empty() && fechas_fuente_exp.contains(&f_norm) {
            f_norm
        } else {
            fechas_fuente_exp[0].clone()
        }
    } else if !fechas_fuente.is_empty() {
        if !f_llm.is_empty() && fechas_fuente.contains(&f_llm) {
            f_llm
        } else if !f_norm.is_empty() && fechas_fuente.contains(&f_norm) {
            f_norm
        } else if !f_llm.is_empty()
            && f_llm.get(4..) == fechas_fuente[0].get(4..)
            && extraer_anio_etiquetado(principal_fuente).is_none()
        {
            f_llm
        } else {
            fechas_fuente[0].clone()
        }
    } else if !f_llm.is_empty() {
        f_llm
    } else {
        f_norm
    };

    let fuente_por_fijar = principal_fuente.to_lowercase().contains("por fijar");
    let norm_por_fijar = principal_norm.to_lowercase().contains("por fijar");
    let h_fuente = normalizar_hora_24(principal_fuente);
    let h_llm = normalizar_hora_24(&item.hora_orden);
    let h_norm = normalizar_hora_24(principal_norm);

    let h = if fuente_por_fijar {
        String::new()
    } else if !h_fuente.is_empty() {
        h_fuente
    } else if norm_por_fijar {
        String::new()
    } else if !h_llm.is_empty() {
        h_llm
    } else {
        h_norm
    };

    item.fecha_orden = f;
    item.hora_orden = h;
    item
}

#[cfg(test)]
fn normalizar_fecha_hora_item(item: AudienciaPreorganizada) -> AudienciaPreorganizada {
    normalizar_fecha_hora_item_con_referencia(item, Local::now().date_naive())
}

#[cfg(test)]
fn ordenar_items_cronologicamente(mut items: Vec<AudienciaPreorganizada>) -> Vec<AudienciaPreorganizada> {
    items = items
        .into_iter()
        .map(normalizar_fecha_hora_item)
        .collect();
    items.sort_by(|a, b| {
        a.fecha_orden
            .is_empty()
            .cmp(&b.fecha_orden.is_empty())
            .then_with(|| a.fecha_orden.cmp(&b.fecha_orden))
            .then_with(|| a.hora_orden.is_empty().cmp(&b.hora_orden.is_empty()))
            .then_with(|| a.hora_orden.cmp(&b.hora_orden))
    });
    items
}

fn es_encabezado_agregado_estricto(linea: &str) -> bool {
    let t = linea.trim();
    if Regex::new(r"(?i)^porcentaje\s*\(\s*%\s*\)(?:\s*[:|]|$)")
        .ok()
        .is_some_and(|re| re.is_match(t))
    {
        return true;
    }
    let norm = normalizar_texto_sin_tildes(t)
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    Regex::new(
        r"^(?:\d{1,2}(?:\.\d{1,2})?\.?\s+)?(?:total(?:\s+de)?\s+(?:audiencias|diligencias|casos|registros)\b|indicador\s+procesal\b|cantidad\s+de\s+diligencias\b|resumen\s+ejecutivo\b|conclusiones\s+y\s+diagnostico\b|prevalencia\s+de\s+obstaculos\b)",
    )
    .ok()
    .is_some_and(|re| re.is_match(&norm))
}

fn es_encabezado_metrica_kpi(linea: &str) -> bool {
    let norm = normalizar_texto_sin_tildes(linea)
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    Regex::new(
        r"^(?:porcentaje\s+de\s+(?:audiencias|diligencias|cumplimiento|efectividad)\b|audiencias\s+realizadas\s+cumplidas\b|no\s+realizadas\s+por\s+(?:causa|otras\s+causas)\b)",
    )
    .ok()
    .is_some_and(|re| re.is_match(&norm))
}

fn es_encabezado_resumen_kpi_positivo(linea: &str) -> bool {
    es_encabezado_agregado_estricto(linea) || es_encabezado_metrica_kpi(linea)
}

fn es_fila_resumen_sin_audiencia(texto: &str) -> bool {
    let t = texto.trim();
    if t.is_empty() || !extraer_numeros_radicado(t).is_empty() {
        return false;
    }
    let norm = normalizar_texto_sin_tildes(t)
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if norm.contains("radicado")
        || norm.contains("procesado")
        || norm.contains("seguido contra")
        || norm.contains(" contra ")
    {
        return false;
    }
    let multi_con_caso = t
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .skip(1)
        .any(|l| parece_parrafo_caso_judicial(l) && !es_encabezado_resumen_kpi_positivo(l));
    if !multi_con_caso && es_encabezado_agregado_estricto(t) {
        return true;
    }
    let tiene_audiencia_singular = norm
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| w == "audiencia");
    let parece_tipo_audiencia = tiene_audiencia_singular
        || norm.contains("juicio oral")
        || norm.contains("preparatoria")
        || norm.contains("imputacion")
        || norm.contains("acusacion")
        || norm.contains("legalizacion")
        || norm.contains("preacuerdo")
        || norm.contains("principio de oportunidad")
        || norm.contains("vencimiento de terminos");
    if parece_tipo_audiencia {
        return false;
    }
    if !multi_con_caso && es_encabezado_metrica_kpi(t) {
        return true;
    }
    let low_raw = t.to_lowercase();
    !t.contains('\n')
        && t.contains('|')
        && t.contains('%')
        && (norm.contains("indicador procesal")
            || norm.contains("cantidad de diligencias")
            || norm.contains("total de audiencias")
            || norm.contains("no realizadas por causa")
            || norm.contains("no realizadas por otras causas")
            || norm.contains("audiencias realizadas cumplidas")
            || low_raw.contains("porcentaje (%)")
            || low_raw.contains("porcentaje(%)"))
}

/// Guardias positivas de conservación de audiencias reales. Evalúa las reglas que dependen
/// de puntuación (`:`, `-`, `/`) sobre el texto con puntuación intacta tras quitar tildes,
/// y las reglas léxicas sobre texto con espacios colapsados.
fn texto_tiene_senales_audiencia_real(texto: &str) -> bool {
    let t = texto.trim();
    if t.is_empty() {
        return false;
    }

    if !extraer_numeros_radicado(t).is_empty() {
        return true;
    }

    let low_punt = crate::aprendizaje::quitar_tildes(&t.to_lowercase());
    let norm = normalizar_texto_sin_tildes(t)
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    let tiene_radicado_corto = Regex::new(
        r"(?i)\b(?:19|20)\d{2}[-/]\d{3,6}\b|\bradicado\s*(?:no\.?|n°|n\.°|#|:)\s*\d",
    )
    .ok()
    .is_some_and(|re| re.is_match(&low_punt));
    if tiene_radicado_corto {
        return true;
    }

    let tiene_despacho_concreto = Regex::new(
        r"(?i)\bjuzgado\s+(?:\d{1,3}|primero|segundo|tercero|cuarto|quinto|sexto|septimo|octavo|noveno|decimo|promiscuo\s+municipal\s+de)\b|\bj(?:\d{1,3}|pm)[a-z]{1,8}\d{0,2}\b|\btribunal\s+(?:superior|penal)\b|\b\d{1,3}\s*cto(?:ezado)?\b|\b\d{1,3}\s*ezado\b|\bsala\s+penal\s+t\s+superior\b|\b\d{1,3}\s+ambulante\s+(?:de\s+)?c\s+de\s+g\b",
    )
    .ok()
    .is_some_and(|re| re.is_match(&norm));
    if tiene_despacho_concreto {
        return true;
    }

    let tiene_parte_punt = Regex::new(
        r"(?i)\b(?:procesado|imputado|acusado|indiciado|usuario)\s*[:\-]",
    )
    .ok()
    .is_some_and(|re| re.is_match(&low_punt));
    let tiene_parte_espacio = Regex::new(
        r"(?i)\bseguido\s+contra\b|\ben\s+contra\s+de\b|\bcontra\s+(?:el|la)\s+(?:senor|senora)\b",
    )
    .ok()
    .is_some_and(|re| re.is_match(&norm));
    let tiene_parte_nombre_cap =
        Regex::new(r"\b(?:[Pp]rocesad[oa]|[Ii]mputad[oa]|[Aa]cusad[oa])\s+\p{Lu}\p{L}{2,}")
            .ok()
            .is_some_and(|re| re.is_match(t));
    if tiene_parte_punt || tiene_parte_espacio || tiene_parte_nombre_cap {
        return true;
    }

    let tiene_resultado_singular = [
        "se realizo",
        "no se realizo",
        "fue realizada",
        "no fue realizada",
        "fracaso",
        "se aplazo",
        "se suspendio",
        "se llevo a cabo",
        "se instalo",
        "reprogramada para el",
        "reprogramado para el",
        "nueva fecha para el",
    ]
    .iter()
    .any(|kw| norm.contains(kw));
    if tiene_resultado_singular {
        return true;
    }

    let tiene_tipo_concreto = Regex::new(
        r"(?i)\baudiencia\s+(?:de\s+)?(?:juicio\s+oral|acusacion|imputacion|preparatoria|legalizacion|preclusion|concentrada|preacuerdo|sentencia|preliminar|lectura\s+de\s+fallo|sentido\s+del?\s+fallo)\b",
    )
    .ok()
    .is_some_and(|re| re.is_match(&norm));
    let tiene_estado_concreto = Regex::new(
        r"(?i)\b(?:realizada|no\s+realizada|aplazada|suspendida|pendiente|reprogramada|fallida|instalada)\b",
    )
    .ok()
    .is_some_and(|re| re.is_match(&norm));
    tiene_tipo_concreto && tiene_estado_concreto
}

/// Detector positivo estricto para títulos de informe, introducciones metodológicas y
/// conclusiones estadísticas agregadas que no representan una audiencia individual.
/// Respeta la invariante de conservación: ante cualquier señal de audiencia real, retorna `false`.
fn es_texto_narrativo_informe_sin_audiencia(texto: &str) -> bool {
    let t = texto.trim();
    if t.is_empty() || texto_tiene_senales_audiencia_real(t) {
        return false;
    }
    let low_punt = crate::aprendizaje::quitar_tildes(&t.to_lowercase())
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let norm = normalizar_texto_sin_tildes(t)
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    const PATRONES_PROSA_INFORME: &[&str] = &[
        "relacion cronologica completa de audiencias",
        "seguimiento detallado de actuaciones penales",
        "resumen ejecutivo de gestion",
        "el presente informe consolida",
        "metricas globales obtenidas",
        "relacion detallada de audiencias en orden cronologico",
        "cada registro especifica la hora de citacion",
        "prevalencia de obstaculos tecnicos",
        "conclusiones del informe",
        "conclusion general",
        "analisis consolidado",
        "hallazgos principales",
        "recomendaciones finales",
        "oportuna representacion de la defensoria publica",
    ];
    if PATRONES_PROSA_INFORME.iter().any(|p| norm.contains(p)) {
        return true;
    }

    let encabezado_analitico = Regex::new(
        r"(?i)^(?:fecha\s*:[^|\n]+\|\s*)?(?:\d{1,2}\.\s+)?(?:prevalencia|analisis|conclusion|conclusiones|resumen|balance|estadisticas|indicadores|hallazgos|recomendaciones)\b",
    )
    .ok()
    .is_some_and(|re| re.is_match(&low_punt));
    encabezado_analitico
        && (low_punt.contains('%')
            || norm.contains("por ciento")
            || norm.contains("totalidad de las diligencias")
            || norm.contains("en terminos generales")
            || norm.contains("presente informe"))
}

fn es_bloque_omitible_en_ventana(
    seg: &str,
    ejemplos_no_audiencia: &[EjemploNoAudiencia],
) -> bool {
    es_marcador_actividad_no_audiencia(seg)
        || es_fila_listado_sin_actuacion(seg)
        || es_fila_resumen_sin_audiencia(seg)
        || es_gestion_contacto_sin_audiencia(seg)
        || es_texto_narrativo_informe_sin_audiencia(seg)
        || (!texto_tiene_senales_audiencia_real(seg)
            && coincide_con_ejemplo_no_audiencia(seg, ejemplos_no_audiencia))
}

fn construir_lineas_digitos_ventana(texto_ventana: &str) -> (Vec<String>, Vec<String>) {
    let cuis_ventana = extraer_numeros_radicado(texto_ventana);
    let lineas_digitos: Vec<String> = texto_ventana
        .lines()
        .map(|l| l.chars().filter(|c| c.is_ascii_digit()).collect::<String>())
        .filter(|d| !d.is_empty())
        .collect();
    (cuis_ventana, lineas_digitos)
}

fn radicado_valido_en_ventana(
    r: &str,
    cuis_ventana: &[String],
    lineas_digitos: &[String],
) -> bool {
    if r.len() < 15 {
        return true;
    }
    if cuis_ventana
        .iter()
        .any(|cv| equiv_cui(cv, r) || cv.contains(r) || r.contains(cv))
    {
        return true;
    }
    lineas_digitos.iter().any(|l| l.contains(r))
}

fn texto_tiene_cui_alucinado(
    texto: &str,
    cuis_ventana: &[String],
    lineas_digitos: &[String],
) -> bool {
    extraer_numeros_radicado(texto)
        .into_iter()
        .any(|r| r.len() >= 15 && !radicado_valido_en_ventana(&r, cuis_ventana, lineas_digitos))
}

fn extraer_fecha_desde_contexto(contexto: Option<&str>) -> Option<String> {
    contexto.and_then(|ctx| {
        ctx.lines().find_map(|l| {
            l.trim()
                .strip_prefix("Fecha de sección vigente:")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
    })
}

fn extraer_columnas_desde_contexto(contexto: Option<&str>) -> Option<String> {
    contexto.and_then(|ctx| {
        ctx.lines().find_map(|l| {
            l.trim()
                .strip_prefix("Columnas de tabla vigentes:")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
    })
}

fn extraer_anio_desde_contexto(contexto: Option<&str>) -> Option<String> {
    let ctx = contexto?;
    Regex::new(r"\b(20\d{2})\b")
        .ok()
        .and_then(|re| re.find(ctx))
        .map(|m| m.as_str().to_string())
}

fn texto_respaldo_con_contexto(ventana: &VentanaDocumento) -> String {
    let mut partes: Vec<String> = Vec::new();
    let primera_no_vacia = ventana
        .texto
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("");
    let fecha_ctx = extraer_fecha_desde_contexto(ventana.contexto_encabezados.as_deref());
    let cols_ctx = extraer_columnas_desde_contexto(ventana.contexto_encabezados.as_deref());

    if let Some(f) = fecha_ctx {
        if !es_encabezado_fecha_seccion(primera_no_vacia) {
            partes.push(f);
        }
    } else if let Some(anio) = extraer_anio_desde_contexto(ventana.contexto_encabezados.as_deref()) {
        partes.push(format!("Año documento: {}", anio));
    }
    if let Some(cols) = cols_ctx {
        if es_linea_tabla_pipes(primera_no_vacia) && !es_encabezado_tabla_linea(primera_no_vacia) {
            partes.push(cols);
        }
    }
    partes.push(ventana.texto.clone());
    partes.join("\n")
}

fn enriquecer_fragmento_con_contexto(
    frag: &str,
    fecha_vigente: Option<&str>,
    contexto: Option<&str>,
) -> String {
    let t = frag.trim();
    if t.is_empty() {
        return String::new();
    }
    let principal = recortar_antes_de_observacion(t);
    let tiene_fecha_completa = !normalizar_fecha_iso_explicita(principal).is_empty();
    if tiene_fecha_completa {
        return t.to_string();
    }

    let fecha_pref = fecha_vigente
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| extraer_fecha_desde_contexto(contexto));

    // Si el caso ya trae su propio día y mes (ej. "El 19 de noviembre..."),
    // NO anteponer una fecha distinta de sección: heredar únicamente el año faltante.
    if extraer_dia_mes_sin_anio(principal).is_some() {
        let anio = fecha_pref
            .as_deref()
            .and_then(|f| extraer_anio_desde_contexto(Some(f)))
            .or_else(|| extraer_anio_desde_contexto(contexto));
        if let Some(anio) = anio {
            if extraer_anio_etiquetado(principal).is_none() {
                return format!("Año: {} | {}", anio, t);
            }
        }
        return t.to_string();
    }

    if let Some(f) = fecha_pref {
        let f_norm = normalizar_texto_sin_tildes(&f).to_lowercase();
        let t_norm = normalizar_texto_sin_tildes(t).to_lowercase();
        if !t_norm.contains(&f_norm) {
            return format!("Fecha: {} | {}", f, t);
        }
    } else if let Some(anio) = extraer_anio_desde_contexto(contexto) {
        if extraer_anio_etiquetado(t).is_none() {
            return format!("Año: {} | {}", anio, t);
        }
    }
    t.to_string()
}

fn segmentar_ventana_determinista_con_fechas(ventana: &VentanaDocumento) -> Vec<String> {
    let ctx_fecha_inicial = extraer_fecha_desde_contexto(ventana.contexto_encabezados.as_deref());
    let cols_ctx = extraer_columnas_desde_contexto(ventana.contexto_encabezados.as_deref());

    // Agrupar líneas por encabezado de fecha de sección para que cada tabla/bloque herede su fecha exacta
    let mut bloques: Vec<(Option<String>, Vec<String>)> = Vec::new();
    let mut fecha_actual = ctx_fecha_inicial.clone();
    let mut cur_lines: Vec<String> = Vec::new();

    for linea in ventana.texto.lines() {
        let lt = linea.trim();
        if es_encabezado_fecha_seccion(lt) {
            if !cur_lines.is_empty() {
                bloques.push((fecha_actual.clone(), std::mem::take(&mut cur_lines)));
            }
            fecha_actual = Some(lt.to_string());
        } else {
            cur_lines.push(linea.to_string());
        }
    }
    if !cur_lines.is_empty() {
        bloques.push((fecha_actual, cur_lines));
    }

    let re_compacta_pref = Regex::new(
        r"(?i)^\s*((?:enero|feber(?:er)?o|febrero|m\s*arzo|abril|mayo|junio|julio|agosto|sept\s*iembre|setiembre|oct\s*ubre|nov\s*iembre|dic\s*iembre)\s+\d{1,2})\s*\.-",
    )
    .ok();
    let re_inicio_fecha_propia = Regex::new(
        r"(?i)^\s*(?:\d{1,2}\s*[-/]\s*\d{1,2}|(?:el\s+d[ií]a\s+)?\d{1,2}\s+de\s+(?:enero|feber(?:er)?o|febrero|m\s*arzo|abril|mayo|junio|julio|agosto|sept\s*iembre|setiembre|oct\s*ubre|nov\s*iembre|dic\s*iembre))",
    )
    .ok();
    let hoy = Local::now().date_naive();
    let mut uri_heredado_ctx = ventana
        .contexto_encabezados
        .as_deref()
        .is_some_and(|c| c.contains("Sección vigente al inicio de ventana: TURNO URI"));
    let mut salida = Vec::new();
    for (fecha_sec, mut lineas) in bloques {
        if fecha_sec.is_some() && fecha_sec != ctx_fecha_inicial {
            uri_heredado_ctx = false;
        }
        if let Some(ref cols) = cols_ctx {
            let primera = lineas.iter().find(|l| !l.trim().is_empty()).map(String::as_str).unwrap_or("");
            if es_linea_tabla_pipes(primera) && !es_encabezado_tabla_linea(primera) {
                lineas.insert(0, cols.clone());
            }
        }
        let sub_txt = lineas.join("\n");
        let excluye_uri = ventana
            .contexto_encabezados
            .as_deref()
            .is_some_and(|c| c.contains("Los turnos URI no se incluyen"))
            || es_nota_exclusion_turnos_uri(&ventana.texto);
        let mut en_seccion_uri = uri_heredado_ctx
            || fecha_sec
                .as_deref()
                .is_some_and(|f| es_encabezado_turno_uri_seccion(f).is_some());
        let mut fecha_compacta_activa: Option<String> = None;
        for seg in segmentar_casos_determinista(&sub_txt) {
            if let Some(fecha_uri) = es_encabezado_turno_uri_seccion(&seg) {
                if !fecha_uri.is_empty() {
                    fecha_compacta_activa = Some(fecha_uri);
                }
                en_seccion_uri = true;
                continue;
            }
            if re_compacta_pref.as_ref().is_some_and(|re| re.is_match(&seg)) {
                en_seccion_uri = false;
            }
            if excluye_uri && en_seccion_uri {
                continue;
            }
            if es_marcador_actividad_no_audiencia(&seg)
                || es_fila_listado_sin_actuacion(&seg)
                || es_fila_resumen_sin_audiencia(&seg)
            {
                continue;
            }
            if let Some(caps) = re_compacta_pref.as_ref().and_then(|re| re.captures(&seg)) {
                fecha_compacta_activa = Some(caps[1].to_string());
            } else if re_inicio_fecha_propia
                .as_ref()
                .is_some_and(|re| re.is_match(&seg))
                && !normalizar_fecha_iso_con_referencia(recortar_antes_de_observacion(&seg), hoy)
                    .is_empty()
            {
                fecha_compacta_activa = None;
            }
            let fecha_heredada = fecha_compacta_activa.as_deref().or(fecha_sec.as_deref());
            let enriquecido = enriquecer_fragmento_con_contexto(
                &seg,
                fecha_heredada,
                ventana.contexto_encabezados.as_deref(),
            );
            if enriquecido.chars().count() >= 16 {
                salida.push(enriquecido);
            }
        }
        uri_heredado_ctx = en_seccion_uri;
    }
    salida
}

fn tokens_significativos_comparacion(texto: &str) -> BTreeSet<String> {
    let norm = normalizar_texto_sin_tildes(texto).to_lowercase();
    norm.split_whitespace()
        .filter(|w| w.chars().count() >= 4)
        .filter(|w| {
            !matches!(
                *w,
                "dentro"
                    | "radicado"
                    | "fecha"
                    | "ante"
                    | "juzgado"
                    | "despacho"
                    | "hora"
                    | "llevo"
                    | "cabo"
                    | "audiencia"
                    | "cual"
                    | "realizada"
                    | "como"
                    | "observacion"
                    | "proceso"
                    | "delito"
                    | "estado"
                    | "para"
            )
        })
        .map(str::to_string)
        .collect()
}

fn cuis_largos_de_texto(texto: &str) -> Vec<String> {
    extraer_numeros_radicado(texto)
        .into_iter()
        .filter(|r| r.len() >= 15)
        .collect()
}

fn comparten_cui_largo(a: &[String], b: &[String]) -> bool {
    a.iter().any(|ca| {
        b.iter()
            .any(|cb| equiv_cui(ca, cb) || ca.contains(cb) || cb.contains(ca))
    })
}

fn recortar_antes_de_cruce_otra_audiencia(texto: &str) -> &str {
    if let Ok(re_cruce) = Regex::new(
        r"(?i)(?:\b(?:porque\s+estaba\s+en|por\s+cruce\s+con|cruce\s+con|se\s+cruz[oó]\s+con|atendiendo\s+audiencia|en\s+otra\s+audiencia)\b|\(\s*cui\s*matriz|\b(?:rad(?:icado)?\.?\s*matriz|cui\s*matriz|proceso\s+matriz)\b)",
    ) {
        if let Some(m) = re_cruce.find(texto) {
            if m.start() >= 25 && texto.is_char_boundary(m.start()) {
                let prefijo = texto[..m.start()].trim();
                if !cuis_largos_de_texto(prefijo).is_empty() {
                    return prefijo;
                }
            }
        }
    }
    texto
}

fn cuis_unicos_de_texto(texto: &str) -> Vec<String> {
    let mut unicos: Vec<String> = Vec::new();
    for cui in cuis_largos_de_texto(texto) {
        if !unicos.iter().any(|u| equiv_cui(u, &cui) || u.contains(&cui) || cui.contains(u)) {
            unicos.push(cui);
        }
    }
    unicos
}

fn es_segmento_multi_audiencia_para_item(
    seg: &str,
    cuis_item: &[String],
    fuente_item: &str,
    hoy: NaiveDate,
) -> bool {
    let cuis_unicos = cuis_unicos_de_texto(recortar_antes_de_cruce_otra_audiencia(seg));
    if !seg.contains('\n') && es_linea_tabla_pipes(seg) && cuis_unicos.len() <= 1 {
        return false;
    }
    if cuis_unicos.len() >= 2 {
        if cuis_item.is_empty() {
            return true;
        }
        if cuis_unicos
            .iter()
            .any(|c| !comparten_cui_largo(std::slice::from_ref(c), cuis_item))
        {
            return true;
        }
    }
    // Caso narrativo sin CUIs: múltiples fechas explícitas distintas dentro de un bloque largo
    // cuando la cita del modelo ya es una subcadena literal más acotada de ese bloque.
    if cuis_unicos.is_empty()
        && seg.chars().count() >= 180
        && !fuente_item.trim().is_empty()
        && fuente_item.chars().count() * 3 < seg.chars().count() * 2
        && es_subcadena_literal_de_ventana(fuente_item, seg)
    {
        let mut fechas_distintas = BTreeSet::new();
        for parte in seg.split(['.', '\n', ';']) {
            let f = normalizar_fecha_iso_con_referencia(parte, hoy);
            if !f.is_empty() {
                fechas_distintas.insert(f);
            }
        }
        if fechas_distintas.len() >= 2 {
            return true;
        }
    }
    false
}

fn numeros_cortos_radicado(texto: &str) -> Vec<String> {
    extraer_numeros_radicado(texto)
        .into_iter()
        .filter(|r| (6..15).contains(&r.len()))
        .collect()
}

fn cuis_principales_de_item(item: &AudienciaPreorganizada) -> Vec<String> {
    let principal = recortar_antes_de_cruce_otra_audiencia(recortar_antes_de_observacion(
        &item.texto_normalizado,
    ));
    let mut cuis = cuis_largos_de_texto(principal);
    if cuis.is_empty() && !item.fuente_literal.trim().is_empty() {
        cuis = cuis_largos_de_texto(recortar_antes_de_cruce_otra_audiencia(&item.fuente_literal));
    }
    cuis
}

fn desambiguar_candidatos_fuente<'a>(
    cands: &[&'a str],
    item: &AudienciaPreorganizada,
) -> Option<&'a str> {
    if cands.is_empty() {
        return None;
    }
    if cands.len() == 1 {
        return Some(cands[0]);
    }
    let norm_fuente = normalizar_texto_sin_tildes(&item.fuente_literal)
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if norm_fuente.chars().count() >= 12 {
        let por_fuente: Vec<&'a str> = cands
            .iter()
            .copied()
            .filter(|c| {
                let nc = normalizar_texto_sin_tildes(c)
                    .to_lowercase()
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                nc.contains(&norm_fuente) || norm_fuente.contains(&nc)
            })
            .collect();
        if por_fuente.len() == 1 {
            return Some(por_fuente[0]);
        }
    }

    let toks_item = tokens_significativos_comparacion(&item.texto_normalizado);
    if toks_item.len() < 2 {
        return None;
    }
    let mut mejor_score = 0usize;
    let mut segundo_score = 0usize;
    let mut mejor_cand: Option<&'a str> = None;
    for &c in cands {
        let toks_c = tokens_significativos_comparacion(c);
        let score = toks_item.intersection(&toks_c).count();
        if score > mejor_score {
            segundo_score = mejor_score;
            mejor_score = score;
            mejor_cand = Some(c);
        } else if score > segundo_score {
            segundo_score = score;
        }
    }
    if mejor_score >= 2 && mejor_score > segundo_score {
        mejor_cand
    } else {
        None
    }
}

fn buscar_segmento_fuente_para_item<'a>(
    item: &AudienciaPreorganizada,
    segs_ventana: &'a [String],
    hoy: NaiveDate,
) -> Option<&'a str> {
    let cuis_item = cuis_principales_de_item(item);
    let principal_norm = recortar_antes_de_observacion(&item.texto_normalizado);
    let fecha_item = {
        let f = normalizar_fecha_iso_con_referencia(&item.fecha_orden, hoy);
        if f.is_empty() {
            normalizar_fecha_iso_con_referencia(principal_norm, hoy)
        } else {
            f
        }
    };
    let hora_item = {
        let h = normalizar_hora_24(&item.hora_orden);
        if h.is_empty() {
            normalizar_hora_24(principal_norm)
        } else {
            h
        }
    };

    if !cuis_item.is_empty() {
        let mut candidatos_cui: Vec<(&'a str, Vec<String>, Vec<String>)> = Vec::new();
        for seg in segs_ventana {
            if es_segmento_multi_audiencia_para_item(seg, &cuis_item, &item.fuente_literal, hoy) {
                continue;
            }
            let cuis_seg = cuis_largos_de_texto(recortar_antes_de_cruce_otra_audiencia(seg));
            if comparten_cui_largo(&cuis_item, &cuis_seg) {
                let p_seg = recortar_antes_de_observacion(seg);
                let f_seg = extraer_todas_fechas_iso_con_referencia(p_seg, hoy);
                let h_seg = extraer_todas_horas_24(p_seg);
                candidatos_cui.push((seg.as_str(), f_seg, h_seg));
            }
        }
        if !candidatos_cui.is_empty() {
            // 1) Coincidencia exacta CUI + fecha + hora
            if !fecha_item.is_empty() && !hora_item.is_empty() {
                let compat_fh: Vec<&'a str> = candidatos_cui
                    .iter()
                    .filter(|(_, f_seg, h_seg)| f_seg.contains(&fecha_item) && h_seg.contains(&hora_item))
                    .map(|(s, _, _)| *s)
                    .collect();
                if !compat_fh.is_empty() {
                    return desambiguar_candidatos_fuente(&compat_fh, item);
                }
            }
            // 2) Coincidencia exacta CUI + fecha
            if !fecha_item.is_empty() {
                let compat_f: Vec<&'a str> = candidatos_cui
                    .iter()
                    .filter(|(_, f_seg, _)| f_seg.contains(&fecha_item))
                    .map(|(s, _, _)| *s)
                    .collect();
                if !compat_f.is_empty() {
                    return desambiguar_candidatos_fuente(&compat_f, item);
                }
                // 3) Si el segmento no trae fecha, o si solo existe 1 registro con ese CUI
                // en toda la ventana (permite atrapar alucinación de fecha en un CUI único)
                let compat_sin_fecha: Vec<&'a str> = candidatos_cui
                    .iter()
                    .filter(|(_, f_seg, _)| f_seg.is_empty())
                    .map(|(s, _, _)| *s)
                    .collect();
                if !compat_sin_fecha.is_empty() {
                    return desambiguar_candidatos_fuente(&compat_sin_fecha, item);
                }
                if candidatos_cui.len() == 1 {
                    return Some(candidatos_cui[0].0);
                }
                return None;
            }
            // Sin fecha en el item: usar hora si coincide o candidato único con ese CUI
            if !hora_item.is_empty() {
                let compat_h: Vec<&'a str> = candidatos_cui
                    .iter()
                    .filter(|(_, _, h_seg)| h_seg.contains(&hora_item))
                    .map(|(s, _, _)| *s)
                    .collect();
                if !compat_h.is_empty() {
                    return desambiguar_candidatos_fuente(&compat_h, item);
                }
            }
            if candidatos_cui.len() == 1 {
                return Some(candidatos_cui[0].0);
            }
            return None;
        }
    }

    let toks_item = tokens_significativos_comparacion(&item.texto_normalizado);
    let nums_cortos_item = numeros_cortos_radicado(&format!(
        "{} {}",
        item.texto_normalizado, item.fuente_literal
    ));
    if toks_item.len() < 2 && nums_cortos_item.is_empty() {
        return None;
    }
    segs_ventana
        .iter()
        .filter_map(|seg| {
            if es_segmento_multi_audiencia_para_item(seg, &cuis_item, &item.fuente_literal, hoy) {
                return None;
            }
            let cuis_seg = cuis_largos_de_texto(recortar_antes_de_cruce_otra_audiencia(seg));
            if !cuis_item.is_empty() && !cuis_seg.is_empty() && !comparten_cui_largo(&cuis_item, &cuis_seg) {
                return None;
            }
            let fechas_seg =
                extraer_todas_fechas_iso_con_referencia(recortar_antes_de_observacion(seg), hoy);
            if !fecha_item.is_empty() && !fechas_seg.is_empty() && !fechas_seg.contains(&fecha_item) {
                return None;
            }
            let toks_seg = tokens_significativos_comparacion(seg);
            let comun = toks_item.intersection(&toks_seg).count();
            let nums_cortos_seg = numeros_cortos_radicado(seg);
            let comparte_corto = nums_cortos_item
                .iter()
                .any(|na| nums_cortos_seg.iter().any(|nb| equiv_cui(na, nb)));
            let puntaje = comun + if comparte_corto { 4 } else { 0 };
            if puntaje >= 2 {
                Some((puntaje, seg.as_str()))
            } else {
                None
            }
        })
        .max_by_key(|(c, _)| *c)
        .map(|(_, s)| s)
}

fn colapsar_espacios_min(texto: &str) -> String {
    normalizar_texto_sin_tildes(texto)
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn quitar_prefijo_contexto(texto: &str) -> &str {
    let nucleo = texto.trim();
    if let Some(rest) = nucleo
        .strip_prefix("Fecha:")
        .or_else(|| nucleo.strip_prefix("Año:"))
        .or_else(|| nucleo.strip_prefix("Ano:"))
    {
        if let Some((_, after)) = rest.split_once('|') {
            return after.trim();
        }
    }
    nucleo
}

fn quitar_prefijo_fecha_heredada_llm(texto: &str) -> &str {
    let nucleo = quitar_prefijo_contexto(texto).trim();
    if let Ok(re_pref) = Regex::new(
        r"(?i)^(?:(?:lunes|martes|mi[eé]rcoles|jueves|viernes|s[aá]bado|domingo)\s+)?(?:\d{1,2}\s+de\s+(?:enero|feber(?:er)?o|febrero|m\s*arzo|abril|mayo|junio|julio|agosto|sept\s*iembre|setiembre|oct\s*ubre|nov\s*iembre|dic\s*iembre)(?:\s+de\s+20\d{2})?|(?:enero|feber(?:er)?o|febrero|m\s*arzo|abril|mayo|junio|julio|agosto|sept\s*iembre|setiembre|oct\s*ubre|nov\s*iembre|dic\s*iembre)\s+\d{1,2}(?:\s+de\s+20\d{2})?)\s*(?:\.-|[.,;:|–—-]+)\s*",
    ) {
        if let Some(m) = re_pref.find(nucleo) {
            let resto = nucleo[m.end()..].trim();
            if resto.chars().count() >= 20 {
                return resto;
            }
        }
    }
    nucleo
}

fn es_subcadena_literal_de_ventana(fuente: &str, ventana_texto: &str) -> bool {
    let nucleo = quitar_prefijo_contexto(fuente);
    if nucleo.chars().count() < 16 {
        return false;
    }
    let f_norm = colapsar_espacios_min(nucleo);
    let v_norm = colapsar_espacios_min(ventana_texto);
    if f_norm.chars().count() >= 16 && v_norm.contains(&f_norm) {
        return true;
    }
    let sin_fecha = quitar_prefijo_fecha_heredada_llm(nucleo);
    if sin_fecha != nucleo && sin_fecha.chars().count() >= 20 {
        let sf_norm = colapsar_espacios_min(sin_fecha);
        if sf_norm.chars().count() >= 20 && v_norm.contains(&sf_norm) {
            return true;
        }
    }
    false
}

fn expandir_subcadena_literal_en_ventana(
    fuente: &str,
    ventana: &VentanaDocumento,
    cuis_item: &[String],
    hoy: NaiveDate,
) -> String {
    let nucleo_raw = quitar_prefijo_contexto(fuente);
    let v_norm = colapsar_espacios_min(&ventana.texto);
    let nucleo = {
        let nr_norm = colapsar_espacios_min(nucleo_raw);
        if nr_norm.chars().count() >= 16 && v_norm.contains(&nr_norm) {
            nucleo_raw
        } else {
            let sin_f = quitar_prefijo_fecha_heredada_llm(nucleo_raw);
            if sin_f.chars().count() >= 20 && v_norm.contains(&colapsar_espacios_min(sin_f)) {
                sin_f
            } else {
                nucleo_raw
            }
        }
    };
    let f_norm = colapsar_espacios_min(nucleo);
    let primera_linea_nucleo = nucleo
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(colapsar_espacios_min)
        .unwrap_or_default();

    let mut fecha_actual = extraer_fecha_desde_contexto(ventana.contexto_encabezados.as_deref());
    let mut fecha_match_multilinea: Option<String> = None;

    for linea in ventana.texto.lines() {
        let lt = linea.trim();
        if lt.is_empty() {
            continue;
        }
        if es_encabezado_fecha_seccion(lt) {
            fecha_actual = Some(lt.to_string());
            continue;
        }
        let l_norm = colapsar_espacios_min(lt);
        if !f_norm.is_empty() && l_norm.contains(&f_norm) {
            // Si la línea completa pertenece a esta única audiencia (ej. fila tabular o línea corta),
            // usar la línea literal completa para impedir que una cita truncada omita "| No Realizada".
            let base = if !es_segmento_multi_audiencia_para_item(lt, cuis_item, nucleo, hoy)
                && (es_linea_tabla_pipes(lt) || lt.chars().count() <= 360)
            {
                lt
            } else {
                nucleo
            };
            return enriquecer_fragmento_con_contexto(
                base,
                fecha_actual.as_deref(),
                ventana.contexto_encabezados.as_deref(),
            );
        }
        if fecha_match_multilinea.is_none()
            && primera_linea_nucleo.chars().count() >= 12
            && l_norm.contains(&primera_linea_nucleo)
        {
            fecha_match_multilinea = fecha_actual.clone();
        }
    }

    enriquecer_fragmento_con_contexto(
        nucleo,
        fecha_match_multilinea.as_deref(),
        ventana.contexto_encabezados.as_deref(),
    )
}

fn extraer_oracion_literal_para_cui(linea: &str, cui_objetivo: &str) -> Option<String> {
    let mut partes: Vec<&str> = Vec::new();
    let mut inicio = 0usize;
    let bytes = linea.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let es_fin_oracion = bytes[i] == b'.'
            && (i + 1 >= bytes.len()
                || (bytes[i + 1].is_ascii_whitespace()
                    && !linea[..=i].to_lowercase().ends_with("a.m.")
                    && !linea[..=i].to_lowercase().ends_with("p.m.")
                    && !linea[..=i].to_lowercase().ends_with("dr.")
                    && !linea[..=i].to_lowercase().ends_with("dra.")
                    && !linea[..=i].to_lowercase().ends_with("no.")
                    && !linea[..=i].to_lowercase().ends_with("nro.")
                    && !linea[..=i].to_lowercase().ends_with("art.")));
        if es_fin_oracion {
            let trozo = linea[inicio..=i].trim();
            if !trozo.is_empty() {
                partes.push(trozo);
            }
            inicio = i + 1;
        }
        i += 1;
    }
    if inicio < linea.len() {
        let resto = linea[inicio..].trim();
        if !resto.is_empty() {
            partes.push(resto);
        }
    }
    for p in partes {
        let cuis_p = cuis_unicos_de_texto(p);
        let palabras_alfa = p
            .split_whitespace()
            .filter(|w| w.chars().filter(|c| c.is_alphabetic()).count() >= 3)
            .count();
        if cuis_p.len() == 1
            && comparten_cui_largo(&cuis_p, std::slice::from_ref(&cui_objetivo.to_string()))
            && p.chars().count() >= 16
            && palabras_alfa >= 3
        {
            return Some(p.to_string());
        }
    }
    None
}

fn extraer_lineas_literales_de_ventana(
    item: &AudienciaPreorganizada,
    ventana: &VentanaDocumento,
    hoy: NaiveDate,
) -> Option<String> {
    let cuis = cuis_largos_de_texto(&format!("{} {}", item.texto_normalizado, item.fuente_literal));
    if cuis.is_empty() {
        return None;
    }
    let principal_norm = recortar_antes_de_observacion(&item.texto_normalizado);
    let fecha_item = {
        let f = normalizar_fecha_iso_con_referencia(&item.fecha_orden, hoy);
        if f.is_empty() {
            normalizar_fecha_iso_con_referencia(principal_norm, hoy)
        } else {
            f
        }
    };
    let hora_item = {
        let h = normalizar_hora_24(&item.hora_orden);
        if h.is_empty() {
            normalizar_hora_24(principal_norm)
        } else {
            h
        }
    };

    let mut fecha_actual = extraer_fecha_desde_contexto(ventana.contexto_encabezados.as_deref());
    let mut candidatos: Vec<(String, String, String)> = Vec::new();
    for linea in ventana.texto.lines() {
        let lt = linea.trim();
        if lt.is_empty() {
            continue;
        }
        if es_encabezado_fecha_seccion(lt) {
            fecha_actual = Some(lt.to_string());
            continue;
        }
        let cuis_l = cuis_largos_de_texto(lt);
        if !cuis_l.is_empty() && comparten_cui_largo(&cuis, &cuis_l) {
            let base = if es_segmento_multi_audiencia_para_item(lt, &cuis, &item.fuente_literal, hoy) {
                match extraer_oracion_literal_para_cui(lt, &cuis[0]) {
                    Some(oracion) => oracion,
                    None => continue,
                }
            } else {
                lt.to_string()
            };
            let enr = enriquecer_fragmento_con_contexto(
                &base,
                fecha_actual.as_deref(),
                ventana.contexto_encabezados.as_deref(),
            );
            if enr.chars().count() >= 16 {
                let p = recortar_antes_de_observacion(&enr);
                let f = normalizar_fecha_iso_con_referencia(p, hoy);
                let h = normalizar_hora_24(p);
                candidatos.push((enr, f, h));
            }
        }
    }
    if candidatos.is_empty() {
        return None;
    }
    if !fecha_item.is_empty() && !hora_item.is_empty() {
        if let Some((s, _, _)) = candidatos
            .iter()
            .find(|(_, f, h)| f == &fecha_item && h == &hora_item)
        {
            return Some(s.clone());
        }
    }
    if !fecha_item.is_empty() {
        if let Some((s, _, _)) = candidatos.iter().find(|(_, f, _)| f == &fecha_item) {
            return Some(s.clone());
        }
        if let Some((s, _, _)) = candidatos.iter().find(|(_, f, _)| f.is_empty()) {
            return Some(s.clone());
        }
        if candidatos.len() == 1 {
            return Some(candidatos[0].0.clone());
        }
        return None;
    }
    if !hora_item.is_empty() {
        if let Some((s, _, _)) = candidatos.iter().find(|(_, _, h)| h == &hora_item) {
            return Some(s.clone());
        }
    }
    if candidatos.len() == 1 {
        return Some(candidatos[0].0.clone());
    }
    None
}

fn clasificar_realizacion_texto(texto_raw: &str, texto_sin_tildes_low: &str) -> Option<bool> {
    let raw_low = texto_raw.trim().to_lowercase();
    let senal_instalada_clara = texto_sin_tildes_low.contains("se instalo")
        || texto_sin_tildes_low.contains("se instala")
        || texto_sin_tildes_low.contains("instalacion de")
        || texto_sin_tildes_low.contains("declararon")
        || texto_sin_tildes_low.contains("se escucho a")
        || texto_sin_tildes_low.contains("se practicaron")
        || texto_sin_tildes_low.contains("alegatos")
        || texto_sin_tildes_low.contains("sentido de fallo")
        || texto_sin_tildes_low.contains("sentido del fallo")
        || texto_sin_tildes_low.contains("se aplico")
        || texto_sin_tildes_low.contains("se realiza audiencia")
        || texto_sin_tildes_low.contains("se hizo con normalidad")
        || texto_sin_tildes_low.contains("se realizo con normalidad")
        || texto_sin_tildes_low.contains("se otorga libertad")
        || texto_sin_tildes_low.contains("se otorgo libertad")
        || texto_sin_tildes_low.contains("se dio el principio")
        || texto_sin_tildes_low.contains("confirma sentencia");
    let senal_susp_aplaz = texto_sin_tildes_low.contains("suspend")
        || texto_sin_tildes_low.contains("aplaz")
        || texto_sin_tildes_low.contains("fracas");

    if senal_instalada_clara && senal_susp_aplaz {
        return None;
    }

    let es_no = texto_sin_tildes_low.contains("no realizada")
        || texto_sin_tildes_low.contains("no realizado")
        || texto_sin_tildes_low.contains("no fue realizada")
        || texto_sin_tildes_low.contains("no fue realizado")
        || texto_sin_tildes_low.contains("no se realizo")
        || texto_sin_tildes_low.contains("no se ha realizado")
        || texto_sin_tildes_low.contains("no se hizo")
        || texto_sin_tildes_low.contains("no la hice")
        || texto_sin_tildes_low.contains("no se llevo a cabo")
        || texto_sin_tildes_low.contains("sin realizar")
        || texto_sin_tildes_low.contains("no instalada")
        || texto_sin_tildes_low.contains("fracas")
        || texto_sin_tildes_low.contains("aplazad")
        || texto_sin_tildes_low.contains("suspendid")
        || texto_sin_tildes_low.contains("cancelad")
        || Regex::new(r"(?:^|\||,|\bestado\s*:|\brealizada\s*:)\s*no\s*(?:$|\||,|\.)")
            .ok()
            .is_some_and(|re| re.is_match(&raw_low));
    if es_no {
        return Some(false);
    }

    let es_si = senal_instalada_clara
        || Regex::new(
            r"(?:\brealizad[ao]\b|\bse\s+realizo\b|\bse\s+llevo\s+a\s+cabo\b|\binstalada\s+y\s+evacuada\b)",
        )
        .ok()
        .is_some_and(|re| re.is_match(texto_sin_tildes_low))
        || Regex::new(r"(?:^|\||,|\bestado\s*:|\brealizada\s*:)\s*s[ií]\s*(?:$|\||,|\.)")
            .ok()
            .is_some_and(|re| re.is_match(&raw_low));
    if es_si {
        return Some(true);
    }
    None
}

fn fuente_contradice_narracion(texto_norm: &str, fuente_lit: &str, hoy: NaiveDate) -> bool {
    let p_norm = recortar_antes_de_observacion(texto_norm);
    let p_fuente = recortar_antes_de_observacion(fuente_lit);
    let f_norm = normalizar_fecha_iso_con_referencia(p_norm, hoy);
    let fechas_fuente = extraer_todas_fechas_iso_con_referencia(p_fuente, hoy);
    if !f_norm.is_empty() && !fechas_fuente.is_empty() && !fechas_fuente.contains(&f_norm) {
        return true;
    }
    let h_norm = normalizar_hora_24(p_norm);
    let horas_fuente = extraer_todas_horas_24(p_fuente);
    if !h_norm.is_empty() && !horas_fuente.is_empty() && !horas_fuente.contains(&h_norm) {
        return true;
    }
    if p_fuente.to_lowercase().contains("por fijar") && !h_norm.is_empty() {
        return true;
    }

    let n_low = normalizar_texto_sin_tildes(p_norm).to_lowercase();
    let f_low = normalizar_texto_sin_tildes(p_fuente).to_lowercase();
    matches!(
        (
            clasificar_realizacion_texto(p_fuente, &f_low),
            clasificar_realizacion_texto(p_norm, &n_low)
        ),
        (Some(true), Some(false)) | (Some(false), Some(true))
    )
}

fn extraer_bloques_turno_uri_excluidos(ventana: &VentanaDocumento) -> Vec<String> {
    let excluye_uri = ventana
        .contexto_encabezados
        .as_deref()
        .is_some_and(|c| c.contains("Los turnos URI no se incluyen"))
        || es_nota_exclusion_turnos_uri(&ventana.texto);
    if !excluye_uri {
        return Vec::new();
    }
    let re_compacta_pref = Regex::new(
        r"(?i)^\s*(?:enero|feber(?:er)?o|febrero|m\s*arzo|abril|mayo|junio|julio|agosto|sept\s*iembre|setiembre|oct\s*ubre|nov\s*iembre|dic\s*iembre)\s+\d{1,2}\s*\.-",
    )
    .ok();
    let mut en_uri = ventana
        .contexto_encabezados
        .as_deref()
        .is_some_and(|c| c.contains("Sección vigente al inicio de ventana: TURNO URI"));
    let mut excluidos = Vec::new();
    for seg in segmentar_casos_determinista(&ventana.texto) {
        if es_encabezado_turno_uri_seccion(&seg).is_some() {
            en_uri = true;
            continue;
        }
        if re_compacta_pref.as_ref().is_some_and(|re| re.is_match(&seg))
            || es_encabezado_fecha_seccion(&seg)
        {
            en_uri = false;
        }
        if en_uri && !seg.trim().is_empty() {
            excluidos.push(colapsar_espacios_min(&seg));
        }
    }
    excluidos
}

fn validar_y_sanear_preorganizadas(
    items: Vec<AudienciaPreorganizada>,
    ventana: &VentanaDocumento,
    hoy: NaiveDate,
) -> Vec<AudienciaPreorganizada> {
    let (cuis_ventana, lineas_digitos) = construir_lineas_digitos_ventana(&ventana.texto);
    let segs_ventana = segmentar_ventana_determinista_con_fechas(ventana);
    let bloques_uri_excluidos = extraer_bloques_turno_uri_excluidos(ventana);
    let mut salida = Vec::with_capacity(items.len());

    for mut item in items {
        item.texto_normalizado = item.texto_normalizado.trim().to_string();
        item.fuente_literal = item.fuente_literal.trim().to_string();
        if item.texto_normalizado.chars().count() < 16 {
            continue;
        }
        if es_fila_resumen_sin_audiencia(&item.texto_normalizado)
            || es_marcador_actividad_no_audiencia(&item.texto_normalizado)
            || es_fila_listado_sin_actuacion(&item.texto_normalizado)
        {
            continue;
        }
        if !bloques_uri_excluidos.is_empty() {
            let f_col = colapsar_espacios_min(quitar_prefijo_fecha_heredada_llm(&item.fuente_literal));
            let n_col = colapsar_espacios_min(&item.texto_normalizado);
            let cae_en_uri = bloques_uri_excluidos.iter().any(|bu| {
                (f_col.chars().count() >= 18 && (bu.contains(&f_col) || f_col.contains(bu)))
                    || (n_col.chars().count() >= 18 && (bu.contains(&n_col) || n_col.contains(bu)))
            });
            if cae_en_uri {
                continue;
            }
        }

        // La fuente documental SIEMPRE debe provenir del documento real, nunca de texto reescrito por el modelo.
        let cuis_item = cuis_principales_de_item(&item);
        let seg_real = buscar_segmento_fuente_para_item(&item, &segs_ventana, hoy);
        if let Some(seg) = seg_real {
            item.fuente_literal = seg.to_string();
        } else if !texto_tiene_cui_alucinado(&item.fuente_literal, &cuis_ventana, &lineas_digitos)
            && es_subcadena_literal_de_ventana(&item.fuente_literal, &ventana.texto)
        {
            item.fuente_literal =
                expandir_subcadena_literal_en_ventana(&item.fuente_literal, ventana, &cuis_item, hoy);
        } else if let Some(linea_lit) = extraer_lineas_literales_de_ventana(&item, ventana, hoy) {
            item.fuente_literal = linea_lit;
        } else {
            item.fuente_literal.clear();
        }

        let fuente_usable = item.fuente_literal.chars().count() >= 16
            && !texto_tiene_cui_alucinado(&item.fuente_literal, &cuis_ventana, &lineas_digitos);
        if !fuente_usable {
            continue;
        }

        if texto_tiene_cui_alucinado(&item.texto_normalizado, &cuis_ventana, &lineas_digitos)
            || fuente_contradice_narracion(&item.texto_normalizado, &item.fuente_literal, hoy)
        {
            // Impedir que Etapa 1 alucine CUIs o modifique fechas, horas o realización frente al documento real
            item.texto_normalizado = item.fuente_literal.clone();
            item.fecha_orden.clear();
            item.hora_orden.clear();
        }

        salida.push(normalizar_fecha_hora_item_con_referencia(item, hoy));
    }

    salida
}

fn avanzar_cursor_utf8(s: &str, pos: usize) -> usize {
    if pos >= s.len() {
        return s.len();
    }
    let mut p = pos;
    while p < s.len() && !s.is_char_boundary(p) {
        p += 1;
    }
    if let Some(ch) = s[p..].chars().next() {
        p + ch.len_utf8()
    } else {
        s.len()
    }
}

fn construir_mapa_digitos_texto(texto: &str) -> (String, Vec<usize>) {
    let mut digitos = String::new();
    let mut offsets = Vec::new();
    for (byte_idx, ch) in texto.char_indices() {
        if ch.is_ascii_digit() {
            digitos.push(ch);
            offsets.push(byte_idx);
        }
    }
    (digitos, offsets)
}

fn buscar_offset_cui_en_mapa(
    cui_digitos: &str,
    digitos_texto: &str,
    offsets_digitos: &[usize],
    min_byte_offset: usize,
) -> Option<usize> {
    if cui_digitos.len() < 10 || digitos_texto.is_empty() {
        return None;
    }
    let inicio_dig = offsets_digitos.partition_point(|&off| off < min_byte_offset);
    if inicio_dig >= digitos_texto.len() {
        return None;
    }
    let sub = &digitos_texto[inicio_dig..];
    if let Some(rel) = sub.find(cui_digitos) {
        return offsets_digitos.get(inicio_dig + rel).copied();
    }
    let cola_len = cui_digitos.len().min(12);
    let cola = &cui_digitos[cui_digitos.len() - cola_len..];
    if let Some(rel) = sub.find(cola) {
        return offsets_digitos.get(inicio_dig + rel).copied();
    }
    let pref = &cui_digitos[..cola_len];
    sub.find(pref)
        .and_then(|rel| offsets_digitos.get(inicio_dig + rel).copied())
}

fn estimar_offset_en_ventana(
    texto_ventana_low: &str,
    digitos_ventana: &str,
    offsets_digitos: &[usize],
    item: &AudienciaPreorganizada,
) -> usize {
    let nucleo_fuente = quitar_prefijo_contexto(&item.fuente_literal);
    let fuente_col = colapsar_espacios_min(nucleo_fuente);
    if fuente_col.chars().count() >= 16 {
        let pref: String = fuente_col.chars().take(48).collect();
        if let Some(pos) = texto_ventana_low.find(&pref) {
            return pos;
        }
        let pref_corto: String = fuente_col.chars().take(24).collect();
        if pref_corto.chars().count() >= 16 {
            if let Some(pos) = texto_ventana_low.find(&pref_corto) {
                return pos;
            }
        }
    }
    for cui in cuis_largos_de_texto(&format!("{} {}", item.fuente_literal, item.texto_normalizado)) {
        if let Some(pos) = buscar_offset_cui_en_mapa(&cui, digitos_ventana, offsets_digitos, 0) {
            return pos;
        }
    }
    let mut toks: Vec<String> = tokens_significativos_comparacion(&item.texto_normalizado)
        .into_iter()
        .filter(|t| t.chars().count() >= 6)
        .collect();
    toks.sort_by(|a, b| b.chars().count().cmp(&a.chars().count()).then_with(|| a.cmp(b)));
    for tok in toks {
        if let Some(pos) = texto_ventana_low.find(&tok) {
            return pos;
        }
    }
    usize::MAX
}

fn estimar_offsets_segmentos(
    v_low: &str,
    digitos_ventana: &str,
    offsets_digitos: &[usize],
    segs: &[String],
) -> Vec<usize> {
    let mut cursor = 0usize;
    let mut offsets = Vec::with_capacity(segs.len());
    for seg in segs {
        let nucleo = quitar_prefijo_contexto(seg);
        let mut found = None;
        let n_col = colapsar_espacios_min(nucleo);
        let pref: String = n_col.chars().take(36).collect();
        if pref.chars().count() >= 12 {
            if let Some(rel) = v_low[cursor..].find(&pref) {
                found = Some(cursor + rel);
            }
        }
        if found.is_none() {
            for cui in cuis_largos_de_texto(nucleo) {
                if let Some(pos) =
                    buscar_offset_cui_en_mapa(&cui, digitos_ventana, offsets_digitos, cursor)
                {
                    found = Some(pos);
                    break;
                }
            }
        }
        if found.is_none() && !pref.is_empty() {
            if let Some(abs) = v_low.find(&pref) {
                found = Some(abs);
            }
        }
        let pos = found.unwrap_or(cursor);
        offsets.push(pos);
        if pos >= cursor && pos < v_low.len() {
            cursor = avanzar_cursor_utf8(v_low, pos);
        }
    }
    offsets
}

fn es_gestion_contacto_sin_audiencia(seg: &str) -> bool {
    let norm = normalizar_texto_sin_tildes(seg).to_lowercase();
    let tiene_estado_explicito = clasificar_realizacion_texto(seg, &norm).is_some()
        || Regex::new(r"(?i)\b(?:estado|realizada)\s*:\s*(?:s[ií]|no)\b")
            .ok()
            .is_some_and(|re| re.is_match(seg));
    let tiene_evento_audiencia = tiene_estado_explicito
        || [
            "se realizo",
            "no se realizo",
            "se hizo",
            "no se hizo",
            "no la hice",
            "fracas",
            "se reprogram",
            "la reprogram",
            "reprogramada para",
            "audiencia reprogramada",
            "reprogramo la",
            "suspend",
            "aplaz",
            "se instalo",
            "se instala",
            "instalacion de",
            "se llevo a cabo",
            "no se llevo a cabo",
            "realizada",
            "no realizada",
            "otras actuaciones",
            "juzgado notifica",
            "fija fecha",
            "diligencia",
            "sentido de fallo",
            "sentido del fallo",
            "alegatos",
            "se practico",
            "se practicaron",
            "se escucho",
        ]
        .iter()
        .any(|kw| norm.contains(kw));
    if tiene_evento_audiencia {
        return false;
    }
    [
        "wasap",
        "whatsapp",
        "se le llamo",
        "se llamo",
        "correo electronico",
        "correo al juzgado",
        "solicitud de reprogramacion",
        "incapacitado por",
        "comunicacion con el procesado",
        "telefono",
        "apagado",
        "mensaje al",
        "se le enviaron",
        "se le envio",
        "se envio",
        "enlace de la audiencia",
        "acta con la fecha de la proxima audiencia",
        "pidiendole la informacion",
        "esperando respuesta",
    ]
    .iter()
    .any(|kw| norm.contains(kw))
}

#[cfg(test)]
fn recuperar_audiencias_omitidas_de_ventana(
    items: Vec<AudienciaPreorganizada>,
    ventana: &VentanaDocumento,
    hoy: NaiveDate,
) -> Vec<AudienciaPreorganizada> {
    recuperar_audiencias_omitidas_de_ventana_con_ejemplos(items, ventana, hoy, &[])
}

fn recuperar_audiencias_omitidas_de_ventana_con_ejemplos(
    items: Vec<AudienciaPreorganizada>,
    ventana: &VentanaDocumento,
    hoy: NaiveDate,
    ejemplos_no_audiencia: &[EjemploNoAudiencia],
) -> Vec<AudienciaPreorganizada> {
    let segs_ventana: Vec<String> = segmentar_ventana_determinista_con_fechas(ventana)
        .into_iter()
        .filter(|s| !es_fila_resumen_sin_audiencia(s))
        .collect();
    if segs_ventana.is_empty() {
        return items;
    }

    struct SegMeta {
        cuis: Vec<String>,
        cuis_unicos: Vec<String>,
        radicados_cortos: Vec<String>,
        fecha: String,
        fechas: Vec<String>,
        hora: String,
        fuente_norm: String,
        toks: BTreeSet<String>,
    }
    struct ItemMeta {
        cuis: Vec<String>,
        radicados_cortos: Vec<String>,
        fecha: String,
        hora: String,
        fuente_norm: String,
        toks: BTreeSet<String>,
    }

    let seg_metas: Vec<SegMeta> = segs_ventana
        .iter()
        .map(|seg| {
            let p = recortar_antes_de_observacion(seg);
            let fechas = extraer_todas_fechas_iso_con_referencia(p, hoy);
            let seg_cui_src = recortar_antes_de_cruce_otra_audiencia(seg);
            SegMeta {
                cuis: cuis_largos_de_texto(seg_cui_src),
                cuis_unicos: cuis_unicos_de_texto(seg_cui_src),
                radicados_cortos: numeros_cortos_radicado(seg_cui_src),
                fecha: fechas.first().cloned().unwrap_or_default(),
                fechas,
                hora: normalizar_hora_24(p),
                fuente_norm: colapsar_espacios_min(quitar_prefijo_contexto(seg)),
                toks: tokens_significativos_comparacion(seg),
            }
        })
        .collect();

    let item_metas: Vec<ItemMeta> = items
        .iter()
        .map(|it| {
            let p_norm = recortar_antes_de_observacion(&it.texto_normalizado);
            let f = if !it.fecha_orden.is_empty() {
                normalizar_fecha_iso_con_referencia(&it.fecha_orden, hoy)
            } else {
                normalizar_fecha_iso_con_referencia(p_norm, hoy)
            };
            let h = if !it.hora_orden.is_empty() {
                normalizar_hora_24(&it.hora_orden)
            } else {
                normalizar_hora_24(p_norm)
            };
            let norm_cui_src = recortar_antes_de_cruce_otra_audiencia(&it.texto_normalizado);
            let fuente_cui_src = recortar_antes_de_cruce_otra_audiencia(&it.fuente_literal);
            let mut radicados_cortos = numeros_cortos_radicado(norm_cui_src);
            for rc in numeros_cortos_radicado(fuente_cui_src) {
                if !radicados_cortos.contains(&rc) {
                    radicados_cortos.push(rc);
                }
            }
            ItemMeta {
                cuis: cuis_principales_de_item(it),
                radicados_cortos,
                fecha: f,
                hora: h,
                fuente_norm: colapsar_espacios_min(quitar_prefijo_contexto(&it.fuente_literal)),
                toks: tokens_significativos_comparacion(&format!(
                    "{} {}",
                    it.texto_normalizado, it.fuente_literal
                )),
            }
        })
        .collect();

    let mut seg_match: Vec<Option<usize>> = vec![None; segs_ventana.len()];
    let mut item_usado: Vec<bool> = vec![false; items.len()];

    // Pasada 1a: coincidencias exactas globales CUI + fecha principal + hora en toda la ventana
    for (s_idx, sm) in seg_metas.iter().enumerate() {
        if sm.cuis_unicos.len() != 1 || sm.fecha.is_empty() || sm.hora.is_empty() {
            continue;
        }
        if let Some(k) = item_metas.iter().enumerate().position(|(k, im)| {
            !item_usado[k]
                && im.fecha == sm.fecha
                && im.hora == sm.hora
                && comparten_cui_largo(&sm.cuis, &im.cuis)
        }) {
            seg_match[s_idx] = Some(k);
            item_usado[k] = true;
        }
    }

    // Pasada 1a-bis: anclaje documental exacto y único (desambigua filas del mismo CUI/fecha sin hora)
    for (k, im) in item_metas.iter().enumerate() {
        if item_usado[k] || im.fuente_norm.len() < 16 {
            continue;
        }
        let coincidencias: Vec<usize> = seg_metas
            .iter()
            .enumerate()
            .filter_map(|(s_idx, sm)| {
                if seg_match[s_idx].is_some() || sm.fuente_norm != im.fuente_norm {
                    return None;
                }
                if !sm.fecha.is_empty()
                    && !im.fecha.is_empty()
                    && sm.fecha != im.fecha
                    && !sm.fechas.contains(&im.fecha)
                {
                    return None;
                }
                if !sm.hora.is_empty() && !im.hora.is_empty() && sm.hora != im.hora {
                    return None;
                }
                Some(s_idx)
            })
            .collect();
        if coincidencias.len() == 1 {
            let s_idx = coincidencias[0];
            seg_match[s_idx] = Some(k);
            item_usado[k] = true;
        }
    }

    // Pasada 1b: coincidencias exactas globales CUI + fecha principal en toda la ventana
    // Rechaza horas conocidas discrepantes y evita consumir una hora ausente si hay >1 fila candidata compatible.
    for (s_idx, sm) in seg_metas.iter().enumerate() {
        if seg_match[s_idx].is_some() || sm.cuis_unicos.len() != 1 || sm.fecha.is_empty() {
            continue;
        }
        if let Some(k) = item_metas.iter().enumerate().position(|(k, im)| {
            if item_usado[k] || im.fecha != sm.fecha || !comparten_cui_largo(&sm.cuis, &im.cuis) {
                return false;
            }
            if !sm.hora.is_empty() && !im.hora.is_empty() {
                return sm.hora == im.hora;
            }
            let candidatos_compatibles = seg_metas
                .iter()
                .enumerate()
                .filter(|(idx2, sm2)| {
                    seg_match[*idx2].is_none()
                        && sm2.cuis_unicos.len() == 1
                        && sm2.fecha == sm.fecha
                        && comparten_cui_largo(&sm2.cuis, &im.cuis)
                        && (sm2.hora.is_empty() || im.hora.is_empty() || sm2.hora == im.hora)
                })
                .count();
            candidatos_compatibles <= 1
        }) {
            seg_match[s_idx] = Some(k);
            item_usado[k] = true;
        }
    }

    // Pasada 1c: filas multi-fecha (p. ej. fecha de llamada + fecha de audiencia) cuando la fecha principal no cubrió el caso
    for (s_idx, sm) in seg_metas.iter().enumerate() {
        if seg_match[s_idx].is_some() || sm.cuis_unicos.len() != 1 || sm.fechas.is_empty() {
            continue;
        }
        if let Some(k) = item_metas.iter().enumerate().position(|(k, im)| {
            if item_usado[k]
                || im.fecha.is_empty()
                || !sm.fechas.contains(&im.fecha)
                || !comparten_cui_largo(&sm.cuis, &im.cuis)
            {
                return false;
            }
            if !sm.hora.is_empty() && !im.hora.is_empty() && sm.hora != im.hora {
                return false;
            }
            let candidatos_compatibles = seg_metas
                .iter()
                .enumerate()
                .filter(|(idx2, sm2)| {
                    seg_match[*idx2].is_none()
                        && sm2.cuis_unicos.len() == 1
                        && sm2.fechas.contains(&im.fecha)
                        && comparten_cui_largo(&sm2.cuis, &im.cuis)
                        && (sm2.hora.is_empty() || im.hora.is_empty() || sm2.hora == im.hora)
                })
                .count();
            candidatos_compatibles <= 1
        }) {
            seg_match[s_idx] = Some(k);
            item_usado[k] = true;
        }
    }

    // Pasada 2: respaldo por CUI SOLO cuando falte fecha en alguno de los lados
    // (NUNCA consumir una audiencia de otra fecha explícita o de otra hora distinta ni si hay ambigüedad)
    for (s_idx, sm) in seg_metas.iter().enumerate() {
        if seg_match[s_idx].is_some() || sm.cuis_unicos.len() != 1 {
            continue;
        }
        if let Some(k) = item_metas.iter().enumerate().position(|(k, im)| {
            if item_usado[k]
                || !(sm.fecha.is_empty() || im.fecha.is_empty())
                || !comparten_cui_largo(&sm.cuis, &im.cuis)
            {
                return false;
            }
            if !sm.hora.is_empty() && !im.hora.is_empty() && sm.hora != im.hora {
                return false;
            }
            let candidatos_compatibles = seg_metas
                .iter()
                .enumerate()
                .filter(|(idx2, sm2)| {
                    seg_match[*idx2].is_none()
                        && sm2.cuis_unicos.len() == 1
                        && (sm2.fecha.is_empty() || im.fecha.is_empty())
                        && comparten_cui_largo(&sm2.cuis, &im.cuis)
                        && (sm2.hora.is_empty() || im.hora.is_empty() || sm2.hora == im.hora)
                })
                .count();
            candidatos_compatibles <= 1
        }) {
            seg_match[s_idx] = Some(k);
            item_usado[k] = true;
        }
    }

    // Pasada 3: coincidencias sin CUI por solapamiento léxico con fecha y radicado corto compatibles
    for (s_idx, sm) in seg_metas.iter().enumerate() {
        if seg_match[s_idx].is_some() || !sm.cuis.is_empty() || sm.toks.len() < 2 {
            continue;
        }
        let mejor = item_metas
            .iter()
            .enumerate()
            .filter_map(|(k, im)| {
                if item_usado[k] || !im.cuis.is_empty() {
                    return None;
                }
                if !sm.fecha.is_empty() && !im.fecha.is_empty() && sm.fecha != im.fecha {
                    return None;
                }
                if !sm.radicados_cortos.is_empty() && !im.radicados_cortos.is_empty() {
                    let comparte_corto = sm
                        .radicados_cortos
                        .iter()
                        .any(|ra| im.radicados_cortos.iter().any(|rb| equiv_cui(ra, rb)));
                    if !comparte_corto {
                        return None;
                    }
                }
                if !sm.hora.is_empty() && !im.hora.is_empty() && sm.hora != im.hora {
                    return None;
                }
                let comun = sm.toks.intersection(&im.toks).count();
                if comun >= 2 {
                    Some((comun, k))
                } else {
                    None
                }
            })
            .max_by_key(|(c, _)| *c);
        if let Some((_, k)) = mejor {
            seg_match[s_idx] = Some(k);
            item_usado[k] = true;
        }
    }

    // Pasada 4: emparejamiento 1-a-1 por anclaje textual (sin prefijo de fecha heredada)
    // o alto solapamiento léxico cuando la fecha heredada del LLM difiere de una fecha secundaria
    // detectada por regex en el segmento determinista (evita emitir el mismo caso duplicado).
    for (k, im) in item_metas.iter().enumerate() {
        if item_usado[k] {
            continue;
        }
        let cuerpo_item = colapsar_espacios_min(quitar_prefijo_fecha_heredada_llm(&im.fuente_norm));
        if cuerpo_item.chars().count() < 20 {
            continue;
        }
        let cands_ancla: Vec<usize> = seg_metas
            .iter()
            .enumerate()
            .filter_map(|(s_idx, sm)| {
                if seg_match[s_idx].is_some() {
                    return None;
                }
                if !sm.cuis.is_empty() && !im.cuis.is_empty() && !comparten_cui_largo(&sm.cuis, &im.cuis) {
                    return None;
                }
                if !sm.radicados_cortos.is_empty() && !im.radicados_cortos.is_empty() {
                    let comparte_corto = sm
                        .radicados_cortos
                        .iter()
                        .any(|ra| im.radicados_cortos.iter().any(|rb| equiv_cui(ra, rb)));
                    if !comparte_corto {
                        return None;
                    }
                }
                if sm.fuente_norm.contains(&cuerpo_item) || cuerpo_item.contains(&sm.fuente_norm) {
                    Some(s_idx)
                } else {
                    None
                }
            })
            .collect();
        if cands_ancla.len() == 1 {
            seg_match[cands_ancla[0]] = Some(k);
            item_usado[k] = true;
        }
    }
    for (s_idx, sm) in seg_metas.iter().enumerate() {
        if seg_match[s_idx].is_some() || sm.toks.len() < 3 {
            continue;
        }
        let mejor = item_metas
            .iter()
            .enumerate()
            .filter_map(|(k, im)| {
                if item_usado[k] || im.toks.len() < 2 {
                    return None;
                }
                if !sm.cuis.is_empty() && !im.cuis.is_empty() && !comparten_cui_largo(&sm.cuis, &im.cuis) {
                    return None;
                }
                let comparte_corto = !sm.radicados_cortos.is_empty()
                    && !im.radicados_cortos.is_empty()
                    && sm
                        .radicados_cortos
                        .iter()
                        .any(|ra| im.radicados_cortos.iter().any(|rb| equiv_cui(ra, rb)));
                if !sm.radicados_cortos.is_empty() && !im.radicados_cortos.is_empty() && !comparte_corto {
                    return None;
                }
                let comun = sm.toks.intersection(&im.toks).count();
                let min_len = sm.toks.len().min(im.toks.len());
                let ratio_pct = if min_len > 0 { (comun * 100) / min_len } else { 0 };
                if (comparte_corto && comun >= 2) || (comun >= 3 && ratio_pct >= 60) {
                    Some((comun * 100 + ratio_pct, k))
                } else {
                    None
                }
            })
            .max_by_key(|(sc, _)| *sc);
        if let Some((_, k)) = mejor {
            seg_match[s_idx] = Some(k);
            item_usado[k] = true;
        }
    }

    // Reconstruir en el ORDEN EXACTO del documento original
    let v_low = colapsar_espacios_min(&ventana.texto);
    let (digitos_ventana, offsets_digitos) = construir_mapa_digitos_texto(&v_low);
    let offsets_segs = estimar_offsets_segmentos(&v_low, &digitos_ventana, &offsets_digitos, &segs_ventana);
    let mut items_opt: Vec<Option<AudienciaPreorganizada>> = items.into_iter().map(Some).collect();
    // (offset_en_ventana, seg_idx_o_max, orden_llm_o_max, item)
    let mut ordenados_doc: Vec<(usize, usize, usize, AudienciaPreorganizada)> = Vec::new();

    for (s_idx, seg) in segs_ventana.iter().enumerate() {
        let off = offsets_segs[s_idx];
        let sm = &seg_metas[s_idx];
        if sm.cuis_unicos.len() >= 2 {
            if es_gestion_contacto_sin_audiencia(seg) {
                continue;
            }
            // Bloque narrativo compuesto con múltiples CUIs: verificar cobertura por CUI
            // y recuperar únicamente los CUIs realmente omitidos por el proveedor.
            let mut blob_agregado = false;
            for cui in &sm.cuis_unicos {
                let cubierto = item_metas
                    .iter()
                    .any(|im| comparten_cui_largo(std::slice::from_ref(cui), &im.cuis));
                if !cubierto {
                    if let Some(oracion) = extraer_oracion_literal_para_cui(quitar_prefijo_contexto(seg), cui) {
                        let enr = enriquecer_fragmento_con_contexto(
                            &oracion,
                            None,
                            ventana.contexto_encabezados.as_deref(),
                        );
                        let p = recortar_antes_de_observacion(&enr);
                        let rec = normalizar_fecha_hora_item_con_referencia(
                            AudienciaPreorganizada {
                                fecha_orden: normalizar_fecha_iso_con_referencia(p, hoy),
                                hora_orden: normalizar_hora_24(p),
                                texto_normalizado: enr.clone(),
                                fuente_literal: enr,
                            },
                            hoy,
                        );
                        let off_rec = buscar_offset_cui_en_mapa(cui, &digitos_ventana, &offsets_digitos, 0)
                            .unwrap_or(off);
                        ordenados_doc.push((off_rec, s_idx, usize::MAX, rec));
                    } else if !blob_agregado {
                        blob_agregado = true;
                        let rec = normalizar_fecha_hora_item_con_referencia(
                            AudienciaPreorganizada {
                                fecha_orden: sm.fecha.clone(),
                                hora_orden: sm.hora.clone(),
                                texto_normalizado: seg.clone(),
                                fuente_literal: seg.clone(),
                            },
                            hoy,
                        );
                        ordenados_doc.push((off, s_idx, usize::MAX, rec));
                    }
                }
            }
            continue;
        }

        if let Some(k) = seg_match[s_idx] {
            if let Some(it) = items_opt[k].take() {
                ordenados_doc.push((off, s_idx, k, it));
            }
        } else {
            // Guardia de cobertura multi-ítem: si el segmento determinista quedó pegado
            // y sus audiencias ya fueron separadas y cubiertas por ítems del LLM, no reinyectarlo.
            let todos_cuis_cubiertos = sm
                .cuis_unicos
                .iter()
                .all(|c| item_metas.iter().any(|im| comparten_cui_largo(std::slice::from_ref(c), &im.cuis)));
            let todos_cortos_cubiertos = sm.radicados_cortos.iter().all(|rc| {
                item_metas
                    .iter()
                    .any(|im| im.radicados_cortos.iter().any(|rb| equiv_cui(rc, rb)))
            });
            let tokens_cubiertos = sm
                .toks
                .iter()
                .filter(|t| item_metas.iter().any(|im| im.toks.contains(*t)))
                .count();
            let items_que_aportan = item_metas
                .iter()
                .filter(|im| sm.toks.intersection(&im.toks).count() >= 2)
                .count();
            let fecha_hora_cubierta = sm.fecha.is_empty()
                || item_metas.iter().any(|im| {
                    sm.toks.intersection(&im.toks).count() >= 2
                        && im.fecha == sm.fecha
                        && (sm.hora.is_empty() || im.hora == sm.hora)
                });
            let ya_cubierto_por_multiples = items_que_aportan >= 2
                && todos_cuis_cubiertos
                && todos_cortos_cubiertos
                && fecha_hora_cubierta
                && !sm.toks.is_empty()
                && tokens_cubiertos >= 4
                && tokens_cubiertos * 100 >= sm.toks.len() * 70;
            if ya_cubierto_por_multiples {
                continue;
            }
            let es_audiencia_recuperable = !es_bloque_omitible_en_ventana(seg, ejemplos_no_audiencia)
                && ((!sm.cuis.is_empty()
                    && (es_linea_tabla_pipes(seg) || seg.chars().count() >= 35))
                    || (sm.cuis.is_empty()
                        && ((!sm.fecha.is_empty() && es_linea_tabla_pipes(seg))
                            || parece_parrafo_caso_judicial(seg))));
            if es_audiencia_recuperable {
                let rec = normalizar_fecha_hora_item_con_referencia(
                    AudienciaPreorganizada {
                        fecha_orden: sm.fecha.clone(),
                        hora_orden: sm.hora.clone(),
                        texto_normalizado: seg.clone(),
                        fuente_literal: seg.clone(),
                    },
                    hoy,
                );
                ordenados_doc.push((off, s_idx, usize::MAX, rec));
            }
        }
    }

    // Conservar ítems válidos del LLM que no se mapearon 1-a-1 (ej. bloque narrativo continuo)
    for (k, slot) in items_opt.into_iter().enumerate() {
        if let Some(it) = slot {
            let off = estimar_offset_en_ventana(&v_low, &digitos_ventana, &offsets_digitos, &it);
            ordenados_doc.push((off, usize::MAX, k, it));
        }
    }

    ordenados_doc.sort_by_key(|(off, s_idx, k, _)| (*off, *s_idx, *k));
    ordenados_doc.into_iter().map(|(_, _, _, it)| it).collect()
}

fn tiene_senales_audiencias_reales(texto: &str) -> bool {
    let cuis_largos = extraer_numeros_radicado(texto)
        .into_iter()
        .any(|r| r.len() >= 15);
    if cuis_largos {
        return true;
    }
    segmentar_casos_determinista(texto)
        .into_iter()
        .any(|s| !es_fila_resumen_sin_audiencia(&s) && parece_parrafo_caso_judicial(&s))
}

fn emitir_progreso_preparacion(
    app: Option<&tauri::AppHandle>,
    fase: &str,
    mensaje: String,
    bloque_actual: usize,
    total_bloques: usize,
) {
    if let Some(app_h) = app {
        let _ = app_h.emit(
            "masivo://preparacion",
            ProgresoPreparacionMasivoEvento {
                fase: fase.to_string(),
                mensaje,
                bloque_actual,
                total_bloques,
            },
        );
    }
}

async fn preorganizar_ventana_con_backoff(
    ventana: &VentanaDocumento,
    settings: &AppSettings,
) -> Result<Vec<AudienciaPreorganizada>, String> {
    let delays_ms = [1000_u64, 2500_u64];
    let mut intento = 0usize;
    loop {
        match preorganizar_bloque_masivo_con_llm_con_settings(
            &ventana.texto,
            ventana.contexto_encabezados.as_deref(),
            settings,
        )
        .await
        {
            Ok(res) => return Ok(res),
            Err(e) if intento < delays_ms.len() && es_error_reintentable(&e) => {
                tokio::time::sleep(Duration::from_millis(delays_ms[intento])).await;
                intento += 1;
            }
            Err(e) => return Err(e),
        }
    }
}

fn clave_dedup_preorganizada(item: &AudienciaPreorganizada) -> String {
    let base = normalizar_texto_sin_tildes(&item.texto_normalizado)
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let fuente = normalizar_texto_sin_tildes(quitar_prefijo_contexto(&item.fuente_literal))
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    format!("{}|{}|{}|{}", item.fecha_orden, item.hora_orden, base, fuente)
}

#[cfg(test)]
async fn resolver_items_ventana_preorganizacion(
    res_llm: Result<Vec<AudienciaPreorganizada>, String>,
    ventana: &VentanaDocumento,
    cfg: &AppSettings,
    hoy: NaiveDate,
) -> Vec<AudienciaPreorganizada> {
    resolver_items_ventana_preorganizacion_con_ejemplos(res_llm, ventana, cfg, hoy, &[]).await
}

async fn resolver_items_ventana_preorganizacion_con_ejemplos(
    res_llm: Result<Vec<AudienciaPreorganizada>, String>,
    ventana: &VentanaDocumento,
    cfg: &AppSettings,
    hoy: NaiveDate,
    ejemplos_no_audiencia: &[EjemploNoAudiencia],
) -> Vec<AudienciaPreorganizada> {
    let (mut items, fallo_proveedor, tuvo_descartados_sin_anclaje) = match res_llm {
        Ok(raw) => {
            let habia_items = !raw.is_empty();
            let saneados = validar_y_sanear_preorganizadas(raw, ventana, hoy);
            (saneados, false, habia_items)
        }
        Err(_) => (Vec::new(), true, false),
    };

    // Si el proveedor falló o sus narraciones no pudieron anclarse al documento, aplicar respaldo
    // filtrando resúmenes y gestiones administrativas sin audiencia.
    // Si el proveedor respondió sin error una lista vacía, activar respaldo solo si hay señales reales.
    if items.is_empty()
        && (fallo_proveedor
            || tuvo_descartados_sin_anclaje
            || tiene_senales_audiencias_reales(&ventana.texto))
    {
        let mut segs_ctx = segmentar_ventana_determinista_con_fechas(ventana);
        let bloques_uri_excluidos = extraer_bloques_turno_uri_excluidos(ventana);
        if segs_ctx.len() == 1
            && ventana.texto.chars().count() >= 900
            && (fallo_proveedor || tuvo_descartados_sin_anclaje)
        {
            let texto_respaldo = texto_respaldo_con_contexto(ventana);
            let fecha_ctx = extraer_fecha_desde_contexto(ventana.contexto_encabezados.as_deref());
            let settings_fallback = if fallo_proveedor { None } else { Some(cfg) };
            let refinados: Vec<String> =
                segmentar_casos_hibrido_con_settings(&texto_respaldo, settings_fallback)
                    .await
                    .into_iter()
                    .filter(|s| {
                        let s_col = colapsar_espacios_min(quitar_prefijo_contexto(s));
                        let cae_en_uri = !bloques_uri_excluidos.is_empty()
                            && bloques_uri_excluidos.iter().any(|bu| {
                                s_col.chars().count() >= 18
                                    && (bu.contains(&s_col) || s_col.contains(bu))
                            });
                        !cae_en_uri && !es_bloque_omitible_en_ventana(s, ejemplos_no_audiencia)
                    })
                    .map(|frag| {
                        enriquecer_fragmento_con_contexto(
                            &frag,
                            fecha_ctx.as_deref(),
                            ventana.contexto_encabezados.as_deref(),
                        )
                    })
                    .collect();
            if refinados.len() >= 2 {
                segs_ctx = refinados;
            }
        }
        items = segs_ctx
            .into_iter()
            .filter(|s| !es_bloque_omitible_en_ventana(s, ejemplos_no_audiencia))
            .map(|frag| {
                let principal = recortar_antes_de_observacion(&frag);
                let f = normalizar_fecha_iso_con_referencia(principal, hoy);
                let h = normalizar_hora_24(principal);
                normalizar_fecha_hora_item_con_referencia(
                    AudienciaPreorganizada {
                        fecha_orden: f,
                        hora_orden: h,
                        texto_normalizado: frag.clone(),
                        fuente_literal: frag,
                    },
                    hoy,
                )
            })
            .collect();
    } else if !items.is_empty() {
        items = recuperar_audiencias_omitidas_de_ventana_con_ejemplos(
            items,
            ventana,
            hoy,
            ejemplos_no_audiencia,
        );
    }

    items
}

pub async fn preorganizar_y_segmentar_casos_con_settings(
    texto: &str,
    settings: Option<&AppSettings>,
    app: Option<&tauri::AppHandle>,
) -> Vec<AudienciaPreorganizada> {
    preorganizar_y_segmentar_casos_con_settings_y_ejemplos(texto, settings, app, &[]).await
}

pub async fn preorganizar_y_segmentar_casos_con_settings_y_ejemplos(
    texto: &str,
    settings: Option<&AppSettings>,
    app: Option<&tauri::AppHandle>,
    ejemplos_no_audiencia: &[EjemploNoAudiencia],
) -> Vec<AudienciaPreorganizada> {
    let normalizado = texto.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = normalizado.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let hoy = Local::now().date_naive();

    if es_acta_judicial_unica(trimmed) {
        let (f, h) = extraer_fecha_hora_orden_fallback(trimmed);
        return vec![normalizar_fecha_hora_item_con_referencia(
            AudienciaPreorganizada {
                fecha_orden: f,
                hora_orden: h,
                texto_normalizado: trimmed.to_string(),
                fuente_literal: String::new(),
            },
            hoy,
        )];
    }

    let cfg_llm = settings.filter(|s| {
        !s.openai_api_key.trim().is_empty() || !s.gemini_api_key.trim().is_empty()
    });
    let Some(cfg) = cfg_llm else {
        let excluye_uri = es_nota_exclusion_turnos_uri(trimmed);
        let re_compacta_pref = Regex::new(
            r"(?i)^\s*((?:enero|feber(?:er)?o|febrero|m\s*arzo|abril|mayo|junio|julio|agosto|sept\s*iembre|setiembre|oct\s*ubre|nov\s*iembre|dic\s*iembre)\s+\d{1,2})\s*\.-",
        )
        .ok();
        let re_inicio_fecha_propia = Regex::new(
            r"(?i)^\s*(?:\d{1,2}\s*[-/]\s*\d{1,2}|(?:el\s+d[ií]a\s+)?\d{1,2}\s+de\s+(?:enero|feber(?:er)?o|febrero|m\s*arzo|abril|mayo|junio|julio|agosto|sept\s*iembre|setiembre|oct\s*ubre|nov\s*iembre|dic\s*iembre))",
        )
        .ok();
        let mut en_seccion_uri = false;
        let mut out_off = Vec::new();
        for frag in segmentar_casos_determinista(trimmed) {
            if es_encabezado_turno_uri_seccion(&frag).is_some() {
                en_seccion_uri = true;
                continue;
            }
            let abre_nueva_fecha = re_compacta_pref.as_ref().is_some_and(|re| re.is_match(&frag))
                || es_encabezado_fecha_seccion(&frag)
                || (re_inicio_fecha_propia
                    .as_ref()
                    .is_some_and(|re| re.is_match(&frag))
                    && !normalizar_fecha_iso_con_referencia(
                        recortar_antes_de_observacion(&frag),
                        hoy,
                    )
                    .is_empty());
            if abre_nueva_fecha {
                en_seccion_uri = false;
            }
            if excluye_uri && en_seccion_uri {
                continue;
            }
            if es_marcador_actividad_no_audiencia(&frag)
                || es_fila_listado_sin_actuacion(&frag)
                || es_fila_resumen_sin_audiencia(&frag)
                || es_texto_narrativo_informe_sin_audiencia(&frag)
                || (!texto_tiene_senales_audiencia_real(&frag)
                    && coincide_con_ejemplo_no_audiencia(&frag, ejemplos_no_audiencia))
            {
                continue;
            }
            let principal = recortar_antes_de_observacion(&frag);
            let f = normalizar_fecha_iso_con_referencia(principal, hoy);
            let h = normalizar_hora_24(principal);
            out_off.push(normalizar_fecha_hora_item_con_referencia(
                AudienciaPreorganizada {
                    fecha_orden: f,
                    hora_orden: h,
                    texto_normalizado: frag,
                    fuente_literal: String::new(),
                },
                hoy,
            ));
        }
        return out_off;
    };

    let ventanas = dividir_documento_en_ventanas_contextuales(trimmed, 5000);
    let total_bloques = ventanas.len();
    if total_bloques == 0 {
        return Vec::new();
    }

    emitir_progreso_preparacion(
        app,
        "preorganizando",
        if total_bloques == 1 {
            "Organizando audiencias del documento con IA...".to_string()
        } else {
            format!(
                "Organizando documento con IA (0 de {} bloques)...",
                total_bloques
            )
        },
        0,
        total_bloques,
    );

    let sem = Arc::new(Semaphore::new(4));
    let completados = Arc::new(AtomicUsize::new(0));
    let resultados: Arc<tokio::sync::Mutex<Vec<(usize, Vec<AudienciaPreorganizada>)>>> =
        Arc::new(tokio::sync::Mutex::new(Vec::with_capacity(total_bloques)));
    let mut handles = Vec::with_capacity(total_bloques);

    for (idx, ventana) in ventanas.into_iter().enumerate() {
        let sem_c = sem.clone();
        let comp_c = completados.clone();
        let res_c = resultados.clone();
        let cfg_c = cfg.clone();
        let app_c = app.cloned();
        let ejemplos_c = ejemplos_no_audiencia.to_vec();
        handles.push(tokio::spawn(async move {
            let Ok(_permit) = sem_c.acquire().await else {
                return;
            };
            let hoy_w = Local::now().date_naive();
            let res_llm = preorganizar_ventana_con_backoff(&ventana, &cfg_c).await;
            let items = resolver_items_ventana_preorganizacion_con_ejemplos(
                res_llm,
                &ventana,
                &cfg_c,
                hoy_w,
                &ejemplos_c,
            )
            .await;
            {
                let mut g = res_c.lock().await;
                g.push((idx, items));
            }
            let done = comp_c.fetch_add(1, Ordering::Relaxed) + 1;
            emitir_progreso_preparacion(
                app_c.as_ref(),
                "preorganizando",
                if total_bloques == 1 {
                    "Organizando audiencias del documento con IA...".to_string()
                } else {
                    format!(
                        "Organizando documento con IA ({} de {} bloques)...",
                        done, total_bloques
                    )
                },
                done,
                total_bloques,
            );
        }));
    }

    for h in handles {
        let _ = h.await;
    }

    let mut por_bloque = resultados.lock().await.clone();
    por_bloque.sort_by_key(|(idx, _)| *idx);

    let mut vistos = BTreeSet::new();
    let mut consolidados = Vec::new();
    for (_, lista) in por_bloque {
        for item in lista {
            let norm_item = normalizar_fecha_hora_item_con_referencia(item, hoy);
            let clave = clave_dedup_preorganizada(&norm_item);
            if vistos.insert(clave) {
                consolidados.push(norm_item);
            }
        }
    }

    consolidados
}

fn construir_audiencia_desde_salida(out: &AiAudienciaOutput) -> AudienciaInput {
    let tipo = if out.tipo_audiencia.trim().eq_ignore_ascii_case("Otra")
        && !out.tipo_otra.trim().is_empty()
    {
        out.tipo_otra.trim().to_string()
    } else {
        out.tipo_audiencia.trim().to_string()
    };
    let h = out.hora.trim();
    let m = out.minuto.trim();
    let hora = if h.is_empty() {
        String::new()
    } else if m.is_empty() {
        format!("{:0>2}:00", h)
    } else {
        format!("{:0>2}:{:0>2}", h, m)
    };
    let realizada = out.se_realizo.trim().to_uppercase();
    AudienciaInput {
        radicado: out.radicado.trim().to_string(),
        tipo,
        fecha: out.fecha.trim().to_string(),
        hora,
        juzgado: out.juzgado.trim().to_string(),
        motivo: if realizada == "SI" {
            String::new()
        } else {
            out.motivo.trim().to_string()
        },
        realizada,
        observaciones: out.observaciones.trim().to_string(),
    }
}

fn es_error_reintentable(err: &str) -> bool {
    let l = err.to_lowercase();
    l.contains("429")
        || l.contains("500")
        || l.contains("502")
        || l.contains("503")
        || l.contains("504")
        || l.contains("529")
        || l.contains("tiempo de espera")
        || l.contains("timeout")
        || l.contains("rate")
        || l.contains("límite")
        || l.contains("overloaded")
        || l.contains("temporarily")
        || l.contains("connection")
        || l.contains("reset")
}

async fn extraer_con_backoff_con_fuente(
    texto_extraccion: &str,
    texto_verificacion: Option<&str>,
    ctx: &ContextoExtraccionDefensor,
) -> Result<AiAudienciaOutput, String> {
    let delays_ms = [1000_u64, 2500_u64, 5000_u64];
    let mut intento = 0usize;
    loop {
        match extraer_datos_audiencia_con_contexto_y_fuente(
            texto_extraccion,
            texto_verificacion,
            ctx,
        )
        .await
        {
            Ok(res) => return Ok(res),
            Err(e) if intento < delays_ms.len() && es_error_reintentable(&e) => {
                tokio::time::sleep(Duration::from_millis(delays_ms[intento])).await;
                intento += 1;
            }
            Err(e) => return Err(e),
        }
    }
}

#[allow(dead_code)]
async fn extraer_con_backoff(
    texto: &str,
    ctx: &ContextoExtraccionDefensor,
) -> Result<AiAudienciaOutput, String> {
    extraer_con_backoff_con_fuente(texto, None, ctx).await
}

fn texto_fuente_autentica(c: &CasoMasivo) -> String {
    c.fuente_documento
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&c.texto_original)
        .to_string()
}

fn banda_desde_porcentaje(pct: u8, verificado_100: bool) -> String {
    if verificado_100 && pct == 100 {
        return "verificado_100".to_string();
    }
    match pct {
        95..=99 => "seguro_95",
        90..=94 => "revisar_90",
        80..=89 => "poco_seguro_80",
        _ => "baja_seguridad",
    }
    .to_string()
}

fn aplicar_resultado_ia_a_caso(
    caso: &mut CasoMasivo,
    out: AiAudienciaOutput,
    existentes: &[RegistroAudiencia],
) {
    let datos = construir_audiencia_desde_salida(&out);
    let falta_info = matches!(
        out.banda_triaje.trim(),
        "falta_info_segura" | "posible_falta_info" | "falta_info"
    ) || out.prob_subible < 0.45
        || (out.prob_subible < 0.65 && !out.pregunta_falta_info.trim().is_empty());
    let duplicado = buscar_posible_duplicado(existentes, &datos, None);

    let mut razones = out.razones_incertidumbre;
    let (conf_pct, verificado_100_final, banda_final) =
        if out.verificado_100 && out.confianza_global >= 0.9999 && duplicado.is_none() {
            (100u8, true, "verificado_100".to_string())
        } else {
            let capped = if duplicado.is_some() {
                let msg_dup = "Posible duplicado detectado en la planilla o en el lote.";
                if !razones.iter().any(|r| r == msg_dup) {
                    razones.push(msg_dup.to_string());
                }
                out.confianza_global.min(0.94)
            } else {
                out.confianza_global.min(0.99)
            };
            let pct = (capped.clamp(0.05, 0.99) * 100.0 + 1e-9).floor() as u8;
            let banda = banda_desde_porcentaje(pct, false);
            (pct, false, banda)
        };

    caso.prediccion = Some(datos.clone());
    caso.prediccion_original = Some(datos);
    caso.aprendizaje_registrado = false;
    caso.raw_llm = out.raw_llm;
    caso.reglas_inyectadas = out.reglas_inyectadas;
    caso.heuristicas_aplicadas = out.heuristicas_aplicadas;
    caso.prediccion_local = out.prediccion_local;
    caso.confianza_porcentaje = conf_pct;
    caso.verificado_100 = verificado_100_final;
    caso.banda_confianza = banda_final;
    caso.razones_incertidumbre = razones;
    caso.confianza_por_campo = out.confianza_por_campo;
    caso.campos_dudosos = out.campos_baja_confianza;
    caso.prob_subible = out.prob_subible;
    caso.posible_falta_info = falta_info;
    caso.pregunta_falta_info = if falta_info {
        out.pregunta_falta_info
    } else {
        String::new()
    };
    caso.posible_duplicado = duplicado;
    caso.error_msg = None;
    caso.estado = if falta_info {
        "falta_info".to_string()
    } else {
        "por_revisar".to_string()
    };
    caso.procesado_en = Local::now().to_rfc3339();
}

fn detectar_duplicados_internos_lote(lote: &mut LoteMasivo) {
    let mut por_indice: Vec<usize> = (0..lote.casos.len()).collect();
    por_indice.sort_by_key(|&i| lote.casos[i].indice);

    let mut previos: Vec<RegistroAudiencia> = Vec::new();
    for idx in por_indice {
        if matches!(
            lote.casos[idx].estado.as_str(),
            "descartado" | "descartado_duplicado" | "descartado_no_audiencia" | "error"
        ) {
            continue;
        }
        let Some(pred) = lote.casos[idx].prediccion.clone() else {
            continue;
        };
        if lote.casos[idx]
            .posible_duplicado
            .as_ref()
            .is_some_and(|d| d.fila_excel == 0)
        {
            lote.casos[idx].posible_duplicado = None;
            lote.casos[idx]
                .razones_incertidumbre
                .retain(|r| r != "Posible duplicado detectado en la planilla o en el lote.");
        }
        if lote.casos[idx].posible_duplicado.is_none() {
            if let Some(dup) = buscar_posible_duplicado(&previos, &pred, None) {
                lote.casos[idx].posible_duplicado = Some(dup);
            }
        }
        // Invariante absoluta: ningún caso con posible_duplicado puede permanecer en 100% o > 94%
        if lote.casos[idx].posible_duplicado.is_some() {
            let c = &mut lote.casos[idx];
            if c.confianza_porcentaje > 94 {
                c.confianza_porcentaje = 94;
            }
            c.verificado_100 = false;
            c.banda_confianza = banda_desde_porcentaje(c.confianza_porcentaje, false);
            let msg_dup = "Posible duplicado detectado en la planilla o en el lote.";
            if !c.razones_incertidumbre.iter().any(|r| r == msg_dup) {
                c.razones_incertidumbre.push(msg_dup.to_string());
            }
        } else if lote.casos[idx].prediccion.is_some() {
            let c = &mut lote.casos[idx];
            if c.confianza_porcentaje == 100 && !c.verificado_100 {
                c.confianza_porcentaje = 99;
            }
            if c.banda_confianza.is_empty() {
                c.banda_confianza = banda_desde_porcentaje(c.confianza_porcentaje, c.verificado_100);
            }
        }
        if !pred.radicado.trim().is_empty() && !pred.fecha.trim().is_empty() {
            previos.push(RegistroAudiencia {
                fila_excel: 0,
                numero: (lote.casos[idx].indice + 1) as u32,
                radicado: pred.radicado,
                tipo: pred.tipo,
                fecha: pred.fecha,
                hora: pred.hora,
                juzgado: pred.juzgado,
                realizada: pred.realizada,
                motivo: pred.motivo,
                motivos_flags: [false; 8],
                observaciones: pred.observaciones,
            });
        }
    }
}

fn ordenar_y_contar_lote(lote: &mut LoteMasivo) -> (usize, usize, usize, usize) {
    detectar_duplicados_internos_lote(lote);
    // Conservar siempre el orden consecutivo original del documento (#1, #2, #3...)
    lote.casos.sort_by_key(|c| c.indice);

    let mut procesados = 0usize;
    let mut por_revisar = 0usize;
    let mut falta_info = 0usize;
    let mut errores = 0usize;
    for c in &lote.casos {
        match c.estado.as_str() {
            "por_revisar" => {
                procesados += 1;
                por_revisar += 1;
            }
            "falta_info" => {
                procesados += 1;
                falta_info += 1;
            }
            "enviado" | "descartado" | "descartado_duplicado" | "descartado_no_audiencia" => {
                procesados += 1;
            }
            "error" => {
                procesados += 1;
                errores += 1;
            }
            _ => {}
        }
    }
    lote.procesados = procesados;
    (procesados, por_revisar, falta_info, errores)
}

fn guardar_nueva_audiencia_aislada_en(
    ruta_planilla: &Path,
    datos: &AudienciaInput,
    permitir_duplicado: bool,
) -> Result<TotalesExcel, String> {
    let (existentes, _, defensor) = leer_archivo_en(ruta_planilla)?;
    if !permitir_duplicado {
        if let Some(dup) = buscar_posible_duplicado(&existentes, datos, None) {
            let json = serde_json::to_string(&dup)
                .map_err(|e| format!("Error serializando duplicado: {}", e))?;
            return Err(format!("POSIBLE_DUPLICADO:{}", json));
        }
    }
    let cap = obtener_capacidad_planilla_en(ruta_planilla)?;
    if cap.disponibles == 0 {
        return Err(
            "La planilla alcanzó su límite máximo de 100 registros. Elige o crea otra planilla."
                .to_string(),
        );
    }
    let mut todos: Vec<AudienciaInput> = existentes
        .into_iter()
        .map(|r| AudienciaInput {
            radicado: r.radicado,
            tipo: r.tipo,
            fecha: r.fecha,
            hora: r.hora,
            juzgado: r.juzgado,
            realizada: r.realizada,
            motivo: r.motivo,
            observaciones: r.observaciones,
        })
        .collect();
    todos.push(datos.clone());
    escribir_planilla_fusionada_en(ruta_planilla, &defensor, &todos)?;
    let (_, totales, _) = leer_archivo_en(ruta_planilla)?;
    Ok(totales)
}

#[allow(clippy::too_many_arguments)]
async fn preparar_lote_masivo_con_app_en(
    app: Option<&tauri::AppHandle>,
    ruta_lote: &Path,
    ruta_planilla: &Path,
    archivo_destino_etiqueta: String,
    texto_directo: Option<String>,
    archivo_nombre: Option<String>,
    archivo_b64: Option<String>,
    archivos: Option<Vec<ArchivoMasivoInput>>,
    settings_llm: Option<&AppSettings>,
) -> Result<LoteMasivo, String> {
    let archivo_limpio = archivo_destino_etiqueta.trim().to_string();
    if archivo_limpio.is_empty() {
        return Err("Selecciona la planilla de destino antes de analizar el lote.".to_string());
    }
    let _cap = obtener_capacidad_planilla_en(ruta_planilla)?;
    let (_, _, defensor) = leer_archivo_en(ruta_planilla)?;
    let ejemplos_no_audiencia =
        cargar_ejemplos_no_audiencia((!defensor.trim().is_empty()).then_some(defensor.as_str()));

    let lista_archivos: Vec<ArchivoMasivoInput> = archivos
        .unwrap_or_default()
        .into_iter()
        .filter(|a| !a.contenido_b64.trim().is_empty())
        .collect();

    let (items_bruto, fuente_nombre) = if !lista_archivos.is_empty() {
        let mut todos_items = Vec::new();
        let mut nombres = Vec::new();
        for item in &lista_archivos {
            let nombre_item = if item.nombre.trim().is_empty() {
                "archivo".to_string()
            } else {
                item.nombre.trim().to_string()
            };
            let (texto_bruto, nombre_ok) =
                extraer_texto_fuente(None, Some(&nombre_item), Some(&item.contenido_b64))
                    .map_err(|e| format!("{}: {}", nombre_item, e))?;
            nombres.push(nombre_ok);
            todos_items.extend(
                preorganizar_y_segmentar_casos_con_settings_y_ejemplos(
                    &texto_bruto,
                    settings_llm,
                    app,
                    &ejemplos_no_audiencia,
                )
                .await,
            );
        }
        if let Some(txt) = texto_directo.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            todos_items.extend(
                preorganizar_y_segmentar_casos_con_settings_y_ejemplos(
                    txt,
                    settings_llm,
                    app,
                    &ejemplos_no_audiencia,
                )
                .await,
            );
        }
        let etiqueta = if nombres.len() == 1 {
            nombres[0].clone()
        } else {
            let muestra: String = nombres.iter().take(2).cloned().collect::<Vec<_>>().join(", ");
            if nombres.len() > 2 {
                format!("{} archivos ({}, +{} más)", nombres.len(), muestra, nombres.len() - 2)
            } else {
                format!("{} archivos ({})", nombres.len(), muestra)
            }
        };
        (todos_items, etiqueta)
    } else {
        let (texto_bruto, fuente_nombre) = extraer_texto_fuente(
            texto_directo.as_deref(),
            archivo_nombre.as_deref(),
            archivo_b64.as_deref(),
        )?;
        let items = preorganizar_y_segmentar_casos_con_settings_y_ejemplos(
            &texto_bruto,
            settings_llm,
            app,
            &ejemplos_no_audiencia,
        )
        .await;
        (items, fuente_nombre)
    };
    let hoy = Local::now().date_naive();
    let items_ordenados: Vec<AudienciaPreorganizada> = items_bruto
        .into_iter()
        .map(|it| normalizar_fecha_hora_item_con_referencia(it, hoy))
        .collect();
    if items_ordenados.is_empty() {
        return Err("No se detectaron casos válidos en el texto o documentos proporcionados.".to_string());
    }

    let lote_id = nuevo_id("lote");
    let casos: Vec<CasoMasivo> = items_ordenados
        .into_iter()
        .enumerate()
        .map(|(idx, item)| {
            let fuente_documento = if !item.fuente_literal.trim().is_empty()
                && item.fuente_literal.trim() != item.texto_normalizado.trim()
            {
                Some(item.fuente_literal)
            } else {
                None
            };
            let fecha_orden = if item.fecha_orden.trim().is_empty() {
                None
            } else {
                Some(item.fecha_orden)
            };
            CasoMasivo {
                id: format!("{}-c{}", lote_id, idx + 1),
                indice: idx,
                texto_original: item.texto_normalizado,
                fuente_documento,
                fecha_orden,
                estado: "pendiente".to_string(),
                archivo_destino: archivo_limpio.clone(),
                ..Default::default()
            }
        })
        .collect();

    let lote = LoteMasivo {
        id: lote_id,
        creado: Local::now().to_rfc3339(),
        archivo_destino: archivo_limpio,
        defensor,
        fuente_nombre,
        total_casos: casos.len(),
        procesados: 0,
        ediciones_desde_ultima_reevaluacion: 0,
        casos,
    };

    let _guard = BLOQUEO_LOTE.lock().unwrap_or_else(|e| e.into_inner());
    guardar_lote_en(ruta_lote, &lote)?;
    Ok(lote)
}

#[allow(clippy::too_many_arguments)]
pub async fn preparar_lote_masivo_en(
    ruta_lote: &Path,
    ruta_planilla: &Path,
    archivo_destino_etiqueta: String,
    texto_directo: Option<String>,
    archivo_nombre: Option<String>,
    archivo_b64: Option<String>,
    archivos: Option<Vec<ArchivoMasivoInput>>,
    settings_llm: Option<&AppSettings>,
) -> Result<LoteMasivo, String> {
    preparar_lote_masivo_con_app_en(
        None,
        ruta_lote,
        ruta_planilla,
        archivo_destino_etiqueta,
        texto_directo,
        archivo_nombre,
        archivo_b64,
        archivos,
        settings_llm,
    )
    .await
}

pub async fn preparar_lote_masivo_con_app(
    app: Option<&tauri::AppHandle>,
    archivo_destino: String,
    texto_directo: Option<String>,
    archivo_nombre: Option<String>,
    archivo_b64: Option<String>,
    archivos: Option<Vec<ArchivoMasivoInput>>,
) -> Result<LoteMasivo, String> {
    let archivo_limpio = archivo_destino.trim().to_string();
    if archivo_limpio.is_empty() {
        return Err("Selecciona la planilla de destino antes de analizar el lote.".to_string());
    }
    let ruta_planilla = ruta_archivo(&archivo_limpio)?;
    let settings_llm = crate::config::cargar_settings();
    preparar_lote_masivo_con_app_en(
        app,
        &ruta_lote_activo(),
        &ruta_planilla,
        archivo_limpio,
        texto_directo,
        archivo_nombre,
        archivo_b64,
        archivos,
        Some(&settings_llm),
    )
    .await
}

pub async fn preparar_lote_masivo(
    archivo_destino: String,
    texto_directo: Option<String>,
    archivo_nombre: Option<String>,
    archivo_b64: Option<String>,
    archivos: Option<Vec<ArchivoMasivoInput>>,
) -> Result<LoteMasivo, String> {
    preparar_lote_masivo_con_app(
        None,
        archivo_destino,
        texto_directo,
        archivo_nombre,
        archivo_b64,
        archivos,
    )
    .await
}

async fn ejecutar_workers_interno(
    app: Option<&tauri::AppHandle>,
    ruta_lote: &Path,
    ruta_planilla_override: Option<&Path>,
    ctx_override: Option<Arc<ContextoExtraccionDefensor>>,
    reevaluar_pendientes: bool,
) -> Result<LoteMasivo, String> {
    let mut lote = {
        let _guard = BLOQUEO_LOTE.lock().unwrap_or_else(|e| e.into_inner());
        cargar_lote_en(ruta_lote)
            .ok_or_else(|| "No hay un lote masivo preparado para procesar.".to_string())?
    };

    let (existentes, _, defensor_planilla) = if let Some(ruta_pl) = ruta_planilla_override {
        leer_archivo_en(ruta_pl)?
    } else {
        leer_archivo_completo(&lote.archivo_destino)?
    };
    if !defensor_planilla.trim().is_empty() {
        lote.defensor = defensor_planilla;
    }

    let ctx = if let Some(c) = ctx_override {
        c
    } else {
        let def_owned = if lote.defensor.trim().is_empty() {
            None
        } else {
            Some(lote.defensor.clone())
        };
        tokio::task::spawn_blocking(move || {
            Arc::new(preparar_contexto_extraccion_defensor(def_owned.as_deref()))
        })
        .await
        .map_err(|e| format!("Error preparando contexto de extracción: {}", e))?
    };

    let indices_objetivo: Vec<usize> = lote
        .casos
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            if reevaluar_pendientes {
                !c.editado_manualmente
                    && matches!(
                        c.estado.as_str(),
                        "por_revisar" | "falta_info" | "pendiente" | "error"
                    )
            } else {
                matches!(c.estado.as_str(), "pendiente" | "error" | "procesando")
            }
        })
        .map(|(i, _)| i)
        .collect();

    if reevaluar_pendientes {
        lote.ediciones_desde_ultima_reevaluacion = 0;
        let _guard = BLOQUEO_LOTE.lock().unwrap_or_else(|e| e.into_inner());
        guardar_lote_en(ruta_lote, &lote)?;
    }

    if indices_objetivo.is_empty() {
        ordenar_y_contar_lote(&mut lote);
        if let Some(app_h) = app {
            let _ = app_h.emit(
                "masivo://progreso",
                ProgresoMasivoEvento {
                    lote_id: lote.id.clone(),
                    procesados: lote.procesados,
                    total: lote.total_casos,
                    por_revisar: lote.casos.iter().filter(|c| c.estado == "por_revisar").count(),
                    falta_info: lote.casos.iter().filter(|c| c.estado == "falta_info").count(),
                    errores: lote.casos.iter().filter(|c| c.estado == "error").count(),
                    terminado: true,
                },
            );
        }
        return Ok(lote);
    }

    let lote_shared = Arc::new(tokio::sync::Mutex::new(lote));
    let sem = Arc::new(Semaphore::new(MAX_CONCURRENCIA_MASIVO));
    let existentes_arc = Arc::new(existentes);
    let ruta_lote_arc = Arc::new(ruta_lote.to_path_buf());
    let mut handles = Vec::with_capacity(indices_objetivo.len());

    for idx in indices_objetivo {
        let sem_c = sem.clone();
        let ctx_c = ctx.clone();
        let lote_c = lote_shared.clone();
        let ex_c = existentes_arc.clone();
        let app_c = app.cloned();
        let ruta_lote_c = ruta_lote_arc.clone();

        let (texto_caso, fuente_verif) = {
            let guard = lote_c.lock().await;
            let caso_ref = &guard.casos[idx];
            (
                caso_ref.texto_original.clone(),
                caso_ref.fuente_documento.clone(),
            )
        };

        handles.push(tokio::spawn(async move {
            let Ok(_permit) = sem_c.acquire().await else {
                return;
            };
            let resultado =
                extraer_con_backoff_con_fuente(&texto_caso, fuente_verif.as_deref(), &ctx_c).await;
            let evento = {
                let mut g = lote_c.lock().await;
                if let Some(caso) = g.casos.get_mut(idx) {
                    match resultado {
                        Ok(out) => aplicar_resultado_ia_a_caso(caso, out, &ex_c),
                        Err(err) => {
                            caso.estado = "error".to_string();
                            caso.error_msg = Some(err);
                            caso.procesado_en = Local::now().to_rfc3339();
                        }
                    }
                }
                let por_rev = g.casos.iter().filter(|c| c.estado == "por_revisar").count();
                let falta = g.casos.iter().filter(|c| c.estado == "falta_info").count();
                let errs = g.casos.iter().filter(|c| c.estado == "error").count();
                let proc_now = g
                    .casos
                    .iter()
                    .filter(|c| !matches!(c.estado.as_str(), "pendiente" | "procesando"))
                    .count();
                g.procesados = proc_now;
                {
                    let _disk = BLOQUEO_LOTE.lock().unwrap_or_else(|e| e.into_inner());
                    let _ = guardar_lote_en(&ruta_lote_c, &g);
                }
                ProgresoMasivoEvento {
                    lote_id: g.id.clone(),
                    procesados: proc_now,
                    total: g.total_casos,
                    por_revisar: por_rev,
                    falta_info: falta,
                    errores: errs,
                    terminado: false,
                }
            };
            if let Some(app_h) = app_c {
                let _ = app_h.emit("masivo://progreso", evento);
            }
        }));
    }

    for h in handles {
        let _ = h.await;
    }

    let mut lote_final = lote_shared.lock().await.clone();
    let (procesados, por_revisar, falta_info, errores) = ordenar_y_contar_lote(&mut lote_final);
    {
        let _guard = BLOQUEO_LOTE.lock().unwrap_or_else(|e| e.into_inner());
        guardar_lote_en(ruta_lote, &lote_final)?;
    }
    if let Some(app_h) = app {
        let _ = app_h.emit(
            "masivo://progreso",
            ProgresoMasivoEvento {
                lote_id: lote_final.id.clone(),
                procesados,
                total: lote_final.total_casos,
                por_revisar,
                falta_info,
                errores,
                terminado: true,
            },
        );
    }

    Ok(lote_final)
}

pub async fn ejecutar_workers_aislado_en(
    ruta_lote: &Path,
    ruta_planilla: &Path,
    ctx: Arc<ContextoExtraccionDefensor>,
    reevaluar_pendientes: bool,
) -> Result<LoteMasivo, String> {
    ejecutar_workers_interno(None, ruta_lote, Some(ruta_planilla), Some(ctx), reevaluar_pendientes)
        .await
}

pub async fn procesar_lote_masivo(app: tauri::AppHandle) -> Result<LoteMasivo, String> {
    ejecutar_workers_interno(Some(&app), &ruta_lote_activo(), None, None, false).await
}

pub async fn reevaluar_pendientes_masivo(app: tauri::AppHandle) -> Result<LoteMasivo, String> {
    ejecutar_workers_interno(Some(&app), &ruta_lote_activo(), None, None, true).await
}

fn enviar_caso_masivo_interno(
    ruta_lote: &Path,
    ruta_planilla_override: Option<&Path>,
    ruta_memoria_override: Option<&Path>,
    caso_id: &str,
    datos_finales: AudienciaInput,
    comentario_usuario: Option<String>,
    permitir_duplicado: bool,
) -> Result<ResultadoEnvioMasivo, String> {
    validar_audiencia(&datos_finales, true)?;
    let _guard = BLOQUEO_LOTE.lock().unwrap_or_else(|e| e.into_inner());
    let mut lote = cargar_lote_en(ruta_lote)
        .ok_or_else(|| "No hay un lote masivo activo.".to_string())?;
    let idx = lote
        .casos
        .iter()
        .position(|c| c.id == caso_id)
        .ok_or_else(|| "No se encontró el caso dentro del lote activo.".to_string())?;
    if lote.casos[idx].estado == "enviado" {
        return Err("Este caso ya fue enviado a la planilla.".to_string());
    }

    let archivo_dest = if !lote.casos[idx].archivo_destino.trim().is_empty() {
        lote.casos[idx].archivo_destino.clone()
    } else {
        lote.archivo_destino.clone()
    };
    let cap_antes = if let Some(ruta_pl) = ruta_planilla_override {
        obtener_capacidad_planilla_en(ruta_pl)?
    } else {
        obtener_capacidad_planilla(&archivo_dest)?
    };
    if cap_antes.disponibles == 0 {
        return Err(
            "La planilla alcanzó su límite máximo de 100 registros. Elige o crea otra planilla."
                .to_string(),
        );
    }

    let totales = if let Some(ruta_pl) = ruta_planilla_override {
        guardar_nueva_audiencia_aislada_en(ruta_pl, &datos_finales, permitir_duplicado)?
    } else {
        guardar_nueva_audiencia(&archivo_dest, &datos_finales, permitir_duplicado)?
    };
    let huella = calcular_huella_audiencia(&datos_finales);

    let (
        texto_caso,
        pred_ia,
        raw_llm,
        reglas_iny,
        heur_apl,
        pred_loc,
        defensor_opt,
        comentario_efectivo,
        hubo_cambio_o_comentario,
        ya_registrado,
    ) = {
        let c = &lote.casos[idx];
        let pred_base = c
            .prediccion_original
            .clone()
            .or_else(|| c.prediccion.clone())
            .unwrap_or_else(|| datos_finales.clone());
        let com_efectivo = comentario_usuario
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| {
                let prev = c.comentario_usuario.trim();
                if prev.is_empty() {
                    None
                } else {
                    Some(prev.to_string())
                }
            });
        let cambio = pred_base != datos_finales || com_efectivo.is_some();
        let def_opt = if lote.defensor.trim().is_empty() {
            None
        } else {
            Some(lote.defensor.clone())
        };
        (
            texto_fuente_autentica(c),
            pred_base,
            c.raw_llm.clone(),
            c.reglas_inyectadas.clone(),
            c.heuristicas_aplicadas.clone(),
            c.prediccion_local.clone(),
            def_opt,
            com_efectivo,
            cambio,
            c.aprendizaje_registrado,
        )
    };

    if !ya_registrado {
        if let Some(ruta_mem) = ruta_memoria_override {
            let estado = estado_desde_settings(&AppSettings::default());
            let _ = registrar_resultado_con_rl_en(
                ruta_mem,
                &texto_caso,
                &pred_ia,
                &datos_finales,
                &estado.provider,
                &estado.model,
                &reglas_iny,
                defensor_opt.as_deref(),
                pred_loc.as_ref(),
                raw_llm.as_ref(),
                &heur_apl,
                comentario_efectivo.as_deref(),
            );
        } else {
            let _ = registrar_resultado_ia_rl(
                &texto_caso,
                &pred_ia,
                &datos_finales,
                &reglas_iny,
                defensor_opt.as_deref(),
                pred_loc.as_ref(),
                raw_llm.as_ref(),
                &heur_apl,
                comentario_efectivo.as_deref(),
            );
        }
    }

    if let Some(c) = lote.casos.get_mut(idx) {
        c.estado = "enviado".to_string();
        if c.prediccion_original.is_none() {
            c.prediccion_original = c.prediccion.clone();
        }
        c.prediccion = Some(datos_finales);
        c.aprendizaje_registrado = true;
        c.huella_excel = Some(huella);
        c.posible_duplicado = None;
        c.error_msg = None;
        if let Some(com) = comentario_efectivo {
            let trimmed = com.trim().to_string();
            if !trimmed.is_empty() {
                c.comentario_usuario = trimmed;
            }
        }
    }
    if hubo_cambio_o_comentario {
        lote.ediciones_desde_ultima_reevaluacion =
            lote.ediciones_desde_ultima_reevaluacion.saturating_add(1);
    }

    ordenar_y_contar_lote(&mut lote);
    guardar_lote_en(ruta_lote, &lote)?;
    let capacidad = if let Some(ruta_pl) = ruta_planilla_override {
        obtener_capacidad_planilla_en(ruta_pl)?
    } else {
        obtener_capacidad_planilla(&archivo_dest)?
    };
    Ok(ResultadoEnvioMasivo {
        lote,
        totales,
        capacidad,
    })
}

pub fn enviar_caso_masivo_en(
    ruta_lote: &Path,
    ruta_planilla: &Path,
    ruta_memoria_path: &Path,
    caso_id: &str,
    datos_finales: AudienciaInput,
    comentario_usuario: Option<String>,
    permitir_duplicado: bool,
) -> Result<ResultadoEnvioMasivo, String> {
    enviar_caso_masivo_interno(
        ruta_lote,
        Some(ruta_planilla),
        Some(ruta_memoria_path),
        caso_id,
        datos_finales,
        comentario_usuario,
        permitir_duplicado,
    )
}

pub fn enviar_caso_masivo(
    caso_id: &str,
    datos_finales: AudienciaInput,
    comentario_usuario: Option<String>,
    permitir_duplicado: bool,
) -> Result<ResultadoEnvioMasivo, String> {
    enviar_caso_masivo_interno(
        &ruta_lote_activo(),
        None,
        None,
        caso_id,
        datos_finales,
        comentario_usuario,
        permitir_duplicado,
    )
}

fn guardar_edicion_caso_masivo_interno(
    ruta_lote: &Path,
    ruta_planilla_override: Option<&Path>,
    caso_id: &str,
    datos_finales: AudienciaInput,
    comentario_usuario: Option<String>,
) -> Result<LoteMasivo, String> {
    validar_fecha_hora_opcional(&datos_finales.fecha, &datos_finales.hora)?;
    let _guard = BLOQUEO_LOTE.lock().unwrap_or_else(|e| e.into_inner());
    let mut lote = cargar_lote_en(ruta_lote)
        .ok_or_else(|| "No hay un lote masivo activo.".to_string())?;
    let idx = lote
        .casos
        .iter()
        .position(|c| c.id == caso_id)
        .ok_or_else(|| "No se encontró el caso dentro del lote activo.".to_string())?;
    if lote.casos[idx].estado == "enviado" {
        return Err("Este caso ya fue enviado a la planilla.".to_string());
    }

    let archivo_dest = if !lote.casos[idx].archivo_destino.trim().is_empty() {
        lote.casos[idx].archivo_destino.clone()
    } else {
        lote.archivo_destino.clone()
    };

    let existentes = if let Some(ruta_pl) = ruta_planilla_override {
        leer_archivo_en(ruta_pl).map(|(r, _, _)| r).unwrap_or_default()
    } else {
        leer_archivo_completo(&archivo_dest)
            .map(|(r, _, _)| r)
            .unwrap_or_default()
    };
    let duplicado_planilla = if !datos_finales.radicado.trim().is_empty() {
        buscar_posible_duplicado(&existentes, &datos_finales, None)
    } else {
        None
    };
    let listo_para_enviar = validar_audiencia(&datos_finales, true).is_ok();

    if let Some(c) = lote.casos.get_mut(idx) {
        if c.prediccion_original.is_none() {
            c.prediccion_original = c.prediccion.clone();
        }
        c.prediccion = Some(datos_finales);
        c.editado_manualmente = true;
        c.comentario_usuario = comentario_usuario
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        c.posible_duplicado = duplicado_planilla;
        c.error_msg = None;
        if listo_para_enviar {
            c.estado = "por_revisar".to_string();
            c.posible_falta_info = false;
            c.pregunta_falta_info.clear();
            c.campos_dudosos.clear();
        } else {
            c.estado = "falta_info".to_string();
            c.posible_falta_info = true;
        }
    }

    ordenar_y_contar_lote(&mut lote);
    guardar_lote_en(ruta_lote, &lote)?;
    Ok(lote)
}

pub fn guardar_edicion_caso_masivo_en(
    ruta_lote: &Path,
    ruta_planilla: &Path,
    caso_id: &str,
    datos_finales: AudienciaInput,
    comentario_usuario: Option<String>,
) -> Result<LoteMasivo, String> {
    guardar_edicion_caso_masivo_interno(
        ruta_lote,
        Some(ruta_planilla),
        caso_id,
        datos_finales,
        comentario_usuario,
    )
}

pub fn guardar_edicion_caso_masivo(
    caso_id: &str,
    datos_finales: AudienciaInput,
    comentario_usuario: Option<String>,
) -> Result<LoteMasivo, String> {
    guardar_edicion_caso_masivo_interno(
        &ruta_lote_activo(),
        None,
        caso_id,
        datos_finales,
        comentario_usuario,
    )
}

fn rechazar_caso_masivo_interno(
    ruta_lote: &Path,
    ruta_memoria_override: Option<&Path>,
    caso_id: &str,
    comentario_usuario: Option<String>,
) -> Result<LoteMasivo, String> {
    let _guard = BLOQUEO_LOTE.lock().unwrap_or_else(|e| e.into_inner());
    let mut lote = cargar_lote_en(ruta_lote)
        .ok_or_else(|| "No hay un lote masivo activo.".to_string())?;
    let idx = lote
        .casos
        .iter()
        .position(|c| c.id == caso_id)
        .ok_or_else(|| "No se encontró el caso dentro del lote activo.".to_string())?;
    if matches!(
        lote.casos[idx].estado.as_str(),
        "enviado" | "descartado" | "descartado_duplicado" | "descartado_no_audiencia"
    ) {
        return Err("Este caso ya fue resuelto y no puede descartarse por falta de información.".to_string());
    }

    let (texto, pred, pred_loc, def_opt) = {
        let c = &lote.casos[idx];
        (
            texto_fuente_autentica(c),
            c.prediccion.clone().unwrap_or_default(),
            c.prediccion_local.clone(),
            if lote.defensor.trim().is_empty() {
                None
            } else {
                Some(lote.defensor.clone())
            },
        )
    };
    if let Some(ruta_mem) = ruta_memoria_override {
        let _ = registrar_descarte_falta_info_en(
            ruta_mem,
            &texto,
            &pred,
            def_opt.as_deref(),
            pred_loc.as_ref(),
            comentario_usuario.as_deref(),
        );
    } else {
        let _ = registrar_descarte_falta_info(
            &texto,
            &pred,
            def_opt.as_deref(),
            pred_loc.as_ref(),
            comentario_usuario.as_deref(),
        );
    }

    if let Some(c) = lote.casos.get_mut(idx) {
        c.estado = "descartado".to_string();
        if let Some(com) = comentario_usuario {
            let t = com.trim().to_string();
            if !t.is_empty() {
                c.comentario_usuario = t;
            }
        }
    }
    lote.ediciones_desde_ultima_reevaluacion =
        lote.ediciones_desde_ultima_reevaluacion.saturating_add(1);
    ordenar_y_contar_lote(&mut lote);
    guardar_lote_en(ruta_lote, &lote)?;
    Ok(lote)
}

pub fn rechazar_caso_masivo_en(
    ruta_lote: &Path,
    ruta_memoria_path: &Path,
    caso_id: &str,
    comentario_usuario: Option<String>,
) -> Result<LoteMasivo, String> {
    rechazar_caso_masivo_interno(ruta_lote, Some(ruta_memoria_path), caso_id, comentario_usuario)
}

pub fn rechazar_caso_masivo(
    caso_id: &str,
    comentario_usuario: Option<String>,
) -> Result<LoteMasivo, String> {
    rechazar_caso_masivo_interno(&ruta_lote_activo(), None, caso_id, comentario_usuario)
}

#[derive(Clone, Copy)]
enum MotivoDescarteSimple {
    Duplicado,
    NoAudiencia,
}

fn descartar_caso_simple_en(
    ruta_lote: &Path,
    ruta_memoria_override: Option<&Path>,
    caso_id: &str,
    comentario_usuario: Option<String>,
    motivo: MotivoDescarteSimple,
) -> Result<LoteMasivo, String> {
    let mut lote =
        cargar_lote_en(ruta_lote).ok_or_else(|| "No hay un lote masivo activo.".to_string())?;
    let idx = lote
        .casos
        .iter()
        .position(|c| c.id == caso_id)
        .ok_or_else(|| "No se encontró el caso dentro del lote activo.".to_string())?;
    if matches!(
        lote.casos[idx].estado.as_str(),
        "enviado" | "descartado" | "descartado_duplicado" | "descartado_no_audiencia"
    ) {
        return Err(match motivo {
            MotivoDescarteSimple::Duplicado => {
                "Este caso ya fue resuelto y no puede descartarse como duplicado.".to_string()
            }
            MotivoDescarteSimple::NoAudiencia => {
                "Este caso ya fue resuelto y no puede marcarse como no audiencia.".to_string()
            }
        });
    }

    let (texto, pred_opt, def_opt) = {
        let c = &lote.casos[idx];
        (
            texto_fuente_autentica(c),
            c.prediccion.clone(),
            if lote.defensor.trim().is_empty() {
                None
            } else {
                Some(lote.defensor.clone())
            },
        )
    };

    let com_limpio = comentario_usuario
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    match motivo {
        MotivoDescarteSimple::Duplicado => {
            // Guarda cualquier criterio escrito por el usuario en ia_aprendizaje.json sin inflar
            // aciertos ni calibrador, sin escribir fila en Excel y sin marcar falta_info.
            if pred_opt.is_some() && !texto.trim().is_empty() {
                if let Some(ruta_mem) = ruta_memoria_override {
                    let _ = registrar_confirmacion_duplicado_en(
                        ruta_mem,
                        &texto,
                        def_opt.as_deref(),
                        com_limpio.as_deref(),
                    );
                } else {
                    let _ = registrar_confirmacion_duplicado(
                        &texto,
                        def_opt.as_deref(),
                        com_limpio.as_deref(),
                    );
                }
            }
        }
        MotivoDescarteSimple::NoAudiencia => {
            if !texto.trim().is_empty() {
                if let Some(ruta_mem) = ruta_memoria_override {
                    let _ = registrar_descarte_no_audiencia_en(
                        ruta_mem,
                        &texto,
                        def_opt.as_deref(),
                        com_limpio.as_deref(),
                    );
                } else {
                    let _ = registrar_descarte_no_audiencia(
                        &texto,
                        def_opt.as_deref(),
                        com_limpio.as_deref(),
                    );
                }
            }
        }
    }

    if let Some(c) = lote.casos.get_mut(idx) {
        c.estado = match motivo {
            MotivoDescarteSimple::Duplicado => "descartado_duplicado".to_string(),
            MotivoDescarteSimple::NoAudiencia => "descartado_no_audiencia".to_string(),
        };
        if let Some(t) = com_limpio.as_ref() {
            c.comentario_usuario = t.clone();
        }
    }
    if com_limpio.is_some() {
        lote.ediciones_desde_ultima_reevaluacion =
            lote.ediciones_desde_ultima_reevaluacion.saturating_add(1);
    }

    ordenar_y_contar_lote(&mut lote);
    guardar_lote_en(ruta_lote, &lote)?;
    Ok(lote)
}

#[cfg(test)]
fn confirmar_duplicado_caso_en(
    ruta_lote: &Path,
    ruta_memoria_override: Option<&Path>,
    caso_id: &str,
    comentario_usuario: Option<String>,
) -> Result<LoteMasivo, String> {
    descartar_caso_simple_en(
        ruta_lote,
        ruta_memoria_override,
        caso_id,
        comentario_usuario,
        MotivoDescarteSimple::Duplicado,
    )
}

pub fn confirmar_duplicado_caso_masivo_en(
    ruta_lote: &Path,
    ruta_memoria_path: &Path,
    caso_id: &str,
    comentario_usuario: Option<String>,
) -> Result<LoteMasivo, String> {
    let _guard = BLOQUEO_LOTE.lock().unwrap_or_else(|e| e.into_inner());
    descartar_caso_simple_en(
        ruta_lote,
        Some(ruta_memoria_path),
        caso_id,
        comentario_usuario,
        MotivoDescarteSimple::Duplicado,
    )
}

pub fn confirmar_duplicado_caso_masivo(
    caso_id: &str,
    comentario_usuario: Option<String>,
) -> Result<LoteMasivo, String> {
    let _guard = BLOQUEO_LOTE.lock().unwrap_or_else(|e| e.into_inner());
    descartar_caso_simple_en(
        &ruta_lote_activo(),
        None,
        caso_id,
        comentario_usuario,
        MotivoDescarteSimple::Duplicado,
    )
}

pub fn descartar_no_audiencia_caso_masivo_en(
    ruta_lote: &Path,
    ruta_memoria_path: &Path,
    caso_id: &str,
    comentario_usuario: Option<String>,
) -> Result<LoteMasivo, String> {
    let _guard = BLOQUEO_LOTE.lock().unwrap_or_else(|e| e.into_inner());
    descartar_caso_simple_en(
        ruta_lote,
        Some(ruta_memoria_path),
        caso_id,
        comentario_usuario,
        MotivoDescarteSimple::NoAudiencia,
    )
}

pub fn descartar_no_audiencia_caso_masivo(
    caso_id: &str,
    comentario_usuario: Option<String>,
) -> Result<LoteMasivo, String> {
    let _guard = BLOQUEO_LOTE.lock().unwrap_or_else(|e| e.into_inner());
    descartar_caso_simple_en(
        &ruta_lote_activo(),
        None,
        caso_id,
        comentario_usuario,
        MotivoDescarteSimple::NoAudiencia,
    )
}

fn editar_recien_enviado_masivo_interno(
    ruta_lote: &Path,
    ruta_planilla_override: Option<&Path>,
    ruta_memoria_override: Option<&Path>,
    caso_id: &str,
    datos_finales: AudienciaInput,
    comentario_usuario: Option<String>,
    permitir_duplicado: bool,
) -> Result<ResultadoEnvioMasivo, String> {
    validar_audiencia(&datos_finales, true)?;
    let _guard = BLOQUEO_LOTE.lock().unwrap_or_else(|e| e.into_inner());
    let mut lote = cargar_lote_en(ruta_lote)
        .ok_or_else(|| "No hay un lote masivo activo.".to_string())?;
    let idx = lote
        .casos
        .iter()
        .position(|c| c.id == caso_id)
        .ok_or_else(|| "No se encontró el caso dentro del lote activo.".to_string())?;

    let huella_actual = lote.casos[idx]
        .huella_excel
        .clone()
        .ok_or_else(|| "Este caso no tiene una huella registrada en la planilla.".to_string())?;
    let archivo_dest = if !lote.casos[idx].archivo_destino.trim().is_empty() {
        lote.casos[idx].archivo_destino.clone()
    } else {
        lote.archivo_destino.clone()
    };

    let (totales, nueva_huella) = if let Some(ruta_pl) = ruta_planilla_override {
        let (t, _, _, nh) = actualizar_audiencia_por_huella_en_con_anterior(
            ruta_pl,
            &huella_actual,
            &datos_finales,
            permitir_duplicado,
        )?;
        (t, nh)
    } else {
        actualizar_audiencia_por_huella(
            &archivo_dest,
            &huella_actual,
            &datos_finales,
            permitir_duplicado,
        )?
    };

    let (texto_caso, pred_ant, _raw_llm, reglas_iny, _heur_apl, pred_loc, def_opt) = {
        let c = &lote.casos[idx];
        (
            texto_fuente_autentica(c),
            c.prediccion.clone().unwrap_or_else(|| datos_finales.clone()),
            c.raw_llm.clone(),
            c.reglas_inyectadas.clone(),
            c.heuristicas_aplicadas.clone(),
            c.prediccion_local.clone(),
            if lote.defensor.trim().is_empty() {
                None
            } else {
                Some(lote.defensor.clone())
            },
        )
    };
    if pred_ant != datos_finales || comentario_usuario.as_deref().is_some_and(|s| !s.trim().is_empty()) {
        // Post-envío: comparamos solo el delta del usuario respecto a lo ya enviado sin re-atribuir
        // culpa a las heurísticas post-LLM ni al LLM crudo del turno original.
        if let Some(ruta_mem) = ruta_memoria_override {
            let estado = estado_desde_settings(&AppSettings::default());
            let _ = registrar_resultado_con_rl_en(
                ruta_mem,
                &texto_caso,
                &pred_ant,
                &datos_finales,
                &estado.provider,
                &estado.model,
                &reglas_iny,
                def_opt.as_deref(),
                pred_loc.as_ref(),
                None,
                &[],
                comentario_usuario.as_deref(),
            );
        } else {
            let _ = registrar_resultado_ia_rl(
                &texto_caso,
                &pred_ant,
                &datos_finales,
                &reglas_iny,
                def_opt.as_deref(),
                pred_loc.as_ref(),
                None,
                &[],
                comentario_usuario.as_deref(),
            );
        }
        lote.ediciones_desde_ultima_reevaluacion =
            lote.ediciones_desde_ultima_reevaluacion.saturating_add(1);
    }

    if let Some(c) = lote.casos.get_mut(idx) {
        c.prediccion = Some(datos_finales);
        c.huella_excel = Some(nueva_huella);
        if let Some(com) = comentario_usuario {
            let trimmed = com.trim().to_string();
            if !trimmed.is_empty() {
                c.comentario_usuario = trimmed;
            }
        }
    }

    ordenar_y_contar_lote(&mut lote);
    guardar_lote_en(ruta_lote, &lote)?;
    let capacidad = if let Some(ruta_pl) = ruta_planilla_override {
        obtener_capacidad_planilla_en(ruta_pl)?
    } else {
        obtener_capacidad_planilla(&archivo_dest)?
    };
    Ok(ResultadoEnvioMasivo {
        lote,
        totales,
        capacidad,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn editar_recien_enviado_masivo_en(
    ruta_lote: &Path,
    ruta_planilla: &Path,
    ruta_memoria_path: &Path,
    caso_id: &str,
    datos_finales: AudienciaInput,
    comentario_usuario: Option<String>,
    permitir_duplicado: bool,
) -> Result<ResultadoEnvioMasivo, String> {
    editar_recien_enviado_masivo_interno(
        ruta_lote,
        Some(ruta_planilla),
        Some(ruta_memoria_path),
        caso_id,
        datos_finales,
        comentario_usuario,
        permitir_duplicado,
    )
}

pub fn editar_recien_enviado_masivo(
    caso_id: &str,
    datos_finales: AudienciaInput,
    comentario_usuario: Option<String>,
    permitir_duplicado: bool,
) -> Result<ResultadoEnvioMasivo, String> {
    editar_recien_enviado_masivo_interno(
        &ruta_lote_activo(),
        None,
        None,
        caso_id,
        datos_finales,
        comentario_usuario,
        permitir_duplicado,
    )
}

fn deshacer_envio_masivo_interno(
    ruta_lote: &Path,
    ruta_planilla_override: Option<&Path>,
    caso_id: &str,
) -> Result<ResultadoEnvioMasivo, String> {
    let _guard = BLOQUEO_LOTE.lock().unwrap_or_else(|e| e.into_inner());
    let mut lote = cargar_lote_en(ruta_lote)
        .ok_or_else(|| "No hay un lote masivo activo.".to_string())?;
    let idx = lote
        .casos
        .iter()
        .position(|c| c.id == caso_id)
        .ok_or_else(|| "No se encontró el caso dentro del lote activo.".to_string())?;

    let huella_actual = lote.casos[idx]
        .huella_excel
        .clone()
        .ok_or_else(|| "Este caso no tiene registro asociado en la planilla.".to_string())?;
    let archivo_dest = if !lote.casos[idx].archivo_destino.trim().is_empty() {
        lote.casos[idx].archivo_destino.clone()
    } else {
        lote.archivo_destino.clone()
    };

    let totales = if let Some(ruta_pl) = ruta_planilla_override {
        let (t, _, _) = eliminar_registro_por_huella_en_con_anterior(ruta_pl, &huella_actual)?;
        t
    } else {
        eliminar_registro_por_huella(&archivo_dest, &huella_actual)?
    };
    if let Some(c) = lote.casos.get_mut(idx) {
        c.huella_excel = None;
        c.prediccion = c.prediccion_original.clone().or_else(|| c.prediccion.clone());
        c.estado = if c.posible_falta_info {
            "falta_info".to_string()
        } else {
            "por_revisar".to_string()
        };
    }

    ordenar_y_contar_lote(&mut lote);
    guardar_lote_en(ruta_lote, &lote)?;
    let capacidad = if let Some(ruta_pl) = ruta_planilla_override {
        obtener_capacidad_planilla_en(ruta_pl)?
    } else {
        obtener_capacidad_planilla(&archivo_dest)?
    };
    Ok(ResultadoEnvioMasivo {
        lote,
        totales,
        capacidad,
    })
}

pub fn deshacer_envio_masivo_en(
    ruta_lote: &Path,
    ruta_planilla: &Path,
    caso_id: &str,
) -> Result<ResultadoEnvioMasivo, String> {
    deshacer_envio_masivo_interno(ruta_lote, Some(ruta_planilla), caso_id)
}

pub fn deshacer_envio_masivo(caso_id: &str) -> Result<ResultadoEnvioMasivo, String> {
    deshacer_envio_masivo_interno(&ruta_lote_activo(), None, caso_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn crear_docx_en_memoria(parrafos: &[&str]) -> Vec<u8> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut cursor);
            let opts = SimpleFileOptions::default();
            zip.start_file("[Content_Types].xml", opts).unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"></Types>"#).unwrap();
            zip.start_file("word/document.xml", opts).unwrap();
            let mut body = String::from(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#,
            );
            for p in parrafos {
                body.push_str("<w:p><w:r><w:t>");
                body.push_str(&p.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;"));
                body.push_str("</w:t></w:r></w:p>");
            }
            body.push_str("</w:body></w:document>");
            zip.write_all(body.as_bytes()).unwrap();
            zip.finish().unwrap();
        }
        cursor.into_inner()
    }

    #[test]
    fn test_docx_y_segmentacion_determinista_multi_estilo() {
        let docx_bytes = crear_docx_en_memoria(&[
            "Caso 1: Audiencia de imputación radicado 200016001075202600111 CARLOS PEREZ en Juzgado 1 Penal Municipal.",
            "Caso 2: Juicio oral radicado 200016001075202600222 MARIA GOMEZ aplazada por Fiscalía en Juzgado 3 Circuito.",
        ]);
        let b64 = BASE64.encode(&docx_bytes);
        let (extraido, nombre) =
            extraer_texto_fuente(None, Some("reparto_lunes.docx"), Some(&b64)).unwrap();
        assert_eq!(nombre, "reparto_lunes.docx");
        assert!(extraido.contains("CARLOS PEREZ"));
        assert!(extraido.contains("MARIA GOMEZ"));

        let casos_docx = segmentar_casos_determinista(&extraido);
        assert_eq!(casos_docx.len(), 2);
        assert!(casos_docx[0].contains("200016001075202600111"));
        assert!(casos_docx[1].contains("200016001075202600222"));

        // Separadores y saltos dobles
        let txt_sep = "1) Imputación 200016001075202600300 contra JUAN RUIZ juzgado 2\n---\n2) Acusación 200016001075202600301 contra ANA LOPEZ juzgado 4";
        assert_eq!(segmentar_casos_determinista(txt_sep).len(), 2);

        let txt_blanks = "Primer bloque radicado 200016001075202600400 realizada SI en Juzgado 1\n\nSegundo bloque radicado 200016001075202600401 aplazada NO Fiscalia";
        assert_eq!(segmentar_casos_determinista(txt_blanks).len(), 2);

        // Anclas LLM de respaldo
        let texto_corrido = "Primero juicio oral contra Pedro radicado 111. Luego audiencia preparatoria contra Luisa radicado 222.";
        let divididos = dividir_texto_por_anclas(
            texto_corrido,
            &[
                "Primero juicio oral contra Pedro".into(),
                "Luego audiencia preparatoria contra Luisa".into(),
            ],
        );
        assert_eq!(divididos.len(), 2);
        assert!(divididos[0].starts_with("Primero juicio oral"));
        assert!(divididos[1].starts_with("Luego audiencia preparatoria"));
    }

    #[test]
    fn test_segmentacion_tabla_markdown_y_duplicado_interno() {
        let md = "\
**RELACION DE AUDIENCIAS, DEFENSOR LUIS RICARDO CADENA**

|  |  |  |
| --- | --- | --- |
| **CLASE DE AUDIENCIA** | **FECHA Y HORA** | **PROCESADO Y RADICADO** | **JUZGADO** | **SE REALIZO** | **OBSERVACIONES** |
| **PREPARATORIA** | **25/9/2026** **HORA: 11:00 AM** | **CAMILO CANTILLO** 08001-60-99031-2019-00039-00 | **JUZGADO 4 PENAL** | **NO** | **Aplazada** |
| **JUICIO ORAL** | **8/10/2026** **HORA: 10:00 AM** | **JOSE NAVARRO** 20001-60-01086-2022-00419 | **JUZGADO 8 PENAL** | **NO** | **Cita 1** |
| **JUICIO ORAL** | **8/10/2026** **HORA: 10:00 AM** | **JOSE NAVARRO** 20001-60-01086-2022-00419 | **JUZGADO 8 PENAL** | **SI** | **Cita 2 duplicada** |
";
        let segs = segmentar_casos_determinista(md);
        assert_eq!(segs.len(), 3);
        assert!(segs[0].contains("CLASE DE AUDIENCIA: PREPARATORIA"));
        assert!(segs[0].contains("08001-60-99031-2019-00039-00"));

        let ruta_txt = Path::new("../Archivo_con_audiencias_1.txt");
        if ruta_txt.exists() {
            let bytes = fs::read(ruta_txt).unwrap();
            let b64 = BASE64.encode(&bytes);
            let (txt, _) =
                extraer_texto_fuente(None, Some("Archivo_con_audiencias_1.txt"), Some(&b64)).unwrap();
            let reales = segmentar_casos_determinista(&txt);
            assert_eq!(
                reales.len(),
                46,
                "Archivo_con_audiencias_1.txt debe segmentarse exactamente en 46 casos"
            );
        }

        // Duplicado interno dentro del lote
        let dup_aud = AudienciaInput {
            radicado: "200016001086202200419 JOSE NAVARRO".into(),
            tipo: "Audiencia de juicio oral".into(),
            fecha: "08/10/2026".into(),
            hora: "10:00".into(),
            juzgado: "Juzgado 8 Penal".into(),
            realizada: "NO".into(),
            motivo: "Fiscalía".into(),
            observaciones: "Obs".into(),
        };
        let mut lote = LoteMasivo {
            id: "lote-dup".into(),
            casos: vec![
                CasoMasivo {
                    id: "c1".into(),
                    indice: 0,
                    estado: "por_revisar".into(),
                    confianza_porcentaje: 90,
                    prediccion: Some(dup_aud.clone()),
                    ..Default::default()
                },
                CasoMasivo {
                    id: "c2".into(),
                    indice: 1,
                    estado: "por_revisar".into(),
                    confianza_porcentaje: 85,
                    prediccion: Some(dup_aud),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        ordenar_y_contar_lote(&mut lote);
        assert!(lote.casos[0].posible_duplicado.is_none());
        assert_eq!(lote.casos[1].posible_duplicado.as_ref().unwrap().numero, 1);
    }

    #[tokio::test]
    #[ignore = "Prueba en vivo con API real sobre Archivo_con_audiencias_1.txt"]
    async fn test_live_masivo_archivo_audiencias_1() {
        let ruta_txt = Path::new("../Archivo_con_audiencias_1.txt");
        assert!(
            ruta_txt.exists(),
            "Debe existir Archivo_con_audiencias_1.txt en la raíz del proyecto"
        );
        let bytes = fs::read(ruta_txt).unwrap();
        let b64 = BASE64.encode(&bytes);
        let (texto_bruto, fuente) =
            extraer_texto_fuente(None, Some("Archivo_con_audiencias_1.txt"), Some(&b64)).unwrap();
        assert_eq!(fuente, "Archivo_con_audiencias_1.txt");

        let fragmentos = segmentar_casos_hibrido(&texto_bruto).await;
        assert_eq!(fragmentos.len(), 46, "Se esperaban 46 casos del archivo adjunto");

        let defensor = "LUIS RICARDO CADENA CHAVEZ";
        let ctx = Arc::new(
            tokio::task::spawn_blocking(move || preparar_contexto_extraccion_defensor(Some(defensor)))
                .await
                .unwrap(),
        );

        let mut lote = LoteMasivo {
            id: "live-archivo-1".into(),
            creado: Local::now().to_rfc3339(),
            archivo_destino: "LUIS_CADENA_OCTUBRE_2026.xlsx".into(),
            defensor: defensor.into(),
            fuente_nombre: fuente,
            total_casos: fragmentos.len(),
            procesados: 0,
            ediciones_desde_ultima_reevaluacion: 0,
            casos: fragmentos
                .into_iter()
                .enumerate()
                .map(|(i, frag)| CasoMasivo {
                    id: format!("live-c{}", i + 1),
                    indice: i,
                    texto_original: frag,
                    estado: "pendiente".into(),
                    archivo_destino: "LUIS_CADENA_OCTUBRE_2026.xlsx".into(),
                    ..Default::default()
                })
                .collect(),
        };

        let t0 = std::time::Instant::now();
        let lote_shared = Arc::new(tokio::sync::Mutex::new(lote.clone()));
        let sem = Arc::new(Semaphore::new(MAX_CONCURRENCIA_MASIVO));
        let mut handles = Vec::with_capacity(lote.casos.len());

        for idx in 0..lote.casos.len() {
            let sem_c = sem.clone();
            let ctx_c = ctx.clone();
            let lote_c = lote_shared.clone();
            let texto_c = lote.casos[idx].texto_original.clone();
            handles.push(tokio::spawn(async move {
                let _permit = sem_c.acquire().await.unwrap();
                let res = extraer_con_backoff(&texto_c, &ctx_c).await;
                let mut g = lote_c.lock().await;
                if let Some(c) = g.casos.get_mut(idx) {
                    match res {
                        Ok(out) => aplicar_resultado_ia_a_caso(c, out, &[]),
                        Err(err) => {
                            c.estado = "error".into();
                            c.error_msg = Some(err);
                        }
                    }
                }
            }));
        }
        for h in handles {
            let _ = h.await;
        }
        let elapsed = t0.elapsed();

        lote = lote_shared.lock().await.clone();
        let (procesados, por_revisar, falta_info, errores) = ordenar_y_contar_lote(&mut lote);
        let dups: Vec<&CasoMasivo> = lote
            .casos
            .iter()
            .filter(|c| c.posible_duplicado.is_some())
            .collect();

        println!("=== REPORTE LIVE MASIVO: Archivo_con_audiencias_1.txt ===");
        println!(
            "Total={} | Procesados={} | Por revisar={} | Falta info={} | Errores={} | Duplicados internos={} | Tiempo={:.2}s",
            lote.total_casos,
            procesados,
            por_revisar,
            falta_info,
            errores,
            dups.len(),
            elapsed.as_secs_f64()
        );

        println!("\n--- TOP 5 MAYOR CONFIANZA ---");
        for c in lote.casos.iter().filter(|c| c.estado == "por_revisar").take(5) {
            let p = c.prediccion.as_ref().unwrap();
            println!(
                "Caso #{:02} | {}% (subible={:.2}) | rad='{}' | tipo='{}' | {} {} | real={} ({}) | juz='{}'",
                c.indice + 1,
                c.confianza_porcentaje,
                c.prob_subible,
                p.radicado,
                p.tipo,
                p.fecha,
                p.hora,
                p.realizada,
                p.motivo,
                p.juzgado
            );
        }

        println!("\n--- CASOS EN FALTA DE INFORMACION ---");
        for c in lote.casos.iter().filter(|c| c.estado == "falta_info") {
            let p = c.prediccion.as_ref().unwrap();
            println!(
                "Caso #{:02} | {}% (subible={:.2}) | rad='{}' | hora='{}' | dudas={:?} | preg='{}'",
                c.indice + 1,
                c.confianza_porcentaje,
                c.prob_subible,
                p.radicado,
                p.hora,
                c.campos_dudosos,
                c.pregunta_falta_info
            );
        }

        println!("\n--- DUPLICADOS INTERNOS DETECTADOS ---");
        for c in &dups {
            let d = c.posible_duplicado.as_ref().unwrap();
            let p = c.prediccion.as_ref().unwrap();
            println!(
                "Caso #{:02} duplicado de Caso #{} | rad='{}' | fecha={}",
                c.indice + 1,
                d.numero,
                p.radicado,
                p.fecha
            );
        }

        println!("\n--- CASOS CLAVE (filas 8,9,15,19,20,23,25,29,48 -> casos #3,#4,#10,#14,#15,#18,#20,#24,#43) ---");
        let clave_nums = [3usize, 4, 10, 14, 15, 18, 20, 24, 43];
        for n in clave_nums {
            if let Some(c) = lote.casos.iter().find(|c| c.indice + 1 == n) {
                let p = c.prediccion.as_ref();
                println!(
                    "Caso #{:02} [{}] {}% (sub={:.2}) | dup={:?} | rad='{}' | fecha='{}' | hora='{}' | real='{}' | mot='{}' | preg='{}'",
                    n,
                    c.estado,
                    c.confianza_porcentaje,
                    c.prob_subible,
                    c.posible_duplicado.as_ref().map(|d| d.numero),
                    p.map(|x| x.radicado.as_str()).unwrap_or(""),
                    p.map(|x| x.fecha.as_str()).unwrap_or(""),
                    p.map(|x| x.hora.as_str()).unwrap_or(""),
                    p.map(|x| x.realizada.as_str()).unwrap_or(""),
                    p.map(|x| x.motivo.as_str()).unwrap_or(""),
                    c.pregunta_falta_info
                );
            }
        }

        // Guardar Top 5 en un Excel temporal y probar capacidad + edición/deshacer por huella
        let dir_tmp = std::env::temp_dir().join(format!("lokus_live_masivo_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir_tmp);
        fs::create_dir_all(&dir_tmp).unwrap();
        let ruta_xlsx = dir_tmp.join("test_masivo.xlsx");
        crate::excel::crear_copia_plantilla_en(&ruta_xlsx, Some(defensor)).unwrap();

        let mut enviadas = Vec::new();
        for c in lote.casos.iter().filter(|c| c.estado == "por_revisar").take(5) {
            if let Some(ref p) = c.prediccion {
                if validar_audiencia(p, true).is_ok() {
                    crate::excel::guardar_nueva_audiencia_en(&ruta_xlsx, p, true).unwrap();
                    enviadas.push((c.indice + 1, p.clone(), calcular_huella_audiencia(p)));
                }
            }
        }
        let cap = crate::excel::obtener_capacidad_planilla_en(&ruta_xlsx).unwrap();
        println!(
            "\n--- PRUEBA EXCEL AISLADA ---\nEnviadas al Excel: {} | Capacidad: {}/{} ({} libres)",
            enviadas.len(),
            cap.registros_actuales,
            cap.capacidad_maxima,
            cap.disponibles
        );
        if let Some((_, mut primera, huella)) = enviadas.into_iter().next() {
            primera.observaciones = format!("{} [Editada por huella]", primera.observaciones);
            let (_, _, _, nueva_h) = crate::excel::actualizar_audiencia_por_huella_en_con_anterior(
                &ruta_xlsx,
                &huella,
                &primera,
                true,
            )
            .unwrap();
            let (tot_desp, _, _) =
                crate::excel::eliminar_registro_por_huella_en_con_anterior(&ruta_xlsx, &nueva_h)
                    .unwrap();
            println!(
                "Edit/Undo por huella OK -> registros tras deshacer 1 caso: {}",
                tot_desp.num_registros
            );
        }

        let _ = fs::remove_dir_all(&dir_tmp);
        assert_eq!(errores, 0, "No debe haber errores de red/API en los 46 casos");
    }

    #[test]
    fn test_segmentacion_archivos_reales_carpeta_masivo() {
        let carpeta = Path::new("../Archivos_reales_para_entrenamiento_masivo");
        if !carpeta.exists() {
            return;
        }

        // 1) WhatsApp mixto (5 casos agrupados + 4 mensajes individuales = 9 casos)
        let ruta_wa = carpeta.join("Lo_que_le_mandan_en_texto_por_whatsapp.txt");
        if ruta_wa.exists() {
            let b64 = BASE64.encode(fs::read(&ruta_wa).unwrap());
            let (txt, _) =
                extraer_texto_fuente(None, Some("Lo_que_le_mandan_en_texto_por_whatsapp.txt"), Some(&b64))
                    .unwrap();
            let casos = segmentar_casos_determinista(&txt);
            assert_eq!(casos.len(), 9, "WhatsApp debe segmentarse en 9 casos: {:?}", casos);
            assert!(!casos[0].contains("[10:05 PM"));
            assert!(!casos[0].to_lowercase().contains("lo que le mandan"));
        }

        // 2) Todos los .docx reales de la carpeta deben segmentarse en >= 10 casos limpios
        let docx_esperados = [
            ("20-10-2026 AL 24-11-2026  ACTUALIZACION.docx", 25usize),
            ("INFORME DEL 20 DE OCTUBRE AL 20 DE NOVIEMBRE 2026 - DEFENSORIA PUBLICA.docx", 90),
            ("INFORME MES NOVIEMBRE 2026.docx", 70),
            ("INFORME OCT - NOV 2026.docx", 35),
            ("informe noviembre 2026.docx", 12),
        ];
        for (nombre, min_casos) in docx_esperados {
            let ruta = carpeta.join(nombre);
            if !ruta.exists() {
                continue;
            }
            let b64 = BASE64.encode(fs::read(&ruta).unwrap());
            let (txt, _) = extraer_texto_fuente(None, Some(nombre), Some(&b64)).unwrap();
            let casos = segmentar_casos_determinista(&txt);
            assert!(
                casos.len() >= min_casos,
                "{} segmentó {} casos (esperado >= {}): primero={:?}",
                nombre,
                casos.len(),
                min_casos,
                casos.first()
            );
        }
    }

    #[tokio::test]
    #[ignore = "Entrenamiento/benchmark en vivo sobre Archivos_reales_para_entrenamiento_masivo"]
    async fn test_live_entrenamiento_carpeta_real() {
        let carpeta = Path::new("../Archivos_reales_para_entrenamiento_masivo");
        assert!(carpeta.exists(), "Debe existir ../Archivos_reales_para_entrenamiento_masivo");

        let mut muestras: Vec<(String, String, String)> = Vec::new(); // (fuente, defensor, texto_caso)

        let ruta_wa = carpeta.join("Lo_que_le_mandan_en_texto_por_whatsapp.txt");
        if ruta_wa.exists() {
            let b64 = BASE64.encode(fs::read(&ruta_wa).unwrap());
            let (txt, _) =
                extraer_texto_fuente(None, Some("Lo_que_le_mandan_en_texto_por_whatsapp.txt"), Some(&b64))
                    .unwrap();
            let casos = segmentar_casos_determinista(&txt);
            println!("[WhatsApp] segmentados={}", casos.len());
            for c in casos {
                muestras.push(("WhatsApp".into(), "Defensor Prueba Real".into(), c));
            }
        }

        let archivos_docx = [
            ("20-10-2026 AL 24-11-2026  ACTUALIZACION.docx", "Defensor Prueba Real"),
            ("INFORME DEL 20 DE OCTUBRE AL 20 DE NOVIEMBRE 2026 - DEFENSORIA PUBLICA.docx", "Defensor Prueba Real"),
            ("INFORME MES NOVIEMBRE 2026.docx", "Defensor Prueba A"),
            ("INFORME OCT - NOV 2026.docx", "Defensor Prueba B"),
            ("informe noviembre 2026.docx", "Defensor Prueba Real"),
        ];
        for (nombre, def) in archivos_docx {
            let ruta = carpeta.join(nombre);
            let b64 = BASE64.encode(fs::read(&ruta).unwrap());
            let (txt, _) = extraer_texto_fuente(None, Some(nombre), Some(&b64)).unwrap();
            let casos = segmentar_casos_determinista(&txt);
            println!("[{}] segmentados={}", nombre, casos.len());
            // Tomar hasta 4 casos representativos por archivo (incluyendo el más corto y primeros 3)
            let mut indices = vec![0usize, 1, 2];
            if let Some((min_i, _)) = casos
                .iter()
                .enumerate()
                .skip(3)
                .min_by_key(|(_, s)| s.chars().count())
            {
                indices.push(min_i);
            } else if casos.len() > 3 {
                indices.push(3);
            }
            for i in indices {
                if let Some(c) = casos.get(i) {
                    muestras.push((nombre.into(), def.into(), c.clone()));
                }
            }
        }

        println!("Total casos en benchmark mixto en vivo: {}", muestras.len());
        let ctx = Arc::new(
            tokio::task::spawn_blocking(|| preparar_contexto_extraccion_defensor(Some("Defensor Prueba Real")))
                .await
                .unwrap(),
        );
        let sem = Arc::new(Semaphore::new(MAX_CONCURRENCIA_MASIVO));
        let res_vec = Arc::new(tokio::sync::Mutex::new(Vec::new()));
        let t0 = std::time::Instant::now();
        let mut handles = Vec::new();
        for (idx, (fuente, _def, texto_c)) in muestras.iter().enumerate() {
            let sem_c = sem.clone();
            let ctx_c = ctx.clone();
            let res_c = res_vec.clone();
            let fuente_c = fuente.clone();
            let txt_c = texto_c.clone();
            handles.push(tokio::spawn(async move {
                let _permit = sem_c.acquire().await.unwrap();
                let ext = extraer_con_backoff(&txt_c, &ctx_c).await;
                res_c.lock().await.push((idx, fuente_c, txt_c, ext));
            }));
        }
        for h in handles {
            let _ = h.await;
        }
        let elapsed = t0.elapsed();
        let mut items = res_vec.lock().await.clone();
        items.sort_by_key(|x| x.0);

        let mut errores = 0usize;
        let mut falta = 0usize;
        let mut rev = 0usize;
        for (idx, fuente, txt, res) in &items {
            match res {
                Ok(out) => {
                    let mut caso = CasoMasivo {
                        id: format!("bm-{}", idx + 1),
                        indice: *idx,
                        texto_original: txt.clone(),
                        ..Default::default()
                    };
                    aplicar_resultado_ia_a_caso(&mut caso, out.clone(), &[]);
                    if caso.estado == "falta_info" {
                        falta += 1;
                    } else {
                        rev += 1;
                    }
                    let p = caso.prediccion.as_ref().unwrap();
                    println!(
                        "#{:02} [{}] {} ({}% | sub={:.2}) rad='{}' fecha='{}' hora='{}' juz='{}' real='{}' ({}) preg='{}'",
                        idx + 1,
                        fuente.chars().take(18).collect::<String>(),
                        caso.estado,
                        caso.confianza_porcentaje,
                        caso.prob_subible,
                        p.radicado,
                        p.fecha,
                        p.hora,
                        p.juzgado,
                        p.realizada,
                        p.motivo,
                        caso.pregunta_falta_info
                    );
                }
                Err(e) => {
                    errores += 1;
                    println!("#{:02} [{}] ERROR: {}", idx + 1, fuente, e);
                }
            }
        }
        println!(
            "=== RESUMEN BENCHMARK REAL === Total={} | PorRevisar={} | FaltaInfo={} | Errores={} | Tiempo={:.2}s",
            items.len(),
            rev,
            falta,
            errores,
            elapsed.as_secs_f64()
        );
        assert_eq!(errores, 0);
    }

    #[test]
    fn test_extraccion_y_segmentacion_pdfs_reales_carpeta_masivo() {
        // Un PDF corrupto no debe generar panic ni colgar la aplicación
        let err_corrupto = extraer_texto_desde_pdf_bytes(b"esto-no-es-un-pdf-valido").unwrap_err();
        assert!(!err_corrupto.is_empty());

        // Texto con dos radicados distintos no debe clasificarse como acta única
        let multi_txt = "RAMA JUDICIAL DEL PODER PUBLICO ACTA AUDIENCIA\n\
            Radicado 20001600107520205087100 procesado JUAN PEREZ.\n\n\
            RAMA JUDICIAL DEL PODER PUBLICO ACTA AUDIENCIA\n\
            Radicado 20001600107520215546300 procesado PEDRO GOMEZ.";
        assert!(!es_acta_judicial_unica(multi_txt));

        let carpeta = Path::new("../Archivos_reales_para_entrenamiento_masivo");
        if !carpeta.exists() {
            return;
        }
        let pdfs_esperados = [
            ("2020-50871 -J801MPAL.pdf", "20001600107520205087100"),
            ("2021-55463 J8M.pdf", "20001600107520215546300"),
            ("2022-50111 j10m.pdf", "20001600107520225011100"),
            ("2023-15970 J801PMFC.pdf", "20001600107520231597000"),
            ("2025-00501 J11 MPAL.pdf", "20001600108620250050100"),
            ("39_ActaAudienciaRealizada2023-00384.pdf", "20001600108620230038400"),
        ];
        for (nombre, rad_esperado) in pdfs_esperados {
            let ruta = carpeta.join(nombre);
            if !ruta.exists() {
                continue;
            }
            let b64 = BASE64.encode(fs::read(&ruta).unwrap());
            let (txt, fuente) = extraer_texto_fuente(None, Some(nombre), Some(&b64))
                .unwrap_or_else(|e| panic!("Falló extracción de {}: {}", nombre, e));
            assert_eq!(fuente, nombre);
            let digitos: String = txt.chars().filter(|c| c.is_ascii_digit()).collect();
            assert!(
                digitos.contains(rad_esperado),
                "{} no conservó dígitos del radicado {}: preview={:?}",
                nombre,
                rad_esperado,
                txt.chars().take(300).collect::<String>()
            );
            assert!(
                es_acta_judicial_unica(&txt),
                "{} debe detectarse como acta judicial única (len={}, tabla={}, wa={}, preview={:?})",
                nombre,
                txt.chars().count(),
                segmentar_tabla_pipes(&txt).len(),
                segmentar_whatsapp(&txt).len(),
                txt.chars().take(600).collect::<String>()
            );
            let casos = segmentar_casos_determinista(&txt);
            assert_eq!(
                casos.len(),
                1,
                "{} debe segmentarse como 1 acta íntegra y dio {}",
                nombre,
                casos.len()
            );
        }
    }

    #[tokio::test]
    #[ignore = "Prueba en vivo de las 6 actas PDF reales"]
    async fn test_live_pdfs_carpeta_real() {
        let carpeta = Path::new("../Archivos_reales_para_entrenamiento_masivo");
        assert!(carpeta.exists(), "Debe existir ../Archivos_reales_para_entrenamiento_masivo");
        let nombres = [
            "2020-50871 -J801MPAL.pdf",
            "2021-55463 J8M.pdf",
            "2022-50111 j10m.pdf",
            "2023-15970 J801PMFC.pdf",
            "2025-00501 J11 MPAL.pdf",
            "39_ActaAudienciaRealizada2023-00384.pdf",
        ];

        let ctx = Arc::new(
            tokio::task::spawn_blocking(|| preparar_contexto_extraccion_defensor(Some("Defensor Prueba Real")))
                .await
                .unwrap(),
        );
        let mut errores = 0usize;
        for (idx, nombre) in nombres.iter().enumerate() {
            let ruta = carpeta.join(nombre);
            let b64 = BASE64.encode(fs::read(&ruta).unwrap());
            let (txt, _) = extraer_texto_fuente(None, Some(nombre), Some(&b64)).unwrap();
            let casos = segmentar_casos_hibrido(&txt).await;
            println!(
                "[PDF {:02}] {} -> chars={} segs={}",
                idx + 1,
                nombre,
                txt.chars().count(),
                casos.len()
            );
            assert_eq!(casos.len(), 1, "Cada acta PDF real debe permanecer en 1 segmento");
            match extraer_con_backoff(&casos[0], &ctx).await {
                Ok(out) => {
                    let mut caso = CasoMasivo {
                        id: format!("pdf-{}", idx + 1),
                        indice: idx,
                        texto_original: casos[0].clone(),
                        ..Default::default()
                    };
                    aplicar_resultado_ia_a_caso(&mut caso, out, &[]);
                    let p = caso.prediccion.as_ref().unwrap();
                    println!(
                        "   -> estado={} ({}% | sub={:.2}) rad='{}' tipo='{}' fecha='{}' hora='{}' juz='{}' real='{}' ({}) obs='{}' preg='{}'",
                        caso.estado,
                        caso.confianza_porcentaje,
                        caso.prob_subible,
                        p.radicado,
                        p.tipo,
                        p.fecha,
                        p.hora,
                        p.juzgado,
                        p.realizada,
                        p.motivo,
                        p.observaciones.chars().take(90).collect::<String>(),
                        caso.pregunta_falta_info
                    );
                }
                Err(e) => {
                    errores += 1;
                    println!("   -> ERROR: {}", e);
                }
            }
        }
        assert_eq!(errores, 0, "Todas las actas PDF deben procesarse sin error de API");
    }

    #[test]
    fn test_confirmar_duplicado_caso_masivo_aprende_sin_falta_info() {
        let base_tmp = std::env::temp_dir().join(format!(
            "lokus_test_dup_masivo_{}",
            std::process::id()
        ));
        let _ = fs::create_dir_all(&base_tmp);
        let ruta_lote = base_tmp.join("lote.json");
        let ruta_mem = base_tmp.join("memoria_ia.json");

        let pred = AudienciaInput {
            radicado: "200016001075202600001 JUAN PEREZ".into(),
            tipo: "Audiencia de juicio oral".into(),
            fecha: "19/01/2026".into(),
            hora: "09:00".into(),
            juzgado: "Juzgado 1 Penal del Circuito de Valledupar".into(),
            realizada: "SI".into(),
            motivo: "".into(),
            observaciones: "Audiencia repetida en el acta.".into(),
        };
        let lote = LoteMasivo {
            id: "lote-dup-confirm".into(),
            archivo_destino: "enero_2026.xlsx".into(),
            defensor: "Dra. Laura Gómez".into(),
            total_casos: 1,
            casos: vec![CasoMasivo {
                id: "c-dup".into(),
                indice: 19,
                texto_original: "Caso #20 repetido: Juicio oral radicado 200016001075202600001 JUAN PEREZ en Juzgado 1 Penal del Circuito, realizada SI.".into(),
                estado: "por_revisar".into(),
                confianza_porcentaje: 64,
                prediccion: Some(pred),
                posible_duplicado: Some(DuplicadoDetectado {
                    numero: 18,
                    fila_excel: 24,
                    radicado: "200016001075202600001 JUAN PEREZ".into(),
                    fecha: "19/01/2026".into(),
                    hora: "09:00".into(),
                    tipo: "Audiencia de juicio oral".into(),
                    juzgado: "Juzgado 1 Penal del Circuito de Valledupar".into(),
                }),
                ..Default::default()
            }],
            ..Default::default()
        };
        guardar_lote_en(&ruta_lote, &lote).unwrap();

        let lote_actualizado = confirmar_duplicado_caso_en(
            &ruta_lote,
            Some(&ruta_mem),
            "c-dup",
            Some("Siempre viene duplicada en las actas del despacho".into()),
        )
        .unwrap();

        assert_eq!(lote_actualizado.casos[0].estado, "descartado_duplicado");
        assert_eq!(
            lote_actualizado.casos[0].comentario_usuario,
            "Siempre viene duplicada en las actas del despacho"
        );
        assert_eq!(lote_actualizado.procesados, 1);
        assert_eq!(lote_actualizado.ediciones_desde_ultima_reevaluacion, 1);

        let mem = crate::aprendizaje::cargar_memoria_en(&ruta_mem);
        assert_eq!(mem.aciertos, 0);
        assert!(mem.correcciones.is_empty());
        assert!(mem.ejemplos_aciertos.is_empty());
        assert!(
            mem.hechos_semanticos
                .iter()
                .any(|h| h.contenido.contains("Siempre viene duplicada en las actas del despacho")),
            "El comentario al confirmar duplicado debe guardarse en memoria_ia.json"
        );
        assert_eq!(
            mem.calibrador_confianza.muestras_confianza, 0,
            "Confirmar duplicado no debe registrar muestras en el calibrador de confianza"
        );
        assert_eq!(
            mem.calibrador_confianza.muestras_suficiencia, 0,
            "Confirmar duplicado no debe registrar un rechazo extra de falta_info"
        );

        // Un caso ya resuelto no debe poder volver a descartarse ni enviarse doblemente
        let err_redesc = confirmar_duplicado_caso_en(&ruta_lote, Some(&ruta_mem), "c-dup", None)
            .unwrap_err();
        assert!(err_redesc.contains("ya fue resuelto"));

        let _ = fs::remove_dir_all(&base_tmp);
    }

    #[test]
    fn test_masivo_guardias_estado_y_restauracion_prediccion_original() {
        let pred_orig = AudienciaInput {
            radicado: "200016001075202600009 JUAN PEREZ".into(),
            tipo: "Audiencia de juicio oral".into(),
            fecha: "20/02/2026".into(),
            hora: "10:00".into(),
            juzgado: "Juzgado 1 Penal del Circuito de Valledupar".into(),
            realizada: "SI".into(),
            motivo: String::new(),
            observaciones: String::new(),
        };
        let mut caso = CasoMasivo {
            id: "c-g1".into(),
            indice: 0,
            texto_original: "Caso juicio oral".into(),
            ..Default::default()
        };
        let out = AiAudienciaOutput {
            radicado: pred_orig.radicado.clone(),
            tipo_audiencia: pred_orig.tipo.clone(),
            fecha: pred_orig.fecha.clone(),
            hora: pred_orig.hora.clone(),
            juzgado: pred_orig.juzgado.clone(),
            se_realizo: pred_orig.realizada.clone(),
            motivo: String::new(),
            observaciones: String::new(),
            confianza_global: 0.9,
            banda_triaje: "listo_revisar".into(),
            prob_subible: 0.92,
            ..Default::default()
        };
        aplicar_resultado_ia_a_caso(&mut caso, out, &[]);
        assert!(caso.prediccion_original.is_some());
        assert_eq!(caso.prediccion_original, caso.prediccion);
        assert_eq!(caso.prediccion_original.as_ref().unwrap().radicado, pred_orig.radicado);
        assert!(!caso.aprendizaje_registrado);

        let base_tmp = std::env::temp_dir().join(format!(
            "lokus_test_masivo_guards_{}",
            std::process::id()
        ));
        let _ = fs::create_dir_all(&base_tmp);
        let ruta_lote = base_tmp.join("lote.json");
        let mut caso_env = caso.clone();
        caso_env.estado = "enviado".into();
        let lote = LoteMasivo {
            id: "l-guards".into(),
            archivo_destino: "enero_2026.xlsx".into(),
            total_casos: 1,
            casos: vec![caso_env],
            ..Default::default()
        };
        guardar_lote_en(&ruta_lote, &lote).unwrap();
        let err_dup =
            confirmar_duplicado_caso_en(&ruta_lote, None, "c-g1", None).unwrap_err();
        assert!(err_dup.contains("ya fue resuelto"));

        let _ = fs::remove_dir_all(&base_tmp);
    }

    #[test]
    fn test_guardar_edicion_caso_masivo_no_envia_y_preserva_original_para_rl() {
        let dir = std::env::temp_dir().join(format!(
            "lokus_test_guardar_edicion_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_millis()
        ));
        fs::create_dir_all(&dir).unwrap();
        let _cleanup = TempStressDir(dir.clone());
        let ruta_planilla = dir.join("planilla.xlsx");
        crate::excel::crear_copia_plantilla_en(&ruta_planilla, Some("Dra. Ana Demo")).unwrap();
        let ruta_lote = dir.join("lote.json");
        let ruta_mem = dir.join("mem.json");

        let pred_orig = AudienciaInput {
            radicado: "JUAN EJEMPLO - 200016001075202600111".into(),
            tipo: "Audiencia de acusación".into(),
            fecha: "10/11/2026".into(),
            hora: "09:00".into(),
            juzgado: "J2PCA".into(),
            realizada: "SI".into(),
            motivo: String::new(),
            observaciones: "Original IA".into(),
        };
        let lote = LoteMasivo {
            id: "lote-edit".into(),
            creado: "2026-12-22T10:00:00Z".into(),
            archivo_destino: "planilla.xlsx".into(),
            defensor: "Dra. Ana Demo".into(),
            fuente_nombre: "doc.docx".into(),
            total_casos: 1,
            procesados: 1,
            ediciones_desde_ultima_reevaluacion: 0,
            casos: vec![CasoMasivo {
                id: "c-1".into(),
                indice: 0,
                texto_original: "J2PCA acusación 10/11/2026 09:00".into(),
                estado: "falta_info".into(),
                prediccion: Some(pred_orig.clone()),
                prediccion_original: Some(pred_orig.clone()),
                posible_falta_info: true,
                pregunta_falta_info: "¿Confirmar despacho?".into(),
                ..Default::default()
            }],
        };
        guardar_lote_en(&ruta_lote, &lote).unwrap();

        let editado = AudienciaInput {
            juzgado: "Juzgado 2 Penal del Circuito".into(),
            realizada: "NO".into(),
            motivo: "Fiscalía".into(),
            observaciones: "Editado por usuario".into(),
            ..pred_orig.clone()
        };

        let post_guardar = guardar_edicion_caso_masivo_en(
            &ruta_lote,
            &ruta_planilla,
            "c-1",
            editado.clone(),
            Some("J2PCA es Juzgado 2 Penal del Circuito".into()),
        )
        .unwrap();
        assert_eq!(post_guardar.casos[0].estado, "por_revisar");
        assert!(post_guardar.casos[0].editado_manualmente);
        assert!(!post_guardar.casos[0].posible_falta_info);
        assert_eq!(
            post_guardar.casos[0].prediccion.as_ref().unwrap().juzgado,
            "Juzgado 2 Penal del Circuito"
        );
        assert_eq!(
            post_guardar.casos[0].prediccion_original.as_ref().unwrap().juzgado,
            "J2PCA"
        );
        assert_eq!(
            post_guardar.casos[0].comentario_usuario,
            "J2PCA es Juzgado 2 Penal del Circuito"
        );
        let (regs_antes, _, _) = leer_archivo_en(&ruta_planilla).unwrap();
        assert!(regs_antes.is_empty(), "Guardar cambios NO debe escribir en Excel todavía");

        // Re-evaluar pendientes NO debe sobrescribir el caso editado manualmente
        let rt = tokio::runtime::Runtime::new().unwrap();
        let ctx = Arc::new(crate::ai::preparar_contexto_extraccion_con_estado(
            crate::aprendizaje::MemoriaAprendizaje::default(),
            AppSettings::default(),
            crate::models::IndicePriorsExcel::default(),
            Some("Dra. Ana Demo"),
            None,
            false,
        ));
        let post_reeval = rt
            .block_on(ejecutar_workers_aislado_en(&ruta_lote, &ruta_planilla, ctx, true))
            .unwrap();
        assert_eq!(
            post_reeval.casos[0].prediccion.as_ref().unwrap().juzgado,
            "Juzgado 2 Penal del Circuito",
            "Re-evaluar pendientes debe respetar los cambios guardados manualmente"
        );
        assert_eq!(
            post_reeval.casos[0].prediccion_original.as_ref().unwrap().juzgado,
            "J2PCA"
        );

        // Simular envío masivo (sin comentario explícito): debe conservar y aprender el comentario guardado
        let res_envio = enviar_caso_masivo_en(
            &ruta_lote,
            &ruta_planilla,
            &ruta_mem,
            "c-1",
            editado.clone(),
            None,
            false,
        )
        .unwrap();
        assert_eq!(res_envio.lote.casos[0].estado, "enviado");
        assert_eq!(
            res_envio.lote.casos[0].comentario_usuario,
            "J2PCA es Juzgado 2 Penal del Circuito"
        );
        let (regs_despues, _, _) = leer_archivo_en(&ruta_planilla).unwrap();
        assert_eq!(regs_despues.len(), 1);
        assert_eq!(regs_despues[0].juzgado, "Juzgado 2 Penal del Circuito");
        assert_eq!(regs_despues[0].realizada, "NO");
        assert_eq!(regs_despues[0].motivo, "Fiscalía");

        let mem = crate::aprendizaje::cargar_memoria_en(&ruta_mem);
        assert!(
            !mem.correcciones.is_empty(),
            "Al enviar después de guardar cambios, IA debe aprender del delta contra prediccion_original"
        );
        assert_eq!(
            mem.correcciones[0].nota_usuario,
            "J2PCA es Juzgado 2 Penal del Circuito",
            "El comentario guardado debe llegar al aprendizaje aunque el envío pase None"
        );
    }

    #[test]
    fn test_masivo_calibrador_aprendido_supera_pregunta_cruda_falta_info() {
        let mut caso_frio = CasoMasivo {
            id: "c-frio".into(),
            indice: 0,
            texto_original: "Audiencia 200016001075202600001".into(),
            ..Default::default()
        };
        let out_frio = AiAudienciaOutput {
            radicado: "200016001075202600001 CARLOS".into(),
            tipo_audiencia: "Audiencia de juicio oral".into(),
            fecha: "10/03/2026".into(),
            hora: String::new(),
            juzgado: "Juzgado 1 Penal del Circuito".into(),
            se_realizo: "SI".into(),
            confianza_global: 0.58,
            banda_triaje: "posible_falta_info".into(),
            prob_subible: 0.40,
            pregunta_falta_info: "Falta hora".into(),
            ..Default::default()
        };
        aplicar_resultado_ia_a_caso(&mut caso_frio, out_frio, &[]);
        assert_eq!(caso_frio.estado, "falta_info");
        assert_eq!(caso_frio.pregunta_falta_info, "Falta hora");

        let mut caso_aprendido = CasoMasivo {
            id: "c-apr".into(),
            indice: 1,
            texto_original: "Audiencia 200016001075202600002 sin hora".into(),
            ..Default::default()
        };
        let out_aprendido = AiAudienciaOutput {
            radicado: "200016001075202600002 MARIA".into(),
            tipo_audiencia: "Audiencia de juicio oral".into(),
            fecha: "10/03/2026".into(),
            hora: String::new(),
            juzgado: "Juzgado 1 Penal del Circuito".into(),
            se_realizo: "SI".into(),
            confianza_global: 0.84,
            banda_triaje: "listo_revisar".into(),
            prob_subible: 0.82,
            pregunta_falta_info: "Falta hora".into(),
            ..Default::default()
        };
        aplicar_resultado_ia_a_caso(&mut caso_aprendido, out_aprendido, &[]);
        assert_eq!(caso_aprendido.estado, "por_revisar");
        assert!(!caso_aprendido.posible_falta_info);
        assert!(caso_aprendido.pregunta_falta_info.is_empty());
    }

    #[test]
    fn test_docx_ignora_instrtext_y_segmenta_mixto_narrativa_y_tablas() {
        use std::io::Write;
        let doc_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:r><w:fldChar w:fldCharType="begin"/></w:r>
      <w:r><w:instrText> HYPERLINK "https://ejemplo.local/campo-oculto" \o "999999999999999999999" </w:instrText></w:r>
      <w:r><w:fldChar w:fldCharType="separate"/></w:r>
      <w:r><w:t>1. CUI 11001600001320240010100 Juzgado 5 Penal del Circuito, Preparatoria 15/05/2026 09:00 a. m. realizada</w:t></w:r>
      <w:r><w:fldChar w:fldCharType="end"/></w:r>
    </w:p>
    <w:p>
      <w:r><w:instrText> PAGE \* MERGEFORMAT </w:instrText></w:r>
      <w:r><w:t></w:t></w:r>
    </w:p>
    <w:tbl>
      <w:tr>
        <w:tc><w:p><w:r><w:t>Fecha</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>Hora</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>Radicado</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>Tipo de Audiencia</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>Juzgado</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>Realizada</w:t></w:r></w:p></w:tc>
      </w:tr>
      <w:tr>
        <w:tc><w:p><w:r><w:t>16/05/2026</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>10:30</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>11001600001320240020200</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>Acusacion</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>Juzgado 3 Penal del Circuito</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>SI</w:t></w:r></w:p></w:tc>
      </w:tr>
      <w:tr>
        <w:tc><w:p><w:r><w:t>17/05/2026</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>14:00</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>11001600001320240030300</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>Juicio Oral</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>Juzgado 8 Penal del Circuito</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>NO</w:t></w:r></w:p></w:tc>
      </w:tr>
    </w:tbl>
    <w:p>
      <w:r><w:t>2. CUI 11001600001320240040400 Juzgado 12 Penal Municipal, Imputacion 18/05/2026 16:15 no realizada por inasistencia del fiscal</w:t></w:r>
    </w:p>
  </w:body>
</w:document>"#;

        let mut buf = Vec::new();
        {
            let cursor = std::io::Cursor::new(&mut buf);
            let mut zip = zip::ZipWriter::new(cursor);
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("word/document.xml", options).unwrap();
            zip.write_all(doc_xml.as_bytes()).unwrap();
            zip.finish().unwrap();
        }

        let texto = extraer_texto_desde_docx_bytes(&buf).expect("extract docx");
        assert!(
            !texto.contains("HYPERLINK")
                && !texto.contains("campo-oculto")
                && !texto.contains("MERGEFORMAT"),
            "No debe filtrar codigo de campo w:instrText: {texto}"
        );
        let segmentos = segmentar_casos_determinista(&texto);
        assert_eq!(
            segmentos.len(),
            4,
            "Debe segmentar 2 parrafos narrativos + 2 filas de tabla sin perder casos: {segmentos:?}"
        );
        for cui in [
            "11001600001320240010100",
            "11001600001320240020200",
            "11001600001320240030300",
            "11001600001320240040400",
        ] {
            assert!(
                segmentos.iter().any(|s| s.contains(cui)),
                "Falta CUI {cui} en segmentos: {segmentos:?}"
            );
        }
        // Verificar regla horizontal `---` en texto pegado
        let sep_segs = segmentar_casos_determinista(
            "Radicado 11001600001320240010100 audiencia realizada 15/05/2026\n---\nRadicado 11001600001320240020200 audiencia suspendida 16/05/2026",
        );
        assert_eq!(sep_segs.len(), 2);
    }

    fn crear_caso_masivo_test(id: &str, idx: usize, texto: &str) -> CasoMasivo {
        CasoMasivo {
            id: id.to_string(),
            indice: idx,
            texto_original: texto.to_string(),
            estado: "pendiente".to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn test_masivo_invariante_100_y_duplicado_capa_a() {
        let mut caso_100 = crear_caso_masivo_test(
            "c100",
            0,
            "CUI 11001600001320240010100 Preparatoria 15/05/2026 09:00 Juzgado 5 Penal del Circuito realizada",
        );
        let out_100 = AiAudienciaOutput {
            fecha: "15/05/2026".to_string(),
            hora: "09".to_string(),
            minuto: "00".to_string(),
            radicado: "11001600001320240010100".to_string(),
            tipo_audiencia: "Preparatoria".to_string(),
            juzgado: "Juzgado 5 Penal del Circuito".to_string(),
            se_realizo: "SI".to_string(),
            confianza_global: 1.0,
            verificado_100: true,
            banda_confianza: "verificado_100".to_string(),
            ..Default::default()
        };
        aplicar_resultado_ia_a_caso(&mut caso_100, out_100, &[]);
        assert_eq!(caso_100.confianza_porcentaje, 100);
        assert!(caso_100.verificado_100);
        assert_eq!(caso_100.banda_confianza, "verificado_100");

        let mut caso_99_sin_verif = crear_caso_masivo_test(
            "c99",
            1,
            "CUI 11001600001320240099900 Preparatoria 15/05/2026 09:00",
        );
        let out_99 = AiAudienciaOutput {
            fecha: "15/05/2026".to_string(),
            hora: "09".to_string(),
            minuto: "00".to_string(),
            radicado: "11001600001320240099900".to_string(),
            tipo_audiencia: "Preparatoria".to_string(),
            se_realizo: "SI".to_string(),
            confianza_global: 0.996,
            verificado_100: false,
            banda_confianza: "seguro_95".to_string(),
            ..Default::default()
        };
        aplicar_resultado_ia_a_caso(&mut caso_99_sin_verif, out_99, &[]);
        assert_eq!(caso_99_sin_verif.confianza_porcentaje, 99);
        assert!(!caso_99_sin_verif.verificado_100);
        assert_eq!(caso_99_sin_verif.banda_confianza, "seguro_95");

        let existente = vec![RegistroAudiencia {
            fila_excel: 4,
            numero: 1,
            fecha: "15/05/2026".to_string(),
            hora: "09:00".to_string(),
            radicado: "110016000013202400101".to_string(), // 21 digitos equivalente al 23+00
            tipo: "Preparatoria".to_string(),
            juzgado: "Juzgado 5 Penal del Circuito".to_string(),
            realizada: "SI".to_string(),
            motivo: String::new(),
            motivos_flags: [false; 8],
            observaciones: String::new(),
        }];
        let mut caso_dup_ext = crear_caso_masivo_test(
            "cdup_ext",
            2,
            "CUI 11001600001320240010100 Preparatoria 15/05/2026 09:00 Juzgado 5 Penal del Circuito realizada",
        );
        let out_dup_ext = AiAudienciaOutput {
            fecha: "15/05/2026".to_string(),
            hora: "09".to_string(),
            minuto: "00".to_string(),
            radicado: "11001 6000 013 2024 00101 00".to_string(),
            tipo_audiencia: "Preparatoria".to_string(),
            juzgado: "Juzgado 5 Penal del Circuito".to_string(),
            se_realizo: "SI".to_string(),
            confianza_global: 0.998,
            verificado_100: true,
            banda_confianza: "verificado_100".to_string(),
            ..Default::default()
        };
        aplicar_resultado_ia_a_caso(&mut caso_dup_ext, out_dup_ext, &existente);
        assert!(caso_dup_ext.posible_duplicado.is_some());
        assert!(caso_dup_ext.confianza_porcentaje <= 94);
        assert!(!caso_dup_ext.verificado_100);
        assert_eq!(caso_dup_ext.banda_confianza, "revisar_90");

        let mut lote_dup = LoteMasivo {
            casos: vec![
                caso_100.clone(),
                crear_caso_masivo_test(
                    "cdup_int",
                    3,
                    "CUI 11001600001320240010100 Preparatoria 15/05/2026 09:00",
                ),
            ],
            ..Default::default()
        };
        let out_dup_int = AiAudienciaOutput {
            fecha: "15/05/2026".to_string(),
            hora: "09".to_string(),
            minuto: "00".to_string(),
            radicado: "11001600001320240010100".to_string(),
            tipo_audiencia: "Preparatoria".to_string(),
            se_realizo: "SI".to_string(),
            confianza_global: 0.998,
            verificado_100: true,
            banda_confianza: "verificado_100".to_string(),
            ..Default::default()
        };
        aplicar_resultado_ia_a_caso(&mut lote_dup.casos[1], out_dup_int, &[]);
        detectar_duplicados_internos_lote(&mut lote_dup);
        assert!(lote_dup.casos[1].posible_duplicado.is_some());
        assert!(lote_dup.casos[1].confianza_porcentaje <= 94);
        assert!(!lote_dup.casos[1].verificado_100);
        assert_eq!(lote_dup.casos[1].banda_confianza, "revisar_90");
    }

    struct TempStressDir(PathBuf);
    impl Drop for TempStressDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn meta_snapshot(path: &Path) -> Option<(u64, std::time::SystemTime)> {
        std::fs::metadata(path)
            .ok()
            .and_then(|m| m.modified().ok().map(|t| (m.len(), t)))
    }

    fn categorizar_razon_anonima(r: &str) -> &'static str {
        let lower = r.to_lowercase();
        if lower.contains("arranque en fr")
            || lower.contains("evidencia efectiva")
            || lower.contains("historial aún insuficiente")
            || lower.contains("historial aun insuficiente")
        {
            "cold_start"
        } else if lower.contains("precisión histórica") || lower.contains("precision historica") {
            "low_historical_acc"
        } else if lower.contains("menor certeza en") {
            "low_field_score"
        } else if lower.contains("calibrador estad") || lower.contains("umbral") {
            "calibrator_score"
        } else if lower.contains("duplicado") {
            "duplicate"
        } else if lower.contains("omiti")
            || lower.contains("quedó vac")
            || lower.contains("quedo vac")
            || lower.contains("no fueron extra")
        {
            "omission"
        } else if lower.contains("dígitos no verificados") || lower.contains("digitos no verificados") {
            "radicado_unverified_digits"
        } else if lower.contains("borrador")
            || lower.contains("muy corto")
            || lower.contains("demasiado corto")
            || lower.contains("radicado vac")
            || lower.contains("falta radicado")
        {
            "draft_or_short"
        } else if lower.contains("sigla") || lower.contains("juzgado") {
            "juzgado_unverified"
        } else if lower.contains("tipo") {
            "tipo_unverified"
        } else if lower.contains("autoverific") {
            "self_verification"
        } else if lower.contains("discrepancia") || lower.contains("desacuerdo") {
            "conflict"
        } else if lower.contains("radicado solo con nombre") || lower.contains("nombre en radicado") {
            "radicado_name_only"
        } else if lower.contains("falta motivo") || lower.contains("falta confirmar") {
            "missing_realizada_motivo"
        } else if lower.contains("observaciones") {
            "obs_reprog_policy"
        } else if lower.contains("formato") {
            "invalid_date_time"
        } else if lower.contains("drift") || lower.contains("deriva") {
            "drift"
        } else {
            "other"
        }
    }

    fn imprimir_resumen_agregado(etiqueta: &str, lote: &LoteMasivo, ms: u128) {
        let mut bandas: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
        let mut falta_info = 0usize;
        let mut listo_revisar = 0usize;
        let mut razones: std::collections::BTreeMap<&'static str, usize> = std::collections::BTreeMap::new();
        let mut errores = 0usize;
        let mut verif_100 = 0usize;
        for c in &lote.casos {
            if c.estado == "error" {
                errores += 1;
            }
            if c.verificado_100 {
                verif_100 += 1;
            }
            if c.posible_falta_info {
                falta_info += 1;
            } else {
                listo_revisar += 1;
            }
            *bandas.entry(c.banda_confianza.clone()).or_insert(0) += 1;
            for r in &c.razones_incertidumbre {
                *razones.entry(categorizar_razon_anonima(r)).or_insert(0) += 1;
            }
        }
        println!(
            "[STRESS:{etiqueta}] casos={} errores={} verificado_100={} ms={} listo={} falta_info={} bandas={:?} razones={:?}",
            lote.casos.len(),
            errores,
            verif_100,
            ms,
            listo_revisar,
            falta_info,
            bandas,
            razones
        );
        let _ = std::io::Write::flush(&mut std::io::stdout());
    }

    #[ignore]
    #[test]
    fn test_stress_aislado_autoaprendizaje_3_iteraciones() {
        let base_repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let cfg_settings = base_repo.join("config/settings.json");
        let cfg_memoria = base_repo.join("config/ia_aprendizaje.json");
        let tpl_path = base_repo.join("templates/plantilla_audiencias.xlsx");
        let snap_settings = meta_snapshot(&cfg_settings);
        let snap_memoria = meta_snapshot(&cfg_memoria);
        let snap_tpl = meta_snapshot(&tpl_path);

        let settings = crate::config::cargar_settings();
        if settings.openai_api_key.trim().is_empty() && settings.gemini_api_key.trim().is_empty() {
            panic!("No hay API key configurada para ejecutar stress test aislado.");
        }

        let tmp_dir = std::env::temp_dir().join(format!(
            "lokus_stress_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_millis()
        ));
        std::fs::create_dir_all(&tmp_dir).unwrap();
        let _guard = TempStressDir(tmp_dir.clone());

        let ruta_planilla = tmp_dir.join("planilla_stress.xlsx");
        crate::excel::crear_copia_plantilla_en(&ruta_planilla, Some("Defensor Stress")).unwrap();

        let ruta_memoria = tmp_dir.join("ia_aprendizaje_stress.json");
        let mem_inicial = crate::aprendizaje::MemoriaAprendizaje::default();
        crate::aprendizaje::guardar_memoria_en(&ruta_memoria, &mem_inicial).unwrap();

        let rt = tokio::runtime::Runtime::new().unwrap();

        // 1. Verificar ingesta y segmentacion de todos los archivos reales sin imprimir PII
        let carpeta_reales = base_repo.join("Archivos_reales_para_entrenamiento_masivo");
        let mut archivos_reales = Vec::new();
        for entry in std::fs::read_dir(&carpeta_reales).unwrap() {
            let p = entry.unwrap().path();
            if !p.is_file() {
                continue;
            }
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();
            if matches!(ext.as_str(), "txt" | "docx" | "pdf") {
                use base64::Engine;
                let bytes = std::fs::read(&p).unwrap();
                archivos_reales.push((
                    p.file_name().unwrap().to_string_lossy().to_string(),
                    ext,
                    base64::engine::general_purpose::STANDARD.encode(bytes),
                ));
            }
        }
        archivos_reales.sort_by(|a, b| a.0.cmp(&b.0));

        // Muestreo estratificado de formatos reales (WhatsApp txt + .docx narrativo + .docx tabla + .pdf + Archivo_con_audiencias_1.txt)
        let mut textos_iter1: Vec<String> = Vec::new();
        let mut textos_iter2: Vec<String> = Vec::new();
        let mut total_segmentados_reales = 0usize;
        for (nombre, ext, b64) in &archivos_reales {
            let ruta_probe = tmp_dir.join("probe_seg.json");
            let lote_probe = rt
                .block_on(preparar_lote_masivo_en(
                    &ruta_probe,
                    &ruta_planilla,
                    "probe".to_string(),
                    None,
                    None,
                    None,
                    Some(vec![ArchivoMasivoInput {
                        nombre: nombre.clone(),
                        contenido_b64: b64.clone(),
                    }]),
                    None,
                ))
                .expect("ingesta archivo real");
            total_segmentados_reales += lote_probe.casos.len();
            assert!(
                !lote_probe.casos.is_empty(),
                "Archivo real formato .{ext} no debe producir 0 segmentos"
            );
            let mut segs: Vec<String> = lote_probe
                .casos
                .into_iter()
                .map(|c| c.texto_original)
                .collect();
            for s in segs.drain(..segs.len().min(3)) {
                if textos_iter1.len() < 15 {
                    textos_iter1.push(s);
                }
            }
            for s in segs.drain(..segs.len().min(4)) {
                if textos_iter2.len() < 20 {
                    textos_iter2.push(s);
                }
            }
        }
        let archivo_extra = base_repo.join("Archivo_con_audiencias_1.txt");
        if archivo_extra.exists() {
            let txt_extra = std::fs::read_to_string(&archivo_extra).unwrap();
            let segs_extra = segmentar_casos_determinista(&txt_extra);
            total_segmentados_reales += segs_extra.len();
            let mut it_extra = segs_extra.into_iter();
            for s in it_extra.by_ref().take(4) {
                if textos_iter1.len() < 18 {
                    textos_iter1.push(s);
                }
            }
            for s in it_extra.take(6) {
                if textos_iter2.len() < 22 {
                    textos_iter2.push(s);
                }
            }
        }
        println!(
            "[STRESS:INGESTA] archivos_reales={} total_segmentos={} muestra_iter1={} muestra_iter2={}",
            archivos_reales.len(),
            total_segmentados_reales,
            textos_iter1.len(),
            textos_iter2.len()
        );
        let _ = std::io::Write::flush(&mut std::io::stdout());

        let a_archivos_virtuales = |prefijo: &str, items: &[String]| -> Vec<ArchivoMasivoInput> {
            use base64::Engine;
            items
                .iter()
                .enumerate()
                .map(|(i, s)| ArchivoMasivoInput {
                    nombre: format!("{prefijo}_{:02}.txt", i + 1),
                    contenido_b64: base64::engine::general_purpose::STANDARD.encode(s.as_bytes()),
                })
                .collect()
        };

        // ITERACION 1: Cold start en vivo
        let ruta_lote1 = tmp_dir.join("lote_iter1.json");
        let lote1_prep = rt
            .block_on(preparar_lote_masivo_en(
                &ruta_lote1,
                &ruta_planilla,
                "planilla_stress.xlsx".to_string(),
                None,
                None,
                None,
                Some(a_archivos_virtuales("iter1", &textos_iter1)),
                None,
            ))
            .unwrap();
        assert_eq!(lote1_prep.casos.len(), textos_iter1.len());

        let mem1 = crate::aprendizaje::cargar_memoria_en(&ruta_memoria);
        let ctx1 = Arc::new(crate::ai::preparar_contexto_extraccion_con_estado(
            mem1,
            settings.clone(),
            crate::models::IndicePriorsExcel::default(),
            Some("Defensor Stress"),
            Some(ruta_memoria.clone()),
            false,
        ));
        let t0 = std::time::Instant::now();
        let lote1_res = rt
            .block_on(ejecutar_workers_aislado_en(
                &ruta_lote1,
                &ruta_planilla,
                ctx1,
                false,
            ))
            .unwrap();
        let dur1 = t0.elapsed().as_millis();
        imprimir_resumen_agregado("ITER1_COLD_START", &lote1_res, dur1);

        for c in &lote1_res.casos {
            assert_ne!(c.estado, "error", "No debe fallar el worker en iter1");
            assert!(
                !c.verificado_100
                    && c.confianza_porcentaje < 100
                    && c.banda_confianza != "verificado_100",
                "Cold start nunca debe reportar 100%"
            );
            assert_eq!(
                c.confianza_porcentaje == 100,
                c.verificado_100
                    && c.banda_confianza == "verificado_100"
                    && c.posible_duplicado.is_none()
            );
        }

        // ITERACION 2: Feedback de usuario + edicion + undo + induccion + consolidacion + re-evaluacion
        let mut enviados_ids = Vec::new();
        let mut editados_para_cluster = 0usize;
        let mut rechazados = 0usize;
        let mut duplicados_confirmados = 0usize;

        for (idx, c) in lote1_res.casos.iter().enumerate() {
            if c.posible_duplicado.is_some() && duplicados_confirmados == 0 {
                let _ = confirmar_duplicado_caso_masivo_en(
                    &ruta_lote1,
                    &ruta_memoria,
                    &c.id,
                    Some("Duplicado confirmado en stress".to_string()),
                )
                .unwrap();
                duplicados_confirmados += 1;
                continue;
            }
            let Some(pred) = c.prediccion.as_ref() else {
                continue;
            };
            if idx == lote1_res.casos.len().saturating_sub(1) && rechazados == 0 {
                let _ = rechazar_caso_masivo_en(
                    &ruta_lote1,
                    &ruta_memoria,
                    &c.id,
                    Some("Descartado en stress".to_string()),
                )
                .unwrap();
                rechazados += 1;
                continue;
            }

            let mut input = AudienciaInput {
                fecha: pred.fecha.clone(),
                hora: pred.hora.clone(),
                radicado: pred.radicado.clone(),
                tipo: pred.tipo.clone(),
                juzgado: pred.juzgado.clone(),
                realizada: pred.realizada.clone(),
                motivo: pred.motivo.clone(),
                observaciones: pred.observaciones.clone(),
            };
            // Si al caso realmente le faltan datos obligatorios (radicado, realizada, o motivo en NO),
            // el defensor lo descarta por falta de info en lugar de generar falsas correcciones/drift.
            let falta_obligatorio = input.radicado.trim().is_empty()
                || !matches!(input.realizada.trim().to_uppercase().as_str(), "SI" | "NO")
                || (input.realizada.eq_ignore_ascii_case("NO") && input.motivo.trim().is_empty());
            if falta_obligatorio {
                let _ = rechazar_caso_masivo_en(
                    &ruta_lote1,
                    &ruta_memoria,
                    &c.id,
                    Some("Falta info obligatoria en fuente".to_string()),
                );
                rechazados += 1;
                continue;
            }
            let mut comentario = None;
            if editados_para_cluster < 2 && input.realizada == "SI" && !input.observaciones.trim().is_empty() {
                input.observaciones = String::new();
                comentario = Some(
                    "Cuando realizada es SI sin reprogramacion futura, observaciones va vacio"
                        .to_string(),
                );
                editados_para_cluster += 1;
            }
            let res_envio = enviar_caso_masivo_en(
                &ruta_lote1,
                &ruta_planilla,
                &ruta_memoria,
                &c.id,
                input,
                comentario,
                true,
            )
            .unwrap();
            if res_envio
                .lote
                .casos
                .iter()
                .any(|x| x.id == c.id && x.estado == "enviado")
            {
                enviados_ids.push(c.id.clone());
            }
        }

        // Probar editar_recien_enviado_masivo_en y deshacer_envio_masivo_en en el ultimo enviado
        if let Some(ultimo_id) = enviados_ids.last().cloned() {
            let lote_tmp: LoteMasivo =
                serde_json::from_str(&std::fs::read_to_string(&ruta_lote1).unwrap()).unwrap();
            if let Some(caso_u) = lote_tmp.casos.iter().find(|x| x.id == ultimo_id) {
                if let Some(pred_u) = caso_u.prediccion.as_ref() {
                    let mut edit_in = AudienciaInput {
                        fecha: pred_u.fecha.clone(),
                        hora: pred_u.hora.clone(),
                        radicado: if pred_u.radicado.is_empty() {
                            "11001600001320249988800".to_string()
                        } else {
                            pred_u.radicado.clone()
                        },
                        tipo: pred_u.tipo.clone(),
                        juzgado: pred_u.juzgado.clone(),
                        realizada: if pred_u.realizada.is_empty() {
                            "SI".to_string()
                        } else {
                            pred_u.realizada.clone()
                        },
                        motivo: if pred_u.realizada.eq_ignore_ascii_case("NO")
                            && pred_u.motivo.trim().is_empty()
                        {
                            crate::models::MOTIVOS_LABELS[0].to_string()
                        } else {
                            pred_u.motivo.clone()
                        },
                        observaciones: "Nota editada post envio".to_string(),
                    };
                    let _ = editar_recien_enviado_masivo_en(
                        &ruta_lote1,
                        &ruta_planilla,
                        &ruta_memoria,
                        &ultimo_id,
                        edit_in.clone(),
                        Some("Edicion post envio".to_string()),
                        true,
                    )
                    .unwrap();
                    let undone =
                        deshacer_envio_masivo_en(&ruta_lote1, &ruta_planilla, &ultimo_id).unwrap();
                    assert!(
                        undone
                            .lote
                            .casos
                            .iter()
                            .any(|x| x.id == ultimo_id && x.estado != "enviado"),
                        "Deshacer debe revertir envio"
                    );
                    edit_in.observaciones.clear();
                    let reenviado = enviar_caso_masivo_en(
                        &ruta_lote1,
                        &ruta_planilla,
                        &ruta_memoria,
                        &ultimo_id,
                        edit_in,
                        None,
                        true,
                    )
                    .unwrap();
                    assert!(reenviado
                        .lote
                        .casos
                        .iter()
                        .any(|x| x.id == ultimo_id && x.estado == "enviado"));
                }
            }
        }

        // Induccion + consolidacion si aplica
        let mut inducciones_aplicadas = 0usize;
        while let Some((cluster_id, miembros)) =
            crate::aprendizaje::obtener_cluster_listo_para_inducir_en(&ruta_memoria)
        {
            if let Ok(ind) = rt.block_on(crate::ai::analizar_cluster_correcciones_ia_con_settings(
                &miembros,
                &settings,
            )) {
                let corr_ids: Vec<String> = miembros.iter().map(|m| m.id.clone()).collect();
                let _ = crate::aprendizaje::aplicar_analisis_cluster_en(
                    &ruta_memoria,
                    &cluster_id,
                    &corr_ids,
                    &ind,
                );
                inducciones_aplicadas += 1;
            } else {
                break;
            }
        }
        let mut consolidacion_aplicada = false;
        if let Some(lote_cons) = crate::aprendizaje::evaluar_y_preparar_consolidacion_ia_en(
            &ruta_memoria,
            Some("Defensor Stress"),
        ) {
            if let Ok((res_cons, modelo)) = rt.block_on(
                crate::ai::consolidar_memoria_ia_con_settings(&lote_cons, &settings),
            ) {
                let _ = crate::aprendizaje::aplicar_consolidacion_ia_en(
                    &ruta_memoria,
                    &lote_cons,
                    &res_cons,
                    &modelo,
                );
                consolidacion_aplicada = true;
            }
        }

        // Ejecutar Batch 2 (casos reales distintos + caso limpio sintetico de calibracion entrenada)
        let ruta_lote2 = tmp_dir.join("lote_iter2.json");
        let mut textos2 = textos_iter2;
        textos2.push(
            "Audiencia Preparatoria realizada sin novedad el 15/05/2026 a las 09:00 a. m. en el Juzgado 5 Penal del Circuito, radicado 11001600001320247710100."
                .to_string(),
        );
        let _ = rt
            .block_on(preparar_lote_masivo_en(
                &ruta_lote2,
                &ruta_planilla,
                "planilla_stress.xlsx".to_string(),
                None,
                None,
                None,
                Some(a_archivos_virtuales("iter2", &textos2)),
                None,
            ))
            .unwrap();

        let mem2 = crate::aprendizaje::cargar_memoria_en(&ruta_memoria);
        let ctx2 = Arc::new(crate::ai::preparar_contexto_extraccion_con_estado(
            mem2,
            settings.clone(),
            crate::models::IndicePriorsExcel::default(),
            Some("Defensor Stress"),
            Some(ruta_memoria.clone()),
            false,
        ));
        let t1 = std::time::Instant::now();
        let lote2_res = rt
            .block_on(ejecutar_workers_aislado_en(
                &ruta_lote2,
                &ruta_planilla,
                ctx2,
                true,
            ))
            .unwrap();
        let dur2 = t1.elapsed().as_millis();
        imprimir_resumen_agregado("ITER2_TRAINED_BATCH2", &lote2_res, dur2);

        // Confirmar casos limpios de Batch 2 para superar >=15 aciertos efectivos y >=90% de precision
        for c2 in &lote2_res.casos {
            if c2.posible_duplicado.is_some() {
                continue;
            }
            if let Some(pred2) = c2.prediccion.as_ref() {
                let falta_oblig = pred2.radicado.trim().is_empty()
                    || !matches!(pred2.realizada.trim().to_uppercase().as_str(), "SI" | "NO")
                    || (pred2.realizada.eq_ignore_ascii_case("NO")
                        && pred2.motivo.trim().is_empty());
                if falta_oblig {
                    let _ = rechazar_caso_masivo_en(
                        &ruta_lote2,
                        &ruta_memoria,
                        &c2.id,
                        Some("Falta info obligatoria en fuente".to_string()),
                    );
                    continue;
                }
                let _ = enviar_caso_masivo_en(
                    &ruta_lote2,
                    &ruta_planilla,
                    &ruta_memoria,
                    &c2.id,
                    pred2.clone(),
                    None,
                    true,
                );
            }
        }

        let diag2 = crate::aprendizaje::obtener_diagnostico_aprendizaje_para_ambito_en(
            &ruta_memoria,
            Some("Defensor Stress"),
        );
        let cal = diag2.calibracion_telemetria.unwrap_or_default();
        println!(
            "[STRESS:ITER2_DIAG] inducciones={} consolidacion={} aciertos={} ejemplos_pos={} brier_conf={:.4} ece_conf={:.4} brier_suf={:.4}",
            inducciones_aplicadas,
            consolidacion_aplicada,
            diag2.aciertos_totales,
            diag2.ejemplos_positivos_totales,
            cal.brier_confianza,
            cal.ece_confianza,
            cal.brier_suficiencia
        );
        let _ = std::io::Write::flush(&mut std::io::stdout());

        // ITERACION 3: Caso limpio entrenado + verificacion ortogonal + casos adversariales
        let ruta_lote3 = tmp_dir.join("lote_iter3.json");
        let casos_adv = [
            // 0. Caso limpio entrenado completo
            "Audiencia Preparatoria realizada sin novedad el 15/05/2026 a las 09:00 a. m. en el Juzgado 5 Penal del Circuito, radicado 11001600001320247720200.",
            // 1. Ortogonalidad: sin juzgado/hora/fecha/tipo en texto, pero CUI + realizada claros
            "Radicado 11001600001320248810100 audiencia realizada sin novedad.",
            // 2. Sigla ambigua sin especificar Circuito/Municipal
            "CUI 11001600001320248820200 Juzgado 4 Penal audiencia preparatoria realizada 18/05/2026 10:00.",
            // 3. Marcador de borrador
            "PENDIENTE POR CONFIRMAR RADICADO 11001600001320248830300 audiencia de juicio.",
            // 4. Contradictorio
            "CUI 11001600001320248840400 Juzgado 5 Penal del Circuito, preparatoria 19/05/2026 08:30 realizada normalmente pero suspendida y reprogramada por inasistencia del defensor.",
        ];
        let _ = rt
            .block_on(preparar_lote_masivo_en(
                &ruta_lote3,
                &ruta_planilla,
                "planilla_stress.xlsx".to_string(),
                Some(casos_adv.join("\n\n---\n\n")),
                None,
                None,
                None,
                None,
            ))
            .unwrap();
        let mem3 = crate::aprendizaje::cargar_memoria_en(&ruta_memoria);
        let ctx3 = Arc::new(crate::ai::preparar_contexto_extraccion_con_estado(
            mem3,
            settings,
            crate::models::IndicePriorsExcel::default(),
            Some("Defensor Stress"),
            Some(ruta_memoria),
            false,
        ));
        let t2 = std::time::Instant::now();
        let lote3_res = rt
            .block_on(ejecutar_workers_aislado_en(
                &ruta_lote3,
                &ruta_planilla,
                ctx3,
                false,
            ))
            .unwrap();
        let dur3 = t2.elapsed().as_millis();
        imprimir_resumen_agregado("ITER3_ADVERSARIAL", &lote3_res, dur3);
        for c in lote3_res.casos.iter().skip(2) {
            assert!(
                !c.verificado_100 && c.confianza_porcentaje < 100,
                "Caso adversarial no debe alcanzar 100%: bandeja={} pct={} razones={:?}",
                c.banda_confianza,
                c.confianza_porcentaje,
                c.razones_incertidumbre
            );
        }

        // Verificar aislamiento total
        assert_eq!(snap_settings, meta_snapshot(&cfg_settings), "config/settings.json no debe modificarse");
        assert_eq!(snap_memoria, meta_snapshot(&cfg_memoria), "config/ia_aprendizaje.json no debe modificarse");
        assert_eq!(snap_tpl, meta_snapshot(&tpl_path), "templates/plantilla_audiencias.xlsx no debe modificarse");
    }

    #[test]
    fn test_confirmar_duplicado_interno_conserva_el_otro_caso_limpio() {
        let dir = PathBuf::from(format!(
            "/tmp/lokus_test_dup_interno_{}_{}",
            std::process::id(),
            MASIVO_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::create_dir_all(&dir);
        let ruta_mem = dir.join("ia_aprendizaje.json");
        crate::aprendizaje::guardar_memoria_en(
            &ruta_mem,
            &crate::aprendizaje::MemoriaAprendizaje::default(),
        )
        .unwrap();

        let crear_lote_par = || {
            let pred = AudienciaInput {
                radicado: "200016001000202600001-00 PERSONA EJEMPLO".to_string(),
                tipo: "Audiencia de sentido de fallo".to_string(),
                fecha: "12/11/2026".to_string(),
                hora: "11:00".to_string(),
                juzgado: "J2PCA".to_string(),
                realizada: "NO".to_string(),
                motivo: "Juez".to_string(),
                observaciones: "No permitió conexión.".to_string(),
            };
            let mut lote = LoteMasivo {
                id: "lote-dup-test".to_string(),
                creado: "2026-12-08T22:00:00-05:00".to_string(),
                archivo_destino: "test.xlsx".to_string(),
                defensor: "Defensor Prueba".to_string(),
                fuente_nombre: "Manual".to_string(),
                total_casos: 2,
                procesados: 2,
                ediciones_desde_ultima_reevaluacion: 0,
                casos: vec![
                    CasoMasivo {
                        id: "c-1".to_string(),
                        indice: 0,
                        texto_original: "Caso 1 texto".to_string(),
                        estado: "por_revisar".to_string(),
                        prediccion: Some(pred.clone()),
                        confianza_porcentaje: 82,
                        archivo_destino: "test.xlsx".to_string(),
                        ..Default::default()
                    },
                    CasoMasivo {
                        id: "c-2".to_string(),
                        indice: 1,
                        texto_original: "Caso 2 duplicado texto".to_string(),
                        estado: "por_revisar".to_string(),
                        prediccion: Some(pred),
                        confianza_porcentaje: 80,
                        archivo_destino: "test.xlsx".to_string(),
                        ..Default::default()
                    },
                ],
            };
            ordenar_y_contar_lote(&mut lote);
            lote
        };

        // Caso A: Descartar el segundo (#2) conserva intacto al primero (#1)
        let ruta_a = dir.join("lote_a.json");
        let lote_a_init = crear_lote_par();
        assert!(lote_a_init
            .casos
            .iter()
            .find(|c| c.id == "c-2")
            .unwrap()
            .posible_duplicado
            .is_some());
        guardar_lote_en(&ruta_a, &lote_a_init).unwrap();

        let res_a = confirmar_duplicado_caso_masivo_en(&ruta_a, &ruta_mem, "c-2", None).unwrap();
        let a_c1 = res_a.casos.iter().find(|c| c.id == "c-1").unwrap();
        let a_c2 = res_a.casos.iter().find(|c| c.id == "c-2").unwrap();
        assert_eq!(a_c2.estado, "descartado_duplicado");
        assert_eq!(a_c1.estado, "por_revisar");
        assert!(a_c1.posible_duplicado.is_none());

        // Caso B: Descartar el primero (#1) limpia el aviso obsoleto en #2 para poder enviarlo o rechazarlo
        let ruta_b = dir.join("lote_b.json");
        let lote_b_init = crear_lote_par();
        guardar_lote_en(&ruta_b, &lote_b_init).unwrap();

        let res_b = confirmar_duplicado_caso_masivo_en(&ruta_b, &ruta_mem, "c-1", None).unwrap();
        let b_c1 = res_b.casos.iter().find(|c| c.id == "c-1").unwrap();
        let b_c2 = res_b.casos.iter().find(|c| c.id == "c-2").unwrap();
        assert_eq!(b_c1.estado, "descartado_duplicado");
        assert_eq!(b_c2.estado, "por_revisar");
        assert!(b_c2.posible_duplicado.is_none());
        assert!(
            !b_c2
                .razones_incertidumbre
                .iter()
                .any(|r| r == "Posible duplicado detectado en la planilla o en el lote."),
            "No debe quedar razón obsoleta de duplicado en el caso conservado"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_dividir_documento_en_ventanas_contextuales_respeta_fechas_y_tablas() {
        let mut doc = String::from(
            "RELACIÓN CRONOLÓGICA COMPLETA DE AUDIENCIAS JUDICIALES\n\
             Seguimiento Detallado: 18 de Noviembre a 9 de Diciembre de 2026\n\
             Miércoles 18 de Noviembre de 2026\n\
             Hora | Despacho Judicial | Radicado | Procesado / Delito | Audiencia | Estado y Observaciones\n",
        );
        for i in 1..=12 {
            doc.push_str(&format!(
                "9:{:02} AM | Juzgado {} Penal del Circuito FC | 20001-60-01086-2024-{:05} | Procesado {} | Juicio Oral | Estado: No Realizada (Juez) Obs: Reprogramada para diligencia posterior con detalle amplio.\n",
                i, i, i, i
            ));
        }
        doc.push_str("Jueves 19 de Noviembre de 2026\n");
        doc.push_str("Hora | Despacho Judicial | Radicado | Procesado / Delito | Audiencia | Estado y Observaciones\n");
        for i in 13..=20 {
            doc.push_str(&format!(
                "10:{:02} AM | J2PCA | 20001-60-01074-2024-{:05} | Procesado {} | Audiencia Preparatoria | Estado: Realizada Obs: Diligencia completada con acta completa.\n",
                i, i, i
            ));
        }

        let ventanas = dividir_documento_en_ventanas_contextuales(&doc, 1500);
        assert!(ventanas.len() >= 2, "Debe dividir en múltiples ventanas");
        assert!(ventanas[0].contexto_encabezados.is_none());
        for (idx, v) in ventanas.iter().enumerate() {
            assert!(!v.texto.trim().is_empty(), "Ventana {} no debe estar vacía", idx);
            for linea in v.texto.lines().filter(|l| l.contains('|')) {
                assert!(
                    linea.matches('|').count() >= 5,
                    "No debe partir una fila de tabla por la mitad: {}",
                    linea
                );
            }
        }
        assert!(
            ventanas[1]
                .contexto_encabezados
                .as_deref()
                .is_some_and(|ctx| ctx.contains("RELACIÓN CRONOLÓGICA")),
            "La ventana siguiente debe heredar el encabezado general del documento"
        );
    }

    #[test]
    fn test_ordenar_items_cronologicamente_y_fallback_fechas() {
        let entrada = vec![
            AudienciaPreorganizada {
                fecha_orden: String::new(),
                hora_orden: String::new(),
                texto_normalizado: "Dentro del radicado 20001-01, ante J2PCA, audiencia de acusación. Como observación, se fijó nueva fecha para el 16/02/2027.".into(),
                fuente_literal: String::new(),
            },
            AudienciaPreorganizada {
                fecha_orden: String::new(),
                hora_orden: String::new(),
                texto_normalizado: "Dentro del radicado 20001-02, con fecha 27 de octubre de 2026, ante J2PCA, a las 10:00 a.m., audiencia preparatoria. Como observación, nueva fecha 16/02/2027.".into(),
                fuente_literal: String::new(),
            },
            AudienciaPreorganizada {
                fecha_orden: String::new(),
                hora_orden: String::new(),
                texto_normalizado: "El 2 de diciembre de 2026 a las 2:30 p.m. ante el Juzgado 2 Especializado.".into(),
                fuente_literal: String::new(),
            },
            AudienciaPreorganizada {
                fecha_orden: "18/11/2026".into(),
                hora_orden: "12:00 PM".into(),
                texto_normalizado: "Caso del 18 de noviembre al mediodía.".into(),
                fuente_literal: String::new(),
            },
            AudienciaPreorganizada {
                fecha_orden: "2026-11-18".into(),
                hora_orden: "09:00".into(),
                texto_normalizado: "Caso del 18 de noviembre a las 9 am.".into(),
                fuente_literal: String::new(),
            },
        ];

        let ordenados = ordenar_items_cronologicamente(entrada);
        assert_eq!(ordenados.len(), 5);
        assert_eq!(ordenados[0].fecha_orden, "2026-10-27");
        assert_eq!(ordenados[0].hora_orden, "10:00");
        assert_eq!(ordenados[1].fecha_orden, "2026-11-18");
        assert_eq!(ordenados[1].hora_orden, "09:00");
        assert_eq!(ordenados[2].fecha_orden, "2026-11-18");
        assert_eq!(ordenados[2].hora_orden, "12:00");
        assert_eq!(ordenados[3].fecha_orden, "2026-12-02");
        assert_eq!(ordenados[3].hora_orden, "14:30");
        assert_eq!(ordenados[4].fecha_orden, "");
    }

    #[test]
    fn test_validar_preorganizadas_filtra_resumen_y_protege_cui() {
        let ventana_txt = "\
Miércoles 18 de Noviembre de 2026
Total de Audiencias Agendadas | 38 | 100.0%
9:00 AM | J2PCA | 20001-60-01000-2024-00101 | PERSONA UNO | Juicio Oral | No Realizada (Juez)
9:30 AM | JPMSA | 20001-60-01000-2024-00102 | PERSONA DOS | Sentencia | Realizada";
        let ventana = VentanaDocumento {
            texto: ventana_txt.to_string(),
            contexto_encabezados: None,
        };
        let hoy = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();

        let items = vec![
            AudienciaPreorganizada {
                fecha_orden: "2026-11-18".into(),
                hora_orden: String::new(),
                texto_normalizado: "Total de Audiencias Agendadas: 38 diligencias (100.0%). Resumen ejecutivo de control procesal.".into(),
                fuente_literal: "Total de Audiencias Agendadas | 38 | 100.0%".into(),
            },
            AudienciaPreorganizada {
                fecha_orden: "2026-11-18".into(),
                hora_orden: "09:00".into(),
                texto_normalizado: "El 18 de noviembre de 2026, a las 9:00 a.m., ante J2PCA, radicado 20001-60-01000-2024-00101, seguido contra PERSONA UNO, juicio oral no realizado por el Juez.".into(),
                fuente_literal: "Miércoles 18 de Noviembre de 2026 | 9:00 AM | J2PCA | 20001-60-01000-2024-00101 | PERSONA UNO".into(),
            },
            AudienciaPreorganizada {
                fecha_orden: "2026-11-18".into(),
                hora_orden: "09:30".into(),
                texto_normalizado: "El 18 de noviembre de 2026, a las 9:30 a.m., ante JPMSA, radicado 99999-88-77777-2023-99999, seguido contra PERSONA DOS, sentencia realizada.".into(),
                fuente_literal: "Miércoles 18 de Noviembre de 2026 | 9:30 AM | JPMSA | 20001-60-01000-2024-00102 | PERSONA DOS | Sentencia | Realizada".into(),
            },
        ];

        let saneados = validar_y_sanear_preorganizadas(items, &ventana, hoy);
        assert_eq!(saneados.len(), 2, "Debe descartar el resumen y conservar las 2 audiencias");
        assert!(saneados[0].texto_normalizado.contains("J2PCA"));
        assert!(saneados[0].texto_normalizado.contains("20001-60-01000-2024-00101"));
        assert!(
            saneados[1].texto_normalizado.contains("20001-60-01000-2024-00102")
                && !saneados[1].texto_normalizado.contains("99999-88-77777-2023-99999"),
            "Debe reemplazar texto con CUI alucinado por fuente_literal válida"
        );
    }

    #[tokio::test]
    #[ignore = "Prueba en vivo de pre-organizacion con relacion_audiencias_cronologica.docx"]
    async fn test_live_preorganizacion_relacion_cronologica_docx() {
        let ruta_local = Path::new("../Archivos_reales_para_entrenamiento_masivo/relacion_audiencias_cronologica.docx");
        let ruta_descargas = Path::new("/home/trsitamskull/Descargas/relacion_audiencias_cronologica.docx");
        let ruta_docx = if ruta_local.exists() {
            ruta_local
        } else {
            ruta_descargas
        };
        assert!(
            ruta_docx.exists(),
            "Debe existir relacion_audiencias_cronologica.docx en Archivos_reales o Descargas"
        );

        let settings = crate::config::cargar_settings();
        let tiene_key = !settings.openai_api_key.trim().is_empty()
            || !settings.gemini_api_key.trim().is_empty();
        assert!(tiene_key, "Se requiere API key configurada para la prueba en vivo.");

        let dir = std::env::temp_dir().join(format!(
            "lokus_live_preorg_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_millis()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let _cleanup = TempStressDir(dir.clone());
        let ruta_planilla = dir.join("planilla_live_preorg.xlsx");
        crate::excel::crear_copia_plantilla_en(&ruta_planilla, Some("Defensor Prueba Vivo")).unwrap();
        let ruta_lote = dir.join("lote_live_preorg.json");

        let b64 = BASE64.encode(std::fs::read(ruta_docx).unwrap());
        let t0 = std::time::Instant::now();
        let lote = preparar_lote_masivo_en(
            &ruta_lote,
            &ruta_planilla,
            "planilla_live_preorg.xlsx".to_string(),
            None,
            None,
            None,
            Some(vec![ArchivoMasivoInput {
                nombre: "relacion_audiencias_cronologica.docx".to_string(),
                contenido_b64: b64,
            }]),
            Some(&settings),
        )
        .await
        .expect("preparar_lote_masivo_en en vivo");
        let elapsed_prep = t0.elapsed();

        println!(
            "[LIVE PREORG] total_casos={} en {:.2}s",
            lote.total_casos,
            elapsed_prep.as_secs_f64()
        );
        for (i, c) in lote.casos.iter().enumerate() {
            let (f, h) = extraer_fecha_hora_orden_fallback(&c.texto_original);
            println!(
                "  #{:02} fecha={} hora={} has_fuente_doc={} len={}",
                i + 1,
                f,
                h,
                c.fuente_documento.is_some(),
                c.texto_original.chars().count()
            );
        }

        assert_eq!(
            lote.total_casos, 45,
            "Las 13 tablas diarias de relacion_audiencias_cronologica.docx suman exactamente 45 audiencias reales"
        );

        let con_formato_pedido = lote
            .casos
            .iter()
            .filter(|c| c.texto_original.to_lowercase().contains("dentro del radicado"))
            .count();
        println!("[LIVE PREORG] con_formato_pedido={}/{}", con_formato_pedido, lote.total_casos);
        assert!(
            con_formato_pedido >= 40,
            "La gran mayoría debe seguir la redacción solicitada 'Dentro del radicado...'"
        );

        let primera_fecha = extraer_fecha_hora_orden_fallback(&lote.casos.first().unwrap().texto_original).0;
        let ultima_fecha = extraer_fecha_hora_orden_fallback(&lote.casos.last().unwrap().texto_original).0;
        assert_eq!(primera_fecha, "2026-11-18", "Primera fecha cronológica esperada");
        assert_eq!(ultima_fecha, "2026-12-09", "Última fecha cronológica esperada");

        // Verificar extracción Etapa 2 sobre muestra (primero, medio, último)
        let ruta_mem = dir.join("mem_live.json");
        let mem = crate::aprendizaje::MemoriaAprendizaje::default();
        crate::aprendizaje::guardar_memoria_en(&ruta_mem, &mem).unwrap();
        let ctx = Arc::new(crate::ai::preparar_contexto_extraccion_con_estado(
            mem,
            settings.clone(),
            crate::models::IndicePriorsExcel::default(),
            Some("Defensor Prueba Vivo"),
            Some(ruta_mem.clone()),
            false,
        ));

        for idx in [0usize, lote.casos.len() / 2, lote.casos.len() - 1] {
            let c = &lote.casos[idx];
            let out = extraer_con_backoff_con_fuente(
                &c.texto_original,
                c.fuente_documento.as_deref(),
                &ctx,
            )
            .await
            .expect("Etapa 2 muestra");
            println!(
                "  [ETAPA 2 #{:02}] fecha='{}' hora='{}:{}' juz='{}' real='{}' mot='{}' conf={:.2}",
                idx + 1,
                out.fecha,
                out.hora,
                out.minuto,
                out.juzgado,
                out.se_realizo,
                out.motivo,
                out.confianza_global
            );
            assert!(!out.fecha.trim().is_empty(), "Debe extraer fecha en caso #{}", idx + 1);
            assert!(!out.radicado.trim().is_empty(), "Debe extraer radicado en caso #{}", idx + 1);
            assert!(!out.juzgado.trim().is_empty(), "Debe extraer juzgado en caso #{}", idx + 1);
        }
    }

    #[tokio::test]
    #[ignore = "Prueba en vivo de pre-organizacion sobre toda la carpeta Archivos_reales_para_entrenamiento_masivo"]
    async fn test_live_preorganizacion_todos_archivos_reales() {
        let carpeta = Path::new("../Archivos_reales_para_entrenamiento_masivo");
        assert!(
            carpeta.exists(),
            "Debe existir ../Archivos_reales_para_entrenamiento_masivo"
        );

        let settings = crate::config::cargar_settings();
        let tiene_key = !settings.openai_api_key.trim().is_empty()
            || !settings.gemini_api_key.trim().is_empty();
        assert!(tiene_key, "Se requiere API key configurada para la prueba en vivo.");

        let mut archivos: Vec<(String, PathBuf)> = std::fs::read_dir(carpeta)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && !p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                        .starts_with('.')
            })
            .filter(|p| {
                matches!(
                    p.extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("")
                        .to_lowercase()
                        .as_str(),
                    "docx" | "txt" | "pdf" | "md" | "csv"
                )
            })
            .map(|p| {
                let nombre = p.file_name().unwrap().to_string_lossy().to_string();
                (nombre, p)
            })
            .collect();
        archivos.sort_by(|a, b| a.0.cmp(&b.0));
        let filtro_archivo = std::env::var("LOKUS_FILTRO_ARCHIVO")
            .ok()
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty());
        if let Some(ref f) = filtro_archivo {
            archivos.retain(|(nombre, _)| nombre.to_lowercase().contains(f));
        }
        assert!(!archivos.is_empty(), "No se encontraron archivos reales");

        let dir = std::env::temp_dir().join(format!(
            "lokus_live_todos_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_millis()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let _cleanup = TempStressDir(dir.clone());
        let ruta_planilla = dir.join("planilla_live_todos.xlsx");
        crate::excel::crear_copia_plantilla_en(&ruta_planilla, Some("Defensor Prueba Real"))
            .unwrap();

        let ruta_mem = dir.join("mem_live_todos.json");
        let mem = crate::aprendizaje::MemoriaAprendizaje::default();
        crate::aprendizaje::guardar_memoria_en(&ruta_mem, &mem).unwrap();
        let ctx = Arc::new(crate::ai::preparar_contexto_extraccion_con_estado(
            mem,
            settings.clone(),
            crate::models::IndicePriorsExcel::default(),
            Some("Defensor Prueba Real"),
            Some(ruta_mem.clone()),
            false,
        ));

        println!(
            "[LIVE 16 DOCS] model={} archivos={}",
            settings.openai_model,
            archivos.len()
        );

        let mut muestra_etapa2: Vec<(String, String, Option<String>)> = Vec::new();
        let mut tiene_txt_wa = false;
        let mut tiene_avance = false;
        let mut tiene_listado = false;
        let mut tiene_informe = false;

        for (idx, (nombre, ruta)) in archivos.iter().enumerate() {
            let bytes = std::fs::read(ruta).unwrap();
            let b64 = BASE64.encode(&bytes);
            let (texto_bruto, _) =
                extraer_texto_fuente(None, Some(nombre), Some(&b64)).expect("extraer_texto_fuente");
            let chars_bruto = texto_bruto.chars().count();
            let acta_unica = es_acta_judicial_unica(texto_bruto.trim());

            let ruta_lote = dir.join(format!("lote_{}.json", idx + 1));
            let t0 = std::time::Instant::now();
            let lote = preparar_lote_masivo_en(
                &ruta_lote,
                &ruta_planilla,
                "planilla_live_todos.xlsx".to_string(),
                None,
                None,
                None,
                Some(vec![ArchivoMasivoInput {
                    nombre: nombre.clone(),
                    contenido_b64: b64,
                }]),
                Some(&settings),
            )
            .await
            .unwrap_or_else(|e| panic!("Fallo preparando {}: {}", nombre, e));
            let secs = t0.elapsed().as_secs_f64();

            assert!(lote.total_casos >= 1, "{} devolvió 0 casos", nombre);
            if acta_unica {
                assert_eq!(
                    lote.total_casos, 1,
                    "{} es acta única y debe mantenerse en 1 caso",
                    nombre
                );
            }

            let con_formato = lote
                .casos
                .iter()
                .filter(|c| c.texto_original.to_lowercase().contains("dentro del radicado"))
                .count();
            let con_fuente = lote
                .casos
                .iter()
                .filter(|c| c.fuente_documento.is_some())
                .count();
            let redactados = lote
                .casos
                .iter()
                .filter(|c| {
                    c.fuente_documento.is_some()
                        || c.texto_original.to_lowercase().contains("dentro del radicado")
                })
                .count();

            let mut fecha_ini = String::new();
            let mut fecha_fin = String::new();
            for (pos, c) in lote.casos.iter().enumerate() {
                assert_eq!(
                    c.indice, pos,
                    "Los índices en {} deben ser consecutivos (0..N)",
                    nombre
                );
                let f = c
                    .fecha_orden
                    .clone()
                    .unwrap_or_else(|| extraer_fecha_hora_orden_fallback(&c.texto_original).0);
                if !f.is_empty() {
                    if fecha_ini.is_empty() {
                        fecha_ini = f.clone();
                    }
                    fecha_fin = f.clone();
                }
            }

            println!(
                "[{:02}/{}] {} | chars={} | casos={} | acta_unica={} | redactados={}/{} | formato={}/{} | fuente_doc={}/{} | rango={}..{} | {:.2}s",
                idx + 1,
                archivos.len(),
                nombre,
                chars_bruto,
                lote.total_casos,
                acta_unica,
                redactados,
                lote.total_casos,
                con_formato,
                lote.total_casos,
                con_fuente,
                lote.total_casos,
                if fecha_ini.is_empty() { "-" } else { &fecha_ini },
                if fecha_fin.is_empty() { "-" } else { &fecha_fin },
                secs
            );
            if !acta_unica && redactados < lote.total_casos {
                let mut impresos = 0usize;
                for (pos, c) in lote.casos.iter().enumerate() {
                    if c.fuente_documento.is_none()
                        && !c.texto_original.to_lowercase().contains("dentro del radicado")
                    {
                        let (f_c, h_c) = extraer_fecha_hora_orden_fallback(&c.texto_original);
                        let muestra: String = c
                            .texto_original
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ")
                            .chars()
                            .take(120)
                            .collect();
                        println!(
                            "  [CRUDO #{:02}] f={} h={} txt={}",
                            pos + 1,
                            f_c,
                            h_c,
                            muestra
                        );
                        impresos += 1;
                        if impresos >= 10 {
                            break;
                        }
                    }
                }
            }

            let low = nombre.to_lowercase();
            if !tiene_txt_wa && low.contains("whatsapp") {
                tiene_txt_wa = true;
                muestra_etapa2.push((
                    nombre.clone(),
                    lote.casos[0].texto_original.clone(),
                    lote.casos[0].fuente_documento.clone(),
                ));
            } else if !tiene_avance && low.contains("avance") {
                tiene_avance = true;
                muestra_etapa2.push((
                    nombre.clone(),
                    lote.casos[0].texto_original.clone(),
                    lote.casos[0].fuente_documento.clone(),
                ));
            } else if !tiene_listado && low.contains("listado") {
                tiene_listado = true;
                muestra_etapa2.push((
                    nombre.clone(),
                    lote.casos[0].texto_original.clone(),
                    lote.casos[0].fuente_documento.clone(),
                ));
            } else if !tiene_informe && low.contains("informe") {
                tiene_informe = true;
                muestra_etapa2.push((
                    nombre.clone(),
                    lote.casos[0].texto_original.clone(),
                    lote.casos[0].fuente_documento.clone(),
                ));
            }
        }

        for (nombre, texto_caso, fuente_doc) in muestra_etapa2 {
            let out = extraer_con_backoff_con_fuente(&texto_caso, fuente_doc.as_deref(), &ctx)
                .await
                .unwrap_or_else(|e| panic!("Fallo Etapa 2 en muestra de {}: {}", nombre, e));
            println!(
                "[ETAPA 2 MUESTRA] {} -> radicado_ok={} fecha='{}' hora='{}:{}' juz_ok={} real='{}' mot='{}' conf={:.2}",
                nombre,
                !out.radicado.trim().is_empty(),
                out.fecha,
                out.hora,
                out.minuto,
                !out.juzgado.trim().is_empty(),
                out.se_realizo,
                out.motivo,
                out.confianza_global
            );
            assert!(
                !out.radicado.trim().is_empty() || !out.juzgado.trim().is_empty(),
                "Etapa 2 en {} debe extraer al menos radicado o juzgado",
                nombre
            );
        }
    }

    #[test]
    fn test_normalizar_fecha_sin_anio_regla_enero_y_actual() {
        let dic = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        assert_eq!(
            normalizar_fecha_iso_con_referencia("30 de octubre", dic),
            "2026-10-30"
        );
        assert_eq!(
            normalizar_fecha_iso_con_referencia("12 diciembre", dic),
            "2026-12-12"
        );

        let ene = NaiveDate::from_ymd_opt(2027, 1, 10).unwrap();
        assert_eq!(
            normalizar_fecha_iso_con_referencia("15 de diciembre", ene),
            "2026-12-15"
        );
        assert_eq!(
            normalizar_fecha_iso_con_referencia("8 de enero", ene),
            "2027-01-08"
        );
        assert_eq!(
            normalizar_fecha_iso_con_referencia("15 de diciembre de 2025", ene),
            "2025-12-15"
        );

        let jun = NaiveDate::from_ymd_opt(2027, 6, 15).unwrap();
        assert_eq!(
            normalizar_fecha_iso_con_referencia("20 de mayo", jun),
            "2027-05-20"
        );
    }

    #[test]
    fn test_dividir_ventanas_no_parte_audiencia_narrativa_multilinea() {
        let mut doc = String::new();
        for i in 1..=10 {
            doc.push_str(&format!(
                "Radicado: 20001-60-01086-2024-{:05} Procesado Caso{}\n\
                 Juzgado {} Penal del Circuito, fecha {:02}/11/2026 a las 09:00 AM.\n\
                 Se instaló juicio oral y como observación se dejó constancia de {} testigos y nueva fecha.\n\n",
                i,
                i,
                i,
                i,
                "amplio detalle procesal continuo ".repeat(8)
            ));
        }

        let ventanas = dividir_documento_en_ventanas_contextuales(&doc, 1300);
        assert!(ventanas.len() >= 2, "Debe dividirse en múltiples ventanas");
        for (idx, v) in ventanas.iter().enumerate() {
            let abre_con_obs = v
                .texto
                .lines()
                .find(|l| !l.trim().is_empty())
                .is_some_and(|l| l.trim().starts_with("Se instaló") || l.trim().starts_with("Juzgado"));
            assert!(
                !abre_con_obs,
                "La ventana {} no debe arrancar con líneas huérfanas de mitad de audiencia: {}",
                idx,
                v.texto.lines().next().unwrap_or("")
            );
            let n_rads = v.texto.matches("Radicado:").count();
            let n_obs = v.texto.matches("Se instaló juicio oral").count();
            assert_eq!(
                n_rads, n_obs,
                "Ventana {} partió una audiencia multilínea ({} radicados vs {} observaciones)",
                idx, n_rads, n_obs
            );
        }
    }

    #[test]
    fn test_respaldo_conserva_encabezados_heredados() {
        let ventana = VentanaDocumento {
            texto: "\
9:00 AM | J2PCA | 20001-60-01086-2024-00398 | PROCESADO UNO | Juicio Oral | No Realizada (Juez)
9:30 AM | JPMSA | 20011-60-01232-2023-00562 | PROCESADO DOS | Sentencia | Realizada"
                .to_string(),
            contexto_encabezados: Some(
                "RELACIÓN CRONOLÓGICA 2026\n\
                 Fecha de sección vigente: Miércoles 18 de Noviembre de 2026\n\
                 Columnas de tabla vigentes: Hora | Despacho Judicial | Radicado | Procesado | Audiencia | Estado"
                    .to_string(),
            ),
        };

        let segs = segmentar_ventana_determinista_con_fechas(&ventana);
        assert_eq!(segs.len(), 2, "Debe recuperar ambas filas de la tabla heredada");
        assert!(segs[0].contains("Miércoles 18 de Noviembre de 2026"));
        assert!(segs[0].contains("Despacho Judicial:"));
        assert!(segs[1].contains("20011-60-01232-2023-00562"));
    }

    #[test]
    fn test_recuperar_audiencias_omitidas_cuando_llm_salta_o_corrompe_caso() {
        let ventana = VentanaDocumento {
            texto: "\
Miércoles 18 de Noviembre de 2026
Hora | Despacho Judicial | Radicado | Procesado | Audiencia | Estado
9:00 AM | J2PCA | 20001-60-01086-2024-00398 | PROCESADO UNO | Juicio Oral | No Realizada (Juez)
9:30 AM | JPMSA | 20011-60-01232-2023-00562 | PROCESADO DOS | Sentencia | Realizada
10:00 AM | J1PCA | 20001-60-01074-2023-01339 | PROCESADO TRES | Acusación | Realizada"
                .to_string(),
            contexto_encabezados: None,
        };
        let hoy = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        // Simula que el LLM cubrió la primera y corrompió/omitió las otras dos
        let parcial = vec![AudienciaPreorganizada {
            fecha_orden: "2026-11-18".into(),
            hora_orden: "09:00".into(),
            texto_normalizado: "Dentro del radicado 20001-60-01086-2024-00398 PROCESADO UNO, con fecha 18 de noviembre de 2026, ante el J2PCA, a las 9:00 a.m., audiencia de juicio oral, no realizada.".into(),
            fuente_literal: "Miércoles 18 de Noviembre de 2026 | 9:00 AM | J2PCA | 20001-60-01086-2024-00398 | PROCESADO UNO".into(),
        }];

        let saneado = validar_y_sanear_preorganizadas(parcial, &ventana, hoy);
        let completo = recuperar_audiencias_omitidas_de_ventana(saneado, &ventana, hoy);
        assert_eq!(
            completo.len(),
            3,
            "Debe recuperar las 2 audiencias faltantes sin duplicar la primera"
        );
        let unido = completo
            .iter()
            .map(|c| c.texto_normalizado.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(unido.contains("20011-60-01232-2023-00562"));
        assert!(unido.contains("20001-60-01074-2023-01339"));
    }

    #[test]
    fn test_fuente_documento_anclada_y_verifica_contradiccion_fecha_hora() {
        let ventana = VentanaDocumento {
            texto: "\
Miércoles 18 de Noviembre de 2026
Hora | Despacho Judicial | Radicado | Procesado | Audiencia | Estado
9:00 AM | J2PCA | 20001-60-01086-2024-00398 | PROCESADO UNO | Juicio Oral | Realizada"
                .to_string(),
            contexto_encabezados: None,
        };
        let hoy = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        // Etapa 1 cambió erróneamente fecha (19 en lugar de 18) y hora (14:00 en lugar de 9:00 AM),
        // y dejó fuente_literal vacía -> debe anclarse a ventana y revertir a fuente real
        let alterado = vec![AudienciaPreorganizada {
            fecha_orden: "2026-11-19".into(),
            hora_orden: "14:00".into(),
            texto_normalizado: "Dentro del radicado 20001-60-01086-2024-00398 PROCESADO UNO, con fecha 19/11/2026, ante el J2PCA, a las 14:00, audiencia de juicio oral, realizada.".into(),
            fuente_literal: String::new(),
        }];

        let saneados = validar_y_sanear_preorganizadas(alterado, &ventana, hoy);
        assert_eq!(saneados.len(), 1);
        assert!(
            saneados[0].fuente_literal.contains("20001-60-01086-2024-00398")
                && saneados[0].fuente_literal.contains("18 de Noviembre de 2026"),
            "Debe anclar fuente_literal al segmento real de ventana con su fecha"
        );
        assert!(
            saneados[0].texto_normalizado.contains("18 de Noviembre de 2026")
                && !saneados[0].texto_normalizado.contains("19/11/2026"),
            "Si Etapa 1 contradice fecha/hora literal, debe revertir al extracto original"
        );
        assert_eq!(
            saneados[0].fecha_orden, "2026-11-18",
            "fecha_orden debe corregirse a la fecha real del documento"
        );
        assert_eq!(
            saneados[0].hora_orden, "09:00",
            "hora_orden debe corregirse a la hora real del documento"
        );

        // Incluso cuando la narración es correcta, fecha_orden/hora_orden erróneos y "Por fijar" deben corregirse
        let ventana_por_fijar = VentanaDocumento {
            texto: "\
Miércoles 18 de Noviembre de 2026
Hora | Despacho Judicial | Radicado | Procesado | Audiencia | Estado
Por fijar | J2PCA | 20001-60-01086-2024-00398 | PROCESADO UNO | Juicio Oral | Realizada"
                .to_string(),
            contexto_encabezados: None,
        };
        let con_hora_inventada = vec![AudienciaPreorganizada {
            fecha_orden: "2026-11-19".into(),
            hora_orden: "14:00".into(),
            texto_normalizado: "Dentro del radicado 20001-60-01086-2024-00398 PROCESADO UNO, con fecha 18 de noviembre de 2026, ante el J2PCA, audiencia de juicio oral, la cual fue realizada.".into(),
            fuente_literal: String::new(),
        }];
        let saneados_pf = validar_y_sanear_preorganizadas(con_hora_inventada, &ventana_por_fijar, hoy);
        assert_eq!(saneados_pf.len(), 1);
        assert_eq!(saneados_pf[0].fecha_orden, "2026-11-18");
        assert_eq!(
            saneados_pf[0].hora_orden, "",
            "Cuando la fuente dice 'Por fijar', hora_orden debe quedar vacía"
        );

        let caso = CasoMasivo {
            texto_original: "Narración de prueba".into(),
            fuente_documento: Some("Extracto literal J2PCA".into()),
            ..Default::default()
        };
        assert_eq!(texto_fuente_autentica(&caso), "Extracto literal J2PCA");
    }

    #[test]
    fn test_rechaza_fechas_calendario_inexistentes_y_acepta_bisiesto() {
        let hoy = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        assert_eq!(normalizar_fecha_iso_con_referencia("31/02/2026", hoy), "");
        assert_eq!(normalizar_fecha_iso_con_referencia("2026-02-31", hoy), "");
        assert_eq!(normalizar_fecha_iso_con_referencia("29/02/2026", hoy), "");
        assert_eq!(normalizar_fecha_iso_con_referencia("31 de abril de 2026", hoy), "");
        assert_eq!(normalizar_fecha_iso_con_referencia("31 de febrero", hoy), "");
        assert_eq!(
            normalizar_fecha_iso_con_referencia("29/02/2028", hoy),
            "2028-02-29"
        );
        assert_eq!(
            normalizar_fecha_iso_con_referencia("2028-02-29", hoy),
            "2028-02-29"
        );

        let item_invalido = normalizar_fecha_hora_item_con_referencia(
            AudienciaPreorganizada {
                fecha_orden: "31/02/2026".into(),
                hora_orden: "09:00".into(),
                texto_normalizado: "Audiencia con fecha inválida 31/02/2026 ante J2PCA".into(),
                fuente_literal: String::new(),
            },
            hoy,
        );
        assert_eq!(item_invalido.fecha_orden, "");
    }

    #[test]
    fn test_enriquecer_fragmento_conserva_fecha_propia_sin_anio_y_hereda_solo_anio() {
        let hoy = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        let frag = "El 19 de noviembre a las 9:00 a.m. ante J2PCA radicado 20001-60-01086-2024-00398 juicio oral realizada.";
        let enriquecido = enriquecer_fragmento_con_contexto(
            frag,
            Some("Miércoles 18 de Noviembre de 2026"),
            Some("RELACIÓN 2026\nFecha de sección vigente: Miércoles 18 de Noviembre de 2026"),
        );
        assert!(
            !enriquecido.contains("18 de Noviembre"),
            "No debe anteponer la fecha del día 18 sobre una audiencia del día 19: {}",
            enriquecido
        );
        assert!(
            enriquecido.starts_with("Año: 2026 | "),
            "Debe heredar únicamente el año faltante: {}",
            enriquecido
        );
        assert_eq!(
            normalizar_fecha_iso_con_referencia(&enriquecido, hoy),
            "2026-11-19"
        );
    }

    #[test]
    fn test_fuente_literal_proviene_del_documento_incluso_si_modelo_altera_realizada() {
        let ventana = VentanaDocumento {
            texto: "\
Miércoles 18 de Noviembre de 2026
Hora | Despacho Judicial | Radicado | Procesado | Audiencia | Estado
9:00 AM | J2PCA | 20001-60-01086-2024-00398 | PROCESADO UNO | Juicio Oral | No Realizada (Juez)"
                .to_string(),
            contexto_encabezados: None,
        };
        let hoy = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        // El modelo cambió "No Realizada" por "Realizada" tanto en texto_normalizado como en fuente_literal
        let alterado = vec![AudienciaPreorganizada {
            fecha_orden: "2026-11-18".into(),
            hora_orden: "09:00".into(),
            texto_normalizado: "Dentro del radicado 20001-60-01086-2024-00398 PROCESADO UNO, con fecha 18 de noviembre de 2026, ante el J2PCA, a las 9:00 a.m., se llevó a cabo la audiencia de juicio oral, la cual fue realizada.".into(),
            fuente_literal: "Miércoles 18 de Noviembre de 2026 | 9:00 AM | J2PCA | 20001-60-01086-2024-00398 | PROCESADO UNO | Juicio Oral | Realizada".into(),
        }];

        let saneados = validar_y_sanear_preorganizadas(alterado, &ventana, hoy);
        assert_eq!(saneados.len(), 1);
        assert!(
            saneados[0].fuente_literal.contains("No Realizada"),
            "fuente_literal debe construirse desde el segmento documental real, no desde la cita alterada: {}",
            saneados[0].fuente_literal
        );
        assert!(
            saneados[0].texto_normalizado.contains("No Realizada"),
            "Si Etapa 1 invierte 'No Realizada' a 'Realizada', debe revertir a la fuente real: {}",
            saneados[0].texto_normalizado
        );
    }

    #[test]
    fn test_recuperar_audiencias_mismo_cui_distintas_fechas_conserva_ambas_en_orden_documento() {
        let ventana = VentanaDocumento {
            texto: "\
Miércoles 18 de Noviembre de 2026
Hora | Despacho Judicial | Radicado | Procesado | Audiencia | Estado
9:00 AM | J2PCA | 20001-60-01086-2024-00398 | PROCESADO UNO | Juicio Oral | No Realizada (Juez)
Jueves 19 de Noviembre de 2026
Hora | Despacho Judicial | Radicado | Procesado | Audiencia | Estado
10:00 AM | J2PCA | 20001-60-01086-2024-00398 | PROCESADO UNO | Juicio Oral | Realizada"
                .to_string(),
            contexto_encabezados: None,
        };
        let hoy = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        // El proveedor omitió el día 18 y devolvió únicamente el día 19
        let parcial = vec![AudienciaPreorganizada {
            fecha_orden: "2026-11-19".into(),
            hora_orden: "10:00".into(),
            texto_normalizado: "Dentro del radicado 20001-60-01086-2024-00398 PROCESADO UNO, con fecha 19 de noviembre de 2026, ante el J2PCA, a las 10:00 a.m., audiencia de juicio oral, la cual fue realizada.".into(),
            fuente_literal: String::new(),
        }];

        let saneado = validar_y_sanear_preorganizadas(parcial, &ventana, hoy);
        let completo = recuperar_audiencias_omitidas_de_ventana(saneado, &ventana, hoy);
        assert_eq!(completo.len(), 2, "Debe conservar exactamente una audiencia por cada fecha");
        assert_eq!(
            completo[0].fecha_orden, "2026-11-18",
            "La audiencia del 18 debe recuperarse primero en el orden del documento"
        );
        assert!(completo[0].texto_normalizado.contains("No Realizada"));
        assert_eq!(
            completo[1].fecha_orden, "2026-11-19",
            "La audiencia del 19 debe permanecer en segunda posición"
        );
        assert!(completo[1].texto_normalizado.contains("la cual fue realizada"));
    }

    #[tokio::test]
    async fn test_error_proveedor_conserva_nota_corta_sin_cui_y_filtra_resumen() {
        let hoy = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        let cfg = crate::config::AppSettings::default();

        let ventana_nota = VentanaDocumento {
            texto: "Acusación contra ANA ROJAS, 18/11/2026, SI".to_string(),
            contexto_encabezados: None,
        };
        let rescatados = resolver_items_ventana_preorganizacion(
            Err("timeout proveedor".to_string()),
            &ventana_nota,
            &cfg,
            hoy,
        )
        .await;
        assert_eq!(
            rescatados.len(),
            1,
            "Ante error del proveedor, la nota corta válida debe conservarse sin exigir CUI largo"
        );
        assert!(rescatados[0].texto_normalizado.contains("ANA ROJAS"));

        let ventana_resumen = VentanaDocumento {
            texto: "Total de Audiencias Agendadas | 38 | 100.0%".to_string(),
            contexto_encabezados: None,
        };
        let sin_resumen_err = resolver_items_ventana_preorganizacion(
            Err("timeout proveedor".to_string()),
            &ventana_resumen,
            &cfg,
            hoy,
        )
        .await;
        assert!(
            sin_resumen_err.is_empty(),
            "Incluso ante error del proveedor, las filas de resumen confirmadas deben filtrarse"
        );
        let sin_resumen_ok = resolver_items_ventana_preorganizacion(
            Ok(Vec::new()),
            &ventana_resumen,
            &cfg,
            hoy,
        )
        .await;
        assert!(sin_resumen_ok.is_empty());
    }

    #[tokio::test]
    async fn test_masivo_conserva_orden_documento_original_y_indices_consecutivos() {
        // Documento deliberadamente NO cronológico: 10/12 -> 18/11 -> 02/12
        let texto_doc = "\
10/12/2026 - Juzgado 1 Penal - Radicado 200016001086202400101 - CASO PRIMERO - Juicio Oral - Realizada

18/11/2026 - Juzgado 2 Penal - Radicado 200016001086202400202 - CASO SEGUNDO - Acusación - Realizada

02/12/2026 - Juzgado 3 Penal - Radicado 200016001086202400303 - CASO TERCERO - Preparatoria - Realizada";

        let items = preorganizar_y_segmentar_casos_con_settings(texto_doc, None, None).await;
        assert_eq!(items.len(), 3);
        assert!(items[0].texto_normalizado.contains("CASO PRIMERO"));
        assert!(items[1].texto_normalizado.contains("CASO SEGUNDO"));
        assert!(items[2].texto_normalizado.contains("CASO TERCERO"));

        // ordenar_y_contar_lote debe mantener índices consecutivos (0, 1, 2, 3) sin saltar por confianza
        let mut lote = LoteMasivo {
            id: "lote-orden".into(),
            casos: vec![
                CasoMasivo {
                    id: "c-4".into(),
                    indice: 3,
                    estado: "por_revisar".into(),
                    confianza_porcentaje: 100,
                    ..Default::default()
                },
                CasoMasivo {
                    id: "c-1".into(),
                    indice: 0,
                    estado: "por_revisar".into(),
                    confianza_porcentaje: 71,
                    ..Default::default()
                },
                CasoMasivo {
                    id: "c-3".into(),
                    indice: 2,
                    estado: "por_revisar".into(),
                    confianza_porcentaje: 84,
                    ..Default::default()
                },
                CasoMasivo {
                    id: "c-2".into(),
                    indice: 1,
                    estado: "por_revisar".into(),
                    confianza_porcentaje: 96,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        ordenar_y_contar_lote(&mut lote);
        let indices: Vec<usize> = lote.casos.iter().map(|c| c.indice).collect();
        assert_eq!(indices, vec![0, 1, 2, 3]);
    }

    #[test]
    fn test_dividir_ventanas_no_corta_por_linea_vacia_antes_de_observaciones() {
        let mut doc = String::new();
        for i in 1..=8 {
            doc.push_str(&format!(
                "Radicado: 20001-60-01086-2024-{:05} Procesado Caso{}\n\
                 Juzgado {} Penal del Circuito, fecha {:02}/11/2026 a las 09:00 AM.\n\n\
                 Observaciones: detalle extenso de audiencia {} para probar continuidad tras línea vacía.\n\n",
                i,
                i,
                i,
                i,
                "constancia procesal continua ".repeat(10)
            ));
        }

        let ventanas = dividir_documento_en_ventanas_contextuales(&doc, 1300);
        assert!(ventanas.len() >= 2);
        for (idx, v) in ventanas.iter().enumerate() {
            let primera = v
                .texto
                .lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("")
                .trim();
            assert!(
                !primera.starts_with("Observaciones:"),
                "La ventana {} cortó una audiencia justo en la línea vacía antes de Observaciones: {}",
                idx,
                primera
            );
            assert_eq!(
                v.texto.matches("Radicado:").count(),
                v.texto.matches("Observaciones:").count(),
                "Ventana {} dejó Radicado y Observaciones desparejados",
                idx
            );
            // Ninguna ventana posterior debe heredar Radicado del Caso 1 como encabezado_general
            if idx > 0 {
                assert!(
                    !v.contexto_encabezados
                        .as_deref()
                        .unwrap_or("")
                        .contains("20001-60-01086-2024-00001"),
                    "encabezado_general no debe filtrar el Radicado del Caso 1 a ventanas posteriores: {:?}",
                    v.contexto_encabezados
                );
            }
        }
    }

    #[test]
    fn test_parrafo_narrativo_multiaudiencia_con_guiones_conserva_fuentes_y_orden_exacto() {
        let hoy = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        let ventana = VentanaDocumento {
            texto: "El 10 de diciembre de 2026 a las 9:00 AM ante J2PCA radicado 20001-60-01086-2024-00101 procesado JUAN PEREZ juicio oral realizada. El 18 de noviembre de 2026 a las 10:00 AM ante J3PCA radicado 20001-60-01086-2024-00202 procesado MARIA LOPEZ acusacion no realizada por juez. El 02 de diciembre de 2026 a las 11:00 AM ante J4PCA radicado 20001-60-01086-2024-00303 procesado CARLOS GOMEZ preparatoria realizada."
                .to_string(),
            contexto_encabezados: None,
        };
        // Simula al proveedor devolviendo los 3 casos desordenados (en orden cronológico en vez del documento)
        let items_llm = vec![
            AudienciaPreorganizada {
                fecha_orden: "2026-11-18".into(),
                hora_orden: "10:00".into(),
                texto_normalizado: "Dentro del radicado 20001-60-01086-2024-00202 MARIA LOPEZ, con fecha 18 de noviembre de 2026, ante el J3PCA, a las 10:00 a.m., audiencia de acusación, la cual fue no realizada.".into(),
                fuente_literal: "El 18 de noviembre de 2026 a las 10:00 AM ante J3PCA radicado 20001-60-01086-2024-00202 procesado MARIA LOPEZ acusacion no realizada por juez.".into(),
            },
            AudienciaPreorganizada {
                fecha_orden: "2026-12-02".into(),
                hora_orden: "11:00".into(),
                texto_normalizado: "Dentro del radicado 20001-60-01086-2024-00303 CARLOS GOMEZ, con fecha 2 de diciembre de 2026, ante el J4PCA, a las 11:00 a.m., audiencia preparatoria, la cual fue realizada.".into(),
                fuente_literal: "El 02 de diciembre de 2026 a las 11:00 AM ante J4PCA radicado 20001-60-01086-2024-00303 procesado CARLOS GOMEZ preparatoria realizada.".into(),
            },
            AudienciaPreorganizada {
                fecha_orden: "2026-12-10".into(),
                hora_orden: "09:00".into(),
                texto_normalizado: "Dentro del radicado 20001-60-01086-2024-00101 JUAN PEREZ, con fecha 10 de diciembre de 2026, ante el J2PCA, a las 9:00 a.m., audiencia de juicio oral, la cual fue realizada.".into(),
                fuente_literal: "El 10 de diciembre de 2026 a las 9:00 AM ante J2PCA radicado 20001-60-01086-2024-00101 procesado JUAN PEREZ juicio oral realizada.".into(),
            },
        ];

        let saneados = validar_y_sanear_preorganizadas(items_llm, &ventana, hoy);
        assert_eq!(saneados.len(), 3, "No debe perder ni colapsar casos de un bloque narrativo");
        // Cada caso debe conservar SU propia fuente literal y fecha, jamás el bloque completo de 3 casos
        for it in &saneados {
            assert_eq!(
                cuis_unicos_de_texto(&it.fuente_literal).len(),
                1,
                "fuente_literal no debe contener múltiples CUIs del bloque compuesto: {}",
                it.fuente_literal
            );
        }

        let orden_doc = recuperar_audiencias_omitidas_de_ventana(saneados, &ventana, hoy);
        assert_eq!(orden_doc.len(), 3, "No debe duplicar el bloque compuesto cuando los 3 CUIs están cubiertos");
        assert!(orden_doc[0].texto_normalizado.contains("00101"), "Caso #1 del doc debe ir primero");
        assert!(orden_doc[1].texto_normalizado.contains("00202"), "Caso #2 del doc debe ir segundo");
        assert!(orden_doc[2].texto_normalizado.contains("00303"), "Caso #3 del doc debe ir tercero");

        // Si el proveedor omite el caso del medio (00202), debe recuperarse únicamente esa oración en posición #2
        let parcial = vec![orden_doc[0].clone(), orden_doc[2].clone()];
        let rescatado = recuperar_audiencias_omitidas_de_ventana(parcial, &ventana, hoy);
        assert_eq!(rescatado.len(), 3);
        assert!(rescatado[0].texto_normalizado.contains("00101"));
        assert!(rescatado[1].texto_normalizado.contains("00202"));
        assert!(rescatado[2].texto_normalizado.contains("00303"));
    }

    #[test]
    fn test_offsets_segmentos_no_entra_en_panico_con_utf8_multibyte_y_guiones() {
        let ventana = VentanaDocumento {
            texto: "• «Audiencia 1» — Radicado 20001-60-01086-2024-00101 del 10/12/2026 ante J2PCA realizada.\n\n\
                    • «Audiencia 2» — Radicado 20001-60-01086-2024-00202 del 18/11/2026 ante J3PCA realizada."
                .to_string(),
            contexto_encabezados: None,
        };
        let hoy = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        let items = vec![
            AudienciaPreorganizada {
                fecha_orden: "2026-11-18".into(),
                hora_orden: String::new(),
                texto_normalizado: "Dentro del radicado 20001-60-01086-2024-00202 del 18/11/2026 ante J3PCA realizada.".into(),
                fuente_literal: String::new(),
            },
        ];
        let saneados = validar_y_sanear_preorganizadas(items, &ventana, hoy);
        let completos = recuperar_audiencias_omitidas_de_ventana(saneados, &ventana, hoy);
        assert_eq!(completos.len(), 2);
        assert!(completos[0].texto_normalizado.contains("00101"));
        assert!(completos[1].texto_normalizado.contains("00202"));
    }

    #[test]
    fn test_contradiccion_realizacion_amplia_y_ficha_no_se_parte_en_procesado() {
        let hoy = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        assert!(fuente_contradice_narracion(
            "Dentro del radicado 20001-60-01086-2024-00398, 18/11/2026, ante J2PCA, audiencia de juicio oral, estado: realizada.",
            "Fecha: 18/11/2026 | 9:00 AM | J2PCA | 20001-60-01086-2024-00398 | Juicio Oral | No Realizada (Juez)",
            hoy
        ));
        assert!(fuente_contradice_narracion(
            "Audiencia de acusación contra ANA ROJAS del 18/11/2026, no se llevó a cabo.",
            "Acusación contra ANA ROJAS, 18/11/2026, SI",
            hoy
        ));
        // Ficha multilínea Radicado + Procesado sin línea en blanco NO debe partirse en Procesado:
        assert!(
            !es_limite_seguro_entre_casos("Procesado: JUAN PEREZ", false, false),
            "Procesado: inmediatamente tras Radicado: no debe ser límite de corte entre casos"
        );
        assert!(
            es_limite_seguro_entre_casos("Procesado: JUAN PEREZ", true, false),
            "Procesado: tras línea en blanco sí puede iniciar un nuevo caso"
        );
    }

    #[test]
    fn test_extraer_lineas_literales_no_cruza_fechas_en_cui_repetido_y_expande_cita_truncada() {
        let hoy = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        let ventana = VentanaDocumento {
            texto: "\
Miércoles 18 de Noviembre de 2026
Hora | Despacho Judicial | Radicado | Procesado | Audiencia | Estado
9:00 AM | J2PCA | 20001-60-01086-2024-00398 | PROCESADO UNO | Juicio Oral | No Realizada (Juez)
Jueves 19 de Noviembre de 2026
Hora | Despacho Judicial | Radicado | Procesado | Audiencia | Estado
10:00 AM | J2PCA | 20001-60-01086-2024-00398 | PROCESADO UNO | Juicio Oral | Realizada"
                .to_string(),
            contexto_encabezados: None,
        };
        // Si el modelo alucina día 20 cuando hay dos fechas distintas (18 y 19) para el mismo CUI,
        // extraer_lineas_literales_de_ventana NO debe agarrar la línea del día 18 arbitrariamente.
        let item_fecha_ambigua = AudienciaPreorganizada {
            fecha_orden: "2026-11-20".into(),
            hora_orden: "15:00".into(),
            texto_normalizado: "Dentro del radicado 20001-60-01086-2024-00398 PROCESADO UNO del 20 de noviembre de 2026.".into(),
            fuente_literal: String::new(),
        };
        assert!(
            extraer_lineas_literales_de_ventana(&item_fecha_ambigua, &ventana, hoy).is_none(),
            "No debe asignar arbitrariamente el día 18 cuando el CUI aparece en dos fechas distintas y ninguna coincide"
        );

        // Si el modelo trunca la cita literal omitiendo "| No Realizada (Juez)", expandir_subcadena_literal_en_ventana
        // debe restaurar la línea completa del documento con su fecha de sección.
        let cuis = cuis_largos_de_texto("20001-60-01086-2024-00398");
        let expandida = expandir_subcadena_literal_en_ventana(
            "9:00 AM | J2PCA | 20001-60-01086-2024-00398 | PROCESADO UNO | Juicio Oral",
            &ventana,
            &cuis,
            hoy,
        );
        assert!(
            expandida.contains("No Realizada (Juez)") && expandida.contains("18 de Noviembre de 2026"),
            "Debe expandir cita truncada a la línea completa y heredar su fecha de sección: {}",
            expandida
        );
    }

    #[test]
    fn test_enriquecer_y_contradiccion_ignoran_fecha_reprogramacion_en_obs() {
        let hoy = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        let frag = "Hora: 11:00 AM | Despacho Judicial: Juzgado 4 Especializado | Radicado: 20001-60-01000-2024-00011 | Procesado / Delito: Persona Ejemplo TresDelito: Conducta de prueba | Audiencia: Juicio Oral | Estado y Observaciones: Estado: No Realizada (Juez)Obs: Reprogramada por el Juzgado para el día 11 de marzo de 2027 a las 10:00 AM.";

        let enriquecido = enriquecer_fragmento_con_contexto(
            frag,
            Some("Jueves 3 de Diciembre de 2026"),
            None,
        );
        assert!(
            enriquecido.starts_with("Fecha: Jueves 3 de Diciembre de 2026 |"),
            "La fecha futura dentro de Obs: no debe impedir heredar la fecha de sección: {}",
            enriquecido
        );

        let narracion_ok = "Dentro del radicado 20001-60-01000-2024-00011 (Persona Ejemplo Tres), con fecha 3 de diciembre de 2026, ante el Juzgado 4 Especializado, a las 11:00, se llevó a cabo la audiencia de juicio oral, la cual fue no realizada. Como observación, fue reprogramada por el Juzgado para el día 11 de marzo de 2027 a las 10:00 AM.";
        assert!(
            !fuente_contradice_narracion(narracion_ok, &enriquecido, hoy),
            "No debe disparar falsa contradicción entre fecha de sección (03/12/2026) y reprogramación futura en Obs (11/03/2027)"
        );

        let narracion_invertida = "Dentro del radicado 20001-60-01000-2024-00011 (Persona Ejemplo Tres), con fecha 3 de diciembre de 2026, ante el Juzgado 4 Especializado, a las 11:00, se llevó a cabo la audiencia de juicio oral, la cual fue realizada. Como observación, reprogramada para el 11 de marzo de 2027.";
        assert!(
            fuente_contradice_narracion(narracion_invertida, &enriquecido, hoy),
            "Debe detectar contradicción cuando Estado: No Realizada (...) se invierte a fue realizada"
        );
    }

    #[test]
    fn test_recuperar_omitidas_no_incorpora_filas_tabla_resumen_kpi() {
        let hoy = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        assert!(es_fila_resumen_sin_audiencia(
            "Indicador Procesal: No Realizadas por Causa del Juez / Despacho | Cantidad de Diligencias: 16 | Porcentaje (%): 42.1%"
        ));
        assert!(es_fila_resumen_sin_audiencia(
            "Indicador Procesal: Total de Audiencias Agendadas | Cantidad de Diligencias: 38 | Porcentaje (%): 100.0%"
        ));

        let ventana = VentanaDocumento {
            texto: "\
Indicador Procesal | Cantidad de Diligencias | Porcentaje (%)
Total de Audiencias Agendadas | 38 | 100.0%
No Realizadas por Causa del Juez / Despacho | 16 | 42.1%
Miércoles 18 de Noviembre de 2026
Hora | Despacho Judicial | Radicado | Procesado / Delito | Audiencia | Estado y Observaciones
9:00 AM | Juzgado 1 Penal del Circuito FC | 20001-60-01000-2024-00398 | Persona Ejemplo Cuatro | Juicio Oral | Estado: No Realizada (Juez)"
                .to_string(),
            contexto_encabezados: None,
        };
        let items_llm = vec![AudienciaPreorganizada {
            fecha_orden: "2026-11-18".into(),
            hora_orden: "09:00".into(),
            texto_normalizado: "Dentro del radicado 20001-60-01000-2024-00398 (Persona Ejemplo Cuatro), con fecha 18 de noviembre de 2026, ante el Juzgado 1 Penal del Circuito FC, a las 09:00, se llevó a cabo la audiencia de juicio oral, la cual fue no realizada.".into(),
            fuente_literal: "Hora: 9:00 AM | Despacho Judicial: Juzgado 1 Penal del Circuito FC | Radicado: 20001-60-01000-2024-00398 | Procesado / Delito: Persona Ejemplo Cuatro | Audiencia: Juicio Oral | Estado y Observaciones: Estado: No Realizada (Juez)".into(),
        }];
        let saneados = validar_y_sanear_preorganizadas(items_llm, &ventana, hoy);
        let recuperados = recuperar_audiencias_omitidas_de_ventana(saneados, &ventana, hoy);
        assert_eq!(
            recuperados.len(),
            1,
            "Las filas KPI de resumen ejecutivo no deben recuperarse como casos adicionales: {:?}",
            recuperados
        );
    }

    #[test]
    fn test_normalizar_hora_y_fecha_formatos_colombianos_reales() {
        let hoy = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        assert_eq!(normalizar_hora_24("Hora: 2:30 P. M."), "14:30");
        assert_eq!(normalizar_hora_24("Hora: 2:00.p.m"), "14:00");
        assert_eq!(normalizar_hora_24("hora 8: 00 a.m al señor"), "08:00");
        assert_eq!(normalizar_hora_24("hora 12: 00 p.m al señor"), "12:00");
        assert_eq!(
            normalizar_hora_24("a las 10,30 de la mañana"),
            "10:30"
        );
        assert_eq!(
            normalizar_fecha_iso_con_referencia("VEINTIUNO (21) DE OCTUBRE DE 2026", hoy),
            "2026-10-21"
        );
        assert_eq!(
            normalizar_fecha_iso_con_referencia(
                "miércoles, veintiuno (21) de octubre de dos mil veintiséis (2.026)",
                hoy
            ),
            "2026-10-21"
        );
    }

    #[test]
    fn test_fuente_multifecha_instalada_y_gestion_contacto_no_duplican() {
        let hoy = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();

        // 1) Fila con fecha de llamada (27-10) + fecha de audiencia (28 octubre):
        // no debe contradecir la narración del 28/10 ni duplicarse al recuperar omisiones.
        let fuente_mixta = "PERSONA PRUEBA CINCO 200016001000201900769 | 27-10-2026. Se le llamo al número 3000000001. | Otras actuaciones. juicio 28 octubre 2026. Se suspende para que el fiscal haga las gestiones.";
        let narr_28 = "Dentro del radicado 200016001000201900769 (PERSONA PRUEBA CINCO), con fecha 28 de octubre de 2026, se llevó a cabo la audiencia de juicio oral, la cual fue no realizada.";
        assert!(
            !fuente_contradice_narracion(narr_28, fuente_mixta, hoy),
            "Debe aceptar cualquiera de las fechas presentes en la fuente real"
        );

        let ventana = VentanaDocumento {
            texto: format!(
                "{}\nPERSONA PRUEBA SEIS 200016001000202000337 | 30-10-2026. Se le enviaron nuevamente los EMP de la fiscalía y el escrito de acusación al correo electrónico. Petición por wasap 3000000002. | ",
                fuente_mixta
            ),
            contexto_encabezados: None,
        };
        let items_llm = vec![AudienciaPreorganizada {
            fecha_orden: "2026-10-28".into(),
            hora_orden: String::new(),
            texto_normalizado: narr_28.into(),
            fuente_literal: fuente_mixta.into(),
        }];
        let recuperados = recuperar_audiencias_omitidas_de_ventana(items_llm, &ventana, hoy);
        assert_eq!(
            recuperados.len(),
            1,
            "No debe duplicar la audiencia multi-fecha ni re-inyectar gestiones de WhatsApp/correo sin audiencia: {:?}",
            recuperados
        );

        // 2) Audiencia instalada con testigos que se suspende al final no debe chocar contra "fue realizada"
        let fuente_instalada = "instalación de juicio oral, se escuchó a la testigo, suspende fiscalía por testigos";
        let narr_realizada = "Dentro del radicado 200016001000202100054, con fecha 11 de noviembre de 2026, se llevó a cabo la audiencia de juicio oral, la cual fue realizada.";
        assert!(
            !fuente_contradice_narracion(narr_realizada, fuente_instalada, hoy),
            "Audiencia instalada y luego suspendida no debe revertirse por falsa contradicción"
        );
    }

    #[test]
    fn test_cruce_audiencia_con_segundo_cui_no_duplica_ni_pierde_fuente() {
        let hoy = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        let texto_cruce = "El día 26 de octubre de 2026, debía conectarme para realizar audiencia de juicio del señor Persona Prueba Siete, RADICADO 200016001000202400322, la audiencia no la hice porque estaba en audiencia de principio de oportunidad con el juzgado 03 penal radicado 200016001000202600352.";
        let ventana = VentanaDocumento {
            texto: texto_cruce.to_string(),
            contexto_encabezados: None,
        };
        let narr = "Dentro del radicado 200016001000202400322 (Persona Prueba Siete), con fecha 26 de octubre de 2026, a hora sin registro, se programó audiencia de juicio oral, la cual no se realizó por cruce con otra audiencia.";
        let items_llm = vec![AudienciaPreorganizada {
            fecha_orden: "2026-10-26".into(),
            hora_orden: String::new(),
            texto_normalizado: narr.into(),
            fuente_literal: String::new(),
        }];

        let saneados = validar_y_sanear_preorganizadas(items_llm, &ventana, hoy);
        assert_eq!(saneados.len(), 1);
        assert_eq!(saneados[0].fuente_literal, texto_cruce);
        assert_eq!(saneados[0].texto_normalizado, narr);

        let recuperados = recuperar_audiencias_omitidas_de_ventana(saneados, &ventana, hoy);
        assert_eq!(
            recuperados.len(),
            1,
            "El CUI mencionado por cruce no debe disparar un segundo caso duplicado: {:?}",
            recuperados
        );
    }

    #[test]
    fn test_whatsapp_hereda_fecha_compacta_y_recorta_verificacion_futura() {
        let hoy = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        let ventana = VentanaDocumento {
            texto: "\
NOVIEMBRE 9.- CONTINUA JUICIO PERSONA PRUEBA OCHO 2025-00005.- FISCAL PIDIO REPROGRAMACION.- SE FIJO PARA 24 NOVIEMBRE

CONTINUA PREPARATORIA PERSONA PRUEBA NUEVE.- HURTO AGRAVADO.- 2024-01151.- SE SUSPENDIO PORQUE ACEPTA PREACUERDO QUE SERA PRESENTADO PARA VERI-FICACION EL 27 NOV"
                .to_string(),
            contexto_encabezados: None,
        };

        let segs = segmentar_ventana_determinista_con_fechas(&ventana);
        assert_eq!(segs.len(), 2);
        assert!(
            segs[1].starts_with("Fecha: NOVIEMBRE 9 |"),
            "El párrafo siguiente sin fecha debe heredar 'NOVIEMBRE 9': {}",
            segs[1]
        );

        let narr_ejemplo = "Dentro del radicado 2024-01151 (PERSONA PRUEBA NUEVE), con fecha 9 de noviembre de 2026, se llevó a cabo audiencia preparatoria, la cual fue suspendida. Como observación, será presentado preacuerdo para verificación el 27 de noviembre.";
        assert!(
            !fuente_contradice_narracion(narr_ejemplo, &segs[1], hoy),
            "No debe contradecir la fecha heredada 09/11/2026 contra VERI-FICACION EL 27 NOV"
        );
        assert_eq!(normalizar_hora_24("fecha noviembre 9 del 2026 hora 8: am"), "08:00");
        assert_eq!(
            normalizar_fecha_iso_con_referencia("O5 DE NOVIEMBRE DE 2026", hoy),
            "2026-11-05"
        );
    }

    #[test]
    fn test_radicados_cortos_misma_fecha_y_gestion_whatsapp_acta() {
        let hoy = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        let ventana = VentanaDocumento {
            texto: "\
4. Dentro del radicado 2022-0004, correspondiente a Persona Ejemplo Diez, con fecha 24 de noviembre, ante el Juzgado 04 del Circuito Especializado, sin hora registrada, se programó audiencia de juicio oral, la cual no se realizó.

5. Dentro del radicado 2020-00381, correspondiente a Persona Ejemplo Once, con fecha 24 de noviembre, ante el Juzgado 05 del Circuito, sin hora registrada, se programó audiencia de juicio oral, la cual no se llevó a cabo."
                .to_string(),
            contexto_encabezados: None,
        };
        let items_llm = vec![
            AudienciaPreorganizada {
                fecha_orden: "2026-11-24".into(),
                hora_orden: String::new(),
                texto_normalizado: "Dentro del radicado 2022-0004 (Persona Ejemplo Diez), con fecha 24 de noviembre de 2026, ante el Juzgado 04 del Circuito Especializado, audiencia de juicio oral, no realizada.".into(),
                fuente_literal: String::new(),
            },
            AudienciaPreorganizada {
                fecha_orden: "2026-11-24".into(),
                hora_orden: String::new(),
                texto_normalizado: "Dentro del radicado 2020-00381 (Persona Ejemplo Once), con fecha 24 de noviembre de 2026, ante el Juzgado 05 del Circuito, audiencia de juicio oral, no realizada.".into(),
                fuente_literal: String::new(),
            },
        ];
        let saneados = validar_y_sanear_preorganizadas(items_llm, &ventana, hoy);
        assert_eq!(saneados.len(), 2);
        assert!(saneados[0].fuente_literal.contains("2022-0004"));
        assert!(saneados[1].fuente_literal.contains("2020-00381"));

        let nota_wp = "PERSONA PRUEBA DOCE 200016001000202000337 | 25-10-2026. Se le envío al usuario al wasap 3000000003 el acta con la fecha de la próxima audiencia. 11-12-2026. juicio oral | ";
        assert!(es_gestion_contacto_sin_audiencia(nota_wp));

        let nota_audiencia = "PERSONA PRUEBA CINCO 200016001000201900769 | 27-10-2026. Se le llamo. | Otras actuaciones. juicio 28 octubre 2026. Se suspende.";
        assert!(!es_gestion_contacto_sin_audiencia(nota_audiencia));
    }

    #[test]
    fn test_fecha_mes_dia_dos_digitos_no_trunca_y_reprograma_presente() {
        let hoy = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        assert_eq!(
            normalizar_fecha_iso_con_referencia("fecha noviembre 17 del 2026 hora 11:00 am", hoy),
            "2026-11-17"
        );
        assert_eq!(
            normalizar_fecha_iso_con_referencia("diciembre 23", hoy),
            "2026-12-23"
        );

        let fb_inicio = extraer_fecha_hora_orden_fallback(
            "Reprogramación de audiencia del 04 de noviembre de 2026 ante J2PCA.",
        );
        assert_eq!(fb_inicio.0, "2026-11-04");

        // Dos filas con el mismo CUI en fechas 23/11 y 27/11:
        // Pasada 1b por fecha principal debe emparejar cada fila con su fecha sin duplicar.
        let ventana = VentanaDocumento {
            texto: "\
FECHA | HORA | PROCESADO | AUDIENCIA | RADICADO | ACTUACIONES
23/11/2026 | 2:30 p.m | PERSONA EJEMPLO TRECE | SENTIDO DE FALLO | 20001600100020110152900 | Fracasa por cruce, se reprograma para el día 27 de noviembre de 2026 a las 3:30 pm
27/11/2026 | 3:30 P.m | PERSONA EJEMPLO TRECE | SENTIDO DE FALLO | 20001600100020110152900 | Fracasa por cruce, se reprograma para el día 9 de abril de 2027 a las 3:30 pm"
                .to_string(),
            contexto_encabezados: None,
        };
        let items_llm = vec![
            AudienciaPreorganizada {
                fecha_orden: "2026-11-23".into(),
                hora_orden: "14:30".into(),
                texto_normalizado: "Dentro del radicado 20001600100020110152900 PERSONA EJEMPLO TRECE, con fecha 23 de noviembre de 2026, a las 14:30, sentido de fallo, no realizada. Como observación, reprogramada para el 27 de noviembre de 2026.".into(),
                fuente_literal: String::new(),
            },
            AudienciaPreorganizada {
                fecha_orden: "2026-11-27".into(),
                hora_orden: "15:30".into(),
                texto_normalizado: "Dentro del radicado 20001600100020110152900 PERSONA EJEMPLO TRECE, con fecha 27 de noviembre de 2026, a las 15:30, sentido de fallo, no realizada.".into(),
                fuente_literal: String::new(),
            },
        ];
        let saneados = validar_y_sanear_preorganizadas(items_llm, &ventana, hoy);
        let recuperados = recuperar_audiencias_omitidas_de_ventana(saneados, &ventana, hoy);
        assert_eq!(recuperados.len(), 2);
        assert_eq!(recuperados[0].fecha_orden, "2026-11-23");
        assert_eq!(recuperados[1].fecha_orden, "2026-11-27");
    }

    #[test]
    fn test_cruce_en_observacion_item_no_ancla_a_otra_audiencia_del_mismo_dia() {
        let hoy = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        let p04 = "El día 26 de octubre de 2026, me conecté para realizar audiencia de principio de oportunidad del señor Persona Prueba Catorce, RADICADO 200016001000202600352, la audiencia se realizó con normalidad y se le dio el principio de oportunidad.";
        let p05 = "El día 26 de octubre de 2026, debía conectarme para realizar audiencia de juicio del señor Persona Prueba Siete, RADICADO 200016001000202400322, la audiencia no la hice porque estaba en audiencia de principio de oportunidad con el juzgado 02 penal municipal de control de garantías, RAD 200016001000202600352, la nueva fecha por auto.";
        let ventana = VentanaDocumento {
            texto: format!("{}\n\n{}", p04, p05),
            contexto_encabezados: None,
        };
        let items_llm = vec![
            AudienciaPreorganizada {
                fecha_orden: "2026-10-26".into(),
                hora_orden: String::new(),
                texto_normalizado: "Dentro del radicado 200016001000202600352 (Persona Prueba Catorce), con fecha 26 de octubre de 2026, audiencia de principio de oportunidad, la cual fue realizada.".into(),
                fuente_literal: String::new(),
            },
            AudienciaPreorganizada {
                fecha_orden: "2026-10-26".into(),
                hora_orden: String::new(),
                texto_normalizado: "Dentro del radicado 200016001000202400322 (Persona Prueba Siete), con fecha 26 de octubre de 2026, audiencia de juicio oral, la cual fue no realizada. Como observación, no se realizó porque estaba en audiencia de principio de oportunidad RAD 200016001000202600352.".into(),
                fuente_literal: p05.into(),
            },
        ];

        let saneados = validar_y_sanear_preorganizadas(items_llm, &ventana, hoy);
        assert_eq!(saneados.len(), 2);
        assert!(saneados[0].fuente_literal.contains("200016001000202600352"));
        assert!(saneados[1].fuente_literal.contains("200016001000202400322"));
        assert!(saneados[1].texto_normalizado.starts_with("Dentro del radicado 200016001000202400322"));

        let recuperados = recuperar_audiencias_omitidas_de_ventana(saneados, &ventana, hoy);
        assert_eq!(recuperados.len(), 2);
    }

    #[test]
    fn test_encabezado_fecha_ignora_reprogramacion_y_gestion_correo_tramite() {
        assert!(!es_encabezado_fecha_seccion("SE REPROGRAMO PARA EL 20 ENERO 2027"));
        assert!(!es_encabezado_fecha_seccion("Fija nueva fecha 14 de diciembre de 2026"));
        assert!(es_encabezado_fecha_seccion("Miércoles 18 de Noviembre de 2026"));

        let fila_tramite = "15. PERSONA PRUEBA QUINCE. 1000000001. 200016001000202400059. | 7-10-2026 correo al juzgado. solicitud de reprogramación audiencia acusación 8-10-2026. trámite administrativo por correo. | ";
        assert!(
            es_gestion_contacto_sin_audiencia(fila_tramite),
            "Envío de correo al juzgado solicitando reprogramación sin audiencia no debe recuperarse"
        );
    }

    #[tokio::test]
    async fn test_blindajes_coderabbit_fecha_invalida_horas_sin_min_anclaje_y_respaldo() {
        let ref_bisiesto = NaiveDate::from_ymd_opt(2028, 3, 1).unwrap();
        assert_eq!(
            normalizar_fecha_iso_con_referencia("29 de febrero de 2027", ref_bisiesto),
            "",
            "Fecha con año explícito inválido (29 feb 2027) no debe resolverse como 2028"
        );
        assert_eq!(
            normalizar_fecha_iso_con_referencia("29 de febrero", ref_bisiesto),
            "2028-02-29",
            "29 de febrero sin año sí puede resolverse al año bisiesto de referencia"
        );

        // Año del radicado (NOVIEMBRE 9 2024-00123) no debe confundirse con año de audiencia
        let ref_dic_2026 = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        assert_eq!(
            normalizar_fecha_iso_con_referencia(
                "NOVIEMBRE 9 2024-00123 Juicio oral realizado",
                ref_dic_2026
            ),
            "2026-11-09"
        );
        assert_eq!(
            normalizar_fecha_iso_con_referencia("noviembre 9 del 2024", ref_dic_2026),
            "2024-11-09"
        );

        // Minuto de un dígito "2:5 pm" debe leerse como 14:05 (no 17:00), y "2 pm" como 14:00
        assert_eq!(normalizar_hora_24("Hora: 2:5 pm"), "14:05");
        assert_eq!(normalizar_hora_24("Hora: 2 pm"), "14:00");

        // Audiencia con Estado: NO explícito no se descarta aunque mencione teléfono apagado/WhatsApp
        let audiencia_tel = "Fecha: 18/11/2026 | 09:00 | Radicado: 200016001000202600011 | Audiencia: Juicio oral | Estado: NO | Obs: teléfono apagado y aviso por WhatsApp";
        assert!(
            !es_gestion_contacto_sin_audiencia(audiencia_tel),
            "Fila con Estado: NO explícito debe conservarse aunque mencione teléfono o WhatsApp"
        );

        // Fuente multifecha pasando por validar_y_sanear_preorganizadas preserva día 28 en fecha_orden
        let hoy = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        let fuente_mixta = "PERSONA PRUEBA CINCO 200016001000201900769 | 27-10-2026. Se le llamo al número 3000000001. | Otras actuaciones. juicio 28 octubre 2026. Se suspende para que el fiscal haga las gestiones.";
        let narr_28 = "Dentro del radicado 200016001000201900769 (PERSONA PRUEBA CINCO), con fecha 28 de octubre de 2026, se llevó a cabo la audiencia de juicio oral, la cual fue no realizada.";
        let ventana_mixta = VentanaDocumento {
            texto: fuente_mixta.to_string(),
            contexto_encabezados: None,
        };
        let saneado_mixto = validar_y_sanear_preorganizadas(
            vec![AudienciaPreorganizada {
                fecha_orden: "2026-10-28".into(),
                hora_orden: String::new(),
                texto_normalizado: narr_28.into(),
                fuente_literal: String::new(),
            }],
            &ventana_mixta,
            hoy,
        );
        assert_eq!(saneado_mixto.len(), 1);
        assert_eq!(saneado_mixto[0].fecha_orden, "2026-10-28");

        // Narración no anclable al documento es descartada, pero otra nota documental real sin CUI ni fecha
        // dentro de la misma ventana sí se recupera por el texto original
        let inventado = validar_y_sanear_preorganizadas(
            vec![AudienciaPreorganizada {
                fecha_orden: "2026-11-18".into(),
                hora_orden: "10:00".into(),
                texto_normalizado: "Dentro del radicado 2025-99999 OTRO PROCESADO COMPLETAMENTE AJENO, el 18 de noviembre de 2026, tutela.".into(),
                fuente_literal: String::new(),
            }],
            &ventana_mixta,
            hoy,
        );
        assert!(
            inventado.is_empty(),
            "Una narración no anclable al documento no debe aceptarse en el lote"
        );

        let ventana_parcial = VentanaDocumento {
            texto: "1. Juicio oral de Persona Alfa, realizada.\n2. Imputación contra Sujeto Beta, SI.".to_string(),
            contexto_encabezados: None,
        };
        let resp_llm_parcial = vec![
            AudienciaPreorganizada {
                fecha_orden: String::new(),
                hora_orden: String::new(),
                texto_normalizado: "Dentro de la audiencia de juicio oral de Persona Alfa, la diligencia fue realizada.".into(),
                fuente_literal: "1. Juicio oral de Persona Alfa, realizada.".into(),
            },
            AudienciaPreorganizada {
                fecha_orden: String::new(),
                hora_orden: String::new(),
                texto_normalizado: "Se formalizaron cargos contra el encausado, la diligencia concluyó.".into(),
                fuente_literal: String::new(),
            },
        ];
        let cfg = AppSettings::default();
        let res_parcial = resolver_items_ventana_preorganizacion(
            Ok(resp_llm_parcial),
            &ventana_parcial,
            &cfg,
            hoy,
        )
        .await;
        assert_eq!(res_parcial.len(), 2);
        assert!(res_parcial[1].texto_normalizado.contains("Imputación contra Sujeto Beta"));

        // Preparación sin credenciales conserva notas breves aunque mencionen porcentaje
        let sin_creds = preorganizar_y_segmentar_casos_con_settings(
            "1. Juicio oral de Persona Alfa, realizada.\n2. Imputación contra Sujeto Beta, rebaja 50%, SI.",
            None,
            None,
        )
        .await;
        assert_eq!(sin_creds.len(), 2);

        // Dos audiencias el mismo día y CUI (09:00 vs "10 a. m."): no cruza horas ni duplica la de 10:00
        assert_eq!(normalizar_hora_24("Audiencia 10 a. m. ante J2PCA"), "10:00");
        let ventana_horas = VentanaDocumento {
            texto: "\
18 de noviembre de 2026 | 09:00 | J2PCA | 200016001000202400398 | PROCESADO UNO | Acusación | Realizada
18 de noviembre de 2026 | 10 a. m. | J2PCA | 200016001000202400398 | PROCESADO UNO | Preparatoria | No Realizada"
                .to_string(),
            contexto_encabezados: None,
        };
        let solo_segunda_llm = vec![AudienciaPreorganizada {
            fecha_orden: "2026-11-18".into(),
            hora_orden: "10:00".into(),
            texto_normalizado: "Dentro del radicado 200016001000202400398 PROCESADO UNO, con fecha 18 de noviembre de 2026, a las 10:00, audiencia preparatoria, no realizada.".into(),
            fuente_literal: String::new(),
        }];
        let san_h = validar_y_sanear_preorganizadas(solo_segunda_llm, &ventana_horas, hoy);
        let rec_h = recuperar_audiencias_omitidas_de_ventana(san_h, &ventana_horas, hoy);
        assert_eq!(rec_h.len(), 2);
        assert_eq!(rec_h[0].hora_orden, "09:00");
        assert_eq!(rec_h[1].hora_orden, "10:00");

        // Dos audiencias del mismo CUI y fecha, ambas sin hora (Acusación y Preparatoria):
        // Pasada 1a-bis prioriza anclaje único y genera exactamente 1 caso de cada tipo sin duplicados.
        let ventana_sin_hora = VentanaDocumento {
            texto: "\
18 de noviembre de 2026 | J2PCA | 200016001000202400398 | PROCESADO UNO | Audiencia de acusación | Realizada
18 de noviembre de 2026 | J2PCA | 200016001000202400398 | PROCESADO UNO | Audiencia preparatoria | No Realizada"
                .to_string(),
            contexto_encabezados: None,
        };
        let solo_acusacion = vec![AudienciaPreorganizada {
            fecha_orden: "2026-11-18".into(),
            hora_orden: String::new(),
            texto_normalizado: "Dentro del radicado 200016001000202400398 PROCESADO UNO, con fecha 18 de noviembre de 2026, audiencia de acusación, realizada.".into(),
            fuente_literal: String::new(),
        }];
        let san_sh = validar_y_sanear_preorganizadas(solo_acusacion, &ventana_sin_hora, hoy);
        let rec_sh = recuperar_audiencias_omitidas_de_ventana(san_sh, &ventana_sin_hora, hoy);
        assert_eq!(rec_sh.len(), 2);
        assert!(rec_sh[0].texto_normalizado.contains("acusación"));
        assert!(rec_sh[1].texto_normalizado.contains("preparatoria"));

        // Dos audiencias sin CUI largo con radicados cortos distintos en la misma fecha (Pasada 3)
        let ventana_cortos = VentanaDocumento {
            texto: "\
24 de noviembre de 2026 | Radicado 2024-00111 | PROCESADO ALPHA | Audiencia de juicio oral | No Realizada
24 de noviembre de 2026 | Radicado 2024-00222 | PROCESADO BETA | Audiencia de juicio oral | Realizada"
                .to_string(),
            contexto_encabezados: None,
        };
        let solo_beta = vec![AudienciaPreorganizada {
            fecha_orden: "2026-11-24".into(),
            hora_orden: String::new(),
            texto_normalizado: "Dentro del radicado 2024-00222 PROCESADO BETA, el 24 de noviembre de 2026, audiencia de juicio oral, realizada.".into(),
            fuente_literal: String::new(),
        }];
        let san_c = validar_y_sanear_preorganizadas(solo_beta, &ventana_cortos, hoy);
        let rec_c = recuperar_audiencias_omitidas_de_ventana(san_c, &ventana_cortos, hoy);
        assert_eq!(rec_c.len(), 2);
        assert!(rec_c[0].texto_normalizado.contains("2024-00111"));
        assert!(rec_c[1].texto_normalizado.contains("2024-00222"));

        // Clave de deduplicación distingue extractos distintos aunque coincida la narración
        let k1 = clave_dedup_preorganizada(&AudienciaPreorganizada {
            fecha_orden: "2026-11-24".into(),
            hora_orden: String::new(),
            texto_normalizado: "Audiencia de juicio oral realizada.".into(),
            fuente_literal: "Caso A | Juicio oral | SI".into(),
        });
        let k2 = clave_dedup_preorganizada(&AudienciaPreorganizada {
            fecha_orden: "2026-11-24".into(),
            hora_orden: String::new(),
            texto_normalizado: "Audiencia de juicio oral realizada.".into(),
            fuente_literal: "Caso B | Juicio oral | SI".into(),
        });
        assert_ne!(k1, k2);

        // Respaldo excluye gestiones administrativas aunque contengan CUI largo
        let ventana_wa = VentanaDocumento {
            texto: "PROCESADO WA | 200016001000202400777 | 25-10-2026. Se le envió por WhatsApp el enlace de la audiencia.".to_string(),
            contexto_encabezados: None,
        };
        let resp_ok_vacio = resolver_items_ventana_preorganizacion(Ok(vec![]), &ventana_wa, &cfg, hoy).await;
        let resp_err = resolver_items_ventana_preorganizacion(Err("timeout".into()), &ventana_wa, &cfg, hoy).await;
        assert!(resp_ok_vacio.is_empty());
        assert!(resp_err.is_empty());
    }

    #[test]
    fn test_ficha_multilinea_no_se_divide_en_multiples_casos() {
        let ficha_tres_lineas = "\
Radicado: 200016001000202600011
Acusación contra Persona Ejemplo el 18/11/2026
Realizada sin novedades a las 09:00.";
        let segs_una = segmentar_casos_determinista(ficha_tres_lineas);
        assert_eq!(segs_una.len(), 1, "Ficha multilínea debe mantenerse como 1 caso: {segs_una:?}");

        let dos_fichas = "\
Radicado: 200016001000202600011
Acusación contra Persona Alfa el 18/11/2026
Realizada sin novedades a las 09:00.
Radicado: 200016001000202600012
Preparatoria contra Persona Beta el 19/11/2026
No realizada por solicitud de la Fiscalía.";
        let segs_dos = segmentar_casos_determinista(dos_fichas);
        assert_eq!(segs_dos.len(), 2, "Dos fichas separadas por Radicado deben dar 2 casos: {segs_dos:?}");

        let tres_parrafos = "\
J2PCA, Audiencia de acusación contra Persona A radicado 200016001000202600011 el 18/11/2026 realizada.
JPMSA, Audiencia preparatoria contra Persona B radicado 200016001000202600012 el 19/11/2026 no realizada por fiscalía.
J3PCA, Juicio oral contra Persona C radicado 200016001000202600013 el 20/11/2026 realizada sin novedad.";
        let segs_tres = segmentar_casos_determinista(tres_parrafos);
        assert_eq!(segs_tres.len(), 3, "Tres párrafos independientes deben dar 3 casos: {segs_tres:?}");

        let ficha_etiquetada = "\
Audiencia: Juicio oral ante el Juzgado 1 Penal del Circuito
Juzgado: Juzgado 1 Penal para audiencia de juicio oral
Observaciones: audiencia no realizada porque el juzgado estaba cerrado";
        let segs_etq = segmentar_casos_determinista(ficha_etiquetada);
        assert_eq!(segs_etq.len(), 1, "Ficha con etiquetas debe mantenerse como 1 caso: {segs_etq:?}");

        let ficha_radicado_con_juzgado = "\
Radicado: 200016001000202600011 - Juzgado 1 Penal
Audiencia de acusación contra Persona Alfa el 18/11/2026
Realizada sin novedades a las 09:00.";
        let segs_rad_juz = segmentar_casos_determinista(ficha_radicado_con_juzgado);
        assert_eq!(segs_rad_juz.len(), 1, "Ficha con Radicado + juzgado sin resultado debe dar 1 caso: {segs_rad_juz:?}");

        let ficha_procesado_solo = "\
Procesado: Persona Ejemplo
Audiencia de acusación el 18/11/2026
Realizada sin novedades a las 09:00.";
        let segs_proc = segmentar_casos_determinista(ficha_procesado_solo);
        assert_eq!(segs_proc.len(), 1, "Ficha con cabecera Procesado sin detalle de caso debe dar 1 caso: {segs_proc:?}");

        let encabezado_fecha_compartido = "\
Fecha: 18/11/2026
J2PCA Audiencia de acusación contra Persona A el 18/11/2026 realizada sin novedad.
JPMSA Audiencia preparatoria contra Persona B el 18/11/2026 no realizada por fiscalía.
J3PCA Juicio oral contra Persona C el 18/11/2026 realizada sin novedad.";
        let segs_comp = segmentar_casos_determinista(encabezado_fecha_compartido);
        assert_eq!(segs_comp.len(), 3, "Encabezado compartido Fecha: no debe impedir separar 3 casos: {segs_comp:?}");

        let tres_sin_radicado = "\
Audiencia de acusación contra Persona Alfa el 18/11/2026 realizada sin novedad.
Audiencia preparatoria contra Persona Beta el 19/11/2026 no realizada por fiscalía.
Audiencia de juicio oral contra Persona Gamma el 20/11/2026 realizada sin novedad.";
        let segs_sin_rad = segmentar_casos_determinista(tres_sin_radicado);
        assert_eq!(segs_sin_rad.len(), 3, "Tres audiencias completas sin radicado deben separarse en 3 casos: {segs_sin_rad:?}");

        let repetida_juzgado = "\
Juzgado: J2PCA audiencia de acusación contra Persona Alfa el 18/11/2026 realizada
Juzgado: JPMSA audiencia preparatoria contra Persona Beta el 19/11/2026 no realizada por fiscalía
Juzgado: J3PCA juicio oral contra Persona Gamma el 20/11/2026 realizada";
        let segs_rep_juz = segmentar_casos_determinista(repetida_juzgado);
        assert_eq!(segs_rep_juz.len(), 3, "Tres audiencias completas con prefijo Juzgado: deben dar 3 casos: {segs_rep_juz:?}");

        let repetida_audiencia = "\
Audiencia: Acusación contra Persona Alfa ante Juzgado 1 el 18/11/2026 realizada sin novedad.
Audiencia: Preparatoria contra Persona Beta ante Juzgado 2 el 19/11/2026 no realizada por fiscalía.
Audiencia: Juicio oral contra Persona Gamma ante Juzgado 3 el 20/11/2026 realizada sin novedad.";
        let segs_rep_aud = segmentar_casos_determinista(repetida_audiencia);
        assert_eq!(segs_rep_aud.len(), 3, "Tres audiencias completas con prefijo Audiencia: deben dar 3 casos: {segs_rep_aud:?}");

        let con_continuaciones = "\
Audiencia de acusación contra Persona Alfa el 18/11/2026 realizada
Se reprograma para el 20/12/2026.
Audiencia preparatoria contra Persona Beta el 19/11/2026 realizada
Se reprograma para el 21/12/2026.
Audiencia de juicio oral contra Persona Gamma el 20/11/2026 realizada
Se reprograma para el 22/12/2026.";
        let segs_cont = segmentar_casos_determinista(con_continuaciones);
        assert_eq!(segs_cont.len(), 3, "Tres audiencias con continuaciones deben dar 3 casos: {segs_cont:?}");
        assert!(segs_cont[0].contains("Se reprograma para el 20/12/2026."));
        assert!(segs_cont[1].contains("Se reprograma para el 21/12/2026."));
        assert!(segs_cont[2].contains("Se reprograma para el 22/12/2026."));

        let procesado_con_juzgado = "\
Procesado: Persona Ejemplo - Juzgado 1 Penal
Audiencia de acusación contra Persona Ejemplo el 18/11/2026 realizada
Audiencia preparatoria contra Persona Ejemplo el 19/11/2026 realizada
Audiencia de juicio oral contra Persona Ejemplo el 20/11/2026 realizada";
        let segs_pj = segmentar_casos_determinista(procesado_con_juzgado);
        assert_eq!(segs_pj.len(), 1, "Cabecera Procesado + Juzgado no debe descartarse ni perderse: {segs_pj:?}");
        assert!(segs_pj[0].contains("Procesado: Persona Ejemplo"));

        let con_resumen = "\
Acusación contra Persona Alfa el 18 de noviembre de 2026 realizada
Preparatoria contra Persona Beta el 19 de noviembre de 2026 realizada
Legalización contra Persona Gamma el 20 de noviembre de 2026 realizada
Total de audiencias: 3";
        let segs_res = segmentar_casos_determinista(con_resumen);
        assert_eq!(segs_res.len(), 3, "El resumen no debe fusionarse ni descartar la última audiencia: {segs_res:?}");
        assert!(segs_res.iter().all(|s| !s.to_lowercase().contains("total de audiencias")));

        let con_fecha_reprogramada = "\
Audiencia de acusación contra Persona Alfa el 18/11/2026 realizada
Fecha: 20/12/2026 reprogramada
Audiencia preparatoria contra Persona Beta el 19/11/2026 realizada
Audiencia de juicio oral contra Persona Gamma el 20/11/2026 realizada";
        let segs_fr = segmentar_casos_determinista(con_fecha_reprogramada);
        assert_eq!(segs_fr.len(), 3, "{segs_fr:?}");
        assert!(segs_fr[0].contains("Fecha: 20/12/2026 reprogramada"));

        let con_obs_porcentaje = "\
Audiencia de acusación contra Persona Alfa el 18/11/2026 realizada
Se acordó el porcentaje de rebaja de pena solicitado por la defensa.
Audiencia preparatoria contra Persona Beta el 19/11/2026 realizada
Audiencia de juicio oral contra Persona Gamma el 20/11/2026 realizada";
        let segs_pct = segmentar_casos_determinista(con_obs_porcentaje);
        assert_eq!(segs_pct.len(), 3, "Observación con 'porcentaje' no debe perderse: {segs_pct:?}");
        assert!(segs_pct[0].contains("porcentaje de rebaja"));

        let con_total_juzgado = "\
Acusación contra Persona Alfa el 18 de noviembre de 2026 realizada
Preparatoria contra Persona Beta el 19 de noviembre de 2026 realizada
Legalización contra Persona Gamma el 20 de noviembre de 2026 realizada
Total de audiencias del Juzgado 2: 3";
        let segs_tot_juz = segmentar_casos_determinista(con_total_juzgado);
        assert_eq!(segs_tot_juz.len(), 3, "Total con mención de juzgado debe excluirse sin dañar casos: {segs_tot_juz:?}");
        assert!(segs_tot_juz.iter().all(|s| !s.to_lowercase().contains("total de audiencias")));

        let con_prefijo_contexto = "\
Defensor asignado: Ana Pérez, 2026
Audiencia de acusación contra Persona Alfa el 18/11/2026 realizada
Audiencia preparatoria contra Persona Beta el 19/11/2026 realizada
Audiencia de juicio oral contra Persona Gamma el 20/11/2026 realizada";
        let segs_ctx = segmentar_casos_determinista(con_prefijo_contexto);
        assert_eq!(segs_ctx.len(), 3, "Debe conservar contexto previo en el primer caso: {segs_ctx:?}");
        assert!(segs_ctx[0].contains("Defensor asignado: Ana Pérez, 2026"));

        let con_prefijo_audiencia = "\
Audiencia de juicio oral pendiente de fijar fecha
Audiencia de acusación contra Persona Alfa el 18/11/2026 realizada
Audiencia preparatoria contra Persona Beta el 19/11/2026 realizada
Legalización contra Persona Gamma el 20/11/2026 realizada";
        let segs_pa = segmentar_casos_determinista(con_prefijo_audiencia);
        assert_eq!(segs_pa.len(), 4, "Audiencia previa pendiente de fijar fecha no debe perderse: {segs_pa:?}");
        assert!(segs_pa[0].contains("pendiente de fijar fecha"));

        assert!(!es_fila_resumen_sin_audiencia(
            "Se acordó el porcentaje de rebaja de pena solicitado por la defensa."
        ));
        assert!(!es_fila_resumen_sin_audiencia(
            "Acusación contra Persona Alfa el 18 de noviembre de 2026 realizada\nSe acordó el porcentaje de rebaja de pena solicitado por la defensa."
        ));
        assert!(!es_fila_resumen_sin_audiencia(
            "Juicio oral | Persona Alfa | 18/11/2026 | Realizada | Se acordó porcentaje de rebaja del 30%"
        ));
        assert!(!es_fila_resumen_sin_audiencia(
            "J2PCA | Audiencia de juicio oral | No realizada | Se discutió el porcentaje de rebaja: 50%"
        ));
        assert!(!es_fila_resumen_sin_audiencia(
            "No realizadas por causa del juez: audiencia preparatoria reprogramada"
        ));
        assert!(!es_fila_resumen_sin_audiencia(
            "Porcentaje de cumplimiento del preacuerdo aprobado en audiencia: 50%"
        ));
        assert!(es_fila_resumen_sin_audiencia("Porcentaje (%): 42.1%"));
        assert!(es_fila_resumen_sin_audiencia("Porcentaje de audiencias: 80%"));
        assert!(es_fila_resumen_sin_audiencia("Porcentaje de audiencias realizadas | 75%"));
        assert!(es_fila_resumen_sin_audiencia("Audiencias realizadas cumplidas | 12 | 80%"));
        assert!(es_fila_resumen_sin_audiencia("Total de audiencias de juicio oral: 3"));
        assert!(es_fila_resumen_sin_audiencia("Total de audiencias del Juzgado 2: 3"));

        let con_denunciante = "\
Denunciante: Juan Pérez, 2026
Audiencia de acusación contra Persona Alfa el 18/11/2026 realizada
Audiencia preparatoria contra Persona Beta el 19/11/2026 realizada
Audiencia de juicio oral contra Persona Gamma el 20/11/2026 realizada";
        let segs_den = segmentar_casos_determinista(con_denunciante);
        assert_eq!(segs_den.len(), 3, "Denunciante no debe activar 'nunc' como caso separado: {segs_den:?}");
        assert!(segs_den[0].contains("Denunciante: Juan Pérez, 2026"));
    }

    #[test]
    fn test_desambiguacion_mismo_cui_y_fecha_sin_hora_conserva_segunda_fila() {
        let hoy = NaiveDate::from_ymd_opt(2026, 11, 25).unwrap();
        let ventana = VentanaDocumento {
            texto: "\
24 de noviembre de 2026 | Radicado 200016001000202400555 | PROCESADO TEST | Audiencia de acusación | Realizada
24 de noviembre de 2026 | Radicado 200016001000202400555 | PROCESADO TEST | Audiencia preparatoria | Realizada"
                .to_string(),
            contexto_encabezados: None,
        };

        // Caso A: el LLM devuelve solo la segunda fila con cita literal exacta
        let solo_segunda_con_cita = vec![AudienciaPreorganizada {
            fecha_orden: "2026-11-24".into(),
            hora_orden: String::new(),
            texto_normalizado: "Dentro del radicado 200016001000202400555 PROCESADO TEST, el 24 de noviembre de 2026, audiencia preparatoria, realizada.".into(),
            fuente_literal: "24 de noviembre de 2026 | Radicado 200016001000202400555 | PROCESADO TEST | Audiencia preparatoria | Realizada".into(),
        }];
        let san_a = validar_y_sanear_preorganizadas(solo_segunda_con_cita, &ventana, hoy);
        let rec_a = recuperar_audiencias_omitidas_de_ventana(san_a, &ventana, hoy);
        assert_eq!(rec_a.len(), 2, "Debe recuperar ambas sin duplicar preparatoria: {rec_a:?}");
        assert!(rec_a[0].texto_normalizado.contains("acusación"));
        assert!(rec_a[0].fuente_literal.contains("acusación"));
        assert!(rec_a[1].texto_normalizado.contains("preparatoria"));
        assert!(rec_a[1].fuente_literal.contains("preparatoria"));

        // Caso B: el LLM devuelve solo la segunda fila sin cita literal (desempate por contenido)
        let solo_segunda_sin_cita = vec![AudienciaPreorganizada {
            fecha_orden: "2026-11-24".into(),
            hora_orden: String::new(),
            texto_normalizado: "Dentro del radicado 200016001000202400555 PROCESADO TEST, el 24 de noviembre de 2026, audiencia preparatoria, realizada.".into(),
            fuente_literal: String::new(),
        }];
        let san_b = validar_y_sanear_preorganizadas(solo_segunda_sin_cita, &ventana, hoy);
        let rec_b = recuperar_audiencias_omitidas_de_ventana(san_b, &ventana, hoy);
        assert_eq!(rec_b.len(), 2);
        assert!(rec_b[0].texto_normalizado.contains("acusación"));
        assert!(rec_b[1].texto_normalizado.contains("preparatoria"));
        assert!(rec_b[1].fuente_literal.contains("preparatoria"));
    }

    #[tokio::test]
    async fn test_conservacion_observacion_porcentaje_y_prefijo_sin_credenciales() {
        let texto_porcentaje = "\
Acusación contra Persona Alfa el 18 de noviembre de 2026 realizada
Se acordó el porcentaje de rebaja de pena solicitado por la defensa.
Preparatoria contra Persona Beta el 19 de noviembre de 2026 realizada
Legalización contra Persona Gamma el 20 de noviembre de 2026 realizada";
        let casos = preorganizar_y_segmentar_casos_con_settings(texto_porcentaje, None, None).await;
        assert_eq!(casos.len(), 3, "No debe descartarse la primera audiencia por mencionar porcentaje: {casos:?}");
        assert!(casos[0].texto_normalizado.contains("porcentaje de rebaja"));

        let texto_prefijo = "\
Audiencia de juicio oral pendiente de fijar fecha
Se solicita confirmar disponibilidad para el 25/11/2026.
Audiencia de acusación contra Persona Alfa el 18/11/2026 realizada
Audiencia preparatoria contra Persona Beta el 19/11/2026 realizada
Legalización contra Persona Gamma el 20/11/2026 realizada";
        let casos_pref = preorganizar_y_segmentar_casos_con_settings(texto_prefijo, None, None).await;
        assert_eq!(casos_pref.len(), 4, "La audiencia previa pendiente debe conservarse: {casos_pref:?}");
        assert!(casos_pref[0].texto_normalizado.contains("pendiente de fijar fecha"));
        assert!(casos_pref[0].texto_normalizado.contains("25/11/2026"));
        assert!(!casos_pref[1].texto_normalizado.contains("25/11/2026"));

        let texto_prefijo_juzgado = "\
Audiencia de juicio oral pendiente de fijar fecha
El juzgado comunicará la fecha por correo electrónico.
Audiencia de acusación contra Persona Alfa el 18/11/2026 realizada
Audiencia preparatoria contra Persona Beta el 19/11/2026 realizada
Legalización contra Persona Gamma el 20/11/2026 realizada";
        let casos_pref_juz = preorganizar_y_segmentar_casos_con_settings(texto_prefijo_juzgado, None, None).await;
        assert_eq!(casos_pref_juz.len(), 4, "La continuación de juzgado debe unirse al caso previo: {casos_pref_juz:?}");
        assert!(casos_pref_juz[0].texto_normalizado.contains("El juzgado comunicará la fecha"));

        let texto_informe_fecha = "\
Informe elaborado el 25/11/2026
Audiencia de acusación contra Persona Alfa el 18/11/2026 realizada
Audiencia preparatoria contra Persona Beta el 19/11/2026 realizada
Audiencia de juicio oral contra Persona Gamma el 20/11/2026 realizada";
        let casos_inf = preorganizar_y_segmentar_casos_con_settings(texto_informe_fecha, None, None).await;
        assert_eq!(casos_inf.len(), 3, "{casos_inf:?}");
        assert_eq!(casos_inf[0].fecha_orden, "2026-11-18", "El contexto no debe pisar la fecha real de la audiencia");
        assert!(casos_inf[0].texto_normalizado.contains("Informe elaborado el 25/11/2026"));

        let texto_informe_sin_anio = "\
Informe elaborado el 25/11/2026
Audiencia de acusación contra Persona Alfa el 18 de noviembre realizada
Audiencia preparatoria contra Persona Beta el 19 de noviembre realizada
Audiencia de juicio oral contra Persona Gamma el 20 de noviembre realizada";
        let casos_sin_anio = preorganizar_y_segmentar_casos_con_settings(texto_informe_sin_anio, None, None).await;
        assert_eq!(casos_sin_anio.len(), 3, "{casos_sin_anio:?}");
        assert!(casos_sin_anio[0].fecha_orden.ends_with("-11-18"), "El contexto no debe reemplazar la fecha sin año: {casos_sin_anio:?}");
        assert_ne!(casos_sin_anio[0].fecha_orden, "2026-11-25");
        assert!(casos_sin_anio[0].texto_normalizado.contains("Informe elaborado el 25/11/2026"));
    }

    #[test]
    fn test_filtro_positivo_informe_sin_audiencia_y_conservacion() {
        let base_tmp = std::env::temp_dir().join(format!(
            "lokus_test_masivo_no_aud_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::create_dir_all(&base_tmp);
        let ruta_lote = base_tmp.join("lote.json");
        let ruta_mem = base_tmp.join("ia_aprendizaje.json");
        let hoy = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();

        let doc_ventana = "\
RELACIÓN CRONOLÓGICA COMPLETA DE AUDIENCIAS JUDICIALES
Seguimiento Detallado de Actuaciones Penales: 18 de Noviembre a 9 de Diciembre de 2026
1. Resumen Ejecutivo de Gestión y Control Procesal
El presente informe consolida la totalidad de las diligencias judiciales agendadas y atendidas por la Defensoría Técnica Pública durante el periodo comprendido entre el 18 de noviembre y el 9 de diciembre de 2026. A continuación se presentan las métricas globales obtenidas a partir del seguimiento de la agenda judicial documental:

2. Relación Detallada de Audiencias en Orden Cronológico Estricto
Cada registro especifica la hora de citación, el juzgado de conocimiento, el número de radicación, el nombre del procesado, el delito imputado, el tipo de audiencia programada, el resultado del evento procesal (con indicación explícita de la causa de no realización cuando aplica) y la nueva fecha de reprogramación dispuesta por el despacho judicial:

18 de noviembre de 2026, ante el Juzgado 2 Penal Municipal de Valledupar, procesado Persona Demo Uno, se llevó a cabo audiencia de acusación, realizada sin novedad.

Fecha: Miércoles 9 de Diciembre de 2026 | 1. Prevalencia de Obstáculos Técnicos e Institucionales: Más del 70% de las audiencias programadas no se llevaron a cabo por fallas técnicas en la conectividad institucional.";

        let ventana = VentanaDocumento {
            texto: doc_ventana.to_string(),
            contexto_encabezados: None,
        };
        // Simula que el LLM ya extrajo la única audiencia real y omitió intros/conclusión
        let items_llm = vec![AudienciaPreorganizada {
            fecha_orden: "2026-11-18".into(),
            hora_orden: String::new(),
            texto_normalizado: "18 de noviembre de 2026, ante el Juzgado 2 Penal Municipal de Valledupar, procesado Persona Demo Uno, se llevó a cabo audiencia de acusación, realizada sin novedad.".into(),
            fuente_literal: String::new(),
        }];

        let recuperados = recuperar_audiencias_omitidas_de_ventana(items_llm, &ventana, hoy);
        assert_eq!(
            recuperados.len(),
            1,
            "Los encabezados/resúmenes/conclusiones no deben reinyectarse: {recuperados:?}"
        );

        // Invariante de conservación: audiencia real SIN CUI con porcentaje en observaciones sí se recupera
        let doc_conservacion = "\
18 de noviembre de 2026, Juzgado 1 Penal del Circuito, procesado Persona Demo Alfa, audiencia preparatoria realizada.
19 de noviembre de 2026, Juzgado 2 Penal Municipal, procesado Persona Demo Beta, audiencia de verificación de allanamiento fracasó, con porcentaje de rebaja del 50% en debate.";
        let win_cons = VentanaDocumento {
            texto: doc_conservacion.to_string(),
            contexto_encabezados: None,
        };
        let parcial_cons = vec![AudienciaPreorganizada {
            fecha_orden: "2026-11-18".into(),
            hora_orden: String::new(),
            texto_normalizado: "18 de noviembre de 2026, Juzgado 1 Penal del Circuito, procesado Persona Demo Alfa, audiencia preparatoria realizada.".into(),
            fuente_literal: String::new(),
        }];
        let res_cons = recuperar_audiencias_omitidas_de_ventana(parcial_cons, &win_cons, hoy);
        assert_eq!(
            res_cons.len(),
            2,
            "La audiencia real sin CUI debe conservarse aunque mencione porcentaje: {res_cons:?}"
        );

        // Flujo de usuario: descartar_no_audiencia_caso_masivo_en aísla métricas y entrena omisión
        let lote = LoteMasivo {
            id: "lote-noaud".into(),
            creado: "2026-12-10T10:00:00Z".into(),
            archivo_destino: "planilla.xlsx".into(),
            defensor: "Dra. Elena Vargas".into(),
            fuente_nombre: "doc.docx".into(),
            total_casos: 1,
            procesados: 1,
            ediciones_desde_ultima_reevaluacion: 0,
            casos: vec![CasoMasivo {
                id: "c-intro".into(),
                indice: 0,
                texto_original: "Capítulo metodológico de cobertura anual de la defensoría sin diligencias.".into(),
                fuente_documento: None,
                fecha_orden: None,
                estado: "falta_info".into(),
                ..Default::default()
            }],
        };
        guardar_lote_en(&ruta_lote, &lote).unwrap();

        let lote_post = descartar_no_audiencia_caso_masivo_en(
            &ruta_lote,
            &ruta_mem,
            "c-intro",
            None,
        )
        .unwrap();
        assert_eq!(lote_post.casos[0].estado, "descartado_no_audiencia");

        let mem = crate::aprendizaje::cargar_memoria_en(&ruta_mem);
        assert_eq!(mem.aciertos, 0);
        assert!(mem.perfil_completitud_defensor.is_empty());

        let ejemplos = crate::aprendizaje::cargar_ejemplos_no_audiencia_en(
            &ruta_mem,
            Some("Dra. Elena Vargas"),
        );
        let win_aprendido = VentanaDocumento {
            texto: "\
Capítulo metodológico de cobertura anual de la defensoría sin diligencias judiciales.

20 de noviembre de 2026, Juzgado 1 Penal Municipal, procesado Persona Demo Gamma, juicio oral realizada.".into(),
            contexto_encabezados: None,
        };
        let items_base = vec![AudienciaPreorganizada {
            fecha_orden: "2026-11-20".into(),
            hora_orden: String::new(),
            texto_normalizado: "20 de noviembre de 2026, Juzgado 1 Penal Municipal, procesado Persona Demo Gamma, juicio oral realizada.".into(),
            fuente_literal: String::new(),
        }];
        let res_aprendido = recuperar_audiencias_omitidas_de_ventana_con_ejemplos(
            items_base,
            &win_aprendido,
            hoy,
            &ejemplos,
        );
        assert_eq!(
            res_aprendido.len(),
            1,
            "El bloque aprendido como no-audiencia no debe reinyectarse: {res_aprendido:?}"
        );

        // Casos reportados en revisión:
        // 1) Coincidencia aprendida NO oculta audiencias reales con juzgado o resultado aunque compartan términos
        let ruta_mem_2 = base_tmp.join("ia_aprendizaje_2.json");
        crate::aprendizaje::registrar_descarte_no_audiencia_en(
            &ruta_mem_2,
            "Metodologia aplicada seguimiento institucional revision integral expedientes penales trimestre.",
            Some("Dra. Elena Vargas"),
            None,
        )
        .unwrap();
        let ejs_met = crate::aprendizaje::cargar_ejemplos_no_audiencia_en(
            &ruta_mem_2,
            Some("Dra. Elena Vargas"),
        );
        let win_mix_aprendido = VentanaDocumento {
            texto: "\
Metodologia aplicada seguimiento institucional revision integral expedientes penales trimestre.

Metodologia aplicada seguimiento institucional revision integral expedientes penales trimestre. Audiencia de juicio oral realizada en Juzgado Primero Penal.

21 de noviembre de 2026, ante el Juzgado 1 Penal Municipal, procesado Persona Demo Delta, audiencia preparatoria realizada.".into(),
            contexto_encabezados: None,
        };
        let items_base_2 = vec![AudienciaPreorganizada {
            fecha_orden: "2026-11-21".into(),
            hora_orden: String::new(),
            texto_normalizado: "21 de noviembre de 2026, ante el Juzgado 1 Penal Municipal, procesado Persona Demo Delta, audiencia preparatoria realizada.".into(),
            fuente_literal: String::new(),
        }];
        let res_mix = recuperar_audiencias_omitidas_de_ventana_con_ejemplos(
            items_base_2,
            &win_mix_aprendido,
            hoy,
            &ejs_met,
        );
        assert_eq!(
            res_mix.len(),
            2,
            "Solo debe omitirse el bloque metodológico puro, conservando la audiencia con juzgado y resultado: {res_mix:?}"
        );

        // 2) Introducción pegada sin línea en blanco a audiencia real sin CUI debe conservarse
        let pegado_intro = "El presente informe consolida las diligencias del periodo.\n18 de noviembre de 2026, procesado Persona Demo, audiencia de juicio oral realizada.";
        assert!(
            !es_texto_narrativo_informe_sin_audiencia(pegado_intro),
            "No debe descartar una audiencia pegada a frase introductoria"
        );

        // 3) Procesado: + recomendaciones finales debe conservarse siempre (incluso en detector directo)
        let proc_rec = "Procesado: Persona Demo. Audiencia de juicio oral pendiente de fijar fecha. Observaciones: recomendaciones finales de la defensa.";
        assert!(
            !es_texto_narrativo_informe_sin_audiencia(proc_rec),
            "Debe detectar 'Procesado:' antes de quitar puntuación y conservar la audiencia"
        );

        // 4) Prefijo Fecha: seguido de audiencia real antes de '|' debe conservarse íntegro
        let fecha_con_aud_y_pipe = "Fecha: 18/11/2026 Audiencia de juicio oral realizada | Observaciones: recomendaciones finales de la defensa.";
        assert!(
            !es_texto_narrativo_informe_sin_audiencia(fecha_con_aud_y_pipe),
            "No debe recortar la audiencia real situada antes del primer '|'"
        );
        let _ = fs::remove_dir_all(&base_tmp);
    }

    #[test]
    fn test_segmentacion_telegrafica_antiduplicados_y_filtros_positivos() {
        let hoy = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        let doc_sintetico = "\
DICIEMBRE 1.- PTORIA ALFA EJEMPLO UNO.- ACCESO.- 5 CTO.- F 13.- JUEZ DE PERMISO, SERA REPROGRAMADA

LECTURA FALLO 2 INSTANCIA BETA EJEMPLO DOS SALA PENAL T SUPERIOR.- 2019-00362.- HURTO.- SE HABIA PROFERIDO ABSOLUCION POR PARTE DEL 4 CTO EZADO EL 10 OCTUBRE.- POR APELACION DE FLIA, CONFIRMO ABSOLUCION

DICIEMBRE 3.- INICIA JUICIO GAMMA EJEMPLO TRES.- PORTE.- FRACASA POR DEFENSOR CONTRACTUAL.- 2019-
00206.- 2 CTO.- F 26.- SE FIJO PARA ABRIL 6

BARRA ACADEMICA

DICIEMBRE 10.- CONTINUACION JUICIO DELTA EJEMPLO CUATRO.- CONCIERTO.- 3 CTO EZADO.- 2025 - 00005.- NO SE CONECTO DEFENSOR DE CONFIANZA.- SE FIJO PARA 18 ENERO 2027. Los turnu URI no van. NOVIEMBRE 10.- LECTURA FALLO EPSILON EJEMPLO CINCO.- 3 CTO.- 2019-02164.- SENTENCIA CONDENATORIA

NOVIEMBRE 15.-   TURNO URI

REPORTARON DOS CAPTURAS.- UNA POR HURTO Y OTRA POR LESIONES.- EL PRIMERO UNO EJEMPLO Y EL SEGUNDO DOS EJEMPLO

NOV IEMBRE 25.- ACUSACION ZETA EJEMPLO SEIS.- RECEPTACION F 6.- 3 CTO.- FRACSA POR ESTAR EL FISCAL DE PERMISO";

        let ventanas = dividir_documento_en_ventanas_contextuales(doc_sintetico, 5000);
        assert_eq!(ventanas.len(), 1);
        let segs = segmentar_ventana_determinista_con_fechas(&ventanas[0]);
        assert_eq!(
            segs.len(),
            6,
            "Debe extraer exactamente 6 audiencias reales (sin BARRA ACADEMICA, TURNO URI ni nota): {segs:#?}"
        );
        assert!(segs[0].contains("ALFA EJEMPLO UNO"));
        assert!(segs[1].contains("BETA EJEMPLO DOS"));
        assert!(segs[2].contains("GAMMA EJEMPLO TRES"));
        assert!(segs[3].contains("DELTA EJEMPLO CUATRO"));
        assert!(segs[4].contains("EPSILON EJEMPLO CINCO"));
        assert!(segs[5].contains("ZETA EJEMPLO SEIS"));
        assert!(segs.iter().all(|s| !s.to_uppercase().contains("BARRA ACADEMICA")));
        assert!(segs.iter().all(|s| !s.to_uppercase().contains("TURNO URI")));

        // Simular que el LLM heredó correctamente la fecha DICIEMBRE 1 (2026-12-01) en BETA,
        // mientras el cuerpo menciona "EL 10 OCTUBRE" -> Pasada 4 debe emparejar 1-a-1 SIN duplicar!
        let items_llm = vec![
            AudienciaPreorganizada {
                fecha_orden: "2026-12-01".into(),
                hora_orden: String::new(),
                texto_normalizado: "Dentro del proceso seguido contra ALFA EJEMPLO UNO, con fecha 1 de diciembre de 2026, ante el 5 CTO, audiencia preparatoria no realizada.".into(),
                fuente_literal: "DICIEMBRE 1.- PTORIA ALFA EJEMPLO UNO.- ACCESO.- 5 CTO.- F 13.- JUEZ DE PERMISO, SERA REPROGRAMADA".into(),
            },
            AudienciaPreorganizada {
                fecha_orden: "2026-12-01".into(),
                hora_orden: String::new(),
                texto_normalizado: "Dentro del radicado 2019-00362 BETA EJEMPLO DOS, con fecha 1 de diciembre de 2026, ante SALA PENAL T SUPERIOR, lectura de fallo de segunda instancia realizada.".into(),
                fuente_literal: "DICIEMBRE 1.- LECTURA FALLO 2 INSTANCIA BETA EJEMPLO DOS SALA PENAL T SUPERIOR.- 2019-00362.- HURTO.- SE HABIA PROFERIDO ABSOLUCION POR PARTE DEL 4 CTO EZADO EL 10 OCTUBRE.- POR APELACION DE FLIA, CONFIRMO ABSOLUCION".into(),
            },
            AudienciaPreorganizada {
                fecha_orden: "2026-12-03".into(),
                hora_orden: String::new(),
                texto_normalizado: "Dentro del radicado 2019-00206 GAMMA EJEMPLO TRES, con fecha 3 de diciembre de 2026, ante el 2 CTO, inicio de juicio oral no realizada.".into(),
                fuente_literal: "DICIEMBRE 3.- INICIA JUICIO GAMMA EJEMPLO TRES.- PORTE.- FRACASA POR DEFENSOR CONTRACTUAL.- 2019-00206.- 2 CTO.- F 26.- SE FIJO PARA ABRIL 6".into(),
            },
            AudienciaPreorganizada {
                fecha_orden: "2026-12-10".into(),
                hora_orden: String::new(),
                texto_normalizado: "Dentro del radicado 2025 - 00005 DELTA EJEMPLO CUATRO, con fecha 10 de diciembre de 2026, ante el 3 CTO EZADO, continuación de juicio no realizada.".into(),
                fuente_literal: "DICIEMBRE 10.- CONTINUACION JUICIO DELTA EJEMPLO CUATRO.- CONCIERTO.- 3 CTO EZADO.- 2025 - 00005.- NO SE CONECTO DEFENSOR DE CONFIANZA.- SE FIJO PARA 18 ENERO 2027.".into(),
            },
            AudienciaPreorganizada {
                fecha_orden: "2026-11-10".into(),
                hora_orden: String::new(),
                texto_normalizado: "Dentro del radicado 2019-02164 EPSILON EJEMPLO CINCO, con fecha 10 de noviembre de 2026, ante el 3 CTO, lectura de fallo realizada.".into(),
                fuente_literal: "NOVIEMBRE 10.- LECTURA FALLO EPSILON EJEMPLO CINCO.- 3 CTO.- 2019-02164.- SENTENCIA CONDENATORIA".into(),
            },
            AudienciaPreorganizada {
                fecha_orden: "2026-11-25".into(),
                hora_orden: String::new(),
                texto_normalizado: "Dentro del proceso seguido contra ZETA EJEMPLO SEIS, con fecha 25 de noviembre de 2026, ante el 3 CTO, acusación no realizada.".into(),
                fuente_literal: "NOV IEMBRE 25.- ACUSACION ZETA EJEMPLO SEIS.- RECEPTACION F 6.- 3 CTO.- FRACSA POR ESTAR EL FISCAL DE PERMISO".into(),
            },
        ];

        let saneados = validar_y_sanear_preorganizadas(items_llm, &ventanas[0], hoy);
        let final_rec = recuperar_audiencias_omitidas_de_ventana(saneados, &ventanas[0], hoy);
        assert_eq!(
            final_rec.len(),
            6,
            "No debe duplicar ni reinyectar ruido en el documento telegráfico: {final_rec:#?}"
        );

        // Conservación: sin la nota explícita "Los turnos URI no van", una diligencia ATENDI bajo TURNO URI SÍ se conserva
        let doc_con_uri_activo = "\
NOVIEMBRE 28.- TURNO URI

ATENDI.- USUARIO SINTETICO UNO.- DELITO.- F 33.- 102 AMBULANTE DE C DE G.- 2000160010862026-00994.- LEGALIZACION DE CAPTURA, IMPUTACION E IMPOSICION DE M DE ASEGURAMIENTO";
        let v_uri = dividir_documento_en_ventanas_contextuales(doc_con_uri_activo, 5000);
        let segs_uri = segmentar_ventana_determinista_con_fechas(&v_uri[0]);
        assert_eq!(
            segs_uri.len(),
            1,
            "Sin orden de exclusión, la audiencia ATENDI bajo TURNO URI debe conservarse: {segs_uri:?}"
        );
        assert!(segs_uri[0].contains("LEGALIZACION DE CAPTURA"));

        // Filas vacías de listado y notas administrativas sin audiencia se filtran positivamente
        assert!(es_fila_listado_sin_actuacion("106. NOMBRE EJEMPLO DOS. 1234567890. 200016001074202601264."));
        assert!(es_fila_listado_sin_actuacion("106. NOMBRE EJEMPLO DOS. 1234567890. 200016001074202601264. | |"));
        assert!(es_fila_listado_sin_actuacion("4-11-2026. Revisada la plataforma del INPEC de PPL y esta persona esta en libertad."));
        assert!(es_encabezado_agregado_estricto("3. Conclusiones y Diagnóstico Operativo"));
        assert!(es_texto_narrativo_informe_sin_audiencia("2. Oportuna Representación de la Defensoría Pública: En todos los eventos procesales se dejó constancia."));
        assert!(!es_fila_listado_sin_actuacion("106. NOMBRE EJEMPLO DOS. 200016001074202601264. | Audiencia preparatoria realizada."));
        assert!(!es_fila_resumen_sin_audiencia("Porcentaje de rebaja aprobado en audiencia preparatoria."));

        // Ventanas en formato DD-MM-YYYY no deben cortar entre cabecera de audiencia y párrafos de observación
        let mut doc_fechas = String::new();
        for i in 1..=8 {
            doc_fechas.push_str(&format!(
                "{:02} -11-2026 Hora 09:00 A.M. Audiencia Preparatoria. Rad. 20001-60-01086-2026-{:05}-00. Juzgado 01 Penal.\n\n\
                 En la fecha y hora estipulada el Juzgado y la Audiencia presentaron {} detalles extensos.\n\n",
                i,
                i,
                "contexto documental adicional ".repeat(25)
            ));
        }
        let v_fechas = dividir_documento_en_ventanas_contextuales(&doc_fechas, 1400);
        assert!(v_fechas.len() >= 2);
        for v in &v_fechas {
            let primera = v.texto.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
            assert!(
                !primera.starts_with("En la fecha y hora"),
                "Ventana no debe arrancar en párrafo de observación huérfano: {primera}"
            );
        }

        // Ventana 2 tras NOVIEMBRE 15.- TURNO URI seguido de NOVIEMBRE 19.- debe heredar NOVIEMBRE 19
        // y excluir tanto TURNO URI como ATENDI bajo TURNO URI cuando existe "Los turnu URI no van."
        let mut doc_ventanas_uri = String::from(
            "NOVIEMBRE 15.- TURNO URI\n\nREPORTARON DOS CAPTURAS.- EJEMPLO.\n\nLos turnu URI no van.\n\n",
        );
        for i in 1..=6 {
            doc_ventanas_uri.push_str(&format!(
                "NOVIEMBRE 19.- CONTINUA JUICIO EJEMPLO {} .- DELITO.- 2024-{:05}.- 3 CTO.- {}\n\n",
                i,
                i,
                "SE REPROGRAMA POR AUTO DEL DESPACHO ".repeat(7)
            ));
        }
        doc_ventanas_uri.push_str(
            "NOVIEMBRE 28.- TURNO URI\n\nATENDI.- EJEMPLO FINAL URI.- 2000160010862026-00999.- LEGALIZACION DE CAPTURA.",
        );
        let v_uri_multi = dividir_documento_en_ventanas_contextuales(&doc_ventanas_uri, 1200);
        assert!(v_uri_multi.len() >= 2, "Debe dividirse en al menos 2 ventanas");
        let ctx_v2 = v_uri_multi[1].contexto_encabezados.as_deref().unwrap_or("");
        assert!(
            ctx_v2.contains("NOVIEMBRE 19"),
            "Ventana 2 debe heredar NOVIEMBRE 19 y no TURNO URI previo: ctx={ctx_v2:?} | len={} | v0_end={:?} | v1_start={:?}",
            v_uri_multi.len(),
            v_uri_multi[0].texto.chars().rev().take(60).collect::<String>().chars().rev().collect::<String>(),
            v_uri_multi[1].texto.chars().take(60).collect::<String>()
        );
        assert!(
            !ctx_v2.contains("TURNO URI"),
            "Ventana 2 no debe arrastrar TURNO URI como fecha vigente: {ctx_v2}"
        );
        let mut todos_segs_uri = Vec::new();
        for v in &v_uri_multi {
            todos_segs_uri.extend(segmentar_ventana_determinista_con_fechas(v));
        }
        assert!(
            todos_segs_uri
                .iter()
                .all(|s| !s.contains("EJEMPLO FINAL URI") && !s.contains("REPORTARON DOS CAPTURAS")),
            "Con 'Los turnu URI no van.' debe omitir bloques bajo TURNO URI en todas las ventanas: {todos_segs_uri:?}"
        );

        // Gramática positiva estricta para cabeceras de fecha de sección
        assert!(!es_encabezado_fecha_seccion("POR PARTE DEL 4 CTO EZADO EL 10 OCTUBRE.- POR APELACION"));
        assert!(!es_encabezado_fecha_seccion("DICIEMBRE 3.- ALEGATOS PERSONA PRUEBA.-"));
        assert!(!es_encabezado_fecha_seccion("29. JULIO CESAR EJEMPLO UNO."));
        assert!(!es_encabezado_fecha_seccion("NOVIEMBRE 28.- TURNO URI"));
        assert!(!es_encabezado_fecha_seccion("99/99/2026"));
        // "PROGRAMADA POR DESPACHO PARA FEBRERO 2" (palabra partida FUE RE\nPROGRAMADA) no es cabecera de fecha
        assert!(!es_encabezado_fecha_seccion("PROGRAMADA POR DESPACHO PARA FEBRERO 2"));
        assert!(es_encabezado_fecha_seccion("Miércoles 18 de Noviembre de 2026"));
        assert!(es_encabezado_fecha_seccion("23/11/2026"));
        assert!(es_encabezado_fecha_seccion("Fecha: 20-10-2026"));
        assert!(es_encabezado_fecha_seccion("NOVIEMBRE 18"));
        // "Rad. Matriz:" en una misma línea no debe contar como segunda audiencia
        assert_eq!(
            cuis_unicos_de_texto(recortar_antes_de_cruce_otra_audiencia(
                "05-11-2026 Audiencia Preparatoria Rad. 68081-60-00000-2026-00050-00. Rad. Matriz: 68081-60-00136-2024-16000."
            ))
            .len(),
            1
        );
        // Validar que validar_y_sanear_preorganizadas también bloquea un ítem del LLM que cayó bajo TURNO URI excluido
        let llm_uri_indebido = vec![AudienciaPreorganizada {
            fecha_orden: String::new(),
            hora_orden: String::new(),
            texto_normalizado: "ATENDI.- EJEMPLO FINAL URI.- 2000160010862026-00999.- LEGALIZACION DE CAPTURA.".into(),
            fuente_literal: "ATENDI.- EJEMPLO FINAL URI.- 2000160010862026-00999.- LEGALIZACION DE CAPTURA.".into(),
        }];
        assert!(
            validar_y_sanear_preorganizadas(llm_uri_indebido, v_uri_multi.last().unwrap(), hoy).is_empty(),
            "Con 'Los turnu URI no van.' el saneador debe filtrar también ítems del LLM bajo TURNO URI"
        );
        // Una ventana compuesta solo por TURNO URI excluido jamás debe resucitar en el respaldo
        let rt = tokio::runtime::Runtime::new().unwrap();
        let ventana_solo_uri = VentanaDocumento {
            texto: "NOVIEMBRE 28.- TURNO URI\n\nATENDI.- EJEMPLO FINAL URI.- 2000160010862026-00999.- LEGALIZACION DE CAPTURA.".into(),
            contexto_encabezados: Some("Nota del documento: Los turnos URI no se incluyen.".into()),
        };
        let res_uri_vacia = rt.block_on(resolver_items_ventana_preorganizacion_con_ejemplos(
            Ok(vec![]),
            &ventana_solo_uri,
            &AppSettings::default(),
            hoy,
            &[],
        ));
        assert!(
            res_uri_vacia.is_empty(),
            "Una ventana compuesta solo por TURNO URI excluido debe permanecer vacía: {res_uri_vacia:?}"
        );
        // También cuando TURNO URI se heredó desde la ventana anterior sin repetir la cabecera
        let ventana_uri_heredado = VentanaDocumento {
            texto: "ATENDI.- EJEMPLO CONTINUACION URI.- 2000160010862026-00998.- LEGALIZACION DE CAPTURA.".into(),
            contexto_encabezados: Some(
                "Nota del documento: Los turnos URI no se incluyen.\nSección vigente al inicio de ventana: TURNO URI".into(),
            ),
        };
        let res_uri_heredado = rt.block_on(resolver_items_ventana_preorganizacion_con_ejemplos(
            Ok(vec![]),
            &ventana_uri_heredado,
            &AppSettings::default(),
            hoy,
            &[],
        ));
        assert!(
            res_uri_heredado.is_empty(),
            "Una ventana que hereda sección TURNO URI excluida debe permanecer vacía: {res_uri_heredado:?}"
        );
        // Y la última ventana mixta de v_uri_multi debe conservar EJEMPLO 4..6 pero excluir EJEMPLO FINAL URI
        let res_uri_mixta = rt.block_on(resolver_items_ventana_preorganizacion_con_ejemplos(
            Ok(vec![]),
            v_uri_multi.last().unwrap(),
            &AppSettings::default(),
            hoy,
            &[],
        ));
        assert!(
            res_uri_mixta.iter().all(|it| !it.texto_normalizado.contains("EJEMPLO FINAL URI")),
            "La ventana mixta debe excluir EJEMPLO FINAL URI: {res_uri_mixta:?}"
        );

        // Regresión P1 Greptile #1: si hay 3 continuaciones del mismo juicio en fechas distintas
        // y el LLM omite la del 18/11, ya_cubierto_por_multiples NO debe descartarla.
        let v_tres_fechas = VentanaDocumento {
            texto: "NOVIEMBRE 4.- CONTINUA JUICIO PERSONA MISMO PROCESO.- 2024-00777.- 3 CTO.- SE REPROGRAMO.\n\n\
                    NOVIEMBRE 11.- CONTINUA JUICIO PERSONA MISMO PROCESO.- 2024-00777.- 3 CTO.- SE REPROGRAMO.\n\n\
                    NOVIEMBRE 18.- CONTINUA JUICIO PERSONA MISMO PROCESO.- 2024-00777.- 3 CTO.- SE REPROGRAMO."
                .into(),
            contexto_encabezados: None,
        };
        let llm_solo_dos = vec![
            AudienciaPreorganizada {
                fecha_orden: "2026-11-04".into(),
                hora_orden: String::new(),
                texto_normalizado: "Dentro del radicado 2024-00777 PERSONA MISMO PROCESO, con fecha 4 de noviembre de 2026, ante el 3 CTO, continuación de juicio no realizada.".into(),
                fuente_literal: "NOVIEMBRE 4.- CONTINUA JUICIO PERSONA MISMO PROCESO.- 2024-00777.- 3 CTO.- SE REPROGRAMO.".into(),
            },
            AudienciaPreorganizada {
                fecha_orden: "2026-11-11".into(),
                hora_orden: String::new(),
                texto_normalizado: "Dentro del radicado 2024-00777 PERSONA MISMO PROCESO, con fecha 11 de noviembre de 2026, ante el 3 CTO, continuación de juicio no realizada.".into(),
                fuente_literal: "NOVIEMBRE 11.- CONTINUA JUICIO PERSONA MISMO PROCESO.- 2024-00777.- 3 CTO.- SE REPROGRAMO.".into(),
            },
        ];
        let rec_tres = recuperar_audiencias_omitidas_de_ventana_con_ejemplos(
            llm_solo_dos,
            &v_tres_fechas,
            hoy,
            &[],
        );
        assert_eq!(
            rec_tres.len(),
            3,
            "Debe conservar la tercera audiencia del 2026-11-18 aunque comparta radicado y texto: {rec_tres:#?}"
        );
        assert!(rec_tres.iter().any(|it| it.fecha_orden == "2026-11-18"));

        // Regresión P1 Greptile #2: sin API Key, una nueva fecha en formato DD/MM/AAAA
        // debe cerrar la sección TURNO URI excluida y conservar las audiencias posteriores.
        let doc_off_uri = "Los turnos URI no van.\n\n\
                           NOVIEMBRE 15.- TURNO URI\n\n\
                           ATENDI.- CAPTURA URI EJEMPLO.- 2000160010862026-00991.- LEGALIZACION.\n\n\
                           18/11/2026 Audiencia de juicio oral contra Persona Alfa, realizada.";
        let res_off_uri = rt.block_on(preorganizar_y_segmentar_casos_con_settings(
            doc_off_uri,
            None,
            None,
        ));
        assert_eq!(
            res_off_uri.len(),
            1,
            "Debe excluir TURNO URI y conservar la audiencia del 18/11/2026: {res_off_uri:?}"
        );
        assert!(res_off_uri[0].texto_normalizado.contains("Persona Alfa"));
    }

    #[tokio::test]
    #[ignore = "Prueba en vivo sobre texto telegráfico (usa /tmp/lokus_diag_telegrafico.txt si existe o ejemplo sintético)"]
    async fn test_live_texto_telegrafico_usuario() {
        let ruta_txt = Path::new("/tmp/lokus_diag_telegrafico.txt");
        let texto = if ruta_txt.exists() {
            fs::read_to_string(ruta_txt).unwrap()
        } else {
            "DICIEMBRE 1.- PTORIA ALFA EJEMPLO.- 5 CTO.- F 13.- JUEZ DE PERMISO.\n\nBARRA ACADEMICA\n\nDICIEMBRE 10.- CONTINUACION JUICIO BETA EJEMPLO.- 2025 - 00005.- 3 CTO EZADO.- SE FIJO PARA 18 ENERO 2027. Los turnu URI no van. NOVIEMBRE 10.- LECTURA FALLO GAMMA EJEMPLO.- 2019-02164.- 3 CTO.- SENTENCIA.\n\nNOVIEMBRE 15.- TURNO URI\n\nREPORTARON DOS CAPTURAS.- EJEMPLO.".to_string()
        };
        let settings = crate::config::cargar_settings();
        let items = preorganizar_y_segmentar_casos_con_settings(&texto, Some(&settings), None).await;
        println!("[LIVE TELEGRAFICO] model={} total={}", settings.openai_model, items.len());
        for (i, it) in items.iter().enumerate() {
            println!(
                "  #{:02} [{} {}] {} || SRC={}",
                i + 1,
                it.fecha_orden,
                it.hora_orden,
                it.texto_normalizado.split_whitespace().collect::<Vec<_>>().join(" "),
                it.fuente_literal.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(70).collect::<String>()
            );
        }
        assert!(
            items.iter().all(|it| !it.texto_normalizado.to_uppercase().contains("BARRA ACADEMICA")),
            "No debe incluir BARRA ACADEMICA"
        );
        assert!(
            items.iter().all(|it| !it.texto_normalizado.to_uppercase().contains("TURNO URI")),
            "No debe incluir TURNO URI cuando el texto dice 'Los turnu URI no van'"
        );
        if texto.contains("Los turnu URI no van") {
            assert!(
                items.iter().all(|it| !it.texto_normalizado.to_uppercase().contains("OVADIS")),
                "No debe resucitar diligencias bajo TURNO URI excluido"
            );
            assert!(
                items.iter().all(|it| it.fecha_orden != "2026-10-10"),
                "No debe partir la apelación del 1 de diciembre en una falsa audiencia del 2026-10-10"
            );
        }
    }
}
