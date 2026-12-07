# Auditoría Profunda de Autoaprendizaje IA y Hoja de Ruta (`2026-12-06`, `v5.5.0`)

> Contrastación directa de `src-tauri/src/{aprendizaje,estadistica_ia,ai,patrones_abreviacion,masivo,excel,ingesta,uso_catalogos,lib}.rs` contra [`../../AI_LEARNING_PHILOSOPHY.md`](../../AI_LEARNING_PHILOSOPHY.md).

---

## 1. Matriz de Cumplimiento: Filosofía vs Código

| Principio de `AI_LEARNING_PHILOSOPHY.md` | Estado actual | Veredicto técnico |
| :--- | :--- | :--- |
| **1. Nada inamovible / aprendizaje reversible** | **Cumplido** | Reglas, hechos, alias, heurísticas (con retorno a `"auto"`), `PlaybookItem` (`<= 4` fallos) y patrones retractados (con descuento en `consistencia`) son reversibles mediante `tombstones_reglas` (`id|ambito`) y `resets_por_ambito` LWW. *Nota de diseño:* `ingesta.rs` conserva protección de `base_invariante` al curar `aprendizaje_base.json` y `HechoSemantico` directo se retira manualmente desde UI. |
| **2. Especificidad real por defensor** | **Cumplido** | Aislamiento completo por defensor: reglas `base-*` clonadas con `tombstones_reglas` compuestos `id|ambito`, `page_hinkley_por_defensor` separado por ámbito, `item_bloqueado_por_reset` propagado en `perfil_completitud_efectivo_para_defensor` y `formatear_playbook_y_hechos_para_prompt`, y bloqueo de herencia `"*"`/grafo Excel ante retracciones locales en `patrones_abreviacion.rs`. |
| **3. Escepticismo inicial (*Cold-Start*) y deriva** | **Cumplido** | Sin inflación `8x` en `muestras_confianza`, combinación convexa `lam_g*(1-lam_d)`, atenuación `* 0.88` por drift crítico aislado en `page_hinkley_por_defensor` y telemetría empírica Brier/ECE (`CalibracionDiagnostico`). |
| **4. Falta de info como criterio del usuario** | **Cumplido y enlazado** | `registrar_descarte_falta_info_en` actualiza `perfil_completitud_defensor` además del calibrador de suficiencia y notas `>= 6` chars, respetando `resets_por_ambito`. |
| **5. Frecuencia != verdad / Cero alucinación** | **Cumplido** | Captura temprana de `raw_llm_snap` antes del arbitraje; backfill de `tipo_habitual` y `juzgado_habitual` restringido a evidencia/indicio específico (`texto_contiene_indicio_juzgado_especifico`); `\bSE FIJO\b` contextual; `mantener_cto` causal; fallback de `motivo` sometido a `!drift_motivo && heur_activa("override_local_motivo")`. |
| **6. Señales diferenciadas y paridad Masivo** | **Cumplido** | Calibrador diferencia aceptación silenciosa vs edición; `confirmar_duplicado_caso_masivo` usa `registrar_confirmacion_duplicado[_en]` sin inflar `aciertos` ni `CalibradorOnline`; envíos/ediciones en Masivo comparten `disparar_induccion_y_consolidacion_en_segundo_plano` y `reevaluar_pendientes_masivo` induce clústeres pendientes antes de reevaluar. |
| **7. Transparencia e inspeccionabilidad** | **Cumplido** | `construir_diagnostico_para_ambito` y `gestionar_criterio_ia_en` usan `memoria_base_embebida()` de forma consistente; el panel `ConfigIaModal.svelte` expone criterios editables, retorno `"auto"` en heurísticas y `calibracion_telemetria` (Brier/ECE). |

---

## 2. Correcciones Aplicadas en Cierre `v5.5.0` (`2026-12-06`)

### Prioridad Alta (`P1`) — **RESUELTO**
1. **Captura temprana de `raw_llm_snap` y cierre de bypasses de bandidos/alucinación (`src-tauri/src/ai.rs`):**
   - `arbitrar_salida_hibrida_con_base_catalogos_y_pred` construye `raw_llm_snap` inmediatamente tras parsear y canonizar los campos del LLM, **antes** de aplicar `proc_vinculado`, priors o heurísticas.
   - Bloqueado backfill incondicional de `tipo_habitual` y `juzgado_habitual` cuando falta indicio específico (`texto_contiene_indicio_juzgado_especifico` en `estadistica_ia.rs`).
   - Cableado causal de `mantener_cto` mediante `normalizar_juzgado_catalogo_con_cto` / `normalizar_clave_juzgado_flexible_con_cto`.
   - Regla contextual para `\bSE FIJO\b` en `expandir_abreviaciones_y_compacto` y sujeción del fallback de `motivo` a `!motor_pred.drift_motivo && heur_activa("override_local_motivo")`.
2. **Paridad de inducción en Masivo y señal en `"Sí, duplicado"` (`src-tauri/src/aprendizaje.rs`, `src-tauri/src/masivo.rs`, `src-tauri/src/lib.rs`):**
   - Añadido `registrar_confirmacion_duplicado_en` / `registrar_confirmacion_duplicado` en `aprendizaje.rs` (promueve `comentario_usuario` sin tocar `aciertos`, `metricas_campos`, `metricas_por_defensor` ni `CalibradorOnline`) y conectado desde `masivo::confirmar_duplicado_caso_en`.
   - Extraído `lib::disparar_induccion_y_consolidacion_en_segundo_plano`, invocado en `cmd_registrar_resultado_ia`, `cmd_enviar_caso_masivo` y `cmd_editar_recien_enviado_masivo`, más inducción de clústeres antes de `reevaluar_pendientes_masivo`.
3. **Propagación de retracciones a patrones parametrizados y consistencia (`src-tauri/src/patrones_abreviacion.rs`):**
   - `ResultadoAlcance` expone `retractadas_por_patron` y descuenta `retracciones_sin_activo` en `consistencia`.
   - `inducir_patrones_abreviacion_para_defensor` bloquea herencia desde `"*"` y el respaldo de grafo Excel (`inducir_patron_respaldo_grafo`) cuando el defensor retractó ese patrón.

### Prioridad Media (`P2`) — **RESUELTO**
4. **Aislamiento por defensor en `Page-Hinkley`, `tombstones_reglas`, `resets` y telemetría de calibración (`aprendizaje.rs`, `estadistica_ia.rs`):**
   - Añadido `page_hinkley_por_defensor` en `MemoriaAprendizaje` y `PaqueteExportacion` (con migración en renombre, normalización, fusión y reinicio de ámbito; leído de forma aislada en `construir_diagnostico_para_ambito` y `evaluar_confianza_y_suficiencia`).
   - Clave compuesta `clave_regla_tombstone(id, ambito)` (`id|ambito`) para evitar que olvidar o editar `base-*` en un defensor bloquee a otros o a `"*"`.
   - Propagación de `item_bloqueado_por_reset` en `perfil_completitud_efectivo_para_defensor` y `formatear_playbook_y_hechos_para_prompt`.
   - Soporte del modo `"auto"` (`pausada_manual = None`) en `gestionar_criterio_ia_en` y reemplazo de `&MemoriaAprendizaje::default()` por `memoria_base_embebida()` en diagnóstico/gestión.
   - Caída rápida unificada (`* 0.72`) en `estadistica_ia::actualizar_preferencias_en_bloque` (incluida `"reprogramada para:"`).
   - Acumuladores pre-SGD en `CalibradorOnline` (`eval_n`, `sum_brier_conf`, `sum_brier_suf`, `bins_*`) y `CalibracionDiagnostico` (`calibracion_telemetria`) en `DiagnosticoAprendizaje`.
5. **Control de crecimiento de `ia_aprendizaje.json` y saneamiento en `ingesta.rs`:**
   - Rechazo de auto-alias identidad (`es_identidad_alias` / igualdad sin tildes) en `estadistica_ia::actualizar_alias_para_defensor`.
   - Tope `MAX_ALIAS_MEMORIA` (`180`) y poda de inactivos en `hechos_semanticos` / `playbook_items` (máx. `60` tombstones inactivos) en `fusionar_memoria_ia_structs` preservando idempotencia (`cambios_totales == 0` al re-fusionar).
   - En `ingesta.rs`: reemplazado `(a.alpha - PRIOR_ALIAS_ALPHA).max(0.5)` por `.max(0.0)` y deduplicado `tabla_alias_raw` entre fuentes `.lokus` ya importadas.

*(Las correcciones previas del `2026-12-01` —cold-start `8x`, clonado `base-*`, `PlaybookItem` reversible, `perfil_completitud_defensor` en descartes, alias exactos `"*"`, `prediccion_original` en `CasoMasivo`— permanecen consolidadas y cubiertas por pruebas.)*

---

## 3. Backlog Residual (`P3` / Mejoras Futuras)

1. **Trazabilidad en guardados no críticos (`aprendizaje.rs`):** revisar los `let _ = guardar_memoria_en(...)` residuales en rutas auxiliares (aprox. líneas `8505`, `9991`, `14089`) para emitir aviso diagnóstico en modo debug si fallan por E/S.
2. **Limpieza de helpers heredados (`aprendizaje.rs`, `estadistica_ia.rs`):** retirar o acotar con `#[cfg(test)]` símbolos históricos sin uso directo en el flujo principal de producción (`ComplementNaiveBayes` en `estadistica_ia.rs`, `preferencias_efectivas_para_defensor` y `obtener_pendientes_analisis_en` en `aprendizaje.rs`).
