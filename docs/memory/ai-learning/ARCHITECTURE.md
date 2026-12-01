# Arquitectura del Sistema de Autoaprendizaje de IA — Lokus

> Referencia rápida para ubicar funciones, estructuras y flujos sin releer `aprendizaje.rs` (~19k líneas), `ai.rs` (~5.7k), `estadistica_ia.rs` (~4.2k) y `patrones_abreviacion.rs` (~3.7k) completos.
> Principios rectores en [`../../AI_LEARNING_PHILOSOPHY.md`](../../AI_LEARNING_PHILOSOPHY.md).

---

## 1. Mapa de Módulos y Símbolos Clave

| Módulo | Responsabilidad principal | Símbolos / Funciones clave |
| :--- | :--- | :--- |
| `src-tauri/src/aprendizaje.rs` | Memoria `v5` (`ia_aprendizaje.json`), aislamiento por defensor, créditos RL, consolidación ACE/Mem0, anonimización, export/sync | `MemoriaAprendizaje` (~L1013), `memoria_base_embebida` (~L1354), `brazo_heuristica_efectivo` (~L1700), `upsert_hecho_semantico` (~L1893), `aplicar_accion_playbook` (~L1954), `normalizar_y_fusionar_defensores` (~L2457), `renombrar_defensor_en_memoria_struct` (~L2860), `seleccionar_contexto_detallado_para_defensor` (~L4280), `Anonimizador` (~L6070), `actualizar_estado_page_hinkley` (~L6710), `actualizar_metricas_y_credito` (~L6975), `registrar_resultado_con_rl_en` (~L8810), `registrar_descarte_falta_info_en` (~L9165), `construir_diagnostico_para_ambito` (~L10500), `exportar_aprendizaje_completo_con_priors_en` (~L10980), `fusionar_memoria_ia_structs` (~L11790), `gestionar_criterio_ia_en` (~L13100), `reiniciar_memoria_ambito_en` (~L13400) |
| `src-tauri/src/estadistica_ia.rs` | Clasificadores online (`AdaGrad` L2 + `BM25 k-NN`), alias Beta, calibrador de confianza/suficiencia | `extraer_features_texto` (~L63), `texto_contiene_indicio_juzgado` (~L403), `actualizar_alias_y_preferencias_en_memoria_para_defensor` (~L845), `seleccionar_candidatos_prompt_con_base_para_defensor` (~L1145), `resolver_hora_con_prior` (~L1473), `MotorEstadisticoLocal::entrenar_desde_memorias_para_defensor` (~L1562), `evaluar_confianza_y_suficiencia` (~L2467), `actualizar_calibrador_en_memoria` (~L2670) |
| `src-tauri/src/patrones_abreviacion.rs` | Detección e inducción de abreviaciones exactas y parametrizadas `{N}` / `{X}` | `inducir_patrones_abreviacion_para_defensor` (~L1500), `resolver_abreviaciones_y_patrones_en_texto` (~L2251), `resolver_abreviacion_exacta_unica_en_texto` (~L2710) |
| `src-tauri/src/ai.rs` | Preprocesado jerga, prompts cacheados, llamadas OpenAI/Gemini, autoverificación selectiva, arbitraje híbrido | `expandir_abreviaciones_y_compacto` (~L142), `inferir_motivos` (~L262), `construir_system_prompt_extraccion` (~L1205), `consultar_json_proveedor_con_cache` (~L2300), `arbitrar_salida_hibrida_con_base_catalogos_y_pred` (~L2832), `detectar_motivos_autoverificacion` (~L3295), `preparar_contexto_extraccion_defensor` (~L3446), `extraer_datos_audiencia_con_contexto` (~L3506) |
| `src-tauri/src/excel.rs` | Priors Excel `.lokus_priors.json` (`v3`) y `GrafoAsociaciones` por defensor/sigla/DANE | `actualizar_priors_incremental_con_defensor_en` (~L2860), `top_juzgados_frecuentes_defensor` (~L2993), `cargar_priors_actuales` (~L3034) |
| `src-tauri/src/masivo.rs` | Procesamiento por lotes (`.pdf`/`.docx`/`.txt`/`.csv`), segmentación, workers, duplicados, feedback masivo | `segmentar_casos_hibrido` (~L973), `aplicar_resultado_ia_a_caso` (~L1068), `ejecutar_workers_sobre_lote` (~L1281), `enviar_caso_masivo` (~L1443), `rechazar_caso_masivo` (~L1570), `confirmar_duplicado_caso_masivo` (~L1715), `editar_recien_enviado_masivo` (~L1725), `deshacer_envio_masivo` (~L1810) |
| `src-tauri/src/uso_catalogos.rs` | Analítica histórica de uso de catálogos (`config/uso_catalogos.json`) para exportación y Drive (no consumida en inferencia) | `registrar_delta_audiencia_actual`, `fusionar_snapshot_instancia_en` (~L1121), `fusionar_uso_importado_en` (~L1151) |
| `src-tauri/src/ingesta.rs` | CLI mantenedor (`lokus_ingestar`) para curar `resources/aprendizaje_base.json` e `ingesta_ledger.json` | `aplicar_paquete_a_ledger` (~L783), `recalcular_agregados_ledger` (~L1179), `compactar_y_actualizar_memoria_base` (~L1489), `ejecutar_ingesta` (~L2242) |

---

## 2. Arquitectura de Memoria por Niveles (`MemoriaAprendizaje v5`)

El almacenamiento persistente vive en `app_data_dir/config/ia_aprendizaje.json` (merge aditivo sobre `resources/aprendizaje_base.json`), mapeando directamente la taxonomía cognitiva estándar:

1. **Memoria Episódica (experiencias fechadas y anonimizadas):**
   - `correcciones` (tope `MAX_CORRECCIONES = 1000`): errores corregidos por usuario con `texto_original` (anonimizado al exportar), `prediccion`, `final_usuario`, `campos`, `nota_usuario`, `defensor_clave`.
   - `ejemplos_aciertos` (tope `MAX_ACIERTOS_EJEMPLOS = 600`): envíos sin error para recuperación contrastiva few-shot.
   - `cola_induccion` (tope `80` clústeres): agrupación de correcciones por firma de error para inducir reglas al alcanzar `>= 2`.
2. **Memoria Semántica (hechos, alias y preferencias por ámbito `*` o defensor):**
   - `hechos_semanticos`: reglas declarativas / notas del usuario (`N=1`, `usuario_directo`) o sintetizadas en consolidación; inyección de hasta `12` hechos activos en system prompt.
   - `tabla_alias` (tope en escritura `MAX_ALIAS = 180`): mapeo bayesiano `Beta(1.0, 1.2)` de abreviaciones a despachos/tipos canónicos; umbral `q10 >= 0.30` (exacto) / `>= 0.22` (activo para inducción).
   - `preferencias_estilo` / `preferencias_por_defensor`: estilo de observaciones (`se_fija_aplazamiento`, `incluir_reprogramacion`, prioridad AM/PM, etc.).
   - `perfil_completitud_defensor`: tasas empíricas `Beta` y modo `"auto" | "exigir" | "opcional"` sobre qué campos exige cada defensor para no marcar `falta_info`.
   - `.lokus_priors.json` (`GrafoAsociaciones`): frecuencia de despachos, siglas cortas y vínculo `radicado/DANE -> juzgado_habitual`.
3. **Memoria Procedimental (reglas de prompt, playbook y brazos de decisión):**
   - `reglas` (tope `MAX_REGLAS = 150`, máx. `8` inyectadas): ciclo `candidata -> prueba -> activa <-> cuarentena -> retirada`, con decaimiento exponencial por evento (`lambda = 0.96`, `MAX_ESS_N = 12.0`).
   - `playbook_items` (máx. `30` activos/ámbito, secciones `siglas_y_despachos`, `criterios_realizada_motivo`, `estilo_observaciones`, `general`): ítems vivos estilo ACE con contadores `util`/`danino` reversibles (tope `util <= 12`, caída a `2/3` por fallo, desactivación tras `>= 4` fallos consistentes).
   - `politica_heuristicas` (`BrazoHeuristica`, `9` brazos): bandidos Bernoulli con atribución causal entre `raw_llm` y salida final.
   - `calibrador_confianza` / `calibradores_por_defensor` (`CalibradorOnline`): regresión logística online L2 para `confianza_global` (`9` features/campo) y `prob_subible` (`8` features).
   - Gobernanza de borrado: `tombstones_reglas`, `tombstones_alias`, `tombstones_perfiles` y `resets_por_ambito` (LWW anti-resurrección en sync).

---

## 3. Pipeline Extremo a Extremo (Inferencia → Calibración → Aprendizaje)

1. **Preparación de contexto** (`preparar_contexto_extraccion_defensor`): una vez por clic en formulario normal o compartida (`Arc`) por lote en Masivo. Entrena `MotorEstadisticoLocal` (4 épocas cronológicas), carga `top_juzgados_frecuentes_defensor` (`<= 20`), construye system prompt estable + `prompt_cache_key` por defensor e inyecta playbook/hechos (`<= 900` chars general, `<= 1200` chars defensor).
2. **Preprocesado y recuperación local** (`extraer_datos_audiencia_con_contexto`):
   - `expandir_abreviaciones_y_compacto` genera `texto_pre` para prompt/candidatos (conservando `texto` crudo para memoria y árbitro).
   - `seleccionar_contexto_detallado_para_defensor` (BM25 + trigramas + MMR + 1 slot Thompson + `pista_pendiente` si similitud `>= 0.72`).
   - `seleccionar_candidatos_prompt_con_base_para_defensor` + `resolver_abreviaciones_y_patrones_en_texto` (con respeto a retracciones del defensor sobre `"*"`).
3. **Llamada LLM + Autoverificación selectiva** (`consultar_json_proveedor_con_cache`): OpenAI/Gemini JSON estricto + segunda pasada selectiva (`detectar_motivos_autoverificacion`, 6 disparadores) solo cuando hay sospecha de alucinación o desacuerdo local fuerte (`>= 0.78`, `>= 12` muestras).
4. **Arbitraje y Calibración** (`arbitrar_salida_hibrida_con_base_catalogos_y_pred` → `evaluar_confianza_y_suficiencia`):
   - Normaliza campos, resuelve catálogos y aplica heurísticas post-LLM.
   - Estima `confianza_por_campo`, `confianza_global` (moderada por escepticismo inicial en audiencias reales y atenuación `* 0.88` ante drift PH) y `prob_subible` → `banda_triaje` (`"falta_info_segura" | "posible_falta_info" | "listo_revisar"`).
5. **Retroalimentación y Consolidación**:
   - **Formulario normal (`cmd_registrar_resultado_ia`):** `registrar_resultado_ia_rl` actualiza métricas, `Page-Hinkley`, `BrazoHeuristica` (`raw_llm` vs `final`), reglas/playbook, preferencias, alias, calibrador (con learning rates diferenciados entre aceptación silenciosa y edición manual), perfil de completitud y comentarios (`N=1`); dispara en segundo plano inducción de clúster (`N >= 2`) y consolidación ACE/Mem0 cuando la presión de Shannon supera el umbral con histéresis.
   - **Procesos Masivos (`masivo.rs`):** `aplicar_resultado_ia_a_caso` deja que el calibrador del defensor supere preguntas crudas de `falta_info` cuando `prob_subible >= 0.65`; `enviar_caso_masivo` guarda `prediccion_original` y registra RL una única vez (`aprendizaje_registrado`) incluso cuando el usuario pasa un caso desde *Falta información* con **«Enviar así»**, `rechazar_caso_masivo` llama `registrar_descarte_falta_info` (entrenando calibrador de suficiencia + `perfil_completitud_defensor` + comentario), `confirmar_duplicado_caso_masivo` refuerza extracción/comentario sin duplicar Excel ni contaminar `falta_info`, `editar_recien_enviado_masivo` registra solo el delta posterior al envío, y `deshacer_envio_masivo` revierte Excel/priors/uso y restaura `prediccion_original`.
   - **Exportación y Nube:** `Anonimizador` protege procesados/radicados/teléfonos/cédulas conservando nombres de defensores en `lokus_aprendizaje_ia_*.json` y en Drive `appDataFolder` (`fusionar_memoria_ia_structs` idempotente).
