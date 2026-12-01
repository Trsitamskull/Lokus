# Auditoría Profunda de Autoaprendizaje IA y Hoja de Ruta (`2026-12-01`)

> Contrastación directa de `src-tauri/src/{aprendizaje,estadistica_ia,ai,patrones_abreviacion,masivo,excel,ingesta,uso_catalogos}.rs` contra [`../../AI_LEARNING_PHILOSOPHY.md`](../../AI_LEARNING_PHILOSOPHY.md).

---

## 1. Matriz de Cumplimiento: Filosofía vs Código

| Principio de `AI_LEARNING_PHILOSOPHY.md` | Estado actual | Veredicto técnico |
| :--- | :--- | :--- |
| **1. Nada inamovible / aprendizaje reversible** | **Mayormente cumplido (endurecido)** | Reglas, hechos, alias, heurísticas y ahora `PlaybookItem` (`<= 4` fallos) son reversibles con tombstones LWW. *Brecha residual:* `ingesta.rs` aún protege `base_invariante` al curar `aprendizaje_base.json` y `HechoSemantico` directo requiere borrado manual en UI. |
| **2. Especificidad real por defensor** | **Cumplido con brechas cerradas y pendientes menores** | Corregido el clonado de reglas `base-*` por alcance en `aprendizaje.rs`, la migración completa v5 al renombrar defensores y el bloqueo de retracciones locales frente a alias `"*"` en `patrones_abreviacion.rs`. *Pendiente:* alcance por defensor en `Page-Hinkley` y `tombstones_reglas`. |
| **3. Escepticismo inicial (*Cold-Start*) y deriva** | **Corregido** | Eliminada la inflación `8x` de `muestras_confianza` en `estadistica_ia.rs`, cambiada la mezcla a combinación convexa (`lam_g*(1-lam_d)`) y añadida atenuación `* 0.88` por drift crítico en `Page-Hinkley`. |
| **4. Falta de info como criterio del usuario** | **Cumplido y enlazado** | `registrar_descarte_falta_info_en` ahora actualiza `perfil_completitud_defensor` (`presencia_alpha` en campos faltantes) además del calibrador de suficiencia y notas `>= 6` chars. |
| **5. Frecuencia != verdad / Cero alucinación** | **Parcialmente cumplido** | Buen candado `texto_contiene_indicio_juzgado` en kNN, pero persisten brechas en `ai.rs` (backfill de `tipo_habitual` / `juzgado_habitual` cuando LLM devuelve vacío y preprocesado `\bSE FIJO\b`). Ver backlog `P1`. |
| **6. Señales diferenciadas y paridad Masivo** | **Endurecido** | Calibrador diferencia aceptación silenciosa vs edición; `CasoMasivo` preserva `prediccion_original` y `aprendizaje_registrado` con guardias de estado. *Pendiente:* no inflar `aciertos` completo al confirmar duplicados no auditados y disparar inducción de clúster desde Masivo (`P1`). |
| **7. Transparencia e inspeccionabilidad** | **Cumplido** | Panel de diagnóstico, edición en lenguaje natural, pausar/invertir y reinicio de ámbito completos. *Pendiente menor:* el diagnóstico en UI usa base vacía en vez de `memoria_base_embebida()` en un punto de `construir_diagnostico_para_ambito`. |

---

## 2. Correcciones Aplicadas en Esta Auditoría (`2026-12-01`)

1. **Calibración y Cold-Start reales (`estadistica_ia.rs`):**
   - `combinar_pesos_calibrador`: normaliza `muestras_confianza` por `8` campos/audiencia y atenúa `lam_g *= (1.0 - lam_d)` para evitar apilar `2x` sesgos global + defensor.
   - `evaluar_confianza_y_suficiencia`: corrige el salto artificial de `factor_esceptico` tras 1–2 casos y modera `confianza_global *= 0.88` si existe drift crítico en `Page-Hinkley` o motor local.
   - `actualizar_calibrador_en_memoria`: diferencia pesos SGD (`0.45` en aceptación silenciosa vs `1.35` en campo corregido / `0.35` en no tocados).
2. **Aislamiento de reglas `base-*`, `PlaybookItem` reversible y completitud (`aprendizaje.rs`):**
   - `actualizar_metricas_y_credito`: clona e imputa crédito sobre reglas `base-*` aislando por `defensor_alcance`.
   - `PlaybookItem`: topa `util` en `12`, aplica retroceso `util = min(util, 12)*2/3` por fallo de sección y desactiva en `>= 4` fallos consistentes.
   - `registrar_descarte_falta_info_en`: retroalimenta `perfil_completitud_defensor` para los campos críticos vacíos.
   - Alineado mínimo de `6` chars en `upsert_hecho_semantico` y sumado `notas_sin_consolidar` cuando llegan comentarios en línea.
   - `renombrar_defensor_en_memoria_struct` y `normalizar_y_fusionar_defensores`: migran también `politica_heuristicas`, `perfil_completitud_defensor`, `calibradores_por_defensor`, `tombstones_perfiles` y `resets_por_ambito`.
   - Eliminado método muerto `Anonimizador::aplicar_nombres_y_escudos`.
3. **Respeto a retracciones del defensor sobre alias `"*"` (`patrones_abreviacion.rs`):**
   - `resolver_abreviaciones_y_patrones_en_texto` suprime alias exactos de `"*"` si el defensor los retractó (`beta > alpha`) o los redefinió con alias activo propio.
4. **Integridad de estado en Procesos Masivos y limpieza (`masivo.rs`, `ai.rs`):**
   - `CasoMasivo` añade `prediccion_original` y `aprendizaje_registrado` (con `#[serde(default)]`); `deshacer_envio_masivo` restaura `prediccion_original`; guardias impiden re-envío o re-descarte duplicado; `editar_recien_enviado_masivo` no culpa a heurísticas del turno original.
   - `ai::arbitrar_salida_hibrida_con_base_catalogos_y_defensor` marcado `#[cfg(test)]` eliminando warnings de compilación.

---

## 3. Backlog Pragmático Priorizado (Pendiente para Futuras Iteraciones)

### Prioridad Alta (`P1` — Impacto directo en precisión y filosofía)
1. **Captura temprana de `raw_llm_snap` y cierre de bypasses de bandidos/alucinación en `ai.rs`:**
   - Capturar `raw_llm_snap` **antes** de mutar `radicado`, `tipo` y `hora` en `arbitrar_salida_hibrida_con_base_catalogos_y_pred`.
   - Revisar backfill incondicional de `tipo_habitual` (`ai.rs:2931`) y `juzgado_habitual` tras `"juzgado"` genérico (`ai.rs:2981`), y someter `override_local_realizada` / fallback de `motivo` y `\bSE FIJO\b` a `heur_activa(...)` y preferencias del defensor (eliminando el brazo no-op `mantener_cto`).
2. **Paridad de inducción en Masivo + señal ligera en `"Sí, duplicado"`:**
   - Extraer helper de spawn de `analizar_cluster_correcciones_ia` y `consolidar_memoria_ia` de `lib.rs:429-470` para dispararlo también tras ediciones en Masivo (especialmente antes de `reevaluar_pendientes_masivo`).
   - En `confirmar_duplicado_caso_masivo`, evitar tratar un duplicado sin revisión manual de sus 8 campos como acierto completo `pred == pred` cuando solo se confirmó que estaba repetido.
3. **Bloqueo de retracciones a nivel de patrón parametrizado y consistencia (`patrones_abreviacion.rs`):**
   - Propagar slots retractados desde `inducir_en_alcance` (`ResultadoAlcance`) para bloquear herencia de patrones `"*"`, el respaldo desde grafo Excel (`inducir_patron_respaldo_grafo`), y contar retracciones en `consistencia`.

### Prioridad Media (`P2` — Aislamiento profundo y calidad de datos)
4. **`Page-Hinkley`, `tombstones_reglas` y resets con aislamiento por defensor (`aprendizaje.rs`):**
   - Keying por `(id, ambito)` en `tombstones_reglas`, propagación de `item_bloqueado_por_reset` en `perfil_completitud_efectivo_para_defensor` / `formatear_playbook_y_hechos_para_prompt`, y separar estado `Page-Hinkley` por defensor para no degradar a otros usuarios.
   - Permitir que `gestionar_criterio_ia_en` vuelva a modo `"auto"` en heurísticas (`pausada_manual = None`).
   - Revisar caída rápida en `actualizar_preferencias_en_bloque` (y unificar caso literal `"reprogramada para:"`) en `estadistica_ia.rs`, y pasar `memoria_base_embebida()` en `construir_diagnostico_para_ambito`.
5. **Control de crecimiento de `ia_aprendizaje.json` y saneamiento en `ingesta.rs`:**
   - Evitar guardar auto-alias identidad (`entrada == canonico`) en `tabla_alias`, aplicar `MAX_ALIAS` en `fusionar_memoria_ia_structs` y purgar antiguos inactivos de `hechos_semanticos` / `playbook_items`.
   - En `ingesta.rs`: no forzar `(a.alpha - PRIOR_ALIAS_ALPHA).max(0.5)` en alias retractados y deduplicar `.lokus` sobre `tabla_alias_raw`.

### Prioridad Baja (`P3` — Higiene y telemetría)
6. Revisar los `let _ = guardar_memoria_en(...)` no críticos en `aprendizaje.rs` para trazabilidad en debug, y retirar o mover a `#[cfg(test)]` helpers heredados sin uso en producción (`ComplementNaiveBayes`, `preferencias_efectivas_para_defensor`, `obtener_pendientes_analisis_en`).
