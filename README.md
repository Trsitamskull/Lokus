<div align="center">

<img src="src-tauri/icons/128x128@2x.png" alt="Logo de Lokus" width="84" />

# Lokus

**Gestor de audiencias judiciales para la Defensoría del Pueblo (Colombia), nativo y multiplataforma.**

[![Última versión](https://img.shields.io/github/v/release/Trsitamskull/Lokus?label=Versi%C3%B3n&color=3b82f6)](https://github.com/Trsitamskull/Lokus/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/Trsitamskull/Lokus/ci.yml?branch=main&label=CI)](https://github.com/Trsitamskull/Lokus/actions/workflows/ci.yml)
[![CodeQL](https://img.shields.io/github/actions/workflow/status/Trsitamskull/Lokus/codeql.yml?branch=main&label=CodeQL)](https://github.com/Trsitamskull/Lokus/actions/workflows/codeql.yml)
[![Plataformas](https://img.shields.io/badge/Plataformas-Linux%20%7C%20Windows%20%7C%20Android%20ARM64-0f172a)](https://github.com/Trsitamskull/Lokus/releases)
[![Stack](https://img.shields.io/badge/Stack-Rust%20%C2%B7%20Tauri%20v2%20%C2%B7%20Svelte%205-ea580c)](src-tauri/Cargo.toml)

[Instalación y actualizaciones](#instalación-y-actualizaciones-automáticas) ·
[Características](#características-principales) ·
[Privacidad](#privacidad-y-seguridad) ·
[Atajos](#atajos-de-teclado) ·
[Desarrollo y comandos](#desarrollo-modo-demo-y-pruebas) ·
[Documentación](#documentación-del-proyecto)

</div>

---

## ¿Por qué Lokus?

- **Fidelidad exacta a la plantilla oficial:** lee y escribe directamente sobre la plantilla oficial de la Defensoría del Pueblo incrustada en el binario (`umya-spreadsheet`), respetando coordinador de filas (`11..=110`), totales (`111`), causales (`I..P`) y defensor público (`B8`).
- **Extracción asistida por IA que aprende de ti:** convierte actas, tablas o mensajes informales en registros listos para guardar, aprende por defensor cuándo falta información y calibra la confianza en 5 niveles reales (`100%`, `95–99%`, `90–94%`, `80–89%`, `<80%`).
- **Tus datos nunca pasan por servidores propios:** funciona en local sobre tus archivos `.xlsx`, guarda tus claves API únicamente en tu equipo y sincroniza de forma privada mediante tu propio Google Drive (`drive.appdata`).
- **Actualizaciones sin fricción:** repositorio RPM oficial para Fedora (**GNOME Software**, **KDE Discover** y `dnf`), aviso discreto dentro de la app y descarga verificada por `SHA-256` con instalador nativo en **Android**.

---

## Instalación y actualizaciones automáticas

Todas las compilaciones oficiales y sumas de verificación se publican en [GitHub Releases](https://github.com/Trsitamskull/Lokus/releases).

### Linux — Fedora (recomendado: repositorio automático)

Compatible con **GNOME Software**, **KDE Discover**, `dnf` (DNF4 y DNF5) y servido desde [trsitamskull.github.io/Lokus](https://trsitamskull.github.io/Lokus/). Solo necesitas añadir el repositorio **una vez**:

```bash
sudo curl -fsSL https://trsitamskull.github.io/Lokus/lokus.repo -o /etc/yum.repos.d/lokus.repo
sudo dnf install -y lokus
```

Una vez instalado así:
- **Actualizaciones automáticas con el sistema:** GNOME Software, KDE Discover y `sudo dnf upgrade --refresh` descargarán e instalarán cada nueva versión automáticamente.
- **Aviso dentro de Lokus:** al abrir la app, revisa silenciosamente si hay una nueva versión y muestra un botón discreto en la barra superior con los pasos y el acceso directo a la tienda de software del sistema.

### Linux — Debian, Ubuntu y portátil (`.deb` / `.AppImage` / `.rpm`)

Descarga el paquete correspondiente desde [GitHub Releases](https://github.com/Trsitamskull/Lokus/releases/latest):

```bash
# Debian / Ubuntu
sudo apt install ./Lokus_<version>_amd64.deb

# AppImage universal
chmod +x Lokus_<version>_amd64.AppImage
./Lokus_<version>_amd64.AppImage
```

> Si instalaste manualmente sin añadir `/etc/yum.repos.d/lokus.repo`, la app seguirá avisándote cuando salga una versión nueva con acceso directo a la descarga en GitHub.

### Android (ARM64 — actualizaciones automáticas integradas)

Requiere **Android 7.0+ (API 24+)** en arquitectura ARM64.

1. **Instalación inicial (una sola vez):** descarga `Lokus_<version>_android_arm64.apk` desde [GitHub Releases](https://github.com/Trsitamskull/Lokus/releases/latest) e instálalo en tu teléfono.
2. **Actualizaciones siguientes directo dentro de la app:**
   - Al abrir Lokus, consulta en segundo plano el último lanzamiento oficial en GitHub.
   - Si existe una versión más reciente, aparece un botón discreto de actualización arriba a la derecha.
   - Al pulsar **«Descargar e instalar»**, Lokus descarga el `.apk` en streaming directo a la caché segura de la app, verifica su huella **`SHA-256`** contra `SHA256SUMS-android.txt`, solicita permiso para instalar actualizaciones si aún no estaba concedido y abre directamente el instalador nativo de Android (`FileProvider`).

### Windows 10 / 11 (64-bit)

Descarga el artefacto que prefieras desde [GitHub Releases](https://github.com/Trsitamskull/Lokus/releases/latest):

| Archivo | Uso recomendado |
| :--- | :--- |
| `Lokus_<version>_x64-setup.exe` | **Instalador recomendado** (bilingüe español/inglés; instala `WebView2` si falta) |
| `Lokus_<version>_x64_en-US.msi` | Instalador MSI para despliegue corporativo |
| `Lokus.exe` | Ejecutable portable directo (requiere `WebView2` ya instalado) |

### Verificar integridad de descargas (`SHA-256`)

<details>
<summary>Comandos para comprobar firmas SHA-256 en Linux, Windows y antes de pasar a Android</summary>

```bash
# Linux (desde la carpeta donde descargaste el archivo y SHA256SUMS-linux.txt)
sha256sum -c SHA256SUMS-linux.txt --ignore-missing

# Android (comprobación manual en PC antes de transferir el APK)
sha256sum -c SHA256SUMS-android.txt --ignore-missing
```

```powershell
# Windows PowerShell
Get-Content .\SHA256SUMS-windows.txt
Get-FileHash .\Lokus.exe -Algorithm SHA256
```

</details>

---

## Características principales

### Motor Excel fiel a la Defensoría del Pueblo
- **Plantilla oficial incrustada:** evita daños de formato, conserva estilos de cabecera/totales y separa carpetas por año/mes en el panel lateral (`Sidebar`).
- **Validaciones de dominio colombiano:** rangos de fecha (`2018..=2050`), horario `12h` acotado (`1..12` / `00..59`), detección de posibles duplicados por CUI (`21` vs `23` dígitos) o nombre y hasta **3 respaldos automáticos** por planilla en `.respaldos/`.

### Procesos Masivos e Inteligencia Artificial calibrada
- **Ingesta multifuente en orden original:** procesa `.pdf`, `.docx`, `.txt`, `.md`, `.csv` o texto pegado; pre-organiza cada caso en formato narrativo uniforme respetando el orden consecutivo del documento (`#1..N`) y permite inspeccionar el extracto original en un acordeón discreto.
- **Confianza en 2 ejes independientes:** separa si falta información (según lo que cada defensor exige) de qué tan fiable es lo que la IA extrajo (`100%` solo si pasa 11 compuertas estrictas), con menú **Enviar** para guardar en bloque **Solo 100% seguros** o **100% y ≥ 95% seguros**.
- **Comparador de duplicados y filtro «No es audiencia»:** pestaña dedicada para comparar posibles duplicados lado a lado y botón **«No es audiencia»** para descartar portadas, resúmenes KPI o conclusiones sin contaminar las métricas de *Falta información* y enseñando a la app a omitir textos similares mediante huellas irreversibles `SHA-256`.
- **Motores soportados:** OpenAI (`gpt-6-luna`, `gpt-6.1-terra`, `gpt-6.2-sol`, `gpt-6.3-astra`, `gpt-4.1-mini`, `gpt-4o-mini`) y Google Gemini (`gemini-2.5-flash`), combinados con modelo estadístico local en Rust (`AdaGrad` + `BM25 k-NN` + calibrador online) aislado por defensor.

### Sincronización en la nube y portabilidad `.lokus`
- **Google Drive privado (`drive.appdata`):** OAuth2 PKCE nativo con respaldo automático periódico y al cerrar/minimizar, fusión fila a fila sin duplicar planillas Excel por conflicto de dispositivos y propagación de renombres o borrados.
- **Paquetes `.lokus` y `.lokus.json`:** copia completa cifrable/portable o intercambio exclusivo de aprendizaje IA entre PC y celular sin duplicar contadores ("anti ping-pong").

### Estadísticas, temas y usabilidad móvil
- Filtros combinados por **Mes**, **Defensor Público** y **Planilla**, desglose de causales `I..P` y resumen listo para copiar.
- Temas **Warm Obsidian** (oscuro) y **Azul Niebla Sereno** (claro), adaptación al teclado virtual en Android (`--ime-inset`) y navegación con botón **Atrás** nativo.

---

## Privacidad y seguridad

- **Cero telemetría y cero servidores intermedios:** las comunicaciones salientes ocurren únicamente hacia el proveedor de IA elegido por el usuario, Google Drive (`drive.appdata`, opcional) y GitHub Releases para comprobar actualizaciones.
- **Secretos protegidos:** las claves API se guardan solo localmente en `settings.json` (ignorado en Git) y nunca entran en paquetes `.lokus`, sincronización con Drive, logs ni código del frontend.
- **Anonimización y huellas irreversibles:** al exportar aprendizaje (`.lokus.json`), `Anonimizador` reemplaza procesados, radicados y teléfonos; los descartes **«No es audiencia»** almacenan únicamente tokens `SHA-256` sin texto en claro.
- **Endurecimiento de ejecución:** política CSP estricta (`script-src 'self'`), instancia única en escritorio (`127.0.0.1` + bloqueo local), protección contra *path traversal* al compartir exportaciones y `WebView` endurecido en Android.

---

## Atajos de teclado

| Atajo | Acción |
| :--- | :--- |
| `Ctrl + S` | Registrar audiencia / Guardar cambios |
| `Ctrl + L` | Limpiar campos del formulario |
| `Ctrl + I` | Abrir autocompletado con IA |
| `Ctrl + Enter` | Extraer datos al formulario desde el cuadro de IA |
| `Ctrl + K` | Ir a *Registros* y enfocar el buscador |
| `Ctrl + N` | Crear nueva planilla Excel |
| `Ctrl + 1 / 2 / 3` | Cambiar entre *Nueva Audiencia*, *Registros* y *Estadísticas* |
| `Ctrl + Shift + S` | Exportar copia de la planilla actual |
| `Ctrl + T` | Alternar entre tema oscuro y tema claro |
| `Ctrl + B` | Mostrar / ocultar el panel lateral de planillas |
| `F1` | Abrir guía rápida de atajos |
| `F5` / `Esc` | Recargar planilla actual / Cerrar diálogo o cancelar |

---

## Desarrollo, Modo Demo y pruebas

### Requisitos para compilar desde el código fuente

- **Rust** `>= 1.77` (`rustup`, `cargo`) y **Node.js** `>= 20 LTS` (`npm`)
- **Dependencias del sistema en Linux:**
  - **Fedora:** `sudo dnf install webkit2gtk4.1-devel openssl-devel curl wget file libappindicator-gtk3-devel librsvg2-devel`
  - **Ubuntu / Debian:** `sudo apt-get update && sudo apt-get install -y libwebkit2gtk-4.1-dev build-essential curl wget file libssl-dev libayatana-appindicator3-dev librsvg2-dev patchelf`
- **Para compilar Android localmente:** Java 21 + Android SDK/NDK (`ANDROID_HOME`, `NDK_HOME`).

### Comandos principales

```bash
# 1. Instalar dependencias de interfaz y arrancar la app en escritorio
npm install
npm run tauri dev

# 2. Modo Demo offline (12 escenarios con datos 100 % sintéticos, sin tocar tus planillas ni API)
npm run demo
npm run demo:shot                 # Genera capturas desktop (1280x800) y móvil (360x780)
npm run demo:check                # Verifica privacidad y consistencia del Modo Demo

# 3. Verificación completa (compilación, pruebas Rust, UI y scripts)
npm run build
cargo test --manifest-path src-tauri/Cargo.toml --offline
npm run test:ui                   # Suite Playwright en escritorio y móvil 360x780
node tests/e2e_ingesta/check_suite.mjs
node scripts/configure-android.mjs --check
node scripts/build-fedora-rpm-repo.mjs --check

# 4. Empaquetado local
npm run tauri build               # Escritorio (Linux / Windows)
npm run android:init              # Solo la primera vez en un equipo nuevo
npm run android:build             # Genera APK y AAB firmados para ARM64
```

<details>
<summary>Estructura del repositorio y ubicación de archivos de usuario</summary>

```text
Lokus/
├── src/                        # Frontend Svelte 5 + Vite 6 + CSS Variables
│   ├── lib/components/         # Formulario, Tabla, Masivos, Estadísticas, Modales y Actualizador
│   └── lib/demo/               # Modo Demo offline (excluido automáticamente de dist/)
├── src-tauri/                  # Backend Rust + Tauri v2
│   ├── src/                    # ai.rs, aprendizaje.rs, masivo.rs, excel.rs, sync_drive.rs, actualizaciones.rs...
│   └── resources/              # aprendizaje_base.json (reglas y alias curados)
├── scripts/                    # Demo CLI, configurador Android, repo RPM Fedora y extractor de notas
├── templates/                  # plantilla_audiencias.xlsx (plantilla oficial inmutable)
├── tests/                      # Suite Playwright (ui.spec.mjs) y suite de ingesta
├── docs/                       # Guías técnicas, filosofía IA y memoria centralizada
└── .github/workflows/          # CI, CodeQL v4 y releases automáticos (Windows/Linux/Fedora/Android)
```

- **En desarrollo:** `archivos_creados/` y `config/` (`settings.json`, `ia_aprendizaje.json`) se guardan en la raíz del repo (ignorados en `.gitignore`).
- **En producción:** planillas en `Documentos/Lokus/archivos_creados/` (o almacenamiento privado `app_data_dir` en Android) y configuración/memoria en la carpeta de datos de usuario del sistema.

</details>

---

## Documentación del proyecto

| Documento | Contenido |
| :--- | :--- |
| [CHANGELOG.md](CHANGELOG.md) | Historial detallado de cambios y notas de cada versión |
| [docs/DISTRIBUCION_Y_RELEASE.md](docs/DISTRIBUCION_Y_RELEASE.md) | Guía de empaquetado, checksums `SHA-256`, repo Fedora y releases Android |
| [docs/MODO_DEMO.md](docs/MODO_DEMO.md) | Uso del Modo Demo offline y capturas automáticas por escenario |
| [docs/GOOGLE_DRIVE_SYNC.md](docs/GOOGLE_DRIVE_SYNC.md) | Arquitectura de sincronización OAuth2 PKCE y `drive.appdata` |
| [docs/AI_LEARNING_PHILOSOPHY.md](docs/AI_LEARNING_PHILOSOPHY.md) | Principios de autoaprendizaje calibrado, escepticismo inicial y aislamiento |
| [docs/memory/INDEX.md](docs/memory/INDEX.md) | Índice vivo de arquitectura, decisiones y bitácora técnica |
| [DESIGN.md](DESIGN.md) | Sistema de diseño, paleta de temas y criterios de auditoría UI |
| [AGENTS.md](AGENTS.md) | Manual operativo y estándares de ingeniería del repositorio |
