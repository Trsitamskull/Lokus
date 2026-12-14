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
    registrar_confirmacion_duplicado, registrar_confirmacion_duplicado_en,
    registrar_descarte_falta_info, registrar_descarte_falta_info_en,
    registrar_resultado_con_rl_en, registrar_resultado_ia_rl, ruta_memoria, PrediccionLocalResumen,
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
    validar_audiencia, AudienciaInput, DuplicadoDetectado, RegistroAudiencia, TotalesExcel,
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
    /// `"pendiente" | "procesando" | "por_revisar" | "falta_info" | "enviado" | "descartado" | "descartado_duplicado" | "error"`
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

fn es_encabezado_documento_puro(s: &str) -> bool {
    let t = s.trim();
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
        r"^\s*\d{1,2}[-/]\d{1,2}[-/](?:\d{2}-)?\d{2,4}(?:\s|$|\.|,|-|:)",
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
    if t.chars().count() < 16 || es_encabezado_documento_puro(t) {
        return false;
    }
    let norm = normalizar_texto_sin_tildes(t).to_lowercase();
    norm.contains("audiencia")
        || norm.contains("acompanamiento")
        || norm.contains("radicado")
        || norm.contains("cui")
        || norm.contains("nunc")
        || norm.contains("juzgado")
        || norm.contains("tribunal")
        || norm.contains("legalizacion")
        || norm.contains("el dia ")
        || norm.contains("fracas")
        || norm.contains("realizo")
        || norm.contains("procesado:")
        || Regex::new(r"(?i)^j(?:\d{1,3}|pm)[a-z]{0,8}\b")
            .ok()
            .is_some_and(|re| re.is_match(t))
        || Regex::new(r"\b\d{10,23}\b")
            .ok()
            .is_some_and(|re| re.is_match(t))
}

fn es_linea_inicio_caso_independiente(linea: &str) -> bool {
    let t = linea.trim();
    if !parece_parrafo_caso_judicial(t) {
        return false;
    }
    let norm = normalizar_texto_sin_tildes(t).to_lowercase();
    let es_campo_ficha = Regex::new(
        r"^(?:fecha|hora|tipo(?:\s+de\s+audiencia)?|audiencia|juzgado|despacho|realizada|se\s+realizo|motivo|observaciones?|notas?|resultado|comentarios?)\s*:",
    )
    .ok()
    .is_some_and(|re| re.is_match(&norm));
    if es_campo_ficha {
        return false;
    }
    Regex::new(r"(?i)^(?:j(?:\d{1,3}|pm)[a-z]{0,8}\b|juzgado\b|tribunal\b|procesado\s*:)")
        .ok()
        .is_some_and(|re| re.is_match(&norm))
        || norm.contains("radicado")
        || norm.contains("cui")
        || norm.contains("nunc")
        || Regex::new(r"\b\d{15,23}\b")
            .ok()
            .is_some_and(|re| re.is_match(t))
}

fn segmentar_por_parrafos_judiciales(texto: &str) -> Vec<String> {
    let casos: Vec<String> = texto
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !es_encabezado_documento_puro(l))
        .filter(|l| parece_parrafo_caso_judicial(l))
        .map(str::to_string)
        .collect();
    if casos.len() >= 3 {
        casos
    } else {
        Vec::new()
    }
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
    let trimmed = normalizado.trim();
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
            .filter(|s| s.chars().count() >= 18 && !es_encabezado_documento_puro(s))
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
    match normalizar_texto_sin_tildes(mes).trim().to_lowercase().as_str() {
        "enero" => Some(1),
        "febrero" => Some(2),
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
        r"(?i)(?:como\s+observaci[oó]n|\bse\s+fij[oó]\s+nueva\s+fecha\b|\bnueva\s+fecha\s*:|\breprogramad[ao]\s+para\b)",
    ) {
        if let Some(m) = re_obs.find(texto) {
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

fn normalizar_fecha_iso(raw: &str) -> String {
    normalizar_fecha_iso_con_referencia(raw, Local::now().date_naive())
}

fn normalizar_fecha_iso_explicita(raw: &str) -> String {
    let raw_trim = raw.trim();
    if raw_trim.is_empty() {
        return String::new();
    }
    let mut candidatos: Vec<(usize, String)> = Vec::new();

    if let Ok(re_iso) = Regex::new(r"\b(20\d{2})[-/](0?[1-9]|1[0-2])[-/](0?[1-9]|[12]\d|3[01])\b") {
        for c in re_iso.captures_iter(raw_trim) {
            let y: u32 = c[1].parse().unwrap_or(0);
            let m: u32 = c[2].parse().unwrap_or(0);
            let d: u32 = c[3].parse().unwrap_or(0);
            if (2018..=2050).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d) {
                if let Some(mat) = c.get(0) {
                    candidatos.push((mat.start(), format!("{:04}-{:02}-{:02}", y, m, d)));
                    break;
                }
            }
        }
    }
    if let Ok(re_lat) = Regex::new(r"\b(0?[1-9]|[12]\d|3[01])[-/](0?[1-9]|1[0-2])[-/](20\d{2})\b") {
        for c in re_lat.captures_iter(raw_trim) {
            let d: u32 = c[1].parse().unwrap_or(0);
            let m: u32 = c[2].parse().unwrap_or(0);
            let y: u32 = c[3].parse().unwrap_or(0);
            if (2018..=2050).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d) {
                if let Some(mat) = c.get(0) {
                    candidatos.push((mat.start(), format!("{:04}-{:02}-{:02}", y, m, d)));
                    break;
                }
            }
        }
    }
    if let Ok(re_txt) = Regex::new(
        r"(?i)\b(0?[1-9]|[12]\d|3[01])\s+(?:de\s+)?(enero|febrero|marzo|abril|mayo|junio|julio|agosto|septiembre|setiembre|octubre|noviembre|diciembre)\s+(?:de(?:l)?\s+)?(20\d{2})\b",
    ) {
        for c in re_txt.captures_iter(raw_trim) {
            let d: u32 = c[1].parse().unwrap_or(0);
            let m: u32 = mes_espanol_a_num(&c[2]).unwrap_or(0);
            let y: u32 = c[3].parse().unwrap_or(0);
            if (2018..=2050).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d) {
                if let Some(mat) = c.get(0) {
                    candidatos.push((mat.start(), format!("{:04}-{:02}-{:02}", y, m, d)));
                    break;
                }
            }
        }
    }

    candidatos
        .into_iter()
        .min_by_key(|(pos, _)| *pos)
        .map(|(_, iso)| iso)
        .unwrap_or_default()
}

fn normalizar_fecha_iso_con_referencia(raw: &str, hoy: NaiveDate) -> String {
    let explicita = normalizar_fecha_iso_explicita(raw);
    if !explicita.is_empty() {
        return explicita;
    }

    if let Ok(re_sin_anio) = Regex::new(
        r"(?i)\b(0?[1-9]|[12]\d|3[01])\s+(?:de\s+)?(enero|febrero|marzo|abril|mayo|junio|julio|agosto|septiembre|setiembre|octubre|noviembre|diciembre)\b",
    ) {
        if let Some(c) = re_sin_anio.captures(raw.trim()) {
            let d: u32 = c[1].parse().unwrap_or(0);
            let m: u32 = mes_espanol_a_num(&c[2]).unwrap_or(0);
            let y = inferir_anio_sin_anio_en(m, hoy);
            if (2018..=2050).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d) {
                return format!("{:04}-{:02}-{:02}", y, m, d);
            }
        }
    }

    String::new()
}

fn normalizar_hora_24(raw: &str) -> String {
    let t = raw.trim().to_lowercase();
    if t.is_empty() || t.contains("por fijar") {
        return String::new();
    }
    if let Ok(re_ampm) = Regex::new(r"\b([01]?\d|2[0-3]):([0-5]\d)\s*(a\.?\s*m\.?|p\.?\s*m\.?)\b") {
        if let Some(c) = re_ampm.captures(&t) {
            let mut h: u32 = c[1].parse().unwrap_or(99);
            let m: u32 = c[2].parse().unwrap_or(99);
            let suf = c[3].chars().next().unwrap_or('a');
            if h <= 12 && m < 60 {
                if suf == 'p' && h < 12 {
                    h += 12;
                } else if suf == 'a' && h == 12 {
                    h = 0;
                }
                return format!("{:02}:{:02}", h, m);
            }
        }
    }
    if let Ok(re_24) = Regex::new(r"\b([01]?\d|2[0-3]):([0-5]\d)\b") {
        if let Some(c) = re_24.captures(&t) {
            let h: u32 = c[1].parse().unwrap_or(99);
            let m: u32 = c[2].parse().unwrap_or(99);
            if h < 24 && m < 60 {
                return format!("{:02}:{:02}", h, m);
            }
        }
    }
    String::new()
}

fn extraer_fecha_hora_orden_fallback(texto: &str) -> (String, String) {
    let principal = recortar_antes_de_observacion(texto);
    (normalizar_fecha_iso(principal), normalizar_hora_24(principal))
}

fn es_encabezado_fecha_seccion(linea: &str) -> bool {
    let t = linea.trim();
    let len = t.chars().count();
    if !(6..=60).contains(&len) || t.contains('|') {
        return false;
    }
    if Regex::new(r"\d{10,}").ok().is_some_and(|re| re.is_match(t)) {
        return false;
    }
    let norm = normalizar_texto_sin_tildes(t).to_lowercase();
    let es_prosa_caso = [
        "juzgado", "tribunal", "radicado", "cui", "nunc", "procesado", "audiencia", "juicio",
        "acusacion", "preparatoria", "fracas", "realiz", "observacion", "delito", "seguimiento",
        "relacion ", "informe ", "listado ",
    ]
    .iter()
    .any(|kw| norm.contains(kw));
    if es_prosa_caso {
        return false;
    }
    if !normalizar_fecha_iso(t).is_empty() {
        return true;
    }
    let tiene_mes = [
        "enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre",
        "setiembre", "octubre", "noviembre", "diciembre",
    ]
    .iter()
    .any(|m| norm.contains(m));
    tiene_mes && Regex::new(r"\b\d{1,2}\b").ok().is_some_and(|re| re.is_match(&norm))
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

fn es_limite_seguro_entre_casos(linea: &str, previa_vacia: bool) -> bool {
    let t = linea.trim();
    if t.is_empty() || es_linea_tabla_pipes(t) || es_encabezado_fecha_seccion(t) {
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
    if previa_vacia && es_linea_inicio_caso_independiente(t) {
        return true;
    }
    let norm = normalizar_texto_sin_tildes(t).to_lowercase();
    Regex::new(r"^(?:radicado|cui|nunc|procesado|caso\s*#?\d|\d{10,}|j(?:\d{1,3}|pm)[a-z]{0,8}\b)")
        .ok()
        .is_some_and(|re| re.is_match(&norm))
}

fn construir_contexto_ventana(
    encabezado_general: &str,
    primera_linea_ventana: &str,
    fecha_heredada: &str,
    tabla_heredada: &str,
) -> Option<String> {
    let lt = primera_linea_ventana.trim();
    let es_fecha_sec = es_encabezado_fecha_seccion(lt);
    let es_tabla_hdr = es_encabezado_tabla_linea(lt);
    let mut ctx_parts: Vec<String> = Vec::new();
    if !encabezado_general.is_empty() {
        ctx_parts.push(encabezado_general.to_string());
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
    let normalizado = texto.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = normalizado.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let max_c = max_chars.max(1200);
    let umbral_corte_fecha = (max_c * 60) / 100;
    let umbral_retroceso = (max_c * 25) / 100;
    let limite_duro_desborde = max_c + 2500;

    let mut general_lines: Vec<String> = Vec::new();
    let mut capturar_general = true;
    for linea in trimmed.lines() {
        let lt = linea.trim();
        if lt.is_empty() {
            continue;
        }
        if es_linea_tabla_pipes(lt) || es_encabezado_fecha_seccion(lt) || general_lines.len() >= 3 {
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
    let encabezado_general = general_lines.join("\n");

    let mut ventanas: Vec<VentanaDocumento> = Vec::new();
    let mut cur_lines: Vec<&str> = Vec::new();
    let mut cur_chars = 0usize;
    let mut cur_ctx: Option<String> = None;
    let mut ultimo_encabezado_fecha = String::new();
    let mut ultimo_encabezado_tabla = String::new();
    // (indice en cur_lines, chars antes de ese indice, fecha vigente antes, tabla vigente antes)
    let mut ultimo_corte_seguro: Option<(usize, usize, String, String)> = None;
    let mut previa_vacia = true;

    for linea in trimmed.lines() {
        let lt = linea.trim();
        let line_len = linea.chars().count() + 1;
        let es_fecha_sec = es_encabezado_fecha_seccion(lt);
        let es_tabla_hdr = es_encabezado_tabla_linea(lt);
        let es_seguro_aqui = es_limite_seguro_entre_casos(lt, previa_vacia);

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
            );
        } else if excede_max {
            // Evitar partir una audiencia narrativa multilínea por la mitad:
            // retroceder al último límite seguro si deja una ventana razonable, o esperar hasta limite_duro_desborde.
            let puede_retroceder = ultimo_corte_seguro.as_ref().is_some_and(|(idx, chars_pref, _, _)| {
                *idx > 0 && *chars_pref >= umbral_retroceso && (cur_chars - *chars_pref + line_len) <= max_c
            });
            if puede_retroceder {
                let (cut_idx, _, fecha_corte, tabla_corte) = ultimo_corte_seguro.take().unwrap();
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
                );
            }
        }

        if !cur_lines.is_empty() && es_seguro_aqui {
            ultimo_corte_seguro = Some((
                cur_lines.len(),
                cur_chars,
                ultimo_encabezado_fecha.clone(),
                ultimo_encabezado_tabla.clone(),
            ));
        }

        cur_lines.push(linea);
        cur_chars += line_len;
        if es_fecha_sec {
            ultimo_encabezado_fecha = lt.to_string();
        }
        if es_tabla_hdr {
            ultimo_encabezado_tabla = lt.to_string();
        }
        previa_vacia = lt.is_empty();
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

fn normalizar_fecha_hora_item(mut item: AudienciaPreorganizada) -> AudienciaPreorganizada {
    let principal_norm = recortar_antes_de_observacion(&item.texto_normalizado);
    let principal_fuente = recortar_antes_de_observacion(&item.fuente_literal);

    let mut f = normalizar_fecha_iso(&item.fecha_orden);
    if f.is_empty() {
        f = normalizar_fecha_iso(principal_norm);
    }
    if f.is_empty() {
        f = normalizar_fecha_iso(principal_fuente);
    }

    let mut h = normalizar_hora_24(&item.hora_orden);
    if h.is_empty() {
        h = normalizar_hora_24(principal_norm);
    }
    if h.is_empty() {
        h = normalizar_hora_24(principal_fuente);
    }

    item.fecha_orden = f;
    item.hora_orden = h;
    item
}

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

fn es_fila_resumen_sin_audiencia(texto: &str) -> bool {
    let norm = normalizar_texto_sin_tildes(texto).to_lowercase();
    let cuis = extraer_numeros_radicado(texto);
    if !cuis.is_empty() {
        return false;
    }
    let es_resumen = norm.contains("total de audiencias")
        || norm.contains("indicador procesal")
        || norm.contains("porcentaje (%)")
        || norm.contains("resumen ejecutivo")
        || norm.contains("conclusiones y diagnostico")
        || norm.contains("prevalencia de obstaculos");
    let tiene_entidad = norm.contains("radicado")
        || norm.contains("juzgado")
        || norm.contains("procesado")
        || norm.contains("seguido contra")
        || norm.contains("audiencia de")
        || norm.contains("juicio oral")
        || norm.contains("audiencia preparatoria");
    es_resumen && !tiene_entidad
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
    if r.len() < 10 {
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
        .any(|r| r.len() >= 10 && !radicado_valido_en_ventana(&r, cuis_ventana, lineas_digitos))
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
    let tiene_fecha_en_frag = !normalizar_fecha_iso_explicita(principal).is_empty();
    let fecha_pref = fecha_vigente
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| extraer_fecha_desde_contexto(contexto));

    if !tiene_fecha_en_frag {
        if let Some(f) = fecha_pref {
            let f_norm = normalizar_texto_sin_tildes(&f).to_lowercase();
            let t_norm = normalizar_texto_sin_tildes(t).to_lowercase();
            if !t_norm.contains(&f_norm) {
                return format!("Fecha: {} | {}", f, t);
            }
        } else if let Some(anio) = extraer_anio_desde_contexto(contexto) {
            if !Regex::new(r"\b20\d{2}\b").ok().is_some_and(|re| re.is_match(t)) {
                return format!("Año: {} | {}", anio, t);
            }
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

    let mut salida = Vec::new();
    for (fecha_sec, mut lineas) in bloques {
        if let Some(ref cols) = cols_ctx {
            let primera = lineas.iter().find(|l| !l.trim().is_empty()).map(String::as_str).unwrap_or("");
            if es_linea_tabla_pipes(primera) && !es_encabezado_tabla_linea(primera) {
                lineas.insert(0, cols.clone());
            }
        }
        let sub_txt = lineas.join("\n");
        for seg in segmentar_casos_determinista(&sub_txt) {
            if es_fila_resumen_sin_audiencia(&seg) {
                continue;
            }
            let enriquecido = enriquecer_fragmento_con_contexto(
                &seg,
                fecha_sec.as_deref(),
                ventana.contexto_encabezados.as_deref(),
            );
            if enriquecido.chars().count() >= 16 {
                salida.push(enriquecido);
            }
        }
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
        .filter(|r| r.len() >= 10)
        .collect()
}

fn comparten_cui_largo(a: &[String], b: &[String]) -> bool {
    a.iter().any(|ca| {
        b.iter()
            .any(|cb| equiv_cui(ca, cb) || ca.contains(cb) || cb.contains(ca))
    })
}

fn buscar_segmento_fuente_para_item<'a>(
    item: &AudienciaPreorganizada,
    segs_ventana: &'a [String],
    hoy: NaiveDate,
) -> Option<&'a str> {
    let cuis_item = cuis_largos_de_texto(&format!("{} {}", item.texto_normalizado, item.fuente_literal));
    let fecha_item = {
        let f = normalizar_fecha_iso_con_referencia(&item.fecha_orden, hoy);
        if f.is_empty() {
            normalizar_fecha_iso_con_referencia(
                recortar_antes_de_observacion(&item.texto_normalizado),
                hoy,
            )
        } else {
            f
        }
    };

    if !cuis_item.is_empty() {
        // Primero preferir segmento que coincida en CUI y fecha
        if !fecha_item.is_empty() {
            if let Some(m) = segs_ventana.iter().find(|seg| {
                let cuis_seg = cuis_largos_de_texto(seg);
                let f_seg = normalizar_fecha_iso_con_referencia(recortar_antes_de_observacion(seg), hoy);
                comparten_cui_largo(&cuis_item, &cuis_seg) && f_seg == fecha_item
            }) {
                return Some(m.as_str());
            }
        }
        if let Some(m) = segs_ventana
            .iter()
            .find(|seg| comparten_cui_largo(&cuis_item, &cuis_largos_de_texto(seg)))
        {
            return Some(m.as_str());
        }
    }

    let toks_item = tokens_significativos_comparacion(&item.texto_normalizado);
    if toks_item.len() < 2 {
        return None;
    }
    segs_ventana
        .iter()
        .filter_map(|seg| {
            let toks_seg = tokens_significativos_comparacion(seg);
            let comun = toks_item.intersection(&toks_seg).count();
            if comun >= 2 {
                Some((comun, seg.as_str()))
            } else {
                None
            }
        })
        .max_by_key(|(c, _)| *c)
        .map(|(_, s)| s)
}

fn fuente_contradice_narracion(texto_norm: &str, fuente_lit: &str) -> bool {
    let p_norm = recortar_antes_de_observacion(texto_norm);
    let p_fuente = recortar_antes_de_observacion(fuente_lit);
    let f_norm = normalizar_fecha_iso_explicita(p_norm);
    let f_fuente = normalizar_fecha_iso_explicita(p_fuente);
    if !f_norm.is_empty() && !f_fuente.is_empty() && f_norm != f_fuente {
        return true;
    }
    let h_norm = normalizar_hora_24(p_norm);
    let h_fuente = normalizar_hora_24(p_fuente);
    if !h_norm.is_empty() && !h_fuente.is_empty() && h_norm != h_fuente {
        return true;
    }
    if p_fuente.to_lowercase().contains("por fijar") && !h_norm.is_empty() {
        return true;
    }
    false
}

fn validar_y_sanear_preorganizadas(
    items: Vec<AudienciaPreorganizada>,
    ventana: &VentanaDocumento,
    hoy: NaiveDate,
) -> Vec<AudienciaPreorganizada> {
    let (cuis_ventana, lineas_digitos) = construir_lineas_digitos_ventana(&ventana.texto);
    let segs_ventana = segmentar_ventana_determinista_con_fechas(ventana);
    let toks_ventana = tokens_significativos_comparacion(&ventana.texto);
    let mut salida = Vec::with_capacity(items.len());

    for mut item in items {
        item.texto_normalizado = item.texto_normalizado.trim().to_string();
        item.fuente_literal = item.fuente_literal.trim().to_string();
        if item.texto_normalizado.chars().count() < 16 {
            continue;
        }
        if es_fila_resumen_sin_audiencia(&item.texto_normalizado) {
            continue;
        }

        let seg_real = buscar_segmento_fuente_para_item(&item, &segs_ventana, hoy);
        let fuente_invalida_o_vacia = item.fuente_literal.chars().count() < 16
            || texto_tiene_cui_alucinado(&item.fuente_literal, &cuis_ventana, &lineas_digitos)
            || tokens_significativos_comparacion(&item.fuente_literal)
                .intersection(&toks_ventana)
                .count()
                == 0;
        if fuente_invalida_o_vacia {
            if let Some(seg) = seg_real {
                item.fuente_literal = seg.to_string();
            }
        } else if let Some(seg) = seg_real {
            // Si la fuente literal no incluye fecha pero el segmento de su sección sí trae Fecha:, conservarla
            if normalizar_fecha_iso_explicita(recortar_antes_de_observacion(&item.fuente_literal))
                .is_empty()
                && !normalizar_fecha_iso_explicita(recortar_antes_de_observacion(seg)).is_empty()
            {
                if let Some(pref_fecha) = seg.split('|').next().map(str::trim).filter(|p| p.starts_with("Fecha:")) {
                    item.fuente_literal = format!("{} | {}", pref_fecha, item.fuente_literal);
                }
            }
        }

        if texto_tiene_cui_alucinado(&item.texto_normalizado, &cuis_ventana, &lineas_digitos) {
            if item.fuente_literal.chars().count() >= 16
                && !texto_tiene_cui_alucinado(&item.fuente_literal, &cuis_ventana, &lineas_digitos)
            {
                item.texto_normalizado = item.fuente_literal.clone();
            } else {
                continue;
            }
        } else if item.fuente_literal.chars().count() >= 16
            && !texto_tiene_cui_alucinado(&item.fuente_literal, &cuis_ventana, &lineas_digitos)
            && fuente_contradice_narracion(&item.texto_normalizado, &item.fuente_literal)
        {
            // Impedir que Etapa 1 modifique fechas u horas frente al documento real
            item.texto_normalizado = item.fuente_literal.clone();
        }

        salida.push(normalizar_fecha_hora_item(item));
    }

    salida
}

fn recuperar_audiencias_omitidas_de_ventana(
    mut items: Vec<AudienciaPreorganizada>,
    ventana: &VentanaDocumento,
    hoy: NaiveDate,
) -> Vec<AudienciaPreorganizada> {
    let segs_ventana = segmentar_ventana_determinista_con_fechas(ventana);
    let mut usados = vec![false; items.len()];
    let mut recuperados = Vec::new();

    for seg in &segs_ventana {
        if es_fila_resumen_sin_audiencia(seg) {
            continue;
        }
        let cuis_seg = cuis_largos_de_texto(seg);
        if cuis_seg.is_empty() {
            continue;
        }
        let fecha_seg = normalizar_fecha_iso_con_referencia(recortar_antes_de_observacion(seg), hoy);

        // Emparejamiento 1-a-1: primero CUI + fecha (si disponible), luego solo CUI no usado
        let mut match_idx = if !fecha_seg.is_empty() {
            items.iter().enumerate().position(|(k, it)| {
                !usados[k]
                    && (it.fecha_orden == fecha_seg || it.fecha_orden.is_empty())
                    && comparten_cui_largo(
                        &cuis_seg,
                        &cuis_largos_de_texto(&format!("{} {}", it.texto_normalizado, it.fuente_literal)),
                    )
            })
        } else {
            None
        };
        if match_idx.is_none() {
            match_idx = items.iter().enumerate().position(|(k, it)| {
                !usados[k]
                    && comparten_cui_largo(
                        &cuis_seg,
                        &cuis_largos_de_texto(&format!("{} {}", it.texto_normalizado, it.fuente_literal)),
                    )
            });
        }

        if let Some(k) = match_idx {
            usados[k] = true;
        } else if es_linea_tabla_pipes(seg) || seg.chars().count() >= 35 {
            let h_seg = normalizar_hora_24(recortar_antes_de_observacion(seg));
            recuperados.push(normalizar_fecha_hora_item(AudienciaPreorganizada {
                fecha_orden: fecha_seg,
                hora_orden: h_seg,
                texto_normalizado: seg.clone(),
                fuente_literal: seg.clone(),
            }));
        }
    }

    items.extend(recuperados);
    items
}

fn tiene_senales_audiencias_reales(texto: &str) -> bool {
    let cuis_largos = extraer_numeros_radicado(texto)
        .into_iter()
        .any(|r| r.len() >= 10);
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
    format!("{}|{}|{}", item.fecha_orden, item.hora_orden, base)
}

pub async fn preorganizar_y_segmentar_casos_con_settings(
    texto: &str,
    settings: Option<&AppSettings>,
    app: Option<&tauri::AppHandle>,
) -> Vec<AudienciaPreorganizada> {
    let normalizado = texto.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = normalizado.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }

    if es_acta_judicial_unica(trimmed) {
        let (f, h) = extraer_fecha_hora_orden_fallback(trimmed);
        return vec![AudienciaPreorganizada {
            fecha_orden: f,
            hora_orden: h,
            texto_normalizado: trimmed.to_string(),
            fuente_literal: String::new(),
        }];
    }

    let cfg_llm = settings.filter(|s| {
        !s.openai_api_key.trim().is_empty() || !s.gemini_api_key.trim().is_empty()
    });
    let Some(cfg) = cfg_llm else {
        let items: Vec<AudienciaPreorganizada> = segmentar_casos_determinista(trimmed)
            .into_iter()
            .filter(|s| !es_fila_resumen_sin_audiencia(s))
            .map(|frag| {
                let (f, h) = extraer_fecha_hora_orden_fallback(&frag);
                AudienciaPreorganizada {
                    fecha_orden: f,
                    hora_orden: h,
                    texto_normalizado: frag,
                    fuente_literal: String::new(),
                }
            })
            .collect();
        return ordenar_items_cronologicamente(items);
    };

    let ventanas = dividir_documento_en_ventanas_contextuales(trimmed, 7500);
    let total_bloques = ventanas.len();
    if total_bloques == 0 {
        return Vec::new();
    }

    emitir_progreso_preparacion(
        app,
        "preorganizando",
        if total_bloques == 1 {
            "Organizando y ordenando audiencias del documento con IA...".to_string()
        } else {
            format!(
                "Organizando documento con IA (0 de {} bloques)...",
                total_bloques
            )
        },
        0,
        total_bloques,
    );

    let sem = Arc::new(Semaphore::new(3));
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
        handles.push(tokio::spawn(async move {
            let Ok(_permit) = sem_c.acquire().await else {
                return;
            };
            let hoy = Local::now().date_naive();
            let mut items = match preorganizar_ventana_con_backoff(&ventana, &cfg_c).await {
                Ok(raw) => validar_y_sanear_preorganizadas(raw, &ventana, hoy),
                Err(_) => Vec::new(),
            };
            if items.is_empty() && tiene_senales_audiencias_reales(&ventana.texto) {
                let mut segs_ctx = segmentar_ventana_determinista_con_fechas(&ventana);
                if segs_ctx.is_empty() {
                    let texto_respaldo = texto_respaldo_con_contexto(&ventana);
                    let fecha_ctx = extraer_fecha_desde_contexto(ventana.contexto_encabezados.as_deref());
                    segs_ctx = segmentar_casos_hibrido_con_settings(&texto_respaldo, Some(&cfg_c))
                        .await
                        .into_iter()
                        .filter(|s| !es_fila_resumen_sin_audiencia(s))
                        .map(|frag| {
                            enriquecer_fragmento_con_contexto(
                                &frag,
                                fecha_ctx.as_deref(),
                                ventana.contexto_encabezados.as_deref(),
                            )
                        })
                        .collect();
                }
                items = segs_ctx
                    .into_iter()
                    .filter(|s| !es_fila_resumen_sin_audiencia(s))
                    .map(|frag| {
                        let (f, h) = extraer_fecha_hora_orden_fallback(&frag);
                        AudienciaPreorganizada {
                            fecha_orden: f,
                            hora_orden: h,
                            texto_normalizado: frag.clone(),
                            fuente_literal: frag,
                        }
                    })
                    .collect();
            } else if !items.is_empty() {
                items = recuperar_audiencias_omitidas_de_ventana(items, &ventana, hoy);
            }
            {
                let mut g = res_c.lock().await;
                g.push((idx, items));
            }
            let done = comp_c.fetch_add(1, Ordering::Relaxed) + 1;
            emitir_progreso_preparacion(
                app_c.as_ref(),
                "preorganizando",
                if total_bloques == 1 {
                    "Organizando y ordenando audiencias del documento con IA...".to_string()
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
            let clave = clave_dedup_preorganizada(&item);
            if vistos.insert(clave) {
                consolidados.push(item);
            }
        }
    }

    ordenar_items_cronologicamente(consolidados)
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
            "descartado" | "descartado_duplicado" | "error"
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
    let rango_estado = |est: &str| -> u8 {
        match est {
            "por_revisar" => 0,
            "falta_info" => 1,
            "pendiente" | "procesando" => 2,
            "error" => 3,
            "enviado" => 4,
            _ => 5,
        }
    };
    lote.casos.sort_by(|a, b| {
        rango_estado(&a.estado)
            .cmp(&rango_estado(&b.estado))
            .then_with(|| b.confianza_porcentaje.cmp(&a.confianza_porcentaje))
            .then_with(|| a.indice.cmp(&b.indice))
    });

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
            "enviado" | "descartado" | "descartado_duplicado" => {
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
            todos_items
                .extend(preorganizar_y_segmentar_casos_con_settings(&texto_bruto, settings_llm, app).await);
        }
        if let Some(txt) = texto_directo.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            todos_items
                .extend(preorganizar_y_segmentar_casos_con_settings(txt, settings_llm, app).await);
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
        let items = preorganizar_y_segmentar_casos_con_settings(&texto_bruto, settings_llm, app).await;
        (items, fuente_nombre)
    };
    let items_ordenados = ordenar_items_cronologicamente(items_bruto);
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
                matches!(c.estado.as_str(), "por_revisar" | "falta_info" | "pendiente" | "error")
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
        hubo_cambio_o_comentario,
        ya_registrado,
    ) = {
        let c = &lote.casos[idx];
        let pred_base = c
            .prediccion_original
            .clone()
            .or_else(|| c.prediccion.clone())
            .unwrap_or_else(|| datos_finales.clone());
        let com_limpio = comentario_usuario
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("");
        let cambio = pred_base != datos_finales || !com_limpio.is_empty();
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
                comentario_usuario.as_deref(),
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
                comentario_usuario.as_deref(),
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
        if let Some(com) = comentario_usuario {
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
        "enviado" | "descartado" | "descartado_duplicado"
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

fn confirmar_duplicado_caso_en(
    ruta_lote: &Path,
    ruta_memoria_override: Option<&Path>,
    caso_id: &str,
    comentario_usuario: Option<String>,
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
        "enviado" | "descartado" | "descartado_duplicado"
    ) {
        return Err("Este caso ya fue resuelto y no puede descartarse como duplicado.".to_string());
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

    // Guarda cualquier criterio escrito por el usuario en memoria_ia.json sin inflar aciertos,
    // métricas ni calibrador, sin escribir fila duplicada en Excel y sin marcar falta_info.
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

    if let Some(c) = lote.casos.get_mut(idx) {
        c.estado = "descartado_duplicado".to_string();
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

pub fn confirmar_duplicado_caso_masivo_en(
    ruta_lote: &Path,
    ruta_memoria_path: &Path,
    caso_id: &str,
    comentario_usuario: Option<String>,
) -> Result<LoteMasivo, String> {
    let _guard = BLOQUEO_LOTE.lock().unwrap_or_else(|e| e.into_inner());
    confirmar_duplicado_caso_en(ruta_lote, Some(ruta_memoria_path), caso_id, comentario_usuario)
}

pub fn confirmar_duplicado_caso_masivo(
    caso_id: &str,
    comentario_usuario: Option<String>,
) -> Result<LoteMasivo, String> {
    let _guard = BLOQUEO_LOTE.lock().unwrap_or_else(|e| e.into_inner());
    confirmar_duplicado_caso_en(&ruta_lote_activo(), None, caso_id, comentario_usuario)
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
                radicado: "200116001232202200411-00 HECTOR CAMPO".to_string(),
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
9:00 AM | J2PCA | 20001-60-01086-2024-00398 | ALVARO JOSE REALES | Juicio Oral | No Realizada (Juez)
9:30 AM | JPMSA | 20011-60-01232-2023-00562 | CANUTO ROCHA | Sentencia | Realizada";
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
                texto_normalizado: "El 18 de noviembre de 2026, a las 9:00 a.m., ante J2PCA, radicado 20001-60-01086-2024-00398, seguido contra ALVARO JOSE REALES, juicio oral no realizado por el Juez.".into(),
                fuente_literal: "Miércoles 18 de Noviembre de 2026 | 9:00 AM | J2PCA | 20001-60-01086-2024-00398 | ALVARO JOSE REALES".into(),
            },
            AudienciaPreorganizada {
                fecha_orden: "2026-11-18".into(),
                hora_orden: "09:30".into(),
                texto_normalizado: "El 18 de noviembre de 2026, a las 9:30 a.m., ante JPMSA, radicado 99999-88-77777-2023-99999, seguido contra CANUTO ROCHA, sentencia realizada.".into(),
                fuente_literal: "Miércoles 18 de Noviembre de 2026 | 9:30 AM | JPMSA | 20011-60-01232-2023-00562 | CANUTO ROCHA | Sentencia | Realizada".into(),
            },
        ];

        let saneados = validar_y_sanear_preorganizadas(items, &ventana, hoy);
        assert_eq!(saneados.len(), 2, "Debe descartar el resumen y conservar las 2 audiencias");
        assert!(saneados[0].texto_normalizado.contains("J2PCA"));
        assert!(saneados[0].texto_normalizado.contains("20001-60-01086-2024-00398"));
        assert!(
            saneados[1].texto_normalizado.contains("20011-60-01232-2023-00562")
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

        let _ = std::fs::remove_dir_all(&dir);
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
        assert!(!archivos.is_empty(), "No se encontraron archivos reales");

        let dir = std::env::temp_dir().join(format!(
            "lokus_live_todos_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_millis()
        ));
        std::fs::create_dir_all(&dir).unwrap();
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

        let mut muestra_etapa2: Vec<(String, String)> = Vec::new();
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

            let mut prev_fecha: Option<String> = None;
            let mut fecha_ini = String::new();
            let mut fecha_fin = String::new();
            for c in &lote.casos {
                let f = c
                    .fecha_orden
                    .clone()
                    .unwrap_or_else(|| extraer_fecha_hora_orden_fallback(&c.texto_original).0);
                if !f.is_empty() {
                    if fecha_ini.is_empty() {
                        fecha_ini = f.clone();
                    }
                    fecha_fin = f.clone();
                    if let Some(ref pf) = prev_fecha {
                        assert!(
                            pf <= &f,
                            "Orden cronológico roto en {}: {} > {}",
                            nombre,
                            pf,
                            f
                        );
                    }
                    prev_fecha = Some(f);
                }
            }

            println!(
                "[{:02}/{}] {} | chars={} | casos={} | acta_unica={} | formato={}/{} | fuente_doc={}/{} | rango={}..{} | {:.2}s",
                idx + 1,
                archivos.len(),
                nombre,
                chars_bruto,
                lote.total_casos,
                acta_unica,
                con_formato,
                lote.total_casos,
                con_fuente,
                lote.total_casos,
                if fecha_ini.is_empty() { "-" } else { &fecha_ini },
                if fecha_fin.is_empty() { "-" } else { &fecha_fin },
                secs
            );

            let low = nombre.to_lowercase();
            if !tiene_txt_wa && low.contains("whatsapp") {
                tiene_txt_wa = true;
                muestra_etapa2.push((nombre.clone(), lote.casos[0].texto_original.clone()));
            } else if !tiene_avance && low.contains("avance") {
                tiene_avance = true;
                muestra_etapa2.push((nombre.clone(), lote.casos[0].texto_original.clone()));
            } else if !tiene_listado && low.contains("listado") {
                tiene_listado = true;
                muestra_etapa2.push((nombre.clone(), lote.casos[0].texto_original.clone()));
            } else if !tiene_informe && low.contains("informe") {
                tiene_informe = true;
                muestra_etapa2.push((nombre.clone(), lote.casos[0].texto_original.clone()));
            }
        }

        for (nombre, texto_caso) in muestra_etapa2 {
            let out = extraer_con_backoff(&texto_caso, &ctx)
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

        let _ = std::fs::remove_dir_all(&dir);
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

        let caso = CasoMasivo {
            texto_original: "Narración de prueba".into(),
            fuente_documento: Some("Extracto literal J2PCA".into()),
            ..Default::default()
        };
        assert_eq!(texto_fuente_autentica(&caso), "Extracto literal J2PCA");
    }
}
