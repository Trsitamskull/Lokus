# Bitácora de Progreso — Lokus (`docs/memory/`)

> Registro cronológico inverso de cambios verificados. Por ahora cubre exclusivamente el sistema de autoaprendizaje de IA y la infraestructura de memoria del repositorio.

---

## `2026-12-02` — Reintento selectivo del build Android ante HTTP 429
- **Causa:** El job de Android compiló correctamente Rust, pero Gradle no pudo descargar dependencias Kotlin de Maven Central tras recibir HTTP `429 Too Many Requests`.
- **Cambio:** `.github/workflows/release-android.yml` reintenta el build hasta dos veces adicionales, con espera incremental, solo ante HTTP `429`; los errores de build no relacionados fallan de inmediato.

---

## `2026-12-01` — Publicación Release `v5.5.0`
- **Versión:** `5.4.1` → `5.5.0` en `package.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, `AGENTS.md`, `CHANGELOG.md` y `docs/memory/PROJECT_CONTEXT.md`.
- **Android y privacidad:** Sincronizados los hooks de ciclo de vida (`onResume`, `onPause`, `onStop`, `moveToBackground`) en `scripts/configure-android.mjs`, protegidos archivos locales con datos reales en `.gitignore` y anonimizados nombres en prueba ignorada de `masivo.rs`.
- **Verificación:** `cargo test --offline`, `audit_ui.py`, `npm run build` y `npm run test:ui` ejecutados tras los cambios antes de etiquetar y publicar `v5.5.0` en `rust-tauri` y `main`.

---

## `2026-12-01` (noche) — Aprendizaje orgánico de «Falta información» en Masivos (`masivo.rs`, `ProcesosMasivosView.svelte`, `ConfigIaModal.svelte`)
- **Principio:** La clasificación de *Falta información* la aprende Lokus automáticamente de las decisiones del usuario (`Enviar así` vs `Falta info`), sin obligar a configurar reglas manuales en la vista principal.
- **Cambios:**
  - `src-tauri/src/masivo.rs`: `aplicar_resultado_ia_a_caso` solo retiene por `pregunta_falta_info` cuando `prob_subible < 0.65` (si el calibrador aprendido supera `0.65` en `listo_revisar`, pasa directo a `Por revisar`); añadido `test_masivo_calibrador_aprendido_supera_pregunta_cruda_falta_info`.
  - `src/lib/components/ProcesosMasivosView.svelte`: la pestaña `Falta información` ahora muestra los campos ya extraídos y el botón directo **`Enviar así`** (cuando hay radicado) para aprobar el caso en 1 clic y entrenar automáticamente al calibrador.
  - `src/lib/components/ConfigIaModal.svelte`: los controles manuales `Automático / Exigir / Opcional` quedan dentro de `Detalles técnicos y memoria interna (avanzado)` como anulación manual opcional.

---

## `2026-12-01` (tarde) — Rediseño intuitivo de la UI de «Inteligencia Artificial y Aprendizaje» (`ConfigIaModal.svelte`)
- **Alcance:** Simplificación de lenguaje y jerarquía visual en `src/lib/components/ConfigIaModal.svelte` y `src/app.css` para que el usuario entienda de inmediato qué afecta a **Procesos Masivos** y cómo controlar reglas sin jerga técnica.
- **Cambios clave:**
  - Bloque **«Enséñale una instrucción a la IA»** promovido arriba del panel en español cotidiano.
  - Bloque **«Campos en Procesos Masivos»** etiquetado explícitamente (`Cuándo separar por «Falta información»`) con leyenda clara de **Automático**, **Exigir** y **Opcional**.
  - Tarjetas de **«Reglas y ajustes activos»** con categorías humanas (`Ajuste automático`, `Fijado por ti`, `Regla inicial`, etc.), botones con texto legible (`Editar`, `Pausar`/`Activar`, `A todos`/`Solo defensor`, `Olvidar`) y abreviaciones integradas.
  - **«Resumir y ordenar memoria»** muestra justo debajo sus **Perfiles resumidos**, mientras que las métricas de precisión y los detalles internos (`Playbook`, hechos individuales, caché/autoverificación e indicadores del motor) quedan organizados en 2 desplegables colapsados por defecto.
- **Cobertura:** Pruebas E2E actualizadas en `tests/ui.spec.mjs` (#1, #4, #10 y #15 en `360x780`).

---

## `2026-12-01` — Auditoría profunda de IA, endurecimiento pragmático y sistema centralizado de memoria `.md`
- **Alcance:** Auditoría integral de `aprendizaje.rs`, `estadistica_ia.rs`, `ai.rs`, `patrones_abreviacion.rs`, `masivo.rs`, `excel.rs`, `uso_catalogos.rs` e `ingesta.rs` frente a `docs/AI_LEARNING_PHILOSOPHY.md` y contraste con literatura externa (`Letta`, `Mem0`, `LangMem`, `ACE`, `River`, `Vowpal Wabbit`).
- **Cambios aplicados en código:**
  - `src-tauri/src/estadistica_ia.rs`: corregida inflación `8x` en cold-start, combinación convexa `lam_g * (1 - lam_d)` en calibradores, moderación por drift crítico (`Page-Hinkley`), learning rates diferenciados según señal, y test `test_calibrador_cold_start_sin_inflacion_8x_y_mezcla_defensor`.
  - `src-tauri/src/aprendizaje.rs`: clonado e imputación de reglas `base-*` aislados por defensor, reversibilidad de `PlaybookItem` en `<= 4` fallos con tope `util = 12`, actualización de `perfil_completitud_defensor` al descartar `Falta info`, mínimo de `6` chars consistente en comentarios + incremento de `notas_sin_consolidar`, migración de mapas v5 al renombrar defensor, limpieza de código muerto, y test `test_auditoria_aislamiento_base_playbook_reversible_falta_info_y_renombre_v5`.
  - `src-tauri/src/patrones_abreviacion.rs`: bloqueo de alias exactos `"*"` cuando el defensor los retractó o redefinió, y test `test_retraccion_defensor_bloquea_alias_global_exacto`.
  - `src-tauri/src/masivo.rs` y `src-tauri/src/ai.rs`: preservación de `prediccion_original` y `aprendizaje_registrado` en `CasoMasivo`, guardias de estado en acciones masivas, restauración al deshacer envío, anotación `#[cfg(test)]` para `0` warnings, y test `test_masivo_guardias_estado_y_restauracion_prediccion_original`.
- **Documentación y gobernanza:**
  - Creada estructura [`INDEX.md`](INDEX.md), [`PROJECT_CONTEXT.md`](PROJECT_CONTEXT.md), [`PROGRESS_LOG.md`](PROGRESS_LOG.md), [`ai-learning/ARCHITECTURE.md`](ai-learning/ARCHITECTURE.md), [`ai-learning/DECISIONS.md`](ai-learning/DECISIONS.md), [`ai-learning/AUDIT_AND_ROADMAP.md`](ai-learning/AUDIT_AND_ROADMAP.md) y stub [`ui/README.md`](ui/README.md).
  - Regla obligatoria de lectura y actualización integrada en [`../../AGENTS.md`](../../AGENTS.md).
- **Cobertura añadida:** `test_calibrador_cold_start_sin_inflacion_8x_y_mezcla_defensor`, `test_auditoria_aislamiento_base_playbook_reversible_falta_info_y_renombre_v5`, `test_retraccion_defensor_bloquea_alias_global_exacto` y `test_masivo_guardias_estado_y_restauracion_prediccion_original`.

---

## `2026-12-01` (previo) — Filosofía no absolutista, PDFs masivos, catálogo 30/131, auto-sync Drive y botón «Sí, duplicado»
- Formalizada [`../AI_LEARNING_PHILOSOPHY.md`](../AI_LEARNING_PHILOSOPHY.md) (escepticismo inicial, aprendizaje dinámico/reversible, falta de info por usuario, justificación técnica de calibración + bandits antes que DRL).
- Integrado flujo completo en `masivo.rs` (`enviar`, `rechazar`, `confirmar_duplicado`, `editar_recien_enviado`, `deshacer`) con `ia_aprendizaje.json` y sincronización automática en Google Drive (`appDataFolder`) en segundo plano y al salir.
