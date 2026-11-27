//! Self-update: checks the public GitHub releases and runs the NSIS installer.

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

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("zapret-nova-updater")
        .timeout(std::time::Duration::from_secs(25))
        .build()
        .map_err(|e| e.to_string())
}

pub async fn check() -> Result<AppRelease, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let value: serde_json::Value = client()?
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Не удалось проверить обновление: {e}"))?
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

    let pick = assets
        .iter()
        .find(|a| {
            a.get("name")
                .and_then(|n| n.as_str())
                .map(|n| n.to_ascii_lowercase().ends_with("-setup.exe"))
                .unwrap_or(false)
        })
        .or_else(|| {
            assets.iter().find(|a| {
                a.get("name")
                    .and_then(|n| n.as_str())
                    .map(|n| n.eq_ignore_ascii_case("zapret-nova.exe"))
                    .unwrap_or(false)
            })
        });

    let (name, url, size) = match pick {
        Some(asset) => (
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
        ),
        None => return Err("В релизе нет установочного файла".into()),
    };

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
    })
}

pub async fn download(url: &str, name: &str) -> Result<PathBuf, String> {
    if !url.starts_with("https://github.com/") && !url.starts_with("https://objects.githubusercontent.com/") {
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
        .map_err(|e| format!("Загрузка прервалась: {e}"))?;
    let file_name = Path::new(name)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "zapret-nova-setup.exe".into());
    let dest = paths::tmp_dir().join(file_name);
    std::fs::write(&dest, &bytes).map_err(|e| format!("Не удалось сохранить файл: {e}"))?;
    Ok(dest)
}

/// Launches the installer (silent for NSIS) after the current process exits.
pub fn run_installer(path: &Path, silent: bool) -> Result<(), String> {
    let exe = path.to_string_lossy().to_string();
    let target = format!("\"{exe}\"{}", if silent { " /S" } else { "" });
    // The installer must start after our own process exits, otherwise the
    // running exe is locked. A tiny detached cmd gives it those few seconds.
    let script = format!("ping -n 3 127.0.0.1 >nul & start \"\" {target}");
    let mut cmd = std::process::Command::new("cmd");
    cmd.args(["/c", &script])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.spawn()
        .map_err(|e| format!("Не удалось запустить установщик: {e}"))?;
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
}