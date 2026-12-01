use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use chrono::Local;
use quick_xml::events::Event;
use quick_xml::Reader;
use regex::Regex;
use serde::{Deserialize, Serialize};
use tauri::Emitter;
use tokio::sync::Semaphore;

use crate::ai::{
    extraer_datos_audiencia_con_contexto, preparar_contexto_extraccion_defensor,
    segmentar_texto_masivo_con_llm, AiAudienciaOutput, ContextoExtraccionDefensor,
};
use crate::aprendizaje::{
    registrar_descarte_falta_info, registrar_resultado_con_rl_en, registrar_resultado_ia_rl,
    ruta_memoria, PrediccionLocalResumen,
};
use crate::excel::{
    actualizar_audiencia_por_huella, calcular_huella_audiencia, eliminar_registro_por_huella,
    guardar_nueva_audiencia, leer_archivo_completo, obtener_capacidad_planilla,
    CapacidadPlanilla,
};
use crate::models::{
    buscar_posible_duplicado, normalizar_texto_sin_tildes, validar_audiencia, AudienciaInput,
    DuplicadoDetectado, RegistroAudiencia, TotalesExcel,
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
                    b"t" | b"instrText" => en_texto = true,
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
                    b"t" | b"instrText" => en_texto = false,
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
    let joined = normalizar_texto_sin_tildes(&celdas.join(" | ")).to_lowercase();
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

fn segmentar_tabla_pipes(texto: &str) -> Vec<String> {
    let mut filas: Vec<Vec<String>> = Vec::new();
    for linea in texto.lines() {
        let l = linea.trim();
        if !l.contains('|') {
            continue;
        }
        let pipes = l.chars().filter(|&c| c == '|').count();
        if pipes < 2 {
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

    let (encabezados, inicio) = if es_encabezado_tabla_judicial(&filas[0]) {
        (Some(filas[0].clone()), 1usize)
    } else {
        (None, 0usize)
    };

    let mut casos = Vec::new();
    for row in &filas[inicio..] {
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
    if casos.len() >= 2 {
        casos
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

    // 0) Tablas Markdown / tablas Word extraídas con pipes (`| col1 | col2 | ... |`)
    let por_tabla = segmentar_tabla_pipes(trimmed);
    if !por_tabla.is_empty() {
        return por_tabla;
    }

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

pub async fn segmentar_casos_hibrido(texto: &str) -> Vec<String> {
    let normalizado = texto.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = normalizado.trim();
    if !trimmed.is_empty() && es_acta_judicial_unica(trimmed) {
        return vec![trimmed.to_string()];
    }
    let etapa_a = segmentar_casos_determinista(texto);
    let requiere_llm = (etapa_a.len() == 1 && texto.chars().count() >= 320)
        || etapa_a.iter().any(|b| b.chars().count() >= 900);
    if !requiere_llm {
        return etapa_a;
    }

    let mut salida = Vec::new();
    for bloque in &etapa_a {
        if bloque.chars().count() >= 320 {
            if let Ok(anclas) = segmentar_texto_masivo_con_llm(bloque).await {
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
        || l.contains("tiempo de espera")
        || l.contains("timeout")
        || l.contains("rate")
        || l.contains("límite")
}

async fn extraer_con_backoff(texto: &str, ctx: &ContextoExtraccionDefensor) -> Result<AiAudienciaOutput, String> {
    let delays_ms = [1000_u64, 2500_u64];
    let mut intento = 0usize;
    loop {
        match extraer_datos_audiencia_con_contexto(texto, ctx).await {
            Ok(res) => return Ok(res),
            Err(e) if intento < delays_ms.len() && es_error_reintentable(&e) => {
                tokio::time::sleep(Duration::from_millis(delays_ms[intento])).await;
                intento += 1;
            }
            Err(e) => return Err(e),
        }
    }
}

fn aplicar_resultado_ia_a_caso(
    caso: &mut CasoMasivo,
    out: AiAudienciaOutput,
    existentes: &[RegistroAudiencia],
) {
    let datos = construir_audiencia_desde_salida(&out);
    let conf_pct = (out.confianza_global.clamp(0.0, 1.0) * 100.0).round() as u8;
    let falta_info = matches!(
        out.banda_triaje.trim(),
        "falta_info_segura" | "posible_falta_info" | "falta_info"
    ) || out.prob_subible < 0.45
        || (out.prob_subible < 0.65 && !out.pregunta_falta_info.trim().is_empty());
    let duplicado = buscar_posible_duplicado(existentes, &datos, None);

    caso.prediccion = Some(datos.clone());
    caso.prediccion_original = Some(datos);
    caso.aprendizaje_registrado = false;
    caso.raw_llm = out.raw_llm;
    caso.reglas_inyectadas = out.reglas_inyectadas;
    caso.heuristicas_aplicadas = out.heuristicas_aplicadas;
    caso.prediccion_local = out.prediccion_local;
    caso.confianza_porcentaje = conf_pct;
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
        if lote.casos[idx].posible_duplicado.is_none() {
            if let Some(dup) = buscar_posible_duplicado(&previos, &pred, None) {
                lote.casos[idx].posible_duplicado = Some(dup);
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

pub async fn preparar_lote_masivo(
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
    let _cap = obtener_capacidad_planilla(&archivo_limpio)?;
    let (_, _, defensor) = leer_archivo_completo(&archivo_limpio)?;

    let lista_archivos: Vec<ArchivoMasivoInput> = archivos
        .unwrap_or_default()
        .into_iter()
        .filter(|a| !a.contenido_b64.trim().is_empty())
        .collect();

    let (fragmentos, fuente_nombre) = if !lista_archivos.is_empty() {
        let mut todos_fragmentos = Vec::new();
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
            todos_fragmentos.extend(segmentar_casos_hibrido(&texto_bruto).await);
        }
        if let Some(txt) = texto_directo.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            todos_fragmentos.extend(segmentar_casos_hibrido(txt).await);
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
        (todos_fragmentos, etiqueta)
    } else {
        let (texto_bruto, fuente_nombre) = extraer_texto_fuente(
            texto_directo.as_deref(),
            archivo_nombre.as_deref(),
            archivo_b64.as_deref(),
        )?;
        let fragmentos = segmentar_casos_hibrido(&texto_bruto).await;
        (fragmentos, fuente_nombre)
    };
    if fragmentos.is_empty() {
        return Err("No se detectaron casos válidos en el texto o documentos proporcionados.".to_string());
    }

    let lote_id = nuevo_id("lote");
    let casos: Vec<CasoMasivo> = fragmentos
        .into_iter()
        .enumerate()
        .map(|(idx, frag)| CasoMasivo {
            id: format!("{}-c{}", lote_id, idx + 1),
            indice: idx,
            texto_original: frag,
            estado: "pendiente".to_string(),
            archivo_destino: archivo_limpio.clone(),
            ..Default::default()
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
    guardar_lote_en(&ruta_lote_activo(), &lote)?;
    Ok(lote)
}

async fn ejecutar_workers_sobre_lote(
    app: &tauri::AppHandle,
    reevaluar_pendientes: bool,
) -> Result<LoteMasivo, String> {
    let mut lote = {
        let _guard = BLOQUEO_LOTE.lock().unwrap_or_else(|e| e.into_inner());
        cargar_lote_en(&ruta_lote_activo())
            .ok_or_else(|| "No hay un lote masivo preparado para procesar.".to_string())?
    };

    let (existentes, _, defensor_planilla) = leer_archivo_completo(&lote.archivo_destino)?;
    if !defensor_planilla.trim().is_empty() {
        lote.defensor = defensor_planilla;
    }

    let def_owned = if lote.defensor.trim().is_empty() {
        None
    } else {
        Some(lote.defensor.clone())
    };
    let ctx = tokio::task::spawn_blocking(move || {
        Arc::new(preparar_contexto_extraccion_defensor(def_owned.as_deref()))
    })
    .await
    .map_err(|e| format!("Error preparando contexto de extracción: {}", e))?;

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
        guardar_lote_en(&ruta_lote_activo(), &lote)?;
    }

    if indices_objetivo.is_empty() {
        ordenar_y_contar_lote(&mut lote);
        let _ = app.emit(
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
        return Ok(lote);
    }

    let lote_shared = Arc::new(tokio::sync::Mutex::new(lote));
    let sem = Arc::new(Semaphore::new(MAX_CONCURRENCIA_MASIVO));
    let existentes_arc = Arc::new(existentes);
    let mut handles = Vec::with_capacity(indices_objetivo.len());

    for idx in indices_objetivo {
        let sem_c = sem.clone();
        let ctx_c = ctx.clone();
        let lote_c = lote_shared.clone();
        let ex_c = existentes_arc.clone();
        let app_c = app.clone();

        let texto_caso = {
            let guard = lote_c.lock().await;
            guard.casos[idx].texto_original.clone()
        };

        handles.push(tokio::spawn(async move {
            let Ok(_permit) = sem_c.acquire().await else {
                return;
            };
            let resultado = extraer_con_backoff(&texto_caso, &ctx_c).await;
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
                    let _ = guardar_lote_en(&ruta_lote_activo(), &g);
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
            let _ = app_c.emit("masivo://progreso", evento);
        }));
    }

    for h in handles {
        let _ = h.await;
    }

    let mut lote_final = lote_shared.lock().await.clone();
    let (procesados, por_revisar, falta_info, errores) = ordenar_y_contar_lote(&mut lote_final);
    {
        let _guard = BLOQUEO_LOTE.lock().unwrap_or_else(|e| e.into_inner());
        guardar_lote_en(&ruta_lote_activo(), &lote_final)?;
    }
    let _ = app.emit(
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

    Ok(lote_final)
}

pub async fn procesar_lote_masivo(app: tauri::AppHandle) -> Result<LoteMasivo, String> {
    ejecutar_workers_sobre_lote(&app, false).await
}

pub async fn reevaluar_pendientes_masivo(app: tauri::AppHandle) -> Result<LoteMasivo, String> {
    ejecutar_workers_sobre_lote(&app, true).await
}

pub fn enviar_caso_masivo(
    caso_id: &str,
    datos_finales: AudienciaInput,
    comentario_usuario: Option<String>,
    permitir_duplicado: bool,
) -> Result<ResultadoEnvioMasivo, String> {
    validar_audiencia(&datos_finales, true)?;
    let _guard = BLOQUEO_LOTE.lock().unwrap_or_else(|e| e.into_inner());
    let mut lote = cargar_lote_en(&ruta_lote_activo())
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
    let cap_antes = obtener_capacidad_planilla(&archivo_dest)?;
    if cap_antes.disponibles == 0 {
        return Err(
            "La planilla alcanzó su límite máximo de 100 registros. Elige o crea otra planilla."
                .to_string(),
        );
    }

    let totales = guardar_nueva_audiencia(&archivo_dest, &datos_finales, permitir_duplicado)?;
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
            c.texto_original.clone(),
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
    guardar_lote_en(&ruta_lote_activo(), &lote)?;
    let capacidad = obtener_capacidad_planilla(&archivo_dest)?;
    Ok(ResultadoEnvioMasivo {
        lote,
        totales,
        capacidad,
    })
}

pub fn rechazar_caso_masivo(
    caso_id: &str,
    comentario_usuario: Option<String>,
) -> Result<LoteMasivo, String> {
    let _guard = BLOQUEO_LOTE.lock().unwrap_or_else(|e| e.into_inner());
    let mut lote = cargar_lote_en(&ruta_lote_activo())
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
            c.texto_original.clone(),
            c.prediccion.clone().unwrap_or_default(),
            c.prediccion_local.clone(),
            if lote.defensor.trim().is_empty() {
                None
            } else {
                Some(lote.defensor.clone())
            },
        )
    };
    let _ = registrar_descarte_falta_info(
        &texto,
        &pred,
        def_opt.as_deref(),
        pred_loc.as_ref(),
        comentario_usuario.as_deref(),
    );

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
    guardar_lote_en(&ruta_lote_activo(), &lote)?;
    Ok(lote)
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

    let (texto, pred_opt, raw_llm, reglas_iny, heur_apl, pred_loc, def_opt) = {
        let c = &lote.casos[idx];
        (
            c.texto_original.clone(),
            c.prediccion.clone(),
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

    let com_limpio = comentario_usuario
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    // Refuerza la extracción correcta y guarda cualquier criterio escrito por el usuario en
    // memoria_ia.json sin escribir fila duplicada en Excel ni marcar el caso como falta_info.
    if let Some(pred) = pred_opt.as_ref() {
        if !texto.trim().is_empty() {
            if let Some(ruta_mem) = ruta_memoria_override {
                let _ = registrar_resultado_con_rl_en(
                    ruta_mem,
                    &texto,
                    pred,
                    pred,
                    "test",
                    "test-model",
                    &reglas_iny,
                    def_opt.as_deref(),
                    pred_loc.as_ref(),
                    raw_llm.as_ref(),
                    &heur_apl,
                    com_limpio.as_deref(),
                );
            } else {
                let _ = registrar_resultado_ia_rl(
                    &texto,
                    pred,
                    pred,
                    &reglas_iny,
                    def_opt.as_deref(),
                    pred_loc.as_ref(),
                    raw_llm.as_ref(),
                    &heur_apl,
                    com_limpio.as_deref(),
                );
            }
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

pub fn confirmar_duplicado_caso_masivo(
    caso_id: &str,
    comentario_usuario: Option<String>,
) -> Result<LoteMasivo, String> {
    let _guard = BLOQUEO_LOTE.lock().unwrap_or_else(|e| e.into_inner());
    confirmar_duplicado_caso_en(&ruta_lote_activo(), None, caso_id, comentario_usuario)
}

pub fn editar_recien_enviado_masivo(
    caso_id: &str,
    datos_finales: AudienciaInput,
    comentario_usuario: Option<String>,
    permitir_duplicado: bool,
) -> Result<ResultadoEnvioMasivo, String> {
    validar_audiencia(&datos_finales, true)?;
    let _guard = BLOQUEO_LOTE.lock().unwrap_or_else(|e| e.into_inner());
    let mut lote = cargar_lote_en(&ruta_lote_activo())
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

    let (totales, nueva_huella) = actualizar_audiencia_por_huella(
        &archivo_dest,
        &huella_actual,
        &datos_finales,
        permitir_duplicado,
    )?;

    let (texto_caso, pred_ant, _raw_llm, reglas_iny, _heur_apl, pred_loc, def_opt) = {
        let c = &lote.casos[idx];
        (
            c.texto_original.clone(),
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
    guardar_lote_en(&ruta_lote_activo(), &lote)?;
    let capacidad = obtener_capacidad_planilla(&archivo_dest)?;
    Ok(ResultadoEnvioMasivo {
        lote,
        totales,
        capacidad,
    })
}

pub fn deshacer_envio_masivo(caso_id: &str) -> Result<ResultadoEnvioMasivo, String> {
    let _guard = BLOQUEO_LOTE.lock().unwrap_or_else(|e| e.into_inner());
    let mut lote = cargar_lote_en(&ruta_lote_activo())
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

    let totales = eliminar_registro_por_huella(&archivo_dest, &huella_actual)?;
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
    guardar_lote_en(&ruta_lote_activo(), &lote)?;
    let capacidad = obtener_capacidad_planilla(&archivo_dest)?;
    Ok(ResultadoEnvioMasivo {
        lote,
        totales,
        capacidad,
    })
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
        assert_eq!(mem.aciertos, 1);
        assert!(mem.correcciones.is_empty());
        assert_eq!(mem.ejemplos_aciertos.len(), 1);
        assert!(
            mem.hechos_semanticos
                .iter()
                .any(|h| h.contenido.contains("Siempre viene duplicada en las actas del despacho")),
            "El comentario al confirmar duplicado debe guardarse en memoria_ia.json"
        );
        assert!(
            mem.calibrador_confianza.muestras_suficiencia <= 1,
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
}
