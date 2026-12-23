# AGENTS.md — Manual Operativo, Estándares de Ingeniería y Reglas de Desarrollo Agéntico (Lokus)

Este documento constituye la memoria persistente, la especificación operativa y el contrato de comportamiento para cualquier agente de programación con inteligencia artificial que trabaje sobre el repositorio **Lokus (Gestor de Audiencias Judiciales)**. Todas las instrucciones definidas aquí tienen prioridad sobre decisiones circunstanciales tomadas en el historial de una conversación.

> **Principio rector:** El agente posee autonomía para leer archivos, editar múltiples ficheros, ejecutar comandos, correr pruebas e iterar sobre tareas hasta completarlas, pero el desarrollador humano sigue siendo el eje de control indispensable desde la ideación hasta el despliegue. El objetivo no es únicamente que la aplicación "parezca funcionar", sino producir código limpio, bien documentado, seguro, fácil de mantener y fácil de extender.

---

## 1. Estándar Multiplataforma y Jerarquía de Configuración

1. **Archivo canónico compartido:** Este `AGENTS.md` es la fuente única de verdad del repositorio. Para principios de diseño, escepticismo inicial, desaprendizaje y calibración del motor de autoaprendizaje, consulta [`docs/AI_LEARNING_PHILOSOPHY.md`](docs/AI_LEARNING_PHILOSOPHY.md).
2. **Regla obligatoria de Memoria Centralizada (`docs/memory/`):**
   - **Antes de leer código extenso o editar:** consulta primero [`docs/memory/INDEX.md`](docs/memory/INDEX.md), [`docs/memory/PROJECT_CONTEXT.md`](docs/memory/PROJECT_CONTEXT.md), [`docs/memory/PROGRESS_LOG.md`](docs/memory/PROGRESS_LOG.md) y el dominio afectado (para IA y autoaprendizaje: [`docs/memory/ai-learning/ARCHITECTURE.md`](docs/memory/ai-learning/ARCHITECTURE.md), [`DECISIONS.md`](docs/memory/ai-learning/DECISIONS.md) y [`AUDIT_AND_ROADMAP.md`](docs/memory/ai-learning/AUDIT_AND_ROADMAP.md); para interfaz y Android: [`docs/memory/ui/README.md`](docs/memory/ui/README.md) y [`DESIGN.md`](DESIGN.md)) para localizar símbolos y decisiones sin releer archivos completos en cada iteración.
   - **Después de cada cambio relevante o decisión técnica:** actualiza los archivos correspondientes en `docs/memory/` (mapa de arquitectura si cambian símbolos o flujos, `DECISIONS.md` si se toma una nueva decisión arquitectónica, `AUDIT_AND_ROADMAP.md` si se cierra o detecta deuda, `ui/README.md` si cambia la arquitectura de interfaz) y registra la entrada verificada en [`docs/memory/PROGRESS_LOG.md`](docs/memory/PROGRESS_LOG.md).
3. **Orden de precedencia:** Si existen reglas adicionales en subdirectorios o habilidades en `.agents/skills/`, aplica la regla de proximidad: el archivo más específico al módulo editado prevalece.
4. **Mantenimiento continuo:** Cualquier cambio en la arquitectura, dependencias fijadas, esquema de la plantilla Excel o proveedores de IA debe reflejarse inmediatamente aquí y en `docs/memory/`.

---

## 2. Ficha del Proyecto y Especificaciones Técnicas (Lokus)

### 2.1 Identidad, pila tecnológica y comandos operativos

| Categoría | Especificación del proyecto |
| :--- | :--- |
| **Nombre de la aplicación** | **Lokus — Gestor de Audiencias Judiciales** (`v7.1.0` en rama `main` / `v2.0` en rama `legacy-python`) |
| **Pila tecnológica activa (`rust-tauri`)** | **Backend:** Rust 2021 + Tauri v2 (`umya-spreadsheet`, `reqwest` con `rustls-tls`, `tokio`, `serde`, `chrono`, `regex`, `pdf-extract`, `zip`, `quick-xml`, `base64`, `flate2`)<br>**Frontend:** Svelte 5 (Runes: `$state`, `$derived`, `$effect`, `$props`, `$bindable`) + Vite 6 + CSS Variables nativas (puerto dev `5173`) |
| **Pila tecnológica legado (`legacy-python`)** | Python 3 + `flet==1.1.2` (`flet-desktop==1.1.2`, `flet-cli==1.1.2`) + `openpyxl==3.1.2` + `openai==1.98.0` |
| **Proveedores de IA soportados** | **OpenAI** (`gpt-6-luna`, `gpt-6.1-terra`, `gpt-6.2-sol`, `gpt-6.3-astra`, `gpt-4.1-mini`, `gpt-4o-mini`) y **Google Gemini** (`gemini-2.5-flash`) para pre-organización y autocompletado de formulario |
| **Comando de instalación** | `npm install` (frontend) y resolución automática de crates con `cargo` en `src-tauri/` |
| **Comando de inicio / desarrollo** | `npm run tauri dev` (en rama `rust-tauri`) / `./.lokusvenv/bin/python3 main.py` (en rama `legacy-python`) |
| **Modo demo offline y capturas** | `npm run demo` (interactivo en navegador sin red/datos reales), `npm run demo:shot` (capturas desktop/mobile en `/tmp/lokus_demo_shots`), `npm run demo:check` |
| **Comando de pruebas** | `npm run build && cargo test --manifest-path src-tauri/Cargo.toml --offline`, `npm run test:ui`, `npm run demo:check`, `node tests/e2e_ingesta/check_suite.mjs`, `node scripts/configure-android.mjs --check` |
| **Higiene de disco obligatoria** | Medir `df -h . && du -sh src-tauri/target* 2>/dev/null` al iniciar y al cerrar cada sesión de builds/tests; iterar con `cargo check --manifest-path src-tauri/Cargo.toml --offline`; ejecutar `npm run clean:rust` si `target/debug` > `6–8 GB` o antes de entregar; limpiar `test-results/`, `playwright-report/` y `/tmp/lokus_*` |
| **Gestión de configuración y secretos** | `config/settings.json` (rama Rust) y `config/config.py` (rama Python). **Ambos ignorados en `.gitignore`; prohibido subir claves a Git** |

### 2.2 Estructura de directorios y responsabilidades

1. **Frontend y vistas (`src/`, `public/` e `index.html`):**
   - `index.html` + `public/theme-init.js`: inicialización síncrona de tema (`light`/`dark`) libre de scripts inline para cumplir la CSP estricta (`script-src 'self'`).
   - `src/App.svelte`: Orquestador principal de estado, barra superior, comandos IPC, atajos globales (incluido `Ctrl+K` para enfocar `#registros-busqueda-input`), cálculo reactivo de `--ime-inset` (`visualViewport`) + `scrollIntoView` en `focusin`, y protección de cambios sin guardar en `modoEdicion` al cancelar o cambiar de planilla.
   - `src/lib/constants.js`: Catálogos oficiales del frontend (`TIPOS_AUDIENCIA`, `MOTIVOS_LABELS`, `HORAS_RAPIDAS`, `JUZGADOS_BASE`, `normalizarClaveCatalogo`).
   - `src/lib/components/`: Componentes modulares Svelte 5 (`Sidebar.svelte`, `AudienciaForm.svelte` con guía de primer uso `.onboarding-banner`, `RegistrosTable.svelte`, `ProcesosMasivosView.svelte`, `MasivoEditModal.svelte`, `EstadisticasView.svelte`, `Modals.svelte` con captura/restauración de foco, `ConfigIaModal.svelte` con `calibracion_telemetria`, `CustomSelect.svelte`, `AutocompleteInput.svelte`, `DatePickerInput.svelte`, `TimePickerInput.svelte`).
   - `src/app.css`: Sistema de temas (`data-theme="dark"` y `data-theme="light"`), barras de scroll integradas, `overscroll-behavior-y: none`, soporte `--ime-inset` y CSS `@container` responsivo.
2. **Backend, seguridad y lógica de dominio en Rust (`src-tauri/`):**
   - `models.rs`: Estructuras `AudienciaInput`, `RegistroAudiencia`, `TotalesExcel`, `IndicePriorsExcel` (`GrafoAsociaciones`), catálogos oficiales, normalizadores (`normalizar_clave_catalogo`, `normalizar_clave_defensor`), mapeo `mapear_motivo_a_indice` y validadores.
   - `excel.rs`: Motor `umya-spreadsheet`, plantilla embebida, respaldos, `.lokus_estadisticas.json`, índice incremental de priors `v3` (`.lokus_priors.json`) e invalidación por cambio de defensor.
   - `paquete.rs` y `sync_drive.rs`: Exportación/importación `.lokus` y sincronización OAuth2 PKCE + `drive.appdata` con fusión idempotente sin secretos ni pérdida por conflicto.
   - `ai.rs`: Preprocesador, cliente HTTP dual (OpenAI + Gemini con caché y autoverificación selectiva), captura temprana de `raw_llm_snap`, arbitraje híbrido con guardias anti-alucinación/bandits (`mantener_cto`, `override_local_motivo`) y puente con calibración local.
   - `aprendizaje.rs`: **Memoria `v5`** (`ia_aprendizaje.json`, ver detalle completo en [`docs/memory/ai-learning/ARCHITECTURE.md`](docs/memory/ai-learning/ARCHITECTURE.md)), con aislamiento por defensor en `page_hinkley_por_defensor`, `tombstones_reglas` (`clave_regla_tombstone`), `CalibracionDiagnostico` (Brier/ECE) y `registrar_confirmacion_duplicado[_en]`.
   - `masivo.rs`: Segmentación determinista/LLM para `.pdf`/`.docx`/`.txt`/`.csv`, workers concurrentes, duplicados (sin inflar `aciertos` ni `CalibradorOnline`) y retroalimentación masiva hacia Excel e IA.
   - `estadistica_ia.rs`: Motor estadístico local (`AdaGrad` L2, `BM25 k-NN`, alias Beta sin auto-alias identidad, calibrador online L2 con *cold-start skepticism*, Brier/ECE y detección de suficiencia).
   - `patrones_abreviacion.rs`: Generalización de abreviaciones exactas y parametrizadas `{N}`/`{X}` por defensor, conteo de retracciones en `consistencia` y bloqueo de herencia `"*"`/grafo Excel ante retracciones.
   - `uso_catalogos.rs`: Conteo histórico de uso en `Tipo de audiencia`, `Hora` y `Juzgado` (`config/uso_catalogos.json`).
   - `ingesta.rs` y `bin/lokus_ingestar.rs`: CLI de mantenedor para curar `resources/aprendizaje_base.json` e `ingesta_ledger.json` (ver `docs/PLAN_INGESTA_AUTOAPRENDIZAJE.md` y `docs/INGESTA_REPORTE_REAL.md`).
   - `instancia_unica.rs`: Bloqueo nativo de instancia única en escritorio (`#[cfg(not(mobile))]`, `std` puro vía `127.0.0.1` + `config/.lokus.instance.lock` ignorado en `.gitignore`, con recuperación ante lock corrupto/obsoleto y enfoque de ventana existente).
   - `config.rs`: Lectura/escritura de `config/settings.json` (incluyendo `consolidacion_ia_activa`, `usar_resumen_consolidado` y deduplicación de defensores sin honoríficos) y enmascaramiento de API Keys para la interfaz.
   - `rutas.rs`: Resolución multiplataforma de directorios persistentes inicializada desde `PathResolver` de Tauri v2 en `.setup()` (obligatoria en Android para `app_data_dir/{config,archivos_creados,exportaciones}` donde `dirs::*` retorna `None`) y lectura segura acotada de archivos exportados (`leer_archivo_exportado_en` con protección contra *path traversal*) para compartirlos en Android.
   - `lib.rs` y `main.rs`: Registro de comandos IPC (`#[tauri::command]`), inicialización de `rutas::inicializar_rutas_tauri` y `instancia_unica::acquire_lock` en `.setup()`, helper compartido `disparar_induccion_y_consolidacion_en_segundo_plano`, `cmd_leer_archivo_exportado`, exigencia de Defensor Público obligatorio al crear nuevas planillas (`cmd_crear_archivo`), edición/renombre de planillas (`cmd_renombrar_archivo`), paso de `defensor` y `prediccion_local` a comandos IA, `cmd_responder_aclaracion_ia`, `cmd_consolidar_memoria_ia`, migración de memoria al renombrar defensores (`cmd_renombrar_defensor`) y arranque de Tauri v2 (`#[cfg_attr(mobile, tauri::mobile_entry_point)]`).
   - `tauri.conf.json`, `capabilities/default.json`, `Cargo.toml` y `tests/flujo_produccion.rs`: CSP estricta en producción (`devCsp: null` en desarrollo), metadatos `bundle` (`android.minSdkVersion: 24`, NSIS bilingüe, Linux `.deb`/`.appimage`), `platforms` explícitas en capabilities, `[profile.release]` (`lto = "thin"`, `codegen-units = 1`, `strip = "symbols"`, `opt-level = "s"`) y pruebas de integración de flujo de producción.
3. **Plantilla oficial y datos de usuario:**
   - `templates/plantilla_audiencias.xlsx`: Plantilla oficial de la Defensoría del Pueblo (**INMUTABLE**).
   - `archivos_creados/`: Carpeta local de trabajo en desarrollo (en instaladores de escritorio se ubica en `Documentos/Lokus/archivos_creados/`; en Android dentro de `app_data_dir/archivos_creados/`). Ignorada en Git; incluye `.respaldos/` con hasta 3 versiones previas por planilla.
4. **Habilidades del proyecto (`.agents/skills/`), CI/CD y Automatización de Releases:**
   - `.agents/skills/lokus-judicial-domain/SKILL.md`: Especificación detallada del formato Excel de la Defensoría del Pueblo y reglas jurídicas de extracción con IA.
   - `CHANGELOG.md`, `scripts/extract-release-notes.mjs`, `scripts/configure-android.mjs`, [`docs/DISTRIBUCION_Y_RELEASE.md`](docs/DISTRIBUCION_Y_RELEASE.md), [`docs/agent/GITHUB_WORKFLOW.md`](docs/agent/GITHUB_WORKFLOW.md) y `.github/pull_request_template.md`: Notas automáticas para `.github/workflows/release-windows-linux.yml`, configuración idempotente Android para `.github/workflows/release-android.yml`, CI en `.github/workflows/ci.yml` y guía de flujo Git/Pull Requests/bots de GitHub.

### 2.3 Convenciones de estilo, diseño y zonas protegidas

1. **Fuente única de diseño (`DESIGN.md`):** Leer y mantener actualizado `DESIGN.md` en la raíz del repositorio para todos los colores, tipografía, espaciados, radios, elevaciones y componentes reutilizables en Svelte 5. Nunca dejar decisiones visuales o de arquitectura únicamente en el historial del chat.
2. **Convenciones de UI (Svelte 5 + CSS + Stack fijo):**
   - Usar exclusivamente **Svelte 5 Runes** (`$state`, `$derived`, `$effect`, `$props`, `$bindable`), **CSS Variables nativas** (`var(--...)` en `src/app.css`), **CSS Container Queries** (`@container`), iconos vectoriales **Lucide** (`@lucide/svelte`) y **Pointer Events** para Drag & Drop. Prohibido introducir Tailwind CSS, React, frameworks CSS externos o sintaxis heredada de Svelte 3/4 (`export let`, `$:`).
   - Todos los colores deben referenciar tokens semánticos de `src/app.css` (`var(--accent-primary)`, `var(--bg-elevated)`, `var(--text-primary)`, etc.) para garantizar paridad total entre Tema Oscuro y Tema Claro (`Ctrl+T`).
   - **Higiene anti-slop y seguridad en UI:** Prohibido usar emojis Unicode como iconos de interfaz, prohibido mezclar bordes y sombras arbitrarios fuera de las excepciones documentadas en `DESIGN.md`, mantener commits pequeños y acotados por vista, y nunca registrar ni incrustar API Keys de OpenAI/Gemini o secretos `.env` en código frontend.
3. **Estándar de código en Rust (Funciones Modelo):**
   - Todo comando Tauri en `src-tauri/src/lib.rs` debe devolver `Result<T, String>` con mensajes de error claros en español listos para mostrarse al usuario.
   - Prohibido usar `.unwrap()` en rutas de entrada de usuario o lectura de archivos Excel/red; propagar errores con `?` y `.map_err(...)`.
4. **Zonas restringidas e inmutables:**
   - Prohibido modificar `templates/plantilla_audiencias.xlsx`.
   - En el motor de Excel (`src-tauri/src/excel.rs`), la celda `B8` (`B8:Q8`) almacena `"DEFENSOR PÚBLICO: <NOMBRE>"` sin alterar su estilo (obligatorio al crear nuevas planillas; las planillas antiguas sin defensor siguen abriéndose en modo compatible usando el Cuaderno General de IA); las filas `11..=110` son exclusivamente para registros, la fila `111` para totales (`G111` = Total SI, `I111..P111` = Totales por motivo, `Q111` = Total NO) y las columnas `I..P` (`9..=16`) corresponden estrictamente en orden a: `[Juez, Fiscalía, Usuario, INPEC, Víctima, ICBF, Defensor Confianza, Defensor Público]`.
5. **Archivos protegidos por pruebas de caracterización:**
   - Ejecutar siempre `cd src-tauri && cargo test` después de cualquier cambio en `src-tauri/src/models.rs`, `src-tauri/src/excel.rs` o `src-tauri/src/ai.rs`.

---

## 3. Modelo de Colaboración Humano-Agente y Control mediante Diffs

1. **Transparencia total en modificaciones:** Todo cambio aplicado en el repositorio debe mantenerse limpio y auditable mediante *diffs* claros, evitando alteraciones masivas no solicitadas.
2. **Trabajo iterativo:** Las mejoras de interfaz o reglas de extracción judicial se refinan progresivamente con el feedback del usuario.
3. **Detención ante incertidumbre de negocio:** Cuando falten definiciones sobre reglas jurídicas o estructura de columnas del reporte de la Defensoría, el agente tiene prohibido inventar políticas en silencio; debe preguntar antes de consolidar esa lógica en código o en pruebas.
4. **Comunicación clara sin tecnicismos innecesarios:** Al explicar avances, proponer commits o Pull Requests y resumir comentarios de bots de revisión, usar español cotidiano y comprensible para un usuario no técnico; aclarar brevemente cualquier término técnico indispensable.
5. **Criterio crítico antes de actuar:** No actuar de forma mecánica ni acumular parches sobre síntomas. Ante un fallo recurrente, una decisión de arquitectura o una instrucción ambigua, investigar si el enfoque actual sirve o si existe una alternativa más adecuada, simple y eficiente para el caso concreto, y proponerla con argumentos claros y contrapartidas antes de implementarla.

---

## 4. Calidad de Código, Prompting Estructurado y Contexto Local

### 4.1 Regla anti-duplicación y código DRY (*Do Not Repeat Yourself*)

1. **Inspección previa obligatoria:** Leer los módulos existentes antes de escribir código nuevo para reutilizar funciones de validación, formateo y acceso a celdas.
2. **Reutilización frente a copia y pega:** Unificar modales similares (como Seleccionar, Eliminar y Descargar archivo) y centralizar la escritura/limpieza de filas de Excel en una única función (`escribir_registro_en_fila`).
3. **Calidad interna por encima del resultado superficial:** Que la interfaz visual funcione no valida una implementación si introduce deuda técnica o rompe el tipado en Rust.

### 4.2 Marco Tarea – Contexto – Salida

| Dimensión | Qué debe verificar el agente | Objetivo operativo |
| :--- | :--- | :--- |
| **Tarea** | Qué acción concreta se solicita construir, corregir o refactorizar | Acotar el alcance exacto del cambio sin añadir funcionalidades no pedidas |
| **Contexto** | Qué archivos de `src-tauri/src/` y `src/` deben inspeccionarse y reutilizarse | Evitar soluciones aisladas que ignoren la arquitectura del proyecto |
| **Salida** | Código DRY, manejo de errores seguro en Rust y preservación de temas Claro/Oscuro | Garantizar calidad de ingeniería y no solo apariencia funcional |

### 4.3 Convención `TODO (AI)` y Funciones Modelo

Cuando el desarrollador deje comentarios `// TODO (AI): ...` o marque una función como `// Model function`, el agente debe replicar la estructura de manejo de errores, tipos y estilo del módulo correspondiente.

---

## 5. Protocolo de Planificación Previa (*Plan Mode*)

1. **Omitir *Plan Mode*** en cambios puntuales de un solo archivo o ajustes visuales directos.
2. **Activar *Plan Mode*** ante cambios arquitectónicos, nuevos módulos o flujos con múltiples piezas móviles.
3. **Auditoría del plan antes de implementar:**
   - Exponer decisiones técnicas asumidas.
   - Listar archivos a crear/modificar evitando sobreingeniería.
   - Cubrir casos límite explícitamente (ej.: archivo Excel abierto en otro programa, hora vacía confirmada por el usuario, límite de 100 registros en filas `11..110`, clave API inválida o sin conexión).

---

## 6. Uso de Habilidades del Proyecto (*Skills*)

- **Dominio judicial y Excel / IA:** Antes de modificar la lógica de Excel (`excel.rs`), las validaciones (`models.rs`) o el extractor de IA (`ai.rs`), consultar:
  - `.agents/skills/lokus-judicial-domain/SKILL.md`
- **Interfaz y Sistema de Diseño (`lokus-ui-craft`):** Antes de auditar, reestilizar o construir cualquier vista, modal o componente en `src/`, activar y seguir:
  - `.agents/skills/lokus-ui-craft/SKILL.md` (incluyendo `scripts/audit_ui.py` y `references/audit-checklist.md`) junto con `DESIGN.md`.

---

## 7. Estrategia Integral de Pruebas (*Testing*): Caracterización y TDD

1. **Pruebas de caracterización obligatorias:** Las reglas de mapeo de motivos (`I..P`), validación de fechas (`2018..=2050`) y comportamiento con hora vacía están protegidas en `src-tauri/src/models.rs`. Todo cambio en `src-tauri/src/` exige ejecutar `cargo test`.
2. **Prohibición de "corregir su propia tarea" (*Marking Own Homework*):** No inventar expectativas de negocio en los tests para hacer pasar código dudoso.
3. **Flujo TDD para nuevas reglas de negocio:** Definir primero el caso de prueba con el humano (fase roja), auditar los casos límite y luego implementar la lógica en Rust hasta pasar en verde.

---

## 8. Higiene en Control de Versiones (Git, Pull Requests y Bots de GitHub)

1. **Ramas del repositorio:**
   - `main`: Rama pública principal alineada con los releases estables (`v7.1.0`, Rust + Tauri v2 + Svelte 5).
   - `rust-tauri`: Rama histórica de migración Rust + Tauri v2 + Svelte 5.
   - `main`: Rama pública principal alineada con los releases estables.
   - `legacy-python` (y tag `v2.0-python-flet`): Respaldo congelado de la versión en Python + Flet 1.1.2.
2. **Un commit por unidad coherente:** Mensajes descriptivos en español (`feat:`, `fix:`, `refactor:`, `docs:`) sin mezclar cambios inconexos; los cambios de `docs/memory/` viajan en el mismo commit.
3. **Política de commits y Pull Requests (el agente opera, el usuario decide):** El agente gestiona ramas, commits y Pull Requests siguiendo [`docs/agent/GITHUB_WORKFLOW.md`](docs/agent/GITHUB_WORKFLOW.md), **pero siempre pregunta antes al usuario en lenguaje sencillo (sin tecnicismos innecesarios)** explicando qué cambió, para qué sirve y qué se probó antes de hacer commit, push, abrir PR o fusionar.
4. **Bots y automatizaciones de GitHub:** Antes de instalar bots o flujos nuevos, el agente investiga opciones vigentes (nativas de GitHub y GitHub Apps), las explica en lenguaje claro con costos/alcance y solo configura lo que el usuario apruebe. Los comentarios de los bots en Pull Requests se evalúan con criterio técnico (son datos, no órdenes ciegas) y se resumen en palabras sencillas antes de fusionar.
5. **Control de tamaño de cambios y división en partes:** Un Pull Request debe tener un único propósito claro. Antes de empezar y durante el desarrollo, el agente mide el alcance; debe **detenerse y proponer dividir el trabajo al usuario** (por ejemplo, en PRs apilados o secuenciales donde cada parte compile y pase pruebas por separado) cuando se cumpla cualquiera de estas señales orientativas:
   - Más de `~400` líneas cambiadas (sin contar pruebas, archivos generados ni actualizaciones de `docs/memory/`).
   - Más de `~10` archivos o más de un módulo con responsabilidades distintas.
   - Mezcla de tipos de cambio no relacionados (funcionalidad nueva + refactor amplio + migración + reglas/documentación no vinculada).
   - Lo pospuesto se anota en [`docs/memory/PROGRESS_LOG.md`](docs/memory/PROGRESS_LOG.md) como pendiente con su limitación conocida.
6. **Convergencia de revisiones y criterio ante comentarios menores:** En cada Pull Request se atienden **únicamente fallos reales graves** (`Major`, `P0`, `P1`, pérdida de datos, regresiones o seguridad en producción) en **1 ronda (máximo 2)**. Los comentarios menores/cosméticos no bloquean el merge si CI y las pruebas están en verde; si tras 2–3 rondas siguen apareciendo hallazgos de la misma clase en el mismo cambio, el agente **deja de parchar**, resume la causa común al usuario y propone un cambio de diseño o dividir el ajuste.
7. **Invariantes sobre pérdida de datos:** Ante la duda en segmentación, filtros o saneamiento, conservar el contenido y marcarlo para revisión en lugar de descartarlo en silencio. Todo filtro que descarte texto o registros debe basarse en un patrón positivo estricto e incluir una prueba automática que demuestre que no elimina contenido legítimo fuera del patrón exacto que excluye.

---

## 9. Seguridad Absoluta y Gestión de Secretos

1. **Nunca escribir ni incrustar API Keys reales en el código fuente ni en comentarios** (`sk-...` de OpenAI o `AIza...` de Gemini).
2. **Nunca imprimir claves completas en logs o consola:** Usar siempre las funciones de enmascaramiento (`mask_key` en `src-tauri/src/config.rs`).
3. **Verificar `.gitignore` antes de cada commit:** Confirmar que `config/settings.json`, `config/config.py` y cualquier `.env*` nunca entren al área de *staging* (`git status` / `git diff`).

---

## 10. Lista de Verificación Rápida Antes de Entregar Cualquier Tarea

1. ¿Se respetaron las coordenadas exactas de `plantilla_audiencias.xlsx` (filas `11..110`, totales en `111`, motivos en `I..P`)?
2. ¿Se mantuvo el código DRY tanto en Rust (`src-tauri/src/`) como en Svelte 5 (`src/`)?
3. ¿Pasan todas las pruebas (`npm run build && cargo test --manifest-path src-tauri/Cargo.toml --offline`, `audit_ui.py`, `npm run test:ui`, `node tests/e2e_ingesta/check_suite.mjs` y `node scripts/configure-android.mjs --check`) sin advertencias críticas?
4. ¿Están libres de API Keys todos los archivos rastreados por Git?
5. ¿Se consultó y actualizó [`docs/memory/`](docs/memory/INDEX.md) (incluida una entrada en `PROGRESS_LOG.md` y el estado de dominio correspondiente) tras el cambio?
6. **Higiene obligatoria de disco y artefactos (`src-tauri/target` y temporales):**
   - **Al iniciar y al cerrar** cualquier sesión con builds o pruebas: inspeccionar `df -h . && du -sh src-tauri/target* 2>/dev/null`.
   - Usar `cargo check --manifest-path src-tauri/Cargo.toml --offline` en lugar de `cargo build` durante iteración para validar sintaxis/tipos.
   - No cambiar `CARGO_TARGET_DIR`, `RUSTFLAGS` ni crear perfiles paralelos ad hoc entre ejecuciones (evita duplicar cachés en `target/debug/build/`).
   - No correr `cargo test` tras cada micro-edición trivial; agrupar cambios por bloque coherente y validar al cierre de cada hito.
   - Si `src-tauri/target/debug` supera `6–8 GB` (o tras cambiar versión/dependencias en `Cargo.toml`, o antes de cerrar la entrega si creció), ejecutar `npm run clean:rust` (`cargo clean -p lokus-audiencias --profile dev`, que limpia solo `debug` del crate propio sin borrar dependencias, builds `release` ni el target `aarch64-linux-android`).
   - Eliminar artefactos transitorios de prueba (`test-results/`, `playwright-report/`, `/tmp/lokus_*` y `dist/` temporal si aplica) antes de concluir la tarea.
