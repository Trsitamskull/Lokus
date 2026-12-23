use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use chrono::{Datelike, Local, NaiveDate};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::aprendizaje::{
    cargar_memoria_local_snapshot, formatear_contexto_prompt_con_detalle_para_defensor,
    formatear_playbook_y_hechos_para_prompt, heuristica_activa_para_defensor,
    memoria_base_embebida, observacion_contiene_reprogramacion_futura,
    preferencias_efectivas_con_base_para_defensor, quitar_tildes,
    registrar_telemetria_extraccion_en, AnalisisCorreccionIa, CorreccionIa, LoteConsolidacion,
    MemoriaAprendizaje, PrediccionLocalResumen, PreferenciasEstilo, ResultadoConsolidacionIa,
};
use crate::config::{cargar_settings, guardar_settings, AppSettings};
use crate::estadistica_ia::{
    evaluar_confianza_y_suficiencia_con_verif, juzgados_base,
    resolver_alias_exacto_validado_con_base_para_defensor,
    resolver_alias_validado_con_base_para_defensor, resolver_hora_con_prior,
    seleccionar_candidatos_prompt_con_base_para_defensor, texto_contiene_indicio_fecha,
    texto_contiene_indicio_hora, texto_contiene_indicio_juzgado,
    texto_contiene_indicio_juzgado_especifico, texto_contiene_indicio_tipo_especifico_base,
    CandidatosPrompt, MotorEstadisticoLocal, VerificacionExtraccion,
};
use crate::excel::cargar_priors_actuales;
use crate::models::{
    es_solo_sigla_corta_juzgado, extraer_numeros_radicado, extraer_siglas_cortas_juzgado,
    mapear_motivo_a_indice, normalizar_clave_catalogo, normalizar_clave_defensor,
    normalizar_texto_sin_tildes, texto_indica_instalacion_efectiva, texto_indica_no_instalacion,
    AudienciaInput, IndicePriorsExcel, MOTIVOS_LABELS, TIPOS_AUDIENCIA,
};
use crate::patrones_abreviacion::{
    resolver_abreviacion_exacta_unica_en_texto, sigla_desnuda_sin_calificador_en_texto,
};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AiAudienciaOutput {
    pub radicado: String,
    pub tipo_audiencia: String,
    pub tipo_otra: String,
    pub fecha: String,
    pub hora: String,
    pub minuto: String,
    pub juzgado: String,
    pub se_realizo: String,
    pub motivo: String,
    pub observaciones: String,
    #[serde(default)]
    pub reglas_inyectadas: Vec<String>,
    #[serde(default)]
    pub ejemplos_inyectados: Vec<String>,
    #[serde(default)]
    pub prediccion_local: Option<PrediccionLocalResumen>,
    #[serde(default)]
    pub raw_llm: Option<AudienciaInput>,
    #[serde(default)]
    pub heuristicas_aplicadas: Vec<String>,
    #[serde(default)]
    pub confianza_global: f64,
    #[serde(default)]
    pub confianza_por_campo: BTreeMap<String, f64>,
    #[serde(default)]
    pub campos_baja_confianza: Vec<String>,
    #[serde(default)]
    pub prob_subible: f64,
    #[serde(default)]
    pub banda_triaje: String,
    #[serde(default)]
    pub pregunta_falta_info: String,
    #[serde(default)]
    pub verificado_100: bool,
    #[serde(default)]
    pub banda_confianza: String,
    #[serde(default)]
    pub razones_incertidumbre: Vec<String>,
}

fn http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(45))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

fn formatear_error_red(proveedor: &str, err: reqwest::Error, timeout_secs: u64) -> String {
    let sin_url = err.without_url();
    if sin_url.is_timeout() {
        format!(
            "Tiempo de espera agotado al consultar {} ({}s). Intente nuevamente.",
            proveedor, timeout_secs
        )
    } else if sin_url.is_connect() {
        format!(
            "No se pudo conectar con {}. Verifique su conexión a internet.",
            proveedor
        )
    } else {
        format!("Error de conexión con {}: {}", proveedor, sin_url)
    }
}

pub fn normalizar_fecha_ia(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() {
        return String::new();
    }

    // %d y %m en chrono también aceptan 1 dígito ("5/8/2025")
    for fmt in ["%d/%m/%Y", "%Y-%m-%d", "%d-%m-%Y", "%Y/%m/%d", "%d/%m/%y", "%d-%m-%y"] {
        if let Ok(fecha) = NaiveDate::parse_from_str(s, fmt) {
            return fecha.format("%d/%m/%Y").to_string();
        }
    }

    s.to_string()
}

fn normalizar_hora_minuto_ia(raw_hora: &str, raw_minuto: &str) -> (String, String) {
    let h_str = raw_hora.trim();
    let m_str = raw_minuto.trim();
    if h_str.is_empty() && m_str.is_empty() {
        return (String::new(), String::new());
    }

    let Ok(h) = h_str.parse::<u32>() else {
        return (String::new(), String::new());
    };
    if h > 23 {
        return (String::new(), String::new());
    }

    let m = if m_str.is_empty() {
        0
    } else {
        match m_str.parse::<u32>() {
            Ok(val) if val <= 59 => val,
            _ => return (String::new(), String::new()),
        }
    };

    (format!("{:02}", h), format!("{:02}", m))
}

#[cfg(test)]
fn expandir_abreviaciones_y_compacto(texto: &str, current_year: i32) -> String {
    let hoy_ref = NaiveDate::from_ymd_opt(current_year, 6, 15)
        .unwrap_or_else(|| Local::now().date_naive());
    expandir_abreviaciones_y_compacto_en_fecha(texto, hoy_ref)
}

fn expandir_abreviaciones_y_compacto_en_fecha(texto: &str, hoy: NaiveDate) -> String {
    let mut out = texto.to_string();

    let reemplazos = [
        // Nota de legacy-python: 'CTO' NO se expande porque puede ser Circuito o Conocimiento
        (r"(?i)\bFRACSA\b", "Fracasó"),
        (r"(?i)\bFRACASA\b", "Fracasó"),
        (r"(?i)\bFRCASA\b", "Fracasó"),
        (r"(?i)\bDEPACHO\b", "Despacho"),
        (r"(?i)\bDESPCHO\b", "Despacho"),
        (r"(?i)\bCONOCIEMIENTO\b", "Conocimiento"),
        (r"(?i)\bVALLEDUPARA\b", "Valledupar"),
        (r"(?i)\bSOLCITO\b", "Solicitó"),
        (r"(?i)\bREPRGRAMACION\b", "Reprogramación"),
        (r"(?i)\bAPALZAMIENTO\b", "Aplazamiento"),
        (r"(?i)\bDILIGNCIA\b", "Diligencia"),
        (r"(?i)\bDOILIGENCA\b", "Diligencia"),
        (r"(?i)\bEZADO\b", "Especializado"),
        (r"(?i)\bEZADA\b", "Especializada"),
        (r"(?i)\bGRAVADO\b", "Agravado"),
        (r"(?i)\bAGRVADO\b", "Agravado"),
        (r"(?i)\bREEMPLAZDAO\b", "Reemplazado"),
        (r"(?i)\bREPROGRAMARA\b", "Reprogramará"),
        (r"(?i)\bAUDIEN\b", "Audiencia"),
        (r"(?i)\bHUBICARSE\b", "Ubicarse"),
        (r"(?i)\bTESTI\b", "Testigos"),
        (r"(?i)\bPREPARATOR\b", "Preparatoria"),
        (r"(?i)\bPREPARATORI\b", "Preparatoria"),
        (r"(?i)\bINSTLO\b", "Instaló"),
        (r"(?i)\bGENDA\b", "Agenda"),
        (r"(?i)\bCONTINUCION\b", "Continuación"),
        (r"(?i)\bNO CONEXION\b", "No se pudo establecer conexión"),
        (
            r"(?i)\bPROBLEMAS DE CONEXION\b",
            "Se presentaron problemas técnicos de conexión",
        ),
        (
            r"(?i)\bAMBOS DESPACHOS EN AUDIENCIA\b",
            "Ambos despachos estaban ocupados en otras audiencias",
        ),
        (
            r"(?i)\bERROR EN LA GENDA\b",
            "Error en la agenda del despacho",
        ),
        (r"(?i)\bSE REPROGRAMA\b", "Se reprogramó la audiencia"),
        (
            r"(?i)\bSERA REPROGRAMADA\b",
            "La audiencia será reprogramada",
        ),
        (r"(?i)\bSIN NOVEDAD\b", "Se realizó sin novedad"),
        (r"(?i)\bSE EFECTUO\b", "Se efectuó correctamente"),
        (r"(?i)\bEMP\b", "elementos materiales probatorios"),
    ];

    for (pat, rep) in reemplazos {
        if let Ok(re) = Regex::new(pat) {
            out = re.replace_all(&out, rep).to_string();
        }
    }

    out = normalizar_se_fijo_contextual(&out);

    // Formatos de hora con puntuación irregular ("HORA. 12:00", "HORA; 8:00", "HORA: 2.30")
    if let Ok(re_hora) = Regex::new(r"(?i)\bHORA\s*[.;:]\s*(\d{1,2})\s*[.:]\s*(\d{2})\b") {
        out = re_hora.replace_all(&out, "HORA: $1:$2").to_string();
    }

    // Fechas compactas tipo "JUNIO 24.-" o "DICIEMBRE 15.-" (respetando Año: YYYY y cruce enero/diciembre)
    let anio_etiquetado = Regex::new(r"(?i)\ba[ñn]o(?:\s+documento)?\s*:\s*(20\d{2})\b")
        .ok()
        .and_then(|re| re.captures(&out))
        .and_then(|c| c[1].parse::<i32>().ok())
        .filter(|y| (2018..=2050).contains(y));
    if let Ok(re_fecha) = Regex::new(
        r"(?i)\b(ENERO|FEBRERO|MARZO|ABRIL|MAYO|JUNIO|JULIO|AGOSTO|SEPTIEMBRE|OCTUBRE|NOVIEMBRE|DICIEMBRE)\s+(\d{1,2})\.-",
    ) {
        out = re_fecha
            .replace_all(&out, |caps: &regex::Captures| {
                let mes = caps[1].to_lowercase();
                let dia = &caps[2];
                let anio_inferido = anio_etiquetado.unwrap_or_else(|| {
                    if hoy.month() == 1 && mes == "diciembre" {
                        hoy.year() - 1
                    } else {
                        hoy.year()
                    }
                });
                format!("{} de {} de {}", dia, mes, anio_inferido)
            })
            .to_string();
    }

    out
}

fn normalizar_se_fijo_contextual(texto: &str) -> String {
    static RE_SE_FIJO: OnceLock<Option<Regex>> = OnceLock::new();
    let Some(re) = RE_SE_FIJO
        .get_or_init(|| Regex::new(r"(?i)\b(no\s+)?se\s+fij[oó]\b").ok())
        .as_ref()
    else {
        return texto.to_string();
    };
    let mut out = String::with_capacity(texto.len() + 16);
    let mut last = 0usize;
    for caps in re.captures_iter(texto) {
        let Some(m) = caps.get(0) else {
            continue;
        };
        out.push_str(&texto[last..m.start()]);
        if caps.get(1).is_some() {
            out.push_str("no se fijó");
            last = m.end();
            continue;
        }
        let resto_raw = texto[m.end()..].trim_start();
        let pref_norm = normalizar_texto_sin_tildes(
            &resto_raw.chars().take(48).collect::<String>(),
        );
        let es_objeto_realizacion = [
            "sentencia",
            "fallo",
            "lectura",
            "audiencia",
            "juicio",
            "continuacion",
            "su continuacion",
            "fecha de lectura",
            "fecha para lectura",
            "fecha para continuar",
            "fecha de audiencia",
            "fecha de juicio",
        ]
        .iter()
        .any(|p| pref_norm.starts_with(p));
        let rep = if pref_norm.starts_with("nueva fecha") || es_objeto_realizacion {
            "Se fijó"
        } else if let Some(despues_para) = pref_norm.strip_prefix("para ") {
            if [
                "lectura",
                "continuar",
                "continuacion",
                "sentencia",
                "fallo",
                "juicio",
                "audiencia",
            ]
            .iter()
            .any(|p| despues_para.starts_with(p))
            {
                "Se fijó"
            } else {
                "Se fijó nueva fecha"
            }
        } else if resto_raw.is_empty()
            || resto_raw.starts_with(|c: char| {
                matches!(c, '.' | ',' | ';' | ':' | ')') || c.is_ascii_digit()
            })
            || pref_norm.starts_with("el ")
            || pref_norm.starts_with("dia ")
            || pref_norm.starts_with("fecha")
        {
            "Se fijó nueva fecha"
        } else {
            "Se fijó"
        };
        out.push_str(rep);
        last = m.end();
    }
    out.push_str(&texto[last..]);
    out
}

fn detectar_defensor_confianza(texto_lower: &str) -> bool {
    let indicadores = [
        "defensor de confianza",
        "abogado contractual",
        "abogado privado",
        "defensor privado",
        "abogado del procesado",
        "defensor de confianza inasistente",
        "abogado contractual inasistente",
        "defensor confianza inasistente",
        "inasistente defensor de confianza",
        "inasistente abogado contractual",
        "def confianza",
        "def. confianza",
        "def de confianza",
        "defensor confianza",
    ];
    indicadores.iter().any(|ind| texto_lower.contains(ind))
}

fn detectar_primera_persona_defensor_publico(texto_norm: &str) -> bool {
    let patrones = [
        "solicite",
        "pedi",
        "solicito",
        "pido",
        "solicire",
        "no pude",
        "no he tenido",
        "no logre",
        "me fue imposible",
        "no he logrado",
        "no habia podido",
        "realice conexion",
    ];
    patrones.iter().any(|p| texto_norm.contains(p))
}

fn inferir_motivos(texto_original: &str) -> (String, Vec<String>) {
    let texto_norm = quitar_tildes(&texto_original.to_lowercase());
    let es_confianza = detectar_defensor_confianza(&texto_norm);
    let es_primera_persona = detectar_primera_persona_defensor_publico(&texto_norm);

    let frases_motivos: &[(&str, &str)] = &[
        // Juez (mayor prioridad en problemas del despacho)
        ("el juez entro en periodo de vacaciones", "Juez"),
        ("vacaciones", "Juez"),
        ("no habian nombrado titular de despacho", "Juez"),
        ("titular de despacho", "Juez"),
        ("juez no comparecio", "Juez"),
        ("ausencia del juez", "Juez"),
        ("juzgado cerrado", "Juez"),
        ("juez en comision", "Juez"),
        ("despacho en otra audiencia", "Juez"),
        ("depacho en otra audiencia", "Juez"),
        ("estar el despacho en audiencia", "Juez"),
        ("fracsa por estar el despacho", "Juez"),
        ("fracasa por estar el despacho", "Juez"),
        ("ambos despachos en audiencia", "Juez"),
        ("ambos despachos en otra audiencia", "Juez"),
        ("juez en capacitacion", "Juez"),
        ("juez en ca'pacitacion", "Juez"),
        ("juez en ca´pacitacion", "Juez"),
        ("juez de permiso", "Juez"),
        ("juez de ermiso", "Juez"),
        ("jueces en cese de actividades", "Juez"),
        ("cese de actividades", "Juez"),
        ("error en la agenda", "Juez"),
        ("no notificaron al procesado", "Juez"),
        ("no han podido notificar al procesado", "Juez"),
        ("no se ha podido notificar al procesado", "Juez"),
        ("no se notifico al procesado", "Juez"),
        ("falta de notificacion al procesado", "Juez"),
        // Fiscalía
        ("la fiscal no se conecto", "Fiscalía"),
        ("fiscal no se conecto", "Fiscalía"),
        ("no haber fiscal designado", "Fiscalía"),
        ("fiscal de permiso", "Fiscalía"),
        ("estar fiscal de permiso", "Fiscalía"),
        ("estar el fiscal de permiso", "Fiscalía"),
        ("fiscal en otra audiencia", "Fiscalía"),
        ("estar flia en otra audiencia", "Fiscalía"),
        ("flia en otra audiencia", "Fiscalía"),
        ("solicitud de flia", "Fiscalía"),
        ("solicitud de la flia", "Fiscalía"),
        ("no conexion de flia", "Fiscalía"),
        ("flia no se conecto", "Fiscalía"),
        ("por apelacion de flia", "Fiscalía"),
        ("fiscal fue reemplazad", "Fiscalía"),
        ("fiscal fue reemplazdao", "Fiscalía"),
        ("no conocer la carpeta", "Fiscalía"),
        ("por solicitud de la fiscalia", "Fiscalía"),
        ("solicitud de fiscalia", "Fiscalía"),
        ("solicitud de la fiscalia", "Fiscalía"),
        ("fiscalia no comparecio", "Fiscalía"),
        ("la fiscalia solicito reprogramacion", "Fiscalía"),
        ("fiscal solicito reprogramacion", "Fiscalía"),
        ("fiscalia solicito reprogramacion", "Fiscalía"),
        ("la fiscal no vino", "Fiscalía"),
        ("fiscal no vino", "Fiscalía"),
        ("la fiscal no asistio", "Fiscalía"),
        ("fiscal no asistio", "Fiscalía"),
        ("ausencia de la fiscal", "Fiscalía"),
        ("ausencia del fiscal", "Fiscalía"),
        ("posible preacuerdo", "Fiscalía"),
        // Defensor Confianza (abogado contractual / privado)
        ("defensor de confianza no comparecio", "Defensor Confianza"),
        ("abogado no comparecio", "Defensor Confianza"),
        ("abogado contractual no comparecio", "Defensor Confianza"),
        ("abogado contractual no se presento", "Defensor Confianza"),
        ("abogado contractual ausente", "Defensor Confianza"),
        ("defensor de confianza ausente", "Defensor Confianza"),
        ("inasistencia del defensor de confianza", "Defensor Confianza"),
        ("inasistencia del abogado contractual", "Defensor Confianza"),
        ("inasistencia del abogado", "Defensor Confianza"),
        ("defensor de confianza solicito", "Defensor Confianza"),
        ("defensor de confianza solicita", "Defensor Confianza"),
        ("abogado contractual solicito", "Defensor Confianza"),
        ("abogado contractual pidio", "Defensor Confianza"),
        ("abogado solicito reprogramacion", "Defensor Confianza"),
        ("el abogado privado solicito", "Defensor Confianza"),
        ("el abogado no se presento", "Defensor Confianza"),
        ("el abogado del procesado no comparecio", "Defensor Confianza"),
        ("falta del defensor de confianza", "Defensor Confianza"),
        ("falta del abogado contractual", "Defensor Confianza"),
        ("ausencia de defensor de confianza", "Defensor Confianza"),
        ("ausencia de abogado contractual", "Defensor Confianza"),
        ("defensor privado no comparecio", "Defensor Confianza"),
        ("abogado privado no comparecio", "Defensor Confianza"),
        ("solicitud del abogado contractual", "Defensor Confianza"),
        ("defensor de confianza inasistente", "Defensor Confianza"),
        ("abogado contractual inasistente", "Defensor Confianza"),
        ("defensor confianza inasistente", "Defensor Confianza"),
        ("inasistente defensor de confianza", "Defensor Confianza"),
        ("inasistente abogado contractual", "Defensor Confianza"),
        ("defensor de confianza", "Defensor Confianza"),
        ("abogado contractual", "Defensor Confianza"),
        ("abogado privado", "Defensor Confianza"),
        ("def. confianza", "Defensor Confianza"),
        ("def confianza", "Defensor Confianza"),
        ("def de confianza", "Defensor Confianza"),
        ("defensor confianza", "Defensor Confianza"),
        // Defensor Público (incluye primera persona del defensor)
        ("defensor publico no comparecio", "Defensor Público"),
        ("inasistencia del defensor publico", "Defensor Público"),
        ("defensor publico solicito", "Defensor Público"),
        ("solicite reprogram", "Defensor Público"),
        ("solicire reprogram", "Defensor Público"),
        ("solicito reprogram", "Defensor Público"),
        ("solicito la reprogram", "Defensor Público"),
        ("pedi reprogram", "Defensor Público"),
        ("pedi la reprogram", "Defensor Público"),
        ("pido reprogram", "Defensor Público"),
        ("pido la reprogram", "Defensor Público"),
        ("pedi aplazamiento", "Defensor Público"),
        ("no pude contactar", "Defensor Público"),
        ("no he tenido contacto", "Defensor Público"),
        ("no habia tenido contacto con el procesado", "Defensor Público"),
        ("no he logrado contactar", "Defensor Público"),
        ("me fue imposible", "Defensor Público"),
        ("no logre comunicarme", "Defensor Público"),
        ("realice conexion virtual", "Defensor Público"),
        // Usuario / Procesado
        ("procesado no comparecio", "Usuario"),
        ("usuario no se presento", "Usuario"),
        ("procesado ausente", "Usuario"),
        ("problemas tecnicos", "Usuario"),
        ("fallas de conectividad", "Usuario"),
        // INPEC
        ("inpec no traslado", "INPEC"),
        ("problemas de traslado", "INPEC"),
        ("inpec reporto", "INPEC"),
        ("inpec", "INPEC"),
        // Víctima
        ("victima no comparecio", "Víctima"),
        ("ausencia de la victima", "Víctima"),
        // ICBF
        ("icbf no comparecio", "ICBF"),
        ("representante icbf ausente", "ICBF"),
        ("icbf", "ICBF"),
    ];

    let mut encontrados: Vec<String> = Vec::new();
    for (frase, motivo) in frases_motivos {
        if texto_norm.contains(frase) && !encontrados.contains(&motivo.to_string()) {
            encontrados.push(motivo.to_string());
        }
    }

    // Patrones genéricos de reprogramación que se reasignan según el contexto (de legacy-python)
    let frases_genericas = [
        "solicita reprogramacion",
        "solicito la reprogramacion",
        "reprogramacion solicitada",
        "solicito reprogramar",
    ];
    if encontrados.is_empty() && frases_genericas.iter().any(|f| texto_norm.contains(f)) {
        if es_confianza {
            encontrados.push("Defensor Confianza".to_string());
        } else if es_primera_persona {
            encontrados.push("Defensor Público".to_string());
        } else {
            encontrados.push("Usuario".to_string());
        }
    }

    if encontrados.is_empty() {
        if es_confianza {
            encontrados.push("Defensor Confianza".to_string());
        } else if es_primera_persona {
            encontrados.push("Defensor Público".to_string());
        }
    }

    if encontrados.is_empty() {
        return (String::new(), Vec::new());
    }

    // Priorizar causas principales sobre reacciones si ambas están presentes
    let causas_principales: Vec<String> = encontrados
        .iter()
        .filter(|m| {
            matches!(
                m.as_str(),
                "Juez" | "Fiscalía" | "Usuario" | "INPEC" | "Víctima" | "ICBF"
            )
        })
        .cloned()
        .collect();
    let reacciones: Vec<String> = encontrados
        .iter()
        .filter(|m| matches!(m.as_str(), "Defensor Público" | "Defensor Confianza"))
        .cloned()
        .collect();

    if !causas_principales.is_empty() && !reacciones.is_empty() {
        let principal = causas_principales[0].clone();
        let mut secundarios: Vec<String> = causas_principales[1..].to_vec();
        secundarios.extend(reacciones);
        return (principal, secundarios);
    }

    let principal = encontrados[0].clone();
    let secundarios = encontrados[1..].to_vec();
    (principal, secundarios)
}

fn mapear_tipo_audiencia_con_usuario(tipo_ia: &str, tipos_usuario: &[String]) -> (String, String) {
    let limpio_raw = limpiar_valor_opcional_vacio(tipo_ia);
    let limpio = limpio_raw.trim();
    if limpio.is_empty() {
        return (String::new(), String::new());
    }
    let norm = normalizar_clave_catalogo(limpio);
    if norm.is_empty() || norm == "otra" {
        return (String::new(), String::new());
    }

    for &oficial in &TIPOS_AUDIENCIA {
        if oficial != "Otra" && normalizar_clave_catalogo(oficial) == norm {
            return (oficial.to_string(), String::new());
        }
    }

    for usr in tipos_usuario {
        if normalizar_clave_catalogo(usr) == norm {
            return (usr.clone(), String::new());
        }
    }

    let mapeo_directo = [
        (
            "aplicacion principio de oportunidad",
            "Aplicación principio de oportunidad",
        ),
        (
            "principio de oportunidad",
            "Aplicación principio de oportunidad",
        ),
        (
            "celebracion de preacuerdo",
            "Audiencia de celebración de preacuerdo",
        ),
        (
            "continuacion de juicio oral",
            "Audiencia de continuación de juicio oral",
        ),
        (
            "continuacion juicio oral",
            "Audiencia de continuación de juicio oral",
        ),
        (
            "formulacion de acusacion",
            "Audiencia de formulación de acusación",
        ),
        ("lectura de decision", "Audiencia de lectura de decisión"),
        (
            "libertad por vencimiento de terminos",
            "Audiencia de libertad por vencimiento de términos",
        ),
        (
            "vencimiento de terminos",
            "Audiencia de libertad por vencimiento de términos",
        ),
        ("sentido de fallo", "Audiencia de sentido de fallo"),
        (
            "verificacion de allanamiento",
            "Audiencia de verificación de allanamiento a cargos",
        ),
        (
            "allanamiento a cargos",
            "Audiencia de verificación de allanamiento a cargos",
        ),
        ("alegatos de conclusion", "Alegatos de conclusión"),
        ("control de legalidad", "Audiencia de control de legalidad"),
        ("concentrada", "Audiencia concentrada"),
        ("juicio oral", "Audiencia de juicio oral"),
        ("inicia juicio", "Audiencia de juicio oral"),
        ("continua juicio", "Audiencia de juicio oral"),
        ("preliminar", "Audiencia preliminar"),
        ("preparatoria", "Audiencia preparatoria"),
        ("acusacion", "Audiencia de acusación"),
        ("conciliacion", "Audiencia de conciliación"),
        ("preclusion", "Audiencia de preclusión"),
        (
            "individualizacion de pena",
            "Audiencia de individualización de pena",
        ),
        ("imputacion", "Audiencia de imputación"),
        (
            "reparacion integral",
            "Audiencia de incidente de reparación integral",
        ),
        (
            "medidas de aseguramiento",
            "Audiencia de medidas de aseguramiento",
        ),
        (
            "medida de aseguramiento",
            "Audiencia de medidas de aseguramiento",
        ),
        ("nulidad", "Audiencia de nulidad"),
        ("prorroga", "Audiencia de prórroga"),
        ("revision de medida", "Audiencia de revisión de medida"),
        (
            "verificacion de cumplimiento",
            "Audiencia de verificación de cumplimiento",
        ),
    ];

    for (clave, oficial) in mapeo_directo {
        if norm.contains(clave) {
            return (oficial.to_string(), String::new());
        }
    }

    ("Otra".to_string(), limpio.to_string())
}

fn normalizar_clave_juzgado_flexible_con_cto(texto: &str, mantener_cto: bool) -> String {
    let base = normalizar_clave_catalogo(texto);
    if base.is_empty() {
        return base;
    }
    let tokens_raw: Vec<&str> = base.split_whitespace().collect();
    let tiene_calificador_mpal = tokens_raw
        .iter()
        .any(|t| matches!(*t, "penal" | "promiscuo"));
    let mut out: Vec<String> = Vec::with_capacity(tokens_raw.len() + 2);
    for &tok in &tokens_raw {
        if tok.chars().all(|c| c.is_ascii_digit()) {
            let sin_ceros = tok.trim_start_matches('0');
            out.push(if sin_ceros.is_empty() {
                "0".to_string()
            } else {
                sin_ceros.to_string()
            });
        } else if tok == "mpal" && tiene_calificador_mpal {
            out.push("municipal".to_string());
        } else if tok == "cto" && !mantener_cto {
            if out.last().map(String::as_str) != Some("del") {
                out.push("del".to_string());
            }
            out.push("circuito".to_string());
        } else if tok == "funciones" {
            out.push("funcion".to_string());
        } else {
            out.push(tok.to_string());
        }
    }
    out.join(" ")
}

fn normalizar_juzgado_catalogo_con_cto(
    juzgado_ia: &str,
    juzgados_usuario: &[String],
    mantener_cto: bool,
) -> String {
    let limpio = limpiar_valor_opcional_vacio(juzgado_ia);
    if limpio.is_empty() {
        return String::new();
    }
    let norm = normalizar_clave_catalogo(&limpio);
    if norm.is_empty() || norm == "otra" {
        return String::new();
    }
    if let Some(usr) = juzgados_usuario
        .iter()
        .find(|j| normalizar_clave_catalogo(j) == norm)
    {
        return usr.clone();
    }
    if let Some(oficial) = juzgados_base()
        .iter()
        .find(|j| normalizar_clave_catalogo(j) == norm)
    {
        return oficial.clone();
    }
    let norm_flex = normalizar_clave_juzgado_flexible_con_cto(&limpio, mantener_cto);
    if !norm_flex.is_empty() {
        if let Some(usr) = juzgados_usuario
            .iter()
            .find(|j| normalizar_clave_juzgado_flexible_con_cto(j, mantener_cto) == norm_flex)
        {
            return usr.clone();
        }
        if let Some(oficial) = juzgados_base()
            .iter()
            .find(|j| normalizar_clave_juzgado_flexible_con_cto(j, mantener_cto) == norm_flex)
        {
            return oficial.clone();
        }
    }
    limpio
}

fn normalizar_juzgado_catalogo(juzgado_ia: &str, juzgados_usuario: &[String]) -> String {
    normalizar_juzgado_catalogo_con_cto(juzgado_ia, juzgados_usuario, true)
}

fn extraer_fechas_reprogramacion(texto: &str) -> String {
    let patrones = [
        r"(?i)reprogram(?:ad[oa]?|ar)\s+para\s+el?\s+d[íi]a\s+(\d{1,2}\s+de\s+[a-záéíóú]+(?:\s+de\s+\d{4})?)",
        r"(?i)reprogram(?:ad[oa]?|ar)\s+para\s+el?\s+(\d{1,2}\s+de\s+[a-záéíóú]+(?:\s+de\s+\d{4})?)",
        r"(?i)nueva\s+fecha[:\s]+(\d{1,2}/\d{1,2}/\d{2,4})",
        r"(?i)se\s+fij[óo]\s+(?:nueva\s+fecha\s+)?para\s+el?\s+(\d{1,2}\s+de\s+[a-záéíóú]+(?:\s+de\s+\d{4})?)",
    ];
    let mut halladas: Vec<String> = Vec::new();
    for pat in patrones {
        if let Ok(re) = Regex::new(pat) {
            for caps in re.captures_iter(texto) {
                if let Some(m) = caps.get(1) {
                    let f = m.as_str().trim().to_string();
                    if !f.is_empty() && !halladas.contains(&f) {
                        halladas.push(f);
                    }
                }
            }
        }
    }
    halladas.join(", ")
}

fn re_ningun_motivo_contextual() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)(?:motivo(?:\s*\([^)]*\))?\s*[:\-]\s*(?:ningun[oa]|n/?a|no\s+aplica)\b|\bsin\s+motivo\s+de\s+(?:aplazamiento|suspensi[oó]n)\b)",
        )
        .ok()
    })
    .as_ref()
}

fn detectar_dice_ningun_motivo(texto_lower: &str) -> bool {
    re_ningun_motivo_contextual().is_some_and(|re| re.is_match(texto_lower))
}

#[cfg(test)]
fn detectar_patron_fracaso_contextual(texto_lower: &str) -> bool {
    detectar_patron_fracaso_con_preferencias(texto_lower, &PreferenciasEstilo::default())
}

fn detectar_patron_fracaso_con_preferencias(
    texto_lower: &str,
    pref: &PreferenciasEstilo,
) -> bool {
    let texto_norm = quitar_tildes(texto_lower);

    // Negación explícita de instalación ("no se instaló", "no pudo ser instalada", "sin instalarse")
    // indica inequívocamente que la audiencia NO se realizó.
    if texto_indica_no_instalacion(&texto_norm) {
        return true;
    }

    // Si la audiencia efectivamente se instaló/inició (sin negación como "no se instaló")
    // y luego se reprogramó/suspendió, respetamos el criterio aprendido del defensor si prefiere SI.
    let hubo_instalacion = texto_indica_instalacion_efectiva(&texto_norm);
    if hubo_instalacion {
        let denom_inst =
            (pref.instalada_reprogramada_si_alpha + pref.instalada_reprogramada_si_beta).max(1.0);
        let p_instalada_si = pref.instalada_reprogramada_si_alpha / denom_inst;
        if p_instalada_si >= 0.50 {
            return false;
        }
    }

    let patrones_fracaso = [
        "se reprogramo",
        "sera reprogramada",
        "se reprograma",
        "reprogramacion",
        "reprgramacion",
        "solicito reprogramacion",
        "pide reprogramacion",
        "solicita aplazamiento",
        "apalzamiento",
        "se aplaza",
        "sera aplazada",
        "se suspende",
        "suspendida",
        "nueva fecha",
        "se fijo nueva fecha",
        "se fija nueva fecha",
        "se fija fecha de reprogramacion",
        "fracsa",
        "fracasa",
        "no se realizo",
        "no se hizo",
    ];

    if patrones_fracaso.iter().any(|p| texto_norm.contains(p))
        || (texto_norm.contains("fracaso")
            && !texto_norm.contains("no fracaso")
            && !texto_norm.contains("sin fracaso"))
    {
        return true;
    }

    // "se fija" ambiguo es adaptable estadísticamente según PreferenciasEstilo:
    // si el defensor suele marcarlo como realización/continuación, su probabilidad baja de 0.45.
    if texto_norm.contains("se fija") || texto_norm.contains("se fijo") {
        let senales_realizacion = [
            "se realizo",
            "se efectuo",
            "se llevo a cabo",
            "se emitio sentido de fallo",
            "se dio lectura",
            "se fija lectura",
            "se fijo lectura",
            "para lectura",
            "para continuar",
            "sin novedad",
        ];
        if !hubo_instalacion && !senales_realizacion.iter().any(|s| texto_norm.contains(s)) {
            let denom =
                (pref.se_fija_aplazamiento_alpha + pref.se_fija_aplazamiento_beta).max(1.0);
            let p_aplaza = pref.se_fija_aplazamiento_alpha / denom;
            if p_aplaza >= 0.45 {
                return true;
            }
        }
    }

    false
}

pub fn limpiar_valor_opcional_vacio(raw: &str) -> String {
    let limpio = raw.trim();
    if limpio.is_empty() {
        return String::new();
    }
    if limpio
        .chars()
        .all(|c| matches!(c, '-' | '–' | '—' | '.' | '_' | '/'))
    {
        return String::new();
    }
    let norm = normalizar_texto_sin_tildes(limpio);
    if norm.is_empty()
        || matches!(
            norm.as_str(),
            "no especificado"
                | "no especificada"
                | "no aplica"
                | "n a"
                | "na"
                | "ninguno"
                | "ninguna"
                | "ningun"
                | "sin especificar"
                | "sin informacion"
                | "sin datos"
                | "sin dato"
                | "desconocido"
                | "desconocida"
                | "no mencionado"
                | "no mencionada"
                | "no indica"
                | "no se indica"
                | "no se menciona"
                | "no se especifica"
                | "no disponible"
                | "no consta"
                | "por definir"
                | "no registra"
                | "sin registro"
                | "sin hora"
                | "sin fecha"
                | "sin juzgado"
                | "sin tipo"
                | "sin motivo"
                | "sin radicado"
                | "sin observaciones"
                | "sin observaciones adicionales"
                | "ninguna observacion"
                | "s n"
                | "s i"
                | "n r"
                | "vacio"
                | "vacia"
                | "null"
                | "none"
                | "empty"
        )
    {
        String::new()
    } else {
        limpio.to_string()
    }
}

fn limpiar_observacion_vacia(obs: String) -> String {
    limpiar_valor_opcional_vacio(&obs)
}

fn es_relleno_sin_radicado(s: &str) -> bool {
    let norm = normalizar_texto_sin_tildes(s);
    matches!(
        norm.as_str(),
        "" | "sin radicado"
            | "no radicado"
            | "no hay radicado"
            | "no registra radicado"
            | "no indica radicado"
            | "sin numero de radicado"
            | "sin numero"
            | "no registra"
            | "no menciona"
            | "no especificado"
            | "no especifica"
            | "no aplica"
            | "no tiene"
            | "no disponible"
            | "ninguno"
            | "por definir"
            | "por asignar"
            | "pendiente"
            | "n a"
            | "n/a"
            | "na"
    )
}

/// Limpia sufijos/prefijos o paréntesis de relleno como `" - Sin radicado"` o `"(sin radicado)"`
/// sin descartar el o los nombres de procesados que acompañen al campo.
fn limpiar_ruido_sin_radicado(valor: &str) -> String {
    static RE_PAREN_RUIDO: OnceLock<Regex> = OnceLock::new();
    let re_paren = RE_PAREN_RUIDO.get_or_init(|| {
        Regex::new(
            r"(?i)\s*[\(\[]\s*(?:sin\s+radicado|no\s+(?:hay|registra|indica)\s+radicado|no\s+radicado|sin\s+n[uú]mero(?:\s+de\s+radicado)?|no\s+aplica|n/?a)\s*[\)\]]\s*",
        )
        .expect("regex paren ruido radicado")
    });

    let sin_paren = re_paren.replace_all(valor.trim(), " ");
    let limpio = sin_paren.split_whitespace().collect::<Vec<_>>().join(" ");
    let base = limpiar_valor_opcional_vacio(&limpio);
    if base.is_empty() || es_relleno_sin_radicado(&base) {
        return String::new();
    }

    let partes: Vec<&str> = base
        .split(" - ")
        .flat_map(|seg| seg.split(" – "))
        .flat_map(|seg| seg.split(" — "))
        .map(str::trim)
        .filter(|seg| !seg.is_empty() && !es_relleno_sin_radicado(seg))
        .collect();

    if partes.is_empty() {
        return String::new();
    }

    let unido = partes.join(" - ");
    limpiar_valor_opcional_vacio(&unido)
}

fn recortar_delimitador_procesado(candidato: &str) -> String {
    static RE_DELIM: OnceLock<Regex> = OnceLock::new();
    let re_delim = RE_DELIM.get_or_init(|| {
        Regex::new(
            r"(?i)(?:\s+-\s+\d|(?:^|[\s,])(?:radicado|rad\.?|cui|spo|nunc|juzgado|despacho|juez|fiscal(?:ia|ía)?|fecha|hora|audiencia|tipo\s+de\s+audiencia|motivo|causal|se\s+realiz[oó]|no\s+se\s+realiz[oó]|observaci[oó]n(?:es)?|delito|punible|reprogram\w*|aplaz\w*|suspend\w*|no\s+comparec\w*|no\s+asist\w*|ausente|defensor(?:a)?|inpec|icbf|v[ií]ctima)\b)",
        )
        .expect("regex delim procesado")
    });

    let recortado = match re_delim.find(candidato) {
        Some(m) => &candidato[..m.start()],
        None => candidato,
    };

    recortado
        .trim_matches(|c: char| {
            c.is_whitespace() || matches!(c, ',' | ';' | ':' | '.' | '-' | '–' | '—' | '|')
        })
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn es_nombre_procesado_valido(candidato: &str) -> bool {
    let limpio = candidato.trim();
    if limpio.is_empty() || limpio.len() > 140 {
        return false;
    }
    let norm = normalizar_texto_sin_tildes(limpio);
    if es_relleno_sin_radicado(&norm) {
        return false;
    }

    let prefijos_invalidos = [
        "no ",
        "sin ",
        "por ",
        "ningun",
        "desconocid",
        "juzgado",
        "juez",
        "fiscal",
        "defensor",
        "inpec",
        "icbf",
        "victima",
        "audiencia",
        "solicita",
        "apla",
        "reprogr",
        "ausent",
        "comparec",
        "asisti",
        "el ",
        "la ",
        "los ",
        "las ",
    ];
    if prefijos_invalidos.iter().any(|p| norm == p.trim() || norm.starts_with(p)) {
        return false;
    }
    if norm.contains("no comparecio")
        || norm.contains("no asistio")
        || norm.contains("no se conecto")
    {
        return false;
    }

    let palabras_alfa = limpio
        .split_whitespace()
        .filter(|w| {
            let letras = w.chars().filter(|c| c.is_alphabetic()).count();
            letras >= 2 || (letras == 1 && w.len() == 1 && matches!(w.to_ascii_lowercase().as_str(), "y" | "e"))
        })
        .filter(|w| !matches!(w.to_ascii_lowercase().as_str(), "y" | "e" | "de" | "del" | "la" | "las" | "los"))
        .count();

    palabras_alfa >= 2
}

/// Respaldo determinista cuando el texto no trae número de radicado pero sí etiqueta
/// explícita con uno o varios nombres de procesados (y el LLM devolvió `radicado` vacío).
fn extraer_procesados_sin_radicado(texto: &str) -> Option<String> {
    static RE_ETIQUETA: OnceLock<Regex> = OnceLock::new();
    static RE_CONTRA: OnceLock<Regex> = OnceLock::new();

    let re_etiqueta = RE_ETIQUETA.get_or_init(|| {
        Regex::new(
            r"(?im)(?:^|[\n\r.;,|\-–—])\s*(?:procesad[oa]s?|imputad[oa]s?|acusad[oa]s?|indiciad[oa]s?|sindicad[oa]s?|condenad[oa]s?|detenid[oa]s?|capturad[oa]s?|usuari[oa]s?|en\s+contra\s+de)\s*:\s*([^\n\r.;|]+)",
        )
        .expect("regex etiqueta procesados")
    });

    for caps in re_etiqueta.captures_iter(texto) {
        if let Some(m) = caps.get(1) {
            let candidato = recortar_delimitador_procesado(m.as_str());
            if es_nombre_procesado_valido(&candidato) {
                return Some(candidato);
            }
        }
    }

    let re_contra = RE_CONTRA.get_or_init(|| {
        Regex::new(
            r"(?m)(?:^|[\s.;,])(?:en\s+)?contra\s+(?:de\s+)?([A-ZÁÉÍÓÚÑ][A-Za-zÁÉÍÓÚáéíóúÑñ]+(?:\s+(?:y|e|de|del|la|las|los|[A-ZÁÉÍÓÚÑ][A-Za-zÁÉÍÓÚáéíóúÑñ]+)){1,10})",
        )
        .expect("regex contra procesados")
    });

    for caps in re_contra.captures_iter(texto) {
        if let Some(m) = caps.get(1) {
            let candidato = recortar_delimitador_procesado(m.as_str());
            if es_nombre_procesado_valido(&candidato) {
                return Some(candidato);
            }
        }
    }

    None
}

fn formatear_candidatos_prompt(cands: Option<&CandidatosPrompt>) -> String {
    let Some(c) = cands else {
        return String::new();
    };
    let mut bloques: Vec<String> = Vec::new();
    if let Some(ref proc_hab) = c.radicado_vinculado {
        let mut extras: Vec<String> = Vec::new();
        if !proc_hab.procesado_habitual.trim().is_empty() {
            extras.push(format!("procesado={:?}", proc_hab.procesado_habitual.trim()));
        }
        extras.push(format!("juzgado_habitual={:?}", proc_hab.juzgado_habitual));
        extras.push(format!("tipo_habitual={:?}", proc_hab.tipo_habitual));
        if !proc_hab.ultima_fecha.trim().is_empty() {
            extras.push(format!(
                "última={} ({}, {})",
                proc_hab.ultima_fecha.trim(),
                proc_hab.ultima_tipo.trim(),
                proc_hab.ultima_realizada.trim()
            ));
        }
        bloques.push(format!(
            "- Proceso conocido en memoria por radicado (freq={}, radicado={:?}, {}). Úsalo como referencia para procesado/tipo; NO rellenes 'juzgado' desde aquí si el texto actual no menciona ningún despacho ni sigla.",
            proc_hab.frecuencia,
            proc_hab.radicado_completo,
            extras.join(", ")
        ));
    }
    if !c.siglas_resueltas.is_empty() {
        let pares: Vec<String> = c
            .siglas_resueltas
            .iter()
            .map(|(sigla, juzgado)| format!("{} => {}", sigla.to_uppercase(), juzgado))
            .collect();
        bloques.push(format!(
            "- Siglas habituales de este defensor (Mapa de Conexiones): {}",
            pares.join(" | ")
        ));
    }
    if !c.patrones_inferidos.is_empty() {
        let pares: Vec<String> = c
            .patrones_inferidos
            .iter()
            .map(|p| {
                format!(
                    "{} => {} (patrón '{}' [{}/{}], campo={})",
                    p.abreviacion_detectada,
                    p.expansion_sugerida,
                    p.patron_entrada,
                    p.ejemplos_distintos,
                    p.total_instancias,
                    p.campo
                )
            })
            .collect();
        bloques.push(format!(
            "- Abreviaciones inferidas por patrón consistente del defensor (sugerencia suave; úsala solo si el texto no contradice ciudad/contexto ni añade calificadores explícitos como CTO/Circuito/Conocimiento/Especializado/Promiscuo): {}",
            pares.join(" | ")
        ));
    }
    if !c.juzgados_top.is_empty() {
        bloques.push(format!(
            "- Juzgados candidatos más probables (úsalos SOLO para normalizar si el texto SÍ nombra o abrevia un juzgado; PROHIBIDO inventarlos si el texto no menciona despacho): {}",
            c.juzgados_top.join(" | ")
        ));
    }
    if !c.tipos_top.is_empty() {
        bloques.push(format!(
            "- Tipos de audiencia candidatos del catálogo: {}",
            c.tipos_top.join(" | ")
        ));
    }
    if bloques.is_empty() {
        String::new()
    } else {
        format!(
            "\nCANDIDATOS ESTADÍSTICOS LOCALES (PRIOR DE PLANILLAS):\n{}\n",
            bloques.join("\n")
        )
    }
}

fn construir_catalogo_tipos_para_prompt(tipos_usuario: &[String]) -> String {
    let mut vistos: Vec<String> = Vec::new();
    let mut claves: std::collections::HashSet<String> = std::collections::HashSet::new();
    for &t in &TIPOS_AUDIENCIA {
        if t == "Otra" {
            continue;
        }
        let k = normalizar_clave_catalogo(t);
        if claves.insert(k) {
            vistos.push(format!("- {}", t));
        }
    }
    let mut personalizados: Vec<String> = Vec::new();
    for t in tipos_usuario {
        let limpio = t.split_whitespace().collect::<Vec<_>>().join(" ");
        let k = normalizar_clave_catalogo(&limpio);
        if !k.is_empty() && k != "otra" && claves.insert(k) {
            personalizados.push(format!("- {}", limpio));
        }
    }
    if !personalizados.is_empty() {
        vistos.push("Tipos personalizados guardados por el usuario:".to_string());
        vistos.extend(personalizados);
    }
    vistos.join("\n")
}

#[allow(dead_code)]
fn construir_prompt(
    texto_preprocesado: &str,
    current_year: i32,
    contexto_aprendizaje: &str,
) -> String {
    construir_prompt_con_candidatos(texto_preprocesado, current_year, contexto_aprendizaje, None)
}

#[allow(dead_code)]
fn construir_prompt_con_candidatos(
    texto_preprocesado: &str,
    current_year: i32,
    contexto_aprendizaje: &str,
    candidatos: Option<&CandidatosPrompt>,
) -> String {
    construir_prompt_con_candidatos_y_catalogo(
        texto_preprocesado,
        current_year,
        contexto_aprendizaje,
        candidatos,
        &[],
    )
}

fn construir_prompt_con_candidatos_y_catalogo(
    texto_preprocesado: &str,
    current_year: i32,
    contexto_aprendizaje: &str,
    candidatos: Option<&CandidatosPrompt>,
    tipos_usuario: &[String],
) -> String {
    construir_prompt_con_candidatos_y_resumenes(
        texto_preprocesado,
        current_year,
        contexto_aprendizaje,
        candidatos,
        tipos_usuario,
        None,
        None,
    )
}

#[inline]
fn prob_preferencia(alpha: f64, beta: f64) -> f64 {
    alpha / (alpha + beta).max(1.0)
}

fn construir_politica_observaciones_prompt(pref: &PreferenciasEstilo) -> String {
    let p_reprog = prob_preferencia(
        pref.incluir_reprogramacion_alpha,
        pref.incluir_reprogramacion_beta,
    );
    let p_causas = prob_preferencia(
        pref.incluir_causas_secundarias_alpha,
        pref.incluir_causas_secundarias_beta,
    );
    let p_inst_si = prob_preferencia(
        pref.instalada_reprogramada_si_alpha,
        pref.instalada_reprogramada_si_beta,
    );
    let mut lineas = vec![
        "   - Resume de forma concisa el resultado real de la audiencia y su causa principal (o \"\" si no hay detalles).".to_string(),
    ];
    if p_reprog < 0.45 {
        lineas.push(
            "   - PROHIBIDO INCLUIR FECHAS FUTURAS / REPROGRAMACIÓN (política aprendida del usuario): omite por completo la nueva fecha/hora de aplazamiento y evita frases como \"nueva fecha por auto\", \"se reprogramará para...\" o \"reprogramada para...\"; limítate al resultado y causa actual."
                .to_string(),
        );
    } else {
        lineas.push(
            "   - Incluye fechas de reprogramación o incidencias técnicas cuando el texto las reporte."
                .to_string(),
        );
    }
    if p_causas < 0.45 {
        lineas.push("   - Omite causas secundarias colaterales; conserva solo el motivo principal.".to_string());
    }
    if p_inst_si >= 0.50 {
        lineas.push(
            "   - Criterio aprendido de realización: si la audiencia efectivamente se instaló o desarrolló y luego se suspendió/continuó, marca \"se_realizo\": \"SI\"."
                .to_string(),
        );
    }
    lineas.join("\n")
}

fn construir_system_prompt_extraccion(
    tipos_usuario: &[String],
    top_juzgados_defensor: &[(String, u32)],
    resumen_general: Option<&str>,
    resumen_defensor: Option<&str>,
    hechos_semanticos: &[String],
    pref_efectiva: &PreferenciasEstilo,
) -> String {
    let catalogo_tipos = construir_catalogo_tipos_para_prompt(tipos_usuario);
    let politica_obs = construir_politica_observaciones_prompt(pref_efectiva);
    let bloque_top_juzgados = if top_juzgados_defensor.is_empty() {
        String::new()
    } else {
        // Sin contadores volátiles ({} usos) para mantener estable el prefix cache entre audiencias
        let lista: Vec<String> = top_juzgados_defensor
            .iter()
            .take(20)
            .map(|(j, _freq)| format!("- {}", j))
            .collect();
        format!(
            "\nDESPACHOS MÁS FRECUENTES DE ESTE DEFENSOR (solo para normalizar siglas/nombres cuando el texto SÍ mencione un juzgado; PROHIBIDO elegir alguno si el texto no menciona juzgado):\n{}\n",
            lista.join("\n")
        )
    };
    let mut bloque_resumenes = String::new();
    if let Some(rg) = resumen_general.map(str::trim).filter(|s| !s.is_empty()) {
        bloque_resumenes.push_str(&format!(
            "\nCRITERIOS GENERALES CONSOLIDADOS (TRANSVERSALES):\n{}\n",
            rg
        ));
    }
    if let Some(rd) = resumen_defensor.map(str::trim).filter(|s| !s.is_empty()) {
        bloque_resumenes.push_str(&format!(
            "\nPLAYBOOK / PERFIL SINTÉTICO DEL DEFENSOR:\n{}\n",
            rd
        ));
    }
    let hechos_limpios: Vec<String> = hechos_semanticos
        .iter()
        .map(|h| h.trim())
        .filter(|h| !h.is_empty())
        .map(|h| format!("- {}", h))
        .collect();
    if !hechos_limpios.is_empty() {
        bloque_resumenes.push_str(&format!(
            "\nHECHOS SEMÁNTICOS APRENDIDOS (MEMORIA VERIFICADA DEL ÁMBITO — TIENEN PRIORIDAD SOBRE CONVENCIONES GENERALES):\n{}\n",
            hechos_limpios.join("\n")
        ));
    }

    format!(
        r#"Eres un asistente jurídico experto en audiencias judiciales en Colombia, optimizado con memoria y patrones reales por defensor público.
Analiza el texto recibido (en estilo ESTRUCTURADO descriptivo o COMPACTO telegráfico) y devuelve ÚNICAMENTE un objeto JSON válido con esta estructura exacta:

{{
  "analisis_breve": "1-2 frases breves identificando: procesado(s) vs despacho/fiscal, si se instaló o aplazó, y causa raíz vs reacción",
  "radicado": "NOMBRE_PROCESADO - NÚMERO_RADICADO (si hay ambos), solo el/los NOMBRE(S) DEL/LOS PROCESADO(S) si NO hay radicado, o solo el NÚMERO_RADICADO si no hay nombre (solo \"\" si no aparece ninguno)",
  "tipo_audiencia": "Nombre exacto del catálogo de tipos de audiencia si corresponde, o el nombre real si es distinto (o \"\" si no se menciona)",
  "fecha": "DD/MM/YYYY (o \"\" si no se menciona)",
  "hora": "HH (formato 24 horas de 2 dígitos, ej: 08, 14, o \"\" si no se menciona hora)",
  "minuto": "MM (2 dígitos, ej: 00, 30, o \"\" si no se menciona hora)",
  "juzgado": "Nombre del juzgado o despacho judicial (o \"\" si no se menciona)",
  "se_realizo": "SI o NO (o \"\" si el texto no permite determinarlo)",
  "motivo": "Si se_realizo es NO, elegir SOLO UNO entre: Juez, Fiscalía, Usuario, INPEC, Víctima, ICBF, Defensor Confianza, Defensor Público. Si es SI, dejar \"\"",
  "observaciones": "Resumen breve y profesional del resultado, causa e incidencias pertinentes según la política activa (o \"\" si no hay detalles adicionales)",
  "confianza_llm": 0.92,
  "campos_dudosos": [],
  "posible_falta_info": false,
  "pregunta_falta_info": ""
}}

CATÁLOGO COMPLETO DE TIPOS DE AUDIENCIA DEL FORMULARIO (elige el nombre EXACTO cuando coincida, o "" si el texto no indica tipo):
{catalogo_tipos}

REGLAS DE EXTRACCIÓN (PREFIJO BASE; SI UN HECHO, PLAYBOOK O CRITERIO DEL DEFENSOR INDICA LO CONTRARIO, OBEDECE AL CRITERIO DEL DEFENSOR):
1. CAMPOS OPCIONALES AUSENTES:
   - Si un dato opcional (`tipo_audiencia`, `juzgado`, `fecha`, `hora`, `minuto`, `observaciones`) NO aparece en el texto, devuelve SIEMPRE cadena vacía `""`. Nunca escribas textos de relleno como "No especificado", "N/A", "Ninguno" ni "Sin datos".
2. RADICADO Y PROCESADO:
   - Busca números largos (19 a 23 dígitos, ej: "200016001075202255547") o formatos cortos ("2024-00236", "2019-00542").
   - Si hay ambos (nombre y radicado), devuélvelos juntos en `"radicado"` como `"NOMBRE - RADICADO"`.
   - Si NO hay número de radicado pero SÍ aparece uno o varios nombres de procesados/imputados/acusados/indiciados/usuarios, escribe ese nombre o todos los nombres en `"radicado"` (ej: `"JUAN PEREZ"`). Nunca añadas textos como `"Sin radicado"`.
   - Nunca pongas el nombre del Defensor Público, juez o fiscal en `"radicado"`.
3. FECHA Y HORA MILITAR (24h):
   - Convierte cualquier fecha ("24 de junio", "JUNIO 24") a DD/MM/YYYY usando el año de referencia indicado por el usuario si no aparece año en el texto.
   - Convierte horas PM a formato 24h ("09:30 am" -> hora: "09", minuto: "30"; "2:30 PM" -> hora: "14", minuto: "30"). Si no hay hora, deja "hora": "" y "minuto": "".
4. TIPOS DE AUDIENCIA (CONVENCIÓN BASE REVOCABLE POR DEFENSOR):
   - Salvo que los criterios/ejemplos del defensor pidan un nombre más específico (ej. "continuación de juicio oral" o "formulación de acusación"), usa por defecto: "INICIA JUICIO"/"CONTINUA JUICIO" -> "Audiencia de juicio oral", "ACUSACION" -> "Audiencia de acusación", "PREPARATORIA" -> "Audiencia preparatoria".
   - Si corresponde a uno del CATÁLOGO COMPLETO anterior, devuélvelo con su nombre exacto (incluyendo tildes). Si es un tipo distinto no listado arriba, escribe su nombre real (nunca escribas "Otra").
5. REALIZACIÓN Y JERARQUÍA DE MOTIVOS (CONVENCIÓN BASE REVOCABLE POR DEFENSOR):
   - Por defecto, salvo que el defensor indique otro criterio: suele ser `"se_realizo": "NO"` cuando indica aplazamiento/suspensión/reprogramación/fracaso, y `"SI"` (`"motivo": ""`) cuando indica realización con normalidad, emisión de fallo o práctica efectiva de prueba aunque luego se fije continuación.
   - Si "se_realizo" es "NO", usa EXCLUSIVAMENTE uno de estos 8 valores en "motivo" (nunca frases descriptivas): Juez, Fiscalía, Defensor Público, Defensor Confianza, Usuario, INPEC, Víctima, ICBF.
   - Si concurren una causa principal (ej. Fiscalía no se conectó) y una reacción del defensor ("por eso solicité reprogramar"), el "motivo" principal por defecto es la causa externa ("Fiscalía") y la reacción va a "observaciones".
   - En abreviaciones telegráficas judiciales colombianas, "FLIA" significa "Fiscalía" (NO "familia"); "F <N>" / "F <N> EZADA" indica la Fiscalía número <N> (no es el juzgado).
6. JUZGADOS Y ABREVIACIONES:
   - PROHIBIDO INVENTAR JUZGADO: si el texto no menciona explícitamente un juzgado, tribunal, despacho numerado o sigla de despacho (ej. J3PCA, J2PM), devuelve SIEMPRE `"juzgado": ""`. Nunca copies un juzgado desde la lista de frecuentes ni desde el historial.
   - Para abreviaciones ambiguas como "CTO" / "Cto" o PCTO: si el historial o hechos del defensor enseñan una expansión específica para ese defensor, aplícala; de lo contrario conserva la abreviación original tal cual ("Juzgado 3 Cto Penal").
7. INCERTIDUMBRE Y POSIBLE FALTA DE INFORMACIÓN:
   - `confianza_llm`: número entre 0.0 y 1.0 estimando tu certeza global real.
   - `campos_dudosos`: nombres de campos con ambigüedad o baja certeza (`"radicado"`, `"tipo"`, `"fecha"`, `"hora"`, `"juzgado"`, `"realizada"`, `"motivo"`, `"observaciones"`).
   - `posible_falta_info`: `true` si el texto luce incompleto, cortado, es un borrador ("pendiente", "por verificar") o faltan datos mínimos (procesado/radicado, resultado SI/NO o motivo cuando fracasó); si todo lo esencial está claro, `false`.
   - `pregunta_falta_info`: pregunta breve y directa al usuario solo cuando `posible_falta_info` es `true` (ej. "No indica si la audiencia se realizó o se aplazó; ¿completar o descartar?"); si no, `""`.
8. OBSERVACIONES (POLÍTICA ACTIVA):
{politica_obs}{bloque_top_juzgados}{bloque_resumenes}"#
    )
}

fn instruccion_fecha_referencia_actual(hoy: NaiveDate) -> String {
    let anio = hoy.year();
    let mes = hoy.month();
    let fecha_iso = hoy.format("%Y-%m-%d");
    let regla_mes = if mes == 1 {
        format!(
            "Como hoy es enero de {anio}, si una audiencia ya celebrada solo indica día y mes sin año (rango mes anterior a mes actual): usa {prev} si corresponde a diciembre, o {anio} si corresponde a enero (y usa {anio} como referencia general).",
            prev = anio - 1
        )
    } else {
        format!(
            "Como hoy es el mes {mes:02} de {anio}, si una audiencia ya celebrada solo indica día y mes sin año (rango mes anterior a mes actual), asigna el año actual {anio}."
        )
    };
    format!(
        "Fecha actual del sistema: {fecha_iso} (año actual {anio}). Si el texto o el encabezado del documento indica un año explícito, respétalo siempre; si omite el año, aplica esta regla: {regla_mes} No confundas una fecha futura de reprogramación en observaciones con la fecha real de la audiencia."
    )
}

fn construir_prompt_usuario_extraccion_con_fecha(
    texto_preprocesado: &str,
    hoy: NaiveDate,
    contexto_aprendizaje: &str,
    candidatos: Option<&CandidatosPrompt>,
) -> String {
    let current_year = hoy.year();
    let regla_fecha = instruccion_fecha_referencia_actual(hoy);
    let seccion_candidatos = formatear_candidatos_prompt(candidatos);
    let seccion_aprendizaje = if contexto_aprendizaje.trim().is_empty() {
        String::new()
    } else {
        format!("\n{}\n", contexto_aprendizaje.trim())
    };
    format!(
        "Año de referencia si el texto omite el año: {current_year}\n{regla_fecha}\n{seccion_candidatos}{seccion_aprendizaje}\nTEXTO A ANALIZAR:\n\"\"\"\n{texto_preprocesado}\n\"\"\""
    )
}

fn construir_prompt_usuario_extraccion(
    texto_preprocesado: &str,
    current_year: i32,
    contexto_aprendizaje: &str,
    candidatos: Option<&CandidatosPrompt>,
) -> String {
    let hoy = NaiveDate::from_ymd_opt(current_year, 6, 15)
        .unwrap_or_else(|| Local::now().date_naive());
    construir_prompt_usuario_extraccion_con_fecha(
        texto_preprocesado,
        hoy,
        contexto_aprendizaje,
        candidatos,
    )
}

#[allow(dead_code)]
fn construir_prompt_con_candidatos_y_resumenes(
    texto_preprocesado: &str,
    current_year: i32,
    contexto_aprendizaje: &str,
    candidatos: Option<&CandidatosPrompt>,
    tipos_usuario: &[String],
    resumen_general: Option<&str>,
    resumen_defensor: Option<&str>,
) -> String {
    let sys = construir_system_prompt_extraccion(
        tipos_usuario,
        &[],
        resumen_general,
        resumen_defensor,
        &[],
        &PreferenciasEstilo::default(),
    );
    let usr = construir_prompt_usuario_extraccion(
        texto_preprocesado,
        current_year,
        contexto_aprendizaje,
        candidatos,
    );
    format!("{sys}\n\n{usr}")
}

pub(crate) fn esquema_extraccion_audiencia_openai() -> Value {
    json!({
        "type": "json_schema",
        "json_schema": {
            "name": "audiencia_judicial",
            "strict": true,
            "schema": {
                "type": "object",
                "properties": {
                    "analisis_breve": {
                        "type": "string",
                        "description": "Razonamiento breve (1-2 frases): procesado(s) vs despacho/fiscal, si se instaló o aplazó, y causa raíz vs reacción."
                    },
                    "radicado": {
                        "type": "string",
                        "description": "NOMBRE_PROCESADO - NÚMERO_RADICADO si hay ambos; si no hay radicado pero sí uno o varios nombres de procesados, solo los nombres; o solo el radicado si no hay nombre."
                    },
                    "tipo_audiencia": { "type": "string" },
                    "fecha": { "type": "string" },
                    "hora": { "type": "string" },
                    "minuto": { "type": "string" },
                    "juzgado": { "type": "string" },
                    "se_realizo": { "type": "string", "enum": ["SI", "NO", ""] },
                    "motivo": {
                        "type": "string",
                        "enum": [
                            "",
                            "Juez",
                            "Fiscalía",
                            "Usuario",
                            "INPEC",
                            "Víctima",
                            "ICBF",
                            "Defensor Confianza",
                            "Defensor Público"
                        ]
                    },
                    "observaciones": { "type": "string" },
                    "confianza_llm": { "type": "number" },
                    "campos_dudosos": {
                        "type": "array",
                        "items": { "type": "string" }
                    },
                    "posible_falta_info": { "type": "boolean" },
                    "pregunta_falta_info": { "type": "string" }
                },
                "required": [
                    "analisis_breve",
                    "radicado",
                    "tipo_audiencia",
                    "fecha",
                    "hora",
                    "minuto",
                    "juzgado",
                    "se_realizo",
                    "motivo",
                    "observaciones",
                    "confianza_llm",
                    "campos_dudosos",
                    "posible_falta_info",
                    "pregunta_falta_info"
                ],
                "additionalProperties": false
            }
        }
    })
}

pub(crate) fn esquema_extraccion_audiencia_gemini() -> Value {
    json!({
        "type": "OBJECT",
        "properties": {
            "analisis_breve": {
                "type": "STRING",
                "description": "Razonamiento breve (1-2 frases): procesado(s) vs despacho/fiscal, si se instaló o aplazó, y causa raíz vs reacción."
            },
            "radicado": {
                "type": "STRING",
                "description": "NOMBRE_PROCESADO - NÚMERO_RADICADO si hay ambos; si no hay radicado pero sí uno o varios nombres de procesados, solo los nombres; o solo el radicado si no hay nombre."
            },
            "tipo_audiencia": { "type": "STRING" },
            "fecha": { "type": "STRING" },
            "hora": { "type": "STRING" },
            "minuto": { "type": "STRING" },
            "juzgado": { "type": "STRING" },
            "se_realizo": { "type": "STRING", "enum": ["SI", "NO", ""] },
            "motivo": {
                "type": "STRING",
                "enum": [
                    "",
                    "Juez",
                    "Fiscalía",
                    "Usuario",
                    "INPEC",
                    "Víctima",
                    "ICBF",
                    "Defensor Confianza",
                    "Defensor Público"
                ]
            },
            "observaciones": { "type": "STRING" },
            "confianza_llm": { "type": "NUMBER" },
            "campos_dudosos": {
                "type": "ARRAY",
                "items": { "type": "STRING" }
            },
            "posible_falta_info": { "type": "BOOLEAN" },
            "pregunta_falta_info": { "type": "STRING" }
        },
        "required": [
            "analisis_breve",
            "radicado",
            "tipo_audiencia",
            "fecha",
            "hora",
            "minuto",
            "juzgado",
            "se_realizo",
            "motivo",
            "observaciones",
            "confianza_llm",
            "campos_dudosos",
            "posible_falta_info",
            "pregunta_falta_info"
        ]
    })
}

fn esquema_analisis_openai() -> Value {
    json!({
        "type": "json_schema",
        "json_schema": {
            "name": "analisis_correccion_ia",
            "strict": true,
            "schema": {
                "type": "object",
                "properties": {
                    "es_error_de_ia": { "type": "boolean" },
                    "tipo_error": {
                        "type": "string",
                        "enum": [
                            "abreviacion",
                            "fecha",
                            "hora",
                            "realizacion",
                            "motivo",
                            "tipo",
                            "juzgado",
                            "estilo_observaciones",
                            "otro"
                        ]
                    },
                    "regla": { "type": "string" },
                    "confianza": { "type": "number" },
                    "necesita_aclaracion": { "type": "boolean" },
                    "pregunta": { "type": "string" }
                },
                "required": [
                    "es_error_de_ia",
                    "tipo_error",
                    "regla",
                    "confianza",
                    "necesita_aclaracion",
                    "pregunta"
                ],
                "additionalProperties": false
            }
        }
    })
}

fn esquema_analisis_gemini() -> Value {
    json!({
        "type": "OBJECT",
        "properties": {
            "es_error_de_ia": { "type": "BOOLEAN" },
            "tipo_error": {
                "type": "STRING",
                "enum": [
                    "abreviacion",
                    "fecha",
                    "hora",
                    "realizacion",
                    "motivo",
                    "tipo",
                    "juzgado",
                    "estilo_observaciones",
                    "otro"
                ]
            },
            "regla": { "type": "STRING" },
            "confianza": { "type": "NUMBER" },
            "necesita_aclaracion": { "type": "BOOLEAN" },
            "pregunta": { "type": "STRING" }
        },
        "required": [
            "es_error_de_ia",
            "tipo_error",
            "regla",
            "confianza",
            "necesita_aclaracion",
            "pregunta"
        ]
    })
}

pub(crate) fn es_error_esquema_no_soportado(status: reqwest::StatusCode, msg: &str) -> bool {
    if !matches!(status.as_u16(), 400 | 422) {
        return false;
    }
    let m = msg.to_lowercase();
    m.contains("json_schema")
        || m.contains("response_format")
        || m.contains("responseschema")
        || m.contains("response_schema")
        || m.contains("schema")
        || m.contains("structured")
        || m.contains("additionalproperties")
        || m.contains("generation_config")
        || m.contains("generationconfig")
}

fn parsear_json_limpio(content: &str) -> Result<Value, serde_json::Error> {
    let trimmed = content.trim();
    if let Some(rest) = trimmed.strip_prefix("```") {
        let sin_lang = rest
            .trim_start_matches("json")
            .trim_start_matches("JSON")
            .trim();
        let limpio = sin_lang.strip_suffix("```").unwrap_or(sin_lang).trim();
        if let Ok(v) = serde_json::from_str(limpio) {
            return Ok(v);
        }
    }
    if let Ok(v) = serde_json::from_str(trimmed) {
        return Ok(v);
    }
    if let (Some(ini), Some(fin)) = (trimmed.find('{'), trimmed.rfind('}')) {
        if fin > ini {
            return serde_json::from_str(&trimmed[ini..=fin]);
        }
    }
    serde_json::from_str(trimmed)
}

const SYSTEM_PROMPT_EXTRACCION: &str =
    "Eres un extractor experto de datos de audiencias judiciales colombianas. Responde siempre en JSON válido.";
const SYSTEM_PROMPT_CONSOLIDACION: &str = "Eres un curador senior de memoria de aprendizaje para un asistente de audiencias judiciales en Colombia. Analiza únicamente la evidencia anonimizada provista (patrones transversales generales '*' y/o específicos de un defensor), nunca inventes datos ni nombres propios ni números sensibles, y devuelve exclusivamente JSON válido ajustado al esquema.";

pub(crate) fn esquema_consolidacion_openai() -> Value {
    json!({
        "type": "json_schema",
        "json_schema": {
            "name": "consolidacion_memoria_ia",
            "strict": true,
            "schema": {
                "type": "object",
                "properties": {
                    "acciones_reglas": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "tipo_accion": {
                                    "type": "string",
                                    "enum": ["fusionar", "conflicto", "sintetizar"]
                                },
                                "ids_origen": {
                                    "type": "array",
                                    "items": { "type": "string" }
                                },
                                "tipo_error": {
                                    "type": "string",
                                    "enum": [
                                        "abreviacion",
                                        "fecha",
                                        "hora",
                                        "realizacion",
                                        "motivo",
                                        "tipo",
                                        "juzgado",
                                        "estilo_observaciones",
                                        "general",
                                        "otro"
                                    ]
                                },
                                "campo_objetivo": {
                                    "type": "string",
                                    "enum": [
                                        "radicado",
                                        "tipo",
                                        "fecha",
                                        "hora",
                                        "juzgado",
                                        "realizada",
                                        "motivo",
                                        "observaciones",
                                        "general"
                                    ]
                                },
                                "regla": { "type": "string" },
                                "triggers": {
                                    "type": "array",
                                    "items": { "type": "string" }
                                },
                                "motivo": { "type": "string" },
                                "confianza": { "type": "number" }
                            },
                            "required": [
                                "tipo_accion",
                                "ids_origen",
                                "tipo_error",
                                "campo_objetivo",
                                "regla",
                                "triggers",
                                "motivo",
                                "confianza"
                            ],
                            "additionalProperties": false
                        }
                    },
                    "resumen_actualizado": { "type": "string" },
                    "acciones_playbook": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "tipo_accion": {
                                    "type": "string",
                                    "enum": ["agregar", "reforzar", "retirar"]
                                },
                                "item_id": { "type": "string" },
                                "seccion": {
                                    "type": "string",
                                    "enum": [
                                        "siglas_y_despachos",
                                        "criterios_realizada_motivo",
                                        "estilo_observaciones",
                                        "trampas_frecuentes"
                                    ]
                                },
                                "texto": { "type": "string" }
                            },
                            "required": ["tipo_accion", "item_id", "seccion", "texto"],
                            "additionalProperties": false
                        }
                    },
                    "acciones_hechos": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "tipo_accion": {
                                    "type": "string",
                                    "enum": ["agregar", "invalidar"]
                                },
                                "clave": { "type": "string" },
                                "categoria": { "type": "string" },
                                "contenido": { "type": "string" },
                                "confianza": { "type": "number" }
                            },
                            "required": ["tipo_accion", "clave", "categoria", "contenido", "confianza"],
                            "additionalProperties": false
                        }
                    },
                    "sugerencias_build": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "categoria": { "type": "string" },
                                "detalle": { "type": "string" },
                                "evidencia": { "type": "string" }
                            },
                            "required": ["categoria", "detalle", "evidencia"],
                            "additionalProperties": false
                        }
                    }
                },
                "required": [
                    "acciones_reglas",
                    "resumen_actualizado",
                    "acciones_playbook",
                    "acciones_hechos",
                    "sugerencias_build"
                ],
                "additionalProperties": false
            }
        }
    })
}

pub(crate) fn esquema_consolidacion_gemini() -> Value {
    json!({
        "type": "OBJECT",
        "properties": {
            "acciones_reglas": {
                "type": "ARRAY",
                "items": {
                    "type": "OBJECT",
                    "properties": {
                        "tipo_accion": {
                            "type": "STRING",
                            "enum": ["fusionar", "conflicto", "sintetizar"]
                        },
                        "ids_origen": {
                            "type": "ARRAY",
                            "items": { "type": "STRING" }
                        },
                        "tipo_error": {
                            "type": "STRING",
                            "enum": [
                                "abreviacion",
                                "fecha",
                                "hora",
                                "realizacion",
                                "motivo",
                                "tipo",
                                "juzgado",
                                "estilo_observaciones",
                                "general",
                                "otro"
                            ]
                        },
                        "campo_objetivo": {
                            "type": "STRING",
                            "enum": [
                                "radicado",
                                "tipo",
                                "fecha",
                                "hora",
                                "juzgado",
                                "realizada",
                                "motivo",
                                "observaciones",
                                "general"
                            ]
                        },
                        "regla": { "type": "STRING" },
                        "triggers": {
                            "type": "ARRAY",
                            "items": { "type": "STRING" }
                        },
                        "motivo": { "type": "STRING" },
                        "confianza": { "type": "NUMBER" }
                    },
                    "required": [
                        "tipo_accion",
                        "ids_origen",
                        "tipo_error",
                        "campo_objetivo",
                        "regla",
                        "triggers",
                        "motivo",
                        "confianza"
                    ]
                }
            },
            "resumen_actualizado": { "type": "STRING" },
            "acciones_playbook": {
                "type": "ARRAY",
                "items": {
                    "type": "OBJECT",
                    "properties": {
                        "tipo_accion": {
                            "type": "STRING",
                            "enum": ["agregar", "reforzar", "retirar"]
                        },
                        "item_id": { "type": "STRING" },
                        "seccion": {
                            "type": "STRING",
                            "enum": [
                                "siglas_y_despachos",
                                "criterios_realizada_motivo",
                                "estilo_observaciones",
                                "trampas_frecuentes"
                            ]
                        },
                        "texto": { "type": "STRING" }
                    },
                    "required": ["tipo_accion", "item_id", "seccion", "texto"]
                }
            },
            "acciones_hechos": {
                "type": "ARRAY",
                "items": {
                    "type": "OBJECT",
                    "properties": {
                        "tipo_accion": {
                            "type": "STRING",
                            "enum": ["agregar", "invalidar"]
                        },
                        "clave": { "type": "STRING" },
                        "categoria": { "type": "STRING" },
                        "contenido": { "type": "STRING" },
                        "confianza": { "type": "NUMBER" }
                    },
                    "required": ["tipo_accion", "clave", "categoria", "contenido", "confianza"]
                }
            },
            "sugerencias_build": {
                "type": "ARRAY",
                "items": {
                    "type": "OBJECT",
                    "properties": {
                        "categoria": { "type": "STRING" },
                        "detalle": { "type": "STRING" },
                        "evidencia": { "type": "STRING" }
                    },
                    "required": ["categoria", "detalle", "evidencia"]
                }
            }
        },
        "required": [
            "acciones_reglas",
            "resumen_actualizado",
            "acciones_playbook",
            "acciones_hechos",
            "sugerencias_build"
        ]
    })
}

fn es_error_parametro_razonamiento(status: reqwest::StatusCode, msg: &str) -> bool {
    if !matches!(status.as_u16(), 400 | 422) {
        return false;
    }
    let m = msg.to_lowercase();
    m.contains("reasoning_effort")
        || m.contains("reasoning")
        || m.contains("thinkingconfig")
        || m.contains("thinking_config")
        || m.contains("thinkingbudget")
        || m.contains("thinking_budget")
}

async fn enviar_peticion_openai(
    api_key: &str,
    model: &str,
    system_prompt: &str,
    prompt: &str,
    max_tokens: Option<u32>,
    reasoning_level: Option<&str>,
    response_format: Value,
    prompt_cache_key: Option<&str>,
) -> Result<(reqwest::StatusCode, Value), String> {
    let sys = if system_prompt.trim().is_empty() {
        SYSTEM_PROMPT_EXTRACCION
    } else {
        system_prompt
    };
    let mut body = json!({
        "model": model,
        "messages": [
            {
                "role": "system",
                "content": sys
            },
            {
                "role": "user",
                "content": prompt
            }
        ],
        "response_format": response_format
    });

    if let Some(ck) = prompt_cache_key.map(str::trim).filter(|s| !s.is_empty()) {
        body["prompt_cache_key"] = json!(ck);
    }

    if let Some(mt) = max_tokens {
        body["max_completion_tokens"] = json!(mt);
    }

    if let Some(lvl) = reasoning_level {
        let m_low = model.trim().to_lowercase();
        if m_low.starts_with("gpt-5")
            || m_low.starts_with("gpt-6")
            || m_low.starts_with("o1")
            || m_low.starts_with("o3")
            || m_low.starts_with("o4")
        {
            body["reasoning_effort"] = json!(lvl);
        }
    }

    // Modelos clásicos soportan temperature=0.1; modelos de razonamiento (gpt-5*, gpt-6*, o1, o3, o4) usan su temperatura por defecto
    if model.starts_with("gpt-4") || model.starts_with("gpt-3.5") {
        body["temperature"] = json!(0.1);
    }

    let timeout_secs: u64 = if max_tokens.unwrap_or(0) >= 4000 { 90 } else { 45 };
    let mut req = http_client()
        .post("https://api.openai.com/v1/chat/completions")
        .bearer_auth(api_key.trim())
        .json(&body);
    if timeout_secs > 45 {
        req = req.timeout(Duration::from_secs(timeout_secs));
    }
    let resp = req
        .send()
        .await
        .map_err(|e| formatear_error_red("OpenAI", e, timeout_secs))?;

    let status = resp.status();
    let json_resp: Value = resp
        .json()
        .await
        .map_err(|e| format!("Respuesta inválida de OpenAI: {}", e.without_url()))?;
    Ok((status, json_resp))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct UsoTokensProveedor {
    pub tokens_entrada: u64,
    pub tokens_cacheados: u64,
}

impl UsoTokensProveedor {
    fn acumular(&mut self, otro: UsoTokensProveedor) {
        self.tokens_entrada = self.tokens_entrada.saturating_add(otro.tokens_entrada);
        self.tokens_cacheados = self.tokens_cacheados.saturating_add(otro.tokens_cacheados);
    }
}

pub(crate) fn extraer_uso_tokens_openai(json_resp: &Value) -> UsoTokensProveedor {
    let tokens_entrada = json_resp
        .get("usage")
        .and_then(|u| u.get("prompt_tokens"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let tokens_cacheados = json_resp
        .get("usage")
        .and_then(|u| u.get("prompt_tokens_details"))
        .and_then(|d| d.get("cached_tokens"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    UsoTokensProveedor {
        tokens_entrada,
        tokens_cacheados,
    }
}

pub(crate) fn extraer_uso_tokens_gemini(json_resp: &Value) -> UsoTokensProveedor {
    let tokens_entrada = json_resp
        .get("usageMetadata")
        .and_then(|u| u.get("promptTokenCount"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let tokens_cacheados = json_resp
        .get("usageMetadata")
        .and_then(|u| u.get("cachedContentTokenCount"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    UsoTokensProveedor {
        tokens_entrada,
        tokens_cacheados,
    }
}

async fn llamar_openai(
    api_key: &str,
    model: &str,
    system_prompt: &str,
    prompt: &str,
    max_tokens: Option<u32>,
    reasoning_level: Option<&str>,
    response_schema: Option<Value>,
    prompt_cache_key: Option<&str>,
) -> Result<(Value, UsoTokensProveedor), String> {
    let formato_inicial = response_schema
        .clone()
        .unwrap_or_else(|| json!({ "type": "json_object" }));
    let mut esfuerzo_activo = reasoning_level;
    let mut cache_key_activa = prompt_cache_key;
    let (mut status, mut json_resp) = enviar_peticion_openai(
        api_key,
        model,
        system_prompt,
        prompt,
        max_tokens,
        esfuerzo_activo,
        formato_inicial.clone(),
        cache_key_activa,
    )
    .await?;

    if !status.is_success() && cache_key_activa.is_some() {
        let msg_l = json_resp["error"]["message"]
            .as_str()
            .unwrap_or("")
            .to_lowercase();
        if msg_l.contains("prompt_cache_key") || msg_l.contains("unknown parameter") {
            cache_key_activa = None;
            (status, json_resp) = enviar_peticion_openai(
                api_key,
                model,
                system_prompt,
                prompt,
                max_tokens,
                esfuerzo_activo,
                formato_inicial.clone(),
                None,
            )
            .await?;
        }
    }

    if !status.is_success() && esfuerzo_activo.is_some() {
        let msg = json_resp["error"]["message"].as_str().unwrap_or("");
        if es_error_parametro_razonamiento(status, msg) {
            esfuerzo_activo = None;
            (status, json_resp) = enviar_peticion_openai(
                api_key,
                model,
                system_prompt,
                prompt,
                max_tokens,
                None,
                formato_inicial.clone(),
                cache_key_activa,
            )
            .await?;
        }
    }

    if !status.is_success() && response_schema.is_some() {
        let msg = json_resp["error"]["message"].as_str().unwrap_or("");
        if es_error_esquema_no_soportado(status, msg) {
            (status, json_resp) = enviar_peticion_openai(
                api_key,
                model,
                system_prompt,
                prompt,
                max_tokens,
                esfuerzo_activo,
                json!({ "type": "json_object" }),
                cache_key_activa,
            )
            .await?;
        }
    }

    if !status.is_success() {
        let msg = json_resp["error"]["message"]
            .as_str()
            .unwrap_or("Error desconocido en la API de OpenAI");
        return Err(format!("OpenAI ({}): {}", status, msg));
    }

    let uso = extraer_uso_tokens_openai(&json_resp);
    let content = json_resp["choices"][0]["message"]["content"]
        .as_str()
        .ok_or_else(|| "OpenAI no devolvió contenido en la respuesta".to_string())?;

    let val = parsear_json_limpio(content)
        .map_err(|e| format!("No se pudo interpretar el JSON de OpenAI: {}", e))?;
    Ok((val, uso))
}

async fn enviar_peticion_gemini(
    api_key: &str,
    model: &str,
    system_prompt: &str,
    prompt: &str,
    max_tokens: Option<u32>,
    reasoning_level: Option<&str>,
    response_schema: Option<&Value>,
) -> Result<(reqwest::StatusCode, Value), String> {
    let modelo_limpio = model.trim().trim_start_matches("models/");
    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent",
        modelo_limpio
    );

    let mut generation_config = json!({
        "responseMimeType": "application/json",
        "temperature": 0.1
    });
    if let Some(mt) = max_tokens {
        generation_config["maxOutputTokens"] = json!(mt);
    }
    if let Some(lvl) = reasoning_level {
        if modelo_limpio.starts_with("gemini-2.5") {
            let budget = if lvl == "medium" || lvl == "high" {
                2048
            } else {
                512
            };
            generation_config["thinkingConfig"] = json!({ "thinkingBudget": budget });
        }
    }
    if let Some(schema) = response_schema {
        generation_config["responseSchema"] = schema.clone();
    }

    let mut body = json!({
        "contents": [
            {
                "parts": [
                    { "text": prompt }
                ]
            }
        ],
        "generationConfig": generation_config
    });
    if !system_prompt.trim().is_empty() {
        body["systemInstruction"] = json!({
            "parts": [
                { "text": system_prompt }
            ]
        });
    }

    let timeout_secs: u64 = if max_tokens.unwrap_or(0) >= 4000 { 90 } else { 45 };
    let mut req = http_client()
        .post(&url)
        .header("x-goog-api-key", api_key.trim())
        .json(&body);
    if timeout_secs > 45 {
        req = req.timeout(Duration::from_secs(timeout_secs));
    }
    let resp = req
        .send()
        .await
        .map_err(|e| formatear_error_red("Gemini", e, timeout_secs))?;

    let status = resp.status();
    let json_resp: Value = resp
        .json()
        .await
        .map_err(|e| format!("Respuesta inválida de Gemini: {}", e.without_url()))?;
    Ok((status, json_resp))
}

fn extraer_modelo_sugerido_gemini(msg: &str) -> Option<String> {
    let re = Regex::new(r"use models/([a-zA-Z0-9._-]+)").ok()?;
    re.captures(msg)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
}

async fn llamar_gemini(
    api_key: &str,
    model: &str,
    system_prompt: &str,
    prompt: &str,
    max_tokens: Option<u32>,
    reasoning_level: Option<&str>,
    response_schema: Option<Value>,
    persistir_modelo: bool,
) -> Result<(Value, String, UsoTokensProveedor), String> {
    let mut modelo_activo = model.trim().trim_start_matches("models/").to_string();
    let mut esfuerzo_activo = reasoning_level;
    let (mut status, mut json_resp) = enviar_peticion_gemini(
        api_key,
        &modelo_activo,
        system_prompt,
        prompt,
        max_tokens,
        esfuerzo_activo,
        response_schema.as_ref(),
    )
    .await?;

    if !status.is_success() && esfuerzo_activo.is_some() {
        let msg = json_resp["error"]["message"].as_str().unwrap_or("");
        if es_error_parametro_razonamiento(status, msg) {
            esfuerzo_activo = None;
            (status, json_resp) = enviar_peticion_gemini(
                api_key,
                &modelo_activo,
                system_prompt,
                prompt,
                max_tokens,
                None,
                response_schema.as_ref(),
            )
            .await?;
        }
    }

    // Si Google retiró el modelo para cuentas nuevas (404), usar automáticamente el modelo sugerido
    // por el propio mensaje de error de Google (o "gemini-flash-latest") y actualizar settings.json
    // únicamente cuando `persistir_modelo == true` (flujo normal, nunca en pruebas aisladas).
    if status.as_u16() == 404 {
        let msg_404 = json_resp["error"]["message"].as_str().unwrap_or("");
        let reemplazo = extraer_modelo_sugerido_gemini(msg_404)
            .unwrap_or_else(|| "gemini-flash-latest".to_string());
        if reemplazo != modelo_activo {
            if let Ok((st2, jr2)) = enviar_peticion_gemini(
                api_key,
                &reemplazo,
                system_prompt,
                prompt,
                max_tokens,
                esfuerzo_activo,
                response_schema.as_ref(),
            )
            .await
            {
                if st2.is_success()
                    || es_error_esquema_no_soportado(
                        st2,
                        jr2["error"]["message"].as_str().unwrap_or(""),
                    )
                {
                    modelo_activo = reemplazo.clone();
                    if st2.is_success() && persistir_modelo {
                        let mut cfg = cargar_settings();
                        cfg.gemini_model = reemplazo;
                        let _ = guardar_settings(&cfg);
                    }
                    status = st2;
                    json_resp = jr2;
                }
            }
        }
    }

    if !status.is_success() && response_schema.is_some() {
        let msg = json_resp["error"]["message"].as_str().unwrap_or("");
        if es_error_esquema_no_soportado(status, msg) {
            (status, json_resp) = enviar_peticion_gemini(
                api_key,
                &modelo_activo,
                system_prompt,
                prompt,
                max_tokens,
                esfuerzo_activo,
                None,
            )
            .await?;
            if status.is_success()
                && persistir_modelo
                && modelo_activo != model.trim().trim_start_matches("models/")
            {
                let mut cfg = cargar_settings();
                cfg.gemini_model = modelo_activo.clone();
                let _ = guardar_settings(&cfg);
            }
        }
    }

    if !status.is_success() {
        let msg = json_resp["error"]["message"]
            .as_str()
            .unwrap_or("Error desconocido en la API de Gemini");
        return Err(format!("Gemini ({}): {}", status, msg));
    }

    let uso = extraer_uso_tokens_gemini(&json_resp);
    let content = json_resp["candidates"][0]["content"]["parts"][0]["text"]
        .as_str()
        .ok_or_else(|| "Gemini no devolvió texto en la respuesta".to_string())?;

    let val = parsear_json_limpio(content)
        .map_err(|e| format!("No se pudo interpretar el JSON de Gemini: {}", e))?;
    Ok((val, modelo_activo, uso))
}

#[allow(clippy::too_many_arguments)]
async fn consultar_json_proveedor_con_cache_y_settings(
    prompt: &str,
    system_prompt: &str,
    max_tokens: Option<u32>,
    reasoning_level: Option<&str>,
    openai_schema: Option<Value>,
    gemini_schema: Option<Value>,
    prompt_cache_key: Option<&str>,
    settings: &AppSettings,
    persistir_modelo: bool,
) -> Result<(Value, String, UsoTokensProveedor), String> {
    if settings.provider == "gemini" {
        if settings.gemini_api_key.trim().is_empty() {
            return Err("No has configurado tu API Key de Google Gemini.".to_string());
        }
        let (val, modelo_usado, uso) = llamar_gemini(
            &settings.gemini_api_key,
            &settings.gemini_model,
            system_prompt,
            prompt,
            max_tokens,
            reasoning_level,
            gemini_schema,
            persistir_modelo,
        )
        .await?;
        Ok((val, format!("gemini:{}", modelo_usado), uso))
    } else {
        if settings.openai_api_key.trim().is_empty() {
            return Err("No has configurado tu API Key de OpenAI.".to_string());
        }
        let (val, uso) = llamar_openai(
            &settings.openai_api_key,
            &settings.openai_model,
            system_prompt,
            prompt,
            max_tokens,
            reasoning_level,
            openai_schema,
            prompt_cache_key,
        )
        .await?;
        Ok((val, format!("openai:{}", settings.openai_model.trim()), uso))
    }
}

async fn consultar_json_proveedor_con_cache(
    prompt: &str,
    system_prompt: &str,
    max_tokens: Option<u32>,
    reasoning_level: Option<&str>,
    openai_schema: Option<Value>,
    gemini_schema: Option<Value>,
    prompt_cache_key: Option<&str>,
) -> Result<(Value, String, UsoTokensProveedor), String> {
    let settings = cargar_settings();
    consultar_json_proveedor_con_cache_y_settings(
        prompt,
        system_prompt,
        max_tokens,
        reasoning_level,
        openai_schema,
        gemini_schema,
        prompt_cache_key,
        &settings,
        true,
    )
    .await
}

async fn consultar_json_proveedor_con_opciones_y_settings(
    prompt: &str,
    system_prompt: &str,
    max_tokens: Option<u32>,
    reasoning_level: Option<&str>,
    openai_schema: Option<Value>,
    gemini_schema: Option<Value>,
    settings: &AppSettings,
    persistir_modelo: bool,
) -> Result<(Value, String, UsoTokensProveedor), String> {
    consultar_json_proveedor_con_cache_y_settings(
        prompt,
        system_prompt,
        max_tokens,
        reasoning_level,
        openai_schema,
        gemini_schema,
        None,
        settings,
        persistir_modelo,
    )
    .await
}

async fn consultar_json_proveedor_con_opciones(
    prompt: &str,
    system_prompt: &str,
    max_tokens: Option<u32>,
    reasoning_level: Option<&str>,
    openai_schema: Option<Value>,
    gemini_schema: Option<Value>,
) -> Result<(Value, String, UsoTokensProveedor), String> {
    consultar_json_proveedor_con_cache(
        prompt,
        system_prompt,
        max_tokens,
        reasoning_level,
        openai_schema,
        gemini_schema,
        None,
    )
    .await
}

async fn consultar_json_proveedor_con_settings(
    prompt: &str,
    settings: &AppSettings,
    persistir_modelo: bool,
) -> Result<Value, String> {
    let (val, _, _) = consultar_json_proveedor_con_opciones_y_settings(
        prompt,
        SYSTEM_PROMPT_EXTRACCION,
        None,
        Some("medium"),
        Some(esquema_analisis_openai()),
        Some(esquema_analisis_gemini()),
        settings,
        persistir_modelo,
    )
    .await?;
    Ok(val)
}

fn construir_prompt_analisis_correccion(correccion: &CorreccionIa) -> String {
    let cambios: Vec<String> = correccion
        .campos
        .iter()
        .map(|c| {
            format!(
                "- Campo '{}': IA propuso {:?} -> Usuario guardó {:?}",
                c.campo, c.valor_ia, c.valor_usuario
            )
        })
        .collect();
    let nota = if correccion.nota_usuario.trim().is_empty() {
        String::new()
    } else {
        format!(
            "\nACLARACIÓN DEL USUARIO:\n\"{}\"\n",
            correccion.nota_usuario.trim()
        )
    };

    format!(
        r#"Analiza por qué el usuario corrigió los datos que extrajo la IA a partir de un texto de audiencia judicial en Colombia.
Devuelve ÚNICAMENTE un objeto JSON válido con esta estructura:

{{
  "es_error_de_ia": true,
  "tipo_error": "abreviacion | fecha | hora | realizacion | motivo | tipo | juzgado | estilo_observaciones | otro",
  "regla": "Instrucción breve, concreta y reutilizable (máximo 1 oración) para no repetir el fallo en textos similares",
  "confianza": 0.9,
  "necesita_aclaracion": false,
  "pregunta": "Solo si necesita_aclaracion es true, pregunta corta y directa para el usuario"
}}

CRITERIOS:
1. Si el usuario puso un dato que NO aparecía ni se podía deducir del texto original (por ejemplo, agregó información externa posterior), responde "es_error_de_ia": false y "necesita_aclaracion": false.
2. Si el usuario dejó una abreviación tal cual (ej: CTO, MPAL) o corrigió el motivo de no realización, formula una "regla" clara para futuros textos parecidos.
3. Si el usuario reescribió "observaciones", sintetiza en "regla" su estilo preferido de redacción con "tipo_error": "estilo_observaciones".
4. Usa "necesita_aclaracion": true (y "confianza" menor a 0.75) ÚNICAMENTE cuando el cambio parezca contradecir el texto original o el significado de una sigla/motivo no pueda deducirse sin preguntar al usuario. Si ya hay ACLARACIÓN DEL USUARIO, responde "necesita_aclaracion": false.

TEXTO ORIGINAL:
"""
{}
"""

DIFERENCIAS DETECTADAS:
{}
{}"#,
        correccion.texto_original,
        cambios.join("\n"),
        nota
    )
}

fn construir_prompt_analisis_cluster(correcciones: &[CorreccionIa]) -> String {
    if correcciones.len() == 1 {
        return construir_prompt_analisis_correccion(&correcciones[0]);
    }
    let casos: Vec<String> = correcciones
        .iter()
        .enumerate()
        .take(4)
        .map(|(idx, corr)| {
            let cambios: Vec<String> = corr
                .campos
                .iter()
                .map(|c| format!("{} ({:?} -> {:?})", c.campo, c.valor_ia, c.valor_usuario))
                .collect();
            let nota = if corr.nota_usuario.trim().is_empty() {
                String::new()
            } else {
                format!(" | Aclaración: {:?}", corr.nota_usuario.trim())
            };
            format!(
                "Caso {}:\n  Texto: \"{}\"\n  Correcciones: {}{}",
                idx + 1,
                corr.texto_original,
                cambios.join("; "),
                nota
            )
        })
        .collect();

    format!(
        r#"Analiza este clúster coherente de {} correcciones repetidas hechas por el usuario a las extracciones de IA en audiencias judiciales colombianas.
Induce UNA sola regla general y reutilizable que capture el patrón común sin sobreajustar a nombres propios ni números de radicado concretos.
Devuelve ÚNICAMENTE un objeto JSON válido con esta estructura:

{{
  "es_error_de_ia": "true si el patrón corresponde a un error o preferencia repetida de la IA, o false si es dato externo",
  "tipo_error": "abreviacion | fecha | hora | realizacion | motivo | tipo | juzgado | estilo_observaciones | otro",
  "regla": "Instrucción general, breve y reutilizable (máximo 1 oración) aplicable a futuros textos similares",
  "confianza": "Número entre 0.0 y 1.0 (usa >= 0.75 si el patrón es claro o cuenta con aclaración; < 0.75 si sigue ambiguo)",
  "necesita_aclaracion": "true si persiste una ambigüedad o contradicción que requiera preguntar al usuario; false si el patrón ya es claro o tiene aclaración",
  "pregunta": "Solo si necesita_aclaracion es true, pregunta corta y directa; de lo contrario \"\""
}}

CRITERIOS:
1. Si todos los cambios agregan datos que no estaban ni podían deducirse del texto original, responde "es_error_de_ia": false y "necesita_aclaracion": false.
2. Si algún caso incluye Aclaración del usuario que ya explica el criterio, responde "necesita_aclaracion": false.
3. Si el patrón sigue siendo ambiguo o aparentemente contradictorio con el texto y no hay aclaración, usa "necesita_aclaracion": true y "confianza" < 0.75.

CASOS AGRUPADOS:
{}"#,
        correcciones.len(),
        casos.join("\n\n")
    )
}

pub(crate) fn construir_prompt_consolidacion(lote: &LoteConsolidacion) -> String {
    let max_chars = if lote.ambito == "*" { 900 } else { 1200 };
    let reglas_txt = if lote.reglas_ambito.is_empty() {
        "(Sin reglas en este ámbito)".to_string()
    } else {
        lote.reglas_ambito
            .iter()
            .map(|r| {
                format!(
                    "- id={} | estado={} | origen={} | alcance={} | campo={} | q10={:.2} | imp={} ok={} fail={} | regla={:?} | triggers={:?}",
                    r.id,
                    r.estado,
                    r.origen,
                    r.defensor_alcance,
                    r.campo_objetivo,
                    r.confianza_q10,
                    r.impresiones,
                    r.aciertos_directos,
                    r.fallos_directos,
                    r.regla,
                    r.triggers
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let corrs_txt = if lote.correcciones_recientes.is_empty() {
        "(Sin correcciones recientes pendientes de consolidar)".to_string()
    } else {
        lote.correcciones_recientes
            .iter()
            .map(|c| {
                let cambios: Vec<String> = c
                    .cambios
                    .iter()
                    .map(|fc| format!("{}: {:?}->{:?}", fc.campo, fc.valor_ia, fc.valor_usuario))
                    .collect();
                format!(
                    "- id={} | def={} | campo={} | estado={} | cambios=[{}] | nota={:?} | texto={:?}",
                    c.id,
                    c.defensor_clave,
                    c.campo_principal,
                    c.estado,
                    cambios.join("; "),
                    c.nota_usuario,
                    c.texto_anonimizado
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let met_txt = if lote.metricas_resumen.is_empty() {
        "(Sin métricas registradas)".to_string()
    } else {
        lote.metricas_resumen
            .iter()
            .map(|m| {
                format!(
                    "- {}: eval={} ok={} corr={} ewma={:.2} drift={}",
                    m.campo, m.evaluaciones, m.aciertos, m.correcciones, m.precision_ewma, m.drift_activo
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let pat_txt = if lote.patrones_transversales.is_empty() {
        "(Sin patrones transversales repetidos)".to_string()
    } else {
        lote.patrones_transversales
            .iter()
            .map(|p| {
                format!(
                    "- {} (campo={}, ocurrencias={}, defensores={}): {:?}",
                    p.firma, p.campo, p.ocurrencias, p.defensores_distintos, p.ejemplo_anonimizado
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let pb_txt = if lote.playbook_ambito.is_empty() {
        "(Sin ítems atómicos en el Playbook actual)".to_string()
    } else {
        lote.playbook_ambito
            .iter()
            .map(|it| {
                format!(
                    "- id={} | seccion={} | util={} | danino={} | texto={:?}",
                    it.id, it.seccion, it.util, it.danino, it.texto
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let hechos_txt = if lote.hechos_ambito.is_empty() {
        "(Sin hechos semánticos activos en este ámbito)".to_string()
    } else {
        lote.hechos_ambito
            .iter()
            .map(|h| {
                format!(
                    "- clave={} | categoria={} | conf={:.2} | contenido={:?}",
                    h.clave, h.categoria, h.confianza, h.contenido
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };

    format!(
        r#"Consolida de forma incremental la memoria de aprendizaje para el ámbito `{}` ({}).
Resumen sintético previo (v{}): {:?}

MÉTRICAS DEL ÁMBITO:
{}

PATRONES TRANSVERSALES OBSERVADOS:
{}

PLAYBOOK ATÓMICO ACTUAL (ACE):
{}

HECHOS SEMÁNTICOS ACTIVOS (MEM0):
{}

REGLAS ACTUALES DEL ÁMBITO:
{}

CORRECCIONES ANONIMIZADAS RECIENTES:
{}

INSTRUCCIONES:
1. Operaciones delta permitidas en `acciones_reglas`:
   - `"fusionar"`: agrupa `ids_origen` de reglas redundantes en una redacción más clara (si una regla previa quedó obsoleta para este ámbito, puede incluirse).
   - `"conflicto"`: marca reglas obsoletas o contradictorias en `ids_origen` (requiere `confianza >= 0.75`).
   - `"sintetizar"`: propone como máximo 2 reglas nuevas concisas (que no dupliquen reglas ya presentes) con `triggers` cortos útiles.
2. Operaciones delta atómicas en `acciones_playbook` (evita reescribir todo desde cero; conserva ítems probados):
   - `"agregar"`: añade un nuevo ítem breve en una sección (`siglas_y_despachos`, `criterios_realizada_motivo`, `estilo_observaciones` o `trampas_frecuentes`) con `item_id: ""`.
   - `"reforzar"`: incrementa la utilidad de un ítem existente indicando su `item_id` (y su sección).
   - `"retirar"`: desactiva un ítem obsoleto o dañino indicando su `item_id`.
3. Operaciones delta en `acciones_hechos` (hechos concretos y duraderos del ámbito, sin nombres de procesados ni radicados):
   - `"agregar"`: extrae obligatoriamente cualquier preferencia o regla de estilo duradera que se repita en las correcciones recientes (ej. "En observaciones omitir fechas futuras de aplazamiento", "Dejar juzgado vacío si no aparece en el texto") con `clave` corta única, `categoria` (`observaciones`, `juzgado`, `motivo`, `realizada`, `tipo`), `contenido` y `confianza` (`0.8-1.0`); si la clave ya existía, reemplaza la versión anterior.
   - `"invalidar"`: desactiva un hecho obsoleto indicando su `clave`.
4. `resumen_actualizado`: redacta además un resumen consolidado retrocompatible en secciones compactas (`Siglas y despachos`, `Criterios SI/NO y motivos`, `Estilo observaciones`, `Errores a evitar`) de máximo {} caracteres conservando los criterios duraderos previos. No incluyas nombres propios ni números de radicado.
5. `sugerencias_build`: si detectas jerga recurrente o entidades faltantes útiles para futuras versiones del software, inclúyelas de forma anónima; si no hay, devuelve `[]`."#,
        lote.ambito,
        lote.nombre_ambito,
        lote.version_resumen,
        lote.resumen_actual,
        met_txt,
        pat_txt,
        pb_txt,
        hechos_txt,
        reglas_txt,
        corrs_txt,
        max_chars
    )
}

pub async fn consolidar_memoria_ia_con_settings(
    lote: &LoteConsolidacion,
    settings: &AppSettings,
) -> Result<(ResultadoConsolidacionIa, String), String> {
    let prompt = construir_prompt_consolidacion(lote);
    let (raw, modelo, _) = consultar_json_proveedor_con_opciones_y_settings(
        &prompt,
        SYSTEM_PROMPT_CONSOLIDACION,
        Some(2000),
        Some("medium"),
        Some(esquema_consolidacion_openai()),
        Some(esquema_consolidacion_gemini()),
        settings,
        false,
    )
    .await?;
    let resultado: ResultadoConsolidacionIa = serde_json::from_value(raw)
        .map_err(|e| format!("No se pudo interpretar la consolidación de IA: {}", e))?;
    Ok((resultado, modelo))
}

pub async fn consolidar_memoria_ia(
    lote: &LoteConsolidacion,
) -> Result<(ResultadoConsolidacionIa, String), String> {
    let settings = cargar_settings();
    consolidar_memoria_ia_con_settings(lote, &settings).await
}

/// Inducción diferida por clústeres (`N >= 2` ejemplos coherentes): deduce una regla general
/// en una sola llamada al LLM en lugar de llamar por cada corrección aislada.
pub async fn analizar_cluster_correcciones_ia_con_settings(
    correcciones: &[CorreccionIa],
    settings: &AppSettings,
) -> Result<AnalisisCorreccionIa, String> {
    if correcciones.is_empty() {
        return Err("No hay correcciones en el clúster para analizar.".to_string());
    }
    let prompt = construir_prompt_analisis_cluster(correcciones);
    let raw = consultar_json_proveedor_con_settings(&prompt, settings, false).await?;

    let es_error_de_ia = raw
        .get("es_error_de_ia")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let tipo_error = raw
        .get("tipo_error")
        .and_then(|v| v.as_str())
        .unwrap_or("general")
        .trim()
        .to_string();
    let regla = raw
        .get("regla")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let confianza = raw
        .get("confianza")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.5)
        .clamp(0.0, 1.0);
    let necesita_aclaracion = raw
        .get("necesita_aclaracion")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let pregunta = raw
        .get("pregunta")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();

    Ok(AnalisisCorreccionIa {
        es_error_de_ia,
        tipo_error,
        regla,
        confianza,
        necesita_aclaracion,
        pregunta,
    })
}

pub async fn analizar_cluster_correcciones_ia(
    correcciones: &[CorreccionIa],
) -> Result<AnalisisCorreccionIa, String> {
    let settings = cargar_settings();
    analizar_cluster_correcciones_ia_con_settings(correcciones, &settings).await
}

/// Segunda llamada a la IA para una corrección puntual (p. ej. tras aclaración manual del usuario).
pub async fn analizar_correccion_ia(
    correccion: &CorreccionIa,
) -> Result<AnalisisCorreccionIa, String> {
    analizar_cluster_correcciones_ia(std::slice::from_ref(correccion)).await
}

#[cfg(test)]
pub(crate) fn arbitrar_salida_hibrida(
    texto: &str,
    raw_json: &Value,
    memoria_local: &MemoriaAprendizaje,
    priors: &IndicePriorsExcel,
    reglas_inyectadas: Vec<String>,
    ejemplos_inyectados: Vec<String>,
    motor: &MotorEstadisticoLocal,
) -> AiAudienciaOutput {
    arbitrar_salida_hibrida_con_catalogos(
        texto,
        raw_json,
        memoria_local,
        priors,
        reglas_inyectadas,
        ejemplos_inyectados,
        motor,
        &[],
        &[],
    )
}

#[cfg(test)]
pub(crate) fn arbitrar_salida_hibrida_con_catalogos(
    texto: &str,
    raw_json: &Value,
    memoria_local: &MemoriaAprendizaje,
    priors: &IndicePriorsExcel,
    reglas_inyectadas: Vec<String>,
    ejemplos_inyectados: Vec<String>,
    motor: &MotorEstadisticoLocal,
    tipos_usuario: &[String],
    juzgados_usuario: &[String],
) -> AiAudienciaOutput {
    arbitrar_salida_hibrida_con_catalogos_y_defensor(
        texto,
        raw_json,
        memoria_local,
        priors,
        reglas_inyectadas,
        ejemplos_inyectados,
        motor,
        tipos_usuario,
        juzgados_usuario,
        None,
    )
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn arbitrar_salida_hibrida_con_catalogos_y_defensor(
    texto: &str,
    raw_json: &Value,
    memoria_local: &MemoriaAprendizaje,
    priors: &IndicePriorsExcel,
    reglas_inyectadas: Vec<String>,
    ejemplos_inyectados: Vec<String>,
    motor: &MotorEstadisticoLocal,
    tipos_usuario: &[String],
    juzgados_usuario: &[String],
    defensor: Option<&str>,
) -> AiAudienciaOutput {
    let base_vacia = MemoriaAprendizaje::default();
    arbitrar_salida_hibrida_con_base_catalogos_y_defensor(
        texto,
        raw_json,
        &base_vacia,
        memoria_local,
        priors,
        reglas_inyectadas,
        ejemplos_inyectados,
        motor,
        tipos_usuario,
        juzgados_usuario,
        defensor,
    )
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn arbitrar_salida_hibrida_con_base_catalogos_y_defensor(
    texto: &str,
    raw_json: &Value,
    memoria_base: &MemoriaAprendizaje,
    memoria_local: &MemoriaAprendizaje,
    priors: &IndicePriorsExcel,
    reglas_inyectadas: Vec<String>,
    ejemplos_inyectados: Vec<String>,
    motor: &MotorEstadisticoLocal,
    tipos_usuario: &[String],
    juzgados_usuario: &[String],
    defensor: Option<&str>,
) -> AiAudienciaOutput {
    let motor_pred =
        motor.predecir_con_base_para_defensor(texto, memoria_base, memoria_local, priors, defensor);
    arbitrar_salida_hibrida_con_base_catalogos_y_pred(
        texto,
        raw_json,
        memoria_base,
        memoria_local,
        priors,
        reglas_inyectadas,
        ejemplos_inyectados,
        motor_pred,
        tipos_usuario,
        juzgados_usuario,
        defensor,
    )
}

fn texto_contiene_indicio_tipo_especifico(
    texto: &str,
    memoria_base: &MemoriaAprendizaje,
    memoria_local: &MemoriaAprendizaje,
    tipos_usuario: &[String],
    defensor: Option<&str>,
) -> bool {
    if resolver_alias_validado_con_base_para_defensor(
        memoria_base,
        memoria_local,
        "tipo",
        texto,
        0.55,
        defensor,
    )
    .is_some()
    {
        return true;
    }
    let norm = normalizar_texto_sin_tildes(texto);
    if tipos_usuario
        .iter()
        .any(|t| !t.trim().is_empty() && norm.contains(&normalizar_clave_catalogo(t)))
    {
        return true;
    }
    texto_contiene_indicio_tipo_especifico_base(texto)
}

fn texto_contiene_indicio_tipo(
    texto: &str,
    memoria_base: &MemoriaAprendizaje,
    memoria_local: &MemoriaAprendizaje,
    tipos_usuario: &[String],
    defensor: Option<&str>,
) -> bool {
    if resolver_alias_validado_con_base_para_defensor(
        memoria_base,
        memoria_local,
        "tipo",
        texto,
        0.55,
        defensor,
    )
    .is_some()
    {
        return true;
    }
    let norm = normalizar_texto_sin_tildes(texto);
    if tipos_usuario
        .iter()
        .any(|t| !t.trim().is_empty() && norm.contains(&normalizar_clave_catalogo(t)))
    {
        return true;
    }
    [
        "audiencia",
        "juicio oral",
        "preparatoria",
        "acusacion",
        "preclusion",
        "imputacion",
        "concentrada",
        "preliminar",
        "control de garantias",
        "control de legalidad",
        "medida de aseguramiento",
        "medidas de aseguramiento",
        "alegatos",
        "conciliacion",
        "individualizacion de pena",
        "reparacion integral",
        "nulidad",
        "prorroga",
        "revision de medida",
        "verificacion de cumplimiento",
        "principio de oportunidad",
        "libertad",
        "sentido de fallo",
        "lectura de fallo",
        "sustitucion",
        "revocatoria",
        "legalizacion",
    ]
    .iter()
    .any(|p| norm.contains(p))
}

fn contiene_token_sigla_ambigua(juzgado: &str) -> bool {
    let norm = normalizar_texto_sin_tildes(juzgado);
    for tok in norm
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
    {
        if matches!(tok, "cto" | "mpal" | "pcto" | "jdo" | "jzg") {
            return true;
        }
        if tok.starts_with('j')
            && (2..=9).contains(&tok.len())
            && tok.as_bytes()[1].is_ascii_digit()
        {
            return true;
        }
    }
    false
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn arbitrar_salida_hibrida_con_base_catalogos_y_pred(
    texto: &str,
    raw_json: &Value,
    memoria_base: &MemoriaAprendizaje,
    memoria_local: &MemoriaAprendizaje,
    priors: &IndicePriorsExcel,
    reglas_inyectadas: Vec<String>,
    ejemplos_inyectados: Vec<String>,
    motor_pred: PrediccionLocalResumen,
    tipos_usuario: &[String],
    juzgados_usuario: &[String],
    defensor: Option<&str>,
) -> AiAudienciaOutput {
    arbitrar_salida_hibrida_con_base_catalogos_pred_y_autoverif(
        texto,
        raw_json,
        memoria_base,
        memoria_local,
        priors,
        reglas_inyectadas,
        ejemplos_inyectados,
        motor_pred,
        tipos_usuario,
        juzgados_usuario,
        defensor,
        false,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn arbitrar_salida_hibrida_con_base_catalogos_pred_y_autoverif(
    texto: &str,
    raw_json: &Value,
    memoria_base: &MemoriaAprendizaje,
    memoria_local: &MemoriaAprendizaje,
    priors: &IndicePriorsExcel,
    reglas_inyectadas: Vec<String>,
    ejemplos_inyectados: Vec<String>,
    mut motor_pred: PrediccionLocalResumen,
    tipos_usuario: &[String],
    juzgados_usuario: &[String],
    defensor: Option<&str>,
    hubo_autoverificacion: bool,
    autoverificacion_cambio: bool,
) -> AiAudienciaOutput {
    let get_str = |key: &str| -> String {
        raw_json
            .get(key)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string()
    };

    let confianza_llm = raw_json
        .get("confianza_llm")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.75)
        .clamp(0.0, 1.0);
    let campos_dudosos: Vec<String> = raw_json
        .get("campos_dudosos")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str())
                .map(normalizar_texto_sin_tildes)
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let posible_falta_llm = raw_json
        .get("posible_falta_info")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let pregunta_llm = limpiar_valor_opcional_vacio(&get_str("pregunta_falta_info"));

    motor_pred.confianza_llm = confianza_llm;
    motor_pred.campos_dudosos = campos_dudosos;
    motor_pred.posible_falta_info = posible_falta_llm;
    motor_pred.pregunta_falta_info = pregunta_llm.clone();

    let pref_efectiva =
        preferencias_efectivas_con_base_para_defensor(memoria_base, memoria_local, defensor);
    let mut heuristicas_aplicadas: Vec<String> = Vec::new();
    let heur_activa = |clave: &str| -> bool {
        heuristica_activa_para_defensor(memoria_base, memoria_local, defensor, clave)
    };

    let raw_radicado = limpiar_ruido_sin_radicado(&get_str("radicado"));
    let raw_tipo = limpiar_valor_opcional_vacio(&get_str("tipo_audiencia"));
    let raw_fecha = normalizar_fecha_ia(&limpiar_valor_opcional_vacio(&get_str("fecha")));
    let raw_hora = limpiar_valor_opcional_vacio(&get_str("hora"));
    let raw_minuto = limpiar_valor_opcional_vacio(&get_str("minuto"));
    let (hora_norm, minuto_norm) = normalizar_hora_minuto_ia(&raw_hora, &raw_minuto);
    let raw_juzgado = limpiar_valor_opcional_vacio(&get_str("juzgado"));
    let mut se_realizo_raw = get_str("se_realizo").to_uppercase();
    if se_realizo_raw == "SÍ" {
        se_realizo_raw = "SI".to_string();
    }
    let raw_motivo = if !get_str("motivo").is_empty() {
        get_str("motivo")
    } else {
        get_str("motivos")
    };
    let raw_obs_limpia = limpiar_observacion_vacia(get_str("observaciones"));

    // Snapshot crudo canónico del LLM ANTES de cualquier heurística o prior post-LLM
    let (tipo_aud_raw, tipo_otra_raw) =
        mapear_tipo_audiencia_con_usuario(&raw_tipo, tipos_usuario);
    let raw_llm_snap = AudienciaInput {
        radicado: raw_radicado.clone(),
        tipo: if !tipo_otra_raw.is_empty() {
            tipo_otra_raw
        } else {
            tipo_aud_raw
        },
        fecha: raw_fecha.clone(),
        hora: if !hora_norm.is_empty() && !minuto_norm.is_empty() {
            format!("{}:{}", hora_norm, minuto_norm)
        } else {
            String::new()
        },
        juzgado: normalizar_juzgado_catalogo(&raw_juzgado, juzgados_usuario),
        realizada: se_realizo_raw.clone(),
        motivo: mapear_motivo_a_indice(&raw_motivo)
            .map(|i| MOTIVOS_LABELS[i].to_string())
            .unwrap_or_default(),
        observaciones: raw_obs_limpia.clone(),
    };

    let mut radicado = raw_radicado;
    let nums_en_texto = extraer_numeros_radicado(texto);
    let mut proc_vinculado = None;
    let mut proc_vinculado_desde_texto = false;
    for num in extraer_numeros_radicado(if radicado.is_empty() { texto } else { &radicado }) {
        if let Some(p) = priors.procesos_por_numero.get(&num) {
            proc_vinculado = Some(p.clone());
            proc_vinculado_desde_texto = nums_en_texto.contains(&num);
            break;
        }
    }
    if let Some(ref rad_sug) = motor_pred.radicado_sugerido {
        let nums_raw = extraer_numeros_radicado(&radicado);
        let nums_sug = extraer_numeros_radicado(rad_sug);
        if radicado.is_empty()
            || (!radicado.contains(" - ")
                && rad_sug.contains(" - ")
                && nums_raw.iter().any(|n| nums_sug.contains(n) || rad_sug.contains(n)))
        {
            radicado = rad_sug.clone();
        }
    }
    if radicado.is_empty() {
        if let Some(nombres_procesados) = extraer_procesados_sin_radicado(texto) {
            radicado = nombres_procesados;
        }
    }

    let tipo_resuelto = resolver_alias_exacto_validado_con_base_para_defensor(
        memoria_base,
        memoria_local,
        "tipo",
        &raw_tipo,
        0.30,
        defensor,
    )
    .unwrap_or_else(|| {
        if raw_tipo.is_empty() {
            resolver_abreviacion_exacta_unica_en_texto(
                "tipo",
                texto,
                memoria_base,
                memoria_local,
                defensor,
            )
            .or_else(|| {
                if proc_vinculado_desde_texto {
                    proc_vinculado
                        .as_ref()
                        .filter(|p| p.frecuencia >= 2)
                        .map(|p| p.tipo_habitual.clone())
                        .filter(|s| !s.is_empty())
                } else {
                    None
                }
            })
            .or_else(|| {
                if proc_vinculado_desde_texto
                    || texto_contiene_indicio_tipo(
                        texto,
                        memoria_base,
                        memoria_local,
                        tipos_usuario,
                        defensor,
                    )
                {
                    motor_pred.tipo_sugerido.clone()
                } else {
                    None
                }
            })
            .unwrap_or_default()
        } else {
            raw_tipo.clone()
        }
    });
    let (tipo_audiencia, tipo_otra) =
        mapear_tipo_audiencia_con_usuario(&tipo_resuelto, tipos_usuario);

    let fecha = raw_fecha;
    let (hora, minuto, _) = resolver_hora_con_prior(&hora_norm, &minuto_norm, texto, priors);

    let hay_indicio_juzgado = texto_contiene_indicio_juzgado(texto);
    let hay_indicio_juzgado_especifico = texto_contiene_indicio_juzgado_especifico(texto);
    let gate_juzgado_on = heur_activa("gate_juzgado_sin_indicio");
    let mut juzgado_resuelto_por_alias = false;
    let juzgado_bruto = if raw_juzgado.is_empty() {
        let por_abrev_exacta = resolver_abreviacion_exacta_unica_en_texto(
            "juzgado",
            texto,
            memoria_base,
            memoria_local,
            defensor,
        );
        let por_sigla = por_abrev_exacta.or_else(|| {
            let siglas_texto = extraer_siglas_cortas_juzgado(texto);
            if siglas_texto.len() == 1
                && sigla_desnuda_sin_calificador_en_texto(texto, &siglas_texto[0])
            {
                resolver_alias_exacto_validado_con_base_para_defensor(
                    memoria_base,
                    memoria_local,
                    "juzgado",
                    &siglas_texto[0],
                    0.30,
                    defensor,
                )
            } else {
                None
            }
        });
        if por_sigla.is_some() {
            juzgado_resuelto_por_alias = true;
        }
        por_sigla
            .or_else(|| {
                if !hay_indicio_juzgado {
                    return None;
                }
                let por_proc = if proc_vinculado_desde_texto {
                    proc_vinculado
                        .as_ref()
                        .map(|p| p.juzgado_habitual.clone())
                        .filter(|s| !s.is_empty())
                } else {
                    None
                };
                por_proc.or_else(|| {
                    if hay_indicio_juzgado_especifico {
                        motor_pred.juzgado_sugerido.clone()
                    } else {
                        None
                    }
                })
            })
            .unwrap_or_default()
    } else if !hay_indicio_juzgado && gate_juzgado_on {
        heuristicas_aplicadas.push("gate_juzgado_sin_indicio".to_string());
        String::new()
    } else {
        let resuelto = resolver_alias_exacto_validado_con_base_para_defensor(
            memoria_base,
            memoria_local,
            "juzgado",
            &raw_juzgado,
            0.30,
            defensor,
        )
        .or_else(|| {
            es_solo_sigla_corta_juzgado(&raw_juzgado).and_then(|sigla| {
                resolver_alias_exacto_validado_con_base_para_defensor(
                    memoria_base,
                    memoria_local,
                    "juzgado",
                    &sigla,
                    0.30,
                    defensor,
                )
            })
        });
        if let Some(r) = resuelto {
            juzgado_resuelto_por_alias = true;
            r
        } else {
            raw_juzgado.clone()
        }
    };
    let mantener_cto_on = heur_activa("mantener_cto");
    if !juzgado_bruto.is_empty()
        && normalizar_texto_sin_tildes(&juzgado_bruto).split_whitespace().any(|w| w == "cto")
        && mantener_cto_on
    {
        heuristicas_aplicadas.push("mantener_cto".to_string());
    }
    let juzgado =
        normalizar_juzgado_catalogo_con_cto(&juzgado_bruto, juzgados_usuario, mantener_cto_on);

    let mut se_realizo = se_realizo_raw.clone();

    let texto_norm = quitar_tildes(&texto.to_lowercase());
    let dice_si_realizada = [
        "¿se realizo?: si",
        "¿se realizo? si",
        "se realizo?: si",
        "se realizo: si",
    ]
    .iter()
    .any(|p| texto_norm.contains(p));
    let dice_ningun_motivo = detectar_dice_ningun_motivo(&texto_norm);
    let tiene_motivo_explicito_fracaso = [
        "la fiscal no vino",
        "fiscal no comparecio",
        "fiscal no se conecto",
        "defensor no comparecio",
        "juez ausente",
        "inasistente",
        "solicite reprogramacion",
    ]
    .iter()
    .any(|p| texto_norm.contains(p));

    let mut regla_realizacion_fijada = false;
    if dice_si_realizada && (!tiene_motivo_explicito_fracaso || dice_ningun_motivo) {
        se_realizo = "SI".to_string();
        regla_realizacion_fijada = true;
    } else if dice_si_realizada && tiene_motivo_explicito_fracaso {
        if heur_activa("patron_fracaso") {
            if se_realizo != "NO" {
                heuristicas_aplicadas.push("patron_fracaso".to_string());
            }
            se_realizo = "NO".to_string();
            regla_realizacion_fijada = true;
        }
    } else if heur_activa("patron_fracaso")
        && detectar_patron_fracaso_con_preferencias(&texto_norm, &pref_efectiva)
    {
        if se_realizo != "NO" {
            heuristicas_aplicadas.push("patron_fracaso".to_string());
        }
        se_realizo = "NO".to_string();
        regla_realizacion_fijada = true;
    }

    if !regla_realizacion_fijada {
        let valido_llm = se_realizo == "SI" || se_realizo == "NO";
        if let Some(ref pred_r) = motor_pred.realizada {
            let override_seguro = !motor_pred.drift_realizada
                && motor_pred.muestras_entrenamiento >= 20
                && motor_pred.realizadas_clases_vistas >= 2
                && motor_pred.realizada_soporte_clase >= 5
                && motor_pred.realizada_confianza >= 0.90
                && motor_pred.knn_realizada_acuerdo
                && heur_activa("override_local_realizada");
            if (!valido_llm && motor_pred.realizada_confianza >= 0.55) || override_seguro {
                if se_realizo != *pred_r {
                    heuristicas_aplicadas.push("override_local_realizada".to_string());
                }
                se_realizo = pred_r.clone();
            }
        }
    }

    let (motivo_inferido, motivos_secundarios) = inferir_motivos(texto);
    let mut motivo_final = String::new();

    if se_realizo == "NO" {
        let mut uso_override_motivo = false;
        if let Some(idx) = mapear_motivo_a_indice(&raw_motivo) {
            motivo_final = MOTIVOS_LABELS[idx].to_string();
        } else if let Some(idx) = mapear_motivo_a_indice(&motivo_inferido) {
            motivo_final = MOTIVOS_LABELS[idx].to_string();
        } else if !motor_pred.drift_motivo
            && motor_pred.motivo_confianza >= 0.60
            && heur_activa("override_local_motivo")
        {
            if let Some(ref pred_m) = motor_pred.motivo {
                if let Some(idx) = mapear_motivo_a_indice(pred_m) {
                    motivo_final = MOTIVOS_LABELS[idx].to_string();
                    heuristicas_aplicadas.push("override_local_motivo".to_string());
                    uso_override_motivo = true;
                }
            }
        }

        let override_motivo_seguro = !motor_pred.drift_motivo
            && motor_pred.motivos_clases_vistas >= 2
            && motor_pred.motivo_soporte_clase >= 3
            && motor_pred.motivo_confianza >= 0.90
            && motor_pred.knn_motivo_acuerdo
            && heur_activa("override_local_motivo");
        if override_motivo_seguro {
            if let Some(ref pred_m) = motor_pred.motivo {
                if let Some(idx) = mapear_motivo_a_indice(pred_m) {
                    let candidato = MOTIVOS_LABELS[idx];
                    let es_reaccion =
                        matches!(candidato, "Defensor Público" | "Defensor Confianza");
                    let hay_causa_principal_expl = matches!(
                        motivo_inferido.as_str(),
                        "Juez" | "Fiscalía" | "Usuario" | "INPEC" | "Víctima" | "ICBF"
                    );
                    if !(es_reaccion && hay_causa_principal_expl) {
                        if motivo_final != candidato {
                            if !uso_override_motivo {
                                heuristicas_aplicadas.push("override_local_motivo".to_string());
                            }
                            motivo_final = candidato.to_string();
                        }
                    }
                }
            }
        }

        if motivo_final == "Defensor Público"
            && detectar_defensor_confianza(&texto_norm)
            && heur_activa("invariante_defensor_confianza")
        {
            motivo_final = "Defensor Confianza".to_string();
            heuristicas_aplicadas.push("invariante_defensor_confianza".to_string());
        }

        if matches!(
            motivo_final.as_str(),
            "Defensor Público" | "Defensor Confianza"
        ) && matches!(
            motivo_inferido.as_str(),
            "Juez" | "Fiscalía" | "Usuario" | "INPEC" | "Víctima" | "ICBF"
        ) && heur_activa("invariante_causa_principal")
        {
            motivo_final = motivo_inferido.clone();
            heuristicas_aplicadas.push("invariante_causa_principal".to_string());
        }
    }

    let pref = &pref_efectiva;
    let p_causas_sec = pref.incluir_causas_secundarias_alpha
        / (pref.incluir_causas_secundarias_alpha + pref.incluir_causas_secundarias_beta).max(1.0);
    let p_reprog = pref.incluir_reprogramacion_alpha
        / (pref.incluir_reprogramacion_alpha + pref.incluir_reprogramacion_beta).max(1.0);

    let mut observaciones = raw_obs_limpia;
    if p_causas_sec >= 0.45
        && !motivos_secundarios.is_empty()
        && heur_activa("inyectar_causas_secundarias")
    {
        let extra = format!("Causas secundarias: {}", motivos_secundarios.join(", "));
        if !observaciones.contains("Causas secundarias") {
            observaciones = if observaciones.is_empty() {
                extra
            } else {
                format!("{}; {}", observaciones, extra)
            };
            heuristicas_aplicadas.push("inyectar_causas_secundarias".to_string());
        }
    }
    if se_realizo == "NO" && p_reprog >= 0.45 && heur_activa("inyectar_reprogramacion") {
        let fechas_reprog = extraer_fechas_reprogramacion(texto);
        if !fechas_reprog.is_empty()
            && !observaciones
                .to_lowercase()
                .contains(&fechas_reprog.to_lowercase())
        {
            let extra = format!("Reprogramada para: {}", fechas_reprog);
            observaciones = if observaciones.is_empty() {
                extra
            } else {
                format!("{}; {}", observaciones, extra)
            };
            heuristicas_aplicadas.push("inyectar_reprogramacion".to_string());
        }
    }

    let salida_final_aud = AudienciaInput {
        radicado: radicado.clone(),
        tipo: if !tipo_otra.is_empty() {
            tipo_otra.clone()
        } else {
            tipo_audiencia.clone()
        },
        fecha: fecha.clone(),
        hora: if !hora.is_empty() && !minuto.is_empty() {
            format!("{}:{}", hora, minuto)
        } else {
            String::new()
        },
        juzgado: juzgado.clone(),
        realizada: se_realizo.clone(),
        motivo: motivo_final.clone(),
        observaciones: observaciones.clone(),
    };

    let tipo_final = if !tipo_otra.is_empty() {
        tipo_otra.as_str()
    } else {
        tipo_audiencia.as_str()
    };
    let k_tipo = normalizar_clave_catalogo(tipo_final);
    let tipo_en_catalogo = !tipo_final.trim().is_empty()
        && (TIPOS_AUDIENCIA
            .iter()
            .filter(|&&t| t != "Otra")
            .any(|t| normalizar_clave_catalogo(t) == k_tipo)
            || tipos_usuario
                .iter()
                .any(|t| normalizar_clave_catalogo(t) == k_tipo));

    let k_juz = normalizar_clave_catalogo(&juzgado);
    let def_key_priors = defensor.map(normalizar_clave_defensor).unwrap_or_default();
    let juzgado_en_catalogo_o_alias = !juzgado.trim().is_empty()
        && (juzgados_usuario
            .iter()
            .any(|j| normalizar_clave_catalogo(j) == k_juz)
            || juzgados_base()
                .iter()
                .any(|j| normalizar_clave_catalogo(j) == k_juz)
            || juzgado_resuelto_por_alias
            || priors
                .juzgados_freq
                .iter()
                .any(|(k, &f)| f >= 2 && normalizar_clave_catalogo(k) == k_juz)
            || (!def_key_priors.is_empty()
                && priors
                    .grafo
                    .defensor_a_juzgados
                    .get(&def_key_priors)
                    .is_some_and(|m| {
                        m.iter()
                            .any(|(k, &f)| f >= 2 && normalizar_clave_catalogo(k) == k_juz)
                    })));
    let juzgado_tiene_despacho_completo = normalizar_texto_sin_tildes(&juzgado)
        .split_whitespace()
        .any(|t| matches!(t, "juzgado" | "tribunal" | "corte"));
    let juzgado_tiene_sigla_ambigua_sin_resolver = !juzgado.trim().is_empty()
        && (!juzgado_en_catalogo_o_alias
            || es_solo_sigla_corta_juzgado(&juzgado).is_some()
            || (!juzgado_tiene_despacho_completo && contiene_token_sigla_ambigua(&juzgado)));

    let verif = VerificacionExtraccion {
        hubo_autoverificacion,
        autoverificacion_cambio,
        tipo_en_catalogo,
        juzgado_en_catalogo_o_alias,
        juzgado_tiene_sigla_ambigua_sin_resolver,
        texto_indicio_tipo: texto_contiene_indicio_tipo_especifico(
            texto,
            memoria_base,
            memoria_local,
            tipos_usuario,
            defensor,
        ),
        texto_indicio_juzgado_especifico: hay_indicio_juzgado_especifico,
        texto_indicio_fecha: texto_contiene_indicio_fecha(texto),
        texto_indicio_hora: texto_contiene_indicio_hora(texto),
    };

    let eval_conf = evaluar_confianza_y_suficiencia_con_verif(
        memoria_base,
        memoria_local,
        texto,
        &salida_final_aud,
        Some(&motor_pred),
        &pref_efectiva,
        defensor,
        Some(&verif),
    );
    let pregunta_final = if eval_conf.banda_triaje != "listo_revisar" {
        if !pregunta_llm.is_empty() {
            pregunta_llm
        } else if !eval_conf.razones_incertidumbre.is_empty() {
            format!(
                "{} ¿Deseas completar los datos o descartarlo por falta de información?",
                eval_conf.razones_incertidumbre.join(" ")
            )
        } else {
            "Este texto parece incompleto; ¿deseas completar los campos faltantes o descartarlo?"
                .to_string()
        }
    } else {
        pregunta_llm
    };

    AiAudienciaOutput {
        radicado,
        tipo_audiencia,
        tipo_otra,
        fecha,
        hora,
        minuto,
        juzgado,
        se_realizo,
        motivo: motivo_final,
        observaciones,
        reglas_inyectadas,
        ejemplos_inyectados,
        prediccion_local: Some(motor_pred),
        raw_llm: Some(raw_llm_snap),
        heuristicas_aplicadas,
        confianza_global: eval_conf.confianza_global,
        confianza_por_campo: eval_conf.confianza_por_campo,
        campos_baja_confianza: eval_conf.campos_baja_confianza,
        prob_subible: eval_conf.prob_subible,
        banda_triaje: eval_conf.banda_triaje,
        pregunta_falta_info: pregunta_final,
        verificado_100: eval_conf.verificado_100,
        banda_confianza: eval_conf.banda_confianza,
        razones_incertidumbre: eval_conf.razones_incertidumbre,
    }
}

pub(crate) fn detectar_motivos_autoverificacion(
    texto: &str,
    raw_json: &Value,
    candidatos: &CandidatosPrompt,
    motor_pred: &PrediccionLocalResumen,
    pref_efectiva: &PreferenciasEstilo,
) -> Vec<String> {
    let mut motivos = Vec::new();
    let get_s = |k: &str| {
        raw_json
            .get(k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string()
    };

    let juzgado_llm = get_s("juzgado");
    if !juzgado_llm.is_empty() && !texto_contiene_indicio_juzgado(texto) {
        motivos.push(format!(
            "El borrador incluyó juzgado='{}', pero el texto no menciona juzgado, sigla ni despacho judicial; debe quedar vacío (\"\").",
            juzgado_llm
        ));
    }

    let p_reprog = prob_preferencia(
        pref_efectiva.incluir_reprogramacion_alpha,
        pref_efectiva.incluir_reprogramacion_beta,
    );
    let obs_llm = get_s("observaciones");
    if p_reprog < 0.45 && observacion_contiene_reprogramacion_futura(&obs_llm) {
        motivos.push(
            "La política aprendida omite fechas/avisos de reprogramación futura en observaciones; reescribe observaciones manteniendo solo motivo o hecho central sin fecha ni cita futura."
                .to_string(),
        );
    }

    let mut realizada_llm = get_s("se_realizo").to_uppercase();
    if realizada_llm == "SÍ" {
        realizada_llm = "SI".to_string();
    }
    if let Some(ref pred_r) = motor_pred.realizada {
        if motor_pred.muestras_entrenamiento >= 12
            && !motor_pred.drift_realizada
            && motor_pred.realizada_confianza >= 0.78
            && !realizada_llm.is_empty()
            && realizada_llm != *pred_r
        {
            motivos.push(format!(
                "Discrepancia en realización: borrador='{}' vs historial local='{}' ({:.0}%)",
                realizada_llm,
                pred_r,
                motor_pred.realizada_confianza * 100.0
            ));
        }
    }

    let motivo_llm = get_s("motivo");
    if realizada_llm == "NO" {
        if let Some(ref pred_m) = motor_pred.motivo {
            if motor_pred.muestras_entrenamiento >= 12
                && !motor_pred.drift_motivo
                && motor_pred.motivo_confianza >= 0.78
                && !motivo_llm.is_empty()
                && normalizar_clave_catalogo(&motivo_llm) != normalizar_clave_catalogo(pred_m)
            {
                motivos.push(format!(
                    "Discrepancia en motivo: borrador='{}' vs historial local='{}' ({:.0}%)",
                    motivo_llm,
                    pred_m,
                    motor_pred.motivo_confianza * 100.0
                ));
            }
        }
    }

    if texto_indica_instalacion_efectiva(texto) && texto_indica_no_instalacion(texto) {
        motivos.push(
            "El texto mezcla expresiones de instalación efectiva y de suspensión/reprogramación."
                .to_string(),
        );
    }

    if get_s("radicado").is_empty()
        && (extraer_procesados_sin_radicado(texto).is_some()
            || candidatos.radicado_vinculado.is_some())
    {
        motivos.push(
            "El campo radicado quedó vacío aunque el texto o la memoria aportan procesado/radicado."
                .to_string(),
        );
    }

    motivos
}

fn construir_prompt_verificacion_audiencia(
    user_prompt: &str,
    borrador_json: &Value,
    motivos: &[String],
    fuente_documental: Option<&str>,
) -> String {
    let borrador_pretty =
        serde_json::to_string_pretty(borrador_json).unwrap_or_else(|_| borrador_json.to_string());
    let bloque_fuente = fuente_documental
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|src| {
            format!(
                "\n\nEXTRACTO LITERAL DEL DOCUMENTO ORIGINAL (evidencia primaria independiente):\n<FUENTE_DOCUMENTAL>\n{}\n</FUENTE_DOCUMENTAL>\nContrasta el borrador contra <FUENTE_DOCUMENTAL> dando prioridad al extracto literal ante omisiones o discrepancias en radicado, nombre del procesado, fecha, hora, juzgado o realización.",
                src
            )
        })
        .unwrap_or_default();
    format!(
        "{}\n\nAUDITORÍA SELECTIVA DE DUDAS DETECTADAS:\nBorrador inicial:\n{}\n\nSeñales de duda detectadas para revisar con especial cuidado:\n- {}{}\n\nRevisa el texto original siguiendo las mismas reglas y devuelve el JSON definitivo corregido (o intacto si ya estaba bien).",
        user_prompt,
        borrador_pretty,
        motivos.join("\n- "),
        bloque_fuente
    )
}

pub(crate) fn autoverificacion_modifico_campos(borrador: &Value, verificado: &Value) -> bool {
    const CAMPOS_EXTRAIDOS: [&str; 9] = [
        "radicado",
        "tipo_audiencia",
        "fecha",
        "hora",
        "minuto",
        "juzgado",
        "se_realizo",
        "motivo",
        "observaciones",
    ];
    CAMPOS_EXTRAIDOS.iter().any(|k| {
        let a = borrador
            .get(*k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let b = verificado
            .get(*k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        a != b
    })
}

pub struct ContextoExtraccionDefensor {
    pub memoria_local: MemoriaAprendizaje,
    pub memoria_base: &'static MemoriaAprendizaje,
    pub settings: AppSettings,
    pub priors: IndicePriorsExcel,
    pub motor: MotorEstadisticoLocal,
    pub system_prompt: String,
    pub pref_efectiva: PreferenciasEstilo,
    pub defensor: Option<String>,
    pub cache_key: Option<String>,
    pub modelo_actual: String,
    pub ruta_memoria_telemetria: Option<PathBuf>,
    pub persistir_modelo: bool,
}

pub fn preparar_contexto_extraccion_con_estado(
    memoria_local: MemoriaAprendizaje,
    settings: AppSettings,
    priors: IndicePriorsExcel,
    defensor: Option<&str>,
    ruta_memoria_telemetria: Option<PathBuf>,
    persistir_modelo: bool,
) -> ContextoExtraccionDefensor {
    let memoria_base = memoria_base_embebida();
    let motor = MotorEstadisticoLocal::entrenar_desde_memorias_para_defensor(
        memoria_base,
        &memoria_local,
        defensor,
    );
    let top_juzgados = crate::excel::top_juzgados_frecuentes_defensor(
        &priors,
        defensor.unwrap_or(""),
        20,
    );
    let (resumen_general, resumen_defensor, hechos_semanticos) =
        if settings.usar_resumen_consolidado {
            formatear_playbook_y_hechos_para_prompt(memoria_base, &memoria_local, defensor)
        } else {
            (None, None, Vec::new())
        };
    let pref_efectiva =
        preferencias_efectivas_con_base_para_defensor(memoria_base, &memoria_local, defensor);
    let system_prompt = construir_system_prompt_extraccion(
        &settings.tipos_audiencia,
        &top_juzgados,
        resumen_general.as_deref(),
        resumen_defensor.as_deref(),
        &hechos_semanticos,
        &pref_efectiva,
    );
    let def_key_norm = defensor
        .map(normalizar_clave_defensor)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "general".to_string());
    let cache_key = Some(format!(
        "lokus-ext-{}",
        def_key_norm.replace(' ', "-")
    ));
    let modelo_actual = if settings.provider == "gemini" {
        format!("gemini:{}", settings.gemini_model.trim())
    } else {
        format!("openai:{}", settings.openai_model.trim())
    };
    ContextoExtraccionDefensor {
        memoria_local,
        memoria_base,
        settings,
        priors,
        motor,
        system_prompt,
        pref_efectiva,
        defensor: defensor.map(|s| s.to_string()),
        cache_key,
        modelo_actual,
        ruta_memoria_telemetria,
        persistir_modelo,
    }
}

pub(crate) fn preparar_contexto_extraccion_defensor(
    defensor: Option<&str>,
) -> ContextoExtraccionDefensor {
    let memoria_local = cargar_memoria_local_snapshot();
    let settings = cargar_settings();
    let priors = cargar_priors_actuales();
    preparar_contexto_extraccion_con_estado(
        memoria_local,
        settings,
        priors,
        defensor,
        Some(crate::aprendizaje::ruta_memoria()),
        true,
    )
}

pub async fn extraer_datos_audiencia_con_contexto(
    texto: &str,
    ctx: &ContextoExtraccionDefensor,
) -> Result<AiAudienciaOutput, String> {
    extraer_datos_audiencia_con_contexto_y_fuente(texto, None, ctx).await
}

pub async fn extraer_datos_audiencia_con_contexto_y_fuente(
    texto_extraccion: &str,
    texto_verificacion: Option<&str>,
    ctx: &ContextoExtraccionDefensor,
) -> Result<AiAudienciaOutput, String> {
    if texto_extraccion.trim().is_empty() {
        return Err("Ingresa el texto de la audiencia para procesar.".to_string());
    }

    let texto_ref = texto_verificacion
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(texto_extraccion);

    let hoy = Local::now().date_naive();
    let texto_pre = expandir_abreviaciones_y_compacto_en_fecha(texto_extraccion, hoy);
    let fuente_difiere = !std::ptr::eq(texto_ref, texto_extraccion)
        && texto_ref.trim() != texto_extraccion.trim();
    let texto_ref_pre = if !fuente_difiere {
        texto_pre.clone()
    } else {
        expandir_abreviaciones_y_compacto_en_fecha(texto_ref, hoy)
    };
    let def_ref = ctx.defensor.as_deref();
    let (contexto_aprendizaje, reglas_inyectadas, ejemplos_inyectados) =
        formatear_contexto_prompt_con_detalle_para_defensor(
            texto_ref,
            ctx.memoria_base,
            &ctx.memoria_local,
            Some(&ctx.modelo_actual),
            def_ref,
        );

    let candidatos = seleccionar_candidatos_prompt_con_base_para_defensor(
        &texto_ref_pre,
        ctx.memoria_base,
        &ctx.memoria_local,
        &ctx.settings,
        &ctx.priors,
        def_ref,
    );
    let motor_pred = ctx.motor.predecir_con_base_para_defensor(
        texto_ref,
        ctx.memoria_base,
        &ctx.memoria_local,
        &ctx.priors,
        def_ref,
    );

    let user_prompt = construir_prompt_usuario_extraccion_con_fecha(
        &texto_pre,
        hoy,
        &contexto_aprendizaje,
        Some(&candidatos),
    );
    let (mut raw_json, _, mut uso_total) = consultar_json_proveedor_con_cache_y_settings(
        &user_prompt,
        &ctx.system_prompt,
        None,
        Some("low"),
        Some(esquema_extraccion_audiencia_openai()),
        Some(esquema_extraccion_audiencia_gemini()),
        ctx.cache_key.as_deref(),
        &ctx.settings,
        ctx.persistir_modelo,
    )
    .await?;

    let motivos_duda = detectar_motivos_autoverificacion(
        texto_ref,
        &raw_json,
        &candidatos,
        &motor_pred,
        &ctx.pref_efectiva,
    );
    let hubo_autoverificacion = !motivos_duda.is_empty();
    let mut autoverificacion_cambio = false;
    if hubo_autoverificacion {
        let prompt_verif = construir_prompt_verificacion_audiencia(
            &user_prompt,
            &raw_json,
            &motivos_duda,
            if fuente_difiere { Some(texto_ref) } else { None },
        );
        if let Ok((verificado, _, uso_verif)) = consultar_json_proveedor_con_cache_y_settings(
            &prompt_verif,
            &ctx.system_prompt,
            None,
            Some("low"),
            Some(esquema_extraccion_audiencia_openai()),
            Some(esquema_extraccion_audiencia_gemini()),
            ctx.cache_key.as_deref(),
            &ctx.settings,
            ctx.persistir_modelo,
        )
        .await
        {
            uso_total.acumular(uso_verif);
            autoverificacion_cambio = autoverificacion_modifico_campos(&raw_json, &verificado);
            raw_json = verificado;
        }
    }

    if let Some(ref ruta_mem) = ctx.ruta_memoria_telemetria {
        registrar_telemetria_extraccion_en(
            ruta_mem,
            uso_total.tokens_entrada,
            uso_total.tokens_cacheados,
            hubo_autoverificacion,
            autoverificacion_cambio,
        );
    }

    Ok(arbitrar_salida_hibrida_con_base_catalogos_pred_y_autoverif(
        texto_ref,
        &raw_json,
        ctx.memoria_base,
        &ctx.memoria_local,
        &ctx.priors,
        reglas_inyectadas,
        ejemplos_inyectados,
        motor_pred,
        &ctx.settings.tipos_audiencia,
        &ctx.settings.juzgados,
        def_ref,
        hubo_autoverificacion,
        autoverificacion_cambio,
    ))
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct AudienciaPreorganizada {
    pub fecha_orden: String,
    pub hora_orden: String,
    pub texto_normalizado: String,
    pub fuente_literal: String,
}

fn esquema_preorganizacion_masivo_openai() -> Value {
    json!({
        "type": "json_schema",
        "json_schema": {
            "name": "audiencias_preorganizadas",
            "strict": true,
            "schema": {
                "type": "object",
                "properties": {
                    "audiencias": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "fecha_orden": {
                                    "type": "string",
                                    "description": "Fecha real de la audiencia en formato YYYY-MM-DD (o vacío si no aparece)."
                                },
                                "hora_orden": {
                                    "type": "string",
                                    "description": "Hora de la audiencia en formato 24h HH:MM (o vacío si dice Por Fijar o no aparece)."
                                },
                                "texto_normalizado": {
                                    "type": "string",
                                    "description": "Párrafo narrativo individual, fiel al documento, con los datos disponibles de esta audiencia."
                                },
                                "fuente_literal": {
                                    "type": "string",
                                    "description": "Extracto literal conciso del registro en el fragmento original (incluyendo encabezado de fecha si estaba arriba)."
                                }
                            },
                            "required": ["fecha_orden", "hora_orden", "texto_normalizado", "fuente_literal"],
                            "additionalProperties": false
                        }
                    }
                },
                "required": ["audiencias"],
                "additionalProperties": false
            }
        }
    })
}

fn esquema_preorganizacion_masivo_gemini() -> Value {
    json!({
        "type": "OBJECT",
        "properties": {
            "audiencias": {
                "type": "ARRAY",
                "items": {
                    "type": "OBJECT",
                    "properties": {
                        "fecha_orden": { "type": "STRING" },
                        "hora_orden": { "type": "STRING" },
                        "texto_normalizado": { "type": "STRING" },
                        "fuente_literal": { "type": "STRING" }
                    },
                    "required": ["fecha_orden", "hora_orden", "texto_normalizado", "fuente_literal"]
                }
            }
        },
        "required": ["audiencias"]
    })
}

const SYSTEM_PROMPT_PREORGANIZACION_MASIVO: &str = "\
Eres un extractor y normalizador jurídico de audiencias penales de la Defensoría del Pueblo en Colombia.\n\
Tu única misión es leer <FRAGMENTO_DOCUMENTO>, identificar TODAS las audiencias o diligencias judiciales reales que aparecen registradas en él (sin omitir ni duplicar ninguna) y devolver un JSON {\"audiencias\": [...]}.\n\n\
REGLAS ESTRICTAS DE FIDELIDAD:\n\
1. Extrae SOLO audiencias concretas de <FRAGMENTO_DOCUMENTO>, respetando EXACTAMENTE el mismo orden secuencial en el que aparecen en el documento (NO reordenes por fecha ni por confianza). Ignora títulos generales, resúmenes ejecutivos, tablas de estadísticas/totales (ej. 'Total de Audiencias Agendadas', porcentajes), filas de encabezados de tabla, conclusiones y bloques que NO son audiencias como 'BARRA ACADEMICA', encabezados sueltos 'TURNO URI' sin diligencia judicial atendida, notas editoriales del remitente (ej. 'Los turnos URI no van') y filas de listado de usuarios sin ninguna actuación ni audiencia registrada. Si el documento indica explícitamente que los turnos URI no van/no se incluyen, omite también los bloques bajo 'TURNO URI'. Omite además notas o filas que sean únicamente gestiones de comunicación administrativa (envío de WhatsApp, llamadas telefónicas, correos de incapacidad, revisión INPEC o envío de enlaces/actas de próximas audiencias) cuando no registren ninguna audiencia judicial celebrada o fracasada.\n\
2. Si existe <CONTEXTO_ENCABEZADOS_PREVIOS>, úsalo únicamente para conocer el año, fecha de sección o columnas que heredan las filas iniciales de <FRAGMENTO_DOCUMENTO>; NUNCA extraigas casos que solo pertenezcan al contexto previo.\n\
3. Si el fragmento agrupa varias audiencias bajo una fecha o encabezado compartido (ej. 'Miércoles 18 de Noviembre de 2026' o 'DICIEMBRE 3.-'), asigna esa fecha completa a cada audiencia de ese grupo hasta que aparezca otra fecha de encabezado. Cuando el título del documento o encabezado compartido indique claramente el año vigente (ej. 2026) y el registro individual solo diga día y mes (ej. '30 octubre'), incluye ese año completo junto al día y mes tanto en 'fecha_orden' como en 'texto_normalizado'. Si ni el registro ni el documento indican el año, aplica la regla de <FECHA_ACTUAL_SISTEMA> usando el año actual del sistema (y en enero, diciembre corresponde al año inmediatamente anterior).\n\
4. Redacta 'texto_normalizado' de manera narrativa en un único párrafo independiente respetando EXACTAMENTE este orden de información:\n\
   (1) Número de radicado (y nombre/nombres del procesado y delito si aparecen),\n\
   (2) Fecha,\n\
   (3) Juzgado o despacho judicial,\n\
   (4) Hora,\n\
   (5) Tipo de audiencia e indicación de si fue realizada o no realizada,\n\
   (6) Observaciones: motivo de la realización, inasistencia, suspensión o aplazamiento, circunstancias relevantes y nueva fecha, si está registrada.\n\
   Forma de redacción:\n\
   'Dentro del radicado [número] [nombre/nombres y/o delito], con fecha [fecha], ante el [juzgado o despacho], a las [hora], se llevó a cabo la audiencia de [tipo de audiencia], la cual fue [realizada/no realizada]. Como observación, [descripción narrativa de lo ocurrido, motivo, nueva fecha y demás información relevante].'\n\
   Si el registro NO trae número de radicado, NO escribas 'radicado no indicado' ni 'radicado sin número': inicia con 'Dentro del proceso seguido contra [nombre/nombres]...' (revisa con especial cuidado radicados cortos tipo AAAA-NNNNN como 2025-00349, 2019-00206 o 2025 - 00005, incluso partidos por salto de línea, para no omitirlos). De igual forma, si falta la hora, la fecha o el despacho, omite ese tramo de la frase sin escribir muletillas como 'a la hora no indicada', 'en fecha no indicada' ni 'ante despacho no indicado'.\n\
   Adapta la redacción a los datos realmente disponibles sin inventar ni completar información ausente, conservando todos los detalles relevantes de las observaciones.\n\
5. PROHIBIDO expandir, adivinar o traducir siglas/abreviaciones de juzgados (ej. J2PCA, JPMSA, CTO, MPAL, FC, F.C., EZADO, Promiscuo): cópialas LITERALMENTE tal como aparecen. En jerga telegráfica de defensores ten presente sin alterar las siglas del despacho: 'PTORIA'/'PTRORIA'/'PRETORIA' = audiencia preparatoria; 'JUICICO' = juicio oral; 'FLIA' = Fiscalía (jamás 'familia', ej. 'POR ESTAR FLIA EN OTRA AUDIENCIA' o 'POR APELACION DE FLIA' se refiere a la Fiscalía); 'F <N>' / 'F <N> EZADA' = Fiscalía <N> (no confundir con el juzgado, que viene como '<N> CTO', '<N> CTO EZADO', 'SALA PENAL T SUPERIOR', '<N> AMBULANTE C DE G', etc.). Copia EXACTOS los números de radicado/CUI, nombres y horas.\n\
6. 'fecha_orden': YYYY-MM-DD (vacío \"\" si falta). 'hora_orden': HH:MM 24h (vacío \"\" si falta o dice 'Por Fijar').\n\
7. 'fuente_literal': copia fiel y concisa del registro original en <FRAGMENTO_DOCUMENTO> (con su fecha de encabezado si aplica) para auditoría humana.";

pub(crate) async fn preorganizar_bloque_masivo_con_llm_con_settings(
    bloque: &str,
    contexto_encabezados: Option<&str>,
    settings: &AppSettings,
) -> Result<Vec<AudienciaPreorganizada>, String> {
    let ctx_txt = contexto_encabezados
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("<CONTEXTO_ENCABEZADOS_PREVIOS>\n{}\n</CONTEXTO_ENCABEZADOS_PREVIOS>\n\n", s))
        .unwrap_or_default();

    let fecha_ctx = format!(
        "<FECHA_ACTUAL_SISTEMA>\n{}\n</FECHA_ACTUAL_SISTEMA>\n\n",
        instruccion_fecha_referencia_actual(Local::now().date_naive())
    );
    let prompt = format!(
        "{fecha_ctx}{ctx_txt}<FRAGMENTO_DOCUMENTO>\n{bloque}\n</FRAGMENTO_DOCUMENTO>\n\n\
         Extrae en JSON todas las audiencias reales que aparecen dentro de <FRAGMENTO_DOCUMENTO> respetando EXACTAMENTE el orden en el que aparecen en el documento original.",
    );

    let (val, _, _) = consultar_json_proveedor_con_opciones_y_settings(
        &prompt,
        SYSTEM_PROMPT_PREORGANIZACION_MASIVO,
        Some(8192),
        Some("low"),
        Some(esquema_preorganizacion_masivo_openai()),
        Some(esquema_preorganizacion_masivo_gemini()),
        settings,
        false,
    )
    .await?;

    parsear_audiencias_preorganizadas_json(&val)
}

fn parsear_audiencias_preorganizadas_json(val: &Value) -> Result<Vec<AudienciaPreorganizada>, String> {
    let arr = val
        .get("audiencias")
        .and_then(|v| v.as_array())
        .ok_or_else(|| {
            "Respuesta de pre-organización sin lista válida en el campo 'audiencias'.".to_string()
        })?;
    let total_entrada = arr.len();

    let audiencias: Vec<AudienciaPreorganizada> = arr
        .iter()
        .filter_map(|item| serde_json::from_value::<AudienciaPreorganizada>(item.clone()).ok())
        .map(|mut a| {
            a.fecha_orden = a.fecha_orden.trim().to_string();
            a.hora_orden = a.hora_orden.trim().to_string();
            a.texto_normalizado = a.texto_normalizado.trim().to_string();
            a.fuente_literal = a.fuente_literal.trim().to_string();
            a
        })
        .filter(|a| !a.texto_normalizado.is_empty())
        .collect();

    if total_entrada > 0 && audiencias.is_empty() {
        return Err(
            "La respuesta de pre-organización no devolvió audiencias utilizables.".to_string(),
        );
    }

    Ok(audiencias)
}

pub(crate) async fn segmentar_texto_masivo_con_llm_con_settings(
    texto: &str,
    settings: Option<&AppSettings>,
) -> Result<Vec<String>, String> {
    let prompt = format!(
        "Divide el siguiente texto continuo en bloques individuales de audiencias/diligencias judiciales.\n\
         Devuelve ÚNICAMENTE un JSON válido: {{\"anclas\": [\"primeras 40 letras EXACTAS de cada audiencia en orden\", ...]}}.\n\
         No resumas ni cambies el texto; copia los primeros caracteres literales de inicio de cada caso distinto.\n\n{}",
        texto.chars().take(12000).collect::<String>()
    );
    let (val, _, _) = if let Some(cfg) = settings {
        consultar_json_proveedor_con_opciones_y_settings(
            &prompt,
            "Eres un segmentador preciso de registros judiciales. Devuelve JSON {\"anclas\": string[]}.",
            Some(1200),
            Some("low"),
            None,
            None,
            cfg,
            false,
        )
        .await?
    } else {
        consultar_json_proveedor_con_opciones(
            &prompt,
            "Eres un segmentador preciso de registros judiciales. Devuelve JSON {\"anclas\": string[]}.",
            Some(1200),
            Some("low"),
            None,
            None,
        )
        .await?
    };
    let anclas: Vec<String> = val
        .get("anclas")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str())
                .map(str::trim)
                .filter(|s| s.chars().count() >= 10)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    Ok(anclas)
}

pub async fn extraer_datos_audiencia_ia(texto: &str) -> Result<AiAudienciaOutput, String> {
    extraer_datos_audiencia_ia_con_defensor(texto, None).await
}

pub async fn extraer_datos_audiencia_ia_con_defensor(
    texto: &str,
    defensor: Option<&str>,
) -> Result<AiAudienciaOutput, String> {
    if texto.trim().is_empty() {
        return Err("Ingresa el texto de la audiencia para procesar.".to_string());
    }
    let ctx = tokio::task::spawn_blocking({
        let def_owned = defensor.map(str::to_string);
        move || preparar_contexto_extraccion_defensor(def_owned.as_deref())
    })
    .await
    .map_err(|e| format!("Error preparando contexto IA: {}", e))?;
    extraer_datos_audiencia_con_contexto(texto, &ctx).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_inferencia_motivos_primera_persona_y_jerarquia() {
        let (m1, _) = inferir_motivos("No pude contactar al procesado y solicité reprogramar");
        assert_eq!(m1, "Defensor Público");

        let (m2, _) = inferir_motivos("El abogado contractual no se presentó a la audiencia");
        assert_eq!(m2, "Defensor Confianza");

        let (m3, _) = inferir_motivos("FRACASA POR ESTAR FLIA EN OTRA AUDIENCIA");
        assert_eq!(m3, "Fiscalía");

        let (m4, _) = inferir_motivos("FRACASA POR ESTAR JUEZ EN CA´PACITACION");
        assert_eq!(m4, "Juez");

        let (m5, _) = inferir_motivos("FRACASA POR ESTAR LA JUEZ DE ÉRMISO");
        assert_eq!(m5, "Juez");

        let (m6, _) = inferir_motivos("FRACASA POR NO HABER FISCAL DESIGNADO");
        assert_eq!(m6, "Fiscalía");

        // Causa principal (Fiscalía) debe prevalecer sobre reacción (Defensor Público)
        let (m3, sec3) =
            inferir_motivos("La fiscal no se conectó y por ello solicité reprogramar la audiencia");
        assert_eq!(m3, "Fiscalía");
        assert!(sec3.contains(&"Defensor Público".to_string()));
    }

    #[test]
    fn test_normalizar_fecha_ia() {
        assert_eq!(normalizar_fecha_ia("5/8/2025"), "05/08/2025");
        assert_eq!(normalizar_fecha_ia("2025-08-05"), "05/08/2025");
        assert_eq!(normalizar_fecha_ia("5-8-2025"), "05/08/2025");
        assert_eq!(normalizar_fecha_ia("15/08/2025"), "15/08/2025");
        assert_eq!(normalizar_fecha_ia(""), "");
    }

    #[test]
    fn test_normalizar_hora_minuto_ia() {
        assert_eq!(normalizar_hora_minuto_ia("8", "5"), ("08".into(), "05".into()));
        assert_eq!(normalizar_hora_minuto_ia("14", ""), ("14".into(), "00".into()));
        assert_eq!(normalizar_hora_minuto_ia("", ""), ("".into(), "".into()));
        assert_eq!(normalizar_hora_minuto_ia("25", "10"), ("".into(), "".into()));
        assert_eq!(normalizar_hora_minuto_ia("10", "75"), ("".into(), "".into()));
    }

    #[test]
    fn test_base_legacy_python_integrada() {
        // 1) Abreviaciones del estilo compacto conservando CTO intacto
        let exp = expandir_abreviaciones_y_compacto(
            "JUNIO 24.- JUZGADO 3 CTO PENAL FRACSA POR PROBLEMAS DE CONEXION",
            2026,
        );
        assert!(exp.contains("24 de junio de 2026"));
        assert!(exp.contains("CTO"));
        assert!(exp.contains("Fracasó"));
        assert!(exp.contains("Se presentaron problemas técnicos de conexión"));

        // 2) Reasignación contextual de frases genéricas
        let (mc, _) = inferir_motivos("El abogado del procesado solicita reprogramación");
        assert_eq!(mc, "Defensor Confianza");

        let (mu, _) = inferir_motivos("Se solicita reprogramación de la vista pública");
        assert_eq!(mu, "Usuario");

        // 3) Extracción de fecha de reprogramación para observaciones
        let f = extraer_fechas_reprogramacion(
            "La audiencia fue reprogramada para el día 26 de septiembre de 2025",
        );
        assert_eq!(f, "26 de septiembre de 2025");

        // 4) La base embebida (aprendizaje_base.json) ya inyecta las reglas de legacy-python (aislado de config/ia_aprendizaje.json local)
        let (ctx, _, _) = crate::aprendizaje::formatear_contexto_prompt_con_detalle_para_defensor(
            "Audiencia en Juzgado 3 Cto Penal fracasa fiscalía",
            crate::aprendizaje::memoria_base_embebida(),
            &crate::aprendizaje::MemoriaAprendizaje::default(),
            None,
            None,
        );
        assert!(ctx.contains("CTO"));
        assert!(ctx.contains("Fiscalía"));

        // 5) Extracción de modelo sugerido ante 404 de Gemini y migración de modelos retirados
        let msg = "This model models/gemini-2.0-flash is no longer available to new users. Please update your code to use models/gemini-2.5-flash for the latest features and improvements.";
        assert_eq!(
            extraer_modelo_sugerido_gemini(msg),
            Some("gemini-2.5-flash".to_string())
        );
        assert_eq!(
            crate::config::normalizar_modelo_gemini("models/gemini-2.0-flash"),
            "gemini-2.5-flash"
        );
        assert_eq!(
            crate::config::normalizar_modelo_gemini("models/gemini-3-flash-preview"),
            "gemini-3-flash-preview"
        );
    }

    #[test]
    fn test_fase0_saneamiento_ninguna_se_fija_y_observaciones() {
        // 1) "sin ninguna excusa" NO debe activar dice_ningun_motivo
        assert!(!detectar_dice_ningun_motivo(
            "la fiscal no compareció sin ninguna excusa"
        ));
        assert!(detectar_dice_ningun_motivo(
            "¿se realizó?: sí. motivo (si no se realizó): ninguno"
        ));

        // 2) "se fija" contextual: cuando se realizó y se fija fecha para continuar/lectura, NO fuerza NO
        assert!(!detectar_patron_fracaso_contextual(
            "se realizó audiencia preparatoria y se fija fecha para juicio oral"
        ));
        assert!(!detectar_patron_fracaso_contextual(
            "se efectuó acusación y se fija lectura de fallo"
        ));
        assert!(detectar_patron_fracaso_contextual(
            "se fija nueva fecha para el día 20 de agosto"
        ));
        assert!(detectar_patron_fracaso_contextual(
            "fracsa por solicitud de la fiscalía"
        ));

        // 3) No forzar "Sin observaciones adicionales"
        assert_eq!(limpiar_observacion_vacia("Sin observaciones adicionales".into()), "");
        assert_eq!(limpiar_observacion_vacia("Ninguna".into()), "");
        assert_eq!(
            limpiar_observacion_vacia("Reprogramada para mayo".into()),
            "Reprogramada para mayo"
        );
    }

    #[test]
    fn test_fase2_invariantes_defensoria_vs_heuristicas_adaptables() {
        use crate::aprendizaje::{AliasEstadistico, EjemploPositivo};
        use crate::models::{AudienciaInput, ProcesoHabitual};

        let mut mem = MemoriaAprendizaje::default();
        // Llenar masa mínima para activar el motor local
        for i in 0..6 {
            mem.ejemplos_aciertos.push(EjemploPositivo {
                id: format!("si-{}", i),
                registrada: "2025-08-10T10:00:00-05:00".into(),
                proveedor: "openai".into(),
                modelo: "gpt-5-mini".into(),
                texto_anonimizado: "Se realizó audiencia preparatoria sin novedad".into(),
                salida_anonimizada: AudienciaInput {
                    radicado: "PROC - 202500001".into(),
                    tipo: "Audiencia preparatoria".into(),
                    fecha: "10/08/2025".into(),
                    hora: "09:00".into(),
                    juzgado: "Juzgado 1 Penal".into(),
                    realizada: "SI".into(),
                    motivo: String::new(),
                    observaciones: String::new(),
                },
                reglas_inyectadas: Vec::new(),
                defensor_clave: String::new(),
            });
            mem.ejemplos_aciertos.push(EjemploPositivo {
                id: format!("no-{}", i),
                registrada: "2025-08-10T10:00:00-05:00".into(),
                proveedor: "openai".into(),
                modelo: "gpt-5-mini".into(),
                texto_anonimizado: "Fracasó audiencia porque el fiscal no se conectó".into(),
                salida_anonimizada: AudienciaInput {
                    radicado: "PROC - 202500002".into(),
                    tipo: "Audiencia concentrada".into(),
                    fecha: "10/08/2025".into(),
                    hora: "14:00".into(),
                    juzgado: "Juzgado 3 Cto Penal".into(),
                    realizada: "NO".into(),
                    motivo: "Fiscalía".into(),
                    observaciones: String::new(),
                },
                reglas_inyectadas: Vec::new(),
                defensor_clave: String::new(),
            });
        }

        let mut priors = IndicePriorsExcel::default();
        priors.horas_freq.insert(15, 20);
        priors.horas_freq.insert(3, 0);
        priors.procesos_por_numero.insert(
            "200016001075202599999".into(),
            ProcesoHabitual {
                radicado_completo: "JUAN PEREZ - 200016001075202599999".into(),
                juzgado_habitual: "Juzgado 3 Cto Penal".into(),
                tipo_habitual: "Audiencia de juicio oral".into(),
                frecuencia: 4,
                defensor_habitual: String::new(),
                ..Default::default()
            },
        );

        let motor = MotorEstadisticoLocal::entrenar_desde_memorias(&MemoriaAprendizaje::default(), &mem);

        // 1) Invariantes Defensoría: causa principal (Fiscalía) vence a reacción (Defensor Público),
        //    CTO se preserva y hora 03 sin AM se resuelve a 15 con prior laboral + radicado enriquecido
        let raw_llm = json!({
            "radicado": "200016001075202599999",
            "tipo_audiencia": "Audiencia de juicio oral",
            "fecha": "20/08/2025",
            "hora": "03",
            "minuto": "30",
            "juzgado": "Juzgado 3 Cto Penal",
            "se_realizo": "NO",
            "motivo": "Defensor Público",
            "observaciones": ""
        });
        let texto = "Audiencia 200016001075202599999 a las 3:30 en Juzgado 3 Cto Penal. La fiscal no se conectó y por ello solicité reprogramar para el día 26 de septiembre de 2025";
        let out = arbitrar_salida_hibrida(
            texto,
            &raw_llm,
            &mem,
            &priors,
            vec!["r1".into()],
            Vec::new(),
            &motor,
        );
        assert_eq!(out.motivo, "Fiscalía");
        assert_eq!(out.juzgado, "Juzgado 3 Cto Penal");
        assert_eq!(out.hora, "15");
        assert_eq!(out.radicado, "JUAN PEREZ - 200016001075202599999");
        assert!(out.observaciones.contains("Causas secundarias: Defensor Público"));
        assert!(out.observaciones.contains("Reprogramada para: 26 de septiembre de 2025"));
        assert!(out.prediccion_local.is_some());

        // 2) Heurísticas estadísticamente adaptables: si el usuario rechaza sufijos y "se fija"->SI,
        //    el sistema deja de imponerlos y aplica alias validado
        mem.preferencias_estilo.incluir_causas_secundarias_alpha = 1.0;
        mem.preferencias_estilo.incluir_causas_secundarias_beta = 8.0;
        mem.preferencias_estilo.incluir_reprogramacion_alpha = 1.0;
        mem.preferencias_estilo.incluir_reprogramacion_beta = 8.0;
        mem.preferencias_estilo.se_fija_aplazamiento_alpha = 1.0;
        mem.preferencias_estilo.se_fija_aplazamiento_beta = 6.0;
        mem.tabla_alias.push(AliasEstadistico {
            campo: "juzgado".into(),
            entrada_norm: crate::estadistica_ia::normalizar_clave_entidad(
                "Juzgado 3 Penal del Circuito",
            ),
            canonico: "Juzgado 3 Penal del Circuito Valledupar".into(),
            alpha: 7.0,
            beta: 1.0,
            ultima_actualizacion: "2025-08-18T10:00:00-05:00".into(),
            defensor_alcance: "*".into(),
            defensores_confirmantes: Vec::new(),
        });

        let raw_adapt = json!({
            "radicado": "RAD-55",
            "tipo_audiencia": "Audiencia concentrada",
            "fecha": "21/08/2025",
            "hora": "09",
            "minuto": "00",
            "juzgado": "Juzgado Tercero Penal del Circuito",
            "se_realizo": "SI",
            "motivo": "",
            "observaciones": ""
        });
        let out_adapt = arbitrar_salida_hibrida(
            "En Juzgado 3 Penal del Circuito se fija fecha próxima audiencia",
            &raw_adapt,
            &mem,
            &priors,
            Vec::new(),
            Vec::new(),
            &motor,
        );
        assert_eq!(out_adapt.juzgado, "Juzgado 3 Penal del Circuito Valledupar");
        assert_eq!(out_adapt.se_realizo, "SI");
        assert_eq!(out_adapt.observaciones, "");

        // Mismo texto anterior con sufijos desactivados ya no agrega "Causas secundarias" ni "Reprogramada"
        let out_sin_sufijos = arbitrar_salida_hibrida(
            texto,
            &raw_llm,
            &mem,
            &priors,
            Vec::new(),
            Vec::new(),
            &motor,
        );
        assert!(!out_sin_sufijos.observaciones.contains("Causas secundarias:"));
        assert!(!out_sin_sufijos.observaciones.contains("Reprogramada para:"));

        // 3) Prompt enriquecido incluye top-5 juzgados/tipos y proceso conocido
        let cands = CandidatosPrompt {
            juzgados_top: vec!["Juzgado 3 Cto Penal".into()],
            tipos_top: vec!["Audiencia de juicio oral".into()],
            radicado_vinculado: priors.procesos_por_numero.get("200016001075202599999").cloned(),
            siglas_resueltas: Vec::new(),
            patrones_inferidos: Vec::new(),
        };
        let prompt = construir_prompt_con_candidatos(texto, 2025, "", Some(&cands));
        assert!(prompt.contains("CANDIDATOS ESTADÍSTICOS LOCALES"));
        assert!(prompt.contains("JUAN PEREZ - 200016001075202599999"));
        assert!(prompt.contains("Juzgado 3 Cto Penal"));
    }

    #[test]
    fn test_fase4_diagnostico_export_enriquecido_y_harness_prequential() {
        use crate::aprendizaje::{
            aplicar_analisis_cluster_en, cargar_memoria_en, exportar_aprendizaje_con_catalogos_en,
            obtener_cluster_listo_para_inducir_en, obtener_diagnostico_aprendizaje_en,
            registrar_resultado_con_traza_en, AnalisisCorreccionIa, NOMBRE_ARCHIVO_MEMORIA,
        };
        use crate::models::AudienciaInput;
        use std::fs;
        use std::time::{SystemTime, UNIX_EPOCH};

        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("lokus_fase4_e2e_{}", stamp));
        let ruta = dir.join(NOMBRE_ARCHIVO_MEMORIA);
        let descargas = dir.join("descargas");
        fs::create_dir_all(&dir).unwrap();

        // 1) Evaluación offline prequential (arranque en frío vs pos-aprendizaje)
        //    Simulamos un LLM ruidoso que al inicio devuelve "" en realizada/motivo para casos locales,
        //    midiendo mejora del árbitro híbrido tras aprender de las primeras iteraciones.
        let mut casos_preq = Vec::new();
        for i in 0..8 {
            casos_preq.push((
                format!("Audiencia concentrada proceso {} en Juzgado 3 CTO Penal se efectuó correctamente", i),
                "SI",
                "",
            ));
            casos_preq.push((
                format!("Juicio oral proceso {} en Juzgado 2 Penal se reprogramó porque el INPEC no trasladó", i),
                "NO",
                "INPEC",
            ));
        }

        let mut f1_frio_aciertos = 0usize;
        let mut f1_post_aciertos = 0usize;
        let priors = IndicePriorsExcel::default();

        for (idx, (texto, real_esperada, mot_esperado)) in casos_preq.iter().enumerate() {
            let mem_actual = cargar_memoria_en(&ruta);
            let motor =
                MotorEstadisticoLocal::entrenar_desde_memorias(memoria_base_embebida(), &mem_actual);
            // LLM parcial/indeciso para medir aporte estadístico local
            let raw_parcial = json!({
                "radicado": format!("CARLOS MENDOZA - 20001600107520250088{}", idx % 10),
                "tipo_audiencia": "Audiencia concentrada",
                "fecha": "20/08/2025",
                "hora": "09",
                "minuto": "00",
                "juzgado": "Juzgado 3 CTO Penal",
                "se_realizo": if idx < 4 { "SI" } else { "" },
                "motivo": "",
                "observaciones": ""
            });
            let pred_out = arbitrar_salida_hibrida(
                texto,
                &raw_parcial,
                &mem_actual,
                &priors,
                Vec::new(),
                Vec::new(),
                &motor,
            );
            let correcto = pred_out.se_realizo == *real_esperada
                && (*real_esperada == "SI" || pred_out.motivo == *mot_esperado);
            if idx < 4 {
                if correcto {
                    f1_frio_aciertos += 1;
                }
            } else if idx >= 10 && correcto {
                f1_post_aciertos += 1;
            }

            let pred_in = AudienciaInput {
                radicado: pred_out.radicado,
                tipo: pred_out.tipo_audiencia,
                fecha: pred_out.fecha,
                hora: "09:00".into(),
                juzgado: pred_out.juzgado,
                realizada: pred_out.se_realizo,
                motivo: pred_out.motivo,
                observaciones: pred_out.observaciones,
            };
            let mut gt = pred_in.clone();
            gt.radicado = "CARLOS MENDOZA - 200016001075202500888".into();
            gt.realizada = (*real_esperada).into();
            gt.motivo = (*mot_esperado).into();

            registrar_resultado_con_traza_en(
                &ruta,
                texto,
                &pred_in,
                &gt,
                "openai",
                "gpt-5-mini",
                &[],
            )
            .unwrap();

            if let Some((cid, corrs)) = obtener_cluster_listo_para_inducir_en(&ruta) {
                let ids: Vec<String> = corrs.iter().map(|c| c.id.clone()).collect();
                aplicar_analisis_cluster_en(
                    &ruta,
                    &cid,
                    &ids,
                    &AnalisisCorreccionIa {
                        es_error_de_ia: true,
                        tipo_error: "realizacion".into(),
                        regla: "Si INPEC no trasladó marcar NO con motivo INPEC".into(),
                        confianza: 0.92,
                        necesita_aclaracion: false,
                        pregunta: String::new(),
                    },
                )
                .unwrap();
            }
        }

        // Tramo final (últimos 6 casos) debe superar ampliamente la línea base inicial
        assert!(
            f1_post_aciertos >= 5,
            "Tramo post-aprendizaje esperados >=5/6 aciertos, hubo {} (frío={})",
            f1_post_aciertos,
            f1_frio_aciertos
        );

        // 2) Diagnóstico completo para desarrollador y exportación enriquecida 100% anonimizada
        let diag = obtener_diagnostico_aprendizaje_en(&ruta);
        assert!(diag.metricas_por_campo.len() == 8);
        assert!(!diag.metricas_por_modelo.is_empty());
        assert!(diag.aciertos_totales > 0);
        assert!(diag.llamadas_induccion_llm_total <= 3);

        let archivo_exp = exportar_aprendizaje_con_catalogos_en(
            &ruta,
            &descargas,
            &["Juzgado 3 CTO Penal CARLOS MENDOZA".into()],
            &[],
        )
        .unwrap();
        let json_txt = fs::read_to_string(&archivo_exp).unwrap();
        let parsed: Value = serde_json::from_str(&json_txt).unwrap();
        assert!(parsed.get("metricas_por_campo").is_some());
        assert!(parsed.get("metricas_por_modelo").is_some());
        assert!(parsed.get("preferencias_estilo").is_some());
        assert!(parsed.get("total_ejemplos_aciertos").is_some());
        assert!(parsed.get("llamadas_induccion_llm_total").is_some());
        assert!(!json_txt.contains("CARLOS MENDOZA"), "PII filtrada en export");
        assert!(!json_txt.contains("200016001075202500888"), "Radicado filtrado en export");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_arbitraje_no_corrompe_llm_valido_con_historial_sesgado_y_tolera_sin_tildes() {
        use crate::aprendizaje::EjemploPositivo;
        use crate::models::{AudienciaInput, ProcesoHabitual};

        // Historial fuertemente desbalanceado: 10 SI y 6 NO todos "Fiscalía"
        let mut mem = MemoriaAprendizaje::default();
        for i in 0..10 {
            mem.ejemplos_aciertos.push(EjemploPositivo {
                id: format!("si-{}", i),
                registrada: String::new(),
                proveedor: "openai".into(),
                modelo: "gpt-5-mini".into(),
                defensor_clave: String::new(),
                texto_anonimizado: "Audiencia de juicio oral instalada normalmente en juzgado penal".into(),
                salida_anonimizada: AudienciaInput {
                    radicado: "PROC - 202500001".into(),
                    tipo: "Audiencia de juicio oral".into(),
                    fecha: "10/08/2025".into(),
                    hora: "09:00".into(),
                    juzgado: "Juzgado 1 Penal".into(),
                    realizada: "SI".into(),
                    motivo: String::new(),
                    observaciones: String::new(),
                },
                reglas_inyectadas: Vec::new(),
            });
        }
        for i in 0..6 {
            mem.ejemplos_aciertos.push(EjemploPositivo {
                id: format!("fisc-{}", i),
                registrada: String::new(),
                proveedor: "openai".into(),
                modelo: "gpt-5-mini".into(),
                defensor_clave: String::new(),
                texto_anonimizado: "Audiencia aplazada porque la fiscal no asistio a sala".into(),
                salida_anonimizada: AudienciaInput {
                    radicado: "PROC - 202500002".into(),
                    tipo: "Audiencia de juicio oral".into(),
                    fecha: "10/08/2025".into(),
                    hora: "14:00".into(),
                    juzgado: "Juzgado 1 Penal".into(),
                    realizada: "NO".into(),
                    motivo: "Fiscalía".into(),
                    observaciones: String::new(),
                },
                reglas_inyectadas: Vec::new(),
            });
        }

        let mut priors = IndicePriorsExcel::default();
        priors.procesos_por_numero.insert(
            "200016001075202577777".into(),
            ProcesoHabitual {
                radicado_completo: "MARIA TORRES - 20001-60-01075-2025-77777".into(),
                juzgado_habitual: "Juzgado 2 Cto Penal".into(),
                tipo_habitual: "Audiencia preparatoria".into(),
                defensor_habitual: String::new(),
                frecuencia: 2,
                ..Default::default()
            },
        );

        let motor = MotorEstadisticoLocal::entrenar_desde_memorias(&MemoriaAprendizaje::default(), &mem);

        // 1) Caso nuevo donde el LLM devuelve válidamente NO + Juez con redacción no listada en inferir_motivos:
        //    el clasificador sesgado hacia SI / Fiscalía NO debe sobrescribir la salida válida del LLM.
        let raw_llm = json!({
            "radicado": "20001-60-01075-2025-77777",
            "tipo_audiencia": "",
            "fecha": "22/08/2025",
            "hora": "03",
            "minuto": "15",
            "juzgado": "",
            "se_realizo": "NO",
            "motivo": "Juez",
            "observaciones": ""
        });
        let out = arbitrar_salida_hibrida(
            "Audiencia de juicio oral en juzgado penal 20001-60-01075-2025-77777. El titular tuvo cita medica impostergable.",
            &raw_llm,
            &mem,
            &priors,
            Vec::new(),
            Vec::new(),
            &motor,
        );
        assert_eq!(out.se_realizo, "NO", "No debe sobrescribir NO válido con SI");
        assert_eq!(out.motivo, "Juez", "No debe sobrescribir Juez válido con Fiscalía");
        assert_eq!(out.radicado, "MARIA TORRES - 20001-60-01075-2025-77777");
        assert_eq!(out.juzgado, "Juzgado 2 Cto Penal");
        assert_eq!(out.tipo_audiencia, "Audiencia preparatoria");

        // 2) Texto sin tildes debe respetar jerarquía Defensoría (Fiscalía > Defensor Público)
        let (mot_sin_tilde, sec_sin_tilde) =
            inferir_motivos("La fiscal no se conecto y por eso solicite reprogramar la diligencia");
        assert_eq!(mot_sin_tilde, "Fiscalía");
        assert!(sec_sin_tilde.contains(&"Defensor Público".to_string()));
    }

    #[test]
    fn test_harness_prequential_multiclase_macro_f1_entidades_y_reduccion_llm() {
        use crate::aprendizaje::{
            aplicar_analisis_cluster_en, cargar_memoria_en,
            obtener_cluster_listo_para_inducir_en, registrar_resultado_con_traza_en,
            AnalisisCorreccionIa, NOMBRE_ARCHIVO_MEMORIA,
        };
        use crate::models::AudienciaInput;
        use std::fs;
        use std::time::{SystemTime, UNIX_EPOCH};

        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("lokus_preq_multi_{}", stamp));
        let ruta = dir.join(NOMBRE_ARCHIVO_MEMORIA);
        fs::create_dir_all(&dir).unwrap();

        // Banco sintético anonimizado multi-clase (SI + 4 causales distintas + normalización juzgado/tipo)
        let plantilla_casos: Vec<(&str, &str, &str, &str, &str)> = vec![
            (
                "Audiencia concentrada en Juzgado 3 CTO Penal [PROCESADO] efectuada con normalidad",
                "SI",
                "",
                "Juzgado 3 Cto Penal",
                "Audiencia concentrada",
            ),
            (
                "Juicio oral en Juzgado 2 Penal [PROCESADO] aplazado porque INPEC no realizo traslado",
                "NO",
                "INPEC",
                "Juzgado 2 Penal",
                "Audiencia de juicio oral",
            ),
            (
                "Preparatoria en Juzgado 1 Penal [PROCESADO] suspendida porque fiscalia solicito preacuerdo",
                "NO",
                "Fiscalía",
                "Juzgado 1 Penal",
                "Audiencia preparatoria",
            ),
            (
                "Control de legalidad en Juzgado 4 MPAL [PROCESADO] no asistio abogado contractual",
                "NO",
                "Defensor Confianza",
                "Juzgado 4 MPAL",
                "Audiencia de control de legalidad",
            ),
            (
                "Acusacion en Juzgado 5 Penal [PROCESADO] fracasa porque titular esta en comision",
                "NO",
                "Juez",
                "Juzgado 5 Penal",
                "Audiencia de acusación",
            ),
            (
                "Verificacion en Juzgado 4 MPAL [PROCESADO] efectuada correctamente",
                "SI",
                "",
                "Juzgado 4 MPAL",
                "Audiencia de verificación de cumplimiento",
            ),
        ];

        let mut preds_frio: Vec<(String, String)> = Vec::new();
        let mut reals_frio: Vec<(String, String)> = Vec::new();
        let mut preds_post: Vec<(String, String)> = Vec::new();
        let mut reals_post: Vec<(String, String)> = Vec::new();
        let mut juz_exactos_post = 0usize;
        let mut total_post = 0usize;
        let mut total_correcciones_registradas = 0usize;
        let priors = IndicePriorsExcel::default();

        // 6 rondas prequential (36 casos) simulando un LLM que al inicio expande mal CTO/MPAL y omite realizada/motivo
        for ronda in 0..6 {
            for (idx_c, (texto, real_gt, mot_gt, juz_gt, tipo_gt)) in
                plantilla_casos.iter().enumerate()
            {
                let mem_actual = cargar_memoria_en(&ruta);
                let motor = MotorEstadisticoLocal::entrenar_desde_memorias(
                    memoria_base_embebida(),
                    &mem_actual,
                );
                let raw_juz = match *juz_gt {
                    "Juzgado 3 Cto Penal" => "Juzgado 3 Circuito Penal",
                    "Juzgado 4 MPAL" => "Juzgado 4 Municipal",
                    other => other,
                };
                let raw_llm = json!({
                    "radicado": "[PROCESADO] - [RADICADO]",
                    "tipo_audiencia": *tipo_gt,
                    "fecha": "18/08/2025",
                    "hora": "09",
                    "minuto": "00",
                    "juzgado": raw_juz,
                    "se_realizo": "",
                    "motivo": "",
                    "observaciones": ""
                });
                let out = arbitrar_salida_hibrida(
                    &format!("{} caso r{} c{}", texto, ronda, idx_c),
                    &raw_llm,
                    &mem_actual,
                    &priors,
                    Vec::new(),
                    Vec::new(),
                    &motor,
                );

                if ronda == 0 {
                    preds_frio.push((out.se_realizo.clone(), out.motivo.clone()));
                    reals_frio.push(((*real_gt).into(), (*mot_gt).into()));
                } else if ronda == 5 {
                    preds_post.push((out.se_realizo.clone(), out.motivo.clone()));
                    reals_post.push(((*real_gt).into(), (*mot_gt).into()));
                    total_post += 1;
                    if out.juzgado == *juz_gt {
                        juz_exactos_post += 1;
                    }
                }

                let pred_in = AudienciaInput {
                    radicado: out.radicado,
                    tipo: out.tipo_audiencia,
                    fecha: out.fecha,
                    hora: "09:00".into(),
                    juzgado: out.juzgado,
                    realizada: out.se_realizo,
                    motivo: out.motivo,
                    observaciones: out.observaciones,
                };
                let gt_in = AudienciaInput {
                    radicado: "[PROCESADO] - [RADICADO]".into(),
                    tipo: (*tipo_gt).into(),
                    fecha: "18/08/2025".into(),
                    hora: "09:00".into(),
                    juzgado: (*juz_gt).into(),
                    realizada: (*real_gt).into(),
                    motivo: (*mot_gt).into(),
                    observaciones: String::new(),
                };

                let (res_reg, _) = registrar_resultado_con_traza_en(
                    &ruta,
                    &format!("{} caso r{} c{}", texto, ronda, idx_c),
                    &pred_in,
                    &gt_in,
                    "openai",
                    "gpt-5-mini",
                    &[],
                )
                .unwrap();
                if res_reg.hubo_correccion {
                    total_correcciones_registradas += 1;
                }

                if let Some((cid, corrs)) = obtener_cluster_listo_para_inducir_en(&ruta) {
                    let ids: Vec<String> = corrs.iter().map(|c| c.id.clone()).collect();
                    aplicar_analisis_cluster_en(
                        &ruta,
                        &cid,
                        &ids,
                        &AnalisisCorreccionIa {
                            es_error_de_ia: true,
                            tipo_error: "general".into(),
                            regla: format!("Regla inducida para clúster {}", cid),
                            confianza: 0.9,
                            necesita_aclaracion: false,
                            pregunta: String::new(),
                        },
                    )
                    .unwrap();
                }
            }
        }

        let macro_f1_etiqueta = |preds: &[(String, String)], reals: &[(String, String)]| -> f64 {
            let clases = ["SI", "INPEC", "Fiscalía", "Defensor Confianza", "Juez"];
            let label = |p: &(String, String)| -> String {
                if p.0 == "SI" {
                    "SI".into()
                } else {
                    p.1.clone()
                }
            };
            let mut sum = 0.0;
            for cl in clases {
                let tp = preds
                    .iter()
                    .zip(reals)
                    .filter(|(p, r)| label(p) == cl && label(r) == cl)
                    .count() as f64;
                let fp = preds
                    .iter()
                    .zip(reals)
                    .filter(|(p, r)| label(p) == cl && label(r) != cl)
                    .count() as f64;
                let fn_ = preds
                    .iter()
                    .zip(reals)
                    .filter(|(p, r)| label(p) != cl && label(r) == cl)
                    .count() as f64;
                let denom = 2.0 * tp + fp + fn_;
                if denom > 0.0 {
                    sum += (2.0 * tp) / denom;
                }
            }
            sum / clases.len() as f64
        };

        let f1_frio = macro_f1_etiqueta(&preds_frio, &reals_frio);
        let f1_post = macro_f1_etiqueta(&preds_post, &reals_post);
        assert!(
            f1_post > f1_frio && f1_post >= 0.80,
            "Macro-F1 debe mejorar tras aprendizaje prequential: frio={} post={}",
            f1_frio,
            f1_post
        );
        assert_eq!(juz_exactos_post, total_post, "Alias CTO aprendido debe resolver 100% en ronda final");

        let mem_fin = cargar_memoria_en(&ruta);
        let reduccion = 1.0
            - (mem_fin.llamadas_induccion_llm_total as f64
                / total_correcciones_registradas.max(1) as f64);
        assert!(
            reduccion >= 0.70,
            "Reducción LLM esperada >= 70%, obtenida {:.1}% (llamadas={}, correcciones={})",
            reduccion * 100.0,
            mem_fin.llamadas_induccion_llm_total,
            total_correcciones_registradas
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_contrato_api_formulario_esquema_catalogo_tildes_y_vacios() {
        // 1) Esquemas estructurados nativos para OpenAI (strict) y Gemini (sin additionalProperties)
        let oa = esquema_extraccion_audiencia_openai();
        assert_eq!(oa["type"], "json_schema");
        assert_eq!(oa["json_schema"]["strict"], true);
        assert_eq!(oa["json_schema"]["schema"]["additionalProperties"], false);
        assert_eq!(
            oa["json_schema"]["schema"]["properties"]["se_realizo"]["enum"],
            json!(["SI", "NO", ""])
        );
        assert!(oa["json_schema"]["schema"]["properties"]["motivo"]["enum"]
            .as_array()
            .unwrap()
            .contains(&json!("Defensor Confianza")));

        let gm = esquema_extraccion_audiencia_gemini();
        assert_eq!(gm["type"], "OBJECT");
        assert!(gm.get("additionalProperties").is_none());
        assert_eq!(gm["properties"]["se_realizo"]["enum"], json!(["SI", "NO", ""]));

        // Detección de error 400 por esquema no soportado para respaldo automático
        assert!(es_error_esquema_no_soportado(
            reqwest::StatusCode::BAD_REQUEST,
            "Invalid parameter: response_format json_schema is not supported on this model"
        ));
        assert!(!es_error_esquema_no_soportado(
            reqwest::StatusCode::UNAUTHORIZED,
            "Invalid API key"
        ));

        // 2) Prompt incluye los 17 tipos oficiales + tipos personalizados del usuario
        let prompt = construir_prompt_con_candidatos_y_catalogo(
            "Audiencia verificacion de cumplimiento",
            2026,
            "",
            None,
            &["Audiencia de sustitución de medida".into()],
        );
        assert!(prompt.contains("Audiencia de verificación de cumplimiento"));
        assert!(prompt.contains("Audiencia de incidente de reparación integral"));
        assert!(prompt.contains("- Audiencia de sustitución de medida"));
        assert!(!prompt.contains("(personalizado del usuario)"));
        assert!(!prompt.contains("Alegatos de conclusión, etc."));

        // Parseo tolerante cuando el modelo de respaldo envuelve JSON en texto breve
        let json_envuelto = parsear_json_limpio("Resultado:\n```json\n{\"se_realizo\":\"SI\"}\n```").unwrap();
        assert_eq!(json_envuelto["se_realizo"], "SI");

        // 3) Empate insensible a tildes en tipos y juzgados + limpieza de placeholders opcionales
        let mem = MemoriaAprendizaje::default();
        let priors = IndicePriorsExcel::default();
        let motor = MotorEstadisticoLocal::entrenar_desde_memorias(
            &MemoriaAprendizaje::default(),
            &mem,
        );
        let raw_sin_tildes = json!({
            "radicado": "CARLOS GOMEZ - 200016001075202600010",
            "tipo_audiencia": "Audiencia de verificacion de cumplimiento",
            "fecha": "15/08/2026",
            "hora": "No especificado",
            "minuto": "N/A",
            "juzgado": "Juzgado 1 Penal Municipal con Funcion de Control de Garantias de Valledupar",
            "se_realizo": "SI",
            "motivo": "Ninguno",
            "observaciones": "No especificado"
        });
        let out = arbitrar_salida_hibrida_con_catalogos(
            "Audiencia de verificacion de cumplimiento en Juzgado 1 Penal Municipal sin novedad",
            &raw_sin_tildes,
            &mem,
            &priors,
            Vec::new(),
            Vec::new(),
            &motor,
            &["Audiencia de sustitución de medida".into()],
            &[],
        );
        assert_eq!(out.tipo_audiencia, "Audiencia de verificación de cumplimiento");
        assert_eq!(out.tipo_otra, "");
        assert_eq!(
            out.juzgado,
            "Juzgado 1 Penal Municipal con Función de Control de Garantías de Valledupar"
        );
        assert_eq!(out.hora, "");
        assert_eq!(out.minuto, "");
        assert_eq!(out.motivo, "");
        assert_eq!(out.observaciones, "");

        // Tipo personalizado del usuario sin tilde también resuelve exacto y "Otra" literal limpia a ""
        assert_eq!(
            mapear_tipo_audiencia_con_usuario(
                "audiencia de sustitucion de medida",
                &["Audiencia de sustitución de medida".into()]
            ),
            ("Audiencia de sustitución de medida".into(), "".into())
        );
        assert_eq!(
            mapear_tipo_audiencia_con_usuario("Otra", &[]),
            ("".into(), "".into())
        );

        // No debe fusionar variantes jurídicas reales en juzgado
        assert_eq!(
            normalizar_juzgado_catalogo("Juzgado 2 Penal", &[]),
            "Juzgado 2 Penal"
        );
        assert_eq!(
            normalizar_juzgado_catalogo("Juzgado Segundo Penal", &[]),
            "Juzgado Segundo Penal"
        );
    }

    #[test]
    fn test_typos_reales_hora_irregular_instalada_adaptable_y_sigla_por_defensor() {
        // 1) Typos frecuentes y puntuación irregular de horas (inspirado en muestras reales)
        let pre = expandir_abreviaciones_y_compacto(
            "DESPCHO DE CONOCIEMIENTO VALLEDUPARA. SE INSTLO PREPARATORI PERO SOLCITO REPRGRAMACION DE DILIGNCIA. HORA. 12:00 / HORA; 8:00 / HORA: 2.30",
            2025,
        );
        assert!(pre.contains("Despacho"), "{}", pre);
        assert!(pre.contains("Conocimiento"), "{}", pre);
        assert!(pre.contains("Valledupar"), "{}", pre);
        assert!(pre.contains("Instaló"), "{}", pre);
        assert!(pre.contains("Preparatoria"), "{}", pre);
        assert!(pre.contains("Solicitó"), "{}", pre);
        assert!(pre.contains("Reprogramación"), "{}", pre);
        assert!(pre.contains("Diligencia"), "{}", pre);
        assert!(pre.contains("HORA: 12:00"), "{}", pre);
        assert!(pre.contains("HORA: 8:00"), "{}", pre);
        assert!(pre.contains("HORA: 2:30"), "{}", pre);

        // 2) "Se instaló pero se suspendió/reprogramó": adaptable por defensor en 2 correcciones,
        //    aislado de otros defensores, y NUNCA confunde "No se instaló"
        let mut mem = MemoriaAprendizaje::default();
        let priors = IndicePriorsExcel::default();
        let motor = MotorEstadisticoLocal::entrenar_desde_memorias(&MemoriaAprendizaje::default(), &mem);

        let texto_instalada =
            "Audiencia preparatoria en J10: se instaló la diligencia pero se suspendió y se reprogramó para el 20/08/2025";
        let raw_si = json!({
            "radicado": "PROCESADO - 200016001075202500555",
            "tipo_audiencia": "Audiencia preparatoria",
            "fecha": "18/08/2025",
            "hora": "09",
            "minuto": "00",
            "juzgado": "J10",
            "se_realizo": "SI",
            "motivo": "",
            "observaciones": "Se instaló y se reprogramó continuación."
        });

        // Por defecto (antes de aprender): fuerza NO
        let out_default = arbitrar_salida_hibrida_con_catalogos_y_defensor(
            texto_instalada,
            &raw_si,
            &mem,
            &priors,
            Vec::new(),
            Vec::new(),
            &motor,
            &[],
            &[],
            Some("Dra. Ana Pérez"),
        );
        assert_eq!(out_default.se_realizo, "NO");

        // Entrenar 2 correcciones de Ana marcando SI + asociando J10 -> Juzgado 10 Penal Municipal
        let pred_no = crate::models::AudienciaInput {
            radicado: "PROCESADO - 200016001075202500555".into(),
            tipo: "Audiencia preparatoria".into(),
            fecha: "18/08/2025".into(),
            hora: "09:00".into(),
            juzgado: "J10".into(),
            realizada: "NO".into(),
            motivo: "Juez".into(),
            observaciones: String::new(),
        };
        let fin_si = crate::models::AudienciaInput {
            juzgado: "Juzgado 10 Penal Municipal de Valledupar".into(),
            realizada: "SI".into(),
            motivo: String::new(),
            ..pred_no.clone()
        };
        let campos_corr = crate::aprendizaje::detectar_correcciones(&pred_no, &fin_si);
        for _ in 0..2 {
            crate::estadistica_ia::actualizar_alias_y_preferencias_en_memoria_para_defensor(
                &mut mem,
                texto_instalada,
                &pred_no,
                &fin_si,
                &campos_corr,
                "2025-08-18T10:00:00-05:00",
                Some("Dra. Ana Pérez"),
            );
        }

        // Ahora para Ana: respeta SI y resuelve J10 -> Juzgado 10 Penal Municipal de Valledupar
        let out_ana = arbitrar_salida_hibrida_con_catalogos_y_defensor(
            texto_instalada,
            &raw_si,
            &mem,
            &priors,
            Vec::new(),
            Vec::new(),
            &motor,
            &[],
            &[],
            Some("Dra. Ana Pérez"),
        );
        assert_eq!(out_ana.se_realizo, "SI");
        assert_eq!(out_ana.juzgado, "Juzgado 10 Penal Municipal de Valledupar");

        // Para otro defensor (Luis): sigue marcando NO y NO recibe el alias privado J10 de Ana
        let out_luis = arbitrar_salida_hibrida_con_catalogos_y_defensor(
            texto_instalada,
            &raw_si,
            &mem,
            &priors,
            Vec::new(),
            Vec::new(),
            &motor,
            &[],
            &[],
            Some("Dr. Luis Mora"),
        );
        assert_eq!(out_luis.se_realizo, "NO");
        assert_eq!(out_luis.juzgado, "J10");

        // Caso límite de negación: "No se instaló...", "no pudo ser instalada", "nunca se instaló"
        // y "no se instaló y se fija..." SIEMPRE deben marcar NO incluso para Ana
        for texto_neg in [
            "Audiencia preparatoria en J10: no se instaló la diligencia y se reprogramó para el 25/08/2025",
            "Audiencia preparatoria en J10: no pudo ser instalada por ausencia del juez y se reprogramó",
            "Audiencia preparatoria en J10: nunca se instaló y no quedó instalada, se fija fecha para mayo",
            "No se instaló la diligencia y se fija para el 10/09/2025",
            "SE SOLCITO REPRGRAMACION POR AGENDA DEL DESPCHO",
        ] {
            let out_neg = arbitrar_salida_hibrida_con_catalogos_y_defensor(
                texto_neg,
                &raw_si,
                &mem,
                &priors,
                Vec::new(),
                Vec::new(),
                &motor,
                &[],
                &[],
                Some("Dra. Ana Pérez"),
            );
            assert_eq!(
                out_neg.se_realizo, "NO",
                "caso '{}' jamás debe tratarse como SI",
                texto_neg
            );
        }

        // Invariante CTO/MPAL/Circuito: si el LLM devolvió "J10 CTO" o "J10 Circuito",
        // NO se sobrescribe con el alias de sigla desnuda J10 -> Municipal
        let raw_cto = json!({
            "radicado": "PROCESADO - 200016001075202500555",
            "tipo_audiencia": "Audiencia preparatoria",
            "fecha": "18/08/2025",
            "hora": "09",
            "minuto": "00",
            "juzgado": "J10 CTO",
            "se_realizo": "SI",
            "motivo": "",
            "observaciones": ""
        });
        let out_cto = arbitrar_salida_hibrida_con_catalogos_y_defensor(
            "Audiencia en J10 CTO realizada sin novedad",
            &raw_cto,
            &mem,
            &priors,
            Vec::new(),
            Vec::new(),
            &motor,
            &[],
            &[],
            Some("Dra. Ana Pérez"),
        );
        assert_eq!(out_cto.juzgado, "J10 CTO");

        // Aislamiento de alto q10 vía MotorEstadisticoLocal: si LLM devuelve juzgado vacío para Luis,
        // el alias de alta confianza (>= 0.55) de Ana NO debe filtrarse a Luis
        for _ in 0..6 {
            crate::estadistica_ia::actualizar_alias_y_preferencias_en_memoria_para_defensor(
                &mut mem,
                "Audiencia en J10 preparatoria",
                &pred_no,
                &fin_si,
                &campos_corr,
                "2025-08-18T10:00:00-05:00",
                Some("Dra. Ana Pérez"),
            );
        }
        let raw_juz_vacio = json!({
            "radicado": "OTRO - 470016001075202500888",
            "tipo_audiencia": "Audiencia preparatoria",
            "fecha": "19/08/2025",
            "hora": "10",
            "minuto": "00",
            "juzgado": "",
            "se_realizo": "SI",
            "motivo": "",
            "observaciones": ""
        });
        let motor_luis = MotorEstadisticoLocal::entrenar_desde_memorias_para_defensor(
            &MemoriaAprendizaje::default(),
            &mem,
            Some("Dr. Luis Mora"),
        );
        let out_luis_vacio = arbitrar_salida_hibrida_con_catalogos_y_defensor(
            "Audiencia en J10 preparatoria",
            &raw_juz_vacio,
            &mem,
            &priors,
            Vec::new(),
            Vec::new(),
            &motor_luis,
            &[],
            &[],
            Some("Dr. Luis Mora"),
        );
        assert_eq!(
            out_luis_vacio.juzgado, "",
            "Alias privado de alta confianza de Ana no debe filtrarse a Luis cuando juzgado viene vacío"
        );

        // 3) Prompt incluye bloque de siglas resueltas del Mapa de Conexiones
        let cands = CandidatosPrompt {
            juzgados_top: vec!["Juzgado 10 Penal Municipal de Valledupar".into()],
            tipos_top: vec!["Audiencia preparatoria".into()],
            radicado_vinculado: None,
            siglas_resueltas: vec![(
                "j10".into(),
                "Juzgado 10 Penal Municipal de Valledupar".into(),
            )],
            patrones_inferidos: Vec::new(),
        };
        let prompt = construir_prompt_con_candidatos(texto_instalada, 2025, "", Some(&cands));
        assert!(prompt.contains("Siglas habituales de este defensor (Mapa de Conexiones)"));
        assert!(prompt.contains("J10 => Juzgado 10 Penal Municipal de Valledupar"));
    }

    #[test]
    fn test_pilar2_esquemas_openai_gemini_consolidacion_resumenes_y_cluster_sin_sesgo() {
        use crate::aprendizaje::{
            CampoCorregido, CorreccionLoteConsolidacion, LoteConsolidacion,
            PatronTransversalExport, PerfilSinteticoDefensor, TelemetriaDisparoConsolidacion,
        };
        use crate::models::AudienciaInput;

        // 1) Validación recursiva de esquema OpenAI strict=true y esquema Gemini sin additionalProperties
        fn validar_openai_strict(v: &Value) {
            if let Some(obj) = v.as_object() {
                if obj.get("type").and_then(|t| t.as_str()) == Some("object") {
                    assert_eq!(
                        obj.get("additionalProperties"),
                        Some(&json!(false)),
                        "Falta additionalProperties: false en {:?}",
                        obj
                    );
                    if let Some(props) = obj.get("properties").and_then(|p| p.as_object()) {
                        let req = obj
                            .get("required")
                            .and_then(|r| r.as_array())
                            .expect("objeto debe definir required");
                        for k in props.keys() {
                            assert!(req.contains(&json!(k)), "Falta '{}' en required", k);
                        }
                    }
                }
                for val in obj.values() {
                    validar_openai_strict(val);
                }
            } else if let Some(arr) = v.as_array() {
                for val in arr {
                    validar_openai_strict(val);
                }
            }
        }
        fn validar_gemini_sin_additional(v: &Value) {
            if let Some(obj) = v.as_object() {
                assert!(
                    !obj.contains_key("additionalProperties"),
                    "Gemini no soporta additionalProperties: {:?}",
                    obj
                );
                for val in obj.values() {
                    validar_gemini_sin_additional(val);
                }
            } else if let Some(arr) = v.as_array() {
                for val in arr {
                    validar_gemini_sin_additional(val);
                }
            }
        }

        let oa = esquema_consolidacion_openai();
        assert_eq!(oa["type"], "json_schema");
        assert_eq!(oa["json_schema"]["strict"], true);
        validar_openai_strict(&oa["json_schema"]["schema"]);

        let gm = esquema_consolidacion_gemini();
        assert_eq!(gm["type"], "OBJECT");
        validar_gemini_sin_additional(&gm);

        // 2) Prompt de consolidación con ámbito real de defensor y patrones transversales
        let lote = LoteConsolidacion {
            ambito: "ana perez".into(),
            nombre_ambito: "Dra. Ana Pérez".into(),
            resumen_actual: "Ana prefiere conservar CTO".into(),
            version_resumen: 1,
            reglas_ambito: Vec::new(),
            correcciones_recientes: vec![CorreccionLoteConsolidacion {
                id: "c1".into(),
                fecha: "2025-08-20".into(),
                defensor_clave: "ana perez".into(),
                campo_principal: "juzgado".into(),
                texto_anonimizado: "Audiencia de [PROCESADO] rad [RADICADO] en Juzgado 3 CTO".into(),
                cambios: Vec::new(),
                nota_usuario: "Mantener CTO".into(),
                estado: "pendiente".into(),
            }],
            metricas_resumen: Vec::new(),
            patrones_transversales: vec![PatronTransversalExport {
                firma: "motivo:Fiscalía".into(),
                campo: "motivo".into(),
                ocurrencias: 3,
                defensores_distintos: 2,
                ejemplo_anonimizado: "[PROCESADO] fiscal no vino".into(),
            }],
            watermark_ids: vec!["c1".into()],
            snapshot_extracciones: 6,
            telemetria_disparo: TelemetriaDisparoConsolidacion::default(),
            ..Default::default()
        };
        let prompt_cons = construir_prompt_consolidacion(&lote);
        assert!(prompt_cons.contains("ana perez"));
        assert!(prompt_cons.contains("Dra. Ana Pérez"));
        assert!(prompt_cons.contains("[PROCESADO]"));
        assert!(prompt_cons.contains("PATRONES TRANSVERSALES"));

        // 3) Prompt de extracción inyecta resúmenes consolidados general + defensor
        let prompt_ext = construir_prompt_con_candidatos_y_resumenes(
            "Audiencia preparatoria en J10",
            2025,
            "",
            None,
            &[],
            Some("Criterio general consolidado"),
            Some("Perfil sintético de Ana"),
        );
        assert!(prompt_ext.contains("CRITERIOS GENERALES CONSOLIDADOS (TRANSVERSALES)"));
        assert!(prompt_ext.contains("Criterio general consolidado"));
        assert!(prompt_ext.contains("PLAYBOOK / PERFIL SINTÉTICO DEL DEFENSOR"));
        assert!(prompt_ext.contains("Perfil sintético de Ana"));

        // 4) Prompt de clúster no pre-sesga literal `"necesita_aclaracion": false`
        let base_aud = AudienciaInput {
            radicado: "P - 200016001075202500001".into(),
            tipo: "Audiencia preparatoria".into(),
            fecha: "15/08/2025".into(),
            hora: "09:00".into(),
            juzgado: "Juzgado 1 Penal".into(),
            realizada: "SI".into(),
            motivo: String::new(),
            observaciones: String::new(),
        };
        let corr_ex = CorreccionIa {
            id: "c1".into(),
            registrada: String::new(),
            proveedor: "openai".into(),
            modelo: "gpt-5-mini".into(),
            texto_original: "Texto 1".into(),
            prediccion: base_aud.clone(),
            final_usuario: base_aud.clone(),
            campos: vec![CampoCorregido {
                campo: "juzgado".into(),
                valor_ia: "J1".into(),
                valor_usuario: "J2".into(),
            }],
            estado: "pendiente".into(),
            regla_generada: String::new(),
            regla_id_asociada: String::new(),
            pregunta_ia: String::new(),
            nota_usuario: String::new(),
            exportada: false,
            defensor_clave: String::new(),
        };
        let prompt_cluster = construir_prompt_analisis_cluster(&[corr_ex.clone(), corr_ex]);
        assert!(!prompt_cluster.contains("\"necesita_aclaracion\": false,"));

        // 5) Arbitraje con `memoria_base` (Brechas B y H) aplica preferencia sintética heredada desde `base`
        let mut base = MemoriaAprendizaje::default();
        let mut pref_ana = PreferenciasEstilo::default();
        pref_ana.instalada_reprogramada_si_alpha = 6.0;
        pref_ana.instalada_reprogramada_si_beta = 1.0;
        base.preferencias_por_defensor.insert("Dra. Ana Pérez".into(), pref_ana);
        base.perfiles_sinteticos.insert(
            "ana perez".into(),
            PerfilSinteticoDefensor {
                ambito: "ana perez".into(),
                nombre_mostrar: "Dra. Ana Pérez".into(),
                resumen: "Instalada luego reprogramada cuenta como SI".into(),
                version: 1,
                ultima_actualizacion: String::new(),
            },
        );
        let local = MemoriaAprendizaje::default();
        let priors = IndicePriorsExcel::default();
        let motor = MotorEstadisticoLocal::entrenar_desde_memorias_para_defensor(
            &base,
            &local,
            Some("Dra. Ana Pérez"),
        );
        let raw_si = json!({
            "radicado": "PROC - 200016001075202500555",
            "tipo_audiencia": "Audiencia preparatoria",
            "fecha": "18/08/2025",
            "hora": "09",
            "minuto": "00",
            "juzgado": "J10",
            "se_realizo": "SI",
            "motivo": "",
            "observaciones": ""
        });
        let out_b = arbitrar_salida_hibrida_con_base_catalogos_y_defensor(
            "Se instaló la audiencia preparatoria pero luego se reprogramó",
            &raw_si,
            &base,
            &local,
            &priors,
            Vec::new(),
            Vec::new(),
            &motor,
            &[],
            &[],
            Some("Dra. Ana Pérez"),
        );
        assert_eq!(out_b.se_realizo, "SI");
    }

    #[test]
    fn test_prompt_y_arbitraje_patrones_generales_sugerencia_suave_sin_imponer() {
        use crate::aprendizaje::CampoCorregido;
        use crate::config::AppSettings;
        use crate::estadistica_ia::{
            actualizar_alias_y_preferencias_en_memoria_para_defensor,
            seleccionar_candidatos_prompt_para_defensor,
        };
        use crate::models::AudienciaInput;

        let mut mem = MemoriaAprendizaje::default();
        let def = Some("Dra. Ana Pérez");
        let base_aud = AudienciaInput {
            radicado: "PROC - 200016001075202500555".into(),
            tipo: "Audiencia preparatoria".into(),
            fecha: "18/08/2025".into(),
            hora: "09:00".into(),
            juzgado: String::new(),
            realizada: "SI".into(),
            motivo: String::new(),
            observaciones: String::new(),
        };

        // Entrenar J10, J9, J3 -> Municipal (1 vez c/u) y JPM1, JPM2 -> Promiscuo Aguachica
        for (ab, full) in [
            ("J10", "Juzgado 10 Penal Municipal"),
            ("J9", "Juzgado 9 Penal Municipal"),
            ("J3", "Juzgado 3 Penal Municipal"),
            ("JPM1", "Juzgado 1 Promiscuo Municipal de Aguachica"),
            ("JPM2", "Juzgado 2 Promiscuo Municipal de Aguachica"),
        ] {
            let mut pred = base_aud.clone();
            pred.juzgado = ab.into();
            let mut fin = base_aud.clone();
            fin.juzgado = full.into();
            actualizar_alias_y_preferencias_en_memoria_para_defensor(
                &mut mem,
                &format!("{} audiencia preparatoria", ab),
                &pred,
                &fin,
                &[CampoCorregido {
                    campo: "juzgado".into(),
                    valor_ia: pred.juzgado.clone(),
                    valor_usuario: fin.juzgado.clone(),
                }],
                "2025-08-18T10:00:00-05:00",
                def,
            );
        }

        // Entrenar abreviación exacta validada (2 veces): JO -> Audiencia de juicio oral y EPMS2 -> Juzgado 2 EPMS
        for _ in 0..2 {
            let mut pred = base_aud.clone();
            pred.tipo = "JO".into();
            pred.juzgado = "EPMS 02".into();
            let mut fin = base_aud.clone();
            fin.tipo = "Audiencia de juicio oral".into();
            fin.juzgado = "Juzgado 2 de Ejecución de Penas y Medidas de Seguridad de Valledupar".into();
            actualizar_alias_y_preferencias_en_memoria_para_defensor(
                &mut mem,
                "JO en EPMS 02 realizada sin novedad",
                &pred,
                &fin,
                &[
                    CampoCorregido {
                        campo: "tipo".into(),
                        valor_ia: pred.tipo.clone(),
                        valor_usuario: fin.tipo.clone(),
                    },
                    CampoCorregido {
                        campo: "juzgado".into(),
                        valor_ia: pred.juzgado.clone(),
                        valor_usuario: fin.juzgado.clone(),
                    },
                ],
                "2025-08-19T10:00:00-05:00",
                def,
            );
        }

        let priors = IndicePriorsExcel::default();
        let settings = AppSettings::default();

        // 1) Prompt recibe sugerencia suave para J4 y JPM4 nunca vistos
        let cands_j4 = seleccionar_candidatos_prompt_para_defensor(
            "J4 audiencia preparatoria",
            &mem,
            &settings,
            &priors,
            def,
        );
        let prompt_j4 = construir_prompt_con_candidatos(
            "J4 audiencia preparatoria",
            2025,
            "",
            Some(&cands_j4),
        );
        assert!(prompt_j4.contains("Abreviaciones inferidas por patrón consistente del defensor"));
        assert!(prompt_j4.contains("J4 => Juzgado 4 Penal Municipal"));
        assert!(prompt_j4.contains("sugerencia suave"));

        let cands_jpm4 = seleccionar_candidatos_prompt_para_defensor(
            "JPM-04 audiencia preliminar",
            &mem,
            &settings,
            &priors,
            def,
        );
        let prompt_jpm4 = construir_prompt_con_candidatos(
            "JPM-04 audiencia preliminar",
            2025,
            "",
            Some(&cands_jpm4),
        );
        assert!(prompt_jpm4.contains("Juzgado 4 Promiscuo Municipal de Aguachica"));

        // 2) Prompt NO inyecta pista de J4 si el texto trae calificador explícito CTO o del Circuito
        for texto_calif in ["J4 CTO audiencia preparatoria", "J4 del Circuito audiencia"] {
            let cands_cal = seleccionar_candidatos_prompt_para_defensor(
                texto_calif,
                &mem,
                &settings,
                &priors,
                def,
            );
            assert!(cands_cal.patrones_inferidos.is_empty(), "{}: {:?}", texto_calif, cands_cal.patrones_inferidos);
            assert!(cands_cal.siglas_resueltas.is_empty(), "{}: {:?}", texto_calif, cands_cal.siglas_resueltas);
        }

        // 3) Arbitraje NO impone a ciegas el patrón inferido sobre J4 ni sobre J4 CTO
        let motor = MotorEstadisticoLocal::entrenar_desde_memorias_para_defensor(
            &MemoriaAprendizaje::default(),
            &mem,
            def,
        );
        let raw_j4_crudo = json!({
            "radicado": "PROC - 200016001075202500555",
            "tipo_audiencia": "Audiencia preparatoria",
            "fecha": "18/08/2025",
            "hora": "09",
            "minuto": "00",
            "juzgado": "J4",
            "se_realizo": "SI",
            "motivo": "",
            "observaciones": ""
        });
        let out_j4_no_imponer = arbitrar_salida_hibrida_con_catalogos_y_defensor(
            "J4 audiencia preparatoria",
            &raw_j4_crudo,
            &mem,
            &priors,
            Vec::new(),
            Vec::new(),
            &motor,
            &[],
            &[],
            def,
        );
        assert_eq!(
            out_j4_no_imponer.juzgado, "J4",
            "El patrón inferido es sugerencia suave al LLM y no debe imponerse a ciegas en arbitraje"
        );

        // 4) Arbitraje SÍ resuelve abreviaciones exactas validadas (q10 >= 0.30) de cualquier formato,
        //    incluso cuando el LLM dejó el campo vacío (JO y EPMS2)
        let raw_vacios = json!({
            "radicado": "PROC - 200016001075202500555",
            "tipo_audiencia": "",
            "fecha": "18/08/2025",
            "hora": "09",
            "minuto": "00",
            "juzgado": "",
            "se_realizo": "SI",
            "motivo": "",
            "observaciones": ""
        });
        let out_exactas = arbitrar_salida_hibrida_con_catalogos_y_defensor(
            "J.O. en EPMS2 realizada sin novedad",
            &raw_vacios,
            &mem,
            &priors,
            Vec::new(),
            Vec::new(),
            &motor,
            &[],
            &[],
            def,
        );
        assert_eq!(out_exactas.tipo_audiencia, "Audiencia de juicio oral");
        assert_eq!(
            out_exactas.juzgado,
            "Juzgado 2 de Ejecución de Penas y Medidas de Seguridad de Valledupar"
        );
    }

    #[test]
    fn test_r5d_mejoras_extraccion_emp_notificacion_abogado_ceros_y_tipos_especificos() {
        // 1) Expansión de EMP -> elementos materiales probatorios
        let exp = expandir_abreviaciones_y_compacto(
            "Se suspende por falta de descubrimiento de EMP por la fiscalía",
            2026,
        );
        assert!(exp.contains("elementos materiales probatorios"), "{}", exp);

        // 2) "no notificaron al procesado" -> Juez, mientras "procesado no comparecio" sigue -> Usuario
        let (mot_not, _) = inferir_motivos("No se realizó porque no notificaron al procesado");
        assert_eq!(mot_not, "Juez");
        let (mot_han, _) =
            inferir_motivos("No se hizo juicio oral, no han podido notificar al procesado");
        assert_eq!(mot_han, "Juez");
        let (mot_usr, _) =
            inferir_motivos("Procesado no compareció y no notificaron al usuario");
        assert_eq!(mot_usr, "Usuario");

        // 3) "el abogado" genérico en 1ra persona no dispara falso positivo de Defensor Confianza
        assert!(!detectar_defensor_confianza(
            "aplazada por solicitud de el abogado"
        ));
        assert!(detectar_defensor_confianza(
            "el abogado del procesado solicita reprogramacion"
        ));

        // 4) Ceros a la izquierda y MPAL con calificador en juzgados
        assert_eq!(
            normalizar_juzgado_catalogo("JUZGADO 06 PENAL MPAL", &[]),
            "Juzgado 6 Penal Municipal"
        );
        assert_eq!(
            normalizar_juzgado_catalogo("Juzgado 09 Penal Municipal", &[]),
            "Juzgado 9 Penal Municipal"
        );

        // 5) Prioridad de tipos específicos de audiencia sobre colapso genérico
        assert_eq!(
            mapear_tipo_audiencia_con_usuario("Formulacion de acusacion", &[]).0,
            "Audiencia de formulación de acusación"
        );
        assert_eq!(
            mapear_tipo_audiencia_con_usuario("Continuacion de juicio oral", &[]).0,
            "Audiencia de continuación de juicio oral"
        );
        assert_eq!(
            mapear_tipo_audiencia_con_usuario("Principio de oportunidad", &[]).0,
            "Aplicación principio de oportunidad"
        );
    }

    #[test]
    fn test_nombres_procesados_sin_radicado_prompt_limpieza_y_respaldo() {
        // 1) Prompt instruye conservar uno o varios nombres cuando no existe radicado
        let prompt = construir_prompt(
            "Procesado: JUAN PEREZ. Juzgado 1 Penal Municipal.",
            2026,
            "",
        );
        assert!(prompt.contains("solo el/los NOMBRE(S) DEL/LOS PROCESADO(S) si NO hay radicado"));
        assert!(prompt.contains("Si NO hay número de radicado pero SÍ aparece uno o varios nombres"));

        let mem = MemoriaAprendizaje::default();
        let priors = IndicePriorsExcel::default();
        let motor = MotorEstadisticoLocal::entrenar_desde_memorias(&mem, &mem);

        // 2) Conserva un nombre o varios nombres devueltos sin radicado
        let raw_uno = json!({
            "radicado": "JUAN PEREZ",
            "tipo_audiencia": "Audiencia preparatoria",
            "fecha": "10/11/2026",
            "hora": "09",
            "minuto": "00",
            "juzgado": "Juzgado 1 Penal Municipal de Valledupar",
            "se_realizo": "SI",
            "motivo": "",
            "observaciones": ""
        });
        let out_uno = arbitrar_salida_hibrida_con_catalogos_y_defensor(
            "Procesado JUAN PEREZ, audiencia preparatoria.",
            &raw_uno,
            &mem,
            &priors,
            Vec::new(),
            Vec::new(),
            &motor,
            &[],
            &[],
            None,
        );
        assert_eq!(out_uno.radicado, "JUAN PEREZ");

        let raw_varios = json!({
            "radicado": "JUAN PEREZ Y MARIA GOMEZ (sin radicado)",
            "tipo_audiencia": "",
            "fecha": "",
            "hora": "",
            "minuto": "",
            "juzgado": "",
            "se_realizo": "NO",
            "motivo": "Juez",
            "observaciones": ""
        });
        let out_varios = arbitrar_salida_hibrida_con_catalogos_y_defensor(
            "Procesados: JUAN PEREZ Y MARIA GOMEZ",
            &raw_varios,
            &mem,
            &priors,
            Vec::new(),
            Vec::new(),
            &motor,
            &[],
            &[],
            None,
        );
        assert_eq!(out_varios.radicado, "JUAN PEREZ Y MARIA GOMEZ");

        // 3) Limpia sufijos " - Sin radicado" conservando el nombre
        let raw_ruido = json!({
            "radicado": "JUAN PEREZ - Sin radicado",
            "tipo_audiencia": "",
            "fecha": "",
            "hora": "",
            "minuto": "",
            "juzgado": "",
            "se_realizo": "SI",
            "motivo": "",
            "observaciones": ""
        });
        let out_ruido = arbitrar_salida_hibrida_con_catalogos_y_defensor(
            "JUAN PEREZ",
            &raw_ruido,
            &mem,
            &priors,
            Vec::new(),
            Vec::new(),
            &motor,
            &[],
            &[],
            None,
        );
        assert_eq!(out_ruido.radicado, "JUAN PEREZ");

        // 4) Respaldo determinista rescata nombres si el LLM devolvió radicado vacío
        let raw_rescate = json!({
            "radicado": "",
            "tipo_audiencia": "Audiencia de juicio oral",
            "fecha": "12/11/2026",
            "hora": "10",
            "minuto": "00",
            "juzgado": "Juzgado 2 Penal Municipal de Valledupar",
            "se_realizo": "SI",
            "motivo": "",
            "observaciones": ""
        });
        let out_rescate = arbitrar_salida_hibrida_con_catalogos_y_defensor(
            "Procesados: Juan Pérez y María Gómez. Juzgado 2 Penal Municipal de Valledupar, juicio oral.",
            &raw_rescate,
            &mem,
            &priors,
            Vec::new(),
            Vec::new(),
            &motor,
            &[],
            &[],
            None,
        );
        assert_eq!(out_rescate.radicado, "Juan Pérez y María Gómez");

        // 5) Negativo: texto sin nombre ni radicado ("Usuario no compareció...") NO inventa nombre
        let raw_neg = json!({
            "radicado": "",
            "tipo_audiencia": "",
            "fecha": "",
            "hora": "",
            "minuto": "",
            "juzgado": "Juzgado 1 Penal Municipal de Valledupar",
            "se_realizo": "NO",
            "motivo": "Usuario",
            "observaciones": ""
        });
        let out_neg = arbitrar_salida_hibrida_con_catalogos_y_defensor(
            "Usuario no compareció. Juzgado 1 Penal Municipal.",
            &raw_neg,
            &mem,
            &priors,
            Vec::new(),
            Vec::new(),
            &motor,
            &[],
            &[],
            None,
        );
        assert_eq!(out_neg.radicado, "");
    }

    #[test]
    fn test_prompt_cacheable_analisis_breve_y_autoverificacion_selectiva() {
        let esquema_oa = esquema_extraccion_audiencia_openai();
        let req_oa = esquema_oa["json_schema"]["schema"]["required"]
            .as_array()
            .unwrap();
        assert_eq!(req_oa[0].as_str(), Some("analisis_breve"));

        let esquema_gm = esquema_extraccion_audiencia_gemini();
        let req_gm = esquema_gm["required"].as_array().unwrap();
        assert_eq!(req_gm[0].as_str(), Some("analisis_breve"));

        let top_juzgados = vec![("Juzgado 1 Penal Municipal de Valledupar".to_string(), 18)];
        let sys = construir_system_prompt_extraccion(
            &[],
            &top_juzgados,
            Some("Regla general: distinguir causa raiz vs reaccion"),
            Some("Siglas: J1PM => Juzgado 1 Penal Municipal de Valledupar"),
            &["[juzgado] J01PM corresponde a Juzgado 1 Penal Municipal de Valledupar".to_string()],
            &PreferenciasEstilo::default(),
        );
        assert!(sys.contains("DESPACHOS MÁS FRECUENTES DE ESTE DEFENSOR"));
        assert!(sys.contains("- Juzgado 1 Penal Municipal de Valledupar"));
        assert!(!sys.contains("(18 usos)"));
        assert!(sys.contains("PLAYBOOK / PERFIL SINTÉTICO DEL DEFENSOR"));
        assert!(sys.contains("HECHOS SEMÁNTICOS APRENDIDOS"));
        assert!(sys.contains("J01PM corresponde a Juzgado 1 Penal Municipal de Valledupar"));
        assert!(!sys.contains("TEXTO A ANALIZAR"));

        let mut cands = CandidatosPrompt::default();
        cands.radicado_vinculado = Some(crate::models::ProcesoHabitual {
            radicado_completo: "JUAN PEREZ - 200016001075202500123".into(),
            juzgado_habitual: "Juzgado 1 Penal Municipal de Valledupar".into(),
            tipo_habitual: "Audiencia concentrada".into(),
            defensor_habitual: String::new(),
            frecuencia: 3,
            procesado_habitual: "JUAN PEREZ".into(),
            ultima_fecha: "10/11/2026".into(),
            ultima_tipo: "Audiencia concentrada".into(),
            ultima_realizada: "SI".into(),
            ultimo_motivo: String::new(),
        });
        let usr = construir_prompt_usuario_extraccion(
            "Audiencia JUAN PEREZ concentrada J1PM",
            2026,
            "",
            Some(&cands),
        );
        assert!(usr.contains("procesado=\"JUAN PEREZ\""));
        assert!(usr.contains("última=10/11/2026"));

        let pred_clara = PrediccionLocalResumen {
            realizada: Some("NO".into()),
            realizada_confianza: 0.92,
            motivo: Some("Fiscalía".into()),
            motivo_confianza: 0.89,
            muestras_entrenamiento: 24,
            ..Default::default()
        };
        let raw_coincide = json!({
            "radicado": "JUAN PEREZ - 200016001075202500123",
            "se_realizo": "NO",
            "motivo": "Fiscalía"
        });
        assert!(
            detectar_motivos_autoverificacion(
                "Fiscal no compareció a audiencia",
                &raw_coincide,
                &cands,
                &pred_clara,
                &PreferenciasEstilo::default(),
            )
            .is_empty()
        );

        let raw_discrepa = json!({
            "radicado": "",
            "se_realizo": "SI",
            "motivo": ""
        });
        let dudas = detectar_motivos_autoverificacion(
            "Se instaló audiencia pero se reprogramó por falta de traslado. Procesado: Juan Pérez.",
            &raw_discrepa,
            &cands,
            &pred_clara,
            &PreferenciasEstilo::default(),
        );
        assert!(dudas.len() >= 2, "dudas={:?}", dudas);
    }

    #[test]
    fn test_v6_esquemas_consolidacion_playbook_hechos_usage_y_autoverificacion() {
        use crate::aprendizaje::{HechoSemantico, PlaybookItem};

        // 1) Esquemas de consolidación OpenAI (strict) y Gemini incluyen acciones_playbook y acciones_hechos
        let oa = esquema_consolidacion_openai();
        let props_oa = &oa["json_schema"]["schema"]["properties"];
        assert!(props_oa.get("acciones_playbook").is_some());
        assert!(props_oa.get("acciones_hechos").is_some());
        assert!(props_oa.get("resumen_actualizado").is_some());
        assert_eq!(
            props_oa["acciones_playbook"]["items"]["properties"]["tipo_accion"]["enum"],
            json!(["agregar", "reforzar", "retirar"])
        );
        assert_eq!(
            props_oa["acciones_hechos"]["items"]["properties"]["tipo_accion"]["enum"],
            json!(["agregar", "invalidar"])
        );

        let gm = esquema_consolidacion_gemini();
        assert!(gm["properties"].get("acciones_playbook").is_some());
        assert!(gm["properties"].get("acciones_hechos").is_some());
        assert!(gm["properties"].get("resumen_actualizado").is_some());

        // 2) Prompt de consolidación muestra Playbook atómico y Hechos Semánticos existentes
        let lote = LoteConsolidacion {
            ambito: "ana perez".into(),
            nombre_ambito: "Dra. Ana Pérez".into(),
            playbook_ambito: vec![PlaybookItem {
                id: "pb-1".into(),
                seccion: "siglas_y_despachos".into(),
                ambito: "ana perez".into(),
                texto: "J1PM => Juzgado 1 Penal Municipal".into(),
                util: 3,
                danino: 0,
                activo: true,
                creado: String::new(),
                ultima_actualizacion: String::new(),
            }],
            hechos_ambito: vec![HechoSemantico {
                id: "h-1".into(),
                ambito: "ana perez".into(),
                categoria: "juzgado".into(),
                clave: "j1pm".into(),
                contenido: "J1PM siempre es Valledupar".into(),
                confianza: 0.9,
                activo: true,
                origen: "nota_usuario".into(),
                ultima_actualizacion: String::new(),
            }],
            ..Default::default()
        };
        let prompt_c = construir_prompt_consolidacion(&lote);
        assert!(prompt_c.contains("PLAYBOOK ATÓMICO ACTUAL (ACE)"));
        assert!(prompt_c.contains("pb-1"));
        assert!(prompt_c.contains("HECHOS SEMÁNTICOS ACTIVOS (MEM0)"));
        assert!(prompt_c.contains("J1PM siempre es Valledupar"));
        assert!(prompt_c.contains("acciones_playbook"));
        assert!(prompt_c.contains("acciones_hechos"));

        // 3) Captura real de usage de OpenAI y Gemini
        let resp_oa = json!({
            "usage": {
                "prompt_tokens": 1850,
                "prompt_tokens_details": { "cached_tokens": 1400 }
            }
        });
        assert_eq!(
            extraer_uso_tokens_openai(&resp_oa),
            UsoTokensProveedor {
                tokens_entrada: 1850,
                tokens_cacheados: 1400
            }
        );

        let resp_gm = json!({
            "usageMetadata": {
                "promptTokenCount": 2100,
                "cachedContentTokenCount": 1650
            }
        });
        assert_eq!(
            extraer_uso_tokens_gemini(&resp_gm),
            UsoTokensProveedor {
                tokens_entrada: 2100,
                tokens_cacheados: 1650
            }
        );

        // 4) Detección de cambio en autoverificación (ignora analisis_breve, detecta cambios reales)
        let borrador = json!({
            "analisis_breve": "borrador 1",
            "radicado": "JUAN PEREZ - 200016001075202500001",
            "tipo_audiencia": "Audiencia preparatoria",
            "fecha": "10/11/2026",
            "hora": "09",
            "minuto": "00",
            "juzgado": "Juzgado 1 Penal Municipal",
            "se_realizo": "SI",
            "motivo": "",
            "observaciones": ""
        });
        let mismo_razon = json!({
            "analisis_breve": "razonamiento revisado",
            "radicado": "JUAN PEREZ - 200016001075202500001",
            "tipo_audiencia": "Audiencia preparatoria",
            "fecha": "10/11/2026",
            "hora": "09",
            "minuto": "00",
            "juzgado": "Juzgado 1 Penal Municipal",
            "se_realizo": "SI",
            "motivo": "",
            "observaciones": ""
        });
        assert!(!autoverificacion_modifico_campos(&borrador, &mismo_razon));

        let corregido = json!({
            "analisis_breve": "corregido",
            "radicado": "JUAN PEREZ - 200016001075202500001",
            "tipo_audiencia": "Audiencia preparatoria",
            "fecha": "10/11/2026",
            "hora": "09",
            "minuto": "00",
            "juzgado": "Juzgado 1 Penal Municipal",
            "se_realizo": "NO",
            "motivo": "Fiscalía",
            "observaciones": ""
        });
        assert!(autoverificacion_modifico_campos(&borrador, &corregido));
    }

    #[test]
    fn test_rl_cero_alucinacion_juzgado_politica_observaciones_y_critico() {
        use crate::models::ProcesoHabitual;
        // 1) Regla estricta anti-alucinación: si la nota NO menciona juzgado/sigla/despacho judicial,
        //    ni una alucinación del LLM ("Juzgado 3 Penal del Circuito") ni proc_vinculado lo rellenan.
        let mem = MemoriaAprendizaje::default();
        let mut priors = IndicePriorsExcel::default();
        let motor = MotorEstadisticoLocal::entrenar_desde_memorias(&mem, &mem);
        priors.procesos_por_numero.insert(
            "200016001075202600010".into(),
            ProcesoHabitual {
                radicado_completo: "JUAN PEREZ - 200016001075202600010".into(),
                juzgado_habitual: "Juzgado 3 Penal del Circuito".into(),
                tipo_habitual: "Audiencia concentrada".into(),
                defensor_habitual: "Defensor Prueba".into(),
                frecuencia: 5,
                procesado_habitual: "JUAN PEREZ".into(),
                ultima_fecha: "05/11/2026".into(),
                ultima_tipo: "Audiencia concentrada".into(),
                ultima_realizada: "SI".into(),
                ultimo_motivo: String::new(),
            },
        );
        let raw_alucinado = json!({
            "radicado": "JUAN PEREZ - 200016001075202600010",
            "tipo_audiencia": "Audiencia concentrada",
            "fecha": "10/11/2026",
            "hora": "09",
            "minuto": "00",
            "juzgado": "Juzgado 3 Penal del Circuito",
            "se_realizo": "SI",
            "motivo": "",
            "observaciones": ""
        });
        let nota_sin_juzgado = "55- El día 10 de noviembre de 2026, me conecté para realizar audiencia concentrada del señor JUAN PEREZ, RADICADO 200016001075202600010; el despacho estaba ocupado";
        let out_limpio = arbitrar_salida_hibrida_con_base_catalogos_y_defensor(
            nota_sin_juzgado,
            &raw_alucinado,
            &mem,
            &mem,
            &priors,
            Vec::new(),
            Vec::new(),
            &motor,
            &[],
            &[],
            Some("Defensor Prueba"),
        );
        assert_eq!(
            out_limpio.juzgado, "",
            "Si la nota no menciona juzgado ni sigla, el juzgado alucinado o heredado debe quedar vacío"
        );

        // 2) System prompt dinámico cambia Regla 7 cuando PreferenciasEstilo omite fechas de reprogramación (< 0.45)
        let pref_sin_reprog = PreferenciasEstilo {
            incluir_reprogramacion_alpha: 2.0,
            incluir_reprogramacion_beta: 6.0,
            ..Default::default()
        };
        let sys_omitir = construir_system_prompt_extraccion(
            &[],
            &[("Juzgado 3 Penal del Circuito".into(), 12)],
            None,
            None,
            &[],
            &pref_sin_reprog,
        );
        assert!(sys_omitir.contains("PROHIBIDO INVENTAR JUZGADO"));
        assert!(
            sys_omitir.contains("PROHIBIDO INCLUIR FECHAS FUTURAS"),
            "System prompt debe prohibir fechas futuras cuando p_reprog < 0.45: {}",
            sys_omitir
        );
        assert!(!sys_omitir.contains("Incluye fechas de reprogramación, aplazamiento o prórroga"));

        // 3) Crítico de autoverificación dispara ante juzgado sin sustento textual y ante fecha de reprogramación prohibida
        let cands = CandidatosPrompt::default();
        let pred = PrediccionLocalResumen::default();
        let raw_doble_fallo = json!({
            "radicado": "JUAN PEREZ - 200016001075202600010",
            "juzgado": "Juzgado 3 Penal del Circuito",
            "se_realizo": "NO",
            "motivo": "Fiscalía",
            "observaciones": "Aplazada; se reprogramó para el 15/12/2026"
        });
        let dudas = detectar_motivos_autoverificacion(
            nota_sin_juzgado,
            &raw_doble_fallo,
            &cands,
            &pred,
            &pref_sin_reprog,
        );
        assert!(
            dudas.iter().any(|d| d.contains("no menciona juzgado")),
            "El crítico debe detectar juzgado sin sustento en el texto: {:?}",
            dudas
        );
        assert!(
            dudas.iter().any(|d| d.contains("reprogramación futura")),
            "El crítico debe detectar fecha futura prohibida en observaciones: {:?}",
            dudas
        );
    }

    #[test]
    fn test_m1_raw_llm_snap_temprano_gates_backfill_cto_se_fijo_y_motivo_bandit() {
        use crate::aprendizaje::BrazoHeuristica;
        use crate::models::ProcesoHabitual;

        let mut mem = MemoriaAprendizaje::default();
        let def = Some("Dra. Ana Prueba");
        let def_k = normalizar_clave_defensor("Dra. Ana Prueba");
        let mut priors = IndicePriorsExcel::default();
        priors.procesos_por_numero.insert(
            "200016001075202600055".into(),
            ProcesoHabitual {
                radicado_completo: "JUAN PEREZ - 200016001075202600055".into(),
                juzgado_habitual: "Juzgado 3 Penal del Circuito".into(),
                tipo_habitual: "Audiencia preparatoria".into(),
                defensor_habitual: "Dra. Ana Prueba".into(),
                frecuencia: 1, // < 2: no debe rellenar tipo_habitual
                procesado_habitual: "JUAN PEREZ".into(),
                ultima_fecha: "05/11/2026".into(),
                ultima_tipo: "Audiencia preparatoria".into(),
                ultima_realizada: "SI".into(),
                ultimo_motivo: String::new(),
            },
        );
        priors.horas_freq.insert(9, 5);

        // 1) raw_llm_snap temprano conserva vacíos/crudos del LLM antes de post-procesamiento
        let motor_con_sug = PrediccionLocalResumen {
            tipo_sugerido: Some("Audiencia concentrada".into()),
            juzgado_sugerido: Some("Juzgado 3 Penal del Circuito".into()),
            motivo: Some("Fiscalía".into()),
            motivo_confianza: 0.72,
            ..Default::default()
        };
        let raw_vacio = json!({
            "radicado": "",
            "tipo_audiencia": "",
            "fecha": "12/11/2026",
            "hora": "",
            "minuto": "",
            "juzgado": "",
            "se_realizo": "SI",
            "motivo": "",
            "observaciones": ""
        });
        let out_snap = arbitrar_salida_hibrida_con_base_catalogos_y_pred(
            "Diligencia con JUAN PEREZ a las 9 am sin novedad",
            &raw_vacio,
            &MemoriaAprendizaje::default(),
            &mem,
            &priors,
            Vec::new(),
            Vec::new(),
            motor_con_sug.clone(),
            &[],
            &[],
            def,
        );
        let snap = out_snap.raw_llm.as_ref().expect("raw_llm debe existir");
        assert_eq!(snap.radicado, "", "raw_llm.radicado no debe incluir backfill");
        assert_eq!(snap.tipo, "", "raw_llm.tipo no debe incluir backfill");
        assert_eq!(snap.hora, "", "raw_llm.hora no debe incluir prior horario");
        assert_eq!(
            out_snap.tipo_audiencia, "",
            "Texto genérico sin indicio de tipo ni radicado >= 2 no debe alucinar tipo_sugerido"
        );
        assert_eq!(
            out_snap.juzgado, "",
            "Sin indicio de juzgado no debe rellenar juzgado_sugerido"
        );

        // 2) Mención genérica aislada de "juzgado" sin número/calificador/municipio tampoco rellena juzgado_sugerido,
        //    ni siquiera con gate_juzgado_sin_indicio pausado
        mem.politica_heuristicas
            .entry(def_k.clone())
            .or_default()
            .insert(
                "gate_juzgado_sin_indicio".into(),
                BrazoHeuristica {
                    alpha: 1.0,
                    beta: 4.0,
                    pausada_manual: Some(true),
                    ultima_actualizacion: "2026-12-01T10:00:00Z".into(),
                },
            );
        let out_juz_generico = arbitrar_salida_hibrida_con_base_catalogos_y_pred(
            "Me conecté al juzgado a las 9 am y no se realizó",
            &raw_vacio,
            &MemoriaAprendizaje::default(),
            &mem,
            &priors,
            Vec::new(),
            Vec::new(),
            motor_con_sug.clone(),
            &[],
            &[],
            def,
        );
        assert_eq!(
            out_juz_generico.juzgado, "",
            "Mención genérica 'juzgado' sin calificadores/números no debe disparar juzgado_sugerido"
        );

        // Con frecuencia >= 2 y radicado explícito en el texto sí respalda tipo_habitual
        priors
            .procesos_por_numero
            .get_mut("200016001075202600055")
            .unwrap()
            .frecuencia = 3;
        let out_proc = arbitrar_salida_hibrida_con_base_catalogos_y_pred(
            "Audiencia proceso 200016001075202600055 en Juzgado 3 Penal del Circuito",
            &raw_vacio,
            &MemoriaAprendizaje::default(),
            &mem,
            &priors,
            Vec::new(),
            Vec::new(),
            motor_con_sug.clone(),
            &[],
            &[],
            def,
        );
        assert_eq!(out_proc.tipo_audiencia, "Audiencia preparatoria");
        assert_eq!(out_proc.juzgado, "Juzgado 3 Penal del Circuito");

        // 3) mantener_cto causal: activo conserva "Cto", pausado expande "cto" -> "del circuito" contra catálogo
        let raw_cto = json!({
            "radicado": "JUAN PEREZ - 200016001075202600055",
            "tipo_audiencia": "Audiencia preparatoria",
            "fecha": "12/11/2026",
            "hora": "09",
            "minuto": "00",
            "juzgado": "Juzgado 1 Penal Cto Especializado de Valledupar",
            "se_realizo": "SI",
            "motivo": "",
            "observaciones": ""
        });
        let out_cto_on = arbitrar_salida_hibrida_con_base_catalogos_y_pred(
            "Audiencia en Juzgado 1 Penal Cto Especializado de Valledupar",
            &raw_cto,
            &MemoriaAprendizaje::default(),
            &mem,
            &priors,
            Vec::new(),
            Vec::new(),
            PrediccionLocalResumen::default(),
            &[],
            &[],
            def,
        );
        assert_eq!(out_cto_on.juzgado, "Juzgado 1 Penal Cto Especializado de Valledupar");
        assert!(out_cto_on.heuristicas_aplicadas.contains(&"mantener_cto".to_string()));

        mem.politica_heuristicas
            .entry(def_k.clone())
            .or_default()
            .insert(
                "mantener_cto".into(),
                BrazoHeuristica {
                    alpha: 1.0,
                    beta: 4.0,
                    pausada_manual: Some(true),
                    ultima_actualizacion: "2026-12-01T10:00:00Z".into(),
                },
            );
        let out_cto_off = arbitrar_salida_hibrida_con_base_catalogos_y_pred(
            "Audiencia en Juzgado 1 Penal Cto Especializado de Valledupar",
            &raw_cto,
            &MemoriaAprendizaje::default(),
            &mem,
            &priors,
            Vec::new(),
            Vec::new(),
            PrediccionLocalResumen::default(),
            &[],
            &[],
            def,
        );
        assert_eq!(
            out_cto_off.juzgado,
            "Juzgado 1 Penal del Circuito Especializado de Valledupar"
        );
        assert!(!out_cto_off.heuristicas_aplicadas.contains(&"mantener_cto".to_string()));

        // 4) "SE FIJO" contextual no corrompe sentencia/fallo/lectura/audiencia
        let exp_sent = expandir_abreviaciones_y_compacto(
            "Se realizo juicio oral y se fijo sentencia para el viernes",
            2026,
        );
        assert!(!exp_sent.to_lowercase().contains("nueva fecha"), "{}", exp_sent);
        assert!(exp_sent.contains("sentencia"), "{}", exp_sent);
        let exp_lect = expandir_abreviaciones_y_compacto("se fijo lectura de fallo", 2026);
        assert!(!exp_lect.to_lowercase().contains("nueva fecha"), "{}", exp_lect);
        let exp_aplaza = expandir_abreviaciones_y_compacto("SE FIJO PARA EL 20 DE NOVIEMBRE", 2026);
        assert!(exp_aplaza.contains("Se fijó nueva fecha"), "{}", exp_aplaza);

        // 5) Fallback de motivo sometido a drift_motivo y bandit override_local_motivo
        let raw_no = json!({
            "radicado": "JUAN PEREZ - 200016001075202600055",
            "tipo_audiencia": "Audiencia preparatoria",
            "fecha": "12/11/2026",
            "hora": "09",
            "minuto": "00",
            "juzgado": "Juzgado 1 Penal Municipal",
            "se_realizo": "NO",
            "motivo": "",
            "observaciones": ""
        });
        let out_mot_on = arbitrar_salida_hibrida_con_base_catalogos_y_pred(
            "No se realizó en Juzgado 1 Penal Municipal",
            &raw_no,
            &MemoriaAprendizaje::default(),
            &mem,
            &priors,
            Vec::new(),
            Vec::new(),
            motor_con_sug.clone(),
            &[],
            &[],
            def,
        );
        assert_eq!(out_mot_on.motivo, "Fiscalía");
        assert!(out_mot_on
            .heuristicas_aplicadas
            .contains(&"override_local_motivo".to_string()));

        mem.politica_heuristicas
            .entry(def_k)
            .or_default()
            .insert(
                "override_local_motivo".into(),
                BrazoHeuristica {
                    alpha: 1.0,
                    beta: 4.0,
                    pausada_manual: Some(true),
                    ultima_actualizacion: "2026-12-01T10:00:00Z".into(),
                },
            );
        let out_mot_off = arbitrar_salida_hibrida_con_base_catalogos_y_pred(
            "No se realizó en Juzgado 1 Penal Municipal",
            &raw_no,
            &MemoriaAprendizaje::default(),
            &mem,
            &priors,
            Vec::new(),
            Vec::new(),
            motor_con_sug,
            &[],
            &[],
            def,
        );
        assert_eq!(out_mot_off.motivo, "");
        assert!(!out_mot_off
            .heuristicas_aplicadas
            .contains(&"override_local_motivo".to_string()));
    }

    #[test]
    fn test_instruccion_fecha_referencia_enero_y_resto_del_anio() {
        let dic = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        let msg_dic = instruccion_fecha_referencia_actual(dic);
        assert!(msg_dic.contains("2026-12-13"));
        assert!(msg_dic.contains("año actual 2026"));

        let ene = NaiveDate::from_ymd_opt(2027, 1, 10).unwrap();
        let msg_ene = instruccion_fecha_referencia_actual(ene);
        assert!(msg_ene.contains("enero de 2027"));
        assert!(msg_ene.contains("2026 si corresponde a diciembre"));
        assert!(msg_ene.contains("2027 si corresponde a enero"));

        let may = NaiveDate::from_ymd_opt(2027, 5, 15).unwrap();
        let msg_may = instruccion_fecha_referencia_actual(may);
        assert!(msg_may.contains("año actual 2027"));
    }

    #[test]
    fn test_expandir_fecha_compacta_cruce_enero_diciembre() {
        let ene = NaiveDate::from_ymd_opt(2027, 1, 10).unwrap();
        let exp_dic_en_ene = expandir_abreviaciones_y_compacto_en_fecha(
            "DICIEMBRE 15.- Audiencia preparatoria ante J2PCA.",
            ene,
        );
        assert!(
            exp_dic_en_ene.contains("15 de diciembre de 2026")
                && !exp_dic_en_ene.contains("2027"),
            "En enero de 2027, 'DICIEMBRE 15.-' debe expandirse con año 2026, obtenido: {}",
            exp_dic_en_ene
        );

        let exp_ene_en_ene = expandir_abreviaciones_y_compacto_en_fecha(
            "ENERO 08.- Juicio oral.",
            ene,
        );
        assert!(
            exp_ene_en_ene.contains("08 de enero de 2027"),
            "En enero de 2027, 'ENERO 08.-' debe expandirse con año 2027, obtenido: {}",
            exp_ene_en_ene
        );

        let dic = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        let exp_dic_en_dic = expandir_abreviaciones_y_compacto_en_fecha(
            "DICIEMBRE 15.- Audiencia preparatoria.",
            dic,
        );
        assert!(exp_dic_en_dic.contains("15 de diciembre de 2026"));

        let exp_anio_etiquetado = expandir_abreviaciones_y_compacto_en_fecha(
            "Año: 2025 | DICIEMBRE 15.- Audiencia preparatoria.",
            dic,
        );
        assert!(
            exp_anio_etiquetado.contains("15 de diciembre de 2025"),
            "Debe respetar el año explícito heredado en 'Año: 2025 |': {}",
            exp_anio_etiquetado
        );
    }

    #[test]
    fn test_prompt_verificacion_incluye_fuente_documental_cuando_difiere() {
        let borrador = json!({ "radicado": "", "se_realizo": "SI" });
        let motivos = vec!["El campo radicado quedó vacío.".to_string()];

        let sin_fuente = construir_prompt_verificacion_audiencia("PROMPT_BASE", &borrador, &motivos, None);
        assert!(!sin_fuente.contains("<FUENTE_DOCUMENTAL>"));

        let con_fuente = construir_prompt_verificacion_audiencia(
            "PROMPT_BASE",
            &borrador,
            &motivos,
            Some("Procesado: Persona Ejemplo | 18/11/2026 | No Realizada"),
        );
        assert!(con_fuente.contains("<FUENTE_DOCUMENTAL>"));
        assert!(con_fuente.contains("Procesado: Persona Ejemplo"));
    }

    #[test]
    fn test_parsear_audiencias_preorganizadas_rechaza_sin_array_y_acepta_vacio() {
        assert!(
            parsear_audiencias_preorganizadas_json(&json!({})).is_err(),
            "Objeto vacío sin campo 'audiencias' debe devolver Err para activar el respaldo"
        );
        assert!(
            parsear_audiencias_preorganizadas_json(&json!({ "audiencias": "invalido" })).is_err(),
            "Campo 'audiencias' no-array debe devolver Err"
        );
        assert!(
            parsear_audiencias_preorganizadas_json(&json!({ "audiencias": [{}] })).is_err(),
            "Lista no vacía sin elementos utilizables debe devolver Err para activar respaldo"
        );
        let vacio = parsear_audiencias_preorganizadas_json(&json!({ "audiencias": [] }))
            .expect("Lista explícita vacía debe aceptarse sin error");
        assert!(vacio.is_empty());
    }
}
