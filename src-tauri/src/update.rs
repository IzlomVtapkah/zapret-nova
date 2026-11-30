//! Self-update: checks the public GitHub releases and installs the new build.

use serde::Serialize;
use std::path::{Path, PathBuf};

use crate::paths;

const REPO: &str = "IzlomVtapkah/zapret-nova";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppRelease {
    pub version: String,
    pub name: String,
    pub url: String,
    pub size: u64,
    pub notes: String,
    pub published: String,
    pub current: String,
    pub available: bool,
    /// `sha256:<hex>` from the GitHub API when available.
    pub digest: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviousRelease {
    pub version: String,
    pub name: String,
    pub url: String,
    pub size: u64,
    pub digest: Option<String>,
}

/// Hex SHA-256 of the given bytes.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

/// Verifies downloaded bytes against a GitHub `digest` string such as
/// `sha256:abc…`. A missing digest is accepted (older releases have none).
pub fn verify_digest(bytes: &[u8], digest: Option<&str>) -> Result<(), String> {
    let Some(raw) = digest else {
        return Ok(());
    };
    let expected = raw
        .trim()
        .strip_prefix("sha256:")
        .unwrap_or(raw.trim())
        .to_ascii_lowercase();
    if expected.is_empty() {
        return Ok(());
    }
    let actual = sha256_hex(bytes);
    if actual == expected {
        Ok(())
    } else {
        Err("Скачанный файл повреждён: контрольная сумма не совпала".into())
    }
}

/// Reads the `digest` field of a GitHub release asset.
fn asset_digest(asset: &serde_json::Value) -> Option<String> {
    asset
        .get("digest")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn version_parts(v: &str) -> Vec<u64> {
    v.trim()
        .trim_start_matches(['v', 'V'])
        .split('.')
        .map(|p| {
            p.chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
        })
        .map(|p| p.parse::<u64>().unwrap_or(0))
        .collect()
}

fn is_newer(latest: &str, current: &str) -> bool {
    let a = version_parts(latest);
    let b = version_parts(current);
    for i in 0..a.len().max(b.len()) {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return x > y;
        }
    }
    false
}

/// Shared with the engine updater so both compare versions the same way.
pub(crate) fn is_newer_version(latest: &str, current: &str) -> bool {
    is_newer(latest, current)
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("zapret-nova-updater")
        .timeout(std::time::Duration::from_secs(25))
        .build()
        .map_err(|e| e.to_string())
}

/// Where the NSIS installer puts a per-user install.
fn install_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join("Zapret Nova")
}

/// True when the running exe lives in the installer's own folder. A copy
/// anywhere else (USB stick, dev build, custom folder) is replaced in place
/// instead of being handed to the installer.
pub fn installed_build() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .map(|dir| dir == install_dir())
        .unwrap_or(false)
}

fn asset_name(asset: &serde_json::Value) -> String {
    asset
        .get("name")
        .and_then(|n| n.as_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// Which file this build should download: the NSIS installer for a normal
/// install, the portable executable for a copy running from anywhere else.
fn pick_asset(assets: &[serde_json::Value]) -> Option<(String, String, u64, Option<String>)> {
    let pick = if installed_build() {
        assets
            .iter()
            .find(|a| asset_name(a).ends_with("-setup.exe"))
    } else {
        assets
            .iter()
            .find(|a| asset_name(a).ends_with("_portable.exe"))
            .or_else(|| assets.iter().find(|a| asset_name(a).ends_with("-portable.exe")))
    }
    .or_else(|| {
        assets
            .iter()
            .find(|a| asset_name(a).ends_with("-setup.exe"))
    });

    pick.map(|asset| {
        (
            asset
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("Zapret.Nova-setup.exe")
                .to_string(),
            asset
                .get("browser_download_url")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            asset.get("size").and_then(|v| v.as_u64()).unwrap_or(0),
            asset_digest(asset),
        )
    })
}

pub async fn check() -> Result<AppRelease, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let value: serde_json::Value = client()?
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Не удалось проверить обновления: {e}"))?
        .json()
        .await
        .map_err(|e| e.to_string())?;

    let version = value
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .trim_start_matches('v')
        .to_string();
    if version.is_empty() {
        return Err("В релизе нет тега версии".into());
    }

    let current = env!("CARGO_PKG_VERSION").to_string();
    let assets = value
        .get("assets")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let (name, url, size, digest) = pick_asset(&assets).ok_or("В релизе нет файла для обновления")?;

    Ok(AppRelease {
        available: is_newer(&version, &current),
        version: version.clone(),
        name,
        url,
        size,
        notes: value
            .get("body")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        published: value
            .get("published_at")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        current,
        digest,
    })
}

/// Returns the newest release that is older than the running build, so the
/// user can go back one step. Uses the same asset choice as `check`.
pub async fn previous() -> Result<Option<PreviousRelease>, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases?per_page=50");
    let value: serde_json::Value = client()?
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Не удалось получить список версий: {e}"))?
        .json()
        .await
        .map_err(|e| e.to_string())?;

    let current = env!("CARGO_PKG_VERSION").to_string();
    let mut best: Option<(String, PreviousRelease)> = None;
    for release in value.as_array().cloned().unwrap_or_default() {
        let tag = release
            .get("tag_name")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .trim_start_matches('v')
            .to_string();
        if tag.is_empty() || !is_newer(&current, &tag) {
            continue;
        }
        let assets = release
            .get("assets")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let Some((name, url, size, digest)) = pick_asset(&assets) else {
            continue;
        };
        let candidate = PreviousRelease {
            version: tag.clone(),
            name,
            url,
            size,
            digest,
        };
        let better = match &best {
            Some((best_tag, _)) => is_newer(&tag, best_tag),
            None => true,
        };
        if better {
            best = Some((tag, candidate));
        }
    }
    Ok(best.map(|(_, release)| release))
}

pub async fn download(url: &str, name: &str, digest: Option<&str>) -> Result<PathBuf, String> {
    if !url.starts_with("https://github.com/")
        && !url.starts_with("https://objects.githubusercontent.com/")
    {
        return Err("Недопустимый адрес загрузки".into());
    }
    let resp = client()?
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Не удалось скачать обновление: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Сервер вернул {}", resp.status()));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Загрузка оборвалась: {e}"))?;
    if bytes.is_empty() {
        return Err("Скачанный файл пуст".into());
    }
    verify_digest(&bytes, digest)?;
    let file_name = Path::new(name)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "zapret-nova-setup.exe".into());
    let dest = paths::tmp_dir().join(file_name);
    let _ = std::fs::remove_file(&dest);
    std::fs::write(&dest, &bytes).map_err(|e| format!("Не удалось сохранить файл: {e}"))?;
    Ok(dest)
}

/// Waits until no zapret-nova.exe is left, then runs the installer.
///
/// Both parts matter. cmd is given a batch file instead of a quoted command
/// string: `cmd /c "ping ... & start "" "C:\a b\x.exe""` is mangled by cmd's
/// quote rules and dies with "access denied", which is why the built-in
/// updater used to close the app without installing anything. And the wait is
/// needed because the NSIS installer asks the Restart Manager to close the
/// running app: it cannot close an elevated process (our `--host` helper), and
/// in silent mode it then aborts without touching a single file.
const WAIT: &str = "@echo off\r\n\
setlocal\r\n\
echo update: waiting for zapret-nova.exe > \"%ZN_LOG%\"\r\n\
set /a n=0\r\n\
:wait\r\n\
tasklist /FI \"IMAGENAME eq zapret-nova.exe\" /NH | find /I \"zapret-nova.exe\">nul\r\n\
if errorlevel 1 goto run\r\n\
set /a n+=1\r\n\
if %n% GEQ 45 goto force\r\n\
ping -n 2 127.0.0.1>nul\r\n\
goto wait\r\n\
:force\r\n\
echo update: forcing leftover processes to close >> \"%ZN_LOG%\"\r\n\
taskkill /IM zapret-nova.exe /F >nul 2>&1\r\n\
echo update: taskkill exit %errorlevel% >> \"%ZN_LOG%\"\r\n\
ping -n 3 127.0.0.1>nul\r\n\
:run\r\n";

const SETUP_TAIL: &str = "echo update: running installer >> \"%ZN_LOG%\"\r\n\
start \"\" /wait \"%ZN_SETUP%\" /S /NS /R\r\n\
echo update: installer exit %errorlevel% >> \"%ZN_LOG%\"\r\n";

const SWAP_TAIL: &str = "echo update: replacing %ZN_TARGET% >> \"%ZN_LOG%\"\r\n\
copy /y \"%ZN_SETUP%\" \"%ZN_TARGET%\" >> \"%ZN_LOG%\" 2>&1\r\n\
echo update: copy exit %errorlevel% >> \"%ZN_LOG%\"\r\n\
start \"\" \"%ZN_TARGET%\"\r\n";

/// Launches the downloaded file after this process exits. `setup` selects
/// between the NSIS installer and an in-place copy of the portable build.
pub fn run_update(path: &Path, setup: bool) -> Result<(), String> {
    let dir = paths::tmp_dir();
    let script = dir.join("zapret-update.cmd");
    let _ = std::fs::remove_file(&script);
    let body = format!("{WAIT}{}", if setup { SETUP_TAIL } else { SWAP_TAIL });
    std::fs::write(&script, body).map_err(|e| format!("Не удалось подготовить обновление: {e}"))?;

    let mut cmd = std::process::Command::new("cmd");
    // Run the batch file by name from its own folder: no quotes, no parsing
    // surprises. Paths travel as environment variables, which survive Unicode.
    cmd.current_dir(&dir)
        .args(["/c", "zapret-update.cmd"])
        .env("ZN_SETUP", path)
        .env("ZN_LOG", paths::logs_dir().join("update.log"))
        .env(
            "ZN_TARGET",
            std::env::current_exe().unwrap_or_else(|_| PathBuf::from("zapret-nova.exe")),
        )
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.spawn()
        .map_err(|e| format!("Не удалось запустить обновление: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(is_newer("0.2.0", "0.1.0"));
        assert!(is_newer("v0.10.0", "0.9.9"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.1.9", "0.2.0"));
    }

    #[test]
    fn parses_suffixes() {
        assert_eq!(version_parts("v1.2.3-beta"), vec![1, 2, 3]);
    }

    #[test]
    fn update_script_is_plain_ascii() {
        // cmd reads batch files in the OEM code page, so a stray non-ASCII
        // character would corrupt the script on some systems.
        let body = format!("{WAIT}{SETUP_TAIL}{SWAP_TAIL}");
        assert!(body.is_ascii(), "update script must stay ASCII");
        assert!(body.contains("taskkill /IM zapret-nova.exe /F"));
        assert!(SETUP_TAIL.contains("/S /NS /R"));
    }

    #[test]
    fn digest_is_checked() {
        // Known SHA-256 of "abc".
        let h = sha256_hex(b"abc");
        assert_eq!(
            h,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(verify_digest(b"abc", Some(&format!("sha256:{h}"))).is_ok());
        assert!(verify_digest(b"abc", None).is_ok());
        assert!(verify_digest(b"abc", Some("sha256:0000")).is_err());
    }
}
