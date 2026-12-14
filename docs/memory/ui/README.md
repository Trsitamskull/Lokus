# Arquitectura de Interfaz de Usuario y Android (`docs/memory/ui/`, `v5.5.0`)

> **Estado:** **Activo** (actualizado `2026-12-08` para `v6.0.0`).
> Referencia operativa complementaria a [`DESIGN.md`](../../../DESIGN.md) (tokens, tipografía, radios y excepciones de auditoría).

---

## 1. Pila y Restricciones Inmutables
- **Framework:** Svelte 5 exclusivamente con Runes (`$state`, `$derived`, `$effect`, `$props`, `$bindable`). Prohibida sintaxis Svelte 3/4 (`export let`, `$:`).
- **Estilos y Layout:** CSS Variables nativas en `src/app.css` (`data-theme="dark"` / `data-theme="light"`), CSS Container Queries (`@container app` y `@container workspace`), `@lucide/svelte` para iconografía (prohibidos emojis Unicode) y Pointer Events para Drag & Drop en `Sidebar.svelte`.
- **Seguridad CSP (`tauri.conf.json` + `index.html` + `public/theme-init.js`):**
  - La política de producción exige `script-src 'self'` sin `'unsafe-inline'`.
  - La carga síncrona inicial del tema (`localStorage.getItem("color-scheme")`) se movió de `<script>` inline en `index.html` a `public/theme-init.js`.
- **Compuerta estática (`audit_ui.py`):** `python3 .agents/skills/lokus-ui-craft/scripts/audit_ui.py --root src --format json` debe mantenerse con `total_issues <= 18` (0 hallazgos nuevos sobre las 18 excepciones documentadas en `DESIGN.md` §7).

---

## 2. Mapa de Archivos y Componentes Clave (`src/`)

| Archivo | Rol principal | Detalles clave (`v5.5.0`) |
| :--- | :--- | :--- |
| `index.html` + `public/theme-init.js` | Arranque HTML y tema sin *flash* | `viewport-fit=cover`, carga síncrona de `data-theme` bajo `script-src 'self'` |
| `src/App.svelte` | Orquestador global, IPC, atajos y ciclo de vida | `Ctrl+K` (salta a `listado` + `await tick()` + enfoca `#registros-busqueda-input`), listener `visualViewport` (`--ime-inset`) + `focusin` (`scrollIntoView` a `140ms`), confirmación de cambios sin guardar en `modoEdicion` (`edicionOriginalPayload` en `cancelarEdicion` / `seleccionarArchivo`), props `sinPlanillas` / `onCrearArchivo` / `onAbrirImportar` hacia `AudienciaForm`, verificación silenciosa de versiones al iniciar (`verificarActualizacionSilenciosa` → `.update-trigger-btn`), barra superior `.header-right` con aviso de actualización (`ArrowUpCircle`, solo si hay nueva versión), **Configuración de IA** (`Settings`), Exportar/Importar (`Package`), Compartir (`Share2`) y Cuenta Google, progreso de pre-organización (`masivo://preparacion` con `mensajePreparacion` / `progresoPreparacion`), envío masivo optimizado (`enviarCasoMasivo(..., { refrescar })` difiriendo recarga de planilla/aprendizaje/Drive a `finally` en `enviarSegurosMasivo` y guardando contra el tope de 100 filas) |
| `src/app.css` | Sistema de diseño y layout responsivo | `overscroll-behavior-y: none` en `html, body` y `.desktop-frame`; `--ime-inset: 0px` integrado con `max(env(safe-area-inset-bottom, 0px), var(--ime-inset, 0px))` en `.workspace-scroll`, `.dossier-actions`, `.modal-body` y `.toast`; barra indeterminada `.masivo-progress-fill.is-indeterminate` (con soporte estático en `@media (prefers-reduced-motion: reduce)`) y bloque discreto `.masivo-raw-details`; menú desplegable `.masivo-batch-send-menu` plano (`box-shadow: none`, `position: static` en `< 660px`) y 5 variantes `.masivo-conf-pill` (`is-perfect`, `is-high`, `is-review`, `is-mid`, `is-low`) |
| `src/lib/components/AudienciaForm.svelte` | Formulario principal e IA | Tarjeta plana `.onboarding-banner` cuando `archivoActual === null && sinPlanillas && !modoEdicion` (botones **"Crear primera planilla"** e **"Importar respaldo (.lokus) / Drive"**), `<h1>` `.dossier-title`, cuadro `.ia-clarify-panel`; usa `<TimePickerInput>` compartido (el acceso de configuración con ícono pasó a `.header-right` en `App.svelte`) |
| `src/lib/components/RegistrosTable.svelte` | Tabla/tarjetas de audiencias | `<h1>` `.dossier-title`, buscador `#registros-busqueda-input` con `aria-label="Buscar registros"`, columnas numéricas `tabular-nums` |
| `src/lib/components/ProcesosMasivosView.svelte` | Procesamiento masivo por lotes | `<h1 class="masivo-title">`, adjunto `.pdf`/`.docx`/`.txt`/`.md`/`.csv`, barra de progreso compartida para fase `masivo://preparacion` + procesamiento por casos, etiquetado `"Texto organizado por IA"` + `<details class="masivo-raw-details">` (`"Ver extracto original del documento"`) vía snippet `bloqueTextoOrigen`, **bandeja `Por revisar` unificada con todos los pendientes (`por_revisar`, `falta_info`, `error`) en orden consecutivo estricto del documento original (`indice` ascendente sin huecos)**, 4 subpestañas (`Por revisar`, y los filtros rápidos `Duplicados` y `Falta información` con `.tab-count.is-warn`, más `Recién enviados`; 2×2 en `< 660px`), comparación lado a lado `.masivo-dup-compare` (texto + campos con marcador `.is-diff` + botón `Ir al Caso #N` que salta a `Por revisar` y botón `Descartar #N (conservar este)` para conservar cualquiera de los dos casos del lote), menú desplegable `.masivo-batch-send-wrap` (`Solo 100% seguros` vs `100% y ≥ 95% seguros` restringido por `casosElegiblesLote` a `estado === "por_revisar"` sin duplicado ni falta de info) con cierre automático y bloqueo durante envío, `infoConfianza(pct)` de 5 niveles y `.masivo-uncertainty-note` |
| `src/lib/components/EstadisticasView.svelte` | Métricas y fila 111 | `<h1>` `.dossier-title`, tarjetas KPI y desglose de causales `I..P` |
| `src/lib/components/ConfigIaModal.svelte` | Configuración IA y diagnóstico | Jerarquía secuencial `h2 -> h3 -> h4`, pestañas `Conexión y ajustes` / `Aprendizaje y memoria`, bloque `calibracion_telemetria` (Brier confianza/suficiencia, ECE, confianza media vs acierto observado y sobreconfianza neta) en `<details class="ia-tech-details">` |
| `src/lib/components/Modals.svelte` | Diálogos `<dialog>` unificados | Captura `previousActiveElement` al abrir `modalActivo` y restaura el foco al desmontar/cerrar; modal `F1` documenta `Ctrl+K`; integra `<UpdateModal>` para `modalActivo === "actualizacion"` |
| `src/lib/components/UpdateModal.svelte` | Aviso de nueva versión disponible | Muestra versión actual vs disponible (`tabular-nums`), resumen de notas, comando `sudo dnf upgrade --refresh` y tienda GNOME Software / KDE Discover solo si `/etc/yum.repos.d/lokus.repo` está configurado (`repo_fedora_configurado`), descarga verificada por SHA-256 + instalador nativo Android (`window.LokusAndroid.installUpdateApk`), y apertura nativa del navegador (`cmd_abrir_url_actualizacion` o `LokusAndroid.openExternalAuthUrl`) manteniendo siempre accesible GitHub Releases |
| `src/lib/components/Sidebar.svelte` | Árbol de carpetas/planillas | Pointer Events D&D (`5px` umbral), menú contextual unificado y menú táctil `⋮` (`34px × 34px` en `pointer: coarse`) |
| `src/lib/components/{CustomSelect,AutocompleteInput,DatePickerInput,TimePickerInput,MasivoEditModal}.svelte` | Controles reutilizables y edición masiva | Teclado accesible, `tabular-nums`, captura `12h` reutilizable en `TimePickerInput` (AM/PM + `HORAS_RAPIDAS` con `showPresets={false}` en modal + helpers en `constants.js`), edición inline de catálogos, paridad compacta en `MasivoEditModal` (`Texto organizado por IA` + `<details class="masivo-raw-details">` cuando aplica, `Fecha` con `DatePickerInput` + `Hoy`, `Hora` `12h` sin comodines, fila lado a lado `¿Se realizó?` SI/NO + `Motivo`) preservando listas `CustomSelect` compactas (`max-height: 132px`, 3–4 opciones visibles + `asegurarPopoverVisibleEnModal` en `.modal-body`) |

---

## 3. Flujo Móvil Android (`scripts/configure-android.mjs` + CSS `--ime-inset`)
- **Preventivo contra doble padding IME:** `AndroidManifest.xml` usa `windowSoftInputMode="adjustResize"` y `MainActivity.kt` aplica `WindowInsetsCompat.Type.ime()` con `WindowInsetsCompat.CONSUMED`. En el frontend, `src/App.svelte` calcula `--ime-inset` como `Math.max(0, Math.round(window.innerHeight - vv.height - vv.offsetTop))` (si `adjustResize` ya redujo `window.innerHeight`, `--ime-inset` permanece en `0px` sin duplicar espacio).
- **Ciclo de vida y WebView endurecido (`scripts/configure-android.mjs`):**
  - `MainActivity.kt` protege `__lokusOnAppBackground` con bandera `isInBackground` (reiniciada en `onResume`) para evitar doble disparo en `onPause` + `onStop`.
  - `onWebViewCreate` fija `allowFileAccess = false`, `allowContentAccess = false`, `mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW` y `setGeolocationEnabled(false)`.
  - `AndroidManifest.xml` incluye `<uses-permission android:name="android.permission.REQUEST_INSTALL_PACKAGES" />`, `res/xml/file_paths.xml` expone `<cache-path name="lokus_updates" path="updates/" />` y `LokusAndroidBridge.installUpdateApk` valida el archivo dentro de `cacheDir/updates/`, solicita permiso si falta (`ACTION_MANAGE_UNKNOWN_APP_SOURCES`) y abre el instalador nativo vía `FileProvider`.
  - Validación idempotente sin Android SDK local mediante `node scripts/configure-android.mjs --check`.

---

## 4. Validación UI / E2E
- **Auditoría estática:** `python3 .agents/skills/lokus-ui-craft/scripts/audit_ui.py --root src --format json` (`<= 18`).
- **E2E Playwright (`tests/ui.spec.mjs`):** `npm run test:ui` (Desktop + móvil `360x780` con mock IPC Tauri, cubriendo onboarding sin planillas, `<h1>` en las 4 vistas, `Ctrl+K`, confirmación de edición sucia al cancelar/cambiar archivo, retorno de foco en modales, modo demo offline y cero desbordamiento horizontal móvil).
- **Modo Demo Offline y Capturas (`src/lib/demo/`, `scripts/demo.mjs`, [`docs/MODO_DEMO.md`](../../MODO_DEMO.md)):** arranque aislado solo en desarrollo (`import.meta.env.DEV` + `?demo=1`) con 12 escenarios sintéticos sin red, cuenta ni planillas reales (`npm run demo`, `npm run demo:shot`, `npm run demo:check`), totalmente excluido de `dist/` en `npm run build`.
