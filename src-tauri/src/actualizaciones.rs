use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

const GITHUB_RELEASE_LATEST_URL: &str =
    "https://api.github.com/repos/Trsitamskull/Lokus/releases/latest";
const RELEASES_WEB_URL: &str = "https://github.com/Trsitamskull/Lokus/releases/latest";
const GITHUB_REPO_WEB_PREFIX: &str = "https://github.com/Trsitamskull/Lokus/";
const GITHUB_REPO_PATH_PREFIX: &str = "/Trsitamskull/Lokus/";
const GITHUB_RELEASE_ASSET_PATH_PREFIX: &str = "/Trsitamskull/Lokus/releases/download/";
const FEDORA_DNF_UPGRADE_CMD: &str = "sudo dnf upgrade --refresh";
const VERSION_ACTUAL: &str = env!("CARGO_PKG_VERSION");
const MAX_APK_BYTES: usize = 120 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InfoActualizacion {
    pub version_actual: String,
    pub version_disponible: String,
    pub hay_actualizacion: bool,
    pub notas: String,
    pub url_release: String,
    pub apk_url: Option<String>,
    pub apk_nombre: Option<String>,
    pub apk_sha256: Option<String>,
    pub plataforma: String,
    pub repo_fedora_configurado: bool,
    pub tiene_tienda_linux: bool,
    pub comando_actualizacion_linux: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GithubReleaseAssetDto {
    #[serde(default)]
    name: String,
    #[serde(default)]
    browser_download_url: String,
}

#[derive(Debug, Deserialize)]
struct GithubReleaseDto {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GithubReleaseAssetDto>,
}

pub fn plataforma_actual() -> &'static str {
    if cfg!(target_os = "android") {
        "android"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "otra"
    }
}

pub fn parsear_semver_simple(version: &str) -> Option<(u64, u64, u64)> {
    let sin_espacios = version.trim();
    let sin_v = sin_espacios
        .strip_prefix('v')
        .or_else(|| sin_espacios.strip_prefix('V'))
        .unwrap_or(sin_espacios);

    let sin_build = sin_v.split('+').next()?.trim();
    if sin_build.is_empty() || sin_build.contains('-') {
        return None;
    }

    let partes: Vec<&str> = sin_build.split('.').collect();
    if partes.len() != 3 {
        return None;
    }

    let parse_parte = |p: &str| -> Option<u64> {
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        p.parse::<u64>().ok()
    };

    Some((
        parse_parte(partes[0])?,
        parse_parte(partes[1])?,
        parse_parte(partes[2])?,
    ))
}

pub fn es_version_mas_reciente(actual: &str, remota: &str) -> bool {
    match (
        parsear_semver_simple(actual),
        parsear_semver_simple(remota),
    ) {
        (Some(a), Some(r)) => r > a,
        _ => false,
    }
}

pub fn extraer_sha256_para_archivo(
    contenido_checksums: &str,
    nombre_archivo: &str,
) -> Option<String> {
    let objetivo = nombre_archivo.trim();
    if objetivo.is_empty() {
        return None;
    }

    for linea in contenido_checksums.lines() {
        let trimmed = linea.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut partes = trimmed.splitn(2, char::is_whitespace);
        let hash = partes.next()?.trim();
        let resto = partes.next()?.trim().trim_start_matches('*');

        let coincide_nombre = resto == objetivo || resto.ends_with(&format!("/{}", objetivo));
        let hash_valido = hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit());
        if coincide_nombre && hash_valido {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

pub fn resumir_notas_release(body: &str, max_chars: usize) -> String {
    let mut lineas_limpias: Vec<&str> = Vec::new();
    let mut previa_vacia = true;
    for linea in body.lines() {
        let rec = linea.trim_end();
        if rec.trim().is_empty() {
            if !previa_vacia {
                lineas_limpias.push("");
            }
            previa_vacia = true;
        } else {
            lineas_limpias.push(rec);
            previa_vacia = false;
        }
    }
    while lineas_limpias.last().is_some_and(|l| l.is_empty()) {
        lineas_limpias.pop();
    }

    let unido = lineas_limpias.join("\n").trim().to_string();
    if max_chars == 0 || unido.chars().count() <= max_chars {
        return unido;
    }

    let mut recortado: String = unido.chars().take(max_chars).collect();
    recortado = recortado.trim_end().to_string();
    recortado.push_str("...");
    recortado
}

pub fn parsear_release_github_json(
    raw_json: &str,
    version_actual: &str,
    plataforma: &str,
    tiene_tienda_linux: bool,
    repo_fedora_configurado: bool,
) -> Result<(InfoActualizacion, Option<String>), String> {
    let dto: GithubReleaseDto = serde_json::from_str(raw_json)
        .map_err(|e| format!("No se pudo leer la respuesta de GitHub Releases: {}", e))?;

    let version_actual_limpia = version_actual
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    let version_disponible = dto
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();

    let hay_actualizacion = !dto.draft
        && !dto.prerelease
        && es_version_mas_reciente(&version_actual_limpia, &version_disponible);

    let url_release = validar_url_release_oficial(&dto.html_url)
        .unwrap_or_else(|_| RELEASES_WEB_URL.to_string());

    let notas = resumir_notas_release(dto.body.as_deref().unwrap_or(""), 900);

    let mut apk_elegida: Option<(u8, String, String)> = None;
    let mut url_checksums_android: Option<String> = None;

    for asset in &dto.assets {
        let name = asset.name.trim();
        let Ok(url) = validar_url_github_con_prefijo_ruta(
            &asset.browser_download_url,
            GITHUB_RELEASE_ASSET_PATH_PREFIX,
        ) else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        if lower == "sha256sums-android.txt" {
            url_checksums_android = Some(url);
            continue;
        }
        if lower.ends_with(".apk") {
            let prioridad = if lower.contains("arm64") {
                3
            } else if lower.contains("android") {
                2
            } else {
                1
            };
            let reemplazar = apk_elegida
                .as_ref()
                .map(|(p, _, _)| prioridad > *p)
                .unwrap_or(true);
            if reemplazar {
                apk_elegida = Some((prioridad, name.to_string(), url));
            }
        }
    }

    let (apk_nombre, apk_url) = match apk_elegida {
        Some((_, nombre, url)) => (Some(nombre), Some(url)),
        None => (None, None),
    };

    let es_linux = plataforma == "linux";
    let repo_configurado_efectivo = es_linux && repo_fedora_configurado;
    let comando_actualizacion_linux = if repo_configurado_efectivo {
        Some(FEDORA_DNF_UPGRADE_CMD.to_string())
    } else {
        None
    };

    let info = InfoActualizacion {
        version_actual: version_actual_limpia,
        version_disponible,
        hay_actualizacion,
        notas,
        url_release,
        apk_url,
        apk_nombre,
        apk_sha256: None,
        plataforma: plataforma.to_string(),
        repo_fedora_configurado: repo_configurado_efectivo,
        tiene_tienda_linux: repo_configurado_efectivo && tiene_tienda_linux,
        comando_actualizacion_linux,
    };

    Ok((info, url_checksums_android))
}

pub fn orden_tiendas_linux(
    xdg_current_desktop: &str,
) -> [(&'static str, &'static [&'static str]); 2] {
    let lower = xdg_current_desktop.to_ascii_lowercase();
    if lower.contains("kde") || lower.contains("plasma") {
        [
            ("plasma-discover", &["--mode", "update"]),
            ("gnome-software", &["--mode=updates"]),
        ]
    } else {
        [
            ("gnome-software", &["--mode=updates"]),
            ("plasma-discover", &["--mode", "update"]),
        ]
    }
}

fn es_archivo_ejecutable(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .map(|m| (m.permissions().mode() & 0o111) != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

pub fn buscar_ejecutable_en_path(nombre: &str, path_env: &str) -> Option<PathBuf> {
    let limpio = nombre.trim();
    if limpio.is_empty() {
        return None;
    }
    for dir in std::env::split_paths(path_env) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let candidato = dir.join(limpio);
        if es_archivo_ejecutable(&candidato) {
            return Some(candidato);
        }
    }
    None
}

pub fn detectar_tienda_linux_en(
    xdg_desktop: &str,
    path_env: &str,
) -> Option<(&'static str, PathBuf, &'static [&'static str])> {
    for (binario, args) in orden_tiendas_linux(xdg_desktop) {
        if let Some(ruta) = buscar_ejecutable_en_path(binario, path_env) {
            return Some((binario, ruta, args));
        }
    }
    None
}

#[cfg(target_os = "linux")]
fn hay_tienda_linux_instalada() -> bool {
    let xdg = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let path_env = std::env::var("PATH").unwrap_or_default();
    detectar_tienda_linux_en(&xdg, &path_env).is_some()
}

#[cfg(not(target_os = "linux"))]
fn hay_tienda_linux_instalada() -> bool {
    false
}

pub fn repo_fedora_configurado_en(ruta_repo: &Path) -> bool {
    let Ok(contenido) = std::fs::read_to_string(ruta_repo) else {
        return false;
    };
    let mut contiene_url_oficial = false;
    for linea in contenido.lines() {
        let trimmed = linea.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        let compacta: String = trimmed
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_ascii_lowercase();
        if compacta == "enabled=0" {
            return false;
        }
        if compacta.contains("trsitamskull.github.io/lokus") {
            contiene_url_oficial = true;
        }
    }
    contiene_url_oficial
}

fn validar_url_github_con_prefijo_ruta(url: &str, prefijo_ruta: &str) -> Result<String, String> {
    let limpia = url.trim();
    if limpia.is_empty() {
        return Err("La dirección de descarga está vacía.".to_string());
    }
    if limpia
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '\'' | '"' | '\\'))
    {
        return Err("La dirección de descarga contiene caracteres no permitidos.".to_string());
    }
    let baja = limpia.to_ascii_lowercase();
    if baja.contains("..") || baja.contains("%2e") {
        return Err(
            "La dirección de descarga contiene segmentos de ruta no permitidos.".to_string(),
        );
    }

    let parsed = reqwest::Url::parse(limpia)
        .map_err(|_| "La dirección de descarga no es una URL válida.".to_string())?;
    if parsed.scheme() != "https"
        || parsed.host_str() != Some("github.com")
        || parsed.port().is_some()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || !parsed.path().starts_with(prefijo_ruta)
    {
        return Err(
            "La dirección de descarga no corresponde al repositorio oficial de Lokus."
                .to_string(),
        );
    }

    Ok(parsed.as_str().to_string())
}

pub fn validar_url_release_oficial(url: &str) -> Result<String, String> {
    let limpia = url.trim();
    if !limpia.starts_with(GITHUB_REPO_WEB_PREFIX) {
        return Err(
            "La dirección de descarga no corresponde al repositorio oficial de Lokus."
                .to_string(),
        );
    }
    validar_url_github_con_prefijo_ruta(limpia, GITHUB_REPO_PATH_PREFIX)
}

pub fn abrir_url_actualizacion(url: &str) -> Result<(), String> {
    let url_limpia = validar_url_release_oficial(url)?;
    crate::sync_drive::abrir_url_en_navegador_sistema(&url_limpia, "para abrir la página de descarga")
}

pub fn abrir_tienda_actualizaciones_linux() -> Result<String, String> {
    #[cfg(target_os = "linux")]
    {
        use std::process::{Command, Stdio};

        let xdg = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        let path_env = std::env::var("PATH").unwrap_or_default();
        let Some((binario, ruta, args)) = detectar_tienda_linux_en(&xdg, &path_env) else {
            return Err(
                "No se encontró GNOME Software ni KDE Discover en este equipo. Puedes actualizar desde la terminal con: sudo dnf upgrade --refresh"
                    .to_string(),
            );
        };

        Command::new(&ruta)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("No se pudo abrir la tienda del sistema ({}): {}", binario, e))?;

        let nombre_amigable = if binario == "plasma-discover" {
            "KDE Discover"
        } else {
            "GNOME Software"
        };
        Ok(format!(
            "Abriendo {} en la sección de actualizaciones...",
            nombre_amigable
        ))
    }
    #[cfg(not(target_os = "linux"))]
    {
        Err("Esta acción solo aplica en Linux de escritorio.".to_string())
    }
}

pub async fn verificar_actualizacion() -> Result<InfoActualizacion, String> {
    let cliente = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .user_agent(format!("Lokus/{}", VERSION_ACTUAL))
        .build()
        .map_err(|e| format!("No se pudo iniciar la consulta de actualizaciones: {}", e))?;

    let resp = cliente
        .get(GITHUB_RELEASE_LATEST_URL)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Sin conexión al consultar actualizaciones: {}", e))?;

    let status = resp.status();
    if status.as_u16() == 403 || status.as_u16() == 429 {
        return Err(
            "GitHub alcanzó el límite temporal de consultas de versión. Intenta más tarde."
                .to_string(),
        );
    }
    if !status.is_success() {
        return Err(format!(
            "GitHub respondió con estado {} al verificar actualizaciones.",
            status.as_u16()
        ));
    }

    let raw_json = resp
        .text()
        .await
        .map_err(|e| format!("No se pudo leer la respuesta de GitHub: {}", e))?;

    let plataforma = plataforma_actual();
    let repo_fedora = if plataforma == "linux" {
        repo_fedora_configurado_en(Path::new("/etc/yum.repos.d/lokus.repo"))
    } else {
        false
    };
    let (mut info, url_checksums) = parsear_release_github_json(
        &raw_json,
        VERSION_ACTUAL,
        plataforma,
        hay_tienda_linux_instalada(),
        repo_fedora,
    )?;

    if info.hay_actualizacion && info.plataforma == "android" {
        if let (Some(apk_nombre), Some(checksums_url)) =
            (info.apk_nombre.as_deref(), url_checksums.as_deref())
        {
            if let Ok(chk_resp) = cliente.get(checksums_url).send().await {
                if chk_resp.status().is_success() {
                    if let Ok(chk_texto) = chk_resp.text().await {
                        info.apk_sha256 = extraer_sha256_para_archivo(&chk_texto, apk_nombre);
                    }
                }
            }
        }
    }

    Ok(info)
}

pub fn validar_solicitud_descarga_apk(
    url: &str,
    nombre_archivo: &str,
    sha256_esperado: &str,
) -> Result<(String, String, String), String> {
    let url_limpia = validar_url_github_con_prefijo_ruta(url, GITHUB_RELEASE_ASSET_PATH_PREFIX)?;

    let nombre_limpio = nombre_archivo.trim();
    let nombre_valido = !nombre_limpio.is_empty()
        && !nombre_limpio.contains("..")
        && !nombre_limpio.contains('/')
        && !nombre_limpio.contains('\\')
        && nombre_limpio.to_ascii_lowercase().ends_with(".apk")
        && nombre_limpio
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    if !nombre_valido {
        return Err("Nombre de archivo APK inválido.".to_string());
    }

    let sha_limpio = sha256_esperado.trim().to_ascii_lowercase();
    let sha_valido = sha_limpio.len() == 64 && sha_limpio.bytes().all(|b| b.is_ascii_hexdigit());
    if !sha_valido {
        return Err(
            "Falta la huella de verificación SHA-256 válida para instalar con seguridad."
                .to_string(),
        );
    }

    Ok((url_limpia, nombre_limpio.to_string(), sha_limpio))
}

pub fn finalizar_apk_verificado_en(
    carpeta_updates: &Path,
    ruta_parcial: &Path,
    nombre_archivo: &str,
    total_leido: usize,
    sha_real: &str,
    sha256_esperado: &str,
) -> Result<PathBuf, String> {
    if total_leido == 0 || total_leido > MAX_APK_BYTES {
        let _ = std::fs::remove_file(ruta_parcial);
        return Err("El archivo descargado está vacío o supera el tamaño permitido.".to_string());
    }

    let sha_esperado_norm = sha256_esperado.trim().to_ascii_lowercase();
    if sha_real.trim().to_ascii_lowercase() != sha_esperado_norm {
        let _ = std::fs::remove_file(ruta_parcial);
        return Err(
            "La verificación de seguridad (SHA-256) falló: el archivo descargado no coincide con el original."
                .to_string(),
        );
    }

    if let Ok(entries) = std::fs::read_dir(carpeta_updates) {
        for entry in entries.flatten() {
            let ruta = entry.path();
            if ruta == ruta_parcial || !ruta.is_file() {
                continue;
            }
            let lower = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if lower.ends_with(".apk") || lower.ends_with(".tmp") || lower.ends_with(".part") {
                let _ = std::fs::remove_file(&ruta);
            }
        }
    }

    let ruta_final = carpeta_updates.join(nombre_archivo);
    if let Err(e) = std::fs::rename(ruta_parcial, &ruta_final) {
        let _ = std::fs::remove_file(ruta_parcial);
        return Err(format!("No se pudo finalizar el archivo de actualización: {}", e));
    }

    Ok(ruta_final)
}

pub fn guardar_apk_verificado_en(
    carpeta_updates: &Path,
    nombre_archivo: &str,
    bytes: &[u8],
    sha256_esperado: &str,
) -> Result<PathBuf, String> {
    if bytes.is_empty() || bytes.len() > MAX_APK_BYTES {
        return Err("El archivo descargado está vacío o supera el tamaño permitido.".to_string());
    }

    let sha_esperado_norm = sha256_esperado.trim().to_ascii_lowercase();
    let sha_real = crate::ingesta::sha256_hex(bytes);
    if sha_real != sha_esperado_norm {
        return Err(
            "La verificación de seguridad (SHA-256) falló: el archivo descargado no coincide con el original."
                .to_string(),
        );
    }

    std::fs::create_dir_all(carpeta_updates)
        .map_err(|e| format!("No se pudo preparar la carpeta temporal de actualización: {}", e))?;

    let ruta_tmp = carpeta_updates.join(format!("{}.tmp", nombre_archivo));
    std::fs::write(&ruta_tmp, bytes)
        .map_err(|e| format!("No se pudo guardar el instalador descargado: {}", e))?;

    finalizar_apk_verificado_en(
        carpeta_updates,
        &ruta_tmp,
        nombre_archivo,
        bytes.len(),
        &sha_real,
        &sha_esperado_norm,
    )
}

pub async fn descargar_apk_actualizacion(
    url: &str,
    nombre_archivo: &str,
    sha256_esperado: &str,
) -> Result<String, String> {
    use std::io::Write;

    let (url_limpia, nombre_limpio, sha_limpio) =
        validar_solicitud_descarga_apk(url, nombre_archivo, sha256_esperado)?;

    let cliente = reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .user_agent(format!("Lokus/{}", VERSION_ACTUAL))
        .build()
        .map_err(|e| format!("No se pudo iniciar la descarga de la actualización: {}", e))?;

    let mut resp = cliente
        .get(&url_limpia)
        .send()
        .await
        .map_err(|e| format!("No se pudo descargar la actualización: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!(
            "No se pudo descargar el instalador (estado {}).",
            resp.status().as_u16()
        ));
    }

    if let Some(len) = resp.content_length() {
        if len > MAX_APK_BYTES as u64 {
            return Err("El instalador excede el tamaño máximo permitido (120 MB).".to_string());
        }
    }

    let carpeta = crate::rutas::ruta_cache_actualizaciones();
    std::fs::create_dir_all(&carpeta)
        .map_err(|e| format!("No se pudo preparar la carpeta temporal de actualización: {}", e))?;
    let ruta_parcial = carpeta.join(format!("{}.{}.part", nombre_limpio, std::process::id()));
    let mut archivo = std::fs::File::create(&ruta_parcial)
        .map_err(|e| format!("No se pudo crear el archivo temporal de actualización: {}", e))?;

    let mut hasher = crate::ingesta::Sha256Hasher::new();
    let mut total_leido: usize = 0;

    loop {
        match resp.chunk().await {
            Ok(Some(chunk)) => {
                let nuevo_total = total_leido.saturating_add(chunk.len());
                if nuevo_total > MAX_APK_BYTES {
                    drop(archivo);
                    let _ = std::fs::remove_file(&ruta_parcial);
                    return Err(
                        "El instalador excede el tamaño máximo permitido (120 MB).".to_string(),
                    );
                }
                if let Err(e) = archivo.write_all(&chunk) {
                    drop(archivo);
                    let _ = std::fs::remove_file(&ruta_parcial);
                    return Err(format!("No se pudo escribir el instalador en disco: {}", e));
                }
                hasher.update(&chunk);
                total_leido = nuevo_total;
            }
            Ok(None) => break,
            Err(e) => {
                drop(archivo);
                let _ = std::fs::remove_file(&ruta_parcial);
                return Err(format!("Error recibiendo datos de la actualización: {}", e));
            }
        }
    }

    if let Err(e) = archivo.flush() {
        drop(archivo);
        let _ = std::fs::remove_file(&ruta_parcial);
        return Err(format!("No se pudo completar la escritura del instalador: {}", e));
    }
    drop(archivo);

    let sha_real = hasher.finalize_hex();
    let _ruta = finalizar_apk_verificado_en(
        &carpeta,
        &ruta_parcial,
        &nombre_limpio,
        total_leido,
        &sha_real,
        &sha_limpio,
    )?;
    Ok(nombre_limpio)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_semver_comparacion_y_prereleases() {
        assert_eq!(parsear_semver_simple("6.1.0"), Some((6, 1, 0)));
        assert_eq!(parsear_semver_simple(" v6.10.2 "), Some((6, 10, 2)));
        assert_eq!(parsear_semver_simple("V6.2.0+build5"), Some((6, 2, 0)));
        assert_eq!(parsear_semver_simple("6.2.0-rc.1"), None);
        assert_eq!(parsear_semver_simple("6.2"), None);
        assert_eq!(parsear_semver_simple("abc.1.0"), None);

        assert!(es_version_mas_reciente("6.1.0", "v6.2.0"));
        assert!(es_version_mas_reciente("6.2.0", "6.10.0"));
        assert!(!es_version_mas_reciente("6.1.0", "v6.1.0"));
        assert!(!es_version_mas_reciente("6.2.0", "6.1.9"));
        assert!(!es_version_mas_reciente("6.1.0", "6.2.0-beta.1"));
    }

    #[test]
    fn test_parsear_release_github_json_con_apk_y_notas() {
        let json = r#"{
            "tag_name": "v6.2.0",
            "html_url": "https://github.com/Trsitamskull/Lokus/releases/tag/v6.2.0",
            "body": "Mejoras principales\n\n\n- Actualización automática en Fedora y Android.\n",
            "draft": false,
            "prerelease": false,
            "assets": [
                {
                    "name": "Lokus_6.2.0_android_arm64.apk",
                    "browser_download_url": "https://github.com/Trsitamskull/Lokus/releases/download/v6.2.0/Lokus_6.2.0_android_arm64.apk"
                },
                {
                    "name": "SHA256SUMS-android.txt",
                    "browser_download_url": "https://github.com/Trsitamskull/Lokus/releases/download/v6.2.0/SHA256SUMS-android.txt"
                },
                {
                    "name": "sospechoso.apk",
                    "browser_download_url": "https://evil.example.com/sospechoso.apk"
                }
            ]
        }"#;

        let (info, chk) = parsear_release_github_json(json, "6.1.0", "android", false, false)
            .expect("JSON válido debe parsearse");
        assert!(info.hay_actualizacion);
        assert!(!info.repo_fedora_configurado);
        assert_eq!(info.version_actual, "6.1.0");
        assert_eq!(info.version_disponible, "6.2.0");
        assert_eq!(
            info.apk_nombre.as_deref(),
            Some("Lokus_6.2.0_android_arm64.apk")
        );
        assert_eq!(
            info.apk_url.as_deref(),
            Some("https://github.com/Trsitamskull/Lokus/releases/download/v6.2.0/Lokus_6.2.0_android_arm64.apk")
        );
        assert_eq!(
            chk.as_deref(),
            Some("https://github.com/Trsitamskull/Lokus/releases/download/v6.2.0/SHA256SUMS-android.txt")
        );
        assert!(info.notas.contains("Mejoras principales"));
        assert!(!info.notas.contains("\n\n\n"));
        assert_eq!(info.comando_actualizacion_linux, None);
    }

    #[test]
    fn test_parsear_release_github_json_ignora_draft_y_prerelease() {
        let draft_json = r#"{
            "tag_name": "v9.0.0",
            "html_url": "https://evil.example.com/fake",
            "draft": true,
            "prerelease": false,
            "assets": []
        }"#;
        let (info_draft, _) = parsear_release_github_json(draft_json, "6.1.0", "linux", true, true)
            .expect("JSON draft debe parsearse");
        assert!(!info_draft.hay_actualizacion);
        assert!(info_draft.repo_fedora_configurado);
        assert!(info_draft.tiene_tienda_linux);
        assert_eq!(info_draft.url_release, RELEASES_WEB_URL);
        assert_eq!(
            info_draft.comando_actualizacion_linux.as_deref(),
            Some(FEDORA_DNF_UPGRADE_CMD)
        );

        let pre_json = r#"{
            "tag_name": "v6.2.0",
            "html_url": "https://github.com/Trsitamskull/Lokus/releases/tag/v6.2.0",
            "draft": false,
            "prerelease": true,
            "assets": []
        }"#;
        let (info_pre, _) = parsear_release_github_json(pre_json, "6.1.0", "linux", true, false)
            .expect("JSON prerelease debe parsearse");
        assert!(!info_pre.hay_actualizacion);
        assert!(!info_pre.repo_fedora_configurado);
        assert!(!info_pre.tiene_tienda_linux);
        assert_eq!(info_pre.comando_actualizacion_linux, None);
    }

    #[test]
    fn test_extraer_sha256_para_archivo() {
        let hash = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90";
        let contenido = format!(
            "0000000000000000000000000000000000000000000000000000000000000000  otro.apk\n{}  dist/Lokus_6.2.0_android_arm64.apk\n",
            hash.to_ascii_uppercase()
        );
        assert_eq!(
            extraer_sha256_para_archivo(&contenido, "Lokus_6.2.0_android_arm64.apk").as_deref(),
            Some(hash)
        );
        assert_eq!(extraer_sha256_para_archivo(&contenido, "inexistente.apk"), None);
    }

    #[test]
    fn test_orden_tiendas_linux_gnome_y_kde() {
        let kde = orden_tiendas_linux("KDE");
        assert_eq!(kde[0].0, "plasma-discover");
        assert_eq!(kde[1].0, "gnome-software");

        let plasma = orden_tiendas_linux("ubuntu:GNOME");
        assert_eq!(plasma[0].0, "gnome-software");
        assert_eq!(plasma[1].0, "plasma-discover");
    }

    #[test]
    fn test_buscar_ejecutable_en_path_temporal() {
        let base = std::env::temp_dir().join(format!(
            "lokus_test_path_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&base).expect("crear dir temporal");

        let binario = base.join("plasma-discover");
        std::fs::write(&binario, b"#!/bin/sh\nexit 0\n").expect("escribir binario ficticio");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = std::fs::metadata(&binario)
                .expect("metadata")
                .permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&binario, perms).expect("chmod 755");
        }

        let no_exec = base.join("gnome-software");
        std::fs::write(&no_exec, b"solo texto").expect("escribir archivo no ejecutable");

        let path_str = base.to_string_lossy().to_string();
        let encontrado = buscar_ejecutable_en_path("plasma-discover", &path_str);
        assert_eq!(encontrado.as_deref(), Some(binario.as_path()));

        #[cfg(unix)]
        assert_eq!(buscar_ejecutable_en_path("gnome-software", &path_str), None);

        let detectado = detectar_tienda_linux_en("GNOME", &path_str);
        #[cfg(unix)]
        assert_eq!(detectado.map(|(n, _, _)| n), Some("plasma-discover"));
        #[cfg(not(unix))]
        assert_eq!(detectado.map(|(n, _, _)| n), Some("gnome-software"));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn test_repo_fedora_configurado_en() {
        let base = std::env::temp_dir().join(format!(
            "lokus_test_repo_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&base).expect("crear dir temporal");

        let ausente = base.join("no_existe.repo");
        assert!(!repo_fedora_configurado_en(&ausente));

        let valido = base.join("valido.repo");
        std::fs::write(
            &valido,
            "[lokus]\nbaseurl=https://trsitamskull.github.io/Lokus/rpm\nenabled = 1\n",
        )
        .expect("escribir repo válido");
        assert!(repo_fedora_configurado_en(&valido));

        let deshabilitado = base.join("deshabilitado.repo");
        std::fs::write(
            &deshabilitado,
            "[lokus]\nbaseurl=https://trsitamskull.github.io/Lokus/rpm\nenabled = 0\n",
        )
        .expect("escribir repo deshabilitado");
        assert!(!repo_fedora_configurado_en(&deshabilitado));

        let ajeno = base.join("ajeno.repo");
        std::fs::write(&ajeno, "[otro]\nbaseurl=https://example.com/rpm\nenabled=1\n")
            .expect("escribir repo ajeno");
        assert!(!repo_fedora_configurado_en(&ajeno));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn test_validar_url_release_oficial() {
        assert_eq!(
            validar_url_release_oficial(" https://github.com/Trsitamskull/Lokus/releases/tag/v6.2.0 ")
                .as_deref(),
            Ok("https://github.com/Trsitamskull/Lokus/releases/tag/v6.2.0")
        );
        assert!(validar_url_release_oficial("https://evil.example.com/Trsitamskull/Lokus").is_err());
        assert!(validar_url_release_oficial("https://github.com/Trsitamskull/Lokus/a b").is_err());
        assert!(validar_url_release_oficial("https://github.com/Trsitamskull/Lokus/'test'").is_err());
    }

    #[test]
    fn test_validar_solicitud_descarga_apk_bloquea_url_traversal_y_sha_invalido() {
        let sha_ok = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90";
        let url_ok = "https://github.com/Trsitamskull/Lokus/releases/download/v6.2.0/Lokus_6.2.0_android_arm64.apk";

        assert!(validar_solicitud_descarga_apk(
            "https://evil.example.com/Lokus.apk",
            "Lokus.apk",
            sha_ok
        )
        .is_err());
        assert!(validar_solicitud_descarga_apk(
            "https://github.com/Trsitamskull/Lokus/releases/download/../../../../otro/repo/releases/download/v1/payload.apk",
            "payload.apk",
            sha_ok
        )
        .is_err());
        assert!(validar_solicitud_descarga_apk(
            "https://github.com/Trsitamskull/Lokus/releases/download/%2e%2e/otro/Lokus.apk",
            "Lokus.apk",
            sha_ok
        )
        .is_err());
        assert!(validar_solicitud_descarga_apk(
            &format!("{}?token=abc", url_ok),
            "Lokus.apk",
            sha_ok
        )
        .is_err());
        assert!(validar_solicitud_descarga_apk(
            "https://user@github.com/Trsitamskull/Lokus/releases/download/v6.2.0/Lokus.apk",
            "Lokus.apk",
            sha_ok
        )
        .is_err());
        assert!(validar_solicitud_descarga_apk(url_ok, "../Lokus.apk", sha_ok).is_err());
        assert!(validar_solicitud_descarga_apk(url_ok, "a/b.apk", sha_ok).is_err());
        assert!(validar_solicitud_descarga_apk(url_ok, "Lokus.exe", sha_ok).is_err());
        assert!(validar_solicitud_descarga_apk(url_ok, "Lokus.apk", "").is_err());
        assert!(validar_solicitud_descarga_apk(url_ok, "Lokus.apk", "abc").is_err());

        let (u, n, s) = validar_solicitud_descarga_apk(
            url_ok,
            "Lokus_6.2.0_android_arm64.apk",
            &sha_ok.to_ascii_uppercase(),
        )
        .expect("solicitud válida debe aprobar");
        assert_eq!(u, url_ok);
        assert_eq!(n, "Lokus_6.2.0_android_arm64.apk");
        assert_eq!(s, sha_ok);
    }

    #[test]
    fn test_guardar_apk_verificado_verifica_sha256_y_limpia_apks_previos() {
        let carpeta = std::env::temp_dir().join(format!(
            "lokus_test_apk_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&carpeta).expect("crear carpeta updates");

        let viejo = carpeta.join("Lokus_6.1.0_android_arm64.apk");
        std::fs::write(&viejo, b"viejo").expect("escribir apk previo");

        let contenido = b"contenido-apk-simulado";
        let sha_real = crate::ingesta::sha256_hex(contenido);
        let sha_malo = "0".repeat(64);

        let err = guardar_apk_verificado_en(
            &carpeta,
            "Lokus_6.2.0_android_arm64.apk",
            contenido,
            &sha_malo,
        )
        .expect_err("hash incorrecto debe fallar");
        assert!(err.contains("SHA-256"), "{}", err);
        assert!(!carpeta.join("Lokus_6.2.0_android_arm64.apk").exists());
        assert!(viejo.exists(), "no debe limpiar previos si falla el hash");

        let guardado = guardar_apk_verificado_en(
            &carpeta,
            "Lokus_6.2.0_android_arm64.apk",
            contenido,
            &sha_real,
        )
        .expect("hash correcto debe guardar");
        assert!(guardado.exists());
        assert!(!viejo.exists(), "apk previo obsoleto debe limpiarse");

        let _ = std::fs::remove_dir_all(&carpeta);
    }
}
