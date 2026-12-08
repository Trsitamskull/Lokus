//! Motor estadístico local en Rust puro para Lokus (Fase 2).
//!
//! Combina:
//! 1. Regresión Logística Online con regularización L2 + AdaGrad para `realizada` (binario)
//!    y `motivo` (8 clases), entrenada incrementalmente sobre el búfer balanceado
//!    (`ejemplos_aciertos + correcciones`).
//! 2. Complement Naive Bayes (para comparativa offline de calibración y Macro-F1).
//! 3. BM25 k-NN ponderado por similitud sobre casos históricos.
//! 4. Resolutor de entidades (`juzgado`, `tipo`, `radicado`) con normalización de ordinales,
//!    tabla estadística de alias Beta(alpha, beta) y priors incrementales de las planillas `.xlsx`.
//! 5. Prior empírico de jornada laboral judicial (07:00–18:00) para desambiguación AM/PM.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::OnceLock;

use chrono::{Datelike, NaiveTime};
use regex::Regex;

use crate::aprendizaje::{
    alias_bloqueado_para_inferencia, aplicar_decaimiento_beta_con_prior_en, calcular_bm25,
    colapsar_espacios, item_bloqueado_por_reset, limite_inferior_bayesiano, memoria_base_embebida,
    ngramas_caracteres, normalizar_ess_par, observacion_contiene_reprogramacion_futura,
    perfil_completitud_efectivo_para_defensor, quitar_tildes, tokenizar_judicial,
    AliasEstadistico, CalibradorOnline, CampoCorregido, MemoriaAprendizaje,
    PrediccionLocalResumen, PreferenciasEstilo, CAMPOS_AUDIENCIA, MAX_ESS_N, PRIOR_ALIAS_ALPHA,
    PRIOR_ALIAS_BETA,
};
use crate::config::AppSettings;
use crate::models::{
    coincide_alcance_defensor, equiv_cui, es_alcance_general, extraer_numeros_radicado,
    extraer_prefijo_dane_radicado, extraer_siglas_cortas_juzgado, mapear_motivo_a_indice,
    normalizar_clave_catalogo, normalizar_clave_defensor, normalizar_texto_sin_tildes,
    parsear_fecha_priors, texto_indica_instalacion_efectiva, AudienciaInput, IndicePriorsExcel,
    ProcesoHabitual, MOTIVOS_LABELS, TIPOS_AUDIENCIA,
};
use crate::patrones_abreviacion::{
    canonizar_entrada_alias_general, clave_estructural_alias, es_calificador_juzgado,
    es_calificador_terminal_juzgado, es_clave_alias_valida,
    extraer_abreviacion_numerica_unica_para_juzgado, resolver_abreviaciones_y_patrones_en_texto,
    sigla_desnuda_sin_calificador_en_texto, ResolucionPatronInferido,
};

const JUZGADOS_BASE_JSON: &str = include_str!("../resources/juzgados_base.json");
const MAX_ALIAS: usize = 180;

pub fn juzgados_base() -> &'static Vec<String> {
    static BASE: OnceLock<Vec<String>> = OnceLock::new();
    BASE.get_or_init(|| serde_json::from_str(JUZGADOS_BASE_JSON).unwrap_or_default())
}

// ---------------------------------------------------------------------------
// Extracción de features judiciales y normalización de entidades
// ---------------------------------------------------------------------------

pub fn normalizar_clave_entidad(texto: &str) -> String {
    let tokens = tokenizar_judicial(texto);
    tokens
        .into_iter()
        .filter(|t| t != "_rad_")
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn extraer_features_texto(texto: &str) -> Vec<(String, f64)> {
    let lower = quitar_tildes(&texto.to_lowercase());
    let tokens = tokenizar_judicial(texto);
    let mut mapa: BTreeMap<String, f64> = BTreeMap::new();

    for tok in &tokens {
        *mapa.entry(format!("u:{}", tok)).or_insert(0.0) += 1.0;
    }
    for par in tokens.windows(2) {
        *mapa.entry(format!("b:{}_{}", par[0], par[1])).or_insert(0.0) += 1.25;
    }
    for gram in ngramas_caracteres(texto, 4) {
        *mapa.entry(format!("c4:{}", gram)).or_insert(0.0) += 0.45;
    }

    // Indicadores estructurales de dominio judicial colombiano
    let indicadores: [(&str, bool); 9] = [
        (
            "ind:dice_si",
            lower.contains("se realizo: si")
                || lower.contains("se realizo?: si")
                || lower.contains("sin novedad")
                || lower.contains("se efectuo")
                || lower.contains("sentido de fallo")
                || lower.contains("se dio lectura"),
        ),
        (
            "ind:fracaso",
            lower.contains("fracas")
                || lower.contains("fracsa")
                || lower.contains("frcasa")
                || lower.contains("reprogram")
                || lower.contains("aplaz")
                || lower.contains("suspend")
                || lower.contains("no se realizo")
                || lower.contains("no se hizo"),
        ),
        (
            "ind:se_fija_nueva",
            lower.contains("se fija nueva fecha") || lower.contains("se fijo nueva fecha"),
        ),
        (
            "ind:se_fija_continuar",
            lower.contains("para continuar")
                || lower.contains("lectura")
                || lower.contains("se realizo y se fija"),
        ),
        (
            "ind:primera_persona",
            lower.contains("solicite")
                || lower.contains("pedi")
                || lower.contains("no pude")
                || lower.contains("me fue imposible")
                || lower.contains("no logre")
                || lower.contains("no he tenido contacto"),
        ),
        (
            "ind:def_confianza",
            lower.contains("contractual")
                || lower.contains("privado")
                || lower.contains("defianza")
                || lower.contains("def confianza")
                || lower.contains("def. confianza")
                || lower.contains("defensor de confianza")
                || lower.contains("abogado del procesado"),
        ),
        (
            "ind:fiscalia",
            lower.contains("fiscal") || lower.contains("preacuerdo"),
        ),
        (
            "ind:juez",
            lower.contains("juez")
                || lower.contains("despacho")
                || lower.contains("depacho")
                || lower.contains("vacaciones")
                || lower.contains("agenda")
                || lower.contains("titular"),
        ),
        ("ind:inpec", lower.contains("inpec") || lower.contains("traslad")),
    ];

    for (clave, activo) in indicadores {
        if activo {
            *mapa.entry(clave.to_string()).or_insert(0.0) += 1.6;
        }
    }

    let norma = mapa.values().map(|v| v * v).sum::<f64>().sqrt().max(1.0);
    mapa.into_iter()
        .map(|(k, v)| (k, v / norma))
        .collect()
}

// ---------------------------------------------------------------------------
// Clasificador 1: Regresión Logística Online con L2 + AdaGrad
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct ClasificadorBinarioLogRegL2 {
    pub pesos: HashMap<String, f64>,
    pub bias: f64,
    pub grad_sq: HashMap<String, f64>,
    pub bias_grad_sq: f64,
    pub lr: f64,
    pub l2: f64,
    pub muestras: usize,
}

impl Default for ClasificadorBinarioLogRegL2 {
    fn default() -> Self {
        Self {
            pesos: HashMap::new(),
            bias: 0.0,
            grad_sq: HashMap::new(),
            bias_grad_sq: 1.0,
            lr: 0.45,
            l2: 0.002,
            muestras: 0,
        }
    }
}

fn sigmoide(z: f64) -> f64 {
    let clamped = z.clamp(-25.0, 25.0);
    1.0 / (1.0 + (-clamped).exp())
}

impl ClasificadorBinarioLogRegL2 {
    pub fn predecir_prob(&self, feats: &[(String, f64)]) -> f64 {
        let mut z = self.bias;
        for (k, v) in feats {
            if let Some(&w) = self.pesos.get(k) {
                z += w * v;
            }
        }
        sigmoide(z)
    }

    pub fn actualizar(&mut self, feats: &[(String, f64)], positivo: bool, peso_muestra: f64) {
        let y = if positivo { 1.0 } else { 0.0 };
        let p = self.predecir_prob(feats);
        let err = (p - y) * peso_muestra;

        self.bias_grad_sq += err * err;
        let eta_b = self.lr / (self.bias_grad_sq + 1e-8).sqrt();
        self.bias -= eta_b * err;

        for (k, v) in feats {
            let w_prev = *self.pesos.get(k).unwrap_or(&0.0);
            let grad = err * v + self.l2 * w_prev;
            let gsq = self.grad_sq.entry(k.clone()).or_insert(1.0);
            *gsq += grad * grad;
            let eta = self.lr / (*gsq + 1e-8).sqrt();
            self.pesos.insert(k.clone(), w_prev - eta * grad);
        }
        self.muestras += 1;
    }
}

#[derive(Debug, Clone)]
pub struct ClasificadorMotivoLogRegL2 {
    pub clases: [HashMap<String, f64>; 8],
    pub biases: [f64; 8],
    pub grad_sq: [HashMap<String, f64>; 8],
    pub bias_grad_sq: [f64; 8],
    pub lr: f64,
    pub l2: f64,
    pub muestras: usize,
}

impl Default for ClasificadorMotivoLogRegL2 {
    fn default() -> Self {
        Self {
            clases: std::array::from_fn(|_| HashMap::new()),
            biases: [0.0; 8],
            grad_sq: std::array::from_fn(|_| HashMap::new()),
            bias_grad_sq: [1.0; 8],
            lr: 0.55,
            l2: 0.0015,
            muestras: 0,
        }
    }
}

impl ClasificadorMotivoLogRegL2 {
    pub fn predecir_probs(&self, feats: &[(String, f64)]) -> [f64; 8] {
        let mut logits = self.biases;
        for c in 0..8 {
            for (k, v) in feats {
                if let Some(&w) = self.clases[c].get(k) {
                    logits[c] += w * v;
                }
            }
        }
        let max_l = logits.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let mut exps = [0.0_f64; 8];
        let mut sum = 0.0_f64;
        for c in 0..8 {
            exps[c] = (logits[c] - max_l).clamp(-30.0, 30.0).exp();
            sum += exps[c];
        }
        if sum <= 0.0 {
            return [0.125; 8];
        }
        for e in &mut exps {
            *e /= sum;
        }
        exps
    }

    pub fn actualizar(&mut self, feats: &[(String, f64)], clase_idx: usize, peso_muestra: f64) {
        if clase_idx >= 8 {
            return;
        }
        let probs = self.predecir_probs(feats);
        for c in 0..8 {
            let target = if c == clase_idx { 1.0 } else { 0.0 };
            let err = (probs[c] - target) * peso_muestra;
            self.bias_grad_sq[c] += err * err;
            let eta_b = self.lr / (self.bias_grad_sq[c] + 1e-8).sqrt();
            self.biases[c] -= eta_b * err;

            for (k, v) in feats {
                let w_prev = *self.clases[c].get(k).unwrap_or(&0.0);
                let grad = err * v + self.l2 * w_prev;
                let gsq = self.grad_sq[c].entry(k.clone()).or_insert(1.0);
                *gsq += grad * grad;
                let eta = self.lr / (*gsq + 1e-8).sqrt();
                self.clases[c].insert(k.clone(), w_prev - eta * grad);
            }
        }
        self.muestras += 1;
    }
}

// ---------------------------------------------------------------------------
// Complement Naive Bayes (para benchmark comparativo offline)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct ComplementNaiveBayes {
    pub num_clases: usize,
    pub vocab: BTreeSet<String>,
    pub conteos_clase: Vec<HashMap<String, f64>>,
    pub total_clase: Vec<f64>,
    pub docs_clase: Vec<f64>,
    pub alpha: f64,
}

impl ComplementNaiveBayes {
    pub fn nuevo(num_clases: usize) -> Self {
        Self {
            num_clases,
            vocab: BTreeSet::new(),
            conteos_clase: vec![HashMap::new(); num_clases],
            total_clase: vec![0.0; num_clases],
            docs_clase: vec![0.0; num_clases],
            alpha: 1.0,
        }
    }

    pub fn observar(&mut self, feats: &[(String, f64)], clase_idx: usize) {
        if clase_idx >= self.num_clases {
            return;
        }
        self.docs_clase[clase_idx] += 1.0;
        for (k, v) in feats {
            let val = v.abs();
            self.vocab.insert(k.clone());
            *self.conteos_clase[clase_idx].entry(k.clone()).or_insert(0.0) += val;
            self.total_clase[clase_idx] += val;
        }
    }

    pub fn predecir_probs(&self, feats: &[(String, f64)]) -> Vec<f64> {
        let v_size = (self.vocab.len() as f64).max(1.0);
        let total_global: f64 = self.total_clase.iter().sum();
        let total_docs: f64 = self.docs_clase.iter().sum::<f64>().max(1.0);

        let mut scores = vec![0.0_f64; self.num_clases];
        for c in 0..self.num_clases {
            let comp_total = (total_global - self.total_clase[c]).max(0.0);
            let prior = ((self.docs_clase[c] + 0.5) / (total_docs + 0.5 * self.num_clases as f64)).ln();
            let mut weights_sum = 0.0_f64;
            let mut raw_w: Vec<(f64, f64)> = Vec::with_capacity(feats.len());
            for (k, val) in feats {
                let count_c = *self.conteos_clase[c].get(k).unwrap_or(&0.0);
                let total_k: f64 = self
                    .conteos_clase
                    .iter()
                    .map(|m| *m.get(k).unwrap_or(&0.0))
                    .sum();
                let comp_k = (total_k - count_c).max(0.0);
                let theta = (comp_k + self.alpha) / (comp_total + self.alpha * v_size);
                let w = -theta.ln();
                weights_sum += w.abs();
                raw_w.push((w, *val));
            }
            let norm = weights_sum.max(1.0);
            let dot: f64 = raw_w.iter().map(|(w, v)| (w / norm) * v).sum();
            scores[c] = prior + dot;
        }

        let max_s = scores.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let mut exps: Vec<f64> = scores
            .into_iter()
            .map(|s| (s - max_s).clamp(-30.0, 30.0).exp())
            .collect();
        let sum: f64 = exps.iter().sum::<f64>().max(1e-12);
        for e in &mut exps {
            *e /= sum;
        }
        exps
    }
}

// ---------------------------------------------------------------------------
// BM25 k-NN ponderado por similitud
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct RegistroHistorico {
    pub texto: String,
    pub tokens: Vec<String>,
    pub salida: AudienciaInput,
    pub defensor_clave: String,
    pub timestamp: String,
}

#[derive(Debug, Clone, Default)]
pub struct PrediccionKnn {
    pub realizada: Option<(String, f64)>,
    pub motivo: Option<(String, f64)>,
    pub tipo: Option<(String, f64)>,
    pub juzgado: Option<(String, f64)>,
}

/// Detecta si el texto fuente contiene alguna mención o sigla explícita de despacho/juzgado.
/// Evita falso positivo en términos genéricos de contexto ("despacho ocupado", "control de garantías").
pub(crate) fn texto_contiene_indicio_juzgado(texto: &str) -> bool {
    if !crate::models::extraer_siglas_cortas_juzgado(texto).is_empty() {
        return true;
    }
    let norm = normalizar_texto_sin_tildes(texto);
    for tok in norm
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
    {
        if matches!(
            tok,
            "juzgado"
                | "juzgados"
                | "jdo"
                | "jzg"
                | "tribunal"
                | "corte"
                | "promiscuo"
                | "promiscua"
                | "circuito"
                | "municipal"
                | "especializado"
                | "especializada"
                | "cto"
                | "mpal"
                | "pcto"
                | "jpm"
                | "jpc"
                | "jpma"
                | "jpca"
                | "jpmv"
                | "jpcv"
                | "jpms"
                | "jpmsa"
                | "jpes"
        ) {
            return true;
        }
        if tok.starts_with('j')
            && (3..=8).contains(&tok.len())
            && tok.as_bytes()[1].is_ascii_digit()
        {
            return true;
        }
    }
    false
}

fn municipios_juzgados_base() -> &'static BTreeSet<String> {
    static MUNIS: OnceLock<BTreeSet<String>> = OnceLock::new();
    MUNIS.get_or_init(|| {
        const EXCLUIR: &[&str] = &[
            "garantias",
            "conocimiento",
            "seguridad",
            "penas",
            "medidas",
            "funcion",
            "funciones",
            "circuito",
            "municipal",
            "adolescentes",
            "control",
            "ejecucion",
            "especializado",
            "especializada",
            "promiscuo",
            "promiscua",
            "penal",
            "juzgado",
            "de",
            "del",
            "la",
            "las",
            "los",
            "el",
            "en",
            "san",
            "santa",
        ];
        let mut set = BTreeSet::new();
        for j in juzgados_base() {
            let norm = normalizar_texto_sin_tildes(j);
            if let Some(ult) = norm.split_whitespace().last() {
                if ult.len() >= 4 && !EXCLUIR.contains(&ult) && !ult.chars().any(|c| c.is_ascii_digit()) {
                    set.insert(ult.to_string());
                }
            }
        }
        set
    })
}

/// Versión estricta de `texto_contiene_indicio_juzgado`: evita que una mención genérica aislada
/// de `"juzgado"` sin calificadores judiciales, números, siglas ni municipio dispare rellenos.
pub(crate) fn texto_contiene_indicio_juzgado_especifico(texto: &str) -> bool {
    if !texto_contiene_indicio_juzgado(texto) {
        return false;
    }
    if !crate::models::extraer_siglas_cortas_juzgado(texto).is_empty() {
        return true;
    }
    let norm = normalizar_texto_sin_tildes(texto);
    let tokens: Vec<&str> = norm
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect();
    let munis = municipios_juzgados_base();
    let es_ordinal_o_num_despacho = |tok: &str| -> bool {
        let clean = tok.trim_end_matches(['º', 'ª', '°']);
        if !clean.is_empty() && clean.chars().all(|c| c.is_ascii_digit()) {
            return clean.parse::<u32>().is_ok_and(|n| (1..=100).contains(&n));
        }
        matches!(
            tok,
            "primero"
                | "primera"
                | "segundo"
                | "segunda"
                | "tercero"
                | "tercera"
                | "cuarto"
                | "cuarta"
                | "quinto"
                | "quinta"
                | "sexto"
                | "sexta"
                | "septimo"
                | "septima"
                | "octavo"
                | "octava"
                | "noveno"
                | "novena"
                | "decimo"
                | "decima"
                | "undecimo"
                | "duodecimo"
                | "1ro"
                | "1ra"
                | "2do"
                | "2da"
                | "3ro"
                | "3ra"
                | "4to"
                | "4ta"
                | "5to"
                | "5ta"
                | "6to"
                | "7mo"
                | "8vo"
                | "9no"
                | "10mo"
        )
    };
    for (idx, &tok) in tokens.iter().enumerate() {
        if matches!(
            tok,
            "jdo"
                | "jzg"
                | "tribunal"
                | "corte"
                | "promiscuo"
                | "promiscua"
                | "circuito"
                | "municipal"
                | "especializado"
                | "especializada"
                | "cto"
                | "mpal"
                | "pcto"
                | "jpm"
                | "jpc"
                | "jpma"
                | "jpca"
                | "jpmv"
                | "jpcv"
                | "jpms"
                | "jpmsa"
                | "jpes"
                | "epms"
                | "penal"
                | "ejecucion"
                | "adolescentes"
        ) {
            return true;
        }
        if tok.starts_with('j')
            && (3..=8).contains(&tok.len())
            && tok.as_bytes()[1].is_ascii_digit()
        {
            return true;
        }
        if matches!(tok, "juzgado" | "juzgados") {
            if let Some(&sig) = tokens.get(idx + 1) {
                if es_ordinal_o_num_despacho(sig) || munis.contains(sig) {
                    return true;
                }
                if matches!(sig, "de" | "en" | "del") {
                    if let Some(&sig2) = tokens.get(idx + 2) {
                        if munis.contains(sig2) {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

pub fn predecir_knn_bm25(texto: &str, corpus: &[RegistroHistorico], k: usize) -> PrediccionKnn {
    predecir_knn_bm25_para_defensor(texto, corpus, k, None)
}

pub fn predecir_knn_bm25_para_defensor(
    texto: &str,
    corpus: &[RegistroHistorico],
    k: usize,
    defensor_clave: Option<&str>,
) -> PrediccionKnn {
    if corpus.is_empty() || texto.trim().is_empty() {
        return PrediccionKnn::default();
    }
    let query_tokens = tokenizar_judicial(texto);
    let docs: Vec<Vec<String>> = corpus.iter().map(|r| r.tokens.clone()).collect();
    let scores = calcular_bm25(&query_tokens, &docs);
    let def_act = defensor_clave
        .map(normalizar_clave_defensor)
        .unwrap_or_default();
    let ahora_dt = chrono::Local::now();

    let mut vecinos: Vec<(usize, f64)> = scores
        .into_iter()
        .enumerate()
        .filter(|(_, s)| *s > 0.25)
        .map(|(idx, s)| {
            let reg = &corpus[idx];
            let boost_def = if !def_act.is_empty()
                && !reg.defensor_clave.is_empty()
                && coincide_alcance_defensor(&reg.defensor_clave, &def_act)
            {
                1.85
            } else {
                1.0
            };
            let dias = chrono::DateTime::parse_from_rfc3339(&reg.timestamp)
                .map(|dt| (ahora_dt.signed_duration_since(dt).num_hours().max(0) as f64) / 24.0)
                .unwrap_or(20.0);
            let boost_rec = (0.65 + 0.55 * (-dias / 30.0).exp()).clamp(0.65, 1.25);
            (idx, s * boost_def * boost_rec)
        })
        .collect();
    vecinos.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    vecinos.truncate(k);

    if vecinos.is_empty() {
        return PrediccionKnn::default();
    }

    let votar = |extractor: fn(&AudienciaInput) -> String, contar_vacios: bool| -> Option<(String, f64)> {
        let mut votos: BTreeMap<String, (f64, String)> = BTreeMap::new();
        let mut peso_vacio = 0.0;
        let mut total_peso = 0.0;
        for &(idx, peso) in &vecinos {
            let val = extractor(&corpus[idx].salida);
            if val.is_empty() {
                if contar_vacios {
                    peso_vacio += peso;
                    total_peso += peso;
                }
                continue;
            }
            let clave = normalizar_texto_sin_tildes(&val);
            total_peso += peso;
            let e = votos.entry(clave).or_insert((0.0, val));
            e.0 += peso;
        }
        if total_peso <= 0.0 {
            return None;
        }
        votos
            .into_values()
            .max_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
            .and_then(|(peso, val)| {
                if contar_vacios && peso_vacio >= peso {
                    None
                } else {
                    Some((val, (peso / total_peso).clamp(0.0, 1.0)))
                }
            })
    };

    PrediccionKnn {
        realizada: votar(|a| a.realizada.trim().to_uppercase(), false),
        motivo: votar(|a| a.motivo.trim().to_string(), false),
        tipo: votar(|a| a.tipo.trim().to_string(), true),
        juzgado: votar(|a| a.juzgado.trim().to_string(), true),
    }
}

// ---------------------------------------------------------------------------
// Tabla estadística de alias, selección de candidatos y vinculación de radicado
// ---------------------------------------------------------------------------

/// Normaliza la clave de entrada de un alias para cualquier tipo de abreviación:
/// colapsa siglas con puntos (`"J.O."` -> `"jo"`, `"J.P.M. 04"` -> `"jpm 4"`), unifica ceros a la
/// izquierda (`"J04"` -> `"j4"`, `"JPM04"` -> `"jpm4"`, `"J04M"` -> `"j4m"`) y preserva letras
/// calificadoras aisladas (`"J4 M"` != `"J4 C"` != `"J4"`).
pub(crate) fn canonizar_entrada_alias(_campo: &str, entrada_raw: &str) -> String {
    canonizar_entrada_alias_general(entrada_raw)
}

#[cfg(test)]
fn actualizar_alias(
    memoria: &mut MemoriaAprendizaje,
    campo: &str,
    entrada_raw: &str,
    canonico_raw: &str,
    positivo: bool,
    ahora: &str,
) {
    actualizar_alias_para_defensor(
        memoria,
        campo,
        entrada_raw,
        canonico_raw,
        positivo,
        ahora,
        None,
    );
}

fn actualizar_alias_para_defensor(
    memoria: &mut MemoriaAprendizaje,
    campo: &str,
    entrada_raw: &str,
    canonico_raw: &str,
    positivo: bool,
    ahora: &str,
    defensor_clave: Option<&str>,
) {
    let entrada_norm = canonizar_entrada_alias(campo, entrada_raw);
    let entrada_segs = clave_estructural_alias(&entrada_norm);
    let canonico = colapsar_espacios(canonico_raw);
    let canonico_norm = normalizar_clave_entidad(&canonico);
    if !es_clave_alias_valida(&entrada_norm) || entrada_segs.is_empty() || canonico.len() < 3 {
        return;
    }

    let es_identidad = crate::patrones_abreviacion::es_identidad_alias(&entrada_norm, &canonico)
        || normalizar_texto_sin_tildes(&entrada_norm) == normalizar_texto_sin_tildes(&canonico);

    let def_norm = defensor_clave
        .map(normalizar_clave_defensor)
        .unwrap_or_default();
    let alcance_objetivo = if def_norm.is_empty() {
        "*".to_string()
    } else {
        def_norm.clone()
    };

    let aplica_mismo_ambito = |alcance: &str| -> bool {
        if alcance_objetivo == "*" {
            es_alcance_general(alcance)
        } else {
            coincide_alcance_defensor(alcance, &alcance_objetivo)
        }
    };

    let misma_entrada = |existente: &str| -> bool {
        let ex_norm = canonizar_entrada_alias(campo, existente);
        ex_norm == entrada_norm || clave_estructural_alias(&ex_norm) == entrada_segs
    };

    if positivo {
        for otro in &mut memoria.tabla_alias {
            if otro.campo == campo
                && misma_entrada(&otro.entrada_norm)
                && aplica_mismo_ambito(&otro.defensor_alcance)
                && normalizar_clave_entidad(&otro.canonico) != canonico_norm
            {
                aplicar_decaimiento_beta_con_prior_en(
                    &mut otro.alpha,
                    &mut otro.beta,
                    PRIOR_ALIAS_ALPHA,
                    PRIOR_ALIAS_BETA,
                    &otro.ultima_actualizacion,
                    Some(ahora),
                );
                otro.beta += 1.0;
                normalizar_ess_par(&mut otro.alpha, &mut otro.beta, MAX_ESS_N);
                otro.ultima_actualizacion = ahora.to_string();
            }
        }
    }

    // No guardar auto-alias identidad en tabla_alias (después de penalizar competidores si los había)
    if es_identidad {
        return;
    }

    // Prioridad de búsqueda para evitar duplicados, fugas negativas y falsas promociones:
    // 1) Coincidencia exacta en el mismo alcance (propio del defensor o "*" si es planilla general).
    // 2) En positivo con defensor activo: coincidencia ya promovida en Cuaderno General ("*").
    // 3) En positivo con defensor activo: coincidencia ACTIVA (no retractada: alpha > beta y q10 >= 0.22)
    //    de otro defensor para promoverla al Cuaderno General ("*"). Un alias retractado de otro defensor
    //    nunca se reutiliza ni contamina el aprendizaje del defensor activo.
    let idx_objetivo = if positivo {
        let mismo_alcance = memoria.tabla_alias.iter().position(|a| {
            a.campo == campo
                && misma_entrada(&a.entrada_norm)
                && normalizar_clave_entidad(&a.canonico) == canonico_norm
                && aplica_mismo_ambito(&a.defensor_alcance)
        });
        mismo_alcance
            .or_else(|| {
                if def_norm.is_empty() {
                    return None;
                }
                memoria.tabla_alias.iter().position(|a| {
                    a.campo == campo
                        && misma_entrada(&a.entrada_norm)
                        && normalizar_clave_entidad(&a.canonico) == canonico_norm
                        && es_alcance_general(&a.defensor_alcance)
                })
            })
            .or_else(|| {
                if def_norm.is_empty() {
                    return None;
                }
                memoria.tabla_alias.iter().position(|a| {
                    a.campo == campo
                        && misma_entrada(&a.entrada_norm)
                        && normalizar_clave_entidad(&a.canonico) == canonico_norm
                        && !es_alcance_general(&a.defensor_alcance)
                        && !coincide_alcance_defensor(&a.defensor_alcance, &def_norm)
                        && a.alpha > a.beta
                        && limite_inferior_bayesiano(a.alpha, a.beta) >= 0.22
                })
            })
    } else {
        memoria.tabla_alias.iter().position(|a| {
            a.campo == campo
                && misma_entrada(&a.entrada_norm)
                && normalizar_clave_entidad(&a.canonico) == canonico_norm
                && aplica_mismo_ambito(&a.defensor_alcance)
        })
    };

    if let Some(idx) = idx_objetivo {
        let alias = &mut memoria.tabla_alias[idx];
        aplicar_decaimiento_beta_con_prior_en(
            &mut alias.alpha,
            &mut alias.beta,
            PRIOR_ALIAS_ALPHA,
            PRIOR_ALIAS_BETA,
            &alias.ultima_actualizacion,
            Some(ahora),
        );
        if positivo {
            alias.alpha += 1.0;
            alias.canonico = canonico;
            // Si 2+ defensores distintos confirman la misma equivalencia, promover al Cuaderno General ("*")
            if !def_norm.is_empty() {
                if !es_alcance_general(&alias.defensor_alcance) {
                    let alc_norm = normalizar_clave_defensor(&alias.defensor_alcance);
                    if !alc_norm.is_empty() && !alias.defensores_confirmantes.contains(&alc_norm) {
                        alias.defensores_confirmantes.push(alc_norm);
                    }
                }
                if !alias.defensores_confirmantes.contains(&def_norm) {
                    alias.defensores_confirmantes.push(def_norm);
                }
                if alias.defensores_confirmantes.len() >= 2 {
                    alias.defensor_alcance = "*".to_string();
                }
            }
        } else {
            alias.beta += 1.0;
        }
        normalizar_ess_par(&mut alias.alpha, &mut alias.beta, MAX_ESS_N);
        alias.ultima_actualizacion = ahora.to_string();
        return;
    }

    if !positivo {
        return;
    }

    if memoria.tabla_alias.len() >= MAX_ALIAS {
        if let Some((idx_min, _)) = memoria
            .tabla_alias
            .iter()
            .enumerate()
            .min_by_key(|(idx, a)| {
                (
                    (limite_inferior_bayesiano(a.alpha, a.beta) * 10_000.0) as u32,
                    *idx,
                )
            })
        {
            memoria.tabla_alias.remove(idx_min);
        }
    }

    let mut confirmantes = Vec::new();
    if !def_norm.is_empty() {
        confirmantes.push(def_norm);
    }

    memoria.tabla_alias.push(AliasEstadistico {
        campo: campo.to_string(),
        entrada_norm,
        canonico,
        alpha: PRIOR_ALIAS_ALPHA + 1.0,
        beta: PRIOR_ALIAS_BETA,
        defensor_alcance: alcance_objetivo,
        defensores_confirmantes: confirmantes,
        ultima_actualizacion: ahora.to_string(),
    });
}

fn actualizar_preferencias_en_bloque(
    pref: &mut PreferenciasEstilo,
    texto: &str,
    prediccion: &AudienciaInput,
    final_usuario: &AudienciaInput,
    peso: f64,
) {
    const MAX_ESS_PREF: f64 = 12.0;
    let pred_obs = prediccion.observaciones.to_lowercase();
    let fin_obs = final_usuario.observaciones.to_lowercase();

    let pred_causas = pred_obs.contains("causas secundarias:");
    let fin_causas = fin_obs.contains("causas secundarias:");
    if pred_causas || fin_causas {
        if pred_causas != fin_causas {
            if fin_causas {
                pref.incluir_causas_secundarias_beta =
                    (pref.incluir_causas_secundarias_beta * 0.72).max(0.5);
            } else {
                pref.incluir_causas_secundarias_alpha =
                    (pref.incluir_causas_secundarias_alpha * 0.72).max(0.5);
            }
        }
        if fin_causas {
            pref.incluir_causas_secundarias_alpha += peso;
        } else {
            pref.incluir_causas_secundarias_beta += peso;
        }
        normalizar_ess_par(
            &mut pref.incluir_causas_secundarias_alpha,
            &mut pref.incluir_causas_secundarias_beta,
            MAX_ESS_PREF,
        );
    }

    let pred_reprog = pred_obs.contains("reprogramada para:");
    let fin_reprog = fin_obs.contains("reprogramada para:");
    if pred_reprog || fin_reprog {
        if pred_reprog != fin_reprog {
            if fin_reprog {
                pref.incluir_reprogramacion_beta =
                    (pref.incluir_reprogramacion_beta * 0.72).max(0.5);
            } else {
                pref.incluir_reprogramacion_alpha =
                    (pref.incluir_reprogramacion_alpha * 0.72).max(0.5);
            }
        }
        if fin_reprog {
            pref.incluir_reprogramacion_alpha += peso;
        } else {
            pref.incluir_reprogramacion_beta += peso;
        }
        normalizar_ess_par(
            &mut pref.incluir_reprogramacion_alpha,
            &mut pref.incluir_reprogramacion_beta,
            MAX_ESS_PREF,
        );
    }

    let texto_lower = quitar_tildes(&texto.to_lowercase());
    if (texto_lower.contains("se fija") || texto_lower.contains("se fijo"))
        && !texto_lower.contains("nueva fecha")
    {
        if final_usuario.realizada.trim().eq_ignore_ascii_case("NO") {
            pref.se_fija_aplazamiento_alpha += peso;
        } else if final_usuario.realizada.trim().eq_ignore_ascii_case("SI") {
            pref.se_fija_aplazamiento_beta += peso;
        }
        normalizar_ess_par(
            &mut pref.se_fija_aplazamiento_alpha,
            &mut pref.se_fija_aplazamiento_beta,
            MAX_ESS_PREF,
        );
    }

    // Preferencia adaptable: diligencia instalada (sin negación) que luego se suspende/declara fallida/reprograma
    let dice_instalada = texto_indica_instalacion_efectiva(&texto_lower);
    let dice_incidencia = texto_lower.contains("fallida")
        || texto_lower.contains("reprogram")
        || texto_lower.contains("reprgram")
        || texto_lower.contains("suspend")
        || texto_lower.contains("aplaz")
        || texto_lower.contains("apalz")
        || texto_lower.contains("nueva fecha");
    if dice_instalada && dice_incidencia {
        if final_usuario.realizada.trim().eq_ignore_ascii_case("SI") {
            pref.instalada_reprogramada_si_alpha += peso;
        } else if final_usuario.realizada.trim().eq_ignore_ascii_case("NO") {
            pref.instalada_reprogramada_si_beta += peso;
        }
        normalizar_ess_par(
            &mut pref.instalada_reprogramada_si_alpha,
            &mut pref.instalada_reprogramada_si_beta,
            MAX_ESS_PREF,
        );
    }
}

pub fn actualizar_alias_y_preferencias_en_memoria_para_defensor(
    memoria: &mut MemoriaAprendizaje,
    texto: &str,
    prediccion: &AudienciaInput,
    final_usuario: &AudienciaInput,
    campos_corregidos: &[CampoCorregido],
    ahora: &str,
    defensor_clave: Option<&str>,
) {
    let corregido = |campo: &str| campos_corregidos.iter().any(|c| c.campo == campo);
    let def_norm = defensor_clave
        .map(normalizar_clave_defensor)
        .filter(|s| !s.is_empty());
    let def_ref = def_norm.as_deref();

    // Detectar patrones inferidos vigentes ANTES de mutar memoria para poder confirmar o corregir
    // abreviaciones no numéricas (ej. "JPM Chimichagua", "AUD NULIDAD") cuando el usuario guarda.
    let patrones_previos = resolver_abreviaciones_y_patrones_en_texto(
        texto,
        &MemoriaAprendizaje::default(),
        memoria,
        &AppSettings::default(),
        &IndicePriorsExcel::default(),
        def_ref,
    );

    // 1. Tabla de alias para juzgado y tipo (por defensor + promoción automática a General)
    if !final_usuario.juzgado.trim().is_empty() {
        let clave_pred_juz = if corregido("juzgado") && !prediccion.juzgado.trim().is_empty() {
            Some(clave_estructural_alias(&prediccion.juzgado))
        } else {
            None
        };
        if corregido("juzgado") {
            if !prediccion.juzgado.trim().is_empty() {
                actualizar_alias_para_defensor(
                    memoria,
                    "juzgado",
                    &prediccion.juzgado,
                    &prediccion.juzgado,
                    false,
                    ahora,
                    def_ref,
                );
                actualizar_alias_para_defensor(
                    memoria,
                    "juzgado",
                    &prediccion.juzgado,
                    &final_usuario.juzgado,
                    true,
                    ahora,
                    def_ref,
                );
            }
            actualizar_alias_para_defensor(
                memoria,
                "juzgado",
                &final_usuario.juzgado,
                &final_usuario.juzgado,
                true,
                ahora,
                def_ref,
            );
        } else {
            actualizar_alias_para_defensor(
                memoria,
                "juzgado",
                &final_usuario.juzgado,
                &final_usuario.juzgado,
                true,
                ahora,
                def_ref,
            );
        }

        // Cosecha general: si el texto traía una abreviación numérica inequívoca (J10, JPM10, J10M,
        // EPMS 2, 10 MPAL, J10 CTO, P4, etc.) con el mismo número del juzgado guardado, aprender
        // la asociación directa sin duplicar conteo si `prediccion.juzgado` ya la registró.
        let mut clave_cosechada_juz = None;
        if let Some(abrev_num) =
            extraer_abreviacion_numerica_unica_para_juzgado(texto, &final_usuario.juzgado)
        {
            let segs_abrev = clave_estructural_alias(&abrev_num);
            if clave_pred_juz.as_ref() != Some(&segs_abrev) {
                actualizar_alias_para_defensor(
                    memoria,
                    "juzgado",
                    &abrev_num,
                    &final_usuario.juzgado,
                    true,
                    ahora,
                    def_ref,
                );
            }
            clave_cosechada_juz = Some(segs_abrev);
        }

        // Confirmación o corrección de patrones parametrizados (ej. slot léxico "JPM Chimichagua")
        let inf_juz: Vec<_> = patrones_previos
            .inferidas
            .iter()
            .filter(|p| p.campo == "juzgado")
            .collect();
        if inf_juz.len() == 1 {
            let p = inf_juz[0];
            let segs_inf = clave_estructural_alias(&p.abreviacion_detectada);
            if clave_pred_juz.as_ref() != Some(&segs_inf)
                && clave_cosechada_juz.as_ref() != Some(&segs_inf)
                && normalizar_clave_entidad(&p.abreviacion_detectada)
                    != normalizar_clave_entidad(&final_usuario.juzgado)
            {
                actualizar_alias_para_defensor(
                    memoria,
                    "juzgado",
                    &p.abreviacion_detectada,
                    &final_usuario.juzgado,
                    true,
                    ahora,
                    def_ref,
                );
            }
        }
    }

    if !final_usuario.tipo.trim().is_empty() && final_usuario.tipo != "Otra" {
        let clave_pred_tipo = if corregido("tipo") && !prediccion.tipo.trim().is_empty() {
            Some(clave_estructural_alias(&prediccion.tipo))
        } else {
            None
        };
        if corregido("tipo") {
            if !prediccion.tipo.trim().is_empty() {
                actualizar_alias_para_defensor(
                    memoria,
                    "tipo",
                    &prediccion.tipo,
                    &prediccion.tipo,
                    false,
                    ahora,
                    def_ref,
                );
                actualizar_alias_para_defensor(
                    memoria,
                    "tipo",
                    &prediccion.tipo,
                    &final_usuario.tipo,
                    true,
                    ahora,
                    def_ref,
                );
            }
            actualizar_alias_para_defensor(
                memoria,
                "tipo",
                &final_usuario.tipo,
                &final_usuario.tipo,
                true,
                ahora,
                def_ref,
            );
        } else {
            actualizar_alias_para_defensor(
                memoria,
                "tipo",
                &final_usuario.tipo,
                &final_usuario.tipo,
                true,
                ahora,
                def_ref,
            );
        }

        let inf_tipo: Vec<_> = patrones_previos
            .inferidas
            .iter()
            .filter(|p| p.campo == "tipo")
            .collect();
        if inf_tipo.len() == 1 {
            let p = inf_tipo[0];
            let segs_inf = clave_estructural_alias(&p.abreviacion_detectada);
            if clave_pred_tipo.as_ref() != Some(&segs_inf)
                && normalizar_clave_entidad(&p.abreviacion_detectada)
                    != normalizar_clave_entidad(&final_usuario.tipo)
            {
                actualizar_alias_para_defensor(
                    memoria,
                    "tipo",
                    &p.abreviacion_detectada,
                    &final_usuario.tipo,
                    true,
                    ahora,
                    def_ref,
                );
            }
        }
    }

    // 2. Preferencias estilísticas adaptables (cuaderno del defensor + aporte suavizado al Cuaderno General)
    if let Some(ref dk) = def_norm {
        let base_global = memoria.preferencias_estilo.clone();
        let entry = memoria
            .preferencias_por_defensor
            .entry(dk.clone())
            .or_insert(base_global);
        actualizar_preferencias_en_bloque(entry, texto, prediccion, final_usuario, 1.0);
        actualizar_preferencias_en_bloque(
            &mut memoria.preferencias_estilo,
            texto,
            prediccion,
            final_usuario,
            0.35,
        );
    } else {
        actualizar_preferencias_en_bloque(
            &mut memoria.preferencias_estilo,
            texto,
            prediccion,
            final_usuario,
            1.0,
        );
    }
}

pub fn actualizar_alias_y_preferencias_en_memoria(
    memoria: &mut MemoriaAprendizaje,
    texto: &str,
    prediccion: &AudienciaInput,
    final_usuario: &AudienciaInput,
    campos_corregidos: &[CampoCorregido],
    ahora: &str,
) {
    actualizar_alias_y_preferencias_en_memoria_para_defensor(
        memoria,
        texto,
        prediccion,
        final_usuario,
        campos_corregidos,
        ahora,
        None,
    );
}

#[derive(Debug, Clone, Default)]
pub struct CandidatosPrompt {
    pub juzgados_top: Vec<String>,
    pub tipos_top: Vec<String>,
    pub radicado_vinculado: Option<ProcesoHabitual>,
    pub siglas_resueltas: Vec<(String, String)>,
    pub patrones_inferidos: Vec<ResolucionPatronInferido>,
}

fn puntuar_candidato_entidad(query_tokens: &BTreeSet<String>, cand: &str, freq_prior: u32, bonus: f64) -> f64 {
    let cand_tokens: BTreeSet<String> = tokenizar_judicial(cand).into_iter().collect();
    if cand_tokens.is_empty() {
        return 0.0;
    }
    let comunes = query_tokens.intersection(&cand_tokens).count() as f64;
    if comunes == 0.0 && freq_prior == 0 && bonus <= 0.0 {
        return 0.0;
    }
    let jaccard = comunes / (cand_tokens.len().max(1) as f64);
    let prior_log = (1.0 + freq_prior as f64).ln() * 0.12;
    jaccard * 3.0 + comunes * 0.45 + prior_log + bonus
}

fn detectar_tipos_mencionados_en_texto(texto: &str) -> Vec<String> {
    let norm = normalizar_texto_sin_tildes(texto);
    let mut tipos = Vec::new();
    let pistas: &[(&str, &str)] = &[
        ("control de garantias", "Audiencia de control de legalidad"),
        ("control de legalidad", "Audiencia de control de legalidad"),
        ("juicio oral", "Audiencia de juicio oral"),
        ("preparatoria", "Audiencia preparatoria"),
        ("acusacion", "Audiencia de acusación"),
        ("preclusion", "Audiencia de preclusión"),
        ("imputacion", "Audiencia de imputación"),
        ("concentrada", "Audiencia concentrada"),
        ("preliminar", "Audiencia preliminar"),
        ("medida de aseguramiento", "Audiencia de medidas de aseguramiento"),
        ("medidas de aseguramiento", "Audiencia de medidas de aseguramiento"),
        ("alegatos de conclusion", "Alegatos de conclusión"),
        ("conciliacion", "Audiencia de conciliación"),
        ("individualizacion de pena", "Audiencia de individualización de pena"),
        ("reparacion integral", "Audiencia de incidente de reparación integral"),
        ("nulidad", "Audiencia de nulidad"),
        ("prorroga", "Audiencia de prórroga"),
        ("revision de medida", "Audiencia de revisión de medida"),
        ("verificacion de cumplimiento", "Audiencia de verificación de cumplimiento"),
    ];
    for (clave, oficial) in pistas {
        if norm.contains(clave) {
            let k = normalizar_clave_catalogo(oficial);
            if !tipos.contains(&k) {
                tipos.push(k);
            }
        }
    }
    tipos
}

pub fn seleccionar_candidatos_prompt_con_base_para_defensor(
    texto: &str,
    base: &MemoriaAprendizaje,
    local: &MemoriaAprendizaje,
    settings: &AppSettings,
    priors: &IndicePriorsExcel,
    defensor: Option<&str>,
) -> CandidatosPrompt {
    let query_tokens: BTreeSet<String> = tokenizar_judicial(texto).into_iter().collect();
    let def_clave = defensor.map(normalizar_clave_defensor).unwrap_or_default();
    let siglas_texto = extraer_siglas_cortas_juzgado(texto);
    let prefijo_dane = extraer_prefijo_dane_radicado(texto);
    let tipos_detectados = detectar_tipos_mencionados_en_texto(texto);

    // 1. Candidatos de juzgado combinando: Mapa de Conexiones (GrafoAsociaciones) + alias + settings + priors + JUZGADOS_BASE
    let mut mapa_juz: BTreeMap<String, (String, f64)> = BTreeMap::new();
    let sumar_juz = |mapa: &mut BTreeMap<String, (String, f64)>, nombre: &str, extra_score: f64| {
        let limpio = colapsar_espacios(nombre);
        if limpio.is_empty() {
            return;
        }
        let clave = normalizar_clave_entidad(&limpio);
        let freq = *priors.juzgados_freq.get(&limpio).unwrap_or(&0);
        let base_score = puntuar_candidato_entidad(&query_tokens, &limpio, freq, 0.0);
        match mapa.get_mut(&clave) {
            Some(existente) => {
                existente.1 += extra_score;
                if limpio.len() > existente.0.len() {
                    existente.0 = limpio;
                }
            }
            None => {
                let total = base_score + extra_score;
                if total > 0.05 {
                    mapa.insert(clave, (limpio, total));
                }
            }
        }
    };

    // 1a. Alias validados y candidatos recientes (>= 0.22 ya sugiere en prompt; prioriza defensor activo)
    for a in combinar_alias_local_sobre_base(base, local) {
        if a.campo != "juzgado" {
            continue;
        }
        let es_gen = es_alcance_general(&a.defensor_alcance);
        let es_def = !es_gen && coincide_alcance_defensor(&a.defensor_alcance, &def_clave);
        if !es_gen && !es_def {
            continue;
        }
        let lb = limite_inferior_bayesiano(a.alpha, a.beta);
        if lb >= 0.22 {
            let mult_def = if es_def { 1.35 } else { 1.0 };
            sumar_juz(&mut mapa_juz, &a.canonico, lb * 1.8 * mult_def);
        }
    }

    // 1b. Aristas del Mapa de Conexiones ligero (GrafoAsociaciones)
    if !def_clave.is_empty() {
        if let Some(juz_def) = priors.grafo.defensor_a_juzgados.get(&def_clave) {
            for (j, &freq) in juz_def {
                sumar_juz(&mut mapa_juz, j, (1.0 + freq as f64).ln() * 0.55);
            }
        }
        if let Some(siglas_def) = priors.grafo.defensor_sigla_a_juzgado.get(&def_clave) {
            for sigla in &siglas_texto {
                if let Some(destinos) = siglas_def.get(sigla) {
                    for (j, &freq) in destinos {
                        let peso = 1.6 + (1.0 + freq as f64).ln() * 0.85;
                        sumar_juz(&mut mapa_juz, j, peso);
                    }
                }
            }
        }
    }
    if let Some(ref prefijo) = prefijo_dane {
        if let Some(juz_mun) = priors.grafo.prefijo_radicado_a_juzgados.get(prefijo) {
            for (j, &freq) in juz_mun {
                sumar_juz(&mut mapa_juz, j, 0.90 + (1.0 + freq as f64).ln() * 0.50);
            }
        }
    }
    for tipo_k in &tipos_detectados {
        if let Some(juz_tipo) = priors.grafo.tipo_a_juzgados.get(tipo_k) {
            for (j, &freq) in juz_tipo {
                sumar_juz(&mut mapa_juz, j, 0.55 + (1.0 + freq as f64).ln() * 0.35);
            }
        }
    }

    // 1c. Catálogos de usuario, priors globales y JUZGADOS_BASE
    for j in &settings.juzgados {
        sumar_juz(&mut mapa_juz, j, 0.35);
    }
    for j in priors.juzgados_freq.keys() {
        sumar_juz(&mut mapa_juz, j, 0.25);
    }
    for j in juzgados_base() {
        sumar_juz(&mut mapa_juz, j, 0.0);
    }

    // 1d. Resolución general de abreviaciones exactas validadas (juzgado y tipo, sin limitarse a J#)
    //     y patrones parametrizados inferidos ({N} y {X}) con candados de seguridad.
    let res_abrevs = resolver_abreviaciones_y_patrones_en_texto(
        texto, base, local, settings, priors, defensor,
    );

    let mut siglas_resueltas: Vec<(String, String)> = Vec::new();
    let mut claves_siglas_vistas: BTreeSet<String> = BTreeSet::new();

    for (campo_abrev, abrev_norm, canonico) in &res_abrevs.exactas {
        if campo_abrev == "juzgado" {
            sumar_juz(&mut mapa_juz, canonico, 2.2);
        }
        if claves_siglas_vistas.insert(abrev_norm.clone()) {
            siglas_resueltas.push((abrev_norm.clone(), canonico.clone()));
        }
    }

    // Respaldo del Mapa de Conexiones (GrafoAsociaciones) para siglas `j#` presentes en Excel
    // cuando no fueron cubiertas por un alias exacto y aparecen desnudas (sin CTO/Circuito/MPAL/M).
    for sigla in &siglas_texto {
        if claves_siglas_vistas.contains(sigla)
            || !sigla_desnuda_sin_calificador_en_texto(texto, sigla)
        {
            continue;
        }
        if let Some(res_alias) = resolver_alias_exacto_validado_con_base_para_defensor(
            base, local, "juzgado", sigla, 0.30, defensor,
        ) {
            if claves_siglas_vistas.insert(sigla.clone()) {
                siglas_resueltas.push((sigla.clone(), res_alias));
            }
            continue;
        }
        if !def_clave.is_empty() {
            if let Some(destinos) = priors
                .grafo
                .defensor_sigla_a_juzgado
                .get(&def_clave)
                .and_then(|m| m.get(sigla))
            {
                let mut mejor_grafo: Option<(&String, f64, u32)> = None;
                for (j, &freq) in destinos {
                    if freq == 0 {
                        continue;
                    }
                    let clave = normalizar_clave_entidad(&colapsar_espacios(j));
                    let score_comb = mapa_juz.get(&clave).map(|(_, s)| *s).unwrap_or(0.0);
                    let supera = match mejor_grafo {
                        None => true,
                        Some((_, bs, bf)) => {
                            score_comb > bs + 1e-6 || ((score_comb - bs).abs() <= 1e-6 && freq > bf)
                        }
                    };
                    if supera {
                        mejor_grafo = Some((j, score_comb, freq));
                    }
                }
                if let Some((j_top, _, _)) = mejor_grafo {
                    if claves_siglas_vistas.insert(sigla.clone()) {
                        siglas_resueltas.push((sigla.clone(), j_top.clone()));
                    }
                }
            }
        }
    }

    // Filtrar patrones inferidos cuya abreviación ya fue resuelta de forma exacta (incluyendo grafo)
    let patrones_inferidos: Vec<ResolucionPatronInferido> = res_abrevs
        .inferidas
        .into_iter()
        .filter(|p| {
            let k = canonizar_entrada_alias(&p.campo, &p.abreviacion_detectada);
            !claves_siglas_vistas.contains(&k)
        })
        .collect();

    for p in &patrones_inferidos {
        if p.campo == "juzgado" {
            sumar_juz(&mut mapa_juz, &p.expansion_sugerida, 1.35 + p.confianza_q10 * 0.9);
        }
    }

    let mut juzgados_vec: Vec<(String, f64)> = mapa_juz.into_values().collect();
    juzgados_vec.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let juzgados_top: Vec<String> = juzgados_vec.into_iter().take(5).map(|(n, _)| n).collect();

    // 2. Candidatos de tipo de audiencia (cruzando alias + patrones + defensor_a_tipos del grafo + settings + priors + TIPOS_AUDIENCIA)
    let mut mapa_tipo: BTreeMap<String, (String, f64)> = BTreeMap::new();
    let mut sumar_tipo = |nombre: &str, extra_score: f64| {
        let limpio = colapsar_espacios(nombre);
        if limpio.is_empty() || limpio == "Otra" {
            return;
        }
        let clave = normalizar_clave_entidad(&limpio);
        let freq = *priors.tipos_freq.get(&limpio).unwrap_or(&0);
        let base_score = puntuar_candidato_entidad(&query_tokens, &limpio, freq, 0.0);
        match mapa_tipo.get_mut(&clave) {
            Some(existente) => existente.1 += extra_score,
            None => {
                let total = base_score + extra_score;
                if total > 0.05 {
                    mapa_tipo.insert(clave, (limpio, total));
                }
            }
        }
    };

    for (campo_abrev, _, canonico) in &res_abrevs.exactas {
        if campo_abrev == "tipo" {
            sumar_tipo(canonico, 2.2);
        }
    }
    for p in &patrones_inferidos {
        if p.campo == "tipo" {
            sumar_tipo(&p.expansion_sugerida, 1.35 + p.confianza_q10 * 0.9);
        }
    }
    if !def_clave.is_empty() {
        if let Some(tipos_def) = priors.grafo.defensor_a_tipos.get(&def_clave) {
            for (t, &freq) in tipos_def {
                sumar_tipo(t, (1.0 + freq as f64).ln() * 0.45);
            }
        }
    }
    for t in &settings.tipos_audiencia {
        sumar_tipo(t, 0.35);
    }
    for t in priors.tipos_freq.keys() {
        sumar_tipo(t, 0.25);
    }
    for &t in &TIPOS_AUDIENCIA {
        sumar_tipo(t, 0.0);
    }

    let mut tipos_vec: Vec<(String, f64)> = mapa_tipo.into_values().collect();
    tipos_vec.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let tipos_top: Vec<String> = tipos_vec.into_iter().take(5).map(|(n, _)| n).collect();

    // 3. Vinculación de entidad por número de radicado desde .lokus_priors.json
    let mut radicado_vinculado = None;
    for num in extraer_numeros_radicado(texto) {
        if let Some(proc_hab) = priors.procesos_por_numero.get(&num) {
            radicado_vinculado = Some(proc_hab.clone());
            break;
        }
    }

    CandidatosPrompt {
        juzgados_top,
        tipos_top,
        radicado_vinculado,
        siglas_resueltas,
        patrones_inferidos,
    }
}

pub fn seleccionar_candidatos_prompt_para_defensor(
    texto: &str,
    memoria: &MemoriaAprendizaje,
    settings: &AppSettings,
    priors: &IndicePriorsExcel,
    defensor: Option<&str>,
) -> CandidatosPrompt {
    let base = MemoriaAprendizaje::default();
    seleccionar_candidatos_prompt_con_base_para_defensor(
        texto, &base, memoria, settings, priors, defensor,
    )
}

pub fn seleccionar_candidatos_prompt(
    texto: &str,
    memoria: &MemoriaAprendizaje,
    settings: &AppSettings,
    priors: &IndicePriorsExcel,
) -> CandidatosPrompt {
    seleccionar_candidatos_prompt_para_defensor(texto, memoria, settings, priors, None)
}

fn re_am_explicito() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(?:(?:\b|\d)\s*am\b|\ba\.\s*m\.?|\bmadrugada\b|\bmanana\b)").ok()
    })
    .as_ref()
}

fn re_pm_explicito() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(?:(?:\b|\d)\s*pm\b|\bp\.\s*m\.?|\btarde\b|\bnoche\b)").ok()
    })
    .as_ref()
}

fn detectar_am_pm_ligado_a_hora(lower: &str, h_12: u32) -> (bool, bool) {
    let Ok(re_local) = Regex::new(&format!(
        r"(?i)(?:^|[^\d])0?{}(?:\s*[:.]\s*\d{{1,2}}|\s*:)?\s*(?:(a\.?\s*m\.?|am|madrugada|de la manana|en la manana)\b|(p\.?\s*m\.?|pm|tarde|de la tarde|en la tarde|noche|de la noche)\b)",
        h_12
    )) else {
        return (false, false);
    };
    let mut am = false;
    let mut pm = false;
    for cap in re_local.captures_iter(lower) {
        if cap.get(1).is_some() {
            am = true;
        }
        if cap.get(2).is_some() {
            pm = true;
        }
    }
    (am, pm)
}

fn contiene_otra_hora_con_meridiano(lower: &str) -> bool {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b\d{1,2}(?:\s*[:.]\s*\d{1,2}|\s*:)?\s*(?:a\.?\s*m\.?|p\.?\s*m\.?|am|pm)\b")
            .ok()
    })
    .as_ref()
    .is_some_and(|re| re.is_match(lower))
}

/// Resuelve ambigüedades AM/PM usando indicadores explícitos ligados a la hora extraída +
/// prior empírico de jornada laboral judicial (07:00–18:00) y frecuencias observadas en `.xlsx`.
pub fn resolver_hora_con_prior(
    hora: &str,
    minuto: &str,
    texto: &str,
    priors: &IndicePriorsExcel,
) -> (String, String, bool) {
    let h_trim = hora.trim();
    let m_trim = minuto.trim();
    if h_trim.is_empty() {
        return (String::new(), String::new(), false);
    }
    let Ok(h) = h_trim.parse::<u32>() else {
        return (h_trim.to_string(), m_trim.to_string(), false);
    };
    if h > 23 {
        return (h_trim.to_string(), m_trim.to_string(), false);
    }

    let lower = quitar_tildes(&texto.to_lowercase());
    let h_12 = if h > 12 { h - 12 } else { h };
    let (am_ligado, pm_ligado) = detectar_am_pm_ligado_a_hora(&lower, h_12);
    let hay_otra_hora_meridiano = contiene_otra_hora_con_meridiano(&lower);

    // Solo usamos detección global libre cuando no hay otro token horario explícito en el texto
    // (evita que una fecha de reprogramación "11:30 AM" vuelva AM una audiencia de las "2:30").
    let (tiene_am_explicito, tiene_pm_explicito) = if am_ligado || pm_ligado {
        (am_ligado, pm_ligado)
    } else if !hay_otra_hora_meridiano {
        (
            re_am_explicito().is_some_and(|re| re.is_match(&lower)),
            re_pm_explicito().is_some_and(|re| re.is_match(&lower)),
        )
    } else {
        (
            lower.contains("en la manana") || lower.contains("de la manana") || lower.contains("madrugada"),
            lower.contains("en la tarde") || lower.contains("de la tarde"),
        )
    };

    let mut hora_resuelta = h;
    let mut modificada = false;

    if (1..=6).contains(&h) && !tiene_am_explicito {
        let freq_am = *priors.horas_freq.get(&h).unwrap_or(&0);
        let freq_pm = *priors.horas_freq.get(&(h + 12)).unwrap_or(&0);
        // En jornada laboral judicial colombiana (07:00–18:00), 01..06 sin "AM" explícito
        // corresponde a la tarde (13..18), salvo que el histórico muestre lo contrario.
        if tiene_pm_explicito || freq_pm >= freq_am {
            hora_resuelta = h + 12;
            modificada = true;
        }
    } else if (7..=11).contains(&h) && tiene_pm_explicito && !tiene_am_explicito {
        hora_resuelta = h + 12;
        modificada = true;
    } else if (13..=23).contains(&h) && tiene_am_explicito && !tiene_pm_explicito {
        hora_resuelta = h - 12;
        modificada = true;
    }

    let m_out = if m_trim.is_empty() {
        "00".to_string()
    } else {
        m_trim.to_string()
    };
    (format!("{:02}", hora_resuelta), m_out, modificada)
}

// ---------------------------------------------------------------------------
// Motor Estadístico Híbrido Unificado
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct MotorEstadisticoLocal {
    pub clf_realizada: ClasificadorBinarioLogRegL2,
    pub clf_motivo: ClasificadorMotivoLogRegL2,
    pub corpus_knn: Vec<RegistroHistorico>,
    pub muestras_entrenamiento: usize,
    pub conteo_realizada: [usize; 2],
    pub conteo_motivo: [usize; 8],
}

impl MotorEstadisticoLocal {
    pub fn entrenar_desde_memorias(
        base: &MemoriaAprendizaje,
        local: &MemoriaAprendizaje,
    ) -> Self {
        Self::entrenar_desde_memorias_para_defensor(base, local, None)
    }

    pub fn entrenar_desde_memorias_para_defensor(
        base: &MemoriaAprendizaje,
        local: &MemoriaAprendizaje,
        defensor: Option<&str>,
    ) -> Self {
        let mut clf_realizada = ClasificadorBinarioLogRegL2::default();
        let mut clf_motivo = ClasificadorMotivoLogRegL2::default();
        let mut corpus_knn: Vec<RegistroHistorico> = Vec::new();
        let mut conteo_realizada = [0usize; 2];
        let mut conteo_motivo = [0usize; 8];
        let def_clave = defensor.map(normalizar_clave_defensor).unwrap_or_default();
        let ahora_dt = chrono::Local::now();

        struct MuestraOrdenada {
            ts: String,
            es_local: bool,
            es_del_defensor: bool,
            peso_recencia: f64,
            feats: Vec<(String, f64)>,
            es_si_opt: Option<bool>,
            motivo_idx_opt: Option<usize>,
        }
        let mut buffer: Vec<MuestraOrdenada> = Vec::new();

        let peso_recencia_de = |ts: &str| -> f64 {
            let dias = chrono::DateTime::parse_from_rfc3339(ts)
                .map(|dt| (ahora_dt.signed_duration_since(dt).num_hours().max(0) as f64) / 24.0)
                .unwrap_or(30.0);
            (0.45 + 0.85 * (-dias / 30.0).exp()).clamp(0.45, 1.35)
        };

        // Reunir observaciones respetando resets y aislando por defensor (`base` primero, luego `local` cronológico)
        let local_ac_ids: BTreeSet<&str> = local
            .ejemplos_aciertos
            .iter()
            .filter(|e| !e.id.trim().is_empty())
            .map(|e| e.id.as_str())
            .collect();
        for (es_local, ac) in local
            .ejemplos_aciertos
            .iter()
            .map(|e| (true, e))
            .chain(
                base.ejemplos_aciertos
                    .iter()
                    .filter(|e| e.id.trim().is_empty() || !local_ac_ids.contains(e.id.as_str()))
                    .map(|e| (false, e)),
            )
        {
            if ac.texto_anonimizado.trim().is_empty()
                || item_bloqueado_por_reset(local, &ac.defensor_clave, &ac.registrada)
            {
                continue;
            }
            let es_del_def = !def_clave.is_empty()
                && !ac.defensor_clave.trim().is_empty()
                && coincide_alcance_defensor(&ac.defensor_clave, &def_clave);
            if !es_alcance_general(&ac.defensor_clave) && !es_del_def {
                continue;
            }
            let feats = extraer_features_texto(&ac.texto_anonimizado);
            let real_up = ac.salida_anonimizada.realizada.trim().to_uppercase();
            let mut es_si_opt = None;
            let mut motivo_idx_opt = None;
            if real_up == "SI" || real_up == "NO" {
                let es_si = real_up == "SI";
                es_si_opt = Some(es_si);
                conteo_realizada[if es_si { 0 } else { 1 }] += 1;
                if !es_si {
                    if let Some(idx) = mapear_motivo_a_indice(&ac.salida_anonimizada.motivo) {
                        conteo_motivo[idx] += 1;
                        motivo_idx_opt = Some(idx);
                    }
                }
            }
            buffer.push(MuestraOrdenada {
                ts: ac.registrada.clone(),
                es_local,
                es_del_defensor: es_del_def,
                peso_recencia: peso_recencia_de(&ac.registrada),
                feats,
                es_si_opt,
                motivo_idx_opt,
            });
            corpus_knn.push(RegistroHistorico {
                texto: ac.texto_anonimizado.clone(),
                tokens: tokenizar_judicial(&ac.texto_anonimizado),
                salida: ac.salida_anonimizada.clone(),
                defensor_clave: normalizar_clave_defensor(&ac.defensor_clave),
                timestamp: ac.registrada.clone(),
            });
        }

        let local_corr_ids: BTreeSet<&str> = local
            .correcciones
            .iter()
            .filter(|c| !c.id.trim().is_empty())
            .map(|c| c.id.as_str())
            .collect();
        for (es_local, c) in local
            .correcciones
            .iter()
            .map(|c| (true, c))
            .chain(
                base.correcciones
                    .iter()
                    .filter(|c| c.id.trim().is_empty() || !local_corr_ids.contains(c.id.as_str()))
                    .map(|c| (false, c)),
            )
        {
            if c.estado == "descartada"
                || c.texto_original.trim().is_empty()
                || item_bloqueado_por_reset(local, &c.defensor_clave, &c.registrada)
            {
                continue;
            }
            let es_del_def = !def_clave.is_empty()
                && !c.defensor_clave.trim().is_empty()
                && coincide_alcance_defensor(&c.defensor_clave, &def_clave);
            if !es_alcance_general(&c.defensor_clave) && !es_del_def {
                continue;
            }
            let feats = extraer_features_texto(&c.texto_original);
            let real_up = c.final_usuario.realizada.trim().to_uppercase();
            let mut es_si_opt = None;
            let mut motivo_idx_opt = None;
            if real_up == "SI" || real_up == "NO" {
                let es_si = real_up == "SI";
                es_si_opt = Some(es_si);
                conteo_realizada[if es_si { 0 } else { 1 }] += 1;
                if !es_si {
                    if let Some(idx) = mapear_motivo_a_indice(&c.final_usuario.motivo) {
                        conteo_motivo[idx] += 1;
                        motivo_idx_opt = Some(idx);
                    }
                }
            }
            buffer.push(MuestraOrdenada {
                ts: c.registrada.clone(),
                es_local,
                es_del_defensor: es_del_def,
                peso_recencia: peso_recencia_de(&c.registrada) * 1.15,
                feats,
                es_si_opt,
                motivo_idx_opt,
            });
            corpus_knn.push(RegistroHistorico {
                texto: c.texto_original.clone(),
                tokens: tokenizar_judicial(&c.texto_original),
                salida: c.final_usuario.clone(),
                defensor_clave: normalizar_clave_defensor(&c.defensor_clave),
                timestamp: c.registrada.clone(),
            });
        }

        // Orden estricto cronológico (`base` antes que `local`, antiguo antes que reciente)
        buffer.sort_by(|a, b| a.ts.cmp(&b.ts).then_with(|| a.es_local.cmp(&b.es_local)));

        let n_def_real = buffer.iter().filter(|m| m.es_del_defensor).count();
        let peso_global = if def_clave.is_empty() {
            1.0
        } else if n_def_real >= 8 {
            0.12
        } else {
            0.35
        };

        let mut muestras_realizada: Vec<(&[(String, f64)], bool, f64)> = Vec::new();
        let mut muestras_motivo: Vec<(&[(String, f64)], usize, f64)> = Vec::new();
        for m in &buffer {
            let base_def = if m.es_del_defensor { 2.0 } else { peso_global };
            let w = base_def * m.peso_recencia;
            if let Some(es_si) = m.es_si_opt {
                muestras_realizada.push((&m.feats, es_si, w));
            }
            if let Some(idx) = m.motivo_idx_opt {
                muestras_motivo.push((&m.feats, idx, w));
            }
        }

        // 4 pasadas deterministas sobre el búfer ordenado cronológicamente (< 1.5 ms para <= 500 casos)
        for _ in 0..4 {
            for &(feats, es_si, peso) in &muestras_realizada {
                clf_realizada.actualizar(feats, es_si, peso);
            }
            for &(feats, idx, peso) in &muestras_motivo {
                clf_motivo.actualizar(feats, idx, peso);
            }
        }

        Self {
            clf_realizada,
            clf_motivo,
            muestras_entrenamiento: muestras_realizada.len(),
            corpus_knn,
            conteo_realizada,
            conteo_motivo,
        }
    }

    pub fn predecir(
        &self,
        texto: &str,
        memoria: &MemoriaAprendizaje,
        priors: &IndicePriorsExcel,
    ) -> PrediccionLocalResumen {
        self.predecir_para_defensor(texto, memoria, priors, None)
    }

    pub fn predecir_para_defensor(
        &self,
        texto: &str,
        memoria: &MemoriaAprendizaje,
        priors: &IndicePriorsExcel,
        defensor: Option<&str>,
    ) -> PrediccionLocalResumen {
        let base = MemoriaAprendizaje::default();
        self.predecir_con_base_para_defensor(texto, &base, memoria, priors, defensor)
    }

    pub fn predecir_con_base_para_defensor(
        &self,
        texto: &str,
        base: &MemoriaAprendizaje,
        local: &MemoriaAprendizaje,
        priors: &IndicePriorsExcel,
        defensor: Option<&str>,
    ) -> PrediccionLocalResumen {
        let feats = extraer_features_texto(texto);
        let knn = predecir_knn_bm25_para_defensor(texto, &self.corpus_knn, 5, defensor);

        let realizadas_clases_vistas = self.conteo_realizada.iter().filter(|&&c| c > 0).count();
        let motivos_clases_vistas = self.conteo_motivo.iter().filter(|&&c| c > 0).count();

        let (realizada, realizada_confianza, knn_realizada_acuerdo) =
            if self.muestras_entrenamiento >= 8 {
                let p_si = self.clf_realizada.predecir_prob(&feats);
                let (lbl_lr, conf_lr) = if p_si >= 0.5 {
                    ("SI".to_string(), p_si)
                } else {
                    ("NO".to_string(), 1.0 - p_si)
                };
                if let Some((lbl_knn, conf_knn)) = &knn.realizada {
                    if *lbl_knn == lbl_lr {
                        (
                            Some(lbl_lr),
                            (0.7 * conf_lr + 0.3 * conf_knn).min(0.99),
                            *conf_knn >= 0.78,
                        )
                    } else if *conf_knn >= 0.85 && conf_lr < 0.70 {
                        (Some(lbl_knn.clone()), *conf_knn * 0.85, false)
                    } else {
                        (Some(lbl_lr), conf_lr, false)
                    }
                } else {
                    (Some(lbl_lr), conf_lr, false)
                }
            } else if let Some((lbl_knn, conf_knn)) = &knn.realizada {
                (Some(lbl_knn.clone()), *conf_knn * 0.75, false)
            } else {
                (None, 0.0, false)
            };

        let realizada_soporte_clase = match realizada.as_deref() {
            Some("SI") => self.conteo_realizada[0],
            Some("NO") => self.conteo_realizada[1],
            _ => 0,
        };

        let (motivo, motivo_confianza, knn_motivo_acuerdo) = if self.clf_motivo.muestras >= 6 {
            let probs = self.clf_motivo.predecir_probs(&feats);
            let mut best_idx = 0usize;
            let mut best_p = probs[0];
            for (i, &p) in probs.iter().enumerate().skip(1) {
                if p > best_p {
                    best_p = p;
                    best_idx = i;
                }
            }
            let lbl_lr = MOTIVOS_LABELS[best_idx].to_string();
            if let Some((lbl_knn, conf_knn)) = &knn.motivo {
                if normalizar_texto_sin_tildes(lbl_knn) == normalizar_texto_sin_tildes(&lbl_lr) {
                    (
                        Some(lbl_lr),
                        (0.7 * best_p + 0.3 * conf_knn).min(0.99),
                        *conf_knn >= 0.78,
                    )
                } else {
                    (Some(lbl_lr), best_p, false)
                }
            } else {
                (Some(lbl_lr), best_p, false)
            }
        } else if let Some((lbl_knn, conf_knn)) = &knn.motivo {
            (Some(lbl_knn.clone()), *conf_knn * 0.75, false)
        } else {
            (None, 0.0, false)
        };

        let motivo_soporte_clase = motivo
            .as_deref()
            .and_then(mapear_motivo_a_indice)
            .map(|i| self.conteo_motivo[i])
            .unwrap_or(0);

        let juzgado_sugerido = resolver_alias_validado_con_base_para_defensor(
            base, local, "juzgado", texto, 0.55, defensor,
        )
        .or_else(|| {
            if texto_contiene_indicio_juzgado(texto) {
                knn.juzgado.filter(|(_, c)| *c >= 0.70).map(|(j, _)| j)
            } else {
                None
            }
        });
        let tipo_sugerido =
            resolver_alias_validado_con_base_para_defensor(base, local, "tipo", texto, 0.55, defensor)
                .or_else(|| knn.tipo.filter(|(_, c)| *c >= 0.70).map(|(t, _)| t));

        let mut radicado_sugerido = None;
        for num in extraer_numeros_radicado(texto) {
            if let Some(p) = priors.procesos_por_numero.get(&num) {
                radicado_sugerido = Some(p.radicado_completo.clone());
                break;
            }
        }

        let def_clave = defensor.map(normalizar_clave_defensor).unwrap_or_default();
        let ph_local = if def_clave.is_empty() {
            Some(&local.page_hinkley_campos)
        } else {
            local.page_hinkley_por_defensor.get(&def_clave)
        };
        let ph_base = if def_clave.is_empty() {
            Some(&base.page_hinkley_campos)
        } else {
            base.page_hinkley_por_defensor.get(&def_clave)
        };
        let drift_realizada = ph_local
            .and_then(|m| m.get("realizada"))
            .or_else(|| ph_base.and_then(|m| m.get("realizada")))
            .is_some_and(|p| p.drift_detectado);
        let drift_motivo = ph_local
            .and_then(|m| m.get("motivo"))
            .or_else(|| ph_base.and_then(|m| m.get("motivo")))
            .is_some_and(|p| p.drift_detectado);

        PrediccionLocalResumen {
            realizada,
            realizada_confianza,
            motivo,
            motivo_confianza,
            juzgado_sugerido,
            tipo_sugerido,
            radicado_sugerido,
            muestras_entrenamiento: self.muestras_entrenamiento,
            realizadas_clases_vistas,
            realizada_soporte_clase,
            motivos_clases_vistas,
            motivo_soporte_clase,
            knn_realizada_acuerdo,
            knn_motivo_acuerdo,
            drift_realizada,
            drift_motivo,
            ..Default::default()
        }
    }
}

fn clave_dedup_alias(a: &AliasEstadistico) -> (String, String, String, String) {
    let alc = if es_alcance_general(&a.defensor_alcance) {
        "*".to_string()
    } else {
        normalizar_clave_defensor(&a.defensor_alcance)
    };
    (
        a.campo.clone(),
        canonizar_entrada_alias(&a.campo, &a.entrada_norm),
        normalizar_clave_entidad(&a.canonico),
        alc,
    )
}

fn combinar_alias_local_sobre_base<'a>(
    base: &'a MemoriaAprendizaje,
    local: &'a MemoriaAprendizaje,
) -> Vec<&'a AliasEstadistico> {
    let mut vistos: BTreeSet<(String, String, String, String)> = BTreeSet::new();
    let mut out = Vec::with_capacity(local.tabla_alias.len() + base.tabla_alias.len());
    for a in &local.tabla_alias {
        if alias_bloqueado_para_inferencia(local, a) {
            continue;
        }
        vistos.insert(clave_dedup_alias(a));
        out.push(a);
    }
    for a in &base.tabla_alias {
        if alias_bloqueado_para_inferencia(local, a) {
            continue;
        }
        if vistos.insert(clave_dedup_alias(a)) {
            out.push(a);
        }
    }
    out
}

pub fn resolver_alias_exacto_validado_con_base_para_defensor(
    base: &MemoriaAprendizaje,
    local: &MemoriaAprendizaje,
    campo: &str,
    entrada: &str,
    umbral_q10: f64,
    defensor: Option<&str>,
) -> Option<String> {
    let clave = canonizar_entrada_alias(campo, entrada);
    let clave_segs = clave_estructural_alias(&clave);
    if clave.is_empty() || clave_segs.is_empty() {
        return None;
    }
    let def_clave = defensor.map(normalizar_clave_defensor).unwrap_or_default();
    let mut mejor_def: Option<(String, f64)> = None;
    let mut mejor_gen: Option<(String, f64)> = None;
    for a in combinar_alias_local_sobre_base(base, local) {
        if a.campo != campo {
            continue;
        }
        let a_norm = canonizar_entrada_alias(campo, &a.entrada_norm);
        if a_norm != clave && clave_estructural_alias(&a_norm) != clave_segs {
            continue;
        }
        let lb = limite_inferior_bayesiano(a.alpha, a.beta);
        if lb < umbral_q10 {
            continue;
        }
        if es_alcance_general(&a.defensor_alcance) {
            if mejor_gen.as_ref().is_none_or(|(_, s)| lb > *s) {
                mejor_gen = Some((a.canonico.clone(), lb));
            }
        } else if coincide_alcance_defensor(&a.defensor_alcance, &def_clave) {
            if mejor_def.as_ref().is_none_or(|(_, s)| lb > *s) {
                mejor_def = Some((a.canonico.clone(), lb));
            }
        }
    }
    mejor_def.or(mejor_gen).map(|(c, _)| c)
}

pub fn resolver_alias_exacto_validado_para_defensor(
    memoria: &MemoriaAprendizaje,
    campo: &str,
    entrada: &str,
    umbral_q10: f64,
    defensor: Option<&str>,
) -> Option<String> {
    let base = MemoriaAprendizaje::default();
    resolver_alias_exacto_validado_con_base_para_defensor(
        &base, memoria, campo, entrada, umbral_q10, defensor,
    )
}

pub fn resolver_alias_exacto_validado(
    memoria: &MemoriaAprendizaje,
    campo: &str,
    entrada: &str,
    umbral_q10: f64,
) -> Option<String> {
    resolver_alias_exacto_validado_para_defensor(memoria, campo, entrada, umbral_q10, None)
}

fn contiene_secuencia_tokens_segura(
    campo: &str,
    texto_tokens: &[String],
    patron_tokens: &[String],
) -> bool {
    if patron_tokens.is_empty() || patron_tokens.len() > texto_tokens.len() {
        return false;
    }
    let patron_calificado = campo == "juzgado"
        && patron_tokens
            .last()
            .is_some_and(|t| es_calificador_terminal_juzgado(t));
    for (idx, w) in texto_tokens.windows(patron_tokens.len()).enumerate() {
        if w != patron_tokens {
            continue;
        }
        if campo == "juzgado" && !patron_calificado {
            if let Some(nxt) = texto_tokens.get(idx + patron_tokens.len()) {
                if es_calificador_juzgado(nxt) {
                    continue;
                }
            }
        }
        return true;
    }
    false
}

pub fn resolver_alias_validado_con_base_para_defensor(
    base: &MemoriaAprendizaje,
    local: &MemoriaAprendizaje,
    campo: &str,
    entrada: &str,
    umbral_q10: f64,
    defensor: Option<&str>,
) -> Option<String> {
    let clave = canonizar_entrada_alias(campo, entrada);
    if clave.is_empty() {
        return None;
    }
    let def_clave = defensor.map(normalizar_clave_defensor).unwrap_or_default();
    let canon_tok = |t: &str| -> String {
        if campo == "juzgado" {
            canonizar_entrada_alias(campo, t)
        } else {
            t.to_string()
        }
    };
    let clave_tokens: Vec<String> = clave.split_whitespace().map(canon_tok).collect();
    let mut mejor_def: Option<(String, (u8, usize, u32))> = None;
    let mut mejor_gen: Option<(String, (u8, usize, u32))> = None;
    for a in combinar_alias_local_sobre_base(base, local) {
        if a.campo != campo {
            continue;
        }
        let es_gen = es_alcance_general(&a.defensor_alcance);
        let es_def = !es_gen && coincide_alcance_defensor(&a.defensor_alcance, &def_clave);
        if !es_def && !es_gen {
            continue;
        }
        let lb = limite_inferior_bayesiano(a.alpha, a.beta);
        if lb < umbral_q10 {
            continue;
        }
        let patron_norm = canonizar_entrada_alias(campo, &a.entrada_norm);
        let patron_tokens: Vec<String> = patron_norm.split_whitespace().map(canon_tok).collect();
        let es_exacto = patron_norm == clave;
        if es_exacto || contiene_secuencia_tokens_segura(campo, &clave_tokens, &patron_tokens) {
            let clave_orden = (
                if es_exacto { 1u8 } else { 0u8 },
                patron_tokens.len(),
                (lb * 10_000.0).round() as u32,
            );
            let destino = if es_def { &mut mejor_def } else { &mut mejor_gen };
            if destino.as_ref().is_none_or(|(_, sc)| clave_orden > *sc) {
                *destino = Some((a.canonico.clone(), clave_orden));
            }
        }
    }
    mejor_def.or(mejor_gen).map(|(c, _)| c)
}

pub fn resolver_alias_validado_para_defensor(
    memoria: &MemoriaAprendizaje,
    campo: &str,
    entrada: &str,
    umbral_q10: f64,
    defensor: Option<&str>,
) -> Option<String> {
    let base = MemoriaAprendizaje::default();
    resolver_alias_validado_con_base_para_defensor(
        &base, memoria, campo, entrada, umbral_q10, defensor,
    )
}

pub fn resolver_alias_validado(
    memoria: &MemoriaAprendizaje,
    campo: &str,
    entrada: &str,
    umbral_q10: f64,
) -> Option<String> {
    resolver_alias_validado_para_defensor(memoria, campo, entrada, umbral_q10, None)
}

// ---------------------------------------------------------------------------
// Calibrador Convexo Online de Confianza y Detector Aprendible de Suficiencia
// ---------------------------------------------------------------------------

const N_FEATS_CONFIANZA: usize = 10;
const N_FEATS_SUFICIENCIA: usize = 8;

const PRIOR_PESOS_CONFIANZA: [f64; N_FEATS_CONFIANZA] = [
    1.15,  // 0: confianza_llm - 0.5
    -1.45, // 1: campo marcado en campos_dudosos
    -0.25, // 2: campo vacío
    -0.95, // 3: desacuerdo fuerte con motor local
    -1.60, // 4: tasa EWMA reciente de error del campo en este ámbito
    -1.35, // 5: anomalía de vacío respecto al perfil histórico del defensor
    -2.50, // 6: radicado vacío / riesgo soporte radicado
    -1.25, // 7: motivo vacío cuando se_realizo == NO
    -1.40, // 8: fecha futura en observaciones contra política del defensor
    -0.65, // 9: nota fuente demasiado corta (< 28 chars)
];
const PRIOR_SESGO_CONFIANZA: f64 = 2.45;

const PRIOR_PESOS_SUFICIENCIA: [f64; N_FEATS_SUFICIENCIA] = [
    -2.40, // 0: posible_falta_info del LLM
    -2.20, // 1: déficit ponderado contra perfil empírico del defensor
    -1.85, // 2: radicado vacío
    -1.65, // 3: se_realizo vacío / indeterminado
    -1.05, // 4: motivo vacío cuando se_realizo == NO
    -1.85, // 5: marcadores textuales de borrador ("pendiente", "verificar", "sin datos", "???")
    -1.20, // 6: texto demasiado corto (< 28 chars)
    -4.00, // 7: campo configurado en "exigir" por el usuario ausente
];
const PRIOR_SESGO_SUFICIENCIA: f64 = 2.25;

#[derive(Debug, Clone, Default)]
pub struct VerificacionExtraccion {
    pub hubo_autoverificacion: bool,
    pub autoverificacion_cambio: bool,
    pub tipo_en_catalogo: bool,
    pub juzgado_en_catalogo_o_alias: bool,
    pub juzgado_tiene_sigla_ambigua_sin_resolver: bool,
    pub texto_indicio_tipo: bool,
    pub texto_indicio_juzgado_especifico: bool,
    pub texto_indicio_fecha: bool,
    pub texto_indicio_hora: bool,
}

#[derive(Debug, Clone, Default)]
pub struct EvaluacionConfianzaYSuficiencia {
    pub confianza_global: f64,
    pub confianza_por_campo: BTreeMap<String, f64>,
    pub campos_baja_confianza: Vec<String>,
    pub prob_subible: f64,
    pub banda_triaje: String,
    pub razones_incertidumbre: Vec<String>,
    pub verificado_100: bool,
    pub banda_confianza: String,
}

#[inline]
fn sigmoide_calibrador(z: f64) -> f64 {
    if !z.is_finite() {
        return 0.5;
    }
    1.0 / (1.0 + (-z.clamp(-20.0, 20.0)).exp())
}

fn valor_campo_audiencia<'a>(a: &'a AudienciaInput, campo: &str) -> &'a str {
    match campo {
        "radicado" => &a.radicado,
        "tipo" => &a.tipo,
        "fecha" => &a.fecha,
        "hora" => &a.hora,
        "juzgado" => &a.juzgado,
        "realizada" => &a.realizada,
        "motivo" => &a.motivo,
        "observaciones" => &a.observaciones,
        _ => "",
    }
}

fn texto_tiene_marcador_borrador(texto: &str) -> bool {
    let norm = normalizar_texto_sin_tildes(texto);
    norm.contains("por confirmar")
        || norm.contains("sin datos")
        || norm.contains("faltan datos")
        || norm.contains("falta informacion")
        || norm.contains("no definido")
        || norm.contains("xxx")
        || texto.contains("???")
        || norm.split_whitespace().any(|w| matches!(w, "pendiente" | "verificar" | "completar" | "por_confirmar"))
}

fn extraer_tokens_numericos_radicado_min4(texto: &str) -> Vec<String> {
    let mut numeros = Vec::new();
    let spans = crate::models::extraer_cuis_compuestos_con_spans(texto);
    let mut enmascarado = texto.to_string();
    for (s, e, cui) in spans.into_iter().rev() {
        if !numeros.contains(&cui) {
            numeros.push(cui);
        }
        if s < e && e <= enmascarado.len() && enmascarado.is_char_boundary(s) && enmascarado.is_char_boundary(e) {
            enmascarado.replace_range(s..e, &" ".repeat(e - s));
        }
    }
    for n in extraer_numeros_radicado(&enmascarado) {
        if !numeros.contains(&n) {
            numeros.push(n);
        }
    }
    let mut actual = String::new();
    let chars: Vec<char> = enmascarado.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if ch.is_ascii_digit() {
            actual.push(ch);
            i += 1;
        } else if matches!(ch, '-' | '.' | '/') && !actual.is_empty() {
            let mut j = i + 1;
            while j < chars.len() && matches!(chars[j], ' ' | '\t') {
                j += 1;
            }
            if j < chars.len() && chars[j].is_ascii_digit() {
                i = j;
                continue;
            }
            if actual.len() >= 4 && !numeros.contains(&actual) {
                numeros.push(actual.clone());
            }
            actual.clear();
            i += 1;
        } else if matches!(ch, ' ' | '\t') && !actual.is_empty() {
            let mut j = i + 1;
            while j < chars.len() && matches!(chars[j], ' ' | '\t') {
                j += 1;
            }
            if j < chars.len() && matches!(chars[j], '-' | '.' | '/') {
                let mut k = j + 1;
                while k < chars.len() && matches!(chars[k], ' ' | '\t') {
                    k += 1;
                }
                if k < chars.len() && chars[k].is_ascii_digit() {
                    i = k;
                    continue;
                }
            }
            if actual.len() >= 4 && !numeros.contains(&actual) {
                numeros.push(actual.clone());
            }
            actual.clear();
            i += 1;
        } else {
            if actual.len() >= 4 && !numeros.contains(&actual) {
                numeros.push(actual.clone());
            }
            actual.clear();
            i += 1;
        }
    }
    if actual.len() >= 4 && !numeros.contains(&actual) {
        numeros.push(actual);
    }
    numeros
}

/// Elimina encabezados de reenvío de WhatsApp (`[HH:MM AM/PM, MM/DD/YYYY] Remitente:`),
/// incluso cuando aparecen concatenados en mitad de línea (ej. `"Caso: [10:05 PM, 11/30/2026] Remitente: ..."`),
/// para que la fecha/hora del chat no se confunda con datos propios de la audiencia.
pub(crate) fn limpiar_prefijo_whatsapp(texto: &str) -> String {
    static RE_WA_PREF: OnceLock<Regex> = OnceLock::new();
    let re = RE_WA_PREF.get_or_init(|| {
        Regex::new(
            r"(?i)\[\s*\d{1,2}:\d{2}\s*(?:AM|PM|a\.?\s*m\.?|p\.?\s*m\.?)?\s*,\s*\d{1,2}/\d{1,2}/\d{2,4}\s*\][^:\n]{1,60}:\s*",
        )
        .expect("re_wa_pref")
    });
    re.replace_all(texto, " ").into_owned()
}

pub(crate) fn texto_contiene_indicio_fecha(texto: &str) -> bool {
    let limpio = limpiar_prefijo_whatsapp(texto);
    let norm = quitar_tildes(&limpio.to_lowercase());
    static RE_FECHA_NUM: OnceLock<Regex> = OnceLock::new();
    static RE_FECHA_TXT: OnceLock<Regex> = OnceLock::new();
    let re_num = RE_FECHA_NUM.get_or_init(|| {
        Regex::new(r"\b(?:\d{1,2}\s*[-/]\s*\d{1,2}\s*[-/]\s*\d{2,4}|\d{4}\s*[-/]\s*\d{1,2}\s*[-/]\s*\d{1,2})\b")
            .expect("re_fecha_num")
    });
    let re_txt = RE_FECHA_TXT.get_or_init(|| {
        Regex::new(
            r"\b(?:\d{1,2}\s+(?:de\s+)?(?:enero|febrero|marzo|abril|mayo|junio|julio|agosto|septiembre|setiembre|octubre|noviembre|diciembre)|(?:enero|febrero|marzo|abril|mayo|junio|julio|agosto|septiembre|setiembre|octubre|noviembre|diciembre)\s+\d{1,2})\b",
        )
        .expect("re_fecha_txt")
    });
    re_num.is_match(&norm) || re_txt.is_match(&norm)
}

pub(crate) fn texto_contiene_indicio_hora(texto: &str) -> bool {
    let limpio = limpiar_prefijo_whatsapp(texto);
    let norm = quitar_tildes(&limpio.to_lowercase());
    static RE_HORA_REL: OnceLock<Regex> = OnceLock::new();
    static RE_HORA_AMPM: OnceLock<Regex> = OnceLock::new();
    let re_rel = RE_HORA_REL.get_or_init(|| {
        Regex::new(r"\b(?:[01]?\d|2[0-3]):[0-5]\d\b").expect("re_hora_rel")
    });
    let re_ampm = RE_HORA_AMPM.get_or_init(|| {
        Regex::new(r"\b(?:1?\d)\s*(?:a\.?\s*m\.?|p\.?\s*m\.?|am|pm)\b").expect("re_hora_ampm")
    });
    re_rel.is_match(&norm) || re_ampm.is_match(&norm)
}

pub(crate) fn texto_contiene_indicio_tipo_especifico_base(texto: &str) -> bool {
    let norm = normalizar_texto_sin_tildes(texto);
    [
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
        "lectura de sentencia",
        "lectura de decision",
        "preacuerdo",
        "conexidad",
        "allanamiento",
        "legalizacion",
        "sentencia",
    ]
    .iter()
    .any(|p| norm.contains(p))
}

fn limpiar_fechas_horas_para_radicado(texto: &str) -> String {
    let limpio_wa = limpiar_prefijo_whatsapp(texto);
    static RE_FECHAS: OnceLock<Regex> = OnceLock::new();
    static RE_HORAS: OnceLock<Regex> = OnceLock::new();
    let re_f = RE_FECHAS.get_or_init(|| {
        Regex::new(r"\b(?:\d{1,2}\s*[-/]\s*\d{1,2}\s*[-/]\s*\d{2,4}|\d{4}\s*[-/]\s*\d{1,2}\s*[-/]\s*\d{1,2})\b")
            .expect("re_fechas_rad")
    });
    let re_h = RE_HORAS.get_or_init(|| {
        Regex::new(r"\b(?:[01]?\d|2[0-3]):[0-5]\d(?::[0-5]\d)?\s*(?:a\.?\s*m\.?|p\.?\s*m\.?|am|pm)?\b")
            .expect("re_horas_rad")
    });
    let sin_fechas = re_f.replace_all(&limpio_wa, " ");
    re_h.replace_all(&sin_fechas, " ").into_owned()
}

#[derive(Debug, Clone, Copy, Default)]
struct SoporteRadicado {
    rad_vacio: bool,
    rad_solo_nombre: bool,
    rad_tiene_cui_completo: bool,
    rad_tiene_num_verificado: bool,
    rad_num_no_en_texto: bool,
    texto_tiene_cui: bool,
    texto_tiene_num_rad: bool,
    rad_omitio_digitos_texto: bool,
    nombre_en_texto: bool,
}

fn analizar_soporte_radicado(radicado: &str, texto: &str) -> SoporteRadicado {
    let texto_limpio = limpiar_fechas_horas_para_radicado(texto);
    let nums_txt_reales = extraer_numeros_radicado(&texto_limpio);
    let nums_txt_min4 = extraer_tokens_numericos_radicado_min4(&texto_limpio);
    let texto_tiene_cui = nums_txt_reales.iter().any(|n| (18..=23).contains(&n.len()));
    let texto_tiene_num_rad = !nums_txt_reales.is_empty();

    let rad_trim = radicado.trim();
    if rad_trim.is_empty() {
        return SoporteRadicado {
            rad_vacio: true,
            texto_tiene_cui,
            texto_tiene_num_rad,
            ..Default::default()
        };
    }

    let norm_txt = normalizar_texto_sin_tildes(&texto_limpio);
    let norm_rad = normalizar_texto_sin_tildes(rad_trim);
    let palabras_nombre: Vec<&str> = norm_rad
        .split_whitespace()
        .filter(|w| w.len() >= 2 && !w.chars().all(|c| c.is_ascii_digit()))
        .collect();
    let nombre_en_texto =
        !palabras_nombre.is_empty() && palabras_nombre.iter().all(|w| norm_txt.contains(w));

    let digs_rad: String = rad_trim.chars().filter(|c| c.is_ascii_digit()).collect();
    if digs_rad.is_empty() {
        return SoporteRadicado {
            rad_solo_nombre: true,
            texto_tiene_cui,
            texto_tiene_num_rad,
            rad_omitio_digitos_texto: texto_tiene_cui || texto_tiene_num_rad,
            nombre_en_texto,
            ..Default::default()
        };
    }

    let nums_rad = extraer_tokens_numericos_radicado_min4(rad_trim);
    let token_coincide = |nr: &str| -> bool {
        nums_txt_reales
            .iter()
            .any(|nt| equiv_cui(nr, nt) || (nr.len() >= 6 && nt.ends_with(nr)))
            || nums_txt_min4.iter().any(|nt| equiv_cui(nr, nt))
    };
    let rad_tiene_cui_completo = nums_rad
        .iter()
        .any(|nr| (18..=23).contains(&nr.len()) && token_coincide(nr));
    let rad_tiene_num_verificado = nums_rad
        .iter()
        .any(|nr| nr.len() >= 4 && token_coincide(nr));
    let rad_num_no_en_texto = nums_rad.iter().any(|nr| nr.len() >= 4 && !token_coincide(nr));
    let rad_omitio_digitos_texto =
        (texto_tiene_cui && !rad_tiene_cui_completo) || (texto_tiene_num_rad && !rad_tiene_num_verificado);

    SoporteRadicado {
        rad_vacio: false,
        rad_solo_nombre: false,
        rad_tiene_cui_completo,
        rad_tiene_num_verificado,
        rad_num_no_en_texto,
        texto_tiene_cui,
        texto_tiene_num_rad,
        rad_omitio_digitos_texto,
        nombre_en_texto,
    }
}

fn construir_features_confianza_campo(
    base: &MemoriaAprendizaje,
    local: &MemoriaAprendizaje,
    texto: &str,
    salida: &AudienciaInput,
    campo: &str,
    pred_local: Option<&PrediccionLocalResumen>,
    pref_efectiva: &PreferenciasEstilo,
    defensor: Option<&str>,
) -> [f64; N_FEATS_CONFIANZA] {
    construir_features_confianza_campo_con_verif(
        base,
        local,
        texto,
        salida,
        campo,
        pred_local,
        pref_efectiva,
        defensor,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn construir_features_confianza_campo_con_verif(
    base: &MemoriaAprendizaje,
    local: &MemoriaAprendizaje,
    texto: &str,
    salida: &AudienciaInput,
    campo: &str,
    pred_local: Option<&PrediccionLocalResumen>,
    pref_efectiva: &PreferenciasEstilo,
    defensor: Option<&str>,
    verif: Option<&VerificacionExtraccion>,
) -> [f64; N_FEATS_CONFIANZA] {
    let def_clave = defensor.map(normalizar_clave_defensor).unwrap_or_default();
    let val = valor_campo_audiencia(salida, campo).trim();
    let presente = !val.is_empty();

    let confianza_llm = pred_local
        .map(|p| p.confianza_llm)
        .filter(|&c| c > 0.0 && c <= 1.0)
        .unwrap_or(0.65);

    let dudoso_llm = pred_local.is_some_and(|p| {
        p.campos_dudosos
            .iter()
            .any(|d| normalizar_texto_sin_tildes(d) == campo)
    });

    let desacuerdo_local = pred_local.is_some_and(|pl| match campo {
        "realizada" => pl
            .realizada
            .as_deref()
            .is_some_and(|r| pl.realizada_confianza >= 0.78 && !r.eq_ignore_ascii_case(val)),
        "motivo" => {
            salida.realizada.trim().eq_ignore_ascii_case("NO")
                && pl.motivo.as_deref().is_some_and(|m| {
                    pl.motivo_confianza >= 0.78
                        && normalizar_texto_sin_tildes(m) != normalizar_texto_sin_tildes(val)
                })
        }
        "juzgado" => {
            presente
                && pl.juzgado_sugerido.as_deref().is_some_and(|j| {
                    !j.is_empty() && normalizar_texto_sin_tildes(j) != normalizar_texto_sin_tildes(val)
                })
        }
        "radicado" => {
            !val.contains(" - ")
                && pl
                    .radicado_sugerido
                    .as_deref()
                    .is_some_and(|r| r.contains(" - "))
        }
        _ => false,
    });

    let ewma_precision = if !def_clave.is_empty() {
        local
            .metricas_por_defensor
            .get(&def_clave)
            .and_then(|md| md.por_campo.get(campo))
            .filter(|m| m.evaluaciones >= 3)
            .map(|m| m.precision_ewma)
            .or_else(|| {
                local.metricas_por_defensor.get(&def_clave).and_then(|md| {
                    let tot = md.aciertos + md.correcciones;
                    if tot >= 5 {
                        Some((md.aciertos as f64 / tot as f64).clamp(0.50, 0.99))
                    } else {
                        None
                    }
                })
            })
            .or_else(|| {
                local
                    .metricas_campos
                    .get(campo)
                    .filter(|m| m.evaluaciones >= 3)
                    .map(|m| m.precision_ewma)
            })
    } else {
        local
            .metricas_campos
            .get(campo)
            .filter(|m| m.evaluaciones >= 3)
            .map(|m| m.precision_ewma)
    }
    .unwrap_or(0.85);

    let p_reprog = {
        let tot = (pref_efectiva.incluir_reprogramacion_alpha
            + pref_efectiva.incluir_reprogramacion_beta)
            .max(1e-6);
        pref_efectiva.incluir_reprogramacion_alpha / tot
    };
    let riesgo_reprog = if campo == "observaciones"
        && p_reprog < 0.45
        && observacion_contiene_reprogramacion_futura(val)
    {
        1.0
    } else {
        0.0
    };

    // Separación Eje 1 (Suficiencia) vs Eje 2 (Fidelidad de lo llenado):
    // un campo vacío NO penaliza fidelidad si es esperado (`motivo` en SI, `observaciones` benigno)
    // o si el dato (`fecha`, `hora`, `juzgado`, `tipo`) genuinamente no existía en el texto fuente.
    let indicio_omitido = match campo {
        "fecha" => verif.map_or_else(|| texto_contiene_indicio_fecha(texto), |v| v.texto_indicio_fecha),
        "hora" => verif.map_or_else(|| texto_contiene_indicio_hora(texto), |v| v.texto_indicio_hora),
        "juzgado" => verif.map_or_else(
            || texto_contiene_indicio_juzgado_especifico(texto),
            |v| v.texto_indicio_juzgado_especifico,
        ),
        "tipo" => verif.map_or_else(
            || texto_contiene_indicio_tipo_especifico_base(texto),
            |v| v.texto_indicio_tipo,
        ),
        _ => true,
    };
    let es_vacio_benigno = !presente
        && ((campo == "motivo" && salida.realizada.trim().eq_ignore_ascii_case("SI"))
            || (campo == "observaciones" && riesgo_reprog == 0.0)
            || (matches!(campo, "fecha" | "hora" | "juzgado" | "tipo") && !indicio_omitido));

    let perfil_comp = perfil_completitud_efectivo_para_defensor(base, local, defensor);
    let tasa_presencia = perfil_comp
        .get(campo)
        .map(|p| {
            let t = (p.presencia_alpha + p.presencia_beta).max(1e-6);
            p.presencia_alpha / t
        })
        .unwrap_or(0.5);
    let anomalia_vacio = if !presente && !es_vacio_benigno {
        (tasa_presencia - 0.15).max(0.0)
    } else {
        0.0
    };

    let riesgo_radicado = if campo == "radicado" {
        let sup = analizar_soporte_radicado(val, texto);
        if sup.rad_vacio {
            1.0
        } else if sup.rad_num_no_en_texto {
            0.85
        } else if sup.rad_omitio_digitos_texto {
            0.70
        } else if sup.rad_solo_nombre {
            if sup.nombre_en_texto { 0.06 } else { 0.85 }
        } else if !sup.rad_tiene_cui_completo {
            0.10
        } else {
            0.0
        }
    } else {
        0.0
    };
    let riesgo_motivo = if campo == "motivo"
        && ((salida.realizada.trim().eq_ignore_ascii_case("NO") && !presente)
            || (salida.realizada.trim().eq_ignore_ascii_case("SI") && presente))
    {
        1.0
    } else {
        0.0
    };
    let baja_densidad = if texto.trim().chars().count() < 28 { 1.0 } else { 0.0 };

    [
        confianza_llm - 0.5,
        if dudoso_llm { 1.0 } else { 0.0 },
        if !presente && !es_vacio_benigno { 1.0 } else { 0.0 },
        if desacuerdo_local { 1.0 } else { 0.0 },
        (1.0 - ewma_precision).clamp(0.0, 1.0),
        anomalia_vacio,
        riesgo_radicado,
        riesgo_motivo,
        riesgo_reprog,
        baja_densidad,
    ]
}

fn construir_features_suficiencia(
    base: &MemoriaAprendizaje,
    local: &MemoriaAprendizaje,
    texto: &str,
    salida: &AudienciaInput,
    pred_local: Option<&PrediccionLocalResumen>,
    defensor: Option<&str>,
) -> ([f64; N_FEATS_SUFICIENCIA], bool) {
    let posible_falta_llm = pred_local.is_some_and(|p| p.posible_falta_info);
    let perfil_comp = perfil_completitud_efectivo_para_defensor(base, local, defensor);
    let mut suma_deficit = 0.0;
    let mut peso_sum = 0.0;
    let mut exigido_faltante = false;

    for campo in CAMPOS_AUDIENCIA {
        let val = valor_campo_audiencia(salida, campo).trim();
        let presente = !val.is_empty();
        let prof = perfil_comp.get(campo).cloned().unwrap_or_default();
        let tot = (prof.presencia_alpha + prof.presencia_beta).max(1e-6);
        let tasa = (prof.presencia_alpha / tot).clamp(0.0, 1.0);
        let modo = prof.modo_usuario.as_str();
        if modo == "exigir" && !presente {
            exigido_faltante = true;
        }
        let peso_campo = match campo {
            "radicado" | "realizada" | "fecha" => 1.5,
            "motivo" => {
                if salida.realizada.trim().eq_ignore_ascii_case("NO") {
                    1.3
                } else {
                    0.0
                }
            }
            "juzgado" | "tipo" => 1.0,
            _ => 0.4,
        };
        if peso_campo > 0.0 && modo != "opcional" {
            let def_f = if modo == "exigir" {
                if presente { 0.0 } else { 1.0 }
            } else if !presente {
                (tasa - 0.15).max(0.0)
            } else {
                0.0
            };
            suma_deficit += def_f * peso_campo;
            peso_sum += peso_campo;
        }
    }
    let deficit_norm = if peso_sum > 0.0 {
        (suma_deficit / peso_sum).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let radicado_vacio = if salida.radicado.trim().is_empty() { 1.0 } else { 0.0 };
    let realizada_vacia = if !matches!(
        salida.realizada.trim().to_uppercase().as_str(),
        "SI" | "NO"
    ) {
        1.0
    } else {
        0.0
    };
    let motivo_faltante = if salida.realizada.trim().eq_ignore_ascii_case("NO")
        && salida.motivo.trim().is_empty()
    {
        1.0
    } else {
        0.0
    };
    let borrador = if texto_tiene_marcador_borrador(texto) { 1.0 } else { 0.0 };
    let corto = if texto.trim().chars().count() < 28 { 1.0 } else { 0.0 };
    let modo_exigir_incumplido = if exigido_faltante { 1.0 } else { 0.0 };

    (
        [
            if posible_falta_llm { 1.0 } else { 0.0 },
            deficit_norm,
            radicado_vacio,
            realizada_vacia,
            motivo_faltante,
            borrador,
            corto,
            modo_exigir_incumplido,
        ],
        exigido_faltante,
    )
}

fn combinar_pesos_calibrador<const N: usize>(
    priors: &[f64; N],
    sesgo_prior: f64,
    global: &CalibradorOnline,
    def: Option<&CalibradorOnline>,
    es_confianza: bool,
) -> ([f64; N], f64) {
    let mut w = *priors;
    let mut sesgo = sesgo_prior;
    let divisor_muestra = if es_confianza {
        CAMPOS_AUDIENCIA.len().max(1) as f64
    } else {
        1.0
    };

    let mut lam_d = 0.0_f64;
    if let Some(d) = def {
        let (w_def, s_def, n_def) = if es_confianza {
            (&d.pesos_confianza, d.sesgo_confianza, d.muestras_confianza)
        } else {
            (&d.pesos_suficiencia, d.sesgo_suficiencia, d.muestras_suficiencia)
        };
        if n_def > 0 && w_def.len() == N {
            let n_def_aud = n_def as f64 / divisor_muestra;
            lam_d = n_def_aud / (n_def_aud + 6.0);
            for i in 0..N {
                if w_def[i].is_finite() {
                    w[i] += lam_d * w_def[i];
                }
            }
            if s_def.is_finite() {
                sesgo += lam_d * s_def;
            }
        }
    }

    let (w_glob, s_glob, n_glob) = if es_confianza {
        (&global.pesos_confianza, global.sesgo_confianza, global.muestras_confianza)
    } else {
        (&global.pesos_suficiencia, global.sesgo_suficiencia, global.muestras_suficiencia)
    };
    if n_glob > 0 && w_glob.len() == N {
        let n_glob_aud = n_glob as f64 / divisor_muestra;
        let lam_g = (n_glob_aud / (n_glob_aud + 10.0)) * (1.0 - lam_d);
        for i in 0..N {
            if w_glob[i].is_finite() {
                w[i] += lam_g * w_glob[i];
            }
        }
        if s_glob.is_finite() {
            sesgo += lam_g * s_glob;
        }
    }

    (w, sesgo)
}

#[allow(clippy::too_many_arguments)]
pub fn evaluar_confianza_y_suficiencia(
    base: &MemoriaAprendizaje,
    local: &MemoriaAprendizaje,
    texto: &str,
    salida_final: &AudienciaInput,
    pred_local: Option<&PrediccionLocalResumen>,
    pref_efectiva: &PreferenciasEstilo,
    defensor: Option<&str>,
) -> EvaluacionConfianzaYSuficiencia {
    evaluar_confianza_y_suficiencia_con_verif(
        base,
        local,
        texto,
        salida_final,
        pred_local,
        pref_efectiva,
        defensor,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn evaluar_confianza_y_suficiencia_con_verif(
    base: &MemoriaAprendizaje,
    local: &MemoriaAprendizaje,
    texto: &str,
    salida_final: &AudienciaInput,
    pred_local: Option<&PrediccionLocalResumen>,
    pref_efectiva: &PreferenciasEstilo,
    defensor: Option<&str>,
    verif: Option<&VerificacionExtraccion>,
) -> EvaluacionConfianzaYSuficiencia {
    let def_clave = defensor.map(normalizar_clave_defensor).unwrap_or_default();
    let cal_def = if def_clave.is_empty() {
        None
    } else {
        local.calibradores_por_defensor.get(&def_clave)
    };
    let (w_conf, b_conf) = combinar_pesos_calibrador(
        &PRIOR_PESOS_CONFIANZA,
        PRIOR_SESGO_CONFIANZA,
        &local.calibrador_confianza,
        cal_def,
        true,
    );
    let (w_suf, b_suf) = combinar_pesos_calibrador(
        &PRIOR_PESOS_SUFICIENCIA,
        PRIOR_SESGO_SUFICIENCIA,
        &local.calibrador_confianza,
        cal_def,
        false,
    );

    let mut confianza_por_campo = BTreeMap::new();
    let mut campos_baja_confianza = Vec::new();
    let mut razones = Vec::new();
    let mut push_razon = |msg: &str| {
        if !msg.is_empty() && !razones.iter().any(|r| r == msg) {
            razones.push(msg.to_string());
        }
    };
    let mut suma_pond = 0.0;
    let mut suma_pesos = 0.0;
    let mut min_critico = 1.0_f64;
    let mut riesgo_reprog_obs = 0.0_f64;

    for campo in CAMPOS_AUDIENCIA {
        let feats = construir_features_confianza_campo_con_verif(
            base,
            local,
            texto,
            salida_final,
            campo,
            pred_local,
            pref_efectiva,
            defensor,
            verif,
        );
        if campo == "observaciones" {
            riesgo_reprog_obs = feats[8];
        }
        let mut z = b_conf;
        for i in 0..N_FEATS_CONFIANZA {
            z += w_conf[i] * feats[i];
        }
        let p = sigmoide_calibrador(z).clamp(0.05, 0.999);
        confianza_por_campo.insert(campo.to_string(), p);
        if p < 0.72 {
            campos_baja_confianza.push(campo.to_string());
        }
        let val_c = valor_campo_audiencia(salida_final, campo).trim();
        let peso = match campo {
            "radicado" | "realizada" => 1.5,
            "fecha" => if val_c.is_empty() { 0.4 } else { 1.5 },
            "motivo" => {
                if salida_final.realizada.trim().eq_ignore_ascii_case("NO") {
                    1.4
                } else {
                    0.4
                }
            }
            "juzgado" | "tipo" => if val_c.is_empty() { 0.4 } else { 1.2 },
            _ => 0.8,
        };
        suma_pond += p * peso;
        suma_pesos += peso;
        if matches!(campo, "radicado" | "realizada")
            || (matches!(campo, "fecha" | "juzgado") && !val_c.is_empty())
            || (campo == "motivo" && salida_final.realizada.trim().eq_ignore_ascii_case("NO"))
        {
            min_critico = min_critico.min(p);
        }
    }

    let media_pond = if suma_pesos > 0.0 {
        suma_pond / suma_pesos
    } else {
        0.5
    };
    let confianza_cruda = (0.65 * media_pond + 0.35 * min_critico).clamp(0.05, 0.999);

    // Postura inicialmente escéptica (Cold-Start Skepticism) con rampa suave a 1.0
    // al demostrar precisión sostenida (>= 15.0 evidencia efectiva y >= 90% acierto).
    let n_campos_aud = CAMPOS_AUDIENCIA.len().max(1) as f64;
    let (ev_efectiva, tot_ev, acc_ratio) = if !def_clave.is_empty() {
        let (ac_d, tot_d) = local
            .metricas_por_defensor
            .get(&def_clave)
            .map(|m| (m.aciertos as f64, (m.aciertos + m.correcciones) as f64))
            .unwrap_or((0.0, 0.0));
        let cal_n_aud = cal_def
            .map(|c| c.muestras_confianza as f64 / n_campos_aud)
            .unwrap_or(0.0);
        let acc_ratio = if tot_d > 0.0 {
            (ac_d / tot_d).clamp(0.25, 1.0)
        } else {
            0.5
        };
        let hist_calidad = if tot_d > 0.0 { tot_d * acc_ratio } else { 0.0 };
        let ev = hist_calidad.max(cal_n_aud * acc_ratio * 0.65);
        (ev, tot_d.max(cal_n_aud * 0.65), acc_ratio)
    } else {
        let ac_g = local.aciertos as f64;
        let tot_g = (local.aciertos + local.correcciones.len() as u32) as f64;
        let cal_n_aud = local.calibrador_confianza.muestras_confianza as f64 / n_campos_aud;
        let acc_ratio = if tot_g > 0.0 {
            (ac_g / tot_g).clamp(0.25, 1.0)
        } else {
            0.5
        };
        let hist_calidad = if tot_g > 0.0 { tot_g * acc_ratio } else { 0.0 };
        let ev = hist_calidad.max(cal_n_aud * acc_ratio * 0.65);
        (ev, tot_g.max(cal_n_aud * 0.65), acc_ratio)
    };
    let base_esc = ((ev_efectiva + 4.0) / (ev_efectiva + 12.0)).clamp(0.30, 1.0);
    let factor_esceptico = if ev_efectiva >= 5.0 && tot_ev >= 8.0 && acc_ratio >= 0.85 {
        let progreso = ((ev_efectiva - 8.0) / 7.0).clamp(0.0, 1.0);
        let calidad = ((acc_ratio - 0.80) / 0.10).clamp(0.0, 1.0);
        (base_esc + (1.0 - base_esc) * progreso * calidad).clamp(0.30, 1.0)
    } else {
        base_esc
    };

    let ph_map = if def_clave.is_empty() {
        Some(&local.page_hinkley_campos)
    } else {
        local.page_hinkley_por_defensor.get(&def_clave)
    };
    let drift_critico = pred_local.is_some_and(|p| p.drift_realizada || p.drift_motivo)
        || ph_map.is_some_and(|m| {
            ["radicado", "juzgado", "realizada", "motivo"]
                .iter()
                .any(|c| m.get(*c).is_some_and(|ph| ph.drift_detectado))
        });
    let mut confianza_calibrada = if confianza_cruda >= 0.52 {
        0.52 + (confianza_cruda - 0.52) * factor_esceptico
    } else {
        confianza_cruda
    };
    if drift_critico {
        confianza_calibrada *= 0.88;
        push_razon("Deriva reciente detectada; confianza moderada.");
    }

    let (feats_suf, exigido_faltante) =
        construir_features_suficiencia(base, local, texto, salida_final, pred_local, defensor);
    let mut z_suf = b_suf;
    for i in 0..N_FEATS_SUFICIENCIA {
        z_suf += w_suf[i] * feats_suf[i];
    }
    let prob_subible = if exigido_faltante {
        sigmoide_calibrador(z_suf).min(0.25)
    } else {
        sigmoide_calibrador(z_suf).clamp(0.02, 0.99)
    };
    let posible_falta_llm = pred_local.is_some_and(|p| p.posible_falta_info);
    let banda_triaje = if prob_subible < 0.35 || (posible_falta_llm && prob_subible < 0.50) {
        "falta_info_segura".to_string()
    } else if prob_subible < 0.65 {
        "posible_falta_info".to_string()
    } else {
        "listo_revisar".to_string()
    };

    // Validación estructural exacta de campos llenos y detección de omisiones desde texto (Eje 2)
    let sup_rad = analizar_soporte_radicado(&salida_final.radicado, texto);
    let texto_indicio_tipo = verif.map_or_else(
        || texto_contiene_indicio_tipo_especifico_base(texto),
        |v| v.texto_indicio_tipo,
    );
    let texto_indicio_juzgado_especifico = verif.map_or_else(
        || texto_contiene_indicio_juzgado_especifico(texto),
        |v| v.texto_indicio_juzgado_especifico,
    );
    let texto_indicio_fecha = verif.map_or_else(
        || texto_contiene_indicio_fecha(texto),
        |v| v.texto_indicio_fecha,
    );
    let texto_indicio_hora = verif.map_or_else(
        || texto_contiene_indicio_hora(texto),
        |v| v.texto_indicio_hora,
    );

    let fecha_vacia = salida_final.fecha.trim().is_empty();
    let fecha_valida = !fecha_vacia
        && parsear_fecha_priors(&salida_final.fecha)
            .is_some_and(|d| (2018..=2050).contains(&d.year()));
    let fecha_invalida = !fecha_vacia && !fecha_valida;
    let fecha_omitida = fecha_vacia && texto_indicio_fecha;

    let hora_vacia = salida_final.hora.trim().is_empty();
    let hora_valida = !hora_vacia
        && NaiveTime::parse_from_str(salida_final.hora.trim(), "%H:%M").is_ok();
    let hora_invalida = !hora_vacia && !hora_valida;
    let hora_omitida = hora_vacia && texto_indicio_hora;

    let tipo_vacio = salida_final.tipo.trim().is_empty();
    let tipo_omitido = tipo_vacio && texto_indicio_tipo;

    let juzgado_vacio = salida_final.juzgado.trim().is_empty();
    let juzgado_omitido = juzgado_vacio && texto_indicio_juzgado_especifico;

    let realizada_norm = salida_final.realizada.trim().to_uppercase();
    let realizada_ok = matches!(realizada_norm.as_str(), "SI" | "NO");
    let motivo_inconsistente_si =
        realizada_norm == "SI" && !salida_final.motivo.trim().is_empty();
    let motivo_ok = if realizada_norm == "NO" {
        mapear_motivo_a_indice(&salida_final.motivo).is_some()
    } else if realizada_norm == "SI" {
        salida_final.motivo.trim().is_empty()
    } else {
        false
    };
    let observaciones_ok = riesgo_reprog_obs == 0.0;

    const CAMPOS_CRITICOS_DUDA: [&str; 5] = ["radicado", "fecha", "realizada", "motivo", "juzgado"];
    let sin_dudas_criticas = pred_local.is_none_or(|p| {
        !p.campos_dudosos.iter().any(|d| {
            let dn = normalizar_texto_sin_tildes(d);
            CAMPOS_CRITICOS_DUDA.contains(&dn.as_str())
        })
    });
    let tiene_dudas_no_criticas = pred_local.is_some_and(|p| {
        p.campos_dudosos.iter().any(|d| {
            let dn = normalizar_texto_sin_tildes(d);
            !CAMPOS_CRITICOS_DUDA.contains(&dn.as_str())
        })
    });
    let desacuerdo_critico = pred_local.is_some_and(|pl| {
        pl.realizada
            .as_deref()
            .is_some_and(|r| pl.realizada_confianza >= 0.78 && !r.eq_ignore_ascii_case(&realizada_norm))
            || (realizada_norm == "NO"
                && pl.motivo.as_deref().is_some_and(|m| {
                    pl.motivo_confianza >= 0.78
                        && normalizar_texto_sin_tildes(m)
                            != normalizar_texto_sin_tildes(&salida_final.motivo)
                }))
    });

    let mut nucleares = vec!["radicado", "realizada"];
    if realizada_norm == "NO" {
        nucleares.push("motivo");
    }
    if !tipo_vacio {
        nucleares.push("tipo");
    }
    if !fecha_vacia {
        nucleares.push("fecha");
    }
    if !hora_vacia {
        nucleares.push("hora");
    }
    if !juzgado_vacio {
        nucleares.push("juzgado");
    }
    let todos_nucleares_85 = nucleares.iter().all(|c| {
        confianza_por_campo
            .get(*c)
            .copied()
            .unwrap_or(0.0)
            >= 0.85
    });

    let es_borrador = texto_tiene_marcador_borrador(texto);
    let longitud_ok = texto.trim().chars().count() >= 28;
    let radicado_verificado_para_100 = !sup_rad.rad_vacio
        && !sup_rad.rad_omitio_digitos_texto
        && !sup_rad.rad_num_no_en_texto
        && (sup_rad.rad_tiene_cui_completo
            || (!sup_rad.texto_tiene_cui
                && sup_rad.texto_tiene_num_rad
                && sup_rad.rad_tiene_num_verificado));

    let cumple_compuertas_100 = ev_efectiva >= 15.0
        && acc_ratio >= 0.90
        && !drift_critico
        && !es_borrador
        && longitud_ok
        && pred_local.is_none_or(|p| p.confianza_llm >= 0.92 && p.campos_dudosos.is_empty())
        && radicado_verificado_para_100
        && !fecha_invalida
        && !fecha_omitida
        && !hora_invalida
        && !hora_omitida
        && realizada_ok
        && motivo_ok
        && observaciones_ok
        && !tipo_omitido
        && (tipo_vacio || verif.is_none_or(|v| v.tipo_en_catalogo))
        && !juzgado_omitido
        && (juzgado_vacio
            || verif.is_none_or(|v| {
                v.juzgado_en_catalogo_o_alias && !v.juzgado_tiene_sigla_ambigua_sin_resolver
            }))
        && verif.is_none_or(|v| !v.hubo_autoverificacion && !v.autoverificacion_cambio)
        && !desacuerdo_critico
        && todos_nucleares_85;

    let (confianza_global, verificado_100, banda_confianza) =
        if cumple_compuertas_100 && confianza_calibrada >= 0.88 {
            razones.clear();
            (1.0, true, "verificado_100".to_string())
        } else {
            let mut techo = 0.99_f64;
            if sup_rad.rad_vacio || !realizada_ok || !motivo_ok || fecha_invalida || hora_invalida {
                techo = techo.min(0.72);
            }
            if es_borrador || !longitud_ok {
                techo = techo.min(0.74);
            }
            if sup_rad.rad_num_no_en_texto || (sup_rad.rad_solo_nombre && !sup_rad.nombre_en_texto) {
                techo = techo.min(0.84);
            }
            if drift_critico {
                techo = techo.min(0.86);
            }
            if sup_rad.rad_omitio_digitos_texto
                || fecha_omitida
                || desacuerdo_critico
                || !sin_dudas_criticas
            {
                techo = techo.min(0.89);
            }
            if verif.is_some_and(|v| v.autoverificacion_cambio)
                || juzgado_omitido
                || tipo_omitido
                || hora_omitida
                || !observaciones_ok
                || ev_efectiva < 8.0
            {
                techo = techo.min(0.94);
            }
            if (sup_rad.rad_solo_nombre && !sup_rad.texto_tiene_num_rad)
                || (!tipo_vacio && verif.is_some_and(|v| !v.tipo_en_catalogo))
                || (!juzgado_vacio
                    && verif.is_some_and(|v| {
                        !v.juzgado_en_catalogo_o_alias || v.juzgado_tiene_sigla_ambigua_sin_resolver
                    }))
                || verif.is_some_and(|v| v.hubo_autoverificacion)
                || tiene_dudas_no_criticas
                || pred_local.is_some_and(|p| p.confianza_llm < 0.92)
                || ev_efectiva < 15.0
                || acc_ratio < 0.90
                || !todos_nucleares_85
                || confianza_calibrada < 0.88
            {
                techo = techo.min(0.98);
            }

            if sup_rad.rad_vacio {
                push_razon("Falta radicado.");
            } else if sup_rad.rad_num_no_en_texto {
                push_razon("Radicado con dígitos no verificados en el texto.");
            } else if sup_rad.rad_omitio_digitos_texto {
                push_razon("El texto contiene dígitos de radicado que no fueron extraídos.");
            } else if sup_rad.rad_solo_nombre && !sup_rad.nombre_en_texto {
                push_razon("Nombre en radicado no se encuentra en el texto fuente.");
            } else if sup_rad.rad_solo_nombre {
                push_razon("Radicado solo con nombre (sin dígitos CUI en la fuente).");
            }
            if fecha_invalida {
                push_razon("Fecha extraída con formato o rango inválido.");
            } else if fecha_omitida {
                push_razon("El texto indica fecha pero quedó vacía.");
            }
            if hora_invalida {
                push_razon("Hora extraída con formato inválido.");
            } else if hora_omitida {
                push_razon("El texto indica hora pero quedó vacía.");
            }
            if !realizada_ok {
                push_razon("Falta confirmar si se realizó.");
            }
            if motivo_inconsistente_si {
                push_razon("Motivo diligenciado aunque la audiencia sí se realizó.");
            } else if !motivo_ok {
                push_razon("Falta motivo de no realización.");
            }
            if !observaciones_ok {
                push_razon("Observaciones con fecha futura contra política del defensor.");
            }
            if tipo_omitido {
                push_razon("El texto indica tipo de audiencia pero quedó vacío.");
            } else if !tipo_vacio && verif.is_some_and(|v| !v.tipo_en_catalogo) {
                push_razon("Tipo de audiencia fuera de catálogo.");
            }
            if juzgado_omitido {
                push_razon("El texto indica juzgado específico pero quedó vacío.");
            } else if !juzgado_vacio
                && verif.is_some_and(|v| v.juzgado_tiene_sigla_ambigua_sin_resolver)
            {
                push_razon("Juzgado con sigla ambigua sin resolver.");
            } else if !juzgado_vacio && verif.is_some_and(|v| !v.juzgado_en_catalogo_o_alias) {
                push_razon("Juzgado fuera de catálogo o alias.");
            }
            if verif.is_some_and(|v| v.autoverificacion_cambio) {
                push_razon("Autoverificación modificó campos.");
            } else if verif.is_some_and(|v| v.hubo_autoverificacion) {
                push_razon("Requirió autoverificación por duda.");
            }
            if desacuerdo_critico {
                push_razon("Desacuerdo entre IA y motor local.");
            }
            if !sin_dudas_criticas || tiene_dudas_no_criticas {
                push_razon("Campos marcados con duda.");
            }
            if es_borrador {
                push_razon("Texto contiene marcadores de borrador.");
            }
            if !longitud_ok {
                push_razon("Texto fuente demasiado corto.");
            }
            if !campos_baja_confianza.is_empty() {
                push_razon(&format!(
                    "Menor certeza en: {}.",
                    campos_baja_confianza.join(", ")
                ));
            }
            if ev_efectiva < 15.0 {
                push_razon("Historial aún insuficiente para verificación al 100%.");
            } else if acc_ratio < 0.90 {
                push_razon("Precisión histórica reciente por debajo del 90%.");
            }

            let final_conf = confianza_calibrada.min(techo).clamp(0.05, 0.99);
            let pct = (final_conf * 100.0 + 1e-9).floor() as u8;
            let banda = match pct {
                95..=99 => "seguro_95",
                90..=94 => "revisar_90",
                80..=89 => "poco_seguro_80",
                _ => "baja_seguridad",
            }
            .to_string();
            (final_conf, false, banda)
        };

    EvaluacionConfianzaYSuficiencia {
        confianza_global,
        confianza_por_campo,
        campos_baja_confianza,
        prob_subible,
        banda_triaje,
        razones_incertidumbre: razones,
        verificado_100,
        banda_confianza,
    }
}

fn sgd_l2_delta<const N: usize>(
    delta_w: &mut Vec<f64>,
    delta_b: &mut f64,
    priors: &[f64; N],
    sesgo_prior: f64,
    feats: &[f64; N],
    target: f64,
    lr: f64,
) -> f64 {
    if delta_w.len() != N {
        *delta_w = vec![0.0; N];
    } else {
        for w in delta_w.iter_mut() {
            if !w.is_finite() {
                *w = 0.0;
            }
        }
    }
    if !delta_b.is_finite() {
        *delta_b = 0.0;
    }
    let mut z = sesgo_prior + *delta_b;
    for i in 0..N {
        if !feats[i].is_finite() {
            return f64::NAN;
        }
        z += (priors[i] + delta_w[i]) * feats[i];
    }
    if !z.is_finite() || !target.is_finite() || !lr.is_finite() {
        return f64::NAN;
    }
    let pred = sigmoide_calibrador(z);
    let err = target - pred;
    if pred.is_finite() && err.is_finite() {
        let next_b = (*delta_b * 0.995 + lr * err).clamp(-3.0, 3.0);
        if next_b.is_finite() {
            *delta_b = next_b;
        }
        for i in 0..N {
            let next_w = (delta_w[i] * 0.992 + lr * err * feats[i]).clamp(-3.5, 3.5);
            if next_w.is_finite() {
                delta_w[i] = next_w;
            }
        }
    }
    pred
}

#[allow(clippy::too_many_arguments)]
pub fn actualizar_calibrador_en_memoria(
    memoria: &mut MemoriaAprendizaje,
    texto: &str,
    prediccion: &AudienciaInput,
    final_usuario: &AudienciaInput,
    campos_corregidos: &[CampoCorregido],
    pred_local: Option<&PrediccionLocalResumen>,
    def_clave: &str,
    ahora: &str,
    es_subible: bool,
) {
    let base_emb = memoria_base_embebida();
    let pref_ef = if def_clave.is_empty() {
        memoria.preferencias_estilo.clone()
    } else {
        memoria
            .preferencias_por_defensor
            .get(def_clave)
            .cloned()
            .unwrap_or_else(|| memoria.preferencias_estilo.clone())
    };
    let def_opt = if def_clave.is_empty() {
        None
    } else {
        Some(def_clave)
    };
    let corregidos_set: BTreeSet<&str> = campos_corregidos
        .iter()
        .map(|c| c.campo.as_str())
        .collect();
    let mut feats_conf_lista: Vec<([f64; N_FEATS_CONFIANZA], f64, f64)> = Vec::new();
    let aceptacion_silenciosa = corregidos_set.is_empty();
    if es_subible {
        for campo in CAMPOS_AUDIENCIA {
            let feats = construir_features_confianza_campo(
                base_emb,
                memoria,
                texto,
                prediccion,
                campo,
                pred_local,
                &pref_ef,
                def_opt,
            );
            let es_corregido = corregidos_set.contains(campo);
            let target = if es_corregido { 0.0 } else { 1.0 };
            let factor_lr = if aceptacion_silenciosa {
                0.45
            } else if es_corregido {
                1.35
            } else {
                0.35
            };
            feats_conf_lista.push((feats, target, factor_lr));
        }
    }
    let salida_para_suf = if es_subible { final_usuario } else { prediccion };
    let (feats_suf, _) = construir_features_suficiencia(
        base_emb,
        memoria,
        texto,
        salida_para_suf,
        pred_local,
        def_opt,
    );
    let target_suf = if es_subible { 1.0 } else { 0.0 };

    let aplicar_a = |cal: &mut CalibradorOnline, lr_c: f64, lr_s: f64| {
        if !cal.sum_brier_conf.is_finite() {
            cal.sum_brier_conf = 0.0;
        }
        if !cal.sum_brier_suf.is_finite() {
            cal.sum_brier_suf = 0.0;
        }
        for b in 0..5 {
            if !cal.bins_pred_sum[b].is_finite() || !cal.bins_obs_sum[b].is_finite() {
                cal.bins_pred_sum[b] = 0.0;
                cal.bins_obs_sum[b] = 0.0;
                cal.bins_count[b] = 0;
            }
        }
        if !feats_conf_lista.is_empty() {
            for (fc, tgt, factor_lr) in &feats_conf_lista {
                let pred_c = sgd_l2_delta(
                    &mut cal.pesos_confianza,
                    &mut cal.sesgo_confianza,
                    &PRIOR_PESOS_CONFIANZA,
                    PRIOR_SESGO_CONFIANZA,
                    fc,
                    *tgt,
                    lr_c * *factor_lr,
                );
                let brier = (pred_c - *tgt).powi(2);
                if pred_c.is_finite() && tgt.is_finite() && brier.is_finite() {
                    let bin = ((pred_c.clamp(0.0, 1.0) * 5.0).floor() as usize).clamp(0, 4);
                    let next_pred_sum = cal.bins_pred_sum[bin] + pred_c;
                    let next_obs_sum = cal.bins_obs_sum[bin] + *tgt;
                    let next_brier_sum = cal.sum_brier_conf + brier;
                    if next_pred_sum.is_finite()
                        && next_obs_sum.is_finite()
                        && next_brier_sum.is_finite()
                    {
                        cal.bins_pred_sum[bin] = next_pred_sum;
                        cal.bins_obs_sum[bin] = next_obs_sum;
                        cal.bins_count[bin] = cal.bins_count[bin].saturating_add(1);
                        cal.sum_brier_conf = next_brier_sum;
                        cal.muestras_confianza = cal.muestras_confianza.saturating_add(1);
                    }
                }
            }
        }
        let pred_s = sgd_l2_delta(
            &mut cal.pesos_suficiencia,
            &mut cal.sesgo_suficiencia,
            &PRIOR_PESOS_SUFICIENCIA,
            PRIOR_SESGO_SUFICIENCIA,
            &feats_suf,
            target_suf,
            lr_s,
        );
        let brier_s = (pred_s - target_suf).powi(2);
        if pred_s.is_finite() && target_suf.is_finite() && brier_s.is_finite() {
            let next_brier_suf = cal.sum_brier_suf + brier_s;
            if next_brier_suf.is_finite() {
                cal.sum_brier_suf = next_brier_suf;
                cal.eval_n = cal.eval_n.saturating_add(1);
                cal.muestras_suficiencia = cal.muestras_suficiencia.saturating_add(1);
            }
        }
        cal.ultima_actualizacion = ahora.to_string();
    };

    aplicar_a(
        &mut memoria.calibrador_confianza,
        if def_clave.is_empty() { 0.14 } else { 0.05 },
        if def_clave.is_empty() { 0.30 } else { 0.10 },
    );
    if !def_clave.is_empty() {
        let cal_def = memoria
            .calibradores_por_defensor
            .entry(def_clave.to_string())
            .or_default();
        aplicar_a(cal_def, 0.22, 0.38);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aprendizaje::{EjemploPositivo, MemoriaAprendizaje};

    fn caso_aud(texto: &str, realizada: &str, motivo: &str) -> EjemploPositivo {
        EjemploPositivo {
            id: "t".into(),
            registrada: String::new(),
            proveedor: "openai".into(),
            modelo: "gpt-5-mini".into(),
            texto_anonimizado: texto.into(),
            salida_anonimizada: AudienciaInput {
                radicado: "[PROCESADO] - [RADICADO]".into(),
                tipo: "Audiencia concentrada".into(),
                fecha: "15/08/2025".into(),
                hora: "09:00".into(),
                juzgado: "Juzgado 1 Penal".into(),
                realizada: realizada.into(),
                motivo: motivo.into(),
                observaciones: String::new(),
            },
            reglas_inyectadas: Vec::new(),
            defensor_clave: String::new(),
        }
    }

    fn dataset_benchmark_judicial() -> Vec<(&'static str, &'static str, &'static str)> {
        vec![
            ("Audiencia preparatoria se realizó sin novedad ante juzgado", "SI", ""),
            ("Se efectuó audiencia concentrada y se emitió sentido de fallo", "SI", ""),
            ("Acusación instalada sin novedad se fija fecha lectura", "SI", ""),
            ("Lectura de fallo efectuada correctamente en sala virtual", "SI", ""),
            ("Se realizó audiencia preliminar de control de garantías", "SI", ""),
            ("Audiencia de imputación realizada con normalidad", "SI", ""),
            ("Se llevó a cabo audiencia de verificación sin novedad", "SI", ""),
            ("Se realizó acusación y se fija fecha para continuar", "SI", ""),
            ("La fiscal no se conectó y por eso solicité reprogramar", "NO", "Fiscalía"),
            ("Fiscalía solicitó reprogramación por no conocer la carpeta", "NO", "Fiscalía"),
            ("La fiscal no vino a la vista pública fracasa audiencia", "NO", "Fiscalía"),
            ("El juez entró en periodo de vacaciones se reprogramó", "NO", "Juez"),
            ("Fracsa por estar el despacho en otra audiencia programada", "NO", "Juez"),
            ("Error en la agenda del despacho judicial se aplaza", "NO", "Juez"),
            ("Procesado no compareció y no notificaron al usuario", "NO", "Usuario"),
            ("Usuario no se presentó por fallas de conectividad", "NO", "Usuario"),
            ("INPEC no trasladó al detenido al juzgado se suspende", "NO", "INPEC"),
            ("Problemas de traslado por parte del INPEC se aplaza", "NO", "INPEC"),
            ("Abogado contractual no se presentó a la audiencia", "NO", "Defensor Confianza"),
            ("Defensor de confianza ausente solicita reprogramación", "NO", "Defensor Confianza"),
            ("No pude contactar al procesado y pedí aplazamiento", "NO", "Defensor Público"),
            ("Me fue imposible asistir y solicité reprogramar audiencia", "NO", "Defensor Público"),
            ("Víctima no compareció a la audiencia de reparación", "NO", "Víctima"),
            ("Ausencia de la víctima en incidente se reprograma", "NO", "Víctima"),
            ("Representante ICBF no compareció a la diligencia", "NO", "ICBF"),
            ("Audiencia suspende por inasistencia del delegado ICBF", "NO", "ICBF"),
        ]
    }

    fn macro_f1_binario(preds: &[bool], reals: &[bool]) -> f64 {
        let mut f1_sum = 0.0;
        for target in [true, false] {
            let tp = preds
                .iter()
                .zip(reals)
                .filter(|(&p, &r)| p == target && r == target)
                .count() as f64;
            let fp = preds
                .iter()
                .zip(reals)
                .filter(|(&p, &r)| p == target && r != target)
                .count() as f64;
            let fn_ = preds
                .iter()
                .zip(reals)
                .filter(|(&p, &r)| p != target && r == target)
                .count() as f64;
            let denom = 2.0 * tp + fp + fn_;
            if denom > 0.0 {
                f1_sum += (2.0 * tp) / denom;
            }
        }
        f1_sum / 2.0
    }

    #[test]
    fn test_fase2_benchmark_logreg_l2_vs_complement_naive_bayes() {
        let datos = dataset_benchmark_judicial();
        let base = MemoriaAprendizaje::default();
        let mut local = MemoriaAprendizaje::default();
        let mut cnb_real = ComplementNaiveBayes::nuevo(2);

        for (texto, real, mot) in &datos {
            local.ejemplos_aciertos.push(caso_aud(texto, real, mot));
            let feats = extraer_features_texto(texto);
            cnb_real.observar(&feats, if *real == "SI" { 1 } else { 0 });
        }

        let motor = MotorEstadisticoLocal::entrenar_desde_memorias(&base, &local);
        let mut lr_preds = Vec::new();
        let mut cnb_preds = Vec::new();
        let mut reals = Vec::new();
        let mut lr_brier = 0.0;
        let mut cnb_brier = 0.0;

        let evaluacion = [
            ("Se realizó audiencia concentrada sin novedad y se fija lectura", true, ""),
            ("La fiscal no se conectó por ello solicité reprogramar", false, "Fiscalía"),
            ("Juzgado ocupado en otra audiencia se reprogramó", false, "Juez"),
            ("INPEC no trasladó al procesado", false, "INPEC"),
            ("Abogado privado no compareció a juicio", false, "Defensor Confianza"),
            ("No logré contactar al procesado y solicité reprogramar", false, "Defensor Público"),
        ];

        for (texto, es_si, mot) in &evaluacion {
            let feats = extraer_features_texto(texto);
            let p_lr = motor.clf_realizada.predecir_prob(&feats);
            let p_cnb = cnb_real.predecir_probs(&feats)[1];
            lr_preds.push(p_lr >= 0.5);
            cnb_preds.push(p_cnb >= 0.5);
            reals.push(*es_si);
            let y = if *es_si { 1.0 } else { 0.0 };
            lr_brier += (p_lr - y).powi(2);
            cnb_brier += (p_cnb - y).powi(2);

            if !*es_si {
                let probs_m = motor.clf_motivo.predecir_probs(&feats);
                let best_m = probs_m
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
                    .unwrap()
                    .0;
                assert_eq!(
                    MOTIVOS_LABELS[best_m], *mot,
                    "motivo predicho para '{}'",
                    texto
                );
            }
        }

        let f1_lr = macro_f1_binario(&lr_preds, &reals);
        let f1_cnb = macro_f1_binario(&cnb_preds, &reals);
        assert!(f1_lr >= 0.90, "f1_lr={} f1_cnb={}", f1_lr, f1_cnb);
        assert!(
            lr_brier <= cnb_brier + 0.15,
            "calibración LogReg={} vs CNB={}",
            lr_brier,
            cnb_brier
        );
    }

    #[test]
    fn test_fase2_entidades_ordinales_alias_radicado_y_hora_laboral() {
        assert_eq!(
            normalizar_clave_entidad("Juzgado Tercero Penal del Circuito"),
            normalizar_clave_entidad("Juzgado 3 Penal del Circuito")
        );

        let mut mem = MemoriaAprendizaje::default();
        let pred = AudienciaInput {
            radicado: "200016001075202500111".into(),
            tipo: "Audiencia concentrada".into(),
            fecha: "10/08/2025".into(),
            hora: "02:30".into(),
            juzgado: "Juzgado 3 Circuito Penal".into(),
            realizada: "NO".into(),
            motivo: "Fiscalía".into(),
            observaciones: "Causas secundarias: Defensor Público".into(),
        };
        let mut fin = pred.clone();
        fin.juzgado = "Juzgado 3 Cto Penal".into();
        fin.observaciones = String::new(); // Usuario borró sufijo automático

        for i in 0..4 {
            actualizar_alias_y_preferencias_en_memoria(
                &mut mem,
                "Se fija fecha audiencia en Juzgado 3 Cto Penal",
                &pred,
                &fin,
                &[
                    CampoCorregido {
                        campo: "juzgado".into(),
                        valor_ia: pred.juzgado.clone(),
                        valor_usuario: fin.juzgado.clone(),
                    },
                    CampoCorregido {
                        campo: "observaciones".into(),
                        valor_ia: pred.observaciones.clone(),
                        valor_usuario: fin.observaciones.clone(),
                    },
                ],
                &format!("2025-08-1{}T10:00:00-05:00", i),
            );
        }

        let resuelto = resolver_alias_validado(&mem, "juzgado", "Juzgado 3 Circuito Penal", 0.35);
        assert_eq!(resuelto.as_deref(), Some("Juzgado 3 Cto Penal"));
        // Preferencia de causas secundarias bajó tras rechazos repetidos
        assert!(
            mem.preferencias_estilo.incluir_causas_secundarias_beta
                > mem.preferencias_estilo.incluir_causas_secundarias_alpha
        );

        // Priors .xlsx + vinculación por radicado + desambiguación AM/PM (2:30 -> 14:30)
        let mut priors = IndicePriorsExcel::default();
        priors.horas_freq.insert(14, 15);
        priors.horas_freq.insert(2, 0);
        priors.procesos_por_numero.insert(
            "200016001075202500111".into(),
            ProcesoHabitual {
                radicado_completo: "[PROCESADO] - 200016001075202500111".into(),
                juzgado_habitual: "Juzgado 3 Cto Penal".into(),
                tipo_habitual: "Audiencia concentrada".into(),
                frecuencia: 3,
                defensor_habitual: String::new(),
                ..Default::default()
            },
        );

        let (h_pm, m_pm, cambio_pm) =
            resolver_hora_con_prior("02", "30", "Audiencia a las 2:30 en el juzgado 3", &priors);
        assert_eq!((h_pm.as_str(), m_pm.as_str(), cambio_pm), ("14", "30", true));

        let (h_am, _, cambio_am) =
            resolver_hora_con_prior("02", "30", "Audiencia a las 2:30 am", &priors);
        assert_eq!((h_am.as_str(), cambio_am), ("02", false));
        let (h_am2, _, _) =
            resolver_hora_con_prior("02", "30", "Audiencia 2:30am.", &priors);
        assert_eq!(h_am2, "02");
        let (h_pm7, _, cambio_pm7) =
            resolver_hora_con_prior("07", "00", "Diligencia a las 7:00 p. m.", &priors);
        assert_eq!((h_pm7.as_str(), cambio_pm7), ("19", true));

        // La hora de reprogramación futura "11:30 AM" no debe contaminar la hora de la audiencia "2:30"
        let (h_reprog, m_reprog, cambio_reprog) = resolver_hora_con_prior(
            "02",
            "30",
            "HORA: 2:30 | OBSERVACIONES: Aplazada y fijada para el 11 de noviembre a las 11:30 AM",
            &priors,
        );
        assert_eq!((h_reprog.as_str(), m_reprog.as_str(), cambio_reprog), ("14", "30", true));

        // Prefijo WhatsApp PM no debe volver PM una hora explícita "8: am"
        let (h_wp_am, _, _) = resolver_hora_con_prior(
            "08",
            "00",
            "[10:05 PM, 11/30/2026] Luisa: hora 8: am juzgado 6 penal",
            &priors,
        );
        assert_eq!(h_wp_am, "08");

        // Escepticismo inicial: defensor nuevo (0 muestras) obtiene menor confianza que defensor con 25 aciertos
        let aud_completa = AudienciaInput {
            radicado: "200016001075202600111 CARLOS PEREZ".into(),
            tipo: "Audiencia de juicio oral".into(),
            fecha: "05/10/2026".into(),
            hora: "09:00".into(),
            juzgado: "Juzgado 1 Penal del Circuito".into(),
            realizada: "SI".into(),
            motivo: String::new(),
            observaciones: "Práctica de pruebas".into(),
        };
        let eval_frio = evaluar_confianza_y_suficiencia(
            &MemoriaAprendizaje::default(),
            &MemoriaAprendizaje::default(),
            "Juicio oral radicado 200016001075202600111 CARLOS PEREZ 05/10/2026 09:00 Juzgado 1 Penal",
            &aud_completa,
            None,
            &PreferenciasEstilo::default(),
            Some("Defensor Nuevo"),
        );
        let mut mem_exp = MemoriaAprendizaje::default();
        mem_exp.metricas_por_defensor.insert(
            normalizar_clave_defensor("Carlos Experto"),
            crate::aprendizaje::MetricasDefensor {
                nombre_mostrar: "Carlos Experto".into(),
                aciertos: 25,
                correcciones: 1,
                por_campo: Default::default(),
            },
        );
        let eval_exp = evaluar_confianza_y_suficiencia(
            &MemoriaAprendizaje::default(),
            &mem_exp,
            "Juicio oral radicado 200016001075202600111 CARLOS PEREZ 05/10/2026 09:00 Juzgado 1 Penal",
            &aud_completa,
            None,
            &PreferenciasEstilo::default(),
            Some("Carlos Experto"),
        );
        assert!(
            eval_frio.confianza_global < eval_exp.confianza_global && eval_frio.confianza_global < 0.75,
            "En frío la confianza debe ser escéptica ({:.3} < {:.3})",
            eval_frio.confianza_global,
            eval_exp.confianza_global
        );

        // 1) Word boundary en resolver_alias_validado: "Juzgado 1" NO debe capturar "Juzgado 10"
        let mut mem_lim = MemoriaAprendizaje::default();
        for _ in 0..8 {
            actualizar_alias(
                &mut mem_lim,
                "juzgado",
                "Juzgado 1 Penal",
                "Juzgado 1 Penal Valledupar",
                true,
                "2025-08-18T10:00:00-05:00",
            );
        }
        assert_eq!(
            resolver_alias_validado(&mem_lim, "juzgado", "Audiencia en Juzgado 10 Penal", 0.35),
            None
        );

        // 2) Reversión de preferencias estilísticas sin bloqueo en tope tras >= 25 aceptaciones previas
        let mut mem_pref = MemoriaAprendizaje::default();
        let mut pred_obs = pred.clone();
        pred_obs.observaciones = "Causas secundarias: Defensor Público".into();
        let mut fin_obs_keep = pred_obs.clone();
        fin_obs_keep.observaciones = "Causas secundarias: Defensor Público".into();
        let mut fin_obs_del = pred_obs.clone();
        fin_obs_del.observaciones = String::new();
        for _ in 0..25 {
            actualizar_alias_y_preferencias_en_memoria(
                &mut mem_pref,
                "Audiencia normal",
                &pred_obs,
                &fin_obs_keep,
                &[],
                "2025-08-18T10:00:00-05:00",
            );
        }
        for _ in 0..15 {
            actualizar_alias_y_preferencias_en_memoria(
                &mut mem_pref,
                "Audiencia normal",
                &pred_obs,
                &fin_obs_del,
                &[CampoCorregido {
                    campo: "observaciones".into(),
                    valor_ia: pred_obs.observaciones.clone(),
                    valor_usuario: String::new(),
                }],
                "2025-08-19T10:00:00-05:00",
            );
        }
        let p_sec = mem_pref.preferencias_estilo.incluir_causas_secundarias_alpha
            / (mem_pref.preferencias_estilo.incluir_causas_secundarias_alpha
                + mem_pref.preferencias_estilo.incluir_causas_secundarias_beta);
        assert!(
            p_sec < 0.45,
            "La preferencia debe adaptarse debajo de 0.45 tras rechazos sostenidos: p={}",
            p_sec
        );

        // 3) Reversión de alias penaliza canónico competidor
        for _ in 0..6 {
            actualizar_alias(
                &mut mem_lim,
                "juzgado",
                "Juzgado 3 Circuito Penal",
                "Juzgado 3 Cto Penal",
                true,
                "2025-08-20T10:00:00-05:00",
            );
        }
        for _ in 0..6 {
            actualizar_alias(
                &mut mem_lim,
                "juzgado",
                "Juzgado 3 Circuito Penal",
                "Juzgado 3 Circuito Penal",
                true,
                "2025-08-21T10:00:00-05:00",
            );
        }
        assert_eq!(
            resolver_alias_exacto_validado(&mem_lim, "juzgado", "Juzgado 3 Circuito Penal", 0.35),
            None
        );

        let cands = seleccionar_candidatos_prompt(
            "Audiencia proceso 200016001075202500111 en tercero penal circuito",
            &mem,
            &AppSettings::default(),
            &priors,
        );
        assert!(cands.radicado_vinculado.is_some());
        assert!(!cands.juzgados_top.is_empty());
        assert!(juzgados_base().len() >= 50);
    }

    #[test]
    fn test_alias_converge_en_2_correcciones_aislamiento_defensores_y_promocion_general() {
        let mut mem = MemoriaAprendizaje::default();
        let ahora = "2025-08-20T10:00:00-05:00";

        // 1) 1.ª corrección de Defensor A: NO sobrescribe aún (q10 < 0.30), pero sí entra como candidato en prompt (>= 0.22)
        actualizar_alias_para_defensor(
            &mut mem,
            "juzgado",
            "j4",
            "Juzgado 4 Penal Municipal de Valledupar",
            true,
            ahora,
            Some("Dra. Ana Pérez"),
        );
        assert_eq!(
            resolver_alias_exacto_validado_para_defensor(
                &mem,
                "juzgado",
                "j4",
                0.30,
                Some("Dra. Ana Pérez"),
            ),
            None,
            "1 sola corrección no debe auto-aplicar alias todavía"
        );
        let cands_1 = seleccionar_candidatos_prompt_para_defensor(
            "J04 audiencia preliminar",
            &mem,
            &AppSettings::default(),
            &IndicePriorsExcel::default(),
            Some("Dra. Ana Pérez"),
        );
        assert!(
            cands_1
                .juzgados_top
                .iter()
                .any(|j| j == "Juzgado 4 Penal Municipal de Valledupar"),
            "Tras 1 corrección ya debe aparecer como candidato en prompt: {:?}",
            cands_1.juzgados_top
        );

        // 2) 2.ª corrección consistente de Defensor A: YA se valida y aplica automáticamente (q10 >= 0.30)
        actualizar_alias_para_defensor(
            &mut mem,
            "juzgado",
            "j4",
            "Juzgado 4 Penal Municipal de Valledupar",
            true,
            ahora,
            Some("Dra. Ana Pérez"),
        );
        assert_eq!(
            resolver_alias_exacto_validado_para_defensor(
                &mem,
                "juzgado",
                "j4",
                0.30,
                Some("Dra. Ana Pérez"),
            )
            .as_deref(),
            Some("Juzgado 4 Penal Municipal de Valledupar")
        );
        // Aislamiento: ni Defensor B ni el Cuaderno General (None) ven el alias privado de Defensor A
        assert_eq!(
            resolver_alias_exacto_validado_para_defensor(
                &mem,
                "juzgado",
                "j4",
                0.30,
                Some("Dr. Luis Mora"),
            ),
            None
        );
        assert_eq!(
            resolver_alias_exacto_validado_para_defensor(&mem, "juzgado", "j4", 0.30, None),
            None
        );

        // 3) Defensor B entrena significado opuesto para j4 (y una corrección negativa de B no corrompe a A)
        for _ in 0..2 {
            actualizar_alias_para_defensor(
                &mut mem,
                "juzgado",
                "j4",
                "Juzgado 4 Penal del Circuito de Santa Marta",
                true,
                ahora,
                Some("Dr. Luis Mora"),
            );
        }
        actualizar_alias_para_defensor(
            &mut mem,
            "juzgado",
            "j4",
            "Juzgado 4 Penal Municipal de Valledupar",
            false,
            ahora,
            Some("Dr. Luis Mora"),
        );
        assert_eq!(
            resolver_alias_exacto_validado_para_defensor(
                &mem,
                "juzgado",
                "j4",
                0.30,
                Some("Dra. Ana Pérez"),
            )
            .as_deref(),
            Some("Juzgado 4 Penal Municipal de Valledupar")
        );
        assert_eq!(
            resolver_alias_exacto_validado_para_defensor(
                &mem,
                "juzgado",
                "j4",
                0.30,
                Some("Dr. Luis Mora"),
            )
            .as_deref(),
            Some("Juzgado 4 Penal del Circuito de Santa Marta")
        );

        // 4) Si Defensor A contradice su propio alias, baja q10 y deja de sobrescribir
        actualizar_alias_para_defensor(
            &mut mem,
            "juzgado",
            "j4",
            "Juzgado 4 Penal Municipal de Valledupar",
            false,
            ahora,
            Some("Dra. Ana Pérez"),
        );
        assert_eq!(
            resolver_alias_exacto_validado_para_defensor(
                &mem,
                "juzgado",
                "j4",
                0.30,
                Some("Dra. Ana Pérez"),
            ),
            None
        );

        // 5) Promoción automática al Cuaderno General ("*") cuando 2 defensores distintos confirman la misma equivalencia
        actualizar_alias_para_defensor(
            &mut mem,
            "juzgado",
            "j10",
            "Juzgado 10 Penal Municipal de Valledupar",
            true,
            ahora,
            Some("Dra. Ana Pérez"),
        );
        actualizar_alias_para_defensor(
            &mut mem,
            "juzgado",
            "j10",
            "Juzgado 10 Penal Municipal de Valledupar",
            true,
            ahora,
            Some("Dr. Luis Mora"),
        );
        let alias_j10 = mem
            .tabla_alias
            .iter()
            .find(|a| a.entrada_norm == "j10")
            .expect("debe existir alias j10");
        assert_eq!(alias_j10.defensor_alcance, "*");
        assert_eq!(alias_j10.defensores_confirmantes.len(), 2);
        assert_eq!(
            resolver_alias_exacto_validado_para_defensor(
                &mem,
                "juzgado",
                "j10",
                0.30,
                Some("Dra. Sofía Nueva"),
            )
            .as_deref(),
            Some("Juzgado 10 Penal Municipal de Valledupar")
        );
    }

    #[test]
    fn test_mapa_conexiones_desambigua_sigla_con_defensor_dane_y_tipo() {
        let mut priors = IndicePriorsExcel::default();
        let juz_val = "Juzgado 4 Penal Municipal de Valledupar".to_string();
        let juz_sm = "Juzgado 4 Penal del Circuito de Santa Marta".to_string();

        priors.juzgados_freq.insert(juz_val.clone(), 4);
        priors.juzgados_freq.insert(juz_sm.clone(), 4);
        priors
            .grafo
            .defensor_a_juzgados
            .entry("ana perez".into())
            .or_default()
            .insert(juz_val.clone(), 4);
        priors
            .grafo
            .defensor_sigla_a_juzgado
            .entry("ana perez".into())
            .or_default()
            .entry("j4".into())
            .or_default()
            .insert(juz_val.clone(), 4);
        priors
            .grafo
            .prefijo_radicado_a_juzgados
            .entry("20001".into())
            .or_default()
            .insert(juz_val.clone(), 4);
        priors
            .grafo
            .tipo_a_juzgados
            .entry("audiencia de control de legalidad".into())
            .or_default()
            .insert(juz_val.clone(), 4);

        priors
            .grafo
            .defensor_a_juzgados
            .entry("luis mora".into())
            .or_default()
            .insert(juz_sm.clone(), 4);
        priors
            .grafo
            .defensor_sigla_a_juzgado
            .entry("luis mora".into())
            .or_default()
            .entry("j4".into())
            .or_default()
            .insert(juz_sm.clone(), 4);
        priors
            .grafo
            .prefijo_radicado_a_juzgados
            .entry("47001".into())
            .or_default()
            .insert(juz_sm.clone(), 4);
        priors
            .grafo
            .tipo_a_juzgados
            .entry("audiencia de juicio oral".into())
            .or_default()
            .insert(juz_sm.clone(), 4);

        let cands_a = seleccionar_candidatos_prompt_para_defensor(
            "J04 rad 200016001075202500111 control de garantias",
            &MemoriaAprendizaje::default(),
            &AppSettings::default(),
            &priors,
            Some("Dra. Ana Pérez"),
        );
        assert_eq!(cands_a.juzgados_top.first().map(String::as_str), Some(juz_val.as_str()));
        assert!(cands_a
            .siglas_resueltas
            .iter()
            .any(|(s, j)| s == "j4" && j == &juz_val));

        let cands_b = seleccionar_candidatos_prompt_para_defensor(
            "J04 rad 470016001075202500222 juicio oral",
            &MemoriaAprendizaje::default(),
            &AppSettings::default(),
            &priors,
            Some("Dr. Luis Mora"),
        );
        assert_eq!(cands_b.juzgados_top.first().map(String::as_str), Some(juz_sm.as_str()));
        assert!(cands_b
            .siglas_resueltas
            .iter()
            .any(|(s, j)| s == "j4" && j == &juz_sm));

        // Mismo defensor con dos juzgados para la misma sigla J4 (Valledupar freq=5 > Santa Marta freq=3):
        // al aparecer radicado 47001 + juicio oral, el cruce de aristas DANE+tipo desambigua siglas_resueltas hacia Santa Marta.
        priors
            .grafo
            .defensor_sigla_a_juzgado
            .entry("ana perez".into())
            .or_default()
            .entry("j4".into())
            .or_default()
            .insert(juz_val.clone(), 5);
        priors
            .grafo
            .defensor_sigla_a_juzgado
            .entry("ana perez".into())
            .or_default()
            .entry("j4".into())
            .or_default()
            .insert(juz_sm.clone(), 3);
        let cands_cruce = seleccionar_candidatos_prompt_para_defensor(
            "J04 rad 470016001075202500222 juicio oral",
            &MemoriaAprendizaje::default(),
            &AppSettings::default(),
            &priors,
            Some("Dra. Ana Pérez"),
        );
        assert_eq!(
            cands_cruce.siglas_resueltas.first().map(|(_, j)| j.as_str()),
            Some(juz_sm.as_str()),
            "El cruce DANE+tipo debe resolver siglas_resueltas hacia Santa Marta: {:?}",
            cands_cruce.siglas_resueltas
        );
    }

    #[test]
    fn test_aislamiento_motor_local_alias_retractado_ceros_y_override_privado() {
        let mut mem = MemoriaAprendizaje::default();
        let ahora = "2025-08-22T10:00:00-05:00";

        // 1) "J04" y "J4" deben converger juntos a "j4" en 2 correcciones
        actualizar_alias_para_defensor(
            &mut mem,
            "juzgado",
            "J04",
            "Juzgado 4 Penal Municipal de Valledupar",
            true,
            ahora,
            Some("Dra. Ana Pérez"),
        );
        actualizar_alias_para_defensor(
            &mut mem,
            "juzgado",
            "J4",
            "Juzgado 4 Penal Municipal de Valledupar",
            true,
            ahora,
            Some("Dra. Ana Pérez"),
        );
        assert_eq!(
            resolver_alias_exacto_validado_para_defensor(
                &mem,
                "juzgado",
                "J04",
                0.30,
                Some("Dra. Ana Pérez"),
            )
            .as_deref(),
            Some("Juzgado 4 Penal Municipal de Valledupar")
        );

        // 2) Alias de alta confianza (q10 >= 0.55) y ejemplos k-NN privados de Ana NO se filtran a Luis vía MotorEstadisticoLocal
        for _ in 0..6 {
            actualizar_alias_para_defensor(
                &mut mem,
                "juzgado",
                "j4",
                "Juzgado 4 Penal Municipal de Valledupar",
                true,
                ahora,
                Some("Dra. Ana Pérez"),
            );
        }
        for i in 0..4 {
            let mut ej = caso_aud("J4 audiencia preparatoria de control", "SI", "");
            ej.id = format!("ana-{}", i);
            ej.defensor_clave = "ana perez".into();
            ej.salida_anonimizada.juzgado = "Juzgado 4 Penal Municipal de Valledupar".into();
            mem.ejemplos_aciertos.push(ej);
        }

        let motor_ana = MotorEstadisticoLocal::entrenar_desde_memorias_para_defensor(
            &MemoriaAprendizaje::default(),
            &mem,
            Some("Dra. Ana Pérez"),
        );
        let pred_ana = motor_ana.predecir_para_defensor(
            "J04 audiencia preparatoria de control",
            &mem,
            &IndicePriorsExcel::default(),
            Some("Dra. Ana Pérez"),
        );
        assert_eq!(
            pred_ana.juzgado_sugerido.as_deref(),
            Some("Juzgado 4 Penal Municipal de Valledupar")
        );

        let motor_luis = MotorEstadisticoLocal::entrenar_desde_memorias_para_defensor(
            &MemoriaAprendizaje::default(),
            &mem,
            Some("Dr. Luis Mora"),
        );
        let pred_luis = motor_luis.predecir_para_defensor(
            "J04 audiencia preparatoria de control",
            &mem,
            &IndicePriorsExcel::default(),
            Some("Dr. Luis Mora"),
        );
        assert_eq!(
            pred_luis.juzgado_sugerido, None,
            "MotorEstadisticoLocal nunca debe filtrar alias ni k-NN privados de Ana a Luis"
        );

        // 3) Alias retractado de Ana no debe envenenar ni promover falsamente a "*" cuando Luis lo entrena
        let mut mem_ret = MemoriaAprendizaje::default();
        actualizar_alias_para_defensor(
            &mut mem_ret,
            "juzgado",
            "j7",
            "Juzgado 7 Penal Municipal",
            true,
            ahora,
            Some("Dra. Ana Pérez"),
        );
        for _ in 0..3 {
            actualizar_alias_para_defensor(
                &mut mem_ret,
                "juzgado",
                "j7",
                "Juzgado 7 Penal Municipal",
                false,
                ahora,
                Some("Dra. Ana Pérez"),
            );
        }
        for _ in 0..2 {
            actualizar_alias_para_defensor(
                &mut mem_ret,
                "juzgado",
                "j7",
                "Juzgado 7 Penal Municipal",
                true,
                ahora,
                Some("Dr. Luis Mora"),
            );
        }
        assert_eq!(
            resolver_alias_exacto_validado_para_defensor(
                &mem_ret,
                "juzgado",
                "j7",
                0.30,
                Some("Dr. Luis Mora"),
            )
            .as_deref(),
            Some("Juzgado 7 Penal Municipal"),
            "Luis debe activar j7 en 2 correcciones sin quedar bloqueado por el alias retractado de Ana"
        );
        assert_eq!(
            resolver_alias_exacto_validado_para_defensor(&mem_ret, "juzgado", "j7", 0.30, None),
            None,
            "Un alias retractado por Ana no debe contar como confirmación para promover a '*'"
        );

        // 4) Override privado del defensor debe ganar sobre "*" en siglas_resueltas incluso si "*" aparece antes
        let mut mem_ov = MemoriaAprendizaje::default();
        for _ in 0..3 {
            actualizar_alias_para_defensor(
                &mut mem_ov,
                "juzgado",
                "j4",
                "Juzgado 4 Penal Municipal de Valledupar",
                true,
                ahora,
                None,
            );
        }
        for _ in 0..2 {
            actualizar_alias_para_defensor(
                &mut mem_ov,
                "juzgado",
                "j4",
                "Juzgado 4 Penal del Circuito de Santa Marta",
                true,
                ahora,
                Some("Dr. Carlos Override"),
            );
        }
        let cands_ov = seleccionar_candidatos_prompt_para_defensor(
            "J04 audiencia preparatoria",
            &mem_ov,
            &AppSettings::default(),
            &IndicePriorsExcel::default(),
            Some("Dr. Carlos Override"),
        );
        assert_eq!(
            cands_ov.siglas_resueltas,
            vec![(
                "j4".to_string(),
                "Juzgado 4 Penal del Circuito de Santa Marta".to_string()
            )]
        );
    }

    #[test]
    fn test_brechas_b_h_con_base_para_defensor_y_aislamiento_en_base() {
        use crate::aprendizaje::AliasEstadistico;
        let mut base = MemoriaAprendizaje::default();
        let mut local = MemoriaAprendizaje::default();

        // Base tiene 6 ejemplos privados de Luis marcando NO / Juez y 2 ejemplos privados de Ana
        for i in 0..6 {
            let mut ej = caso_aud("Juzgado 9 audiencia suspendida caso base", "NO", "Juez");
            ej.id = format!("base-luis-{}", i);
            ej.defensor_clave = "Dr. Luis Mora".into();
            base.ejemplos_aciertos.push(ej);
        }
        for i in 0..4 {
            let mut ej = caso_aud("Juzgado 9 audiencia realizada normalmente caso ana", "SI", "");
            ej.id = format!("base-ana-{}", i);
            ej.defensor_clave = "Dra. Ana Pérez".into();
            base.ejemplos_aciertos.push(ej);
        }

        // Alias heredado en base y override en local (con precedencia local)
        base.tabla_alias.push(AliasEstadistico {
            campo: "juzgado".into(),
            entrada_norm: "j9".into(),
            canonico: "Juzgado 9 Penal Base".into(),
            alpha: 5.0,
            beta: 1.2,
            defensor_alcance: "Dra. Ana Pérez".into(),
            defensores_confirmantes: vec!["ana perez".into()],
            ultima_actualizacion: "2025-08-01T10:00:00-05:00".into(),
        });
        base.tabla_alias.push(AliasEstadistico {
            campo: "juzgado".into(),
            entrada_norm: "j12".into(),
            canonico: "Juzgado 12 Penal Base".into(),
            alpha: 5.0,
            beta: 1.2,
            defensor_alcance: "*".into(),
            defensores_confirmantes: Vec::new(),
            ultima_actualizacion: "2025-08-01T10:00:00-05:00".into(),
        });
        local.tabla_alias.push(AliasEstadistico {
            campo: "juzgado".into(),
            entrada_norm: "j9".into(),
            canonico: "Juzgado 9 Penal Local Override".into(),
            alpha: 5.0,
            beta: 1.2,
            defensor_alcance: "ana perez".into(),
            defensores_confirmantes: vec!["ana perez".into()],
            ultima_actualizacion: "2025-08-10T10:00:00-05:00".into(),
        });

        let motor_ana = MotorEstadisticoLocal::entrenar_desde_memorias_para_defensor(
            &base,
            &local,
            Some("Dra. Ana Pérez"),
        );
        // Los 6 ejemplos de Luis en `base` no deben entrenar el motor de Ana
        assert_eq!(motor_ana.muestras_entrenamiento, 4);

        let priors = IndicePriorsExcel::default();
        let pred_ana = motor_ana.predecir_con_base_para_defensor(
            "J9 audiencia realizada normalmente",
            &base,
            &local,
            &priors,
            Some("Dra. Ana Pérez"),
        );
        assert_eq!(
            pred_ana.juzgado_sugerido.as_deref(),
            Some("Juzgado 9 Penal Local Override")
        );
        assert_eq!(
            resolver_alias_exacto_validado_con_base_para_defensor(
                &base,
                &local,
                "juzgado",
                "j12",
                0.30,
                Some("Dra. Ana Pérez")
            )
            .as_deref(),
            Some("Juzgado 12 Penal Base")
        );
        let cands = seleccionar_candidatos_prompt_con_base_para_defensor(
            "J12 audiencia concentrada",
            &base,
            &local,
            &AppSettings::default(),
            &priors,
            Some("Dra. Ana Pérez"),
        );
        assert!(cands
            .siglas_resueltas
            .iter()
            .any(|(s, j)| s == "j12" && j == "Juzgado 12 Penal Base"));
    }

    #[test]
    fn test_flujo_completo_feedback_generalizacion_patrones_y_override_especifico() {
        let mut mem = MemoriaAprendizaje::default();
        let def = Some("Dra. Ana Pérez");
        let base_aud = AudienciaInput {
            radicado: "PROCESADO - 200016001075202500111".into(),
            tipo: "Audiencia preparatoria".into(),
            fecha: "15/08/2025".into(),
            hora: "09:00".into(),
            juzgado: String::new(),
            realizada: "SI".into(),
            motivo: String::new(),
            observaciones: String::new(),
        };

        // 1) El LLM NO conservó la abreviación ("JPM10", "JPM9", "JPM3") en `prediccion.juzgado`,
        //    pero el texto sí la traía; la cosecha general debe aprenderla y generalizar hacia "JPM4".
        for (i, n) in [10u32, 9, 3].into_iter().enumerate() {
            let mut pred = base_aud.clone();
            pred.juzgado = format!("Juzgado {} Penal", n);
            let mut fin = base_aud.clone();
            fin.juzgado = format!("Juzgado {} Penal Municipal", n);
            actualizar_alias_y_preferencias_en_memoria_para_defensor(
                &mut mem,
                &format!("JPM{} audiencia preparatoria, se realizó sin novedad", n),
                &pred,
                &fin,
                &[CampoCorregido {
                    campo: "juzgado".into(),
                    valor_ia: pred.juzgado.clone(),
                    valor_usuario: fin.juzgado.clone(),
                }],
                &format!("2025-08-1{}T10:00:00-05:00", i),
                def,
            );
        }

        let cands_jpm4 = seleccionar_candidatos_prompt_para_defensor(
            "JPM4 audiencia preparatoria",
            &mem,
            &AppSettings::default(),
            &IndicePriorsExcel::default(),
            def,
        );
        assert!(
            cands_jpm4
                .patrones_inferidos
                .iter()
                .any(|p| p.expansion_sugerida == "Juzgado 4 Penal Municipal"),
            "Debe inferir JPM4 desde JPM10/JPM9/JPM3: {:?}",
            cands_jpm4.patrones_inferidos
        );
        assert!(
            cands_jpm4
                .juzgados_top
                .iter()
                .any(|j| j == "Juzgado 4 Penal Municipal"),
            "Debe impulsar Juzgado 4 Penal Municipal en juzgados_top: {:?}",
            cands_jpm4.juzgados_top
        );

        // 2) Si el usuario corrige JPM4 a Circuito, se registra el override específico para JPM4
        //    y la consistencia del patrón cae (3/4 = 75% < 85%)
        let mut pred4 = base_aud.clone();
        pred4.juzgado = "Juzgado 4 Penal Municipal".into();
        let mut fin4 = base_aud.clone();
        fin4.juzgado = "Juzgado 4 Penal del Circuito".into();
        actualizar_alias_y_preferencias_en_memoria_para_defensor(
            &mut mem,
            "JPM4 audiencia preparatoria",
            &pred4,
            &fin4,
            &[CampoCorregido {
                campo: "juzgado".into(),
                valor_ia: pred4.juzgado.clone(),
                valor_usuario: fin4.juzgado.clone(),
            }],
            "2025-08-19T10:00:00-05:00",
            def,
        );
        let cands_jpm4_tras_corr = seleccionar_candidatos_prompt_para_defensor(
            "JPM4 audiencia preparatoria",
            &mem,
            &AppSettings::default(),
            &IndicePriorsExcel::default(),
            def,
        );
        assert!(
            cands_jpm4_tras_corr.patrones_inferidos.is_empty(),
            "Tras contradicción en JPM4 el patrón debe pausarse: {:?}",
            cands_jpm4_tras_corr.patrones_inferidos
        );

        // 3) Flujo {X}: JPM Bosconia + JPM Curumaní -> JPM Chimichagua aceptado se promueve a tabla_alias
        let mut mem_x = MemoriaAprendizaje::default();
        for (ab, full) in [
            ("JPM Bosconia", "Juzgado Promiscuo Municipal de Bosconia"),
            ("JPM Curumaní", "Juzgado Promiscuo Municipal de Curumaní"),
        ] {
            let mut pred = base_aud.clone();
            pred.juzgado = ab.into();
            let mut fin = base_aud.clone();
            fin.juzgado = full.into();
            actualizar_alias_y_preferencias_en_memoria_para_defensor(
                &mut mem_x,
                &format!("{} audiencia preliminar", ab),
                &pred,
                &fin,
                &[CampoCorregido {
                    campo: "juzgado".into(),
                    valor_ia: pred.juzgado.clone(),
                    valor_usuario: fin.juzgado.clone(),
                }],
                "2025-08-20T10:00:00-05:00",
                def,
            );
        }
        // Usuario acepta sin editar la sugerencia de JPM Chimichagua
        let mut ok_ch = base_aud.clone();
        ok_ch.juzgado = "Juzgado Promiscuo Municipal de Chimichagua".into();
        actualizar_alias_y_preferencias_en_memoria_para_defensor(
            &mut mem_x,
            "JPM Chimichagua audiencia preliminar",
            &ok_ch,
            &ok_ch,
            &[],
            "2025-08-21T10:00:00-05:00",
            def,
        );
        assert!(
            mem_x
                .tabla_alias
                .iter()
                .any(|a| a.entrada_norm == "jpm chimichagua"
                    && a.canonico == "Juzgado Promiscuo Municipal de Chimichagua"),
            "Confirmar un patrón {{X}} debe consolidar el alias concreto: {:?}",
            mem_x.tabla_alias
        );

        // 4) Abreviación de tipo de 2 letras ("JO" / "J.O.") converge en 2 correcciones y entra a siglas_resueltas
        let mut mem_tipo = MemoriaAprendizaje::default();
        for ab in ["JO", "J.O."] {
            let mut pred = base_aud.clone();
            pred.tipo = ab.into();
            let mut fin = base_aud.clone();
            fin.tipo = "Audiencia de juicio oral".into();
            actualizar_alias_y_preferencias_en_memoria_para_defensor(
                &mut mem_tipo,
                &format!("{} en J4 sin novedad", ab),
                &pred,
                &fin,
                &[CampoCorregido {
                    campo: "tipo".into(),
                    valor_ia: pred.tipo.clone(),
                    valor_usuario: fin.tipo.clone(),
                }],
                "2025-08-22T10:00:00-05:00",
                def,
            );
        }
        assert_eq!(
            resolver_alias_exacto_validado_para_defensor(&mem_tipo, "tipo", "J.O.", 0.30, def)
                .as_deref(),
            Some("Audiencia de juicio oral")
        );
        let cands_jo = seleccionar_candidatos_prompt_para_defensor(
            "JO en Juzgado 1 sin novedad",
            &mem_tipo,
            &AppSettings::default(),
            &IndicePriorsExcel::default(),
            def,
        );
        assert!(
            cands_jo
                .siglas_resueltas
                .iter()
                .any(|(s, t)| s == "jo" && t == "Audiencia de juicio oral"),
            "{:?}",
            cands_jo.siglas_resueltas
        );

        // 5) Guard de calificador en resolver_alias_validado (MotorEstadisticoLocal):
        //    alias de alta confianza `j4 -> Municipal` NO debe capturar "Audiencia en J4 CTO"
        let mut mem_hi = MemoriaAprendizaje::default();
        for _ in 0..6 {
            actualizar_alias_para_defensor(
                &mut mem_hi,
                "juzgado",
                "J4",
                "Juzgado 4 Penal Municipal de Valledupar",
                true,
                "2025-08-22T10:00:00-05:00",
                def,
            );
        }
        assert_eq!(
            resolver_alias_validado_para_defensor(&mem_hi, "juzgado", "Audiencia en J4 CTO", 0.55, def),
            None
        );
        assert_eq!(
            resolver_alias_validado_para_defensor(
                &mem_hi,
                "juzgado",
                "Audiencia en J4 preparatoria",
                0.55,
                def
            )
            .as_deref(),
            Some("Juzgado 4 Penal Municipal de Valledupar")
        );
    }

    #[test]
    fn test_cero_alucinacion_juzgado_y_knn_con_vacios() {
        // 1) Nota real sin juzgado ni sigla (aun con "despacho" o "control de garantías") -> false
        assert!(!texto_contiene_indicio_juzgado(
            "55- El día 10 de noviembre de 2026, me conecté para realizar audiencia concentrada del señor JUAN PEREZ, RADICADO 200016001075202600010; el despacho estaba ocupado"
        ));
        assert!(!texto_contiene_indicio_juzgado(
            "Audiencia preliminar de control de garantias sin novedad con el señor CARLOS GOMEZ"
        ));

        // 2) Nota con mención o sigla explícita -> true
        assert!(texto_contiene_indicio_juzgado("Juzgado 3 Penal del Circuito de Valledupar"));
        assert!(texto_contiene_indicio_juzgado("Audiencia en J1PM a las 9 am"));
        assert!(texto_contiene_indicio_juzgado("Ante J3 CTO Penal"));
        assert!(texto_contiene_indicio_juzgado("Audiencia en 2 MPAL por solicitud"));
        assert!(texto_contiene_indicio_juzgado("Diligencia ante PCTO sin novedad"));
        assert!(texto_contiene_indicio_juzgado("Apelación ante el Tribunal Superior"));

        // 3) k-NN con 4 vecinos sin juzgado y 1 con "Juzgado 3 Penal del Circuito" debe devolver None
        let mut corpus = Vec::new();
        for i in 0..4 {
            let texto = format!(
                "Me conecté para realizar audiencia concentrada del señor JUAN PEREZ radicado 2000160010752026000{} sin novedad",
                i
            );
            let tokens = crate::aprendizaje::tokenizar_judicial(&texto);
            let mut salida = caso_aud(&texto, "SI", "").salida_anonimizada;
            salida.juzgado = String::new();
            corpus.push(RegistroHistorico {
                texto,
                tokens,
                salida,
                ..Default::default()
            });
        }
        let texto_con_j = "Me conecté para realizar audiencia concentrada del señor JUAN PEREZ en Juzgado 3 Penal del Circuito";
        let mut salida_j = caso_aud(texto_con_j, "SI", "").salida_anonimizada;
        salida_j.juzgado = "Juzgado 3 Penal del Circuito".into();
        corpus.push(RegistroHistorico {
            texto: texto_con_j.into(),
            tokens: crate::aprendizaje::tokenizar_judicial(texto_con_j),
            salida: salida_j,
            ..Default::default()
        });

        let knn = predecir_knn_bm25(
            "Me conecté para realizar audiencia concentrada del señor JUAN PEREZ sin novedad",
            &corpus,
            8,
        );
        assert_eq!(
            knn.juzgado, None,
            "Cuando predominan vecinos con juzgado vacío no debe heredarse juzgado minoritario"
        );

        // 4) MotorEstadisticoLocal bloquea sugerencia k-NN de juzgado si el texto no menciona juzgado
        let mut mem = MemoriaAprendizaje::default();
        for _ in 0..5 {
            mem.ejemplos_aciertos.push(EjemploPositivo {
                id: "e".into(),
                registrada: String::new(),
                proveedor: "openai".into(),
                modelo: "gpt-5-mini".into(),
                texto_anonimizado: "Audiencia concentrada del señor [PROCESADO] sin novedad".into(),
                salida_anonimizada: AudienciaInput {
                    radicado: "[PROCESADO] - [RADICADO]".into(),
                    tipo: "Audiencia concentrada".into(),
                    fecha: "10/11/2026".into(),
                    hora: "09:00".into(),
                    juzgado: "Juzgado 3 Penal del Circuito".into(),
                    realizada: "SI".into(),
                    motivo: String::new(),
                    observaciones: String::new(),
                },
                reglas_inyectadas: Vec::new(),
                defensor_clave: String::new(),
            });
        }
        let motor = MotorEstadisticoLocal::entrenar_desde_memorias(&MemoriaAprendizaje::default(), &mem);
        let pred_sin_indicio = motor.predecir_con_base_para_defensor(
            "Me conecté para realizar audiencia concentrada del señor CARLOS GOMEZ sin novedad",
            &MemoriaAprendizaje::default(),
            &mem,
            &IndicePriorsExcel::default(),
            None,
        );
        assert_eq!(pred_sin_indicio.juzgado_sugerido, None);
    }

    #[test]
    fn test_calibrador_cold_start_sin_inflacion_8x_y_mezcla_defensor() {
        let base = MemoriaAprendizaje::default();
        let mut mem = MemoriaAprendizaje::default();
        let def = "Dra. Sofía ColdStart";
        let def_clave = normalizar_clave_defensor(def);
        let aud = AudienciaInput {
            radicado: "200016001075202600321 JUAN PEREZ".into(),
            tipo: "Audiencia de juicio oral".into(),
            fecha: "15/02/2026".into(),
            hora: "09:00".into(),
            juzgado: "Juzgado 1 Penal del Circuito de Valledupar".into(),
            realizada: "SI".into(),
            motivo: String::new(),
            observaciones: "Práctica de pruebas.".into(),
        };
        let texto = "Audiencia de juicio oral 200016001075202600321 JUAN PEREZ en Juzgado 1 Penal del Circuito de Valledupar a las 09:00";

        let eval_0 = evaluar_confianza_y_suficiencia(
            &base,
            &mem,
            texto,
            &aud,
            None,
            &PreferenciasEstilo::default(),
            Some(def),
        );

        // 1 audiencia con corrección en juzgado y tipo: no debe romper el escepticismo por inflación 8x
        let corrs = vec![
            crate::aprendizaje::CampoCorregido {
                campo: "juzgado".into(),
                valor_ia: "Juzgado 2".into(),
                valor_usuario: aud.juzgado.clone(),
            },
            crate::aprendizaje::CampoCorregido {
                campo: "tipo".into(),
                valor_ia: "Otra".into(),
                valor_usuario: aud.tipo.clone(),
            },
        ];
        actualizar_calibrador_en_memoria(
            &mut mem,
            texto,
            &aud,
            &aud,
            &corrs,
            None,
            &def_clave,
            "2026-12-01T10:00:00-05:00",
            true,
        );
        let met_def = mem
            .metricas_por_defensor
            .entry(def_clave.clone())
            .or_default();
        met_def.correcciones = 1;

        let eval_1 = evaluar_confianza_y_suficiencia(
            &base,
            &mem,
            texto,
            &aud,
            None,
            &PreferenciasEstilo::default(),
            Some(def),
        );
        assert!(
            eval_1.confianza_global < 0.72,
            "Tras 1 audiencia corregida debe mantener escepticismo (<0.72), dio {:.3} (n=0 fue {:.3})",
            eval_1.confianza_global,
            eval_0.confianza_global
        );

        // Con muchas muestras en el defensor, lam_g_eff se atenúa y no suma 2x sobre el calibrador global
        mem.calibrador_confianza.muestras_confianza = 800;
        mem.calibrador_confianza.sesgo_confianza = 1.5;
        let cal_def = mem.calibradores_por_defensor.entry(def_clave.clone()).or_default();
        cal_def.muestras_confianza = 800;
        cal_def.sesgo_confianza = 1.5;
        let (_, b_blend) = combinar_pesos_calibrador(
            &PRIOR_PESOS_CONFIANZA,
            PRIOR_SESGO_CONFIANZA,
            &mem.calibrador_confianza,
            mem.calibradores_por_defensor.get(&def_clave),
            true,
        );
        assert!(
            b_blend < PRIOR_SESGO_CONFIANZA + 1.6,
            "La mezcla convexa no debe apilar 2x el sesgo global y del defensor: b_blend={:.3}",
            b_blend
        );

        // Deriva activa reduce la confianza global
        let eval_sin_drift = evaluar_confianza_y_suficiencia(
            &base,
            &mem,
            texto,
            &aud,
            None,
            &PreferenciasEstilo::default(),
            Some(def),
        );
        mem.page_hinkley_por_defensor
            .entry(def_clave)
            .or_default()
            .insert(
                "juzgado".into(),
                crate::aprendizaje::EstadoPageHinkley {
                    drift_detectado: true,
                    ..Default::default()
                },
            );
        let eval_con_drift = evaluar_confianza_y_suficiencia(
            &base,
            &mem,
            texto,
            &aud,
            None,
            &PreferenciasEstilo::default(),
            Some(def),
        );
        assert!(
            eval_con_drift.confianza_global < eval_sin_drift.confianza_global,
            "Drift en campo crítico debe moderar confianza_global ({:.3} < {:.3})",
            eval_con_drift.confianza_global,
            eval_sin_drift.confianza_global
        );
    }

    #[test]
    fn test_m1_identidad_alias_fast_decay_indicio_especifico_y_calibrador_brier() {
        // 1) Bloqueo de alias identidad (entrada == canonico)
        let mut mem = MemoriaAprendizaje::default();
        actualizar_alias_para_defensor(
            &mut mem,
            "juzgado",
            "Juzgado 1 Penal Municipal",
            "Juzgado 1 Penal Municipal",
            true,
            "2026-12-01T10:00:00Z",
            Some("Dra. Ana Prueba"),
        );
        assert!(
            mem.tabla_alias.is_empty(),
            "Alias identidad no debe guardarse en tabla_alias"
        );

        // 2) Fast-decay unificado (* 0.72) en actualizar_preferencias_en_bloque
        let mut pref = PreferenciasEstilo {
            incluir_reprogramacion_alpha: 6.0,
            incluir_reprogramacion_beta: 1.0,
            incluir_causas_secundarias_alpha: 6.0,
            incluir_causas_secundarias_beta: 1.0,
            ..Default::default()
        };
        let pred_obs = AudienciaInput {
            observaciones: "Reprogramada para: 20/12/2026; Causas secundarias: INPEC".into(),
            ..Default::default()
        };
        let fin_obs = AudienciaInput {
            observaciones: "Aplazada por Fiscalía".into(),
            ..Default::default()
        };
        actualizar_preferencias_en_bloque(&mut pref, "Aplazada", &pred_obs, &fin_obs, 1.0);
        // 6.0 * 0.72 = 4.32, beta = 2.0 -> ambos decaen respecto a 6.0 / (6.0 + 2.0) = 0.75
        assert!(
            pref.incluir_reprogramacion_alpha < 5.0,
            "Fast-decay debe aplicarse en reprogramada para: alpha={}",
            pref.incluir_reprogramacion_alpha
        );
        assert!(
            pref.incluir_causas_secundarias_alpha < 5.0,
            "Fast-decay debe aplicarse en causas secundarias: alpha={}",
            pref.incluir_causas_secundarias_alpha
        );

        // 3) Indicio específico distingue mención genérica "juzgado" vs calificador/número
        assert!(texto_contiene_indicio_juzgado("Me conecté al juzgado"));
        assert!(!texto_contiene_indicio_juzgado_especifico(
            "Me conecté al juzgado"
        ));
        assert!(texto_contiene_indicio_juzgado_especifico(
            "Me conecté al juzgado 2"
        ));
        assert!(texto_contiene_indicio_juzgado_especifico(
            "Audiencia ante el juzgado de Valledupar"
        ));

        // 4) Acumulación de Brier/ECE pre-actualización en CalibradorOnline
        let mut mem_cal = MemoriaAprendizaje::default();
        let aud = AudienciaInput {
            radicado: "200016001075202600001 JUAN PEREZ".into(),
            tipo: "Audiencia concentrada".into(),
            fecha: "10/12/2026".into(),
            hora: "09:00".into(),
            juzgado: "Juzgado 1 Penal Municipal".into(),
            realizada: "SI".into(),
            motivo: String::new(),
            observaciones: String::new(),
        };
        actualizar_calibrador_en_memoria(
            &mut mem_cal,
            "Audiencia concentrada 200016001075202600001 JUAN PEREZ en Juzgado 1 Penal Municipal 09:00",
            &aud,
            &aud,
            &[],
            None,
            "ana prueba",
            "2026-12-01T10:00:00Z",
            true,
        );
        let cal_def = &mem_cal.calibradores_por_defensor["ana prueba"];
        assert_eq!(cal_def.eval_n, 1);
        assert_eq!(cal_def.bins_count.iter().sum::<u64>(), 8);
        assert!(cal_def.sum_brier_conf >= 0.0 && cal_def.sum_brier_conf <= 8.0);
        assert!(cal_def.sum_brier_suf >= 0.0 && cal_def.sum_brier_suf <= 1.0);
    }

    #[test]
    fn test_gate2_calibrador_online_guarda_no_finitos() {
        // 1) sgd_l2_delta rechaza features no finitos sin contaminar pesos y sanea pesos previos NaN
        let mut dw = vec![f64::NAN; N_FEATS_SUFICIENCIA];
        let mut db = f64::INFINITY;
        let mut bad_feats = [0.0; N_FEATS_SUFICIENCIA];
        bad_feats[0] = f64::NAN;
        let pred_bad = sgd_l2_delta(
            &mut dw,
            &mut db,
            &PRIOR_PESOS_SUFICIENCIA,
            PRIOR_SESGO_SUFICIENCIA,
            &bad_feats,
            1.0,
            0.2,
        );
        assert!(!pred_bad.is_finite());
        assert!(db.is_finite());
        assert!(dw.iter().all(|v| v.is_finite()));

        // 2) actualizar_calibrador_en_memoria sanea y protege Brier/ECE contra NaN/Infinity
        let mut mem = MemoriaAprendizaje::default();
        mem.calibrador_confianza = CalibradorOnline {
            pesos_confianza: vec![f64::NAN; N_FEATS_CONFIANZA],
            sesgo_confianza: f64::NAN,
            pesos_suficiencia: vec![f64::INFINITY; N_FEATS_SUFICIENCIA],
            sesgo_suficiencia: f64::NEG_INFINITY,
            sum_brier_conf: f64::NAN,
            sum_brier_suf: f64::INFINITY,
            bins_pred_sum: [f64::NAN, 0.0, f64::INFINITY, 0.0, 0.0],
            bins_obs_sum: [0.0, f64::NEG_INFINITY, 0.0, 0.0, 0.0],
            bins_count: [1, 1, 1, 0, 0],
            ..Default::default()
        };
        let aud = AudienciaInput {
            radicado: "200016001075202600001 JUAN PEREZ".into(),
            tipo: "Audiencia concentrada".into(),
            fecha: "10/12/2026".into(),
            hora: "09:00".into(),
            juzgado: "Juzgado 1 Penal Municipal".into(),
            realizada: "SI".into(),
            motivo: String::new(),
            observaciones: String::new(),
        };
        actualizar_calibrador_en_memoria(
            &mut mem,
            "Audiencia concentrada 200016001075202600001 JUAN PEREZ en Juzgado 1 Penal Municipal 09:00",
            &aud,
            &aud,
            &[],
            None,
            "ana prueba",
            "2026-12-06T12:00:00Z",
            true,
        );
        let cal = &mem.calibrador_confianza;
        assert!(cal.sum_brier_conf.is_finite());
        assert!(cal.sum_brier_suf.is_finite());
        assert!(cal.sesgo_confianza.is_finite());
        assert!(cal.sesgo_suficiencia.is_finite());
        assert!(cal.pesos_confianza.iter().all(|v| v.is_finite()));
        assert!(cal.pesos_suficiencia.iter().all(|v| v.is_finite()));
        assert!(cal.bins_pred_sum.iter().all(|v| v.is_finite()));
        assert!(cal.bins_obs_sum.iter().all(|v| v.is_finite()));
        let json = serde_json::to_string(cal).unwrap();
        assert!(!json.contains("null"), "CalibradorOnline no debe serializar null: {}", json);
    }

    #[test]
    fn test_calibracion_5_niveles_y_dos_ejes_ortogonales() {
        let base = memoria_base_embebida();
        let def = "Dra. Ana Prueba";
        let def_clave = normalizar_clave_defensor(def);
        let texto_completo = "Audiencia concentrada radicado 20001 - 60 - 01075 - 2026 - 00101 - 00 PERSONA UNO el 15/10/2026 a las 09:00 en Juzgado 1 Penal Municipal, se realizó sin novedad.";
        let aud_completa = AudienciaInput {
            radicado: "PERSONA UNO - 200016001075202600101".into(),
            tipo: "Audiencia concentrada".into(),
            fecha: "15/10/2026".into(),
            hora: "09:00".into(),
            juzgado: "Juzgado 1 Penal Municipal".into(),
            realizada: "SI".into(),
            motivo: String::new(),
            observaciones: String::new(),
        };
        let pred_limpia = PrediccionLocalResumen {
            confianza_llm: 0.96,
            ..Default::default()
        };
        let verif_limpia = VerificacionExtraccion {
            hubo_autoverificacion: false,
            autoverificacion_cambio: false,
            tipo_en_catalogo: true,
            juzgado_en_catalogo_o_alias: true,
            juzgado_tiene_sigla_ambigua_sin_resolver: false,
            texto_indicio_tipo: true,
            texto_indicio_juzgado_especifico: true,
            texto_indicio_fecha: true,
            texto_indicio_hora: true,
        };

        // 1) Cold-start (0 muestras) nunca alcanza 100% y queda < 0.75
        let mem_frio = MemoriaAprendizaje::default();
        let eval_frio = evaluar_confianza_y_suficiencia_con_verif(
            base,
            &mem_frio,
            texto_completo,
            &aud_completa,
            Some(&pred_limpia),
            &PreferenciasEstilo::default(),
            Some(def),
            Some(&verif_limpia),
        );
        assert!(!eval_frio.verificado_100);
        assert!(eval_frio.confianza_global < 0.75, "frio={:.3}", eval_frio.confianza_global);
        assert_eq!(eval_frio.banda_confianza, "baja_seguridad");

        // 2) Defensor con >= 15 aciertos y >= 90% precisión alcanza 100% exacto (SI con motivo y obs vacíos, CUI 21 vs 23 "00")
        let mut mem_exp = MemoriaAprendizaje::default();
        mem_exp.metricas_por_defensor.insert(
            def_clave.clone(),
            crate::aprendizaje::MetricasDefensor {
                nombre_mostrar: def.into(),
                aciertos: 18,
                correcciones: 1,
                por_campo: Default::default(),
            },
        );
        let eval_100 = evaluar_confianza_y_suficiencia_con_verif(
            base,
            &mem_exp,
            texto_completo,
            &aud_completa,
            Some(&pred_limpia),
            &PreferenciasEstilo::default(),
            Some(def),
            Some(&verif_limpia),
        );
        assert!(eval_100.verificado_100, "razones={:?}", eval_100.razones_incertidumbre);
        assert_eq!(eval_100.confianza_global, 1.0);
        assert_eq!(eval_100.banda_confianza, "verificado_100");
        assert!(eval_100.razones_incertidumbre.is_empty());

        // 3) Ortogonalidad Eje 1 vs Eje 2:
        // (a) Campos opcionales (juzgado, hora, fecha, tipo) genuinamente AUSENTES en texto -> NO bloquean 100%
        let texto_sin_opcionales =
            "Audiencia del procesado PERSONA UNO CUI 200016001075202600101 se realizó sin novedad.";
        let aud_sin_opcionales = AudienciaInput {
            radicado: "PERSONA UNO - 200016001075202600101".into(),
            tipo: String::new(),
            fecha: String::new(),
            hora: String::new(),
            juzgado: String::new(),
            realizada: "SI".into(),
            motivo: String::new(),
            observaciones: String::new(),
        };
        let verif_sin_opcionales = VerificacionExtraccion {
            texto_indicio_tipo: false,
            texto_indicio_juzgado_especifico: false,
            texto_indicio_fecha: false,
            texto_indicio_hora: false,
            ..Default::default()
        };
        // Incluso aunque Eje 1 tenga modo "exigir" en hora (prob_subible <= 0.25), Eje 2 sigue siendo 100% fiel
        let mut mem_exige = mem_exp.clone();
        mem_exige
            .perfil_completitud_defensor
            .entry(def_clave.clone())
            .or_default()
            .insert(
                "hora".into(),
                crate::aprendizaje::PerfilCompletitudCampo {
                    modo_usuario: "exigir".into(),
                    ..Default::default()
                },
            );
        let eval_ort = evaluar_confianza_y_suficiencia_con_verif(
            base,
            &mem_exige,
            texto_sin_opcionales,
            &aud_sin_opcionales,
            Some(&pred_limpia),
            &PreferenciasEstilo::default(),
            Some(def),
            Some(&verif_sin_opcionales),
        );
        assert_eq!(eval_ort.banda_triaje, "falta_info_segura");
        assert!(eval_ort.prob_subible <= 0.25);
        assert!(
            eval_ort.verificado_100,
            "Eje 2 debe ser 100% fiel si los datos ausentes no estaban en texto: {:?}",
            eval_ort.razones_incertidumbre
        );
        assert_eq!(eval_ort.banda_confianza, "verificado_100");

        // (b) Timestamp de encabezado WhatsApp NO debe disparar omisión falsa de fecha u hora
        let texto_wa_sin_hora =
            "[10:05 PM, 11/30/2026] Remitente: Audiencia del procesado PERSONA UNO CUI 200016001075202600101 se realizó sin novedad.";
        assert!(!texto_contiene_indicio_fecha(texto_wa_sin_hora));
        assert!(!texto_contiene_indicio_hora(texto_wa_sin_hora));
        let eval_wa = evaluar_confianza_y_suficiencia_con_verif(
            base,
            &mem_exp,
            texto_wa_sin_hora,
            &aud_sin_opcionales,
            Some(&pred_limpia),
            &PreferenciasEstilo::default(),
            Some(def),
            None,
        );
        assert!(
            eval_wa.verificado_100,
            "Header WhatsApp no debe marcar fecha/hora omitida: {:?}",
            eval_wa.razones_incertidumbre
        );

        // (c) Si juzgado o fecha SÍ estaban en el texto y fueron omitidos -> baja de 100% con razón explícita
        let verif_juz_omitido = VerificacionExtraccion {
            texto_indicio_juzgado_especifico: true,
            ..verif_sin_opcionales.clone()
        };
        let eval_juz_omit = evaluar_confianza_y_suficiencia_con_verif(
            base,
            &mem_exp,
            "Audiencia de PERSONA UNO CUI 200016001075202600101 en Juzgado 4 Penal se realizó.",
            &aud_sin_opcionales,
            Some(&pred_limpia),
            &PreferenciasEstilo::default(),
            Some(def),
            Some(&verif_juz_omitido),
        );
        assert!(!eval_juz_omit.verificado_100);
        assert!(eval_juz_omit.confianza_global <= 0.94);
        assert!(eval_juz_omit
            .razones_incertidumbre
            .iter()
            .any(|r| r.contains("juzgado específico")));

        // 4) Techos por banda:
        // - Radicado con dígitos inventados no en texto -> <= 0.84
        let mut aud_aluc = aud_completa.clone();
        aud_aluc.radicado = "PERSONA UNO - 999999999999999999999".into();
        let eval_aluc = evaluar_confianza_y_suficiencia_con_verif(
            base,
            &mem_exp,
            texto_completo,
            &aud_aluc,
            Some(&pred_limpia),
            &PreferenciasEstilo::default(),
            Some(def),
            Some(&verif_limpia),
        );
        assert!(!eval_aluc.verificado_100);
        assert!(eval_aluc.confianza_global <= 0.84);

        // - Radicado solo con nombre cuando texto sí tenía CUI -> <= 0.89
        let mut aud_solo_nom = aud_completa.clone();
        aud_solo_nom.radicado = "PERSONA UNO".into();
        let eval_omit_cui = evaluar_confianza_y_suficiencia_con_verif(
            base,
            &mem_exp,
            texto_completo,
            &aud_solo_nom,
            Some(&pred_limpia),
            &PreferenciasEstilo::default(),
            Some(def),
            Some(&verif_limpia),
        );
        assert!(!eval_omit_cui.verificado_100);
        assert!(eval_omit_cui.confianza_global <= 0.89);

        // - Radicado solo con nombre cuando texto NO tenía dígitos -> seguro_95 (<= 0.98)
        let texto_solo_nombre = "Audiencia concentrada PERSONA UNO el 15/10/2026 a las 09:00 en Juzgado 1 Penal Municipal se realizó sin novedad.";
        let eval_nom_ok = evaluar_confianza_y_suficiencia_con_verif(
            base,
            &mem_exp,
            texto_solo_nombre,
            &aud_solo_nom,
            Some(&pred_limpia),
            &PreferenciasEstilo::default(),
            Some(def),
            Some(&verif_limpia),
        );
        assert!(!eval_nom_ok.verificado_100);
        assert!(eval_nom_ok.confianza_global <= 0.98);
        assert!(eval_nom_ok.confianza_global >= 0.90);

        // - Autoverificación modificó campos -> <= 0.94; solo verificó sin cambiar -> <= 0.98
        let verif_cambio = VerificacionExtraccion {
            hubo_autoverificacion: true,
            autoverificacion_cambio: true,
            ..verif_limpia.clone()
        };
        let eval_cambio = evaluar_confianza_y_suficiencia_con_verif(
            base,
            &mem_exp,
            texto_completo,
            &aud_completa,
            Some(&pred_limpia),
            &PreferenciasEstilo::default(),
            Some(def),
            Some(&verif_cambio),
        );
        assert!(!eval_cambio.verificado_100);
        assert!(eval_cambio.confianza_global <= 0.94);

        let verif_sin_cambio = VerificacionExtraccion {
            hubo_autoverificacion: true,
            autoverificacion_cambio: false,
            ..verif_limpia.clone()
        };
        let eval_sin_cambio = evaluar_confianza_y_suficiencia_con_verif(
            base,
            &mem_exp,
            texto_completo,
            &aud_completa,
            Some(&pred_limpia),
            &PreferenciasEstilo::default(),
            Some(def),
            Some(&verif_sin_cambio),
        );
        assert!(!eval_sin_cambio.verificado_100);
        assert!(eval_sin_cambio.confianza_global <= 0.98);

        // - Marcador de borrador -> <= 0.74 (baja_seguridad)
        let eval_borrador = evaluar_confianza_y_suficiencia_con_verif(
            base,
            &mem_exp,
            "Audiencia concentrada 200016001075202600101 PERSONA UNO 15/10/2026 09:00 Juzgado 1 Penal Municipal pendiente por confirmar",
            &aud_completa,
            Some(&pred_limpia),
            &PreferenciasEstilo::default(),
            Some(def),
            Some(&verif_limpia),
        );
        assert!(!eval_borrador.verificado_100);
        assert!(eval_borrador.confianza_global <= 0.74);
        assert_eq!(eval_borrador.banda_confianza, "baja_seguridad");

        // 5) Regresiones Gate 2:
        // - Defecto 1A: dígitos de fecha/hora/WhatsApp en fuente SIN radicado NO verifican "15102026" ni "2026"
        let texto_wa_sin_rad = "Caso: [10:05 PM, 11/30/2026] Remitente: Audiencia concentrada PERSONA UNO el 15/10/2026 a las 09:00 en Juzgado 1 Penal Municipal se realizó sin novedad.";
        let mut aud_fecha_aluc = aud_completa.clone();
        aud_fecha_aluc.radicado = "PERSONA UNO - 15102026".into();
        let eval_fecha_aluc = evaluar_confianza_y_suficiencia_con_verif(
            base,
            &mem_exp,
            texto_wa_sin_rad,
            &aud_fecha_aluc,
            Some(&pred_limpia),
            &PreferenciasEstilo::default(),
            Some(def),
            Some(&verif_limpia),
        );
        assert!(!eval_fecha_aluc.verificado_100);
        assert!(eval_fecha_aluc.confianza_global <= 0.84);

        let mut aud_anio_aluc = aud_completa.clone();
        aud_anio_aluc.radicado = "PERSONA UNO - 2026".into();
        let eval_anio_aluc = evaluar_confianza_y_suficiencia_con_verif(
            base,
            &mem_exp,
            texto_wa_sin_rad,
            &aud_anio_aluc,
            Some(&pred_limpia),
            &PreferenciasEstilo::default(),
            Some(def),
            Some(&verif_limpia),
        );
        assert!(!eval_anio_aluc.verificado_100);
        assert!(eval_anio_aluc.confianza_global <= 0.84);

        // - Defecto 1B: dígitos extra alucinados junto a un CUI válido bloquean 100% y caen a <= 0.84
        let mut aud_extra_dig = aud_completa.clone();
        aud_extra_dig.radicado = "200016001075202600101 9999".into();
        let eval_extra_dig = evaluar_confianza_y_suficiencia_con_verif(
            base,
            &mem_exp,
            texto_completo,
            &aud_extra_dig,
            Some(&pred_limpia),
            &PreferenciasEstilo::default(),
            Some(def),
            Some(&verif_limpia),
        );
        assert!(!eval_extra_dig.verificado_100);
        assert!(eval_extra_dig.confianza_global <= 0.84);

        // - Defecto 2: realizada == "SI" con motivo diligenciado bloquea 100% y acota <= 0.72
        let mut aud_si_con_motivo = aud_completa.clone();
        aud_si_con_motivo.realizada = "SI".into();
        aud_si_con_motivo.motivo = "Fiscalía".into();
        let eval_si_con_motivo = evaluar_confianza_y_suficiencia_con_verif(
            base,
            &mem_exp,
            texto_completo,
            &aud_si_con_motivo,
            Some(&pred_limpia),
            &PreferenciasEstilo::default(),
            Some(def),
            Some(&verif_limpia),
        );
        assert!(!eval_si_con_motivo.verificado_100);
        assert!(eval_si_con_motivo.confianza_global <= 0.72);
        assert!(eval_si_con_motivo
            .razones_incertidumbre
            .iter()
            .any(|r| r.contains("Motivo diligenciado aunque la audiencia sí se realizó")));

        // - Defecto 4: encabezados de WhatsApp concatenados en mitad de línea no contaminan indicios de fecha/hora
        let msg_wa_mid = "Caso: [10:05 PM, 11/30/2026] Remitente: Audiencia realizada sin novedad.";
        assert!(!texto_contiene_indicio_hora(msg_wa_mid));
        assert!(!texto_contiene_indicio_fecha(msg_wa_mid));
        assert!(texto_contiene_indicio_hora(
            "Caso: [10:05 PM, 11/30/2026] Remitente: Audiencia realizada a las 14:30."
        ));
    }
}
