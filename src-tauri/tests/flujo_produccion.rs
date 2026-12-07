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
    AliasEstadistico, MemoriaAprendizaje, ReglaAprendida, NOMBRE_ARCHIVO_MEMORIA,
};
use lokus_audiencias_lib::config::AppSettings;
use lokus_audiencias_lib::excel::{
    calcular_estadisticas_en, cargar_o_inicializar_priors_en, crear_carpeta_con_color_en,
    listar_archivos_en, obtener_capacidad_planilla_en, top_juzgados_frecuentes_defensor,
    NOMBRE_INDICE_PRIORS,
};
use lokus_audiencias_lib::instancia_unica::{acquire_lock_in, InstanceLockError};
use lokus_audiencias_lib::models::{
    mapear_motivo_a_indice, normalizar_clave_defensor, validar_audiencia, AudienciaInput,
    IndicePriorsExcel, MOTIVOS_LABELS,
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
