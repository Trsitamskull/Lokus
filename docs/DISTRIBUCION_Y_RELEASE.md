# Guía de Distribución, Empaquetado y Release (`v6.1.0`)

Documento operativo para compilar, verificar, firmar y distribuir **Lokus — Gestor de Audiencias Judiciales** en escritorio (**Linux**, **Windows**) y **Android ARM64**, manteniendo la sincronización de versión, los controles de calidad de CI y la integridad mediante sumas de verificación SHA-256 por plataforma.

---

## 1. Política de Versión Única y Pre-requisitos

Antes de etiquetar un release (`v6.1.0`), verifica que la versión esté sincronizada exactamente en todos los archivos canónicos:

- `package.json` (`"version": "6.1.0"`)
- `src-tauri/Cargo.toml` (`version = "6.1.0"`)
- `src-tauri/tauri.conf.json` (`"version": "6.1.0"`)
- `CHANGELOG.md` (sección `## [6.1.0] - ...`, leída automáticamente por `scripts/extract-release-notes.mjs`)
- `AGENTS.md` y `docs/memory/PROJECT_CONTEXT.md`

---

## 2. Verificación Local Obligatoria (Pre-Release)

Ejecuta la batería completa antes de hacer `git push` o crear un tag `v*`:

```bash
# 1. Compilar bundle frontend de producción (requerido antes de cargo test porque Tauri embebe ../dist)
npm ci
npm run build

# 2. Auditoría estática anti-slop y de seguridad UI (debe reportar <= 18 excepciones documentadas en DESIGN.md §7)
python3 .agents/skills/lokus-ui-craft/scripts/audit_ui.py --root src --format json

# 3. Suite E2E de interfaz (Playwright Desktop + Mobile 360x780)
npm run test:ui

# 4. Suite E2E de ingesta y portabilidad .lokus
node tests/e2e_ingesta/check_suite.mjs

# 5. Verificación del configurador y endurecimiento del puente Android
node scripts/configure-android.mjs --check

# 6. Pruebas unitarias y de integración en Rust (en modo offline usando Cargo.lock)
cargo test --manifest-path src-tauri/Cargo.toml --offline
```

> **Nota para Ubuntu/Debian:** para compilar o correr `cargo test` localmente en Linux se requieren los paquetes de sistema de Tauri v2:
> `sudo apt-get install -y libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf`

---

## 3. Secretos de GitHub Actions (`Settings → Secrets and variables → Actions`)

Los workflows `.github/workflows/release-windows-linux.yml` y `.github/workflows/release-android.yml` leen los siguientes *Repository secrets* en tiempo de compilación (sin almacenar credenciales en el código):

| Secreto | Plataforma | Obligatorio | Propósito |
| :--- | :--- | :--- | :--- |
| `LOKUS_GOOGLE_CLIENT_ID_DESKTOP` | Windows / Linux | Opcional (recomendado) | Client ID OAuth 2.0 tipo *Desktop app* para sincronización con Google Drive (`drive.appdata`). |
| `LOKUS_GOOGLE_CLIENT_SECRET_DESKTOP` | Windows / Linux | Opcional | Client Secret asociado al cliente *Desktop app* si Google Cloud lo exige al intercambiar el código PKCE. |
| `LOKUS_GOOGLE_CLIENT_ID_ANDROID` | Android | Opcional (recomendado) | Client ID OAuth 2.0 tipo *Android* vinculado al paquete `com.josebustamante.gestoraudiencias` y su huella SHA-1. |
| `ANDROID_KEYSTORE_BASE64` | Android | Recomendado en producción | Archivo `.keystore` / `.jks` codificado en Base64 para firma estable de APK y AAB. |
| `ANDROID_KEYSTORE_PASSWORD` | Android | Si hay keystore | Contraseña del almacén de llaves (`storePassword`). |
| `ANDROID_KEY_ALIAS` | Android | Si hay keystore | Alias de la llave de firma (`keyAlias`). |
| `ANDROID_KEY_PASSWORD` | Android | Si hay keystore | Contraseña de la llave (`keyPassword`). |
| `LOKUS_RPM_GPG_PRIVATE_KEY` | Linux / Fedora | Opcional | Llave privada GPG ASCII-armored para firmar el `.rpm` y `repomd.xml` en el repositorio DNF de GitHub Pages (si no existe, se publica sobre HTTPS con `gpgcheck=0`). |
| `LOKUS_RPM_GPG_PASSPHRASE` | Linux / Fedora | Opcional | Contraseña de la llave GPG anterior, si está protegida. |

> Consulta [`docs/GOOGLE_DRIVE_SYNC.md`](GOOGLE_DRIVE_SYNC.md) para el paso a paso de creación de credenciales OAuth en Google Cloud Console. Si los secretos de Android Keystore no están configurados, el workflow genera una firma PKCS12 ad-hoc temporal para que el APK siga siendo instalable en pruebas, pero **las actualizaciones posteriores sobre el mismo teléfono requieren firmar siempre con el mismo Keystore persistente**.

---

## 4. Pipelines CI/CD en GitHub Actions

1. **Integración Continua (`.github/workflows/ci.yml`):**
   - Se dispara en `push` a `rust-tauri` o `main` y en cualquier `pull_request`.
   - Ejecuta `npm ci`, `npm run build`, `audit_ui.py` (verificando `total_issues <= 18`), Playwright (`npm run test:ui`), `check_suite.mjs`, `configure-android.mjs --check`, `build-fedora-rpm-repo.mjs --check` y `cargo test`.
2. **Release Escritorio (`.github/workflows/release-windows-linux.yml`):**
   - Job previo `verify` (bloqueante) antes de compilar instaladores (incluye `build-fedora-rpm-repo.mjs --check`).
   - Matriz `build-tauri` (`max-parallel: 1`):
     - **Linux (`ubuntu-22.04`):** fijado en `ubuntu-22.04` para preservar compatibilidad de `glibc` en `.AppImage`, generando `.AppImage`, `.deb`, `.rpm` y `SHA256SUMS-linux.txt`.
     - **Windows (`windows-latest`):** genera `Lokus.exe` (ejecutable portable directo), instalador NSIS (`*-setup.exe` con WebView2 `embedBootstrapper` en español/inglés), `.msi` y `SHA256SUMS-windows.txt`.
   - Job `publish-fedora-rpm-repo` (después de `build-tauri`, en `ubuntu-24.04`): recupera el manifiesto y los `.rpm` ya publicados en GitHub Pages (`--existing-rpm-dir`, `--existing-manifest` y `--skip-if-older`, tolerando únicamente `404` de primer despliegue y deteniendo la publicación ante errores de red/HTTP o semver inválido) para conservar intactos hasta 3 paquetes recientes durante la ventana de caché de 1 hora, ejecuta `scripts/build-fedora-rpm-repo.mjs` con `createrepo_c --error-exit-val` (y firma GPG opcional) y publica el repositorio DNF (`lokus.repo`, `rpm/repodata/`, `repo-manifest.json` e `index.html`) en GitHub Pages.
3. **Release Android ARM64 (`.github/workflows/release-android.yml`):**
   - Job previo `verify` (bloqueante).
   - Inicializa el proyecto Android (`npx tauri android init --ci --skip-targets-install`) y aplica `node scripts/configure-android.mjs`, que endurece `MainActivity.kt` (`WebSettings` con `allowFileAccess = false`, `allowContentAccess = false`, `MIXED_CONTENT_NEVER_ALLOW`, `setGeolocationEnabled(false)`, guarda `isInBackground` contra doble disparo de `__lokusOnAppBackground` e insets IME no duplicados), `AndroidManifest.xml`, `file_paths.xml`, `proguard-lokus.pro` y firma Gradle.
   - Compila `Lokus_<version>_android_arm64.apk` y `Lokus_<version>_android_arm64.aab` (`aarch64`, `minSdk 24`), verifica firmas con `apksigner` / `jarsigner` y genera `SHA256SUMS-android.txt`.

> Cada plataforma publica su propio archivo de sumas (`SHA256SUMS-linux.txt`, `SHA256SUMS-windows.txt`, `SHA256SUMS-android.txt`) para evitar colisiones al subir con `gh release upload ... --clobber`.

---

## 5. Creación y Preparación Local del Keystore Android

Para generar un Keystore PKCS12 persistente en local (válido por ~27 años):

```bash
keytool -genkeypair -v \
  -keystore lokus-release.keystore \
  -storetype PKCS12 \
  -keyalg RSA \
  -keysize 2048 \
  -validity 10000 \
  -alias lokus_release
```

1. **Obtener SHA-1 para OAuth Android en Google Cloud:**
   ```bash
   keytool -list -v -keystore lokus-release.keystore -alias lokus_release
   ```
2. **Codificar el Keystore en Base64 para `ANDROID_KEYSTORE_BASE64`:**
   ```bash
   base64 -w 0 lokus-release.keystore
   ```
   *(Nunca guardes `*.keystore`, `*.jks` ni `*.p12` en Git; todos están excluidos en `.gitignore`.)*
3. **Compilación Android local (cuando `ANDROID_HOME` y NDK están instalados):**
   ```bash
   export LOKUS_ANDROID_KEYSTORE_PATH="/ruta/segura/lokus-release.keystore"
   export LOKUS_ANDROID_KEYSTORE_PASSWORD="..."
   export LOKUS_ANDROID_KEY_ALIAS="lokus_release"
   export LOKUS_ANDROID_KEY_PASSWORD="..."

   npx tauri android init --ci
   node scripts/configure-android.mjs
   npx tauri android build --target aarch64 --apk --aab --ci
   ```

---

## 6. Procedimiento de Publicación y Verificación de Checksums

### Publicar un Release

```bash
# Asegúrate de estar en el commit final verificado y con CHANGELOG.md actualizado
git tag -a v6.1.0 -m "Lokus v6.1.0"
git push origin v6.1.0
```

Ambos workflows de release ejecutarán primero el gate `verify`, compilarán los binarios/instaladores y adjuntarán artefactos junto con `SHA256SUMS-linux.txt`, `SHA256SUMS-windows.txt` y `SHA256SUMS-android.txt`.

### Verificar Checksums Descargados (Usuario Final)

- **Linux:**
  ```bash
  sha256sum -c SHA256SUMS-linux.txt --ignore-missing
  ```
- **Windows (PowerShell):**
  ```powershell
  Get-Content .\SHA256SUMS-windows.txt
  Get-FileHash .\Lokus.exe -Algorithm SHA256
  ```
- **Android (desde PC antes de instalar vía ADB o transferir al teléfono):**
  ```bash
  sha256sum -c SHA256SUMS-android.txt --ignore-missing
  ```

### Actualizaciones automáticas en Fedora (GNOME y KDE)

1. **Activación única en GitHub (administrador del repositorio):**
   - En el repositorio de GitHub, ir a **Settings → Pages** y seleccionar **Source: GitHub Actions**.
   - A partir de ese momento, cada vez que finalice `release-windows-linux.yml`, el repositorio DNF quedará actualizado en `https://trsitamskull.github.io/Lokus/`.
2. **Configuración única en Fedora (válida para GNOME, KDE, DNF4 y DNF5):**
   ```bash
   sudo curl -fsSL https://trsitamskull.github.io/Lokus/lokus.repo -o /etc/yum.repos.d/lokus.repo
   sudo dnf install -y lokus
   ```
   *(El nombre exacto del paquete publicado aparece también en `https://trsitamskull.github.io/Lokus/`.)*
   - Una vez ejecutado ese paso único, **GNOME Software**, **KDE Discover** y `sudo dnf upgrade` detectarán e instalarán automáticamente las nuevas versiones de Lokus junto con las actualizaciones normales del sistema.
