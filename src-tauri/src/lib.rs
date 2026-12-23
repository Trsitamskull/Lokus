pub mod actualizaciones;
pub mod ai;
pub mod aprendizaje;
pub mod config;
pub mod estadistica_ia;
pub mod excel;
pub mod ingesta;
#[cfg(not(mobile))]
pub mod instancia_unica;
pub mod masivo;
pub mod models;
pub mod paquete;
pub mod patrones_abreviacion;
pub mod rutas;
pub mod sync_drive;
pub mod uso_catalogos;

use ai::{
    analizar_cluster_correcciones_ia, analizar_correccion_ia, consolidar_memoria_ia,
    extraer_datos_audiencia_ia_con_defensor, AiAudienciaOutput,
};
use aprendizaje::{
    agregar_hecho_usuario, aplicar_analisis_cluster_ia, aplicar_analisis_en,
    aplicar_consolidacion_ia, combinar_resumen_con_uso, configurar_completitud_campo_ia,
    descartar_aclaracion_en, eliminar_alias_ia, eliminar_hecho_semantico, eliminar_item_playbook,
    evaluar_y_preparar_consolidacion_ia, exportar_aprendizaje_ia, gestionar_criterio_ia,
    guardar_nota_aclaracion_en, intentar_reservar_cluster_induccion,
    intentar_reservar_consolidacion, liberar_cluster_induccion, liberar_consolidacion,
    marcar_dato_externo_en, migrar_defensor_en_memoria, obtener_cluster_listo_para_inducir_ia,
    obtener_diagnostico_aprendizaje, obtener_diagnostico_aprendizaje_ambito,
    obtener_resumen_aprendizaje, preparar_lote_consolidacion_en, registrar_descarte_falta_info,
    registrar_resultado_ia_rl, reiniciar_memoria_ambito, ruta_memoria, DiagnosticoAprendizaje,
    PrediccionLocalResumen, ResumenAprendizaje, TelemetriaDisparoConsolidacion,
};
use sync_drive::{
    completar_auth_google_drive_android, conectar_google_drive_desde_token,
    conectar_google_drive_desktop, debe_sincronizar_al_cerrar, desconectar_google_drive,
    guardar_config_drive_sync, obtener_estado_drive_sync, preparar_auth_google_drive_android,
    sincronizar_al_cerrar_si_habilitado, sincronizar_al_salir_o_fondo, sincronizar_google_drive,
    EstadoDriveSync, InicioAuthAndroid, ResultadoDriveSync,
};
use config::{
    actualizar_config, actualizar_tema, agregar_defensor, agregar_juzgado, agregar_tipo_audiencia,
    cargar_config_publica, eliminar_defensor, eliminar_juzgado, eliminar_tipo_audiencia,
    renombrar_defensor, ActualizarConfig, ConfigPublica,
};
use excel::{
    actualizar_audiencia_existente, actualizar_defensor_archivo, crear_carpeta_con_color,
    crear_copia_plantilla, descargar_archivo, eliminar_archivo_con_opcion,
    eliminar_carpeta_con_opciones, eliminar_estadistica_archivada, eliminar_registro_audiencia,
    guardar_color_carpeta, guardar_nueva_audiencia, guardar_orden_carpetas, invalidar_priors_en,
    leer_archivo_completo, listar_archivos, listar_carpetas, listar_respaldos, mover_archivo,
    obtener_capacidad_planilla, obtener_carpeta_archivos, obtener_colores_carpetas,
    obtener_estadisticas_globales, obtener_orden_carpetas, renombrar_archivo, renombrar_carpeta,
    restaurar_respaldo, validar_color_carpeta, CapacidadPlanilla, RespaldoInfo,
};
use std::collections::BTreeMap;
#[cfg(not(mobile))]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(not(mobile))]
use tauri::Emitter;
use models::{
    es_alcance_general, normalizar_clave_defensor, validar_audiencia, AudienciaInput,
    EstadisticasGlobales, RegistroAudiencia, TotalesExcel,
};
use paquete::{
    exportar_paquete, importar_paquete, inspeccionar_importacion, ResultadoImportacion,
    ResumenInspeccionImportacion,
};
use serde::Serialize;

#[derive(Serialize)]
pub struct DatosArchivoResponse {
    pub registros: Vec<RegistroAudiencia>,
    pub totales: TotalesExcel,
    pub defensor: String,
}

async fn ejecutar_en_hilo_io<F, T>(f: F) -> Result<T, String>
where
    F: FnOnce() -> Result<T, String> + Send + 'static,
    T: Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| format!("Error interno al ejecutar operación de archivo: {}", e))?
}

#[tauri::command]
async fn cmd_listar_archivos() -> Result<Vec<String>, String> {
    ejecutar_en_hilo_io(listar_archivos).await
}

#[tauri::command]
async fn cmd_listar_carpetas() -> Result<Vec<String>, String> {
    ejecutar_en_hilo_io(listar_carpetas).await
}

#[tauri::command]
async fn cmd_obtener_orden_carpetas() -> Result<Vec<String>, String> {
    ejecutar_en_hilo_io(|| Ok(obtener_orden_carpetas())).await
}

#[tauri::command]
async fn cmd_guardar_orden_carpetas(orden: Vec<String>) -> Result<Vec<String>, String> {
    ejecutar_en_hilo_io(move || guardar_orden_carpetas(orden)).await
}

#[tauri::command]
async fn cmd_obtener_colores_carpetas() -> Result<BTreeMap<String, String>, String> {
    ejecutar_en_hilo_io(|| Ok(obtener_colores_carpetas())).await
}

#[tauri::command]
async fn cmd_guardar_color_carpeta(
    ruta: String,
    color: String,
) -> Result<BTreeMap<String, String>, String> {
    ejecutar_en_hilo_io(move || guardar_color_carpeta(&ruta, &color)).await
}

#[tauri::command]
async fn cmd_crear_carpeta(ruta: String, color: Option<String>) -> Result<String, String> {
    ejecutar_en_hilo_io(move || crear_carpeta_con_color(&ruta, color.as_deref())).await
}

#[tauri::command]
async fn cmd_renombrar_carpeta(
    actual: String,
    nueva: String,
    color: Option<String>,
) -> Result<String, String> {
    ejecutar_en_hilo_io(move || {
        if let Some(ref c) = color {
            validar_color_carpeta(c)?;
        }
        let nueva_ruta = renombrar_carpeta(&actual, &nueva)?;
        if let Some(c) = color {
            guardar_color_carpeta(&nueva_ruta, &c)?;
        }
        Ok(nueva_ruta)
    })
    .await
}

#[tauri::command]
async fn cmd_eliminar_carpeta(
    ruta: String,
    eliminar_contenido: Option<bool>,
    conservar_estadisticas: Option<bool>,
) -> Result<(), String> {
    let eliminar = eliminar_contenido.unwrap_or(false);
    let conservar = conservar_estadisticas.unwrap_or(false);
    ejecutar_en_hilo_io(move || eliminar_carpeta_con_opciones(&ruta, eliminar, conservar)).await
}

#[tauri::command]
async fn cmd_mover_archivo(nombre: String, carpeta_destino: String) -> Result<String, String> {
    ejecutar_en_hilo_io(move || mover_archivo(&nombre, &carpeta_destino)).await
}

#[tauri::command]
async fn cmd_renombrar_archivo(
    actual: String,
    nuevo_nombre: String,
    carpeta_destino: Option<String>,
) -> Result<String, String> {
    ejecutar_en_hilo_io(move || {
        renombrar_archivo(&actual, &nuevo_nombre, carpeta_destino.as_deref())
    })
    .await
}

fn validar_datos_creacion_archivo(
    nombre: &str,
    defensor: Option<&str>,
) -> Result<(String, String), String> {
    let nombre_limpio = nombre.trim();
    if nombre_limpio.is_empty() {
        return Err("El nombre del archivo es obligatorio".to_string());
    }
    let defensor_limpio = defensor.map(str::trim).unwrap_or("");
    if defensor_limpio.is_empty() {
        return Err("Debes asignar un Defensor Público para crear la planilla.".to_string());
    }
    Ok((nombre_limpio.to_string(), defensor_limpio.to_string()))
}

#[tauri::command]
async fn cmd_crear_archivo(
    nombre: String,
    defensor: Option<String>,
    carpeta: Option<String>,
) -> Result<String, String> {
    let (nombre_limpio, defensor_limpio) =
        validar_datos_creacion_archivo(&nombre, defensor.as_deref())?;
    ejecutar_en_hilo_io(move || {
        crear_copia_plantilla(&nombre_limpio, Some(&defensor_limpio), carpeta.as_deref())
    })
    .await
}

#[tauri::command]
async fn cmd_eliminar_archivo(
    nombre: String,
    conservar_estadisticas: Option<bool>,
) -> Result<(), String> {
    let conservar = conservar_estadisticas.unwrap_or(false);
    ejecutar_en_hilo_io(move || eliminar_archivo_con_opcion(&nombre, conservar)).await
}

#[tauri::command]
async fn cmd_eliminar_estadistica_archivada(id: String) -> Result<(), String> {
    ejecutar_en_hilo_io(move || eliminar_estadistica_archivada(&id)).await
}

#[tauri::command]
async fn cmd_descargar_archivo(nombre: String) -> Result<String, String> {
    ejecutar_en_hilo_io(move || descargar_archivo(&nombre)).await
}

#[tauri::command]
async fn cmd_leer_archivo(nombre: String) -> Result<DatosArchivoResponse, String> {
    ejecutar_en_hilo_io(move || {
        let (registros, totales, defensor) = leer_archivo_completo(&nombre)?;
        Ok(DatosArchivoResponse {
            registros,
            totales,
            defensor,
        })
    })
    .await
}

#[tauri::command]
async fn cmd_actualizar_defensor_archivo(
    nombre_archivo: String,
    defensor: String,
) -> Result<String, String> {
    ejecutar_en_hilo_io(move || actualizar_defensor_archivo(&nombre_archivo, &defensor)).await
}

#[tauri::command]
async fn cmd_guardar_audiencia(
    nombre_archivo: String,
    datos: AudienciaInput,
    permitir_hora_vacia: bool,
    permitir_duplicado: bool,
) -> Result<TotalesExcel, String> {
    validar_audiencia(&datos, permitir_hora_vacia)?;
    ejecutar_en_hilo_io(move || guardar_nueva_audiencia(&nombre_archivo, &datos, permitir_duplicado))
        .await
}

#[tauri::command]
async fn cmd_actualizar_audiencia(
    nombre_archivo: String,
    fila_excel: u32,
    radicado_esperado: String,
    datos: AudienciaInput,
    permitir_hora_vacia: bool,
    permitir_duplicado: bool,
) -> Result<TotalesExcel, String> {
    validar_audiencia(&datos, permitir_hora_vacia)?;
    ejecutar_en_hilo_io(move || {
        actualizar_audiencia_existente(
            &nombre_archivo,
            fila_excel,
            &radicado_esperado,
            &datos,
            permitir_duplicado,
        )
    })
    .await
}

#[tauri::command]
async fn cmd_eliminar_registro(
    nombre_archivo: String,
    fila_excel: u32,
    radicado_esperado: String,
) -> Result<TotalesExcel, String> {
    ejecutar_en_hilo_io(move || {
        eliminar_registro_audiencia(&nombre_archivo, fila_excel, &radicado_esperado)
    })
    .await
}

#[tauri::command]
async fn cmd_listar_respaldos(nombre_archivo: String) -> Result<Vec<RespaldoInfo>, String> {
    ejecutar_en_hilo_io(move || listar_respaldos(&nombre_archivo)).await
}

#[tauri::command]
async fn cmd_restaurar_respaldo(
    nombre_archivo: String,
    archivo_respaldo: String,
) -> Result<(), String> {
    ejecutar_en_hilo_io(move || restaurar_respaldo(&nombre_archivo, &archivo_respaldo)).await
}

#[tauri::command]
fn cmd_obtener_config() -> Result<ConfigPublica, String> {
    Ok(cargar_config_publica())
}

#[tauri::command]
fn cmd_guardar_config(config: ActualizarConfig) -> Result<ConfigPublica, String> {
    actualizar_config(config)
}

#[tauri::command]
fn cmd_guardar_tema(tema: String) -> Result<ConfigPublica, String> {
    actualizar_tema(&tema)
}

#[tauri::command]
fn cmd_agregar_defensor(nombre: String) -> Result<ConfigPublica, String> {
    agregar_defensor(&nombre)
}

#[tauri::command]
fn cmd_renombrar_defensor(actual: String, nuevo: String) -> Result<ConfigPublica, String> {
    let cfg = renombrar_defensor(&actual, &nuevo)?;
    let _ = migrar_defensor_en_memoria(&actual, &nuevo);
    invalidar_priors_en(&obtener_carpeta_archivos());
    Ok(cfg)
}

#[tauri::command]
fn cmd_eliminar_defensor(nombre: String) -> Result<ConfigPublica, String> {
    eliminar_defensor(&nombre)
}

#[tauri::command]
fn cmd_agregar_juzgado(nombre: String) -> Result<ConfigPublica, String> {
    agregar_juzgado(&nombre)
}

#[tauri::command]
fn cmd_eliminar_juzgado(nombre: String) -> Result<ConfigPublica, String> {
    eliminar_juzgado(&nombre)
}

#[tauri::command]
fn cmd_agregar_tipo_audiencia(nombre: String) -> Result<ConfigPublica, String> {
    agregar_tipo_audiencia(&nombre)
}

#[tauri::command]
fn cmd_eliminar_tipo_audiencia(nombre: String) -> Result<ConfigPublica, String> {
    eliminar_tipo_audiencia(&nombre)
}

struct ClusterInduccionGuard(String);

impl Drop for ClusterInduccionGuard {
    fn drop(&mut self) {
        liberar_cluster_induccion(&self.0);
    }
}

struct ConsolidacionGuard;

impl Drop for ConsolidacionGuard {
    fn drop(&mut self) {
        liberar_consolidacion();
    }
}

async fn ejecutar_induccion_cluster_pendiente() {
    if let Some((cluster_id, corrs)) =
        tauri::async_runtime::spawn_blocking(obtener_cluster_listo_para_inducir_ia)
            .await
            .ok()
            .flatten()
    {
        if intentar_reservar_cluster_induccion(&cluster_id) {
            let _guard = ClusterInduccionGuard(cluster_id.clone());
            let ids: Vec<String> = corrs.iter().map(|c| c.id.clone()).collect();
            if let Ok(analisis) = analizar_cluster_correcciones_ia(&corrs).await {
                let _ = tauri::async_runtime::spawn_blocking(move || {
                    aplicar_analisis_cluster_ia(&cluster_id, &ids, &analisis)
                })
                .await;
            }
        }
    }
}

pub(crate) fn disparar_induccion_y_consolidacion_en_segundo_plano(defensor: Option<String>) {
    // Inducción diferida por clústeres + consolidación periódica no bloqueantes en segundo plano
    tauri::async_runtime::spawn(async move {
        ejecutar_induccion_cluster_pendiente().await;

        let consolidacion_activa = tauri::async_runtime::spawn_blocking(|| {
            config::cargar_settings().consolidacion_ia_activa
        })
        .await
        .unwrap_or(false);
        if consolidacion_activa && intentar_reservar_consolidacion() {
            let _cons_guard = ConsolidacionGuard;
            let lote_opt = tauri::async_runtime::spawn_blocking(move || {
                evaluar_y_preparar_consolidacion_ia(defensor.as_deref())
            })
            .await
            .ok()
            .flatten();
            if let Some(lote) = lote_opt {
                if let Ok((res_cons, modelo_usado)) = consolidar_memoria_ia(&lote).await {
                    let _ = tauri::async_runtime::spawn_blocking(move || {
                        aplicar_consolidacion_ia(&lote, &res_cons, &modelo_usado)
                    })
                    .await;
                }
            }
        }
    });
}

#[tauri::command]
async fn cmd_autocompletar_ia(
    texto: String,
    defensor: Option<String>,
) -> Result<AiAudienciaOutput, String> {
    let resultado = extraer_datos_audiencia_ia_con_defensor(&texto, defensor.as_deref()).await?;
    // Si quedó algún clúster coherente listo (N >= 2) pendiente por falta de conexión previa,
    // se induce en segundo plano con 1 sola llamada agrupada (nunca con casos aislados N = 1).
    tauri::async_runtime::spawn(async move {
        ejecutar_induccion_cluster_pendiente().await;
    });
    Ok(resultado)
}

/// Compara lo que propuso la IA con lo que el usuario guardó, almacena la corrección en cola
/// de clústeres y ejecuta inducción agrupada con LLM únicamente cuando un patrón alcanza `N >= 2`.
fn combinar_con_uso_actual(resumen: ResumenAprendizaje) -> ResumenAprendizaje {
    let settings = config::cargar_settings();
    let uso = uso_catalogos::asegurar_uso_inicializado_actual();
    combinar_resumen_con_uso(resumen, &uso, &settings)
}

#[tauri::command]
async fn cmd_registrar_resultado_ia(
    texto: String,
    prediccion: AudienciaInput,
    final_usuario: AudienciaInput,
    reglas_inyectadas: Option<Vec<String>>,
    defensor: Option<String>,
    prediccion_local: Option<PrediccionLocalResumen>,
    raw_llm: Option<AudienciaInput>,
    heuristicas_aplicadas: Option<Vec<String>>,
    comentario_usuario: Option<String>,
) -> Result<ResumenAprendizaje, String> {
    let reglas_ids = reglas_inyectadas.unwrap_or_default();
    let heur_ids = heuristicas_aplicadas.unwrap_or_default();
    let def_para_bg = defensor.clone();
    let resumen = ejecutar_en_hilo_io(move || {
        let (res, _) = registrar_resultado_ia_rl(
            &texto,
            &prediccion,
            &final_usuario,
            &reglas_ids,
            defensor.as_deref(),
            prediccion_local.as_ref(),
            raw_llm.as_ref(),
            &heur_ids,
            comentario_usuario.as_deref(),
        )?;
        Ok(combinar_con_uso_actual(res))
    })
    .await?;

    disparar_induccion_y_consolidacion_en_segundo_plano(def_para_bg);

    Ok(resumen)
}

#[tauri::command]
async fn cmd_responder_aclaracion_ia(
    correccion_id: String,
    nota: String,
    es_dato_externo: Option<bool>,
) -> Result<ResumenAprendizaje, String> {
    if es_dato_externo.unwrap_or(false) {
        return ejecutar_en_hilo_io(move || {
            let res = marcar_dato_externo_en(&ruta_memoria(), &correccion_id)?;
            Ok(combinar_con_uso_actual(res))
        })
        .await;
    }

    let id_clon = correccion_id.clone();
    let nota_clon = nota.clone();
    let (mut resumen, corr_opt) = ejecutar_en_hilo_io(move || {
        guardar_nota_aclaracion_en(&ruta_memoria(), &id_clon, &nota_clon)
    })
    .await?;

    if let Some(corr) = corr_opt {
        if let Ok(mut analisis) = analizar_correccion_ia(&corr).await {
            analisis.necesita_aclaracion = false;
            let id_ref = corr.id;
            if let Ok(actualizado) =
                ejecutar_en_hilo_io(move || aplicar_analisis_en(&ruta_memoria(), &id_ref, &analisis))
                    .await
            {
                resumen = actualizado;
            }
        }
    }

    ejecutar_en_hilo_io(move || Ok(combinar_con_uso_actual(resumen))).await
}

fn normalizar_ambito_consolidacion(ambito: Option<&str>) -> String {
    match ambito {
        None => "*".to_string(),
        Some(s) if es_alcance_general(s) => "*".to_string(),
        Some(s) => {
            let dk = normalizar_clave_defensor(s);
            if dk.is_empty() {
                "*".to_string()
            } else {
                dk
            }
        }
    }
}

#[tauri::command]
async fn cmd_consolidar_memoria_ia(
    ambito: Option<String>,
) -> Result<DiagnosticoAprendizaje, String> {
    if !intentar_reservar_consolidacion() {
        return Err(
            "Ya hay una consolidación de memoria de IA en curso. Intente nuevamente en unos segundos."
                .to_string(),
        );
    }
    let _cons_guard = ConsolidacionGuard;

    let amb = normalizar_ambito_consolidacion(ambito.as_deref());
    let telemetria = TelemetriaDisparoConsolidacion {
        ambito: amb.clone(),
        manual: true,
        razones: vec!["consolidacion_manual".to_string()],
        ..Default::default()
    };

    let lote = ejecutar_en_hilo_io(move || {
        preparar_lote_consolidacion_en(&ruta_memoria(), &amb, telemetria, true).ok_or_else(|| {
            "Aún no hay reglas ni correcciones registradas en este ámbito para consolidar."
                .to_string()
        })
    })
    .await?;

    let (resultado, modelo_usado) = consolidar_memoria_ia(&lote).await?;
    ejecutar_en_hilo_io(move || {
        let _ = aplicar_consolidacion_ia(&lote, &resultado, &modelo_usado)?;
        Ok(obtener_diagnostico_aprendizaje())
    })
    .await
}

#[tauri::command]
async fn cmd_descartar_aclaracion_ia(correccion_id: String) -> Result<ResumenAprendizaje, String> {
    ejecutar_en_hilo_io(move || {
        let resumen = descartar_aclaracion_en(&ruta_memoria(), &correccion_id)?;
        Ok(combinar_con_uso_actual(resumen))
    })
    .await
}

#[tauri::command]
async fn cmd_resumen_aprendizaje_ia() -> Result<ResumenAprendizaje, String> {
    ejecutar_en_hilo_io(|| Ok(obtener_resumen_aprendizaje())).await
}

#[tauri::command]
async fn cmd_diagnostico_aprendizaje_ia(
    ambito: Option<String>,
) -> Result<DiagnosticoAprendizaje, String> {
    ejecutar_en_hilo_io(move || Ok(obtener_diagnostico_aprendizaje_ambito(ambito.as_deref()))).await
}

#[tauri::command]
async fn cmd_exportar_aprendizaje_ia() -> Result<String, String> {
    ejecutar_en_hilo_io(exportar_aprendizaje_ia).await
}

#[tauri::command]
async fn cmd_exportar_paquete(tipo_paquete: String) -> Result<String, String> {
    ejecutar_en_hilo_io(move || exportar_paquete(&tipo_paquete)).await
}

#[tauri::command]
async fn cmd_inspeccionar_importacion(
    contenido_b64: String,
) -> Result<ResumenInspeccionImportacion, String> {
    ejecutar_en_hilo_io(move || inspeccionar_importacion(&contenido_b64)).await
}

#[tauri::command]
async fn cmd_importar_paquete(
    contenido_b64: String,
    modo_conflicto: String,
    importar_config: bool,
) -> Result<ResultadoImportacion, String> {
    ejecutar_en_hilo_io(move || importar_paquete(&contenido_b64, &modo_conflicto, importar_config))
        .await
}

#[tauri::command]
async fn cmd_leer_archivo_exportado(ruta: String) -> Result<rutas::ArchivoExportado, String> {
    ejecutar_en_hilo_io(move || rutas::leer_archivo_exportado(&ruta)).await
}

#[tauri::command]
async fn cmd_limpiar_archivo_exportado(ruta: String) -> Result<(), String> {
    ejecutar_en_hilo_io(move || rutas::limpiar_archivo_exportado(&ruta)).await
}

#[tauri::command]
async fn cmd_obtener_estadisticas(
    anio: Option<i32>,
    mes: Option<u32>,
    archivo: Option<String>,
    defensor: Option<String>,
) -> Result<EstadisticasGlobales, String> {
    ejecutar_en_hilo_io(move || obtener_estadisticas_globales(anio, mes, archivo, defensor)).await
}

#[tauri::command]
async fn cmd_agregar_hecho_ia(
    ambito: Option<String>,
    categoria: String,
    contenido: String,
) -> Result<DiagnosticoAprendizaje, String> {
    ejecutar_en_hilo_io(move || agregar_hecho_usuario(ambito.as_deref(), &categoria, &contenido))
        .await
}

#[tauri::command]
async fn cmd_eliminar_hecho_ia(hecho_id: String) -> Result<DiagnosticoAprendizaje, String> {
    ejecutar_en_hilo_io(move || eliminar_hecho_semantico(&hecho_id)).await
}

#[tauri::command]
async fn cmd_eliminar_item_playbook_ia(item_id: String) -> Result<DiagnosticoAprendizaje, String> {
    ejecutar_en_hilo_io(move || eliminar_item_playbook(&item_id)).await
}

#[tauri::command]
async fn cmd_gestionar_criterio_ia(
    accion: String,
    tipo_objeto: String,
    id: String,
    texto_nuevo: Option<String>,
    ambito_nuevo: Option<String>,
    ambito_actual: Option<String>,
) -> Result<DiagnosticoAprendizaje, String> {
    ejecutar_en_hilo_io(move || {
        gestionar_criterio_ia(
            &accion,
            &tipo_objeto,
            &id,
            texto_nuevo.as_deref(),
            ambito_nuevo.as_deref(),
            ambito_actual.as_deref(),
        )
    })
    .await
}

#[tauri::command]
async fn cmd_eliminar_alias_ia(
    campo: String,
    entrada_norm: String,
    canonico: String,
    defensor_alcance: String,
    ambito_actual: Option<String>,
) -> Result<DiagnosticoAprendizaje, String> {
    ejecutar_en_hilo_io(move || {
        eliminar_alias_ia(
            &campo,
            &entrada_norm,
            &canonico,
            &defensor_alcance,
            ambito_actual.as_deref(),
        )
    })
    .await
}

#[tauri::command]
async fn cmd_configurar_completitud_campo_ia(
    ambito: Option<String>,
    campo: String,
    modo: String,
) -> Result<DiagnosticoAprendizaje, String> {
    ejecutar_en_hilo_io(move || configurar_completitud_campo_ia(ambito.as_deref(), &campo, &modo))
        .await
}

#[tauri::command]
async fn cmd_reiniciar_memoria_ambito(
    ambito: Option<String>,
) -> Result<DiagnosticoAprendizaje, String> {
    ejecutar_en_hilo_io(move || reiniciar_memoria_ambito(ambito.as_deref())).await
}

#[tauri::command]
async fn cmd_registrar_descarte_falta_info_ia(
    texto: String,
    prediccion: AudienciaInput,
    defensor: Option<String>,
    prediccion_local: Option<PrediccionLocalResumen>,
    comentario_usuario: Option<String>,
) -> Result<ResumenAprendizaje, String> {
    ejecutar_en_hilo_io(move || {
        let res = registrar_descarte_falta_info(
            &texto,
            &prediccion,
            defensor.as_deref(),
            prediccion_local.as_ref(),
            comentario_usuario.as_deref(),
        )?;
        Ok(combinar_con_uso_actual(res))
    })
    .await
}

#[tauri::command]
async fn cmd_obtener_estado_drive() -> Result<EstadoDriveSync, String> {
    ejecutar_en_hilo_io(|| Ok(obtener_estado_drive_sync())).await
}

#[tauri::command]
async fn cmd_guardar_config_drive(
    auto_sync: bool,
    client_id_custom: Option<String>,
) -> Result<EstadoDriveSync, String> {
    ejecutar_en_hilo_io(move || guardar_config_drive_sync(auto_sync, client_id_custom)).await
}

#[tauri::command]
async fn cmd_conectar_drive_desktop(
    client_id_override: Option<String>,
) -> Result<EstadoDriveSync, String> {
    conectar_google_drive_desktop(client_id_override).await
}

#[tauri::command]
async fn cmd_preparar_auth_drive_android(
    client_id_override: Option<String>,
) -> Result<InicioAuthAndroid, String> {
    ejecutar_en_hilo_io(move || preparar_auth_google_drive_android(client_id_override)).await
}

#[tauri::command]
async fn cmd_completar_auth_drive_android(
    code: String,
    state: String,
) -> Result<EstadoDriveSync, String> {
    completar_auth_google_drive_android(code, state).await
}

#[tauri::command]
async fn cmd_conectar_drive_token(
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<i64>,
) -> Result<EstadoDriveSync, String> {
    conectar_google_drive_desde_token(access_token, refresh_token, expires_in).await
}

#[tauri::command]
async fn cmd_desconectar_drive() -> Result<EstadoDriveSync, String> {
    ejecutar_en_hilo_io(desconectar_google_drive).await
}

#[tauri::command]
async fn cmd_sincronizar_drive() -> Result<ResultadoDriveSync, String> {
    sincronizar_google_drive().await
}

#[tauri::command]
async fn cmd_sincronizar_drive_al_cerrar(forzar: Option<bool>) -> Result<bool, String> {
    sincronizar_al_salir_o_fondo(forzar.unwrap_or(true)).await
}

#[tauri::command]
async fn cmd_obtener_capacidad_planilla(nombre_archivo: String) -> Result<CapacidadPlanilla, String> {
    ejecutar_en_hilo_io(move || obtener_capacidad_planilla(&nombre_archivo)).await
}

#[tauri::command]
async fn cmd_preparar_lote_masivo(
    app: tauri::AppHandle,
    archivo_destino: String,
    texto_directo: Option<String>,
    archivo_nombre: Option<String>,
    archivo_b64: Option<String>,
    archivos: Option<Vec<masivo::ArchivoMasivoInput>>,
) -> Result<masivo::LoteMasivo, String> {
    masivo::preparar_lote_masivo_con_app(
        Some(&app),
        archivo_destino,
        texto_directo,
        archivo_nombre,
        archivo_b64,
        archivos,
    )
    .await
}

#[tauri::command]
async fn cmd_procesar_lote_masivo(app: tauri::AppHandle) -> Result<masivo::LoteMasivo, String> {
    masivo::procesar_lote_masivo(app).await
}

#[tauri::command]
async fn cmd_obtener_lote_masivo_activo() -> Result<Option<masivo::LoteMasivo>, String> {
    ejecutar_en_hilo_io(|| Ok(masivo::obtener_lote_masivo_activo())).await
}

#[tauri::command]
async fn cmd_guardar_edicion_caso_masivo(
    caso_id: String,
    datos_finales: AudienciaInput,
    comentario_usuario: Option<String>,
) -> Result<masivo::LoteMasivo, String> {
    ejecutar_en_hilo_io(move || {
        masivo::guardar_edicion_caso_masivo(&caso_id, datos_finales, comentario_usuario)
    })
    .await
}

#[tauri::command]
async fn cmd_enviar_caso_masivo(
    caso_id: String,
    datos_finales: AudienciaInput,
    comentario_usuario: Option<String>,
    permitir_duplicado: bool,
) -> Result<masivo::ResultadoEnvioMasivo, String> {
    let res = ejecutar_en_hilo_io(move || {
        masivo::enviar_caso_masivo(&caso_id, datos_finales, comentario_usuario, permitir_duplicado)
    })
    .await?;
    let def_para_bg = {
        let d = res.lote.defensor.trim();
        if d.is_empty() {
            None
        } else {
            Some(d.to_string())
        }
    };
    disparar_induccion_y_consolidacion_en_segundo_plano(def_para_bg);
    Ok(res)
}

#[tauri::command]
async fn cmd_rechazar_caso_masivo(
    caso_id: String,
    comentario_usuario: Option<String>,
) -> Result<masivo::LoteMasivo, String> {
    ejecutar_en_hilo_io(move || masivo::rechazar_caso_masivo(&caso_id, comentario_usuario)).await
}

#[tauri::command]
async fn cmd_confirmar_duplicado_masivo(
    caso_id: String,
    comentario_usuario: Option<String>,
) -> Result<masivo::LoteMasivo, String> {
    ejecutar_en_hilo_io(move || {
        masivo::confirmar_duplicado_caso_masivo(&caso_id, comentario_usuario)
    })
    .await
}

#[tauri::command]
async fn cmd_descartar_no_audiencia_masivo(
    caso_id: String,
    comentario_usuario: Option<String>,
) -> Result<masivo::LoteMasivo, String> {
    ejecutar_en_hilo_io(move || {
        masivo::descartar_no_audiencia_caso_masivo(&caso_id, comentario_usuario)
    })
    .await
}

#[tauri::command]
async fn cmd_reevaluar_pendientes_masivo(
    app: tauri::AppHandle,
) -> Result<masivo::LoteMasivo, String> {
    ejecutar_induccion_cluster_pendiente().await;
    masivo::reevaluar_pendientes_masivo(app).await
}

#[tauri::command]
async fn cmd_editar_recien_enviado_masivo(
    caso_id: String,
    datos_finales: AudienciaInput,
    comentario_usuario: Option<String>,
    permitir_duplicado: bool,
) -> Result<masivo::ResultadoEnvioMasivo, String> {
    let res = ejecutar_en_hilo_io(move || {
        masivo::editar_recien_enviado_masivo(
            &caso_id,
            datos_finales,
            comentario_usuario,
            permitir_duplicado,
        )
    })
    .await?;
    let def_para_bg = {
        let d = res.lote.defensor.trim();
        if d.is_empty() {
            None
        } else {
            Some(d.to_string())
        }
    };
    disparar_induccion_y_consolidacion_en_segundo_plano(def_para_bg);
    Ok(res)
}

#[tauri::command]
async fn cmd_deshacer_envio_masivo(
    caso_id: String,
) -> Result<masivo::ResultadoEnvioMasivo, String> {
    ejecutar_en_hilo_io(move || masivo::deshacer_envio_masivo(&caso_id)).await
}

#[tauri::command]
async fn cmd_limpiar_lote_masivo() -> Result<(), String> {
    ejecutar_en_hilo_io(masivo::limpiar_lote_masivo).await
}

#[tauri::command]
async fn cmd_verificar_actualizacion() -> Result<actualizaciones::InfoActualizacion, String> {
    actualizaciones::verificar_actualizacion().await
}

#[tauri::command]
fn cmd_abrir_tienda_actualizaciones_linux() -> Result<String, String> {
    actualizaciones::abrir_tienda_actualizaciones_linux()
}

#[tauri::command]
fn cmd_abrir_url_actualizacion(url: String) -> Result<(), String> {
    actualizaciones::abrir_url_actualizacion(&url)
}

#[tauri::command]
async fn cmd_descargar_apk_actualizacion(
    url: String,
    nombre_archivo: String,
    sha256_esperado: String,
) -> Result<String, String> {
    actualizaciones::descargar_apk_actualizacion(&url, &nombre_archivo, &sha256_esperado).await
}

#[cfg(not(mobile))]
static CIERRE_SYNC_EN_CURSO: AtomicBool = AtomicBool::new(false);

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default().setup(|app| {
        rutas::inicializar_rutas_tauri(app);
        #[cfg(not(mobile))]
        {
            use tauri::Manager;
            let app_handle = app.handle().clone();
            match instancia_unica::acquire_lock(move || {
                if let Some(win) = app_handle.get_webview_window("main") {
                    let _ = win.unminimize();
                    let _ = win.show();
                    let _ = win.set_focus();
                }
            }) {
                Ok(guard) => {
                    app.manage(guard);
                }
                Err(instancia_unica::InstanceLockError::AlreadyRunning(_)) => {
                    std::process::exit(0);
                }
                Err(instancia_unica::InstanceLockError::Io(e)) => {
                    eprintln!("[Lokus] Aviso: no se pudo adquirir bloqueo de instancia única: {}", e);
                }
            }
        }
        Ok(())
    });

    #[cfg(not(mobile))]
    let builder = builder.on_window_event(|window, event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            if !debe_sincronizar_al_cerrar() {
                return;
            }
            if CIERRE_SYNC_EN_CURSO.swap(true, Ordering::SeqCst) {
                return;
            }
            api.prevent_close();
            let _ = window.emit("drive://sincronizando-cierre", true);
            let win = window.clone();
            tauri::async_runtime::spawn(async move {
                let _ = sincronizar_al_cerrar_si_habilitado().await;
                let _ = win.destroy();
            });
        }
    });

    #[cfg(mobile)]
    let builder = builder.on_window_event(|_window, event| {
        if let tauri::WindowEvent::Focused(false) = event {
            if debe_sincronizar_al_cerrar() {
                tauri::async_runtime::spawn(async move {
                    let _ = sincronizar_al_salir_o_fondo(false).await;
                });
            }
        }
    });

    builder
        .invoke_handler(tauri::generate_handler![
            cmd_listar_archivos,
            cmd_listar_carpetas,
            cmd_obtener_orden_carpetas,
            cmd_guardar_orden_carpetas,
            cmd_obtener_colores_carpetas,
            cmd_guardar_color_carpeta,
            cmd_crear_carpeta,
            cmd_renombrar_carpeta,
            cmd_eliminar_carpeta,
            cmd_mover_archivo,
            cmd_renombrar_archivo,
            cmd_crear_archivo,
            cmd_eliminar_archivo,
            cmd_eliminar_estadistica_archivada,
            cmd_descargar_archivo,
            cmd_leer_archivo,
            cmd_actualizar_defensor_archivo,
            cmd_guardar_audiencia,
            cmd_actualizar_audiencia,
            cmd_eliminar_registro,
            cmd_listar_respaldos,
            cmd_restaurar_respaldo,
            cmd_obtener_estadisticas,
            cmd_obtener_config,
            cmd_guardar_config,
            cmd_guardar_tema,
            cmd_agregar_defensor,
            cmd_renombrar_defensor,
            cmd_eliminar_defensor,
            cmd_agregar_juzgado,
            cmd_eliminar_juzgado,
            cmd_agregar_tipo_audiencia,
            cmd_eliminar_tipo_audiencia,
            cmd_autocompletar_ia,
            cmd_registrar_resultado_ia,
            cmd_responder_aclaracion_ia,
            cmd_descartar_aclaracion_ia,
            cmd_resumen_aprendizaje_ia,
            cmd_diagnostico_aprendizaje_ia,
            cmd_consolidar_memoria_ia,
            cmd_exportar_aprendizaje_ia,
            cmd_exportar_paquete,
            cmd_inspeccionar_importacion,
            cmd_importar_paquete,
            cmd_leer_archivo_exportado,
            cmd_limpiar_archivo_exportado,
            cmd_agregar_hecho_ia,
            cmd_eliminar_hecho_ia,
            cmd_eliminar_item_playbook_ia,
            cmd_gestionar_criterio_ia,
            cmd_eliminar_alias_ia,
            cmd_configurar_completitud_campo_ia,
            cmd_reiniciar_memoria_ambito,
            cmd_registrar_descarte_falta_info_ia,
            cmd_obtener_estado_drive,
            cmd_guardar_config_drive,
            cmd_conectar_drive_desktop,
            cmd_preparar_auth_drive_android,
            cmd_completar_auth_drive_android,
            cmd_conectar_drive_token,
            cmd_desconectar_drive,
            cmd_sincronizar_drive,
            cmd_sincronizar_drive_al_cerrar,
            cmd_obtener_capacidad_planilla,
            cmd_preparar_lote_masivo,
            cmd_procesar_lote_masivo,
            cmd_obtener_lote_masivo_activo,
            cmd_guardar_edicion_caso_masivo,
            cmd_enviar_caso_masivo,
            cmd_rechazar_caso_masivo,
            cmd_confirmar_duplicado_masivo,
            cmd_descartar_no_audiencia_masivo,
            cmd_reevaluar_pendientes_masivo,
            cmd_editar_recien_enviado_masivo,
            cmd_deshacer_envio_masivo,
            cmd_limpiar_lote_masivo,
            cmd_verificar_actualizacion,
            cmd_abrir_tienda_actualizaciones_linux,
            cmd_abrir_url_actualizacion,
            cmd_descargar_apk_actualizacion,
        ])
        .run(tauri::generate_context!())
        .expect("error al ejecutar la aplicación Tauri");
}

#[cfg(test)]
mod tests {
    use super::validar_datos_creacion_archivo;

    #[test]
    fn test_validar_datos_creacion_archivo_exige_defensor_y_nombre() {
        assert!(validar_datos_creacion_archivo("", Some("Dra. Ana Pérez")).is_err());
        assert!(validar_datos_creacion_archivo("   ", Some("Dra. Ana Pérez")).is_err());

        let err_none = validar_datos_creacion_archivo("enero_2026", None).unwrap_err();
        assert!(err_none.contains("Defensor Público"), "{}", err_none);
        assert!(validar_datos_creacion_archivo("enero_2026", Some("")).is_err());
        assert!(validar_datos_creacion_archivo("enero_2026", Some("   \t  ")).is_err());

        let (nombre, defensor) =
            validar_datos_creacion_archivo("  enero_2026  ", Some("  Dra. Ana Pérez  "))
                .expect("debe aceptar nombre y defensor válidos");
        assert_eq!(nombre, "enero_2026");
        assert_eq!(defensor, "Dra. Ana Pérez");
    }

    #[test]
    fn test_normalizar_ambito_consolidacion_y_renombrado() {
        use super::normalizar_ambito_consolidacion;
        assert_eq!(normalizar_ambito_consolidacion(None), "*");
        assert_eq!(normalizar_ambito_consolidacion(Some("  ")), "*");
        assert_eq!(normalizar_ambito_consolidacion(Some(" * ")), "*");
        assert_eq!(
            normalizar_ambito_consolidacion(Some("Dr. José Daniel")),
            "jose daniel"
        );
        assert_eq!(
            normalizar_ambito_consolidacion(Some("Defensor Público")),
            "defensor publico"
        );
    }
}
