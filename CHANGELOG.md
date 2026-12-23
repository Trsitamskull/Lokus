# Historial de Versiones (Lokus)

## [7.1.0] - 2026-12-22

### Procesos Masivos — Segmentación, filtros y edición
- **Lectura más limpia de textos telegráficos y listados reales (PR #47):**
  - Regla positiva estricta para encabezados de fecha, evitando partir audiencias cuando aparecen fechas dentro del relato o de una reprogramación.
  - Exclusión propagada de bloques `TURNO URI` cuando el documento indica que no se incluyen, filtro positivo de `BARRA ACADEMICA`, notas editoriales, filas vacías/administrativas y cruces `Rad. Matriz:`, y cierre automático de la exclusión al llegar una fecha nueva (`DD/MM/AAAA`) incluso sin clave de IA.
  - Deduplicación 1-a-1 mejorada que protege audiencias distintas del mismo proceso en fechas u horas diferentes.
  - Mejor manejo de radicados y jerga de defensores: no fusiona pares de celulares (`3xxxxxxxxx - 3xxxxxxxxx`), une radicados cortos partidos en dos líneas (`2019-\n00206`), reconoce `PTORIA`/`PTRORIA`/`PRETORIA`, `JUICICO` y `FLIA` (**Fiscalía**), y evita muletillas como *"radicado no indicado"* o *"a la hora no indicada"*.
- **Botones separados «Guardar cambios» y «Enviar» en el modal de edición (PR #48):**
  - Permite guardar correcciones y comentarios en una tarjeta pendiente **sin enviarla todavía al Excel**, conservando la predicción original para el aprendizaje de la IA.
  - **Re-evaluar pendientes** respeta ahora las tarjetas editadas manualmente (`editado_manualmente`), y el **envío masivo** conserva y entrega al aprendizaje el comentario guardado previamente en la tarjeta.

## [7.0.0] - 2026-12-14

### Actualizaciones automáticas multiplataforma (Linux Fedora y Android)
- **Repositorio RPM automático para Fedora (GNOME Software, KDE Discover y `dnf`):** Cada release publica metadatos RPM en GitHub Pages (`lokus.repo`, `repo-manifest.json` y soporte GPG), conservando versiones recientes sin retrocesos.
- **Aviso discreto de nuevas versiones en la app (`UpdateModal`):** Al iniciar verifica silenciosamente en GitHub Releases si existe una versión más reciente y muestra el botón de actualización en la barra superior sin bloquear el flujo de trabajo.
- **Descarga verificada e instalación nativa en Android:** El botón **«Descargar e instalar»** descarga el `.apk` en streaming, comprueba su huella `SHA-256` y abre directamente el instalador del sistema (`FileProvider`).

### Procesos Masivos e Inteligencia Artificial
- **Pre-organización automática en orden del documento (`#1..N`):** Estandariza los párrafos narrativos en orden consecutivo antes de extraer campos, conserva el extracto original en acordeón desplegable (`Texto organizado por IA` vs `Ver extracto original`), añade inferencia dinámica del año actual y soporte de la familia de modelos **OpenAI GPT-6**.
- **Bandeja unificada `Por revisar` y pestaña `Duplicados` lado a lado:** Muestra todos los casos pendientes sin saltos ni huecos, filtros rápidos **Duplicados** y **Falta información**, comparador paralelo entre casos parecidos con salto directo y opción de descartar cualquiera de los dos.
- **Botón «No es audiencia» y filtro estricto de encabezados/conclusiones:** Evita que portadas, tablas de resumen KPI y párrafos de conclusiones sin audiencias entren como casos o contaminen las métricas de *Falta información*, guardando únicamente huellas irreversibles (`SHA-256`, sin nombres ni PII) aisladas por defensor y protegiendo siempre audiencias reales sin CUI.

### Interfaz, Modo Demo offline y mantenimiento
- **Pulido de formulario y edición masiva:** Horario `12h` acotado (`1..12` / `00..59`), acceso directo a *Configuración de IA* en la barra superior, desplegables compactos y selector de fecha unificado.
- **Modo Demo offline y capturas visuales (`npm run demo`, `demo:shot`, `demo:check`):** Entorno completamente aislado para desarrollo y pruebas visuales en escritorio y móvil sin usar datos reales ni quedar incluido en producción.

## [6.1.0] - 2026-12-08

### Nuevas funciones
- **Niveles reales de confianza en Procesos Masivos (`100%`, `95–99%`, `90–94%`, `80–89%`, `<80%`) con dos ejes independientes:** *Falta información* se aprende por defensor sin penalizar campos opcionales vacíos que no venían en la nota, mientras el porcentaje mide exclusivamente qué tan fiable es lo que la IA sí escribió (11 compuertas estrictas para `100%` sin redondeos falsos ni duplicados).
- **Botón desplegable «Enviar» por nivel de seguridad y carga de `.md`:** Permite enviar en un clic **Solo 100% seguros** o **100% y ≥ 95% seguros** (excluyendo duplicados y respetando el tope de 100 filas), además de admitir archivos `.md` directamente en Procesos Masivos.

### Corrección de errores y sincronización en la nube
- **Sincronización con Google Drive sin archivos Excel duplicados:** Adopción automática de un único ID compartido entre PC y celular, comparación semántica por contenido real (sin falsos conflictos al reconectar o re-guardar), fusión inteligente fila a fila ante ediciones concurrentes en audiencias distintas, autolimpieza de duplicados previos en el manifiesto, propagación bidireccional de renombres/movimientos y registro de eliminaciones para que planillas y carpetas borradas no reaparezcan.
- **Endurecimiento de extracción tras pruebas de estrés reales:** Exclusión de códigos internos `<w:instrText>` en `.docx`, soporte mixto narrativa+tablas, división por separadores horizontales (`---`), reconocimiento de CUIs con espacios y equivalencia 21/23 dígitos, limpieza de prefijos WhatsApp y bloqueo de `100%` ante `motivo` inconsistente con `SI`.

### Mantenimiento
- Regla permanente de medición y limpieza de artefactos de compilación (`npm run clean:rust`) integrada en `AGENTS.md` y `docs/memory/`.

## [6.0.0] - 2026-12-06

### Primera versión oficial de producción (Escritorio Linux/Windows y Android ARM64)
- Lanzamiento oficial de **Lokus — Gestor de Audiencias Judiciales** con endurecimiento de seguridad, calibración verificable de IA, mejoras de productividad/UI y flujo CI/CD completo con sumas SHA-256 por plataforma.

### Mejoras en entrenamiento y autoaprendizaje de IA
- **Medición causal fiel y compuertas anti-alucinación:** Captura temprana de la respuesta cruda del modelo antes del arbitraje por priors/alias, candados estrictos al sugerir hábitos de tipo/juzgado, conexión causal de `mantener_cto` y normalización contextual de `SE FIJO`.
- **Aislamiento estricto por defensor:** Detector de deriva (`Page-Hinkley`), reglas base clonadas (`base-*`), retracción de abreviaciones y reglas retiradas (`tombstones`) aislados por ámbito para evitar contaminación entre defensores.
- **Confirmación de duplicados y sincronización limpia:** El botón **«Sí, duplicado»** en Masivos registra preferencias sin inflar aciertos ni distorsionar la calibración; además se integró inducción/consolidación en segundo plano para Masivos, fusión idempotente entre dispositivos y telemetría empírica **Brier Score / ECE**.

### Mejoras en interfaz y experiencia de uso
- **Productividad y accesibilidad:** Banner de bienvenida en primer uso sin planillas, atajo global `Ctrl+K` para buscar rápido en *Registros*, aviso de confirmación antes de descartar cambios sin guardar, restauración de foco al cerrar diálogos (`<dialog>`) y panel de calibración Brier/ECE en *Inteligencia Artificial y Aprendizaje*.
- **Experiencia móvil en Android:** Adaptación reactiva al teclado virtual (`--ime-inset`), centrado automático del campo enfocado y prevención de rebote vertical (`overscroll-behavior-y: none`).

### Seguridad, estabilidad y distribución multiplataforma
- **Instancia única en escritorio y endurecimiento de seguridad:** Candado nativo en escritorio para evitar abrir dos ventanas simultáneas y proteger archivos locales, política CSP estricta sin scripts inline (`public/theme-init.js`) y endurecimiento de `WebView` en Android.
- **Empaquetado, pruebas y checksums:** Perfil `release` optimizado, nuevo flujo de Integración Continua (`ci.yml`), compuerta bloqueante de pruebas antes de cada compilación oficial, generación de `SHA256SUMS-linux.txt`, `SHA256SUMS-windows.txt` y `SHA256SUMS-android.txt`, y guía en `docs/DISTRIBUCION_Y_RELEASE.md`.

## [5.5.0] - 2026-12-01

### Nuevas funciones
- **Procesos Masivos con lectura nativa de `.pdf`, `.docx`, `.txt` y `.csv`:** Carga simultánea de múltiples archivos y texto pegado, segmentación híbrida (actas judiciales completas, mensajes de WhatsApp y tablas Markdown), detección de posibles duplicados con botón exclusivo **«Sí, duplicado»**, botón directo **«Enviar así»** en *Falta información* para entrenar automáticamente qué combinaciones acepta cada defensor, y creación de nuevos *Juzgados* y *Tipos de audiencia* desde el modal de edición masiva.
- **Sincronización automática continua con Google Drive:** Respaldo automático en segundo plano cada 20 minutos mientras trabajas, al cerrar la app en escritorio y al pasar a segundo plano o salir con el botón Atrás en Android (sin intervención manual).
- **Catálogos oficiales ampliados:** Se incorporaron `3` nuevos tipos de audiencia (`30` en total) y `16` nuevos juzgados base (`131` en total).

### Mejoras y funciones modificadas
- **Interfaz de «Inteligencia Artificial y Aprendizaje» mucho más intuitiva:** Rediseño en español cotidiano con bloques claros (*Enséñale una instrucción a la IA*, *Reglas y ajustes activos* con botones legibles y *Resumir y ordenar memoria* junto a sus *Perfiles resumidos*), dejando las métricas de precisión y los controles técnicos/manuales en acordeones desplegables.
- **Barra superior de pestañas simétrica y responsiva:** Las pestañas superiores ahora reparten proporcionalmente todo el ancho disponible tanto al abrir como al cerrar el panel lateral, adaptándose con fluidez en escritorio y Android.
- **Motor de autoaprendizaje IA calibrado y reversible (`docs/AI_LEARNING_PHILOSOPHY.md`):** Calibración escéptica en arranque en frío sin inflación de muestras, aprendizaje específico y aislado por defensor en reglas base y abreviaciones, reversibilidad rápida en el Playbook ante correcciones, aprendizaje orgánico de cuándo un caso cuenta como *Falta información* y memoria técnica centralizada en `docs/memory/`.

## [5.4.1] - 2026-11-24

### Corrección de errores (Bugs)
- **Inicio de sesión con Google en Windows (`Error 400: Required parameter is missing: response_type`):** Se reemplazó la apertura del navegador vía `cmd /C start` (que truncaba la URL de OAuth en el primer `&`) por `powershell Start-Process` con respaldo `rundll32`, enviando íntegros todos los parámetros `response_type`, `redirect_uri`, `scope`, `code_challenge` y `state`.

## [5.4.0] - 2026-11-24

### Nuevas funciones
- **Cuenta de Google y sincronización automática en la nube (`drive.appdata`):** Nuevo botón de cuenta con icono de perfil en la barra superior (`Entrar → Continuar con Google`) y pestaña **Nube (Drive)** en *Portabilidad*. Respalda y sincroniza automáticamente entre computador (Windows/Linux) y celular (Android) tus planillas Excel, carpetas, estadísticas archivadas, listas, historial de uso de catálogos y memoria de aprendizaje de IA dentro de la carpeta privada oculta de tu propio Google Drive, sin subir jamás tus claves API de OpenAI/Gemini ni tokens OAuth.
- **Memoria IA v6 y eficiencia mejorada:** Se añadieron preset `gpt-6-luna`, **Playbook estructurado** (resumible y editable por entrada), **Hechos semánticos** acumulativos con opción de olvidar, recuperación híbrida mejorada (BM25 + trigramas + entidades), inducción desde la 1.ª corrección en campos críticos, separación de prompt estático cacheable (`system` vs `user`), autoverificación selectiva, contexto habitual por proceso (`ProcesoHabitual`) y métricas reales de caché y verificación.

### Corrección de errores (Bugs)
- **Eliminación total de `<pageSetup>` heredado de ONLYOFFICE en archivos `.xlsx`:** Al crear, guardar, restaurar, descargar, importar o sincronizar planillas Excel, ahora se reinicia por completo el bloque `PageSetup` para omitir la etiqueta `<pageSetup/>` en el XML generado, evitando congelamientos prolongados al abrir planillas en Microsoft Excel en Windows.

## [5.3.1] - 2026-11-24

### Corrección de errores (Bugs)
- **Apertura instantánea de Excel en Windows:** Se eliminó por completo la configuración heredada de impresora (`paperSize`, `dpi`, `fitTo*`) y vista de diseño de página (`PageLayout`/`PageBreakPreview`) en todas las hojas al crear, guardar, restaurar, descargar o importar planillas `.xlsx`, evitando que Microsoft Excel se congele varios minutos al abrir archivos antiguos o restaurados.
- **Nombres de procesados sin radicado en IA:** Cuando el texto recibido contiene uno o varios nombres de procesados pero no incluye número de radicado, la IA ahora conserva el nombre o nombres en el campo `radicado` en lugar de dejarlo vacío.
- **Compartir en Android sin copia duplicada:** Al exportar o compartir un Excel, respaldo `.lokus` o aprendizaje IA en Android, se abre directamente la hoja nativa de compartir (`FileProvider`) para elegir dónde guardarlo o enviarlo sin crear antes una copia duplicada automática en `Descargas/Lokus`.

### Nuevas funciones y sincronización
- **Sincronización bidireccional de aprendizaje de IA sin duplicados ("anti ping-pong"):** Nuevo tipo **Solo aprendizaje de IA (`.lokus.json`)** en *Portabilidad → Exportar* (y respaldo incluido en las copias completas `.lokus`) con identificadores únicos por dispositivo y fusión idempotente (`PC ↔ Celular`, `PC ↔ PC` o 3+ equipos) para intercambiar reglas, alias, correcciones y perfiles una y otra vez sin duplicar datos ni inflar métricas.
- **Compatibilidad directa con JSON exportados antes de esta versión:** *Portabilidad → Importar* también reconoce archivos `lokus_aprendizaje_ia_*.json` exportados desde versiones anteriores, absorbe todo su aprendizaje en el celular o PC y al volver al equipo de origen evita el doble conteo reutilizando el identificador histórico del equipo (`uso_catalogos.json`).

## [5.3.0] - 2026-11-24

### Nuevas funciones
- **Versión nativa para Android (ARM64 APK y AAB):** Soporte móvil completo con almacenamiento persistente privado en el dispositivo (`app_data_dir`), guardado directo de planillas `.xlsx`, respaldos `.lokus` y reportes de aprendizaje en `Descargas/Lokus/` mediante `MediaStore` con hoja de compartir (`FileProvider`), navegación paso a paso con el botón **Atrás** de Android, menú táctil `⋮` en carpetas/planillas y respaldo nativo de portapapeles (`ClipboardManager`).
- **Herramienta de ingesta y consolidación de autoaprendizaje (`lokus_ingestar`, formato `5`):** Nuevo motor y CLI para consolidar archivos JSON de múltiples usuarios y fechas con reemplazo monotónico por fuente, deduplicación cruzada de paquetes `.lokus`, filtro automático de cuarentena (typos, fugas `[PROCESADO]`, reglas retiradas o contradictorias) y ledger de control (`ingesta_ledger.json`).

### Mejoras con datos reales
- **Catálogos y accesos rápidos actualizados:** Se incorporaron `19` juzgados frecuentes (`Valledupar`, `Aguachica`, `Chiriguaná`, `El Paso`) y `9` tipos de audiencia nuevos; además, en los botones rápidos de hora se reemplazó `4:00 PM` por `7:30 AM`.
- **Extracción con IA más precisa:** Traducción de `EMP` a *elementos materiales probatorios*, atribución al `Juez` en constancias de no notificación al procesado, protección de *"abogado"* genérico frente a `Defensor Confianza`, conversión `MPAL` → `Municipal` conservando `CTO` y `PCTO`, tolerancia a ceros a la izquierda (`Juzgado 06` → `Juzgado 6`) y reconocimiento directo de los nuevos tipos de audiencia.
- **Anonimizador reforzado y base inicial preentrenada:** Protección de municipios y términos jurídicos frente a falsos positivos de `[PROCESADO]` y base inicial preentrenada con `12` reglas limpias (`3` fijas + `9` aprendidas), `16` correcciones de referencia y `20` alias validados.

### Corrección de errores y pulido móvil
- **Interfaz móvil limpia en 375px–390px:** Cabecera móvil en 2 bandas con marca `Lokus`, estado vacío centrado en *Registros*, enlace `Ver todos →` en una sola línea, filtros de ancho completo en *Estadísticas*, scroll táctil fluido en desplegables (`AutocompleteInput`) y árbol de planillas, ajuste seguro con teclado virtual IME y protección nula en `EstadisticasView`.

## [5.2.1] - 2026-11-23

### Corrección de errores (Bugs)
- **Acciones finales siempre visibles en móvil:** Se ajustó el bloque final del formulario para que los botones `Limpiar` y `Registrar audiencia` se mantengan visibles al fondo en pantallas pequeñas, sin quedar ocultos al terminar el scroll.
- **Acciones finales lado a lado en celular:** En anchos móviles estrechos, `Limpiar` y `Registrar audiencia` ahora se muestran juntos en dos columnas, mejorando velocidad de uso sin saturar la vista.
- **Alta de defensores más robusta:** Al guardar defensores ahora se normalizan espacios en el nombre, se bloquea el envío vacío con mensaje claro y se muestra un error comprensible cuando la app corre fuera del runtime nativo (Tauri no disponible).

## [5.2.0] - 2026-11-23

### Corrección de errores (Bugs)
- **Estado real en la tabla de precisión de IA:** Se corrigió la tabla de precisión por campo que antes mostraba siempre `Estable` en verde aunque un campo tuviera `0` evaluaciones o precisión baja. Ahora refleja el estado real (`Sin datos`, `Aprendiendo`, `En revisión`, `Baja`, `Mejorable` o `Confiable`) y muestra `—` cuando aún no hay evaluaciones.

### Nuevas funciones
- **Usar cualquier juzgado o tipo de audiencia como plantilla rápida:** Cada opción del desplegable de **Juzgado** y **Tipo de Audiencia** (tanto las incluidas en Lokus como las guardadas por el usuario) ahora tiene un botón de copiar para llevar su texto directo a **Otra** y preseleccionar automáticamente el número (por ejemplo, cambiar `2` por `10` sin volver a escribir todo el nombre).
- **Alta rápida desde búsquedas sin coincidencias:** Al buscar un juzgado o tipo de audiencia que aún no está en la lista, aparece un botón directo `Usar "<texto>" en Otra` para pasarlo al campo editable en un clic.

### Mejoras y funciones modificadas
- **Ventana de Inteligencia Artificial más clara y organizada en 2 pestañas:** Se rediseñó la configuración de IA separando **Conexión y ajustes** (proveedor, modelo, clave API y casillas explicadas en lenguaje cotidiano) de **Aprendizaje y memoria** (indicadores principales, explicación de los porcentajes, diferencia clara entre **Recargar datos** vs. **Consolidar perfil del defensor** / **Consolidar reglas generales**, y los datos técnicos avanzados guardados en un acordeón aparte).
- **Alta unificada en "Otra":** Se eliminó el botón duplicado *Agregar nuevo* al final del menú desplegable de Juzgados y Tipos de Audiencia; ahora **Otra** aparece al inicio de la lista con una guía breve que deja claro que puedes usarlo solo para esa audiencia o pulsar **`+`** para guardarlo en tu lista permanente.

## [5.1.0] - 2026-11-22

### Corrección de errores (Bugs)
- **Los archivos Excel descargados ya abren al instante en Windows:** Se eliminó la configuración interna de impresora externa y rutas antiguas de otro equipo que venían guardadas en la plantilla anterior y hacían que Microsoft Excel se quedara congelado hasta 5 minutos al abrir un archivo por primera vez. Ahora las planillas nuevas se crean limpias y, si exportas a Descargas una planilla creada antes de esta actualización, Lokus la limpia automáticamente al copiarla.
- **Arrastrar y soltar (Drag & Drop) reparado en Windows:** Ya puedes arrastrar planillas y carpetas con el ratón directamente en el panel izquierdo en Windows igual que en Linux, soltar un archivo sobre cualquier registro dentro de una carpeta abierta para guardarlo ahí y arrastrar desde subcarpetas sin que la lista salte de posición.

### Nuevas funciones
- **Editar y renombrar planillas Excel dentro de la aplicación:** Al hacer clic derecho sobre cualquier archivo del panel lateral (o en el nuevo botón de lápiz junto al nombre de la planilla activa arriba) ahora aparece **Editar o renombrar planilla**, para cambiar el nombre del archivo, su Defensor Público asignado y su carpeta en un solo paso sin perder respaldos ni estadísticas.
- **Nombre automático para nuevas planillas (`Defensor_Mes_Año`):** En *Nuevo archivo de audiencias*, al elegir o escribir el Defensor Público el sistema sugiere automáticamente el nombre `[NOMBRE_DEFENSOR]_[MES_ACTUAL]_[AÑO_ACTUAL]`. Si prefieres escribir otro nombre manualmente, Lokus lo respeta y deja un enlace rápido **Usar formato automático** por si luego quieres volver al formato estándar.
- **Botón `+` directo para guardar nuevos juzgados y tipos de audiencia:** Cuando la IA o tú dejen Juzgado o Tipo de audiencia en **Otra**, ahora verás un botón **`+`** justo al lado del campo de texto para guardarlo en tu lista permanente y seleccionarlo automáticamente en un clic.

### Mejoras y funciones modificadas
- **Nueva plantilla oficial con mejor presentación visual:** Se actualizó la plantilla Excel oficial con columnas más amplias y el diseño visual preferido, manteniendo exactamente las mismas filas, totales y el logo institucional.
- **Menos escritura al crear un juzgado o tipo nuevo desde el selector:** Si ya hay un texto escrito en *Otra*, al abrir *Agregar nuevo juzgado* o *Agregar nuevo tipo de audiencia* dentro del menú desplegable ese campo aparece prellenado automáticamente.
- **Orden más cómodo al crear un archivo nuevo:** En la ventana *Nuevo archivo de audiencias*, el campo **Defensor Público asignado** ahora aparece primero para completar de inmediato el nombre de la planilla justo debajo.

## [5.0.0] - 2026-11-22

### Novedades principales
- **Generalización inteligente para cualquier tipo de abreviación (`patrones_abreviacion.rs`):** El sistema de autoaprendizaje ahora deduce patrones parametrizados a partir de las abreviaciones previas de cada defensor sin limitarse a un formato fijo:
  - **Patrones numéricos y ordinales (`{N}`) en cualquier posición:** prefijos (`J10`/`J9` → `J4`, `JPM10`/`J.P.M. 03` → `JPM4`, `EPMS 1`/`EPMS-2` → `EPMS 3`), infijos (`J1M`/`J2 M` → `J4M`), sufijos (`1 MPAL`/`2MPAL` → `4 MPAL`), ordinales en español (`P1`/`P2` → `P4` = *Juzgado Cuarto...*, `1ro`/`2do` → `4to`, `1º`/`2°` → `4º`) y transformaciones de estilo (`Juzgado N Circuito Penal` → `Juzgado N Cto Penal`).
  - **Patrones por municipio o tipo de audiencia (`{X}`):** si el defensor usa `JPM Bosconia` y `JPM Curumaní`, deduce `JPM Chimichagua` o `JPM La Jagua de Ibirico`; si usa `AUD ACUSACION` y `AUD IMPUTACION`, deduce `AUD NULIDAD` o `AUD DE PRORROGA` respetando las tildes oficiales del catálogo.
  - **Siglas fijas cortas (desde 2 letras, con o sin puntos):** aprende equivalencias directas como `JO` / `J.O.` → *Audiencia de juicio oral* o `CG` → *Control de garantías* tanto en juzgados como en tipos de audiencia.
- **Candados de seguridad jurídica y por defensor:** Aislamiento estricto por defensor con herencia desde el Cuaderno General (`*`) solo si no hay contradicciones; exigencia de alta consistencia (no adivina si un defensor mezcla despachos contradictorios bajo la misma sigla); prioridad absoluta a cualquier corrección específica sobre el patrón general; protección de calificadores explícitos (`CTO`, `del Circuito`, `de Garantías`, `Especializado`, `Promiscuo`) y barreras frente a fechas, horas (`4pm`, `15/08/2025`), códigos de fiscalía (`F10`) y radicados.
- **Diagnóstico técnico y exportación enriquecida:** Contador de `Patrones inferidos` en *Configurar IA → Diagnóstico técnico* e inclusión de `patrones_abreviacion` anonimizados en el JSON exportado.

## [4.3.0] - 2026-11-22

### Novedades principales
- **Exportación JSON hasta ~960× más rápida con miles de audiencias:** Rediseño completo del motor de anonimización en pasada lineal (`IndiceRadicados`, `TrieFrases`, `EscudosDefensores` y caché temporal `CacheCatalogoAnon` durante la exportación), reduciendo la exportación con 4.500 audiencias de ~18,3 s a ~19 ms (y ~32 ms con 9.000 audiencias), sin añadir dependencias externas.
- **Privacidad y escudos de defensores reforzados:** Protección mejorada para nombres reales de defensores con iniciales (`Dr. J. Pérez`, `Dra. M.A. Gómez`), honoríficos `Licenciado`/`Licenciada`, nombres compuestos (`Juan-Carlos`, `O'Connor`) y cláusulas con comas; mejor detección de radicados pegados a texto o espaciados sin alterar fechas, teléfonos ni prefijos DANE (`20001`), ni confundir años (`2025`) con nombres de procesados.
- **Validación de alto volumen y 4 nuevas baterías de pruebas:** Cobertura de bordes NFC/NFD, escudos, puntuación y 250 iteraciones de pruebas de propiedades/idempotencia (82/82 tests en Rust).

## [4.2.0] - 2026-11-22

### Novedades principales
- **Menú desplegable editable y borrable de defensores guardados:** Al abrir el selector de Defensor Público tanto en *Nuevo archivo de audiencias* como en *Defensor Público de la planilla*, ahora puedes editar en línea el nombre de cualquier defensor guardado (corrigiendo errores de escritura con migración automática de su aprendizaje) o eliminarlo directamente de tu lista sin salir del formulario.
- **Autoaprendizaje en dos niveles (Defensor + General):** La IA mantiene un cuaderno propio para cada Defensor Público sin mezclar estilos privados entre profesionales, hereda criterios transversales del Cuaderno General (`*`) y promueve automáticamente reglas confirmadas por `>= 2` defensores. Además aprende desde la 2.ª corrección consistente y muestra pista temprana en textos casi idénticos.
- **Identidad unificada de defensores:** Títulos como `Dr.`, `Dra.` o `Defensor Público` se unifican internamente para que variantes del mismo profesional compartan perfil e historial, y el renombrado desde el directorio traslada automáticamente reglas, alias, métricas y preferencias.
- **Defensor obligatorio al crear planillas:** Al crear nuevas planillas Excel ahora se exige asignar un Defensor Público; las planillas antiguas sin defensor siguen abriéndose con el perfil general y un aviso discreto para asignarlo en 1 clic.
- **Mapa de Conexiones local (`GrafoAsociaciones` v3):** Conecta localmente sin costo extra de tokens al defensor, sus siglas cortas de despacho (`J4`, `J10`), el prefijo municipal del radicado y el tipo de audiencia para desambiguar despachos en futuras extracciones.
- **Consolidador periódico con IA disparado estadísticamente:** En segundo plano y bajo tope de presupuesto (`<= 6%`), la IA fusiona reglas repetidas, detecta contradicciones, rescata patrones de correcciones sueltas, mantiene perfiles sintéticos cortos (`general` y por defensor) inyectables al extraer y genera sugerencias técnicas para futuras versiones (con interruptores y botones manuales en *Configurar IA → Diagnóstico técnico*).
- **Cuadro adaptativo "¿Por qué la corrección?":** Evalúa localmente (`0` tokens) cuándo preguntar según el valor de la corrección, muestra qué cambió (`IA → Usuario`), ofrece botones rápidos incluyendo `Dato externo (no estaba en el texto)` (sin contaminar reglas ni gastar tokens), se auto-oculta al cambiar de contexto y aparece con menor frecuencia a medida que el sistema aprende o si prefieres omitir.
- **Exportación JSON enriquecida y privada:** Al compartir datos se conservan los nombres reales de los defensores, sus métricas, el Mapa de Conexiones y las consolidaciones mientras procesados, radicados, cédulas y teléfonos permanecen estrictamente anonimizados.

## [4.1.1] - 2026-11-18
- Selector `AM`/`PM` alineado directamente junto a `HH:MM` en la captura de hora de audiencias.

## [4.1.0] - 2026-11-18
- Conteo histórico de uso para `Tipo de audiencia`, `Hora` y `Juzgado` (incluyendo elementos con `0` usos y opciones personalizadas), ampliado a `6` botones de acceso rápido de hora y exportación unificada en JSON.
- Portabilidad del historial de uso dentro de los paquetes completos `.lokus` y esquema JSON estricto nativo para OpenAI y Gemini con normalización sin tildes hacia el catálogo.

## [4.0.0] - 2026-11-18
- Sistema de autoaprendizaje estadístico bayesiano con gobernanza de reglas, detección de deriva, motor local en Rust puro, inducción agrupada por clústeres y panel de Diagnóstico Técnico.
