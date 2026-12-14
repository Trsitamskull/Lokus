# DESIGN.md — Lokus Judicial Design System

> Documento canónico de diseño para **Lokus — Gestor de Audiencias Judiciales** (`v4.1`, Tauri v2 + Svelte 5 + Vite 6 + CSS nativo). Cualquier nuevo token, variante de botón, elevación o componente reutilizable en `src/` debe reflejarse aquí y verificarse con `.agents/skills/lokus-ui-craft/scripts/audit_ui.py`.

## 1. Product & Visual Direction

- **Application**: Lokus Judicial (aplicación de escritorio nativa con Tauri v2 para gestión de audiencias judiciales colombianas y automatización de planillas `.xlsx` de la Defensoría del Pueblo).
- **Visual Personality**: Mesa de trabajo jurídico-técnica sobria y de alta legibilidad. Superficies planas y tranquilas, jerarquía tipográfica clara, acentos institucionales contenidos y alta densidad de datos sin ruido visual ni ornamentación genérica.
- **Theme Support**: Dual completo (**Tema Claro: "Azul Niebla Sereno"** y **Tema Oscuro: "Slate Nocturno Sereno"**) controlado mediante `data-theme="light" | "dark"` en `<html>`, `<meta name="color-scheme">` en `index.html`, carga síncrona sin scripts inline mediante `public/theme-init.js` (compatible con CSP `script-src 'self'`) y variables CSS en `src/app.css` (`Ctrl+T` alterna el tema).

---

## 2. Color Tokens (CSS Custom Properties)

Todos los colores en componentes `.svelte` y reglas de `src/app.css` deben referenciar tokens semánticos (`var(--...)`) definidos en `:root[data-theme="light"]` y `:root[data-theme="dark"]` dentro de `src/app.css`:

| Role | CSS Variable | Light ("Azul Niebla Sereno") | Dark ("Slate Nocturno Sereno") | Usage |
| :--- | :--- | :--- | :--- | :--- |
| Sidebar Background | `--bg-sidebar` | `#e3ecf5` | `#10151e` | Barra lateral, `.active-doc-bar`, cabeceras secundarias |
| App / Workspace | `--bg-workspace` | `#eef4fa` | `#151b26` | Lienzo principal de trabajo y barra superior |
| Surface Elevated | `--bg-elevated` | `#f8fbfe` | `#1c2432` | Tarjetas de formulario, KPI, modales y popovers |
| Input Surface | `--bg-input` | `#fbfdff` | `#131923` | Campos de texto, selects, swatches y botones sutiles |
| Surface Subtle | `--bg-subtle` | `#dce7f3` | `#222c3d` | Cabeceras de tabla, badges neutros, contenedores auxiliares |
| Surface Hover | `--bg-hover` | `#cfe0f0` | `#293549` | Hover de filas, botones sutiles y opciones de menú |
| Hairline Border | `--border-hairline` | `#c9d9ea` | `#273244` | Divisores de paneles, guías de árbol, bordes de tarjetas |
| Strong Border | `--border-strong` | `#87a0bc` | `#3c4d66` | Controles, inputs, botones sutiles, popovers |
| Focus Border | `--border-focus` | `#235a8c` | `#7db3f5` | Anillos `:focus-visible` y bordes enfocados |
| Text Primary | `--text-primary` | `#162336` | `#eef2f7` | Títulos, datos de celdas, texto principal |
| Text Secondary | `--text-secondary` | `#435975` | `#aab7ca` | Etiquetas, metadatos, botones secundarios |
| Text Muted | `--text-muted` | `#526986` | `#7d8da4` | Placeholders, textos de ayuda, conteos |
| Accent Primary | `--accent-primary` | `#235a8c` | `#7db3f5` | CTA principal (`.btn-solid`), pestaña activa, foco |
| Accent Hover | `--accent-primary-hover` | `#1a4770` | `#97c4fa` | Hover sobre botón sólido |
| Accent Foreground | `--accent-primary-fg` | `#f8fbfe` | `#0c1726` | Texto/ícono sobre `--accent-primary` |
| Accent Soft | `--accent-soft` | `#dcebfa` | `rgba(125, 179, 245, 0.14)` | Fila activa en sidebar, selección activa |
| AI Surface & Text | `--ia-bg`, `--ia-border`, `--ia-accent`, `--ia-badge-bg`, `--ia-text` | `#e7f0fb` / `#acc8e8` / `#235a8c` / `#d7e7fa` / `#1b4770` | `#172334` / `#2d4466` / `#73aee8` / `#203149` / `#c2ddfa` | Panel de autocompletado con IA y badge de aprendizaje |
| Warning / Pending IA | `--accent-warm`, `--accent-warm-soft`, `--accent-warm-border` | `#b9380b` / `#fff1e6` / `#e69b63` | `#eab364` / `rgba(234, 179, 100, 0.14)` / `rgba(234, 179, 100, 0.45)` | Alertas, advertencias, IA sin configurar |
| Status Success (`SI`) | `--status-si`, `--status-si-bg`, `--status-si-border` | `#166534` / `#dcfce7` / `#22c55e` | `#5eead4` / `rgba(94, 234, 212, 0.12)` / `rgba(94, 234, 212, 0.45)` | Audiencias realizadas, validaciones exitosas |
| Status Danger (`NO`) | `--status-no`, `--status-no-bg`, `--status-no-border` | `#9f1239` / `#ffe4e6` / `#e11d48` | `#fca5a5` / `rgba(252, 165, 165, 0.13)` / `rgba(252, 165, 165, 0.45)` | Audiencias no realizadas, errores, acciones destructivas |
| Excel Icon | `--excel-icon` | `#15803d` | `#4ade80` | Iconos `FileSpreadsheet` en sidebar, `.active-doc-bar` y exportación |
| Folder Palette (8) | `--folder-azul`, `--folder-verde`, `--folder-ambar`, `--folder-coral`, `--folder-rosa`, `--folder-violeta`, `--folder-turquesa` | `#2563eb` / `#15803d` / `#b45309` / `#c2410c` / `#be185d` / `#6d28d9` / `#0f766e` | `#60a5fa` / `#4ade80` / `#fbbf24` / `#fb923c` / `#f472b6` / `#a78bfa` / `#2dd4bf` | Iconos de carpetas personalizables (`COLORES_CARPETA` en `constants.js`) |
| Modal / Drawer Scrim | `--backdrop-scrim` | `rgba(15, 23, 42, 0.44)` | `rgba(6, 10, 18, 0.62)` | Fondo atenuado detrás de `dialog::backdrop` y `.sidebar-backdrop` |

---

## 3. Typography Scale

- **UI Font Stack**: `-apple-system, BlinkMacSystemFont, "Inter", "Segoe UI", Roboto, sans-serif` (definido en `body` dentro de `src/app.css`).
- **Numeric Rule**: Aplicar `font-variant-numeric: tabular-nums` en fechas, horas, conteos de registros (`0/100`), KPIs, badges y fila 111.

| Element | Size | Weight | Line Height | Heading / Element Rule |
| :--- | :--- | :--- | :--- | :--- |
| View Title (`<h1>`) | `clamp(1.1rem, 1.3vw + 0.5rem, 1.35rem)` / `16px` | `700` | `1.25` | Único `<h1>` por vista principal (`.dossier-title` en `AudienciaForm`, `RegistrosTable` y `EstadisticasView`; `.masivo-title` en `ProcesosMasivosView`) |
| Brand / Modal Title | `14.5px` | `600`–`700` | `1.3` | `.brand-id`, `.modal-title` (`<h2>` en `<dialog>`, seguido de `<h3>` y `<h4>` sin saltar niveles) |
| KPI Value | `clamp(1.35rem, 1.5vw + 0.5rem, 1.85rem)` | `700` | `1.15` | `.stats-kpi-value` con `tabular-nums` |
| Body / Controls | `13.5px` (`12.5px`–`13px` en botones/tablas) | `400`–`600` | `1.45` | `body`, `.input`, `.btn`, `.records-table td` |
| Section Header / Label | `11px`–`12px` uppercase | `700` | `1.3` | `.sidebar-section-header`, `.stats-kpi-label`, `th` |
| Helper / Caption | `11.5px`–`12px` | `400`–`500` | `1.35` | `.shortcut-hint`, `.active-doc-bar` |

---

## 4. Spacing, Radii & Elevation Policy

- **Border Radius Scale** (definida en `:root` de `src/app.css`):
  - `--radius-card`: `12px` (tarjetas principales `.dossier-form-card`, `.stats-kpi-card`, `.stats-panel`, popovers grandes)
  - `--radius-ctrl`: `8px` (botones `.btn`, inputs, `.sidebar-folder-row`, `.sidebar-file-row`, swatches)
  - `--radius-chip`: `6px` (`.mini-icon-btn`, `.folder-context-item`, `.causal-filter-chip`, `.active-doc-defensor-btn`)
  - `--radius-pill`: `999px` (`.tab-count`, `.share-badge`, `.tag-si`, `.tag-no`, `.quota-bar`)
- **Elevation vs. Border Rule**:
  - **Superficies planas / ancladas**: usar `border: 1px solid var(--border-hairline)` (o `--border-strong` en menús anclados) y `box-shadow: none` (ej. `.sidebar-file-row`, `.sidebar-folder-row`, `.active-doc-bar`, `.onboarding-banner`, `.extract-panel`, `.ia-clarify-panel`, `.ia-diag-details`, `.ia-diag-rule-item`, `.masivo-batch-send-menu`).
  - **Superficies elevadas / flotantes**: usan `--shadow-card` (tarjetas de contenido) o `--shadow-popover` (modales `<dialog>`, popovers de calendario/select, `.folder-context-menu`, `.tree-drag-ghost`, `.toast`).

---

## 5. Component & Control Matrix

### Buttons
- **Primitives**:
  - `.btn` (`padding: 7px 13px`, `font-size: 12.5px`, `font-weight: 600`, `border-radius: var(--radius-ctrl)`, `gap: 7px`).
  - Variantes: `.btn-solid` (primaria), `.btn-subtle` (secundaria con `--border-strong`), `.btn-ai-ready` / `.btn-ia-action` / `.btn-ai-warm`, `.btn-danger`.
  - `.mini-icon-btn`: botón cuadrado `26px × 26px` (`32px × 32px` en `.sidebar-toggle-btn`, `22px × 22px` en `.sidebar-collapse-btn`), `border-radius: var(--radius-chip)`.
  - **Ergonomía móvil**: bajo `@container workspace (width < 760px)` y `@container workspace (width < 520px)`, elevar objetivos táctiles clave (`.workspace-header .mini-icon-btn`, `.sidebar-toggle-btn`, `.share-learning-btn`, `.update-trigger-btn`, `.account-trigger-btn`, presets de hora y acciones de tabla en tarjeta) al rango `40–44px`; en `< 520px`, los controles de `.header-right` y `.sidebar-toggle-btn` usan `40px × 40px` (`gap: 5px`) para que los 5 botones superiores quepan sin desbordamiento en `360px`.
  - **Aviso discreto de actualización (`.update-trigger-btn` en `.header-right` + `UpdateModal.svelte`)**: botón plano de pill (`--ia-bg`, `--ia-border`, `--ia-text`, indicador `--status-si`, sin `box-shadow`), visible únicamente cuando `cmd_verificar_actualizacion` detecta nueva versión (`< 760px` oculta la etiqueta textual y queda `40px × 40px`). Al pulsar abre `UpdateModal.svelte` dentro de `<dialog>` con versiones `tabular-nums`, novedades y acción principal según plataforma (*Abrir actualizaciones del sistema* en Linux Fedora GNOME/KDE o enlace seguro a GitHub Releases).
  - **Acciones finales en formulario móvil y teclado virtual (IME)**: para `@container workspace (width < 520px)`, `.dossier-actions` queda `sticky` al borde inferior y `.dossier-actions-right` mantiene `Limpiar` y `Registrar audiencia` en dos columnas. Para evitar solapamiento con el teclado virtual en Android sin duplicar el `adjustResize` nativo, `src/App.svelte` escucha `window.visualViewport` (`resize`/`scroll`) para actualizar `--ime-inset` (`Math.max(0, Math.round(window.innerHeight - vv.height - vv.offsetTop))`), usa `overscroll-behavior-y: none` en `html, body` y `.desktop-frame`, reserva `max(env(safe-area-inset-bottom, 0px), var(--ime-inset, 0px))` en `.workspace-scroll`, `.dossier-actions`, `.modal-body` y `.toast`, y ejecuta `scrollIntoView({ block: "center" })` tras `140ms` al recibir `focusin` en `INPUT | TEXTAREA | SELECT`.
  - **Onboarding primer uso (`.onboarding-banner` en `AudienciaForm.svelte`)**: cuando `archivoActual === null && sinPlanillas` (usuario individual sin planillas aún), muestra una tarjeta plana (`--ia-bg`, `--ia-border`, borde izquierdo `--accent-primary`, `box-shadow: none`) con acciones directas de 1 clic **"Crear primera planilla"** y **"Importar respaldo (.lokus) / Drive"**.
  - **Búsqueda rápida (`Ctrl+K`), protección de edición y foco en modales**: `Ctrl+K` cambia a la vista `Registros` si es necesario, espera `tick()` y enfoca `#registros-busqueda-input` (documentado en el modal `F1`). En `modoEdicion`, `cancelarEdicion` y `seleccionarArchivo` comparan el payload actual contra el snapshot inicial y solicitan confirmación si hay cambios sin guardar (dejando `Limpiar` / `Ctrl+L` instantáneo). `Modals.svelte` captura `document.activeElement` al abrir `modalActivo` y restaura el foco al cerrar/desmontar el `<dialog>`.
  - `.active-doc-defensor-btn`: botón discreto en `.active-doc-bar` para editar/asignar el defensor de la planilla activa en 1 clic. En planillas antiguas sin defensor asignado aplica la clase `.is-empty` sobre superficie cálida discreta (`--accent-warm`, `--accent-warm-soft`, `--accent-warm-border`, `max-width: 280px`) mostrando *"Sin defensor (perfil general) · Asignar"*.
- **Icons**: Lucide SVG importado desde `@lucide/svelte` (`12px`–`16px`). Prohibido usar emojis Unicode como iconos de interfaz.

### Modal de Nueva Planilla, Defensores y Diagnóstico Técnico
- **Modal `Nuevo archivo de audiencias` (`modalActivo === "crear"` en `Modals.svelte`)**: sitúa primero **Defensor Público asignado** obligatorio (`allowEmptyOption={false}` en `<AutocompleteInput id="nuevo-archivo-defensor" />`, sin opción vacía y con feedback `role="alert"` en `--status-no`) para garantizar la separación de perfiles de autoaprendizaje desde la creación. Al elegir o escribir un defensor, autocompleta **Nombre de la planilla Excel** con el formato `[NOMBRE_DEFENSOR]_[MES_ACTUAL]_[AÑO_ACTUAL]` mediante `generarNombrePlanilla` (sin sobrescribir ediciones manuales y ofreciendo el enlace `.inline-action-link` `"Usar formato automático"`). Tanto en `crear` como en `editar_archivo` y `defensores`, `<AutocompleteInput>` admite edición inline (`.custom-select-edit-btn` con `Edit3`) y borrado directo (`.custom-select-delete-btn` con `Trash2`).
- **Modal `Editar planilla Excel` (`modalActivo === "editar_archivo"` en `Modals.svelte`)**: accesible desde el menú contextual del archivo en el sidebar (`"Editar o renombrar planilla"`) o mediante el botón discreto `.active-doc-edit-btn` (`Pencil`) en `.active-doc-bar`; permite renombrar la planilla, cambiar su Defensor Público asignado y reubicarla en otra carpeta conservando historial de respaldos e identidad estadística.
- **Alta desde `"Otra"` y plantilla rápida (`CustomSelect.svelte` + `AudienciaForm.svelte`)**: se unificó el alta de Juzgado y Tipo de audiencia exclusivamente en `"Otra (escribir nuevo o usar solo aquí)"` (situada inmediatamente tras `"Sin especificar (dejar vacío)"`, eliminando el pie duplicado `"Agregar nuevo..."` en `CustomSelect.svelte`). Cada opción del catálogo base o guardada por el usuario incluye el botón `.custom-select-template-btn` (`<Copy>`) para copiarla en `"Otra"`, enfocar el input (`.otra-inline-block` > `.otra-inline-row`) y preseleccionar el primer número editable (ej. cambiar `2` por `10`); debajo del campo queda clara en una línea la dualidad: usarlo solo para esa audiencia o pulsar `+` (`.btn-subtle.otra-add-btn`) para guardarlo en la lista permanente. Cuando el buscador no encuentra coincidencias, `.custom-select-empty-action` permite llevar el texto buscado directo a `"Otra"`.
- **Modal de Inteligencia Artificial y Aprendizaje (`ConfigIaModal.svelte`, `modalActivo === "config_ia"`, clase `dialog.modal-ai-config`)**: organizado en 2 pestañas accesibles (`.ia-modal-tabs`):
  1. `Conexión y ajustes`: agrupa en secciones planas (`.ia-config-section`) la franja de estado inline (`.ia-status-banner`), selector OpenAI/Gemini, modelos, clave API y las dos casillas en lenguaje claro (`Organizar memoria automáticamente` y `Usar resúmenes aprendidos al autocompletar`, usando `.delete-archive-check`).
  2. `Aprendizaje y memoria`: encabezado con acción local `Recargar datos`, 4 KPIs (`.ia-kpi-strip` con `tabular-nums`), tarjeta `Resumir y ordenar memoria` (`.ia-consolidate-card` diferenciando `Consolidar perfil del defensor` y `Consolidar reglas generales`), tabla `Precisión por campo` con 6 estados semánticos reales según volumen/precisión (`Sin datos` `.is-neutral`, `Aprendiendo` `.is-info`, `En revisión` `.is-err`, `Baja` `.is-err`, `Mejorable` `.is-warn`, `Confiable` `.is-ok`), barras de `Criterios aprendidos` (`.ia-prefs-list`), perfiles resumidos, reglas/abreviaciones en memoria y acordeón colapsable `<details class="ia-tech-details">` para contadores técnicos avanzados (`Eficiencia de caché`, `Calibración de confianza` con Brier/ECE desde `calibracion_telemetria`, `Presión global`, `Resp. a preguntas`, etc.). Adapta rejillas mediante `@container ai-modal (width < 540px)`.
- **Cuenta de Google y sincronización (`modalActivo === "cuenta"` + `.account-trigger-btn`)**: botón de acceso rápido en `.header-right` con icono de persona (`User`) y etiqueta `Entrar` cuando no hay sesión, o avatar circular (`.account-avatar` / `.account-avatar-initials`), primer nombre e indicador verde `--status-si` cuando está conectado (bajo `@container workspace (width < 520px)` muestra solo el icono/avatar `44px × 44px`). El modal `"cuenta"` presenta la tarjeta plana `.account-welcome-card` para entrar con Google (`Continuar con Google`) o el perfil conectado `.account-profile-card` con nombre completo, correo, interruptor `Sincronización automática`, `Sincronizar ahora` y `Cerrar sesión`; la configuración manual de Client ID solo aparece en builds sin Client ID embebido.

### Procesos Masivos: Envío Desplegable por Niveles y 5 Bandas de Confianza (`ProcesosMasivosView.svelte`)
- **Botón desplegable `Enviar` (`.masivo-batch-send-wrap` en `.masivo-subtabs-bar`)**:
  - Disparador `.masivo-batch-send-trigger` (`btn btn-solid`, `aria-haspopup="menu"`, `aria-expanded`) con icono `<CheckCheck size={14} />`, texto `"Enviar"`, contador `.masivo-batch-count` (`casosSeguros95.length`) y `<ChevronDown size={14} />`.
  - Menú anclado plano `.masivo-batch-send-menu` (`role="menu"`, `border: 1px solid var(--border-strong); box-shadow: none;` sobre `--bg-elevated`, sin combinar borde y sombra) con dos `role="menuitem"` (`.masivo-batch-menu-item`):
    1. **Solo 100% seguros** (`confianza_porcentaje === 100`, subtítulo *"Todo verificado sin dudas"*).
    2. **100% y ≥ 95% seguros** (`confianza_porcentaje >= 95`, subtítulo *"Incluye casos con riesgo mínimo"*).
  - Se cierra automáticamente al seleccionar, hacer clic fuera, pulsar `Escape`, cambiar `subTab` o al entrar en `procesando`; bajo `@container workspace (width < 660px)` cambia a `position: static; width: 100%; margin-top: 6px;` con botones `min-height: 40px` y opciones `min-height: 44px` para cero desbordamiento móvil.
  - Durante `enviandoBatch || Boolean(enviandoId)`, bloquea el disparador y los botones de acción de las tarjetas.
- **5 Bandas de Confianza (`.masivo-conf-pill`) y motivos de incertidumbre**:
  - `100` -> `.is-perfect` (`100% · Todo verificado`, `--status-si` sólido con texto `--accent-primary-fg`).
  - `95..99` -> `.is-high` (`{pct}% · Seguro (riesgo mínimo)`, `--status-si-bg` / `--status-si`).
  - `90..94` -> `.is-review` (`{pct}% · Seguro (revisar)`, `--ia-bg` / `--ia-text` / `--ia-border`).
  - `80..89` -> `.is-mid` (`{pct}% · Poco seguro (revisar)`, `--accent-warm-soft` / `--accent-warm`).
  - `< 80` -> `.is-low` (`{pct}% · Baja seguridad`, `--status-no-bg` / `--status-no`).
  - Cuando `razones_incertidumbre?.length > 0 && confianza_porcentaje < 100`, `.masivo-uncertainty-note` muestra un resumen discreto con `<Info size={12} />` (sin emojis).

### Cuadro Adaptativo de Aclaración IA (`.ia-clarify-panel` en `AudienciaForm.svelte`)
- Superficie plana dentro de `.extract-panel` sobre tokens cálidos (`--accent-warm-soft`, `--accent-warm-border`, `border-left: 3px solid var(--accent-warm)`, `box-shadow: none`), cabecera con icono Lucide `HelpCircle` (`@lucide/svelte`), pregunta contextual y botón `Omitir`.
- **Pills de cambio (`.ia-clarify-diff-strip` / `.ia-diag-pill`)**: muestran hasta 3 campos corregidos con etiquetas legibles (`Realizada`, `Motivo`, `Juzgado`, `Tipo`, `Observaciones`, `Radicado`, `Fecha`, `Hora`) en formato `IA → Usuario`.
- **Chips rápidos de 1 clic (`.ia-clarify-chips` / `.ia-clarify-chip`)**: reutilizan `.preset-btn` sin `box-shadow` para descartar a `0` tokens (`"Dato externo (no estaba en el texto)"`, `esDatoExterno: true`) o prellenar el campo (`"Criterio de este defensor"`, `"Sigla / abreviación habitual"`). El cuadro se limpia automáticamente al cambiar de planilla o al cambiar el defensor de la planilla activa.

### Barra Lateral Plegable y Menú Contextual Unificado
- `.desktop-frame.sidebar-collapsed`: colapsa la columna del sidebar a `0px` con transición suave de `grid-template-columns` (`0.18s`, respetando `prefers-reduced-motion`) y se alterna mediante `.sidebar-toggle-btn` (siempre visible) o `Ctrl+B`.
- Tanto carpetas (`[data-context-folder]`) como archivos `.xlsx` (`[data-context-file]`) usan `.folder-context-menu` (`popover="manual"`) con acciones de clic derecho y bloqueo del menú nativo en `.sidebar-files`.
- **Accesibilidad táctil en Android / pantallas estrechas**: cada fila de carpeta y planilla incluye un botón discreto `.sidebar-item-menu-btn` (`MoreVertical` de Lucide; visible al pasar el puntero/foco en escritorio y siempre visible en `pointer: coarse` / `.sidebar.mobile-open` con objetivo táctil `34px × 34px`) para abrir el menú de opciones en 1 toque. Bajo `@media (pointer: coarse)`, las filas del árbol usan `touch-action: pan-y` y desactivan el arrastre táctil inmediato para garantizar desplazamiento vertical fluido sin arrastres accidentales.

### Controles de Fecha y Hora (`DatePickerInput.svelte` y `AudienciaForm.svelte`)
- **Calendario (`.calendar-popover`)**: alterna vistas inline entre días (`.calendar-grid`), rejilla `4×3` de meses (`.calendar-months-matrix`) y rejilla `4×3` paginada de años `2018–2050` (`.calendar-years-matrix`) mediante `.calendar-cell-btn`, con navegación por rueda del ratón sobre mes, año y cuadrícula.
- **Hora 12h (`.time-inline-box` + `.time-presets`)**: captura en formato `12h` (`01..12`) + selector `.time-meridiem-group` (`AM`/`PM`) con navegación por bordes mediante `ArrowLeft`/`ArrowRight` y conversión automática a `24h` (`HH:MM`) al persistir en Excel. Debajo del control `HH:MM AM/PM` se muestra una fila ordenada de `6` accesos rápidos (`.time-presets`: `7:30 AM`, `8:00 AM`, `9:00 AM`, `10:00 AM`, `2:00 PM`, `3:00 PM`) en grilla de `6` columnas (`minmax(0, 1fr)`), reduciéndose a `2×3` cuando la columna es estrecha (`@container timecol (width < 360px)` o `@container workspace (width < 520px)`).

### Container Queries
- Contenedores declarados en `src/app.css`:
  - `.desktop-frame`: `container-type: inline-size; container-name: app;` (colapsa el sidebar a cajón deslizable debajo de `@container app (width < 960px)`).
  - `.workspace-pane`: `container-type: inline-size; container-name: workspace;` (adapta formulario, tabla y estadísticas al ancho útil del panel).

### Pointer Events Drag & Drop
- Implementado en `src/lib/components/Sidebar.svelte` con `onpointerdown`, `setPointerCapture` / `releasePointerCapture`, `window` `onpointermove` / `onpointerup` / `onpointercancel`, `document.elementFromPoint`, atributos `[data-drop-folder]` (tanto en `.sidebar-folder-row`, `.sidebar-files` raíz como en `.sidebar-folder-children` con `data-drop-only-inside="true"` para soltar sobre archivos dentro de carpetas expandidas), bloqueo de drag HTML nativo (`draggable="false"`, `user-select: none`, `touch-action: none`), `"dragDropEnabled": false` en `tauri.conf.json` y umbral de `5px`:
  - Elemento arrastrado: `.is-dragging-source` (`opacity: 0.45`, `body.is-dragging-tree` con `cursor: grabbing`) + fantasma `.tree-drag-ghost`.
  - Destino válido interior: `.is-drop-target` (`outline: 1.5px dashed var(--accent-primary)` sobre fondo suave `--accent-primary` al 16%) y `.sidebar-folder-children.is-drop-target-children` (`--accent-primary` al 10% sobre el subárbol abierto).
  - Reordenamiento de carpetas: indicadores superior/inferior `.is-drop-before::before` y `.is-drop-after::after` (`2px` `--accent-primary`).

---

## 6. Model Components (Imitate These)

1. `src/lib/components/RegistrosTable.svelte` — Usa Svelte 5 Runes (`$props`, `$derived.by`), clases semánticas en `src/app.css`, cero colores hardcodeados, `tabular-nums` en columnas numéricas/fechas y transformación responsiva por `@container`.
2. `src/lib/components/CustomSelect.svelte` — Selector accesible con teclado (`ArrowUp/Down`, `Enter`, `Escape`), Lucide icons y variables de tema compartidas.
3. `src/lib/components/Sidebar.svelte` — Patrón de referencia para árboles jerárquicos, `untrack` dentro de `$effect`, iconos `@lucide/svelte` y Drag & Drop con Pointer Events sin dependencias externas.

---

## 7. Explicit Exceptions

1. **Borde + Sombra en Superficies Oscuras**: En tema oscuro (`#10151e` / `#151b26` / `#1c2432`), el contraste entre paneles apilados requiere un borde sutil (`1px solid var(--border-hairline)` o `var(--border-strong)`) combinado con `--shadow-card` / `--shadow-popover` en `.dossier-form-card`, `.stats-kpi-card`, `.stats-panel`, `.calendar-popover`, `.custom-select-popover`, `.folder-context-menu`, `dialog:modal`, `.tree-drag-ghost` y `.toast` para mantener separación nítida de capas sin depender solo de sombras oscuras.
2. **Swatches del Selector de Carpetas**: `.swatch-dot` usa `forced-color-adjust: none` estrictamente en el punto de color (nunca en el texto ni el botón completo) para preservar el color identificador en modo de alto contraste, acompañado siempre de etiqueta de texto y `<Check>` como indicadores no cromáticos.
3. **Clases semánticas `*-grid`**: Nombres como `.motivos-grid`, `.calendar-grid`, `.stats-kpi-grid`, `.stats-split-grid`, `.folder-color-grid` y `.shortcut-grid` son clases CSS Grid propias definidas en `src/app.css` (no utilidades Tailwind).
