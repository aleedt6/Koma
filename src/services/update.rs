//! Actualizaciones automáticas desde GitHub Releases.
//!
//! - `fetch_latest_release` + `evaluate_release`: consulta la última release pública y decide
//!   si contiene una versión estable más nueva con instalador `Koma-Setup-<versión>.exe` y su
//!   suma SHA-256 (`Koma-Setup-<versión>.exe.sha256`).
//! - `download_installer`: descarga el instalador en streaming, lo verifica con SHA-256 y lo
//!   deja listo en disco. Nunca se ejecuta nada sin verificar antes la suma.
//! - `launch_installer`: lanza el instalador de Inno Setup en modo silencioso; la aplicación se
//!   cierra y el instalador la vuelve a abrir al terminar.

use crate::core::errors::{PResult, ProviderError};
use crate::services::network::HttpClient;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::AsyncWriteExt;

/// Última release publicada (API pública de GitHub, repositorio `aleedt6/Koma`).
pub const LATEST_RELEASE_URL: &str = "https://api.github.com/repos/aleedt6/Koma/releases/latest";

/// Versión `MAJOR.MINOR.PATCH` (se ignoran sufijos `-pre`/`+build`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl Version {
    pub fn parse(raw: &str) -> Option<Self> {
        let s = raw.trim().trim_start_matches(['v', 'V']);
        let core = s.split(['-', '+']).next().unwrap_or(s);
        let mut parts = core.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        let patch = parts.next().unwrap_or("0").parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
        })
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReleaseAsset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub assets: Vec<ReleaseAsset>,
}

/// Actualización disponible, con el instalador y su suma de verificación ya localizados.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: Version,
    pub installer_name: String,
    pub installer_url: String,
    pub installer_size: u64,
    pub checksum_url: String,
}

/// Evalúa la última release frente a la versión instalada.
///
/// - `Ok(None)`: no hay nada más nuevo (o la release es borrador/preliminar).
/// - `Ok(Some(info))`: hay una versión estable más nueva con instalador y `.sha256`.
/// - `Err(msg)`: hay una versión más nueva pero no se puede instalar de forma verificable.
pub fn evaluate_release(release: &Release, current: &str) -> Result<Option<UpdateInfo>, String> {
    if release.draft || release.prerelease {
        return Ok(None);
    }
    let Some(latest) = Version::parse(&release.tag_name) else {
        return Err("La última versión publicada no es válida.".to_string());
    };
    let Some(current_v) = Version::parse(current) else {
        return Err("La versión instalada no es válida.".to_string());
    };
    if latest <= current_v {
        return Ok(None);
    }
    let version_str = latest.to_string();
    let expected_name = format!("Koma-Setup-{version_str}.exe");
    let Some(installer) = release
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(&expected_name))
        .or_else(|| {
            release
                .assets
                .iter()
                .find(|a| a.name.starts_with("Koma-Setup-") && a.name.ends_with(".exe"))
        })
    else {
        return Err(format!(
            "La versión {version_str} no incluye un instalador."
        ));
    };
    let checksum_name = format!("{}.sha256", installer.name);
    let Some(checksum) = release
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(&checksum_name))
    else {
        return Err(format!(
            "La versión {version_str} no incluye la suma de verificación."
        ));
    };
    Ok(Some(UpdateInfo {
        version: latest,
        installer_name: installer.name.clone(),
        installer_url: installer.browser_download_url.clone(),
        installer_size: installer.size,
        checksum_url: checksum.browser_download_url.clone(),
    }))
}

/// Extrae el hash SHA-256 (64 dígitos hexadecimales) de un archivo de checksum estilo
/// `sha256sum` (`<hex>  <nombre>` o solo `<hex>`).
pub fn parse_sha256_text(text: &str) -> Option<String> {
    let token = text.split_whitespace().next()?;
    if token.len() == 64 && token.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(token.to_ascii_lowercase())
    } else {
        None
    }
}

/// SHA-256 en hexadecimal minúscula de un archivo.
pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    Ok(out)
}

/// Consulta la última release publicada en GitHub.
pub async fn fetch_latest_release(http: &HttpClient) -> PResult<Release> {
    let text = http
        .get_text(
            LATEST_RELEASE_URL,
            &[
                ("Accept", "application/vnd.github+json"),
                ("X-GitHub-Api-Version", "2022-11-28"),
            ],
        )
        .await?;
    serde_json::from_str(&text).map_err(|e| ProviderError::Parse(e.to_string()))
}

/// Mensaje breve y en español para un fallo de comprobación de actualizaciones.
pub fn describe_check_error(err: &ProviderError) -> String {
    match err {
        ProviderError::Network(_) | ProviderError::Timeout => {
            "No se pudo conectar con GitHub. Comprueba la conexión e inténtalo de nuevo.".into()
        }
        ProviderError::NotFound { .. } => {
            "Todavía no hay ninguna versión publicada en GitHub.".into()
        }
        ProviderError::Parse(_) => "La respuesta de GitHub no tiene el formato esperado.".into(),
        ProviderError::Api { status, .. } => {
            format!("GitHub respondió con un error ({status}). Inténtalo de nuevo más tarde.")
        }
        other => format!("No se pudo comprobar la actualización: {other}"),
    }
}

/// Descarga el instalador en `dest_dir`, comprueba su SHA-256 contra el `.sha256` publicado y
/// devuelve la ruta final. El archivo se escribe primero como `.part` y solo se renombra tras
/// verificar la suma.
pub async fn download_installer(
    http: &HttpClient,
    info: &UpdateInfo,
    dest_dir: &Path,
    progress: impl Fn(u64, u64) + Send,
) -> Result<PathBuf, String> {
    tokio::fs::create_dir_all(dest_dir).await.map_err(|e| {
        tracing::error!("actualización: no se pudo crear la carpeta: {e}");
        "No se pudo preparar la actualización.".to_string()
    })?;

    // 1) Suma esperada.
    let checksum_text = http
        .get_text(&info.checksum_url, &[("Accept", "text/plain")])
        .await
        .map_err(|e| format!("No se pudo descargar la verificación de la actualización. {e}"))?;
    let expected = parse_sha256_text(&checksum_text)
        .ok_or_else(|| "La suma de verificación publicada no es válida.".to_string())?;

    // 2) Descarga en streaming.
    let final_path = dest_dir.join(&info.installer_name);
    let part_path = dest_dir.join(format!("{}.part", info.installer_name));
    let _ = tokio::fs::remove_file(&part_path).await;
    let resp = http
        .raw()
        .get(&info.installer_url)
        .header("Accept", "application/octet-stream")
        .timeout(Duration::from_secs(900))
        .send()
        .await
        .map_err(|e| {
            tracing::error!("actualización: fallo al descargar el instalador: {e}");
            "No se pudo descargar la actualización. Comprueba tu conexión e inténtalo de nuevo."
                .to_string()
        })?;
    if !resp.status().is_success() {
        tracing::error!("actualización: descarga HTTP {}", resp.status().as_u16());
        return Err("No se pudo descargar la actualización. Inténtalo de nuevo.".to_string());
    }
    let total = resp.content_length().unwrap_or(info.installer_size);
    {
        let mut file = tokio::fs::File::create(&part_path).await.map_err(|e| {
            tracing::error!("actualización: no se pudo crear el archivo: {e}");
            "No se pudo guardar la actualización.".to_string()
        })?;
        let mut resp = resp;
        let mut done: u64 = 0;
        let mut last_report: u64 = 0;
        while let Some(chunk) = resp.chunk().await.map_err(|e| {
            tracing::error!("actualización: descarga interrumpida: {e}");
            "Se interrumpió la descarga. Inténtalo de nuevo.".to_string()
        })? {
            file.write_all(&chunk).await.map_err(|e| {
                tracing::error!("actualización: no se pudo escribir el instalador: {e}");
                "No se pudo guardar la actualización.".to_string()
            })?;
            done += chunk.len() as u64;
            if done - last_report >= 256 * 1024 || done == total {
                last_report = done;
                progress(done, total);
            }
        }
        file.flush().await.map_err(|e| {
            tracing::error!("actualización: no se pudo guardar el instalador: {e}");
            "No se pudo guardar la actualización.".to_string()
        })?;
        progress(done.max(total), total.max(done));
    }

    // 3) Verificación SHA-256 (fuera del hilo de la UI).
    let part_for_hash = part_path.clone();
    let actual = tokio::task::spawn_blocking(move || sha256_file(&part_for_hash))
        .await
        .map_err(|e| {
            tracing::error!("actualización: fallo al verificar el instalador: {e}");
            "No se pudo verificar el instalador.".to_string()
        })?
        .map_err(|e| {
            tracing::error!("actualización: no se pudo leer el instalador: {e}");
            "No se pudo verificar el instalador.".to_string()
        })?;
    if actual != expected {
        let _ = tokio::fs::remove_file(&part_path).await;
        return Err(
            "El instalador descargado no es válido y se ha descartado. Inténtalo de nuevo."
                .to_string(),
        );
    }
    tokio::fs::rename(&part_path, &final_path)
        .await
        .map_err(|e| {
            tracing::error!("actualización: no se pudo preparar el instalador: {e}");
            "No se pudo preparar el instalador.".to_string()
        })?;
    Ok(final_path)
}

/// Lanza el instalador de Inno Setup en modo silencioso y desacoplado de esta aplicación.
pub fn launch_installer(path: &Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP: el instalador sobrevive al cierre de Koma.
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    let mut cmd = std::process::Command::new(path);
    cmd.args([
        "/VERYSILENT",
        "/SUPPRESSMSGBOXES",
        "/NORESTART",
        "/CLOSEAPPLICATIONS",
        "/RESTARTAPPLICATIONS",
    ]);
    #[cfg(windows)]
    cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    cmd.spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(name: &str, url: &str) -> ReleaseAsset {
        ReleaseAsset {
            name: name.into(),
            browser_download_url: url.into(),
            size: 123,
        }
    }

    fn release(tag: &str, assets: Vec<ReleaseAsset>) -> Release {
        Release {
            tag_name: tag.into(),
            draft: false,
            prerelease: false,
            assets,
        }
    }

    #[test]
    fn versiones_se_comparan_y_normalizan() {
        assert_eq!(
            Version::parse("v1.2.3"),
            Some(Version {
                major: 1,
                minor: 2,
                patch: 3
            })
        );
        assert_eq!(
            Version::parse("1.0"),
            Some(Version {
                major: 1,
                minor: 0,
                patch: 0
            })
        );
        assert_eq!(
            Version::parse("2.0.0-beta.1"),
            Some(Version {
                major: 2,
                minor: 0,
                patch: 0
            })
        );
        assert_eq!(Version::parse("abc"), None);
        assert!(Version::parse("1.0.1").unwrap() > Version::parse("1.0.0").unwrap());
        assert!(Version::parse("1.10.0").unwrap() > Version::parse("1.9.9").unwrap());
        assert_eq!(Version::parse("v1.2.3").unwrap().to_string(), "1.2.3");
    }

    #[test]
    fn evalua_release_con_instalador_y_checksum() {
        let rel = release(
            "v1.2.0",
            vec![
                asset("Koma-1.2.0-portable.zip", "https://example.com/p.zip"),
                asset("Koma-Setup-1.2.0.exe", "https://example.com/setup.exe"),
                asset(
                    "Koma-Setup-1.2.0.exe.sha256",
                    "https://example.com/setup.sha256",
                ),
            ],
        );
        // Misma versión instalada: no hay actualización.
        assert_eq!(evaluate_release(&rel, "1.2.0"), Ok(None));
        // Versión más nueva disponible.
        let info = evaluate_release(&rel, "1.0.0")
            .unwrap()
            .expect("actualización");
        assert_eq!(info.version.to_string(), "1.2.0");
        assert_eq!(info.installer_name, "Koma-Setup-1.2.0.exe");
        assert_eq!(info.installer_url, "https://example.com/setup.exe");
        assert_eq!(info.checksum_url, "https://example.com/setup.sha256");
    }

    #[test]
    fn rechaza_releases_sin_instalador_o_sin_checksum() {
        let sin_checksum = release("v2.0.0", vec![asset("Koma-Setup-2.0.0.exe", "u")]);
        assert!(evaluate_release(&sin_checksum, "1.0.0")
            .unwrap_err()
            .contains("suma"));
        let sin_instalador = release("v2.0.0", vec![asset("Koma-2.0.0-portable.zip", "u")]);
        assert!(evaluate_release(&sin_instalador, "1.0.0")
            .unwrap_err()
            .contains("instalador"));
        let mut borrador = release(
            "v2.0.0",
            vec![
                asset("Koma-Setup-2.0.0.exe", "u"),
                asset("Koma-Setup-2.0.0.exe.sha256", "c"),
            ],
        );
        borrador.draft = true;
        assert_eq!(evaluate_release(&borrador, "1.0.0"), Ok(None));
        borrador.draft = false;
        borrador.prerelease = true;
        assert_eq!(evaluate_release(&borrador, "1.0.0"), Ok(None));
    }

    #[test]
    fn parsea_y_verifica_sha256() {
        let hex = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        assert_eq!(
            parse_sha256_text(&format!("{hex}  Koma-Setup-1.0.0.exe\n")),
            Some(hex.into())
        );
        assert_eq!(parse_sha256_text(hex), Some(hex.into()));
        assert_eq!(parse_sha256_text("no-es-un-hash"), None);
        let dir = std::env::temp_dir().join(format!("koma-update-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("abc.txt");
        std::fs::write(&f, b"abc").unwrap();
        assert_eq!(
            sha256_file(&f).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
