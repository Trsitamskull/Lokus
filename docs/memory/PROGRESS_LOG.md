# Bitácora de Progreso — Lokus (`docs/memory/`)

> Registro cronológico inverso de cambios verificados (`v7.1.0`, cubriendo autoaprendizaje IA, sincronización Drive sin duplicados, actualizaciones automáticas, UI/Android, seguridad, CI/release y pruebas).

---

## `2026-12-22` — Publicación Release `v7.1.0`
- **Versión:** `7.0.0` → `7.1.0` en `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock` (`lokus-audiencias`), `src-tauri/tauri.conf.json`, `src/lib/demo/demoRuntime.js`, `CHANGELOG.md`, `AGENTS.md`, `docs/memory/PROJECT_CONTEXT.md` y `docs/DISTRIBUCION_Y_RELEASE.md`.
- **Contenido integrado en `v7.1.0`:** **PR #47** (gramática positiva de fechas, propagación/cierre `TURNO URI`, filtros positivos `BARRA ACADEMICA`/`Rad. Matriz:`/filas vacías, anti-duplicados 1-a-1 con resguardo de fecha/hora, celulares vs radicados y jerga `FLIA` = Fiscalía) y **PR #48** (botones separados `Guardar cambios` y `Enviar` en `MasivoEditModal`, marca `editado_manualmente` al reevaluar y conservación de comentarios en envío masivo).

---

## `2026-12-22` — Robustez de segmentación y anti-duplicados en Procesos Masivos (`fix/masivo-segmentacion-y-filtros`)
- **Segmentación telegráfica, gramática positiva y anti-duplicados (`src-tauri/src/masivo.rs`):**
  - Reemplazada la heurística negativa de `es_encabezado_fecha_seccion` por **gramática positiva estricta** anclada de principio a fin (conservando puntuación para `-`/`/`, exigiendo fecha válida vía `normalizar_fecha_iso` y excluyendo `TURNO URI`); evitó partir apelaciones (`"POR PARTE DEL 4 CTO EZADO EL 10 OCTUBRE.-"`), robar títulos de audiencias (`"DICIEMBRE 3.- ALEGATOS ..."`), confundir nombres con meses (`"29. JULIO ..."`) o tratar `"PROGRAMADA POR DESPACHO PARA FEBRERO 2"` como cabecera de sección.
  - Propagado el estado `en_turno_uri_activo` entre ventanas (`construir_contexto_ventana`, `dividir_documento_en_ventanas_contextuales`, `segmentar_ventana_determinista_con_fechas`, `extraer_bloques_turno_uri_excluidos`), preservando encabezados cortos `"TURNO URI"` en `es_encabezado_documento_puro`/`segmentar_sin_tablas`, corrigiendo la precedencia `fecha_compacta_activa.or(fecha_sec)` y eliminando la resurrección de ventanas totalmente excluidas en `resolver_items_ventana_preorganizacion_con_ejemplos`.
  - Añadidos `normalizar_cortes_inline_telegraficos`, `es_nota_exclusion_turnos_uri`, `es_encabezado_turno_uri_seccion`, `es_marcador_actividad_no_audiencia` (`BARRA ACADEMICA`, `TURNO URI` suelto, `"Los turnu URI no van"`, `"REPORTARON DOS CAPTURAS"`), `es_fila_listado_sin_actuacion` (filas vacías / INPEC / expediente sin actuación), corte `rad[.]? matriz` / `cui matriz` / `proceso matriz` en `recortar_antes_de_cruce_otra_audiencia`, tolerancia a espacios/typos (`24 -11-2026`, `NOV IEMBRE`, `M ARZO`, `FEBERO`), **Pasada 4** (deduplicación 1-a-1 por ancla/solapamiento) y guardia de cobertura multi-ítem en `recuperar_audiencias_omitidas_de_ventana_con_ejemplos`.
  - Filtro opcional `LOKUS_FILTRO_ARCHIVO` en `test_live_preorganizacion_todos_archivos_reales` y nuevas pruebas sintéticas de regresión (`test_segmentacion_telegrafica_antiduplicados_y_filtros_positivos`).
- **Dominio de radicados y jerga jurídica (`src-tauri/src/models.rs`, `src-tauri/src/ai.rs`):**
  - Evitada la fusión de pares de celulares colombianos (`3\d{9} - 3\d{9}`) en ambas ramas de `extraer_numeros_radicado` y en `extraer_cuis_compuestos_con_spans`; permitida la unión de radicados cortos partidos tras `-` en salto de línea (`2019-\n00206`).
  - Actualizado `SYSTEM_PROMPT_PREORGANIZACION_MASIVO` (prohibir `"radicado no indicado"` y muletillas como `"a la hora no indicada"`, radicados cortos `AAAA-NNNNN`, `PTORIA`/`JUICICO`, `FLIA` = Fiscalía, `F <N>`, exclusión de `BARRA ACADEMICA`/`TURNO URI` cuando aplica) y `inferir_motivos` para frases telegráficas de Juez/Fiscalía.
- **Verificación local y contraste en vivo:**
  - `cargo test --manifest-path src-tauri/Cargo.toml --offline`: pruebas unitarias y de integración en verde (`0 failed`).
  - `test_live_texto_telegrafico_usuario` (`gpt-6-luna`): **39/39 audiencias únicas** en orden consecutivo exacto del texto original, `0` `BARRA ACADEMICA`, `0` `TURNO URI`, `0` `ATENDI`, `0` falso `2026-10-10`, `0` duplicados y sin muletillas `"a la hora no indicada"`. (Detalle menor de `gpt-6-luna`: `#06` conservó extracto fuente crudo y `#34/#36/#38` escribieron `"pretoriana"` en lugar de `"preparatoria"`.)
  - Contraste sobre `17` documentos reales (`gpt-6-luna`): `LISTADO 23 NOV` **`15/15`**, `relacion_audiencias_cronologica.docx` **`45/45`**, `ACTUALIZACION.docx` `44` (`43/44` redactados; eliminado el falso extra `#18` `Rad. Matriz:`, quedó `[CRUDO #29]` `09-11-2026 hora 2:15` sin AM/PM por guardia de contradicción horaria `02:15` vs `14:15`); corrida previa sobre los demás: `6` PDFs `1/1`, `AVANCE DICIEMBRE` `13/13`, `Heyner.docx` `20/20`, `INFORME 20 OCT AL 20 NOV` `81`, `INFORME MES NOVIEMBRE` `80/80`, `INFORME OCT - NOV` `41`, `LISTADO 10 NOV` `10/10`, `WhatsApp` `9/9` (`mot='Fiscalía'`), `informe noviembre 2026.docx` `14/14`.
  - Comparativa empírica OpenAI (`19` audiencias): `gpt-4.1-mini` `16/19` (`39.2s`), `gpt-6-luna` `19/19` (`20.7s`, modelo activo en `config/settings.json`), `gpt-6.1-terra` `19/19` (`40.4s`, mayor precisión en radicados cortos y redacción).

---

## `2026-12-14` — Renovación profesional de `README.md` (`v7.0.0`)
- Actualizado [`README.md`](../../README.md) al formato completo de presentación de proyecto para `v7.0.0`: insignias de estado, guía paso a paso de instalación y actualizaciones automáticas en **Fedora** (`lokus.repo` + GNOME Software / KDE Discover / `dnf`), **Android ARM64** (aviso en app → descarga en streaming verificada por `SHA-256` → instalador nativo vía `FileProvider`) y **Windows**, comandos de desarrollo/pruebas/`npm run demo`, atajos verificados contra `Modals.svelte` y enlaces comprobados a toda la documentación.

---

## `2026-12-14` — Publicación Release `v7.0.0`
- **Versión:** `6.1.0` → `7.0.0` en `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, `src/lib/demo/demoRuntime.js`, `CHANGELOG.md`, `AGENTS.md`, `docs/memory/PROJECT_CONTEXT.md` y `docs/DISTRIBUCION_Y_RELEASE.md`.
- **Contenido integrado en `v7.0.0`:** actualizaciones automáticas en Fedora (repositorio RPM en GitHub Pages) y Android (descarga verificada `SHA-256` + instalador nativo), aviso discreto `UpdateModal`, pre-organización IA en orden documental con modelos GPT-6 y año actual dinámico, bandeja `Por revisar` + comparador `Duplicados`, filtro de encabezados/conclusiones y botón **«No es audiencia»** (`SHA-256` aislado), Modo Demo offline y mejoras de flujo de revisión/PR.

---

## `2026-12-14` — Auto-aprobación en bots de revisión y plantilla de PR renovada (`chore(github)`)
- **CodeRabbit y Greptile (`.coderabbit.yaml`, `.greptile/config.json`):**
  - Activado `request_changes_workflow: true` y ampliado `auto_pause_after_reviewed_commits: 3` en CodeRabbit para resolver hilos corregidos y aprobar automáticamente en cuanto queden cerrados los fallos reales.
  - Activado `"autoApprove": { "enabled": true, "riskCeiling": "medium" }` en `.greptile/config.json` (leído desde `main`) para auto-aprobar PRs limpios con `Confidence Score: 5/5`.
- **Plantilla de Pull Request (`.github/pull_request_template.md`, `docs/agent/GITHUB_WORKFLOW.md`):** renovada con estructura corta y clara (`¿Por qué?`, `¿Qué cambia?` + impacto UI, `Verificación ejecutada` y `Lista de control`).

---

## `2026-12-14` — Botón `"No es audiencia"`, filtro positivo en Masivos y estreno visual en Modo Demo (`feat/masivo-no-es-audiencia`)
- **Aprendizaje aislado de bloques no-audiencia (`src-tauri/src/aprendizaje.rs`):**
  - Añadida estructura `EjemploNoAudiencia` y campo `ejemplos_no_audiencia` (`<= 40` entradas con tokens alfabeticos normalizados sin dígitos/PII, ámbito `*` o defensor) en `MemoriaAprendizaje`.
  - Añadidos `registrar_descarte_no_audiencia[_en]`, `cargar_ejemplos_no_audiencia[_en]` y `coincide_con_ejemplo_no_audiencia`, integrados en `fusionar_memoria_ia_structs`, `reiniciar_memoria_ambito_en` y `renombrar_defensor_en_memoria_struct` sin contaminar `aciertos`, `perfil_completitud_defensor` ni `CalibradorOnline`.
- **Filtro positivo en recuperación masiva y nuevo descarte (`src-tauri/src/masivo.rs`, `src-tauri/src/lib.rs`):**
  - Añadido `es_texto_narrativo_informe_sin_audiencia` con guardias estrictas de conservación (nunca descarta textos con CUI, radicado corto, juzgado concreto numerado/sigla, parte procesada o resultado singular de diligencia) junto con `es_bloque_omitible_en_ventana`, conectado en `recuperar_audiencias_omitidas_de_ventana_con_ejemplos`, `resolver_items_ventana_preorganizacion_con_ejemplos` y `preorganizar_y_segmentar_casos_con_settings_y_ejemplos` desde `preparar_lote_masivo_con_app_en`.
  - Unificado `descartar_caso_simple_en` (`Duplicado` / `NoAudiencia`) exponiendo `descartar_no_audiencia_caso_masivo[_en]` y `cmd_descartar_no_audiencia_masivo` (`estado = "descartado_no_audiencia"`).
- **Interfaz Svelte 5 y estreno del Modo Demo (`ProcesosMasivosView.svelte`, `App.svelte`, `app.css`, `demoFixtures.js`, `demoRuntime.js`, `scripts/demo.mjs`, `tests/ui.spec.mjs`):**
  - Agregado botón sutil `No es audiencia` (`Ban` de Lucide + `.masivo-not-hearing-btn`) en cada tarjeta pendiente y soporte IPC/demo completo (`demo-c7` en `crearLoteMasivoDemo`).
  - **Ajustes tras revisión de bots (PR #40):**
  - Hasheadas de forma irreversible (`SHA-256`, `h:<16hex>` / `f:<20hex>`) las firmas de `ejemplos_no_audiencia` (con saneamiento automático al exportar `.lokus.json` en `preparar_snapshot_memoria_para_paquete_en`) para no persistir ni exportar nombres en texto plano (`CWE-359`).
  - Unificado `texto_tiene_senales_audiencia_real` (preservando puntuación `:`, `-`, `/`, `%` y detectando pares tipo+estado y `procesado Nombre`) como guardia común antes de aplicar `es_texto_narrativo_informe_sin_audiencia` o `coincide_con_ejemplo_no_audiencia`, evitando ocultar audiencias reales sin CUI aunque compartan vocabulario o estén pegadas a introducciones.
- **Verificación local completa:** `cargo test --manifest-path src-tauri/Cargo.toml --offline` (`219` unitarias + `8` integración en verde, incluidas las nuevas pruebas de aislamiento/conservación/hash), `npm run build` (`dist/` sin código demo), `audit_ui.py` (`18` excepciones base), `npm run demo:check`, `npm run test:ui` (`34/34` en verde) e inspección visual directa con `npm run demo:shot` en escritorio `1280×800` y móvil `360×780` (temas oscuro y claro).

---

## `2026-12-14` — Ajuste de revisores de GitHub a modo tranquilo (`chore/relajar-bots-revision`)
- **Configuración anti-ruido (`/.coderabbit.yaml`, `/.greptile/config.json`):**
  - Configurado CodeRabbit en `profile: "quiet"` con `collapse_walkthrough: true`, `changed_files_summary: false`, `sequence_diagrams: false`, `related_issues: false`, `auto_pause_after_reviewed_commits: 2` y exclusión de `docs/**`, `*.md` y `src/lib/demo/**`.
  - Configurado Greptile en `strictness: 3` (solo errores críticos `P0`/`P1`) excluyendo igualmente `docs/**`, `*.md` y `src/lib/demo/**`.
- **Regla operativa (`AGENTS.md`, `docs/agent/GITHUB_WORKFLOW.md`):** limitado el ciclo de revisión a **1 ronda (máximo 2)** enfocada únicamente en fallos graves (lógica, pérdida de datos, regresiones o seguridad), dejando sin efecto bloqueante avisos `Minor`/cosméticos cuando CI pasa en verde.
- **Siguiente PR planificado (Parte 2):** botón `"No es audiencia"` en Procesos Masivos + ajuste del rescatador automático en `masivo.rs` para no reintroducir portadas/introducciones/conclusiones, verificado con el Modo Demo.

---

## `2026-12-14` — Parte 3 de 3: Descarga verificada por SHA-256 e instalador nativo en Android (`feat/actualizacion-nativa-android`)
- **Descarga segura en Rust (`src-tauri/src/rutas.rs`, `src-tauri/src/actualizaciones.rs`, `src-tauri/src/ingesta.rs`, `src-tauri/src/lib.rs`):**
  - Registrado `RUTA_CACHE_PRIORITARIA` (`app_cache_dir`) y helpers `ruta_cache_actualizaciones_desde` / `ruta_cache_actualizaciones` (`<cache>/updates`).
  - Añadido `Sha256Hasher` incremental en `ingesta.rs` y `validar_url_github_con_prefijo_ruta` (parseo `reqwest::Url::parse`, bloqueo de `..`, `%2e`, query, credenciales, puertos y hosts externos) en `actualizaciones.rs`.
  - Añadido `cmd_descargar_apk_actualizacion`: escribe los fragmentos de red directamente en archivo `.part` mientras calcula `SHA-256` en streaming (sin mantener dos copias del `.apk` en RAM; límite `120 MB`), limpia obsoletos tras verificar y renombra atómicamente vía `finalizar_apk_verificado_en`.
- **Instalador nativo Android (`scripts/configure-android.mjs`, `src/App.svelte`, `src/lib/components/Modals.svelte`, `src/lib/components/UpdateModal.svelte`, `src/app.css`):**
  - Añadido `<uses-permission android:name="android.permission.REQUEST_INSTALL_PACKAGES" />`, `<cache-path name="lokus_updates" path="updates/" />` en `file_paths.xml` y `@JavascriptInterface fun installUpdateApk(fileName)` con verificación de ruta canónica en `cacheDir/updates/`, apertura guiada de `ACTION_MANAGE_UNKNOWN_APP_SOURCES` si falta permiso e instalación mediante `FileProvider` + `Intent.ACTION_VIEW`.
  - Conectado botón **"Descargar e instalar"** en `UpdateModal.svelte` (conservando **"Ver en GitHub"**), reutilizando `apkDescargadoVerificado` tras conceder permiso sin descargar dos veces y protegiendo el cierre con `Escape`/`Atrás`/`oncancel` y `modalActivo === "actualizacion"` durante la descarga.
- **Pruebas:** Añadidas pruebas unitarias en Rust (`ingesta`, `rutas`, `actualizaciones`), validación `configure-android.mjs --check`, `audit_ui.py` (`18` excepciones base) y prueba E2E móvil (`360×780`) en `tests/ui.spec.mjs` (`32/32` aprobadas).

---

## `2026-12-14` — Parte 2 de 3: Detector silencioso de actualizaciones en Rust y aviso discreto en la UI (`feat/aviso-actualizaciones-ui`)
- **Backend de actualizaciones (`src-tauri/src/actualizaciones.rs`, `src-tauri/src/sync_drive.rs`, `src-tauri/src/lib.rs`):**
  - Añadido `actualizaciones::verificar_actualizacion` (consulta asíncrona silenciosa a `releases/latest` con timeout `8s`, comparación semver estricta ignorando `draft`/`prerelease`, extracción del activo `.apk` + `SHA256SUMS-android.txt`, validación estricta de URLs `https://github.com/Trsitamskull/Lokus/` y verificación real de `/etc/yum.repos.d/lokus.repo` mediante `repo_fedora_configurado_en`), `actualizaciones::abrir_tienda_actualizaciones_linux` y `actualizaciones::abrir_url_actualizacion` (reutilizando `sync_drive::abrir_url_en_navegador_sistema`).
  - Expuestos `cmd_verificar_actualizacion`, `cmd_abrir_tienda_actualizaciones_linux` y `cmd_abrir_url_actualizacion` sin `.unwrap()` en rutas de red/IO, cubiertos con 8 pruebas unitarias multiplataforma.
- **Aviso discreto y modal (`src/lib/components/UpdateModal.svelte`, `src/lib/components/Modals.svelte`, `src/App.svelte`, `src/app.css`, `DESIGN.md`, `docs/memory/ui/README.md`):**
  - Verificación no bloqueante al iniciar (`onMount`): solo si hay versión nueva muestra `.update-trigger-btn` en `.header-right` (ubicada antes de las `@container` queries para conservar exactamente `40px × 40px` en `< 520px` sin desbordamiento horizontal en `360x780`), que abre `UpdateModal.svelte` con versiones, novedades, apertura nativa del navegador (`cmd_abrir_url_actualizacion` o `LokusAndroid.openExternalAuthUrl` sin `target="_blank"`), acceso siempre disponible a GitHub Releases, apertura de tienda del sistema solo cuando `repo_fedora_configurado` es `true`, y restauración automática de foco al cerrar.
- **Pruebas:** Añadidas 3 pruebas E2E en `tests/ui.spec.mjs` (escritorio con repo configurado, escritorio sin repo configurado y móvil `360x780` verificando `40×40` y puente Android).
- **Pendiente (Parte 3 de 3 en PR separado):** descarga verificada por SHA-256 + instalador nativo Android en `scripts/configure-android.mjs`, `actualizaciones.rs`, `rutas.rs` y `App.svelte`.

---

## `2026-12-14` — Parte 1 de 3: Repositorio RPM automático para Fedora (GNOME y KDE) en GitHub Pages (`feat/fedora-rpm-repo-auto-update`)
- **Constructor de repositorio DNF/RPM (`scripts/build-fedora-rpm-repo.mjs`):**
  - Generador ESM con funciones puras verificables (`normalizarBaseUrl`, `escaparHtml`, `renderRepoFile`, `renderIndexHtml`) y bandera `--check` con pruebas unitarias integradas (`node:assert/strict`).
  - Toma el paquete `.rpm` generado por Tauri, construye metadatos `repodata/` vía `createrepo_c --error-exit-val`, genera `lokus.repo`, `index.html`, `repo-manifest.json` y `.nojekyll`, y soporta firma GPG opcional mediante `LOKUS_RPM_GPG_PRIVATE_KEY` / `LOKUS_RPM_GPG_PASSPHRASE` (usando directorio temporal `0o700` limpiado siempre en `finally`, llave pública `RPM-GPG-KEY-lokus` y `repomd.xml.asc`; si no hay llave configurada, publica sobre HTTPS con `gpgcheck=0` y `repo_gpgcheck=0`).
- **Pipelines CI y Release (`.github/workflows/ci.yml`, `.github/workflows/release-windows-linux.yml`, `docs/DISTRIBUCION_Y_RELEASE.md`):**
  - Añadido `node scripts/build-fedora-rpm-repo.mjs --check` tanto en `ci.yml` como en el gate `verify` de `release-windows-linux.yml`.
  - Añadido job `publish-fedora-rpm-repo` (`ubuntu-24.04`, `permissions: { pages: write, id-token: write }`) que publica el repositorio DNF en GitHub Pages para **GNOME Software**, **KDE Discover** y `dnf`, protegiendo rutas solapadas (`validarRutasNoSolapadas`), normalizando `.rpm` en minúsculas, ordenando y conservando hasta 3 RPMs previos más recientes (`repo-manifest.json` / semver descendente) sin alterar sus bytes, exigiendo descarga válida del manifiesto/RPMs (tolerando solo `404` de primer despliegue) y omitiendo despliegues si la versión es inferior o no comparable de forma estable (`--skip-if-older`), además de `concurrency.cancel-in-progress: false`.
- **Pendiente (Partes 2 y 3 en PRs separados):**
  - Parte 2: detector silencioso de actualizaciones en Rust (`src-tauri/src/actualizaciones.rs`), lanzador de tienda Linux (GNOME Software / KDE Discover) y aviso/botón discreto en la UI.
  - Parte 3: descarga verificada por SHA-256 + instalador nativo Android en `scripts/configure-android.mjs`, `actualizaciones.rs` y `App.svelte`.

---

## `2026-12-14` — Modo Demo Offline y Capturas Automáticas (`feat/modo-demo-offline`)
- **Simulación aislada sin tocar planillas reales (`src/lib/demo/demoFixtures.js`, `src/lib/demo/demoRuntime.js`, `src/main.js`):**
  - Añadido arranque offline activado únicamente en desarrollo (`import.meta.env.DEV` + `?demo=1`) mediante importación dinámica en `src/main.js`, de modo que `npm run build` excluye por completo el código del demo del paquete de producción `dist/`.
  - Implementados `12` escenarios con datos `100 %` sintéticos (`formulario`, `onboarding`, `formulario-ia`, `listado`, `masivo`, `masivo-duplicados`, `masivo-falta-info`, `masivo-editar`, `estadisticas`, `config-ia`, `portabilidad`, `atajos`), soporte interactivo completo de comandos `cmd_*` en memoria, barra flotante `#lokus-demo-bar` con tokens `var(--...)` y bandera determinista `dataset.lokusDemoReady`.
- **CLI de ejecución, capturas y privacidad (`scripts/demo.mjs`, `package.json`, `.github/workflows/ci.yml`, `docs/MODO_DEMO.md`):**
  - Agregados `npm run demo`, `npm run demo:shot` (capturas automáticas multi-tema y desktop/mobile `360×780` con verificación de cero errores y cero desbordamiento horizontal) y `npm run demo:check` integrado en CI.
  - Documentado uso y reglas de privacidad en [`docs/MODO_DEMO.md`](../MODO_DEMO.md), [`AGENTS.md`](../../AGENTS.md) y [`docs/memory/ui/README.md`](ui/README.md).
- **Opción futura (PR 2 opcional):** añadir bandera `--demo` nativa en Rust (`src-tauri`) con directorio temporal y `.xlsx` reales generados al vuelo para probar el backend completo en paralelo a la app de escritorio.

---

## `2026-12-14` — Cierre diferido de PR #31 (`umya-spreadsheet` 3.x) y nota de borde de año (`main`)
- **Cierre de PR #31 y migración pendiente (`umya-spreadsheet` `2.3.3` → `3.1.1`):**
  - Se cerró el PR #31 de Dependabot (`@dependabot ignore this major version`) para mantener estable `umya-spreadsheet = "2.3.3"` sin reabrir alertas por cambios mayores incompatibles.
  - Cuando se decida migrar a `3.x` en un PR dedicado sobre [`src-tauri/src/excel.rs`](../../src-tauri/src/excel.rs) y [`src-tauri/src/sync_drive.rs`](../../src-tauri/src/sync_drive.rs), habrá que adaptar:
    1. `Spreadsheet` → `Workbook` (`E0432`).
    2. Retornos `Option` → `Result` en accesores de hoja (`.ok_or_else(...)` → `.map_err(...)`, `E0599`).
    3. Valores `u32` devueltos por valor en lugar de referencia en pruebas (`E0614`).
    4. Limpieza de llamadas marcadas `deprecated` (`get_cell_mut`, `get_sheet_mut`, `get_value` → `cell_mut`, `sheet_mut`, `value`).
- **Pendiente opcional menor tras PR #35 (`src-tauri/src/masivo.rs`):** sin credenciales de IA, si un documento histórico lleva `"Año documento: 2026"` junto a una audiencia sin año explícito (ej. `"18 de noviembre"`) y se procesa en un año posterior (ej. marzo de 2027), `recortar_antes_de_observacion` recorta la línea de contexto y la fecha hereda el año de referencia actual en lugar de `2026`; cubrir en un micro-fix aparte con prueba de fecha de referencia fija si llega a requerirse.

---

## `2026-12-14` — Patrón positivo estricto para resúmenes y conservación de prefijo previo al primer caso (`fix/masivo-filtro-resumen-positivo`)
- **Filtro único de resúmenes sin falsos positivos (`src-tauri/src/masivo.rs`):**
  - Unificado `es_fila_resumen_sin_audiencia` con patrón positivo estricto (`es_encabezado_resumen_kpi_positivo` al inicio de línea —incluyendo `Porcentaje (%): ...` antes de normalizar— o fila tabular con `|` + `%` + etiqueta KPI inequívoca sin señales de tipo de audiencia) y rechazo inmediato ante radicados o señales de caso (`radicado`, `procesado`, `seguido contra`, ` contra `, o continuación de audiencia), eliminando la función duplicada `es_linea_total_resumen_estricto`.
  - Con ello se conservan observaciones legítimas (como `"Se acordó el porcentaje de rebaja de pena..."`, incluso en filas con `|` y `%`) sin credenciales de IA, mientras se siguen excluyendo totales y KPIs (`"Total de audiencias: 3"`, `"Total de audiencias del Juzgado 2: 3"`, `"Porcentaje (%): 42.1%"`, filas de tabla KPI).
- **Conservación del prefijo previo al primer caso (`segmentar_por_parrafos_judiciales`):**
  - Las líneas anteriores a `indices_inicio[0]` (salvo encabezados compartidos `Fecha:`/`Día:`) se conservan: la que inicia una audiencia pendiente (`parece_parrafo_caso_judicial` / `es_inicio_caso_previo_adicional`) permanece como caso propio al inicio con sus continuaciones inmediatamente siguientes adjuntas (`casos.last_mut()`), y el contexto previo sin audiencia antecedente se anexa al primer caso bajo `"Contexto del documento: ..."` (recortado por `recortar_antes_de_observacion` antes de extraer `fecha_orden` para no pisar la fecha real de la audiencia).
- **Pruebas:** Añadidas pruebas de conservación en ruta completa sin credenciales (`test_conservacion_observacion_porcentaje_y_prefijo_sin_credenciales`) y casos unitarios en `test_ficha_multilinea_no_se_divide_en_multiples_casos`; verificación con `cargo test --manifest-path src-tauri/Cargo.toml`: **`205` unitarias + `8` integración = `213` aprobadas** (`0` fallos, `0` advertencias; `6` `#[ignore]`).

---

## `2026-12-14` — Reglas de criterio crítico, control de tamaño de PR, convergencia de revisiones e invariantes de datos en `AGENTS.md` (rama `docs/reglas-criterio-critico-y-control-alcance`)
- **Contexto:** Tras fusionar en `main` PR #26 (`feat/preorganizacion-masivo-ia`) y PR #27 (`feat/masivo-falta-info-filtro`), se incorpora este cambio acotado y exclusivo de documentación operativa sin tocar código fuente.
- **Cambios en [`AGENTS.md`](../../AGENTS.md):**
  - Añadido punto **§3.5 (Criterio crítico antes de actuar)** para exigir evaluación de alternativas más eficientes antes de parchar mecánicamente.
  - Añadidos puntos **§8.5 (Control de tamaño de cambios y división en partes)**, **§8.6 (Convergencia de revisiones tras 3 rondas)** y **§8.7 (Invariantes sobre pérdida de datos con patrón positivo estricto y prueba de conservación)**.
- **Pendiente de un PR pequeño posterior:** rediseñar `es_fila_resumen_sin_audiencia` (`src-tauri/src/masivo.rs`) con patrón positivo estricto y revisar la conservación de contexto anterior al primer caso en `segmentar_por_parrafos_judiciales`.

---

## `2026-12-14` — `Por revisar` unificado con todos los pendientes y `Falta información` como filtro rápido (rama `feat/masivo-falta-info-filtro`)
- **Vista unificada sin saltos numéricos (`src/lib/components/ProcesosMasivosView.svelte`, `src/App.svelte`, `src/lib/components/ConfigIaModal.svelte`):**
  - `casosPorRevisar` en `ProcesosMasivosView.svelte` incluye todos los casos pendientes (`por_revisar`, `falta_info` y `error`) ordenados por `indice` ascendente del documento original (`Caso #1, #2, #3...` sin saltarse números cuando un caso tiene información incompleta), manteniendo los distintivos `.is-missing`, `"Información incompleta"`, pregunta orientadora y botones propios (`Editar y enviar`, `Confirmar falta de info`, `Enviar así`).
  - `Falta información` se mantiene como pestaña de filtro rápido sobre esos mismos pendientes (con indicador `.tab-count.is-warn` igual que `Duplicados`), mientras `casosElegiblesLote` sigue exigiendo `c.estado === "por_revisar"` y `!c.posible_duplicado` para impedir que el envío automático en lote suba casos clasificados como `falta_info` o posibles duplicados.
  - Corregido `mostrarBannerReevaluacion` y su texto para usar `casosPorRevisar.length` sin doble conteo de `casosFaltaInfo`, simplificado `irACasoEnLote` (`enviados` o `por_revisar`), incluido `error` en `loteMasivoPendientes` (`App.svelte`) para igualar el contador superior y ajustada la descripción de `"Exigir"` en `ConfigIaModal.svelte`.
- **Verificación completa (`tests/ui.spec.mjs`, `docs/memory/ui/README.md`):**
  - `npm run build`, `audit_ui.py` (`18` excepciones base, `0` hallazgos nuevos), `npm run test:ui` (**`28/28` aprobadas**, incluyendo las aserciones actualizadas y la nueva prueba de filtro rápido y orden consecutivo sin huecos en escritorio, más verificación de conteo de tarjetas y ausencia de desbordamiento en móvil `360x780`), `cargo test --manifest-path src-tauri/Cargo.toml --offline` (`204` unitarias + `8` integración = `212` aprobadas), `check_suite.mjs` (`84` pruebas) y `configure-android.mjs --check` (`OK`).

---

## `2026-12-14` (sexta ronda PR #26) — Etiquetas repetidas completas, continuaciones en párrafos y protección de `Procesado:` con juzgado (`feat/preorganizacion-masivo-ia`)
- **Segmentación determinista por párrafos (`src-tauri/src/masivo.rs`):**
  - Extraído `es_cuerpo_audiencia_completa` como criterio compartido entre `es_parrafo_independiente_para_segmentar` y `segmentar_por_parrafos_judiciales`.
  - Cuando todas las líneas etiquetadas no-fecha comparten una única etiqueta repetida de cabecera completa (`Audiencia:`, `Juzgado:`, `Despacho:` o `Despacho judicial:`) y cada una describe una audiencia completa (`>= 3`), `segmentar_por_parrafos_judiciales` las separa en casos individuales mientras mantiene bloqueadas las fichas con etiquetas mixtas (`Audiencia:` + `Juzgado:` + `Observaciones:`).
  - Cada segmento agrupado en `segmentar_por_parrafos_judiciales` conserva las líneas de continuación posteriores a cada caso (`indices_inicio[pos]..fin`, incluidas líneas `Fecha: ... reprogramada`) unidas con `"\n"`. Antes de agrupar solo se excluyen líneas que cumplen el patrón positivo estricto `es_linea_total_resumen_estricto` (conservando observaciones legítimas como `"porcentaje de rebaja"` y excluyendo totales como `"Total de audiencias: 3"` o `"Total de audiencias del Juzgado 2: 3"`).
  - Limitaciones conocidas (pendientes para un PR posterior): (1) cualquier línea anterior al primer caso `indices_inicio[0]` (no solo encabezados `Fecha:`/`Día:`, por ejemplo `Defensor asignado: ...`) queda omitida en esta ruta de agrupación —pérdida de contexto previo, no de audiencias—; y (2) la separación exige `indices_inicio.len() * 2 >= lineas_no_vacias.len()`.
  - `es_cabecera_sujeto_solo` deja de excluir `juzgado`/`despacho` para proteger cabeceras `Procesado: ... - Juzgado ...` sin radicado ni resultado cuando anteceden a líneas judiciales.
- **Verificación:** `cargo test --manifest-path src-tauri/Cargo.toml --offline`: **`204` unitarias + `8` integración = `212` aprobadas** (`0` fallos, `0` advertencias; `6` `#[ignore]`).

---

## `2026-12-14` (quinta ronda PR #26) — Fichas etiquetadas, encabezado compartido y desambiguación documental de fuentes (`feat/preorganizacion-masivo-ia`)
- **Segmentación de fichas vs encabezados compartidos (`src-tauri/src/masivo.rs`):**
  - Añadidos `etiqueta_campo_ficha` (evalúa el prefijo antes de `:` sin perder el separador al normalizar), `es_encabezado_fecha_etiquetado`, `es_campo_ficha_etiquetado`, `es_cabecera_sujeto_solo` y `es_cabecera_radicado_ficha` (protege cabeceras `Radicado:` o `Procesado:` incluso con juzgado acompañante cuando no contienen audiencia+resultado, sin bloquear párrafos narrativos completos que inician con `Procesado:` o `J2PCA, usuario:`).
  - `es_parrafo_independiente_para_segmentar` admite también párrafos completos sin radicado ni despacho cuando combinan tipo de audiencia y resultado (`(tiene_audiencia && tiene_resultado)`).
  - `segmentar_por_parrafos_judiciales` distingue encabezados compartidos `Fecha:`/`Día:` seguidos de audiencias independientes respecto de fichas con campos internos, manteniendo además intacto `test_segmentacion_archivos_reales_carpeta_masivo` sobre `INFORME OCT - NOV 2026.docx`.
- **Desambiguación de fuentes con mismo CUI y fecha sin hora (`src-tauri/src/masivo.rs`):**
  - Añadido `desambiguar_candidatos_fuente` dentro de `buscar_segmento_fuente_para_item`: cuando existen múltiples filas compatibles (mismo CUI y fecha sin hora), prioriza coincidencia única de `fuente_literal` o desempate único por tokens del texto normalizado, y devuelve `None` si persiste empate. Ese `None` solo evita la asignación del selector; el saneador puede seguir asignando la primera fila que contiene la cita literal.
- **Verificación y pruebas de regresión:** `cargo test --manifest-path src-tauri/Cargo.toml --offline`: **`204` unitarias + `8` integración = `212` aprobadas** (`0` fallos, `0` advertencias; `6` `#[ignore]`).

---

## `2026-12-14` (cuarta ronda PR #26) — Preservación de fichas multilínea en `segmentar_por_parrafos_judiciales` (`feat/preorganizacion-masivo-ia`)
- **Segmentación determinista sin fragmentación de fichas (`src-tauri/src/masivo.rs`):**
  - Extraídos los helpers de detección de campos de ficha y cabeceras de radicado (compartidos con `es_linea_inicio_caso_independiente`).
  - `segmentar_por_parrafos_judiciales` evita dividir bloques con campos de ficha o cabeceras de radicado sin resultado en líneas sueltas, delegando los listados multificha a `segmentar_por_encabezados_o_radicados`, mientras `parece_parrafo_caso_judicial` mantiene el reconocimiento de notas breves para recuperación y resumen.
  - Añadida prueba de regresión `test_ficha_multilinea_no_se_divide_en_multiples_casos`.
- **Verificación:** `cargo test --manifest-path src-tauri/Cargo.toml --offline`: **`203` unitarias + `8` integración = `211` aprobadas** (`0` fallos, `0` advertencias; `6` `#[ignore]`).

---

## `2026-12-14` (tercera ronda PR #26) — Anonimización de pruebas, filtro de comunicaciones con estado explícito y desambiguación estricta (`feat/preorganizacion-masivo-ia`)
- **Privacidad y filtro de comunicaciones (`src-tauri/src/masivo.rs`):**
  - Anonimizados todos los nombres, CUIs, cédulas, teléfonos y frases sensibles en las pruebas unitarias con texto en línea de `masivo.rs`; las pruebas en vivo con API usan `#[ignore]` y las pruebas de segmentación local solo leen `Archivos_reales_para_entrenamiento_masivo/` condicionalmente si la carpeta existe en el equipo.
  - `es_gestion_contacto_sin_audiencia` prioriza estados explícitos (`Estado: SI/NO`, `Realizada: SI/NO` o `clasificar_realizacion_texto`) antes de palabras de comunicación (`WhatsApp`, `teléfono`, `apagado`), evitando descartar audiencias reales con observaciones de contacto.
  - `es_fila_resumen_sin_audiencia` excluye falsos positivos por `%` en notas breves con señales judiciales (`parece_parrafo_caso_judicial` / `clasificar_realizacion_texto`), manteniendo la vía sin credenciales intacta para notas de audiencias con porcentaje.
- **Parser, fechas/horas, concurrencia y recuperación (`ai.rs`, `config.rs`, `masivo.rs`):**
  - `parsear_audiencias_preorganizadas_json` devuelve `Err` cuando `audiencias` es un array no vacío pero ningún elemento sobrevive al parseo/filtro (reservando `Ok([])` exclusivamente para `{"audiencias": []}`).
  - `CONFIG_IO_LOCK` (`config.rs`) serializa lecturas con migración (`cargar_settings_en`) y escrituras atómicas (`guardar_settings_en`) para evitar condiciones de carrera sobre `settings.json`.
  - `anio_es_parte_de_radicado` impide confundir prefijos de radicado (`2024-00123`) con años explícitos; `extraer_todas_horas_24` soporta minutos de un dígito tras `:` (`2:5 pm` -> `14:05`) sin leer minutos como horas independientes.
  - `recuperar_audiencias_omitidas_de_ventana` añade **Pasada `1a-bis`** (anclaje documental exacto y único cuando falta hora), exige unicidad de candidato compatible (`<= 1`) en Pasadas `1b`, `1c` y `2` cuando falta hora o hay varias filas compatibles, conserva notas breves judiciales sin CUI/fecha cuando el LLM las reescribe sin anclaje, y `clave_dedup_preorganizada` incluye `fuente_literal` para no colapsar registros distintos.
- **Verificación (`cargo test`, UI y suites auxiliares):** `cargo test --manifest-path src-tauri/Cargo.toml --offline`: **`202` unitarias + `8` integración = `210` aprobadas** (`0` fallos, `0` advertencias; `6` `#[ignore]`), `check_suite.mjs` (`84/84`), `configure-android.mjs --check` (`OK`), `npm run build`, `audit_ui.py` (`18` base/`0` nuevas) y `npm run test:ui` (`27/27`).

---

## `2026-12-14` (segunda ronda PR #26) — Blindajes de seguridad, anclaje documental y cobertura tras revisión de CodeRabbit (`feat/preorganizacion-masivo-ia`)
- **Backend y pruebas Rust (`ai.rs`, `config.rs`, `masivo.rs`):**
  - `formatear_error_red` reporta el timeout real aplicado (`45s` o `90s`); `parsear_audiencias_preorganizadas_json` devuelve `Err` si falta el array `audiencias` en lugar de tratar `{}` como lista vacía.
  - `guardar_settings_en` en Unix abre archivos temporales con `create_new(true)` y modo `0o600` (CWE-732), verificando permisos y persistencia real al normalizar catálogos en `config::tests`.
  - `extraer_todas_fechas_iso_explicita` añade patrón mes-día-año y `extraer_todas_dia_mes_sin_anio` ignora fechas seguidas de año explícito (ej. `"29 de febrero de 2027"` no cae al año bisiesto de referencia).
  - `normalizar_fecha_hora_item_con_referencia` conserva la fecha elegida en fuentes multifecha; `validar_y_sanear_preorganizadas` descarta narraciones no anclables al documento (`!fuente_usable`) y `resolver_items_ventana_preorganizacion` activa respaldo filtrando también `es_gestion_contacto_sin_audiencia`.
  - `extraer_todas_horas_24` normaliza `"10 a. m."`/`"2 p. m."` sin minutos; `recuperar_audiencias_omitidas_de_ventana` rechaza horas discrepantes o ambiguas en Pasadas `1b`/`1c` cuando ambas tienen CUI único y fecha, evita cruzar horas conocidas en Pasada `2` y exige coincidencia de radicado corto cuando ambos lados lo incluyen en Pasada `3`.
- **UI E2E y verificación (`tests/ui.spec.mjs`):** eliminada carrera temporal de `450 ms` en `PREPARACION_LENTA` mediante promesa controlada (`__LOKUS_RESOLVE_PREPARACION__`).
  - `cargo test --manifest-path src-tauri/Cargo.toml --offline`: **`202` unitarias + `8` integración = `210` aprobadas** (`0` fallos, `0` advertencias; `6` `#[ignore]` en vivo).
  - Frontend y suites auxiliares: `npm run build` (`20.01s`), `audit_ui.py` (`18` base / `0` nuevas), `npm run test:ui` (`27/27`), `check_suite.mjs` (`84/84`) y `configure-android.mjs --check` (`OK`).

---

## `2026-12-14` — Resolución de revisiones PR #26, orden consecutivo del documento, contraste real en vivo y verificación visual UI (rama `feat/preorganizacion-masivo-ia`)
- **Enfoque consecutivo según documento original en Procesos Masivos (`ai.rs`, `masivo.rs`, `App.svelte`, `ProcesosMasivosView.svelte`, `tests/ui.spec.mjs`):**
  - Prompt de Etapa 1 (`SYSTEM_PROMPT_PREORGANIZACION_MASIVO`, `preorganizar_bloque_masivo_con_llm_con_settings`), `preorganizar_y_segmentar_casos_con_settings`, `preparar_lote_masivo_con_app_en` y `ordenar_y_contar_lote` preservan estrictamente el **orden de aparición en el documento original** (`indice` consecutivo `0..N`) sin reordenar cronológicamente ni por confianza descendente.
  - `ProcesosMasivosView.svelte` ordena las 4 bandejas (`Por revisar`, `Duplicados`, `Falta información`, `Recién enviados`) por `(a.indice ?? 0) - (b.indice ?? 0)` eliminando saltos visuales; `src/App.svelte` unifica el mensaje `"Organizando audiencias del documento con IA..."`.
- **Correcciones derivadas del contraste directo contra los 17 documentos reales (incluyendo `Heyner.docx`) (`masivo.rs`, `ai.rs`):**
  - **CUI real vs cédulas/teléfonos (`>= 15` dígitos) y cruces entre procesos:** `cuis_largos_de_texto`, `radicado_valido_en_ventana`, `texto_tiene_cui_alucinado` y `tiene_senales_audiencias_reales` exigen `>= 15` dígitos; `recortar_antes_de_cruce_otra_audiencia` + `cuis_principales_de_item` aíslan el radicado principal antes de `"porque estaba en..."` o `"Como observación"` evitando duplicar o revertir audiencias con cruce del mismo día.
  - **Reprogramaciones en observaciones, encabezados y gestiones administrativas:** `recortar_antes_de_observacion` excluye fechas futuras tras `Obs:`, `Reprogramad[ao]`, `se/la reprograma`, `fija el día`, `se fijó para`, `será presentado` o `para verificación` (sin truncar documentos cuyo título empiece por palabra clave, y con respaldo en `extraer_fecha_hora_orden_fallback`); `es_encabezado_fecha_seccion` bloquea frases de reprogramación/gestión como `"SE REPROGRAMO PARA EL 20 ENERO 2027"`; `SYSTEM_PROMPT_PREORGANIZACION_MASIVO`, `es_fila_resumen_sin_audiencia` y `es_gestion_contacto_sin_audiencia` filtran resúmenes KPI y gestiones puras de WhatsApp/correo/incapacidad sin audiencia celebrada o fracasada.
  - **Formatos reales de hora/fecha, multifechas, radicados cortos y bloques (`<= 5000` chars):** soporte para `2.00 PM`, `2:00.p.m`, `8: am`, `8: 00 a.m`, `2:30 P. M.`, `10,30 de la mañana`, `O5 DE NOVIEMBRE` (`O` inicial), actas `VEINTIUNO (21) DE OCTUBRE ... (2.026)` y orden regex de 2 dígitos antes de 1 dígito (`noviembre 17` sin truncar a `01`); herencia de fecha compacta `NOVIEMBRE 6.-` en `segmentar_ventana_determinista_con_fechas`; emparejamiento por radicados cortos (`6..14` dígitos) + fecha principal antes de fechas secundarias en `buscar_segmento_fuente_para_item` y `recuperar_audiencias_omitidas_de_ventana`; ventanas de `<= 5000` chars con `Semaphore::new(4)`; y tolerancia en `clasificar_realizacion_texto` para audiencias instaladas luego suspendidas.
- **Blindajes de revisores PR #26 (Greptile + CodeRabbit), `config.rs` y accesibilidad:**
  - Validación estricta de calendario con `NaiveDate::from_ymd_opt`, preservación de día/mes propio heredando `Año: YYYY`, cruce enero/diciembre y respeto a `Año: YYYY` en `expandir_abreviaciones_y_compacto_en_fecha`, `<FUENTE_DOCUMENTAL>` en autoverificación selectiva, offsets UTF-8 seguros (`construir_mapa_digitos_texto` + `avanzar_cursor_utf8`), `o3-mini` preservado en `normalizar_modelo_openai`, escritura atómica con temporal único + `sync_all()` sin mutar modelo del proveedor inactivo en `config.rs`, `TempStressDir` en tests en vivo y `@media (prefers-reduced-motion: reduce)` verificado en Chromium.
- **Verificación completa ejecutada:**
  - `cargo test --manifest-path src-tauri/Cargo.toml --offline`: **`200` unitarias + `8` integración = `208` aprobadas** (`0` fallos, `0` advertencias; `6` `#[ignore]` omitidas en corrida normal).
  - Pruebas en vivo contra documentos reales con API real: `test_live_preorganizacion_relacion_cronologica_docx` (**`45/45` casos** en formato narrativo con `has_fuente_doc=true` y Etapa 2 ok) y `test_live_preorganizacion_todos_archivos_reales` (**17/17 archivos reales**: `6/6` actas PDF únicas con fechas intactas, `AVANCE` `13/13`, `Heyner.docx` `20/20`, `LISTADO 23 NOV` `15/15`, `LISTADO 10 NOV` `10/10`, `Lo_que_le_mandan_en_texto_por_whatsapp.txt` `9/9`, `informe noviembre` `14/14`, `relacion_audiencias_cronologica.docx` `45/45`, `INFORME MES NOVIEMBRE` `79/80` redactados, `INFORME OCT - NOV` `39/40` redactados, `ACTUALIZACION` `46/47` redactados, `INFORME DEL 20 DE OCTUBRE` `94` casos tras filtrar gestiones sin audiencia, y `4/4` muestras Etapa 2 en verde).
  - Frontend y UI: `npm run build` (`10.36s`), `audit_ui.py` (`18` base/`0` nuevas), `npm run test:ui` (`27/27`), `check_suite.mjs` (`84/84`), `configure-android.mjs --check` (`OK`), e inspección visual directa en Chromium (`1440x900` oscuro, `1440x900` claro con `"Ver extracto original del documento"` abierto y `390x844` móvil, `0` desbordamientos, `0` errores de consola).
- **Plantilla externa (`Plantilla_para_modelos`):** actualizado `AGENTS.md` (`22,585` bytes < 24 KB) y `docs/agent/TESTING.md` §7 incorporando el patrón **Modo Demo / Simulación Offline**.

---

## `2026-12-13` — Etapa 1 Automática de Pre-Organización Cronológica en Procesamiento Masivo (rama `feat/preorganizacion-masivo-ia`)
- **Pre-Organizador IA siempre activo (`src-tauri/src/ai.rs`):**
  - Añadido `AudienciaPreorganizada`, esquemas JSON estrictos (OpenAI/Gemini), timeout extendido (`90s` cuando `max_tokens >= 4000`) y `preorganizar_bloque_masivo_con_llm_con_settings`.
  - Redacta cada audiencia en formato narrativo independiente con el orden exacto solicitado (`radicado → fecha → juzgado → hora → realización → observaciones`, plantilla `"Dentro del radicado..."`), heredando fechas/encabezados de sección sin inventar datos ni expandir siglas (`J2PCA`, `JPMSA`, `CTO`, `MPAL`, `FC`, etc.), e inyectando dinámicamente `instruccion_fecha_referencia_actual(Local::now().date_naive())` en Etapa 1 y Etapa 2 (año actual en feb–dic; en enero, diciembre → año anterior y enero → año actual).
  - Aislado `test_base_legacy_python_integrada` contra `memoria_base_embebida()` + `MemoriaAprendizaje::default()` para no depender de reinicios manuales locales en `config/ia_aprendizaje.json`.
- **Ventanas contextuales, validación anti-alucinación, rescate de omisiones y fuente real (`src-tauri/src/masivo.rs`, `src-tauri/src/lib.rs`, `src-tauri/src/ai.rs`):**
  - Implementados `dividir_documento_en_ventanas_contextuales` (con `es_limite_seguro_entre_casos` para no partir audiencias narrativas multilínea y desborde suave hasta `+2,500` chars), `texto_respaldo_con_contexto` + `segmentar_ventana_determinista_con_fechas` (conservando fecha y columnas heredadas en fallback), `validar_y_sanear_preorganizadas` (ancla `fuente_literal` contra la ventana, filtra resúmenes, corrige CUI alucinado y revierte a `fuente_literal` si Etapa 1 contradice fecha u hora), `recuperar_audiencias_omitidas_de_ventana` (emparejamiento 1-a-1 para rescatar casos omitidos o descartados con CUI válido), `recortar_antes_de_observacion` + `normalizar_fecha_iso_con_referencia` (prioridad posicional + regla dinámica año actual/enero), `ordenar_items_cronologicamente`, `preorganizar_y_segmentar_casos_con_settings` y eventos `masivo://preparacion` (`ProgresoPreparacionMasivoEvento`).
  - Añadido `extraer_datos_audiencia_con_contexto_y_fuente` (`ai.rs`) y `texto_fuente_autentica` (`masivo.rs`): Etapa 2 usa la narración limpia para el prompt LLM pero verifica confianza, `verificado_100`, autoverificación y retroalimentación de aprendizaje directamente contra `fuente_documento` literal.
  - Añadidos campos opcionales `CasoMasivo.fuente_documento` y `CasoMasivo.fecha_orden`.
- **Política de pruebas locales con datos reales (`.greptile/rules.md`, `.coderabbit.yaml`, `docs/memory/PROJECT_CONTEXT.md`):**
  - Autorizadas explícitamente las pruebas locales manuales marcadas con `#[ignore]` que leen carpetas ignoradas en `.gitignore` (`Archivos_reales_para_entrenamiento_masivo/`) e imprimen diagnósticos locales en consola del desarrollador, manteniendo prohibida cualquier exposición de API keys o PII en código rastreado, CI, logs de producción o exportaciones.
- **Migración automática de modelos OpenAI retirados (`src-tauri/src/config.rs`, `src/lib/constants.js`, `AGENTS.md`, `docs/memory/PROJECT_CONTEXT.md`):**
  - Actualizado el modelo por defecto a `gpt-6-luna` y catálogo `MODELOS_OPENAI` vigente (`gpt-6-luna`, `gpt-6.1-terra`, `gpt-6.2-sol`, `gpt-6.3-astra`, `gpt-4.1-mini`, `gpt-4.1`, `gpt-4o-mini`, `gpt-4o`).
  - Implementada migración transparente en `normalizar_modelo_openai` para modelos retirados el `2026-12-11` y sus snapshots (`gpt-5-nano*` → `gpt-6-luna`; `gpt-5-mini*`/`o4-mini*`/`gpt-4.1-nano*` → `gpt-6.1-terra`; `gpt-5`/`gpt-5-202*`/`gpt-5-pro*`/`o3*` → `gpt-6.2-sol`), cubierta por `test_migracion_modelos_openai_retirados`.
- **UI Masiva sin opciones extra (`src/App.svelte`, `src/lib/components/ProcesosMasivosView.svelte`, `src/lib/components/MasivoEditModal.svelte`, `src/app.css`):**
  - Progreso en vivo durante la fase de pre-organización (con barra por bloque o animada indeterminada).
  - Tarjetas y modal de edición muestran claramente `"Texto organizado por IA"` sobre la versión redactada y mantienen debajo un `<details class="masivo-raw-details">` (`"Ver extracto original del documento"`) cuando existe `fuente_documento` distinta.
- **Verificación:**
  - `cargo test --manifest-path src-tauri/Cargo.toml --offline`: `177` unitarias + `8` integración en verde, `0` fallos, `0` advertencias (incluyendo 4 pruebas nuevas de blindaje Greptile).
  - Prueba en vivo `test_live_preorganizacion_relacion_cronologica_docx` (verificando Etapa 2 contra `fuente_documento`): **`45/45` audiencias** (`45/45` formato `"Dentro del radicado..."`, orden `2026-11-18` → `2026-12-09`, Etapa 2 en muestra detectando `mot='Juez'` en `#01` y `#23`), más prueba en vivo previa `test_live_preorganizacion_todos_archivos_reales` sobre los **16 archivos reales** (`382` casos totales).
  - Frontend y suites auxiliares: `npm run build`, `audit_ui.py` (`18` excepciones base, `0` nuevas), `npm run test:ui` (`25/25`), `check_suite.mjs` (`84/84`) y `configure-android.mjs --check` (`OK`).

---

## `2026-12-13` (previo en `main`/`rust-tauri`) — Limpieza de PRs, Dependabot y CodeQL
- Fusionados en `main` y sincronizados con `rust-tauri`: PR #25 (vía alternativa para PRs de solo lockfiles), PR #22 (`npm-minor-and-patch`), PR #17 (`actions/upload-artifact` v7), PR #18 (`actions/checkout` v7), PR #21 (`base64 0.23.1`), PR #20 (`zip 9.9.0`) y PR #19 (`cargo-minor-and-patch`). Cerrados #23 y #24 (Vite 8 acoplado). Descartadas 6 falsas alarmas CodeQL (`used in tests`); alertas Dependabot reducidas de 4 a 3 (exclusivas de `zip 2.6.1` transitivo en `umya-spreadsheet 2.3.3`, a espera de `umya-spreadsheet 4.0.0` estable).

---

## `2026-12-12` — Flujo claro de Commits/Pull Requests y Bots de GitHub (`Plantilla_para_modelos` + `Lokus`)
- **Plantilla modelo (`/home/trsitamskull/Documentos/Personal/programas/Plantilla_para_modelos/`):**
  - Creado/ampliado `docs/agent/GITHUB_WORKFLOW.md` con reglas para que el agente gestione ramas, commits y Pull Requests **preguntando antes al humano en lenguaje cotidiano sin tecnicismos**, el protocolo de 4 pasos para bots de GitHub, los modos **ligero** vs **doble filtro (CodeRabbit + Greptile)** y el ciclo iterativo de lectura y resolución de hilos en el PR.
  - Actualizado `AGENTS.md` (`21,963` bytes, `< 24 KB`), `docs/agent/TESTING.md` (aislamiento obligatorio de datos reales y verificación móvil UI) y `docs/agent/TOOLING.md` (higiene de disco y cachés de compilación aprendida en Lokus).
- **Parches de seguridad y vía alternativa para lockfiles (`Cargo.toml`, `Cargo.lock`, `docs/agent/GITHUB_WORKFLOW.md`):**
  - Fusionados **PR #15** (`cookie 0.18.2 → 0.18.4`, CI en verde) y **PR #14** (`zip 2.6.1 → 9.0.5` directo en Lokus, CI en verde) para reducir vulnerabilidades reportadas por Dependabot.
  - Definida explícitamente en `docs/agent/GITHUB_WORKFLOW.md` (y en `Plantilla_para_modelos`) la vía alternativa de aprobación cuando un PR solo modifica lockfiles excluidos por CodeRabbit/Greptile (revisión manual del diff + CI en verde + confirmación humana transparente sin declarar completado el doble filtro).
- **Adaptación y bots activados en Lokus:**
  - Creados [`docs/agent/GITHUB_WORKFLOW.md`](../agent/GITHUB_WORKFLOW.md), [`.github/pull_request_template.md`](../../.github/pull_request_template.md), [`.coderabbit.yaml`](../../.coderabbit.yaml) (en español `es-ES`), [`.greptile/config.json`](../../.greptile/config.json) + [`.greptile/rules.md`](../../.greptile/rules.md) (lógica/sintaxis en español), [`.github/dependabot.yml`](../../.github/dependabot.yml) (`npm`, `cargo`, `github-actions` semanales) y [`.github/workflows/codeql.yml`](../../.github/workflows/codeql.yml) (CodeQL v4 para `javascript-typescript` y `rust`).
  - Activadas en GitHub (`Trsitamskull/Lokus`) las alertas de vulnerabilidades y actualizaciones de seguridad automáticas de Dependabot (`dependabot_security_updates: enabled`, junto con `secret_scanning` y `secret_scanning_push_protection` ya activos).
  - Actualizados [`AGENTS.md`](../../AGENTS.md) (§2.2, §3.4 y §8) y [`docs/memory/INDEX.md`](INDEX.md). Falta únicamente la autorización del usuario en navegador para instalar las apps de CodeRabbit y Greptile y confirmación para abrir el primer PR.

---

## `2026-12-08` (noche) — Pestaña `Duplicados`, comparación lado a lado y paridad compacta en `MasivoEditModal.svelte`
- **Botón `Configuración de IA` en barra superior (`App.svelte`, `AudienciaForm.svelte`):** Movido el acceso directo con icono de configuración (`Settings` de Lucide) desde el encabezado de `.extract-panel` en `AudienciaForm.svelte` hacia `.header-right` en `App.svelte` junto a Exportar/Importar (`Package`), Compartir (`Share2`) y Cuenta Google (`account-trigger-btn`).
- **Pestaña `Duplicados`, comparación lado a lado y conservación limpia del otro caso (`masivo.rs`, `ProcesosMasivosView.svelte`, `App.svelte`, `MasivoEditModal.svelte`, `app.css`):**
  - Añadida la 4.ª subpestaña **Duplicados** (filtrando `por_revisar` + `falta_info` con `posible_duplicado`, con contador cálido `.tab-count.is-warn` y distribución 2×2 en `< 660px`).
  - Añadido snippet reutilizable `comparacionDuplicado` (`.masivo-dup-compare` de 2 paneles lado a lado en escritorio y apilado en `< 660px`, compartido también en *Por revisar* y *Falta información* vía `tarjetaPendiente`) que enfrenta `Este caso` vs la contraparte (`Caso #N (mismo lote)` con su texto original, enlace `Ir al Caso #N` y botón `Descartar #N (conservar este)`, o `Registro #N (planilla · fila M)` cruzado contra `registros` / `posible_duplicado`), destacando campos distintos con `.is-diff`.
  - Corregido en `src-tauri/src/masivo.rs` (`detectar_duplicados_internos_lote`): al recalcular el lote tras descartar un caso (`Sí, duplicado` o `Falta info`), se limpian referencias `fila_excel == 0` ya obsoletas para que **cualquiera** de los dos casos conservado quede limpio (sin etiqueta ni bloqueo de duplicado) para editarse, enviarse o rechazarse (cubierto por `test_confirmar_duplicado_interno_conserva_el_otro_caso_limpio`).
  - Aclarada la etiqueta del diálogo de duplicado en `MasivoEditModal.svelte` para distinguir `caso #N del lote` vs `registro #N en planilla`.
- **DRY (`constants.js` + `TimePickerInput.svelte` + `AudienciaForm.svelte`):** Extraídos `convertir24a12`, `convertir12a24`, `validarHora12Partes`, `parsearHoraHHMM` y `formatearHoraHHMM` en `src/lib/constants.js` y el componente Svelte 5 reutilizable `src/lib/components/TimePickerInput.svelte` (12h `HH : MM` con acotado automático en vivo `01..12` y `00..59`, `AM/PM`, incremento/decremento cíclico `ArrowUp`/`ArrowDown`, `HORAS_RAPIDAS` opcional vía `showPresets` y `obtenerError()` síncrono), manteniendo `AudienciaForm.svelte` intacto en sus 6 accesos rápidos de hora (`-244` líneas netas).
- **Edición masiva compacta (`MasivoEditModal.svelte` + `src/app.css`):** `MasivoEditModal.svelte` adopta `Fecha` (`DatePickerInput` + `Hoy` + `{registros}` + `#masivo-fecha-error-msg`), `<TimePickerInput idHora="masivo-hora" idMinuto="masivo-minuto" showPresets={false} />`, fila lado a lado `¿Se realizó?` (`SI` / `NO` de `38px`) + `Motivo` (`#masivo-motivo`) al seleccionar `NO`, y listas `CustomSelect` compactas (`max-height: 132px`, 3–4 opciones visibles + `asegurarPopoverVisibleEnModal()`).
- **Verificación:** `audit_ui.py` (`18` hallazgos base, `0` nuevos), `npm run build` y `npm run test:ui` (`25` pruebas Playwright aprobadas incluyendo comparación lado a lado, pestaña `Duplicados`, salto `Ir al Caso #1`, validación móvil `360x780` sin desbordamiento, y modal compacto).

---

## `2026-12-08` — Publicación Release `v6.1.0`
- **Versión:** `6.0.0` → `6.1.0` en `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, `CHANGELOG.md`, `AGENTS.md`, `docs/memory/PROJECT_CONTEXT.md` y `docs/DISTRIBUCION_Y_RELEASE.md`, incluyendo las mejoras de sincronización Drive sin duplicados y la calibración de confianza en 5 niveles + botón desplegable `Enviar`.

---

## `2026-12-08` — Calibración de Confianza de 5 Niveles, Envío Masivo por Niveles, Higiene de Disco y Pruebas de Estrés (`estadistica_ia.rs`, `ai.rs`, `masivo.rs`, `aprendizaje.rs`, `models.rs`, `src/`)
- **Separación de dos ejes en el motor de confianza y suficiencia:**
  - **Eje 1 (Suficiencia / `Falta info`, `prob_subible` + `banda_triaje`):** aprendido por defensor vía `CalibradorOnline` y `perfil_completitud_defensor` (`Enviar así` vs `Confirmar falta de info`).
  - **Eje 2 (Fidelidad de extracción, `confianza_porcentaje` + `banda_confianza`):** 5 bandas operativas (`verificado_100` `100%`, `seguro_95` `95–99%`, `revisar_90` `90–94%`, `poco_seguro_80` `80–89%`, `baja_seguridad` `<80%`) evaluando únicamente los campos presentes u omitidos cuando sí existían indicios en el texto fuente (sin penalizar campos opcionales legítimamente ausentes de la fuente ni `motivo` vacío cuando `realizada == "SI"`).
- **Calibración, aislamiento y correcciones de backend (`171` pruebas Rust aprobadas, `0` warnings, `5` fallos reales descubiertos y corregidos):**
  - `src-tauri/src/estadistica_ia.rs` y `ai.rs`: nueva estructura `VerificacionExtraccion` + `evaluar_confianza_y_suficiencia_con_verif`, compuertas estrictas de `verificado_100` (11 condiciones de historial `>= 15` y precisión `>= 0.90`, ausencia de deriva/borrador/autoverificación/desacuerdos, validación CUI/fecha/hora/catálogos/alias y `>= 0.85` en campos nucleares), techos deterministas por nivel (`<= 0.72` / `0.74` / `0.84` / `0.86` / `0.89` / `0.94` / `0.98` / `0.99`), curva `factor_esceptico` con arranque en frío estricto (`< 0.75` con `0` muestras, `< 0.72` tras `1` corrección) y convergencia a `1.0` desde `ev_efectiva >= 15.0` con `acc_ratio >= 0.90`, `razones_incertidumbre` y alineación entrenamiento/inferencia con `memoria_base_embebida()`.
  - `src-tauri/src/masivo.rs`, `aprendizaje.rs`, `ai.rs`: puntos de entrada aislados `*_en` (`preparar_lote_masivo_en`, `ejecutar_workers_aislado_en`, `enviar_caso_masivo_en`, `rechazar_caso_masivo_en`, `confirmar_duplicado_caso_masivo_en`, `editar_recien_enviado_masivo_en`, `deshacer_envio_masivo_en`, `evaluar_y_preparar_consolidacion_ia_en`, `obtener_cluster_listo_para_inducir_en`, `aplicar_analisis_cluster_en`, `aplicar_consolidacion_ia_en`), `ContextoExtraccionDefensor.ruta_memoria_telemetria` (`preparar_contexto_extraccion_con_estado`) y variantes `*_con_settings` sin mutar `config/` ni `~/Documentos/Lokus`. Invariante absoluta en `masivo.rs`: `conf_pct == 100 <=> verificado_100 == true && banda_confianza == "verificado_100" && posible_duplicado.is_none()`.
  - **5 fallos reales corregidos en el pipeline tras pruebas de estrés:** exclusión de códigos `<w:instrText>` en `.docx`, segmentación mixta de tablas + párrafos narrativos en `.docx`, coincidencia de CUI con grupos separados por espacios (`RE_CUI_ESPACIOS` y `equiv_cui` de `21` vs `23` dígitos en `models.rs`), división explícita por líneas horizontales (`---`, `===`, `***`, `___`) en texto libre, y separación estricta entre Eje 1 y Eje 2 con exención de opcionales ausentes en fuente.
  - **Prueba de estrés en vivo aislada (`/tmp`):** 3 iteraciones completas con API real sobre 12 archivos reales (`345` registros totales), ejecutando extracción en frío, retroalimentación, reevaluación, inducción de clústeres, consolidación y casos adversarios con `0` errores y limpieza automática de temporales.
- **Interfaz Frontend (`src/lib/components/ProcesosMasivosView.svelte`, `src/App.svelte`, `src/app.css`):**
  - Botón desplegable `.masivo-batch-send-wrap` / `.masivo-batch-send-menu` con dos opciones (`Solo 100% seguros` y `100% y ≥ 95% seguros`), cierre automático (selección, clic fuera, `Escape`, cambio de subpestaña o `procesando`), bloqueo de botones durante `enviandoBatch || enviandoId`, y adaptación móvil `position: static` bajo `@container workspace (width < 660px)` (`audit_ui.py` mantenido en `18` hallazgos base, `0` nuevos).
  - Helper `infoConfianza(pct)` con los 5 niveles, línea discreta `.masivo-uncertainty-note`, paridad de adjunto `.md` (`text/markdown`), y optimización de `enviarCasoMasivo(..., { refrescar })` + `enviarSegurosMasivo` (difiriendo recarga de planilla/aprendizaje/Drive a `finally` y protegiendo el tope de 100 filas).
- **Higiene permanente de disco y memoria (`AGENTS.md`, `docs/memory/PROJECT_CONTEXT.md`, `DESIGN.md`, `docs/memory/ui/README.md`, `docs/memory/ai-learning/ARCHITECTURE.md`):**
  - Regla obligatoria de medir `df -h . && du -sh src-tauri/target*` al abrir y cerrar sesión, iterar con `cargo check`, evitar variar `CARGO_TARGET_DIR`/`RUSTFLAGS`, limpiar con `npm run clean:rust` si `target/debug` > `6–8 GB` y eliminar `test-results/`, `playwright-report/` y `/tmp/lokus_*`.

---

## `2026-12-07` — Sincronización de Planillas Excel y Carpetas sin Duplicados (`excel.rs`, `sync_drive.rs`, `paquete.rs`)
- **Problema resuelto:** Al vincular dispositivos con la misma planilla o editar/mover/eliminar archivos en Google Drive (`drive.appdata`), se generaban duplicados (`*_nube_conflicto.xlsx` innecesarios), reaparecían planillas/carpetas borradas o se duplicaban rutas tras saneamientos ZIP.
- **Cambios clave:**
  - `src-tauri/src/excel.rs` y `paquete.rs`: `planillas_eliminadas` y `carpetas_eliminadas` en `.lokus_estadisticas.json` (`RegistroEstadisticasLocal`), limpieza de ancestros al crear/importar/mover, `huella_semantica_planilla`, `leer_planilla_desde_bytes`, `escribir_planilla_fusionada_en` y `reubicar_archivo_a_ruta_relativa_en`.
  - `src-tauri/src/sync_drive.rs`: adopción automática de ID remoto por ruta normalizada para huérfanos locales, igualdad semántica por contenido (`content_hash`), autolimpieza de entradas duplicadas en el manifiesto y archivos repetidos en Drive, fusión inteligente fila a fila (`fusionar_planillas_sin_conflicto`) antes de recurrir a `*_nube_conflicto.xlsx`, propagación bidireccional de renombres/movimientos (`rutas_ult_sync`) y propagación segura de borrados (`planillas_eliminadas` / `carpetas_eliminadas`).
- **Cobertura añadida:** `test_sync_edicion_concurrente_filas_distintas_fusiona_sin_duplicar_excel`, `test_sync_conflicto_real_misma_fila_respalda_sin_perdida`, `test_sync_misma_ruta_distintos_ids_adopta_id_sin_duplicar`, `test_sync_reconectar_drive_sin_hashes_no_duplica_por_zip_saneado`, `test_sync_renombrar_y_mover_planilla_se_propaga_sin_duplicar`, `test_sync_eliminar_planilla_y_carpeta_se_propaga_y_edicion_gana`, `test_sync_autolimpieza_duplicados_existentes_en_manifiesto`.

---

## `2026-12-06` — Lanzamiento Oficial `v6.0.0`
- **Publicación oficial:** Versión sincronizada `5.5.0` → `6.0.0` en `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, `CHANGELOG.md`, `AGENTS.md`, `docs/memory/PROJECT_CONTEXT.md` y `docs/DISTRIBUCION_Y_RELEASE.md`.
- **Verificación y release:** Ejecución completa de verificación local (`npm run build`, `audit_ui.py`, `npm run test:ui`, `check_suite.mjs`, `configure-android.mjs --check`, `cargo test --offline`) antes de etiquetar `v6.0.0` y publicar en `rust-tauri` y `main`.

---

## `2026-12-06` — Cierre de Producción y Distribución `v5.5.0` (Hitos M1–M5)
- **Versión:** `5.5.0` mantenida de forma consistente en `package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, `CHANGELOG.md`, `AGENTS.md`, `docs/memory/PROJECT_CONTEXT.md` y `docs/DISTRIBUCION_Y_RELEASE.md`.
- **IA y Autoaprendizaje (M1 + M2 paridad Masivo):**
  - `src-tauri/src/ai.rs`: captura temprana de `raw_llm_snap` antes del arbitraje; guardias en backfill de `tipo_habitual`/`juzgado_habitual` (`texto_contiene_indicio_juzgado_especifico`); `mantener_cto` causal (`normalizar_juzgado_catalogo_con_cto`); `\bSE FIJO\b` contextual; y sujeción del fallback de `motivo` a `!drift_motivo && heur_activa("override_local_motivo")`.
  - `src-tauri/src/patrones_abreviacion.rs`: propagación de `retractadas_por_patron` y `retracciones_sin_activo` hacia `consistencia`, bloqueando herencia `"*"` y respaldo de grafo Excel cuando el defensor retractó el patrón.
  - `src-tauri/src/aprendizaje.rs`, `estadistica_ia.rs`, `ingesta.rs`: aislamiento de deriva en `page_hinkley_por_defensor`, `tombstones_reglas` compuestos `clave_regla_tombstone(id, ambito)`, propagación de `item_bloqueado_por_reset`, retorno `"auto"` en heurísticas, `memoria_base_embebida()` en diagnóstico/gestión, rechazo de auto-alias identidad, topes `MAX_ALIAS_MEMORIA` (`180`) y `60` tombstones inactivos con fusión idempotente, decaimiento unificado `* 0.72` en preferencias, telemetría empírica Brier/ECE (`CalibracionDiagnostico` / `calibracion_telemetria`), saneamiento en `ingesta.rs` (`.max(0.0)` y deduplicación `.lokus` en `tabla_alias_raw`), y `registrar_confirmacion_duplicado[_en]` sin inflar `aciertos` ni `CalibradorOnline`.
  - `src-tauri/src/masivo.rs` y `src-tauri/src/lib.rs`: `confirmar_duplicado_caso_en` conectado a `registrar_confirmacion_duplicado[_en]` y helper compartido `disparar_induccion_y_consolidacion_en_segundo_plano` para envíos, ediciones y reevaluación masiva.
- **Seguridad, Instancia Única y Empaquetado (M2):**
  - Nuevo `src-tauri/src/instancia_unica.rs` (`#[cfg(not(mobile))]`, `std` puro vía `127.0.0.1` + `config/.lokus.instance.lock` ignorado en `.gitignore`), integrado en `lib.rs` `.setup()` para enfocar la instancia activa y salir limpiamente sin pánico si ya hay una ventana abierta.
  - `src-tauri/tauri.conf.json`, `capabilities/default.json` y `Cargo.toml`: CSP estricta en producción (`devCsp: null` para HMR local), metadatos `bundle` (`android.minSdkVersion: 24`, NSIS bilingüe, Linux `.deb`/`.appimage`), `"platforms"` explícitas en capabilities y `[profile.release]` optimizado (`lto = "thin"`, `codegen-units = 1`, `strip = "symbols"`, `opt-level = "s"`).
- **UI/UX Escritorio y Android (M3):**
  - `index.html` + `public/theme-init.js`: inicialización de tema sin script inline compatible con `script-src 'self'`.
  - `src/App.svelte`, `src/app.css`, `AudienciaForm.svelte`, `Modals.svelte`, `ProcesosMasivosView.svelte`, `ConfigIaModal.svelte`, `RegistrosTable.svelte`: `--ime-inset` reactivo vía `visualViewport` + `focusin` `scrollIntoView` + `overscroll-behavior-y: none`; guía `.onboarding-banner` cuando `archivoActual === null && sinPlanillas`; atajo `Ctrl+K` hacia `#registros-busqueda-input`; confirmación por cambios sin guardar en `modoEdicion`; restauración de foco en `Modals.svelte`; `<h1>` en las 4 vistas; telemetría `calibracion_telemetria` en `ConfigIaModal.svelte`; `DESIGN.md` actualizado (`audit_ui.py` sin hallazgos nuevos sobre las 18 excepciones base).
- **Puente Android, CI/CD y Documentación (M4 + M5):**
  - `scripts/configure-android.mjs`: endurecimiento de `WebSettings`, bandera `isInBackground` anti-doble disparo y bandera de verificación `--check`.
  - `.github/workflows/ci.yml`, `release-windows-linux.yml` (`ubuntu-22.04` en AppImage/DEB/RPM + `SHA256SUMS-linux.txt` / `SHA256SUMS-windows.txt`), `release-android.yml` (`SHA256SUMS-android.txt`) y [`../DISTRIBUCION_Y_RELEASE.md`](../DISTRIBUCION_Y_RELEASE.md).
  - Pruebas y cierre de memoria: pruebas unitarias M1/M2 en Rust, pruebas de integración (`src-tauri/tests/flujo_produccion.rs`) y E2E Playwright (`tests/ui.spec.mjs`), más actualización de `AGENTS.md`, `docs/memory/INDEX.md`, `ui/README.md`, `ai-learning/ARCHITECTURE.md` y `ai-learning/AUDIT_AND_ROADMAP.md`.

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
