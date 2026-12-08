use std::fs;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::time::Duration;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;

use lokus_audiencias_lib::aprendizaje::{
    cargar_memoria_en, exportar_aprendizaje_en, gestionar_criterio_ia_en,
    obtener_diagnostico_aprendizaje_en, registrar_confirmacion_duplicado_en,
    registrar_resultado_con_rl_en, seleccionar_contexto_detallado_para_defensor,
    AliasEstadistico, MemoriaAprendizaje, PrediccionLocalResumen, PreferenciasEstilo,
    ReglaAprendida, NOMBRE_ARCHIVO_MEMORIA,
};
use lokus_audiencias_lib::config::AppSettings;
use lokus_audiencias_lib::estadistica_ia::{
    evaluar_confianza_y_suficiencia_con_verif, VerificacionExtraccion,
};
use lokus_audiencias_lib::excel::{
    calcular_estadisticas_en, cargar_o_inicializar_priors_en, crear_carpeta_con_color_en,
    listar_archivos_en, obtener_capacidad_planilla_en, top_juzgados_frecuentes_defensor,
    NOMBRE_INDICE_PRIORS,
};
use lokus_audiencias_lib::instancia_unica::{acquire_lock_in, InstanceLockError};
use lokus_audiencias_lib::masivo::{
    confirmar_duplicado_caso_masivo_en, deshacer_envio_masivo_en,
    editar_recien_enviado_masivo_en, enviar_caso_masivo_en, preparar_lote_masivo_en,
    rechazar_caso_masivo_en, LoteMasivo,
};
use lokus_audiencias_lib::models::{
    extraer_numeros_radicado, mapear_motivo_a_indice, normalizar_clave_defensor,
    son_radicados_equivalentes, validar_audiencia, AudienciaInput, IndicePriorsExcel,
    MOTIVOS_LABELS,
};
use lokus_audiencias_lib::paquete::{
    decodificar_paquete_b64, exportar_paquete_completo_con_ia_en, importar_paquete_completo_en,
    inspeccionar_importacion_con_ia_en,
};
use lokus_audiencias_lib::patrones_abreviacion::{
    inducir_patrones_abreviacion_para_defensor, resolver_abreviaciones_y_patrones_en_texto,
};
use lokus_audiencias_lib::uso_catalogos::NOMBRE_ARCHIVO_USO;

const PLANTILLA_BYTES: &[u8] = include_bytes!("../../templates/plantilla_audiencias.xlsx");
static TEST_SEQ: AtomicU64 = AtomicU64::new(1);

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(nombre: &str) -> Self {
        let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "lokus_flujo_prod_{}_{}_{}",
            nombre,
            std::process::id(),
            seq
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("crear directorio temporal de prueba");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn escribir_planilla_sintetica(ruta: &Path, defensor: &str, audiencias: &[AudienciaInput]) {
    if let Some(parent) = ruta.parent() {
        fs::create_dir_all(parent).expect("crear carpeta padre de planilla sintética");
    }
    fs::write(ruta, PLANTILLA_BYTES).expect("copiar plantilla embebida en directorio temporal");
    let mut book = umya_spreadsheet::reader::xlsx::read(ruta)
        .expect("leer plantilla copiada sin modificar la original");
    let ws = book.get_sheet_mut(&0).expect("hoja principal de plantilla");
    ws.get_cell_mut((2, 8))
        .set_value_string(format!("DEFENSOR PÚBLICO: {}", defensor));

    let mut total_si: u32 = 0;
    let mut total_no: u32 = 0;
    let mut totales_motivos = [0u32; 8];

    for (idx, aud) in audiencias.iter().enumerate() {
        let row = 11 + idx as u32;
        ws.get_cell_mut((1, row)).set_value_number((idx + 1) as u32);
        ws.get_cell_mut((2, row)).set_value_string(aud.radicado.trim());
        ws.get_cell_mut((3, row)).set_value_string(aud.tipo.trim());
        ws.get_cell_mut((4, row)).set_value_string(aud.fecha.trim());
        ws.get_cell_mut((5, row)).set_value_string(aud.hora.trim());
        ws.get_cell_mut((6, row)).set_value_string(aud.juzgado.trim());

        if aud.realizada.trim().eq_ignore_ascii_case("SI") {
            ws.get_cell_mut((7, row)).set_value_string("SI");
            total_si += 1;
        } else if aud.realizada.trim().eq_ignore_ascii_case("NO") {
            ws.get_cell_mut((8, row)).set_value_string("NO");
            total_no += 1;
            if let Some(m_idx) = mapear_motivo_a_indice(&aud.motivo) {
                ws.get_cell_mut((9 + m_idx as u32, row))
                    .set_value_string(MOTIVOS_LABELS[m_idx]);
                totales_motivos[m_idx] += 1;
            }
        }
        if !aud.observaciones.trim().is_empty() {
            ws.get_cell_mut((17, row))
                .set_value_string(aud.observaciones.trim());
        }
    }

    ws.get_cell_mut((7, 111)).set_value_number(total_si);
    for (i, &cnt) in totales_motivos.iter().enumerate() {
        ws.get_cell_mut((9 + i as u32, 111)).set_value_number(cnt);
    }
    ws.get_cell_mut((17, 111)).set_value_number(total_no);

    umya_spreadsheet::writer::xlsx::write(&book, ruta).expect("escribir planilla sintética");
}

fn audiencia_sintetica(
    radicado: &str,
    tipo: &str,
    fecha: &str,
    hora: &str,
    juzgado: &str,
    realizada: &str,
    motivo: &str,
    observaciones: &str,
) -> AudienciaInput {
    AudienciaInput {
        radicado: radicado.to_string(),
        tipo: tipo.to_string(),
        fecha: fecha.to_string(),
        hora: hora.to_string(),
        juzgado: juzgado.to_string(),
        realizada: realizada.to_string(),
        motivo: motivo.to_string(),
        observaciones: observaciones.to_string(),
    }
}

#[test]
fn test_flujo_produccion_excel_priors_y_portabilidad_sin_pii() {
    // 1) Validación de modelo y mapeo exacto de los 8 motivos (columnas I..P -> 0..8)
    let motivos_esperados = [
        ("Juez", 0),
        ("Fiscalía", 1),
        ("Usuario", 2),
        ("INPEC", 3),
        ("Víctima", 4),
        ("ICBF", 5),
        ("Defensor Confianza", 6),
        ("Defensor Público", 7),
    ];
    for (etiqueta, idx) in motivos_esperados {
        assert_eq!(
            mapear_motivo_a_indice(etiqueta),
            Some(idx),
            "motivo '{}' debe mapear al índice {}",
            etiqueta,
            idx
        );
    }
    assert_eq!(mapear_motivo_a_indice(""), None);
    assert_eq!(mapear_motivo_a_indice("Otro motivo inexistente"), None);

    let aud1 = audiencia_sintetica(
        "PERSONA UNO - 200016001075202600101",
        "Audiencia de imputación",
        "14/02/2026",
        "09:00",
        "Juzgado 2 Penal Municipal de Valledupar",
        "SI",
        "",
        "Instalada y realizada sin novedad.",
    );
    let aud2 = audiencia_sintetica(
        "PERSONA DOS - 200016001075202600102",
        "Audiencia preparatoria",
        "15/02/2026",
        "14:30",
        "Juzgado 2 Penal Municipal de Valledupar",
        "NO",
        "Fiscalía",
        "Aplazada por inasistencia del ente acusador.",
    );
    assert!(validar_audiencia(&aud1, false).is_ok());
    assert!(validar_audiencia(&aud2, false).is_ok());

    let mut aud_invalida = aud2.clone();
    aud_invalida.motivo = "".into();
    assert!(
        validar_audiencia(&aud_invalida, false).is_err(),
        "realizada=NO sin motivo debe fallar validación"
    );
    aud_invalida.motivo = "Fiscalía".into();
    aud_invalida.fecha = "31/02/2026".into();
    assert!(
        validar_audiencia(&aud_invalida, false).is_err(),
        "fecha calendario imposible debe fallar validación"
    );

    // 2) Construcción de workspace aislado en Equipo A con carpeta, Excel sintético, priors y memoria IA
    let eq_a = TempDirGuard::new("equipo_a");
    let descargas = TempDirGuard::new("descargas");
    let eq_b = TempDirGuard::new("equipo_b");
    let cfg_a = TempDirGuard::new("cfg_a");
    let cfg_b = TempDirGuard::new("cfg_b");

    let carpeta_rel = crear_carpeta_con_color_en(eq_a.path(), "2026/Febrero", Some("azul"))
        .expect("crear subcarpeta con color");
    assert_eq!(carpeta_rel, "2026/Febrero");
    crear_carpeta_con_color_en(eq_a.path(), "2026/ArchivoVacio", None)
        .expect("crear carpeta vacía");

    let planilla_a = eq_a.path().join("2026/Febrero/audiencias_feb.xlsx");
    let defensora = "Dra. Sofía Sintética";
    escribir_planilla_sintetica(&planilla_a, defensora, &[aud1.clone(), aud2.clone()]);

    let archivos_a = listar_archivos_en(eq_a.path()).expect("listar planillas equipo A");
    assert_eq!(archivos_a, vec!["2026/Febrero/audiencias_feb.xlsx"]);

    let cap = obtener_capacidad_planilla_en(&planilla_a).expect("capacidad de planilla");
    assert_eq!(cap.registros_actuales, 2);
    assert_eq!(cap.capacidad_maxima, 100);
    assert_eq!(cap.disponibles, 98);

    let stats_a =
        calcular_estadisticas_en(eq_a.path(), None, None, None, None).expect("estadísticas A");
    assert_eq!(stats_a.total_audiencias, 2);
    assert_eq!(stats_a.total_si, 1);
    assert_eq!(stats_a.total_no, 1);
    assert_eq!(stats_a.totales_motivos[1], 1); // Fiscalía

    let priors_a = cargar_o_inicializar_priors_en(eq_a.path());
    assert!(eq_a.path().join(NOMBRE_INDICE_PRIORS).exists());
    assert_eq!(priors_a.total_registros, 2);
    assert_eq!(priors_a.realizada_si, 1);
    assert_eq!(priors_a.realizada_no, 1);
    assert!(priors_a
        .procesos_por_numero
        .contains_key("200016001075202600101"));
    let top_juz = top_juzgados_frecuentes_defensor(&priors_a, defensora, 5);
    assert_eq!(
        top_juz.first().map(|(j, c)| (j.as_str(), *c)),
        Some(("Juzgado 2 Penal Municipal de Valledupar", 2))
    );

    // Registrar evento sintético de IA en Equipo A
    let mem_a_path = cfg_a.path().join(NOMBRE_ARCHIVO_MEMORIA);
    let mut aud2_pred = aud2.clone();
    aud2_pred.motivo = "Usuario".into();
    registrar_resultado_con_rl_en(
        &mem_a_path,
        "Audiencia preparatoria de PERSONA DOS 200016001075202600102 a las 2:30 PM no se realizó por fiscalía",
        &aud2_pred,
        &aud2,
        "openai",
        "gpt-5-mini",
        &[],
        Some(defensora),
        None,
        None,
        &[],
        Some("Cuando el texto indique inasistencia fiscal marcar Fiscalía"),
    )
    .expect("registrar resultado IA en equipo A");

    let mut settings_a = AppSettings::default();
    settings_a.openai_api_key = "sk-SINTETICA-NO-EXPORTAR-9999".into();
    settings_a.gemini_api_key = "AIzaSINTETICA_NO_EXPORTAR".into();
    settings_a.defensores = vec![defensora.into()];
    settings_a.juzgados = vec!["Juzgado 2 Penal Municipal de Valledupar".into()];

    let uso_a_path = cfg_a.path().join(NOMBRE_ARCHIVO_USO);
    let ruta_lokus = exportar_paquete_completo_con_ia_en(
        eq_a.path(),
        descargas.path(),
        &settings_a,
        "completo",
        Some(&uso_a_path),
        Some(&mem_a_path),
    )
    .expect("exportar paquete .lokus completo");
    assert!(ruta_lokus.ends_with(".lokus"));

    let b64 = BASE64.encode(fs::read(&ruta_lokus).expect("leer archivo .lokus"));
    let paq = decodificar_paquete_b64(&b64).expect("decodificar paquete .lokus");
    let json_paq = serde_json::to_string(&paq).expect("serializar paquete para auditoría");
    assert!(
        !json_paq.contains("sk-SINTETICA-NO-EXPORTAR-9999"),
        "el respaldo .lokus nunca debe incluir API key de OpenAI"
    );
    assert!(
        !json_paq.contains("AIzaSINTETICA_NO_EXPORTAR"),
        "el respaldo .lokus nunca debe incluir API key de Gemini"
    );
    assert!(
        paq.aprendizaje_ia.is_some(),
        "el respaldo completo debe transportar aprendizaje_ia cuando hay actividad"
    );

    // Exportación técnica anónima (exportar_aprendizaje_en) debe anonimizar radicados y nombres
    let ruta_exp_ia = exportar_aprendizaje_en(&mem_a_path, descargas.path())
        .expect("exportar reporte técnico anónimo de aprendizaje");
    let json_exp_ia = fs::read_to_string(&ruta_exp_ia).expect("leer exportación anónima de IA");
    assert!(
        !json_exp_ia.contains("200016001075202600102"),
        "la exportación anónima de IA no debe exponer radicados"
    );
    assert!(
        !json_exp_ia.contains("PERSONA DOS"),
        "la exportación anónima de IA no debe exponer nombres de procesados"
    );
    assert!(
        json_exp_ia.contains("[RADICADO]"),
        "la exportación anónima de IA debe contener tokens [RADICADO]"
    );

    // 3) Inspección e importación en Equipo B sin PII y verificando idempotencia
    let mem_b_path = cfg_b.path().join(NOMBRE_ARCHIVO_MEMORIA);
    let uso_b_path = cfg_b.path().join(NOMBRE_ARCHIVO_USO);
    let insp = inspeccionar_importacion_con_ia_en(eq_b.path(), Some(&mem_b_path), &b64)
        .expect("inspeccionar importación en equipo B");
    assert_eq!(insp.tipo_paquete, "completo");
    assert_eq!(insp.planillas_nuevas, 1);
    assert!(insp.trae_aprendizaje_ia);
    assert!(!insp.ia_ya_sincronizada);

    let mut settings_b = AppSettings::default();
    settings_b.openai_api_key = "sk-LOCAL-EQUIPO-B".into();

    let res_imp = importar_paquete_completo_en(
        eq_b.path(),
        &b64,
        "omitir",
        true,
        Some(&mut settings_b),
        Some(&uso_b_path),
        Some(&mem_b_path),
    )
    .expect("importar paquete .lokus en equipo B");
    assert_eq!(res_imp.planillas_importadas, 1);
    assert!(res_imp.ia_fusionada);
    assert!(eq_b.path().join("2026/Febrero/audiencias_feb.xlsx").exists());
    assert!(eq_b.path().join("2026/ArchivoVacio").is_dir());
    assert_eq!(settings_b.openai_api_key, "sk-LOCAL-EQUIPO-B");
    assert!(settings_b.defensores.iter().any(|d| d == defensora));

    // Reimportar idempotente en modo "omitir"
    let insp2 = inspeccionar_importacion_con_ia_en(eq_b.path(), Some(&mem_b_path), &b64)
        .expect("re-inspección idempotente");
    assert_eq!(insp2.planillas_nuevas, 0);
    assert!(insp2.ia_ya_sincronizada);
    let res_imp2 = importar_paquete_completo_en(
        eq_b.path(),
        &b64,
        "omitir",
        false,
        None,
        Some(&uso_b_path),
        Some(&mem_b_path),
    )
    .expect("re-importación idempotente");
    assert_eq!(res_imp2.planillas_importadas, 0);
    assert_eq!(res_imp2.planillas_omitidas, 1);

    let stats_b =
        calcular_estadisticas_en(eq_b.path(), None, None, None, None).expect("estadísticas B");
    assert_eq!(stats_b.total_audiencias, 2);
    assert_eq!(stats_b.total_si, 1);
    assert_eq!(stats_b.total_no, 1);
    assert_eq!(stats_b.totales_motivos[1], 1);

    let priors_b = cargar_o_inicializar_priors_en(eq_b.path());
    assert_eq!(priors_b.total_registros, 2);
    assert_eq!(
        priors_b.grafo.defensor_a_juzgados,
        priors_a.grafo.defensor_a_juzgados
    );
}

#[test]
fn test_flujo_produccion_instancia_unica_lock() {
    let dir = TempDirGuard::new("instancia_unica");
    let lock_file = dir.path().join(".lokus.instance.lock");

    // 1) Adquirir bloqueo inicial y verificar segundo intento bloqueado + callback de enfoque
    let focus_hits = Arc::new(AtomicUsize::new(0));
    let focus_hits_bg = Arc::clone(&focus_hits);
    let guard1 = acquire_lock_in(dir.path(), move || {
        focus_hits_bg.fetch_add(1, Ordering::SeqCst);
    })
    .expect("primera instancia debe adquirir el bloqueo");
    assert!(lock_file.exists());

    let err = match acquire_lock_in(dir.path(), || {}) {
        Ok(_) => panic!("segunda instancia simultánea debe ser rechazada"),
        Err(e) => e,
    };
    assert!(
        matches!(err, InstanceLockError::AlreadyRunning(_)),
        "esperado AlreadyRunning, obtuvo: {:?}",
        err
    );
    assert_eq!(focus_hits.load(Ordering::SeqCst), 1);

    // 2) Liberar limpiamente en Drop y re-adquirir
    drop(guard1);
    assert!(!lock_file.exists(), "Drop debe eliminar el archivo de bloqueo");

    // 3) Recuperación ante bloqueo obsoleto (puerto cerrado tras caída previa)
    let ephem = TcpListener::bind("127.0.0.1:0").expect("reservar puerto efímero");
    let dead_port = ephem.local_addr().unwrap().port();
    drop(ephem);
    fs::write(
        &lock_file,
        format!(r#"{{"pid":999999,"port":{}}}"#, dead_port),
    )
    .expect("escribir lock obsoleto");

    let guard2 = acquire_lock_in(dir.path(), || {})
        .expect("debe recuperarse automáticamente de lock obsoleto");
    drop(guard2);
    assert!(!lock_file.exists());

    // 4) Recuperación ante bloqueo corrupto
    fs::write(&lock_file, "{corrupt-lock-json").expect("escribir lock corrupto");
    let guard3 = acquire_lock_in(dir.path(), || {})
        .expect("debe recuperarse automáticamente de lock corrupto");
    drop(guard3);
    assert!(!lock_file.exists());
}

fn ejecutar_ronda_concurrencia_instancia(dir: &Path, num_threads: usize) {
    let barrier = Arc::new(Barrier::new(num_threads));
    let mut handles = Vec::with_capacity(num_threads);

    for _ in 0..num_threads {
        let b = Arc::clone(&barrier);
        let dir_path = dir.to_path_buf();
        handles.push(std::thread::spawn(move || {
            b.wait();
            acquire_lock_in(&dir_path, || {})
        }));
    }

    let mut guards = Vec::new();
    let mut ok = 0usize;
    let mut already_running = 0usize;
    let mut io_err = 0usize;

    for h in handles {
        match h.join().expect("hilo de concurrencia no debe entrar en panic") {
            Ok(guard) => {
                ok += 1;
                guards.push(guard);
            }
            Err(InstanceLockError::AlreadyRunning(_)) => {
                already_running += 1;
            }
            Err(InstanceLockError::Io(e)) => {
                eprintln!("Error IO inesperado en contención: {}", e);
                io_err += 1;
            }
        }
    }

    assert_eq!(ok, 1, "exactamente un hilo debe ganar el bloqueo");
    assert_eq!(
        already_running,
        num_threads - 1,
        "los demás hilos deben recibir AlreadyRunning"
    );
    assert_eq!(io_err, 0, "no debe haber errores IO por contención");

    drop(guards);
    assert!(
        !dir.join(".lokus.instance.lock").exists(),
        "Drop del ganador debe limpiar el archivo de bloqueo"
    );
}

#[test]
fn test_flujo_produccion_instancia_unica_concurrencia_barrera() {
    const THREADS: usize = 8;
    const ROUNDS: usize = 5;

    // Fase 1: directorio limpio (múltiples rondas con 8 hilos sincronizados en Barrier)
    for round in 0..ROUNDS {
        let dir = TempDirGuard::new(&format!("conc_fresh_{}", round));
        ejecutar_ronda_concurrencia_instancia(dir.path(), THREADS);
    }

    // Fase 2: archivo de bloqueo obsoleto con puerto muerto preexistente
    for round in 0..ROUNDS {
        let dir = TempDirGuard::new(&format!("conc_stale_{}", round));
        let ephem = TcpListener::bind("127.0.0.1:0").expect("reservar puerto efímero");
        let dead_port = ephem.local_addr().unwrap().port();
        drop(ephem);

        fs::write(
            dir.path().join(".lokus.instance.lock"),
            format!(r#"{{"pid":999999,"port":{},"nonce":77}}"#, dead_port),
        )
        .expect("escribir lock obsoleto preexistente");

        ejecutar_ronda_concurrencia_instancia(dir.path(), THREADS);
    }
}

#[test]
fn test_flujo_produccion_instancia_unica_soporta_payload_tcp_sobredimensionado() {
    let dir = TempDirGuard::new("instancia_tcp_oversized");
    let lock_file = dir.path().join(".lokus.instance.lock");

    let focus_hits = Arc::new(AtomicUsize::new(0));
    let focus_hits_bg = Arc::clone(&focus_hits);
    let guard = acquire_lock_in(dir.path(), move || {
        focus_hits_bg.fetch_add(1, Ordering::SeqCst);
    })
    .expect("primera instancia debe adquirir el bloqueo");

    let raw = fs::read_to_string(&lock_file).expect("leer payload del lock");
    let json: serde_json::Value = serde_json::from_str(&raw).expect("parsear JSON del lock");
    let port = json["port"].as_u64().expect("puerto válido en lock") as u16;
    assert!(port > 0);

    // Enviar >8 KB sin '\n' al puerto TCP de enfoque
    {
        let mut stream =
            TcpStream::connect(("127.0.0.1", port)).expect("conectar al listener local");
        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let payload = vec![b'A'; 16 * 1024];
        let _ = stream.write_all(&payload);
        let _ = stream.flush();
        let _ = stream.shutdown(Shutdown::Write);
        let mut sink = [0u8; 64];
        let _ = stream.read(&mut sink);
    }

    assert_eq!(
        focus_hits.load(Ordering::SeqCst),
        0,
        "el payload sobredimensionado sin PING_FOCUS no debe activar enfoque"
    );

    // El listener debe seguir vivo y bloquear limpiamente una segunda instancia
    let err = match acquire_lock_in(dir.path(), || {}) {
        Ok(_) => panic!("el listener debe sobrevivir y bloquear la segunda instancia"),
        Err(e) => e,
    };
    assert!(
        matches!(err, InstanceLockError::AlreadyRunning(_)),
        "esperado AlreadyRunning tras payload TCP grande, obtuvo: {:?}",
        err
    );
    assert_eq!(
        focus_hits.load(Ordering::SeqCst),
        1,
        "la segunda instancia debe seguir disparando el callback de enfoque"
    );

    drop(guard);
    assert!(!lock_file.exists());
}

#[test]
fn test_flujo_produccion_ia_aislamiento_defensores_y_retracciones() {
    let dir = TempDirGuard::new("ia_aislamiento");
    let def_a = "Dra. Ana Prueba";
    let def_b = "Dr. Carlos Neutro";
    let def_a_k = normalizar_clave_defensor(def_a);
    let def_b_k = normalizar_clave_defensor(def_b);

    // 1) Confirmar duplicado en Masivos promueve nota sin inflar aciertos ni calibrador
    let ruta_dup = dir.path().join("mem_dup.json");
    let res_dup = registrar_confirmacion_duplicado_en(
        &ruta_dup,
        "Caso duplicado sintético",
        Some(def_b),
        Some("Exigir radicado completo cuando haya homonimia"),
    )
    .expect("confirmar duplicado");
    assert_eq!(res_dup.aciertos, 0);
    let mem_dup = cargar_memoria_en(&ruta_dup);
    assert_eq!(mem_dup.aciertos, 0);
    assert!(mem_dup.ejemplos_aciertos.is_empty());
    assert!(mem_dup.metricas_campos.is_empty());
    assert!(mem_dup.metricas_por_defensor.is_empty());
    assert_eq!(mem_dup.calibrador_confianza.muestras_confianza, 0);
    assert_eq!(mem_dup.calibrador_confianza.muestras_suficiencia, 0);
    assert!(mem_dup
        .hechos_semanticos
        .iter()
        .any(|h| h.ambito == def_b_k && h.contenido.contains("Exigir radicado completo")));

    // 2) Page-Hinkley y telemetría de calibración aislados por defensor
    let ruta_ph = dir.path().join("mem_ph.json");
    let aud_ok = audiencia_sintetica(
        "CIUDADANO A - 200016001075202600201",
        "Audiencia de acusación",
        "10/03/2026",
        "08:00",
        "Juzgado 1 Penal del Circuito de Valledupar",
        "SI",
        "",
        "Audiencia realizada sin novedad.",
    );
    for i in 0..10 {
        registrar_resultado_con_rl_en(
            &ruta_ph,
            &format!("Audiencia realizada sin novedad {}", i),
            &aud_ok,
            &aud_ok,
            "openai",
            "gpt-5-mini",
            &[],
            Some(def_a),
            None,
            None,
            &[],
            None,
        )
        .expect("acierto base def_a");
    }
    let mut pred_err = aud_ok.clone();
    pred_err.realizada = "NO".into();
    pred_err.motivo = "Usuario".into();
    let mut fin_err = pred_err.clone();
    fin_err.motivo = "Fiscalía".into();
    for i in 0..8 {
        registrar_resultado_con_rl_en(
            &ruta_ph,
            &format!("Aplazamiento por solicitud de fiscalía caso {}", i),
            &pred_err,
            &fin_err,
            "openai",
            "gpt-5-mini",
            &[],
            Some(def_a),
            None,
            None,
            &[],
            None,
        )
        .expect("fallo motivo def_a");
    }

    let mem_ph = cargar_memoria_en(&ruta_ph);
    assert!(
        mem_ph.page_hinkley_campos.is_empty(),
        "la deriva de un defensor no debe contaminar el mapa global page_hinkley_campos"
    );
    assert!(
        mem_ph
            .page_hinkley_por_defensor
            .get(&def_a_k)
            .and_then(|m| m.get("motivo"))
            .is_some_and(|st| st.drift_detectado),
        "Ana debe registrar deriva Page-Hinkley en 'motivo'"
    );
    assert!(
        !mem_ph.page_hinkley_por_defensor.contains_key(&def_b_k),
        "Carlos no debe heredar estado Page-Hinkley de Ana"
    );

    // Calibración y telemetría empírica (Brier / ECE) acumuladas y acotadas en [0, 1]
    let cal_a = mem_ph
        .calibradores_por_defensor
        .get(&def_a_k)
        .expect("calibrador de Ana debe existir");
    assert_eq!(cal_a.eval_n, 18);
    assert_eq!(cal_a.bins_count.iter().sum::<u64>(), 18 * 8);
    assert!(!mem_ph.calibradores_por_defensor.contains_key(&def_b_k));

    let diag_global = obtener_diagnostico_aprendizaje_en(&ruta_ph);
    let tel_global = diag_global
        .calibracion_telemetria
        .expect("calibracion_telemetria debe poblarse tras evaluaciones");
    assert_eq!(tel_global.muestras_eval, 18);
    assert!((0.0..=1.0).contains(&tel_global.brier_confianza));
    assert!((0.0..=1.0).contains(&tel_global.ece_confianza));
    assert!((0.0..=1.0).contains(&tel_global.brier_suficiencia));

    // 3) Scoping de tombstones_reglas por (id, ambito) sin afectar a otros defensores
    let mut mem_tomb_seed = MemoriaAprendizaje::default();
    let regla_compartida = ReglaAprendida {
        id: "base-compartida-1".into(),
        tipo_error: "juzgado".into(),
        regla: "Conservar sigla CTO tal como aparece en la nota del despacho".into(),
        refuerzos: 1,
        actualizada: "2026-01-01T00:00:00Z".into(),
        estado: "activa".into(),
        campo_objetivo: "juzgado".into(),
        triggers: vec!["cto".into(), "despacho".into()],
        alpha: 7.0,
        beta: 1.0,
        impresiones: 6,
        aciertos_directos: 6,
        fallos_directos: 0,
        origen: "base_invariante".into(),
        modelo_alcance: "*".into(),
        defensor_alcance: "*".into(),
        defensores_confirmantes: vec![],
        ultima_actualizacion: "2026-01-01T00:00:00Z".into(),
        confianza_llm: 0.9,
        aciertos_sombra: 0,
        confirmaciones_sombra: 0,
        origen_correccion_id: String::new(),
    };
    mem_tomb_seed.reglas.push(regla_compartida.clone());
    let ruta_tomb = dir.path().join("mem_tomb.json");
    fs::write(
        &ruta_tomb,
        serde_json::to_string_pretty(&mem_tomb_seed).unwrap(),
    )
    .unwrap();

    gestionar_criterio_ia_en(
        &ruta_tomb,
        "olvidar",
        "regla",
        "base-compartida-1",
        None,
        None,
        Some(def_a),
    )
    .expect("olvidar regla en ámbito de Ana");

    let mem_tomb = cargar_memoria_en(&ruta_tomb);
    assert!(
        mem_tomb
            .tombstones_reglas
            .contains_key(&format!("base-compartida-1|{}", def_a_k)),
        "tombstone debe tener clave compuesta (id|ambito): {:?}",
        mem_tomb.tombstones_reglas.keys().collect::<Vec<_>>()
    );
    assert!(
        !mem_tomb.tombstones_reglas.contains_key("base-compartida-1"),
        "no debe escribir tombstone bare global"
    );
    assert!(
        !mem_tomb.tombstones_reglas.contains_key("base-compartida-1|*"),
        "no debe escribir tombstone en ámbito '*'"
    );

    let mut base_solo_regla = MemoriaAprendizaje::default();
    base_solo_regla.reglas.push(regla_compartida);
    let ctx_a = seleccionar_contexto_detallado_para_defensor(
        "Audiencia en despacho J1 CTO",
        &base_solo_regla,
        &mem_tomb,
        None,
        Some(def_a),
    );
    let ctx_b = seleccionar_contexto_detallado_para_defensor(
        "Audiencia en despacho J1 CTO",
        &base_solo_regla,
        &mem_tomb,
        None,
        Some(def_b),
    );
    assert!(
        !ctx_a.reglas_inyectadas_ids.contains(&"base-compartida-1".to_string()),
        "Ana no debe recibir la regla olvidada en su ámbito"
    );
    assert!(
        ctx_b.reglas_inyectadas_ids.contains(&"base-compartida-1".to_string()),
        "Carlos sí debe seguir recibiendo la regla compartida"
    );

    // 4) Retracción de patrón bloquea herencia de '*' y respaldo de grafo Excel para ese defensor
    let base_vacia = MemoriaAprendizaje::default();
    let settings = AppSettings::default();
    let mut mem_pat = MemoriaAprendizaje::default();
    for n in [1, 2, 3] {
        mem_pat.tabla_alias.push(AliasEstadistico {
            campo: "juzgado".into(),
            entrada_norm: format!("j{}", n),
            canonico: format!("Juzgado {} Penal Municipal", n),
            alpha: 5.0,
            beta: 1.2,
            defensor_alcance: "*".into(),
            defensores_confirmantes: vec!["otro_1".into(), "otro_2".into()],
            ultima_actualizacion: "2026-12-01T08:00:00Z".into(),
        });
    }
    mem_pat.tabla_alias.push(AliasEstadistico {
        campo: "juzgado".into(),
        entrada_norm: "j4".into(),
        canonico: "Juzgado 4 Penal Municipal".into(),
        alpha: 1.0,
        beta: 4.5,
        defensor_alcance: def_a_k.clone(),
        defensores_confirmantes: vec![def_a_k.clone()],
        ultima_actualizacion: "2026-12-01T09:00:00Z".into(),
    });

    let mut priors = IndicePriorsExcel::default();
    for n in [1, 2, 3] {
        priors
            .grafo
            .defensor_sigla_a_juzgado
            .entry(def_a_k.clone())
            .or_default()
            .entry(format!("j{}", n))
            .or_default()
            .insert(format!("Juzgado {} Penal Municipal", n), 3);
    }

    let pats_a =
        inducir_patrones_abreviacion_para_defensor(&base_vacia, &mem_pat, Some(&priors), Some(def_a));
    assert!(
        pats_a.is_empty(),
        "la retracción de Ana debe impedir inducir patrón 'j {{N}}' desde '*' o grafo: {:?}",
        pats_a
    );

    let res_a = resolver_abreviaciones_y_patrones_en_texto(
        "Audiencia ante J5 a las 09:00",
        &base_vacia,
        &mem_pat,
        &settings,
        &priors,
        Some(def_a),
    );
    assert!(res_a.inferidas.is_empty());

    let res_b = resolver_abreviaciones_y_patrones_en_texto(
        "Audiencia ante J5 a las 09:00",
        &base_vacia,
        &mem_pat,
        &settings,
        &priors,
        Some(def_b),
    );
    assert_eq!(
        res_b.inferidas.first().map(|p| p.expansion_sugerida.as_str()),
        Some("Juzgado 5 Penal Municipal")
    );
}

#[test]
fn test_flujo_produccion_ortogonalidad_dos_ejes_y_fidelidad_100() {
    let dir = TempDirGuard::new("ortogonalidad_dos_ejes");
    let ruta_mem = dir.path().join(NOMBRE_ARCHIVO_MEMORIA);
    let defensor = "Dra. Ana Prueba";
    let def_clave = normalizar_clave_defensor(defensor);

    // 1) El defensor envía >= 15 audiencias limpias aceptando registros SIN juzgado / hora / fecha / tipo
    // (cuando dichos datos no estaban en la nota). Esto enseña Eje 1 (perfil_completitud_defensor)
    // y acumula historial limpio (>= 15, acc >= 0.90) para Eje 2.
    for i in 0..16u32 {
        let cui = format!("200016001075202600{:03}", 100 + i);
        let texto = format!(
            "Audiencia del procesado PERSONA PRUEBA {} con radicado {} realizada sin novedad.",
            i + 1,
            cui
        );
        let aud_sin_opcionales = audiencia_sintetica(
            &format!("PERSONA PRUEBA {} - {}", i + 1, cui),
            "",
            "",
            "",
            "",
            "SI",
            "",
            "Instalada y evacuada sin novedad.",
        );
        registrar_resultado_con_rl_en(
            &ruta_mem,
            &texto,
            &aud_sin_opcionales,
            &aud_sin_opcionales,
            "openai",
            "gpt-5-mini",
            &[],
            Some(defensor),
            Some(&PrediccionLocalResumen {
                confianza_llm: 0.96,
                ..Default::default()
            }),
            None,
            &[],
            None,
        )
        .expect("registrar envío limpio sin campos opcionales");
    }

    let mem = cargar_memoria_en(&ruta_mem);
    let perfil = mem
        .perfil_completitud_defensor
        .get(&def_clave)
        .expect("debe existir perfil de completitud para Dra. Ana Prueba");
    for campo in ["juzgado", "hora", "fecha", "tipo"] {
        let p = perfil.get(campo).expect("campo debe existir en perfil");
        assert!(
            p.presencia_beta > p.presencia_alpha,
            "campo '{}' debe reflejar aceptación frecuente de vacío: alpha={}, beta={}",
            campo,
            p.presencia_alpha,
            p.presencia_beta
        );
    }

    let base = MemoriaAprendizaje::default();
    let pred_limpia = PrediccionLocalResumen {
        confianza_llm: 0.96,
        ..Default::default()
    };

    // 2) Caso nuevo sin opcionales en el texto fuente:
    // Eje 1 -> listo_revisar (aprendió que este defensor acepta casos sin juzgado/hora/fecha/tipo)
    // Eje 2 -> 100% (verificado_100 == true) porque lo extraído es fiel y nada fue omitido.
    let texto_ausente_ok = "Audiencia del procesado PERSONA PRUEBA 99 CUI 200016001075202600199 se realizó sin novedad.";
    let aud_ausente_ok = audiencia_sintetica(
        "PERSONA PRUEBA 99 - 200016001075202600199",
        "",
        "",
        "",
        "",
        "SI",
        "",
        "",
    );
    let verif_ausente_ok = VerificacionExtraccion::default();
    let eval_ok = evaluar_confianza_y_suficiencia_con_verif(
        &base,
        &mem,
        texto_ausente_ok,
        &aud_ausente_ok,
        Some(&pred_limpia),
        &PreferenciasEstilo::default(),
        Some(defensor),
        Some(&verif_ausente_ok),
    );
    assert_eq!(
        eval_ok.banda_triaje, "listo_revisar",
        "Eje 1 debe enrutar a listo_revisar tras aprender el perfil del defensor (prob_subible={:.3})",
        eval_ok.prob_subible
    );
    assert!(
        eval_ok.verificado_100,
        "Eje 2 debe alcanzar 100% cuando los opcionales ausentes no existían en la fuente: razones={:?}",
        eval_ok.razones_incertidumbre
    );
    assert_eq!(eval_ok.confianza_global, 1.0);
    assert_eq!(eval_ok.banda_confianza, "verificado_100");
    assert!(eval_ok.razones_incertidumbre.is_empty());

    // 3) Si el texto fuente SÍ contiene explícitamente juzgado y fecha y la extracción los omite ->
    // Eje 2 cae por debajo de 100% con razones_incertidumbre pobladas.
    let texto_con_datos = "Audiencia del procesado PERSONA PRUEBA 99 CUI 200016001075202600199 el 18/04/2026 en Juzgado 1 Penal Municipal se realizó sin novedad.";
    let verif_omitidos = VerificacionExtraccion {
        texto_indicio_juzgado_especifico: true,
        texto_indicio_fecha: true,
        ..Default::default()
    };
    let eval_omitido = evaluar_confianza_y_suficiencia_con_verif(
        &base,
        &mem,
        texto_con_datos,
        &aud_ausente_ok,
        Some(&pred_limpia),
        &PreferenciasEstilo::default(),
        Some(defensor),
        Some(&verif_omitidos),
    );
    assert!(!eval_omitido.verificado_100);
    assert!(
        eval_omitido.confianza_global <= 0.89,
        "omitir fecha presente en texto debe acotar confianza <= 0.89, obtuvo {:.3}",
        eval_omitido.confianza_global
    );
    assert!(!eval_omitido.razones_incertidumbre.is_empty());
    assert!(eval_omitido
        .razones_incertidumbre
        .iter()
        .any(|r| r.contains("fecha") || r.contains("juzgado")));

    // 4) Alucinación de dígitos de radicado inexistentes en la fuente -> cae por debajo de 100% (<= 0.84)
    let aud_alucinado = audiencia_sintetica(
        "PERSONA PRUEBA 99 - 999999999999999999999",
        "",
        "",
        "",
        "",
        "SI",
        "",
        "",
    );
    let eval_alucinado = evaluar_confianza_y_suficiencia_con_verif(
        &base,
        &mem,
        texto_ausente_ok,
        &aud_alucinado,
        Some(&pred_limpia),
        &PreferenciasEstilo::default(),
        Some(defensor),
        Some(&verif_ausente_ok),
    );
    assert!(!eval_alucinado.verificado_100);
    assert!(
        eval_alucinado.confianza_global <= 0.84,
        "radicado con dígitos alucinados debe acotar confianza <= 0.84, obtuvo {:.3}",
        eval_alucinado.confianza_global
    );
    assert!(eval_alucinado
        .razones_incertidumbre
        .iter()
        .any(|r| r.contains("dígitos no verificados")));
}

#[test]
fn test_flujo_produccion_masivo_en_ciclo_completo_e_invariante_100() {
    let dir = TempDirGuard::new("masivo_en_ciclo");
    let ruta_planilla = dir.path().join("2026/Marzo/audiencias_masivo.xlsx");
    let ruta_lote = dir.path().join("lote_masivo_aislado.json");
    let ruta_mem = dir.path().join(NOMBRE_ARCHIVO_MEMORIA);
    let defensor = "Dra. Ana Prueba";

    let aud_existente = audiencia_sintetica(
        "PERSONA EXISTENTE - 200016001075202600099",
        "Audiencia de juicio oral",
        "10/03/2026",
        "08:00",
        "Juzgado 1 Penal Municipal",
        "SI",
        "",
        "Registro previo en planilla.",
    );
    escribir_planilla_sintetica(&ruta_planilla, defensor, &[aud_existente]);

    let texto_lote = [
        "1. Audiencia concentrada radicado 200016001075202600101 PERSONA PRUEBA UNO el 15/03/2026 a las 09:00 en Juzgado 1 Penal Municipal, se realizó sin novedad.",
        "2. Audiencia preparatoria radicado 200016001075202600102 PERSONA PRUEBA DOS el 16/03/2026 a las 10:30 en Juzgado 2 Penal Municipal, no se realizó por Fiscalía.",
        "3. Audiencia concentrada radicado 200016001075202600101 PERSONA PRUEBA UNO el 15/03/2026 a las 09:00 en Juzgado 1 Penal Municipal, repetida en lote.",
        "4. Nota breve incompleta para descartar por falta de información.",
    ]
    .join("\n\n");

    let rt = tokio::runtime::Runtime::new().expect("crear runtime tokio");
    let lote_prep = rt
        .block_on(preparar_lote_masivo_en(
            &ruta_lote,
            &ruta_planilla,
            "2026/Marzo/audiencias_masivo.xlsx".to_string(),
            Some(texto_lote),
            None,
            None,
            None,
            None,
        ))
        .expect("preparar_lote_masivo_en debe segmentar y persistir en directorio aislado");
    assert_eq!(lote_prep.total_casos, 4);
    assert_eq!(lote_prep.defensor, defensor);

    // Poblar predicciones sintéticas en el lote aislado para validar compuertas e invariantes
    let mut lote_mod: LoteMasivo =
        serde_json::from_str(&fs::read_to_string(&ruta_lote).unwrap()).unwrap();
    let id_c1 = lote_mod.casos[0].id.clone();
    let id_c2 = lote_mod.casos[1].id.clone();
    let id_c3_dup = lote_mod.casos[2].id.clone();
    let id_c4_rechazo = lote_mod.casos[3].id.clone();

    let aud_c1 = audiencia_sintetica(
        "PERSONA PRUEBA UNO - 200016001075202600101",
        "Audiencia concentrada",
        "15/03/2026",
        "09:00",
        "Juzgado 1 Penal Municipal",
        "SI",
        "",
        "Realizada sin novedad.",
    );
    let aud_c2 = audiencia_sintetica(
        "PERSONA PRUEBA DOS - 200016001075202600102",
        "Audiencia preparatoria",
        "16/03/2026",
        "10:30",
        "Juzgado 2 Penal Municipal",
        "NO",
        "Fiscalía",
        "Aplazada por Fiscalía.",
    );
    let aud_c4 = audiencia_sintetica(
        "",
        "Otra",
        "",
        "",
        "",
        "SI",
        "",
        "",
    );

    // c1: verificado_100 == true y 100%
    lote_mod.casos[0].estado = "por_revisar".into();
    lote_mod.casos[0].prediccion = Some(aud_c1.clone());
    lote_mod.casos[0].prediccion_original = Some(aud_c1.clone());
    lote_mod.casos[0].confianza_porcentaje = 100;
    lote_mod.casos[0].verificado_100 = true;
    lote_mod.casos[0].banda_confianza = "verificado_100".into();

    // c2: 100 sin verificado_100 -> debe degradarse a <= 99% por invariante al reordenar
    lote_mod.casos[1].estado = "por_revisar".into();
    lote_mod.casos[1].prediccion = Some(aud_c2.clone());
    lote_mod.casos[1].prediccion_original = Some(aud_c2.clone());
    lote_mod.casos[1].confianza_porcentaje = 100;
    lote_mod.casos[1].verificado_100 = false;
    lote_mod.casos[1].banda_confianza = String::new();

    // c3: duplicado interno de c1 aunque venga marcado con 100 -> debe acotarse <= 94%
    lote_mod.casos[2].estado = "por_revisar".into();
    lote_mod.casos[2].prediccion = Some(aud_c1.clone());
    lote_mod.casos[2].prediccion_original = Some(aud_c1.clone());
    lote_mod.casos[2].confianza_porcentaje = 100;
    lote_mod.casos[2].verificado_100 = true;
    lote_mod.casos[2].banda_confianza = "verificado_100".into();

    // c4: falta_info para rechazar
    lote_mod.casos[3].estado = "falta_info".into();
    lote_mod.casos[3].posible_falta_info = true;
    lote_mod.casos[3].prediccion = Some(aud_c4);
    lote_mod.casos[3].confianza_porcentaje = 40;
    lote_mod.casos[3].banda_confianza = "baja_seguridad".into();

    fs::write(&ruta_lote, serde_json::to_string_pretty(&lote_mod).unwrap()).unwrap();

    // A) rechazar_caso_masivo_en dispara ordenar_y_contar_lote y verifica invariantes en el lote
    let lote_tras_rechazo = rechazar_caso_masivo_en(
        &ruta_lote,
        &ruta_mem,
        &id_c4_rechazo,
        Some("Falta radicado y fecha para subir".to_string()),
    )
    .expect("rechazar_caso_masivo_en");
    assert_eq!(lote_tras_rechazo.ediciones_desde_ultima_reevaluacion, 1);

    let c1_check = lote_tras_rechazo.casos.iter().find(|c| c.id == id_c1).unwrap();
    assert_eq!(c1_check.confianza_porcentaje, 100);
    assert!(c1_check.verificado_100);
    assert_eq!(c1_check.banda_confianza, "verificado_100");
    assert!(c1_check.posible_duplicado.is_none());

    let c2_check = lote_tras_rechazo.casos.iter().find(|c| c.id == id_c2).unwrap();
    assert_eq!(c2_check.confianza_porcentaje, 99);
    assert!(!c2_check.verificado_100);
    assert_eq!(c2_check.banda_confianza, "seguro_95");

    let c3_check = lote_tras_rechazo.casos.iter().find(|c| c.id == id_c3_dup).unwrap();
    assert!(c3_check.posible_duplicado.is_some());
    assert!(
        c3_check.confianza_porcentaje <= 94,
        "duplicado debe acotarse <= 94%, obtuvo {}",
        c3_check.confianza_porcentaje
    );
    assert!(!c3_check.verificado_100);
    assert_eq!(c3_check.banda_confianza, "revisar_90");

    for c in &lote_tras_rechazo.casos {
        assert_eq!(
            c.confianza_porcentaje == 100,
            c.verificado_100 && c.banda_confianza == "verificado_100" && c.posible_duplicado.is_none(),
            "invariante 100% violada en caso {}",
            c.id
        );
    }

    let c4_check = lote_tras_rechazo.casos.iter().find(|c| c.id == id_c4_rechazo).unwrap();
    assert_eq!(c4_check.estado, "descartado");

    // B) enviar_caso_masivo_en sobre c1 escribe en la planilla aislada y registra RL
    let res_envio = enviar_caso_masivo_en(
        &ruta_lote,
        &ruta_planilla,
        &ruta_mem,
        &id_c1,
        aud_c1.clone(),
        Some("Extracción perfecta".into()),
        false,
    )
    .expect("enviar_caso_masivo_en c1");
    assert_eq!(res_envio.totales.num_registros, 2);
    assert_eq!(res_envio.capacidad.registros_actuales, 2);
    let c1_env = res_envio.lote.casos.iter().find(|c| c.id == id_c1).unwrap();
    assert_eq!(c1_env.estado, "enviado");
    assert!(c1_env.huella_excel.is_some());

    // C) Intentar enviar el duplicado c3 con permitir_duplicado=false debe devolver POSIBLE_DUPLICADO
    let err_dup = enviar_caso_masivo_en(
        &ruta_lote,
        &ruta_planilla,
        &ruta_mem,
        &id_c3_dup,
        aud_c1.clone(),
        None,
        false,
    )
    .expect_err("duplicado sin permitir_duplicado debe bloquearse");
    assert!(err_dup.starts_with("POSIBLE_DUPLICADO:"));

    // Confirmar duplicado lo descarta sin sumar fila a Excel ni inflar aciertos en memoria
    let mem_antes_dup = cargar_memoria_en(&ruta_mem);
    let lote_dup_conf = confirmar_duplicado_caso_masivo_en(
        &ruta_lote,
        &ruta_mem,
        &id_c3_dup,
        Some("Caso repetido en el lote".to_string()),
    )
    .expect("confirmar_duplicado_caso_masivo_en");
    assert_eq!(
        lote_dup_conf.casos.iter().find(|c| c.id == id_c3_dup).unwrap().estado,
        "descartado_duplicado"
    );
    assert_eq!(
        cargar_memoria_en(&ruta_mem).aciertos,
        mem_antes_dup.aciertos,
        "confirmar duplicado no debe inflar aciertos"
    );
    assert_eq!(
        obtener_capacidad_planilla_en(&ruta_planilla).unwrap().registros_actuales,
        2
    );

    // D) editar_recien_enviado_masivo_en actualiza fila en Excel sin duplicar
    let mut aud_c1_edit = aud_c1.clone();
    aud_c1_edit.observaciones = "Observación editada tras envío en prueba aislada.".into();
    let res_edit = editar_recien_enviado_masivo_en(
        &ruta_lote,
        &ruta_planilla,
        &ruta_mem,
        &id_c1,
        aud_c1_edit,
        Some("Ajuste en observación".into()),
        false,
    )
    .expect("editar_recien_enviado_masivo_en");
    assert_eq!(res_edit.totales.num_registros, 2);
    assert_eq!(res_edit.capacidad.registros_actuales, 2);
    let c1_editado = res_edit.lote.casos.iter().find(|c| c.id == id_c1).unwrap();
    assert_eq!(
        c1_editado.prediccion.as_ref().unwrap().observaciones,
        "Observación editada tras envío en prueba aislada."
    );

    // E) deshacer_envio_masivo_en revierte la fila en Excel y devuelve c1 a por_revisar
    let res_deshacer = deshacer_envio_masivo_en(&ruta_lote, &ruta_planilla, &id_c1)
        .expect("deshacer_envio_masivo_en");
    assert_eq!(res_deshacer.totales.num_registros, 1);
    assert_eq!(res_deshacer.capacidad.registros_actuales, 1);
    let c1_rev = res_deshacer.lote.casos.iter().find(|c| c.id == id_c1).unwrap();
    assert_eq!(c1_rev.estado, "por_revisar");
    assert!(c1_rev.huella_excel.is_none());
}

#[test]
fn test_flujo_produccion_regresion_calibracion_radicados_y_whatsapp() {
    let base = MemoriaAprendizaje::default();
    let defensor = "Dra. Ana Prueba";
    let def_clave = normalizar_clave_defensor(defensor);
    let mut mem_exp = MemoriaAprendizaje::default();
    mem_exp.metricas_por_defensor.insert(
        def_clave,
        lokus_audiencias_lib::aprendizaje::MetricasDefensor {
            nombre_mostrar: defensor.into(),
            aciertos: 18,
            correcciones: 1,
            por_campo: Default::default(),
        },
    );
    let pred_limpia = PrediccionLocalResumen {
        confianza_llm: 0.96,
        ..Default::default()
    };
    let verif_completa = VerificacionExtraccion {
        tipo_en_catalogo: true,
        juzgado_en_catalogo_o_alias: true,
        texto_indicio_tipo: true,
        texto_indicio_juzgado_especifico: true,
        texto_indicio_fecha: true,
        texto_indicio_hora: true,
        ..Default::default()
    };

    // 1A) Nota con encabezado WhatsApp + fecha/hora y SIN radicado numérico:
    // dígitos alucinados copiados de fecha/hora/WhatsApp NO deben pasar como verificado_100
    let texto_sin_num_rad = "[10:05 PM, 11/30/2026] Remitente: Audiencia concentrada de PERSONA PRUEBA UNO el 15/10/2026 a las 09:00 en Juzgado 1 Penal Municipal, se realizó sin novedad.";
    for rad_alucinado in [
        "PERSONA PRUEBA UNO - 15102026",
        "PERSONA PRUEBA UNO - 11302026",
        "PERSONA PRUEBA UNO - 2026",
        "PERSONA PRUEBA UNO - 0900",
    ] {
        let aud_aluc = audiencia_sintetica(
            rad_alucinado,
            "Audiencia concentrada",
            "15/10/2026",
            "09:00",
            "Juzgado 1 Penal Municipal",
            "SI",
            "",
            "",
        );
        let eval = evaluar_confianza_y_suficiencia_con_verif(
            &base,
            &mem_exp,
            texto_sin_num_rad,
            &aud_aluc,
            Some(&pred_limpia),
            &PreferenciasEstilo::default(),
            Some(defensor),
            Some(&verif_completa),
        );
        assert!(
            !eval.verificado_100 && eval.confianza_global <= 0.84,
            "radicado alucinado '{}' desde fecha/hora/WA no debe ser 100% (verif100={}, conf={:.3})",
            rad_alucinado,
            eval.verificado_100,
            eval.confianza_global
        );
    }

    // 1B) CUI válido + token numérico extra no soportado por el texto fuente -> NO verificado_100
    let texto_con_cui = "Audiencia concentrada radicado 200016001075202600101 PERSONA PRUEBA UNO el 15/10/2026 a las 09:00 en Juzgado 1 Penal Municipal, se realizó sin novedad.";
    let aud_cui_mas_extra = audiencia_sintetica(
        "PERSONA PRUEBA UNO - 200016001075202600101 9999",
        "Audiencia concentrada",
        "15/10/2026",
        "09:00",
        "Juzgado 1 Penal Municipal",
        "SI",
        "",
        "",
    );
    let eval_extra = evaluar_confianza_y_suficiencia_con_verif(
        &base,
        &mem_exp,
        texto_con_cui,
        &aud_cui_mas_extra,
        Some(&pred_limpia),
        &PreferenciasEstilo::default(),
        Some(defensor),
        Some(&verif_completa),
    );
    assert!(
        !eval_extra.verificado_100 && eval_extra.confianza_global <= 0.84,
        "CUI válido con token extra no verificado '9999' no debe ser 100% (verif100={}, conf={:.3})",
        eval_extra.verificado_100,
        eval_extra.confianza_global
    );

    // 2) realizada == "SI" con motivo no vacío es inconsistente y NO debe alcanzar verificado_100
    let aud_si_con_motivo = audiencia_sintetica(
        "PERSONA PRUEBA UNO - 200016001075202600101",
        "Audiencia concentrada",
        "15/10/2026",
        "09:00",
        "Juzgado 1 Penal Municipal",
        "SI",
        "Juez",
        "",
    );
    let eval_motivo_si = evaluar_confianza_y_suficiencia_con_verif(
        &base,
        &mem_exp,
        texto_con_cui,
        &aud_si_con_motivo,
        Some(&pred_limpia),
        &PreferenciasEstilo::default(),
        Some(defensor),
        Some(&verif_completa),
    );
    assert!(
        !eval_motivo_si.verificado_100 && eval_motivo_si.confianza_global <= 0.89,
        "realizada='SI' con motivo no vacío no debe alcanzar 100% (verif100={}, conf={:.3})",
        eval_motivo_si.verificado_100,
        eval_motivo_si.confianza_global
    );

    // 3A) No fusionar números sueltos de 5 dígitos en un CUI fantasma de 20 dígitos
    let nums_no_cui =
        extraer_numeros_radicado("Audiencia de PERSONA PRUEBA UNO 30012 34567 31098 76543 realizada");
    assert!(
        !nums_no_cui.iter().any(|n| n.len() >= 18),
        "números sueltos separados por espacios no deben fusionarse en CUI fantasma: {:?}",
        nums_no_cui
    );

    // 3B) Soportar CUI mixto espacios+guiones y prefijo de 7 dígitos separado por espacios
    let nums_mixto = extraer_numeros_radicado("Radicado 20001 60 01075-2020-50871-00 proceso");
    assert!(
        nums_mixto.contains(&"20001600107520205087100".to_string()),
        "debe reconstruir CUI con espacios y guiones mezclados: {:?}",
        nums_mixto
    );
    assert!(son_radicados_equivalentes(
        "20001 60 01075-2020-50871-00",
        "200016001075202050871"
    ));

    let nums_pref7 = extraer_numeros_radicado("Radicado 2000160 01075 2020 50871 00 proceso");
    assert!(
        nums_pref7.contains(&"20001600107520205087100".to_string()),
        "debe reconstruir CUI con prefijo de 7 dígitos separado por espacios: {:?}",
        nums_pref7
    );
    assert!(son_radicados_equivalentes(
        "2000160 01075 2020 50871 00",
        "200016001075202050871"
    ));

    // 4) Encabezado WhatsApp en mitad de línea / concatenado no debe disparar omisión de fecha/hora
    let texto_wa_mid = "Caso: [10:05 PM, 11/30/2026] Remitente: Audiencia del procesado PERSONA PRUEBA UNO CUI 200016001075202600101 se realizó sin novedad.";
    let aud_sin_opc = audiencia_sintetica(
        "PERSONA PRUEBA UNO - 200016001075202600101",
        "",
        "",
        "",
        "",
        "SI",
        "",
        "",
    );
    let eval_wa_mid = evaluar_confianza_y_suficiencia_con_verif(
        &base,
        &mem_exp,
        texto_wa_mid,
        &aud_sin_opc,
        Some(&pred_limpia),
        &PreferenciasEstilo::default(),
        Some(defensor),
        None,
    );
    assert!(
        eval_wa_mid.verificado_100,
        "encabezado WhatsApp concatenado no debe penalizar fecha/hora omitida: {:?}",
        eval_wa_mid.razones_incertidumbre
    );
}
