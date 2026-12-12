//! Network awareness: current Wi-Fi/subnet, reachability probes and the
//! Discord cache cleanup helper.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Network {
    pub ssid: Option<String>,
    pub subnet: Option<String>,
    /// Human readable "wifi or subnet" label for the UI.
    pub label: String,
}

async fn run(exe: &str, args: &[&str]) -> Option<String> {
    let mut cmd = tokio::process::Command::new(exe);
    cmd.args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd.output().await.ok()?;
    let mut text = String::from_utf8_lossy(&out.stdout).to_string();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    Some(text)
}

fn looks_like_ipv4(token: &str) -> bool {
    let parts: Vec<&str> = token.split('.').collect();
    parts.len() == 4
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 3 && p.chars().all(|c| c.is_ascii_digit()))
}

/// Reads the active Wi-Fi name and the local /24 subnet.
pub async fn current() -> Network {
    let mut ssid = None;
    if let Some(text) = run("netsh", &["wlan", "show", "interfaces"]).await {
        for line in text.lines() {
            if line.contains("BSSID") {
                continue;
            }
            if let Some((key, value)) = line.split_once(':') {
                if key.trim().eq_ignore_ascii_case("SSID") {
                    let value = value.trim();
                    if !value.is_empty() {
                        ssid = Some(value.to_string());
                        break;
                    }
                }
            }
        }
    }

    let mut ip = None;
    if let Some(text) = run("ipconfig", &[]).await {
        for line in text.lines() {
            if !line.contains("IPv4") {
                continue;
            }
            for token in line.split_whitespace() {
                let token = token.trim_matches(|c: char| !c.is_ascii_digit() && c != '.');
                if looks_like_ipv4(token) && !token.starts_with("127.") {
                    ip = Some(token.to_string());
                    break;
                }
            }
            if ip.is_some() {
                break;
            }
        }
    }

    let subnet = ip.as_deref().and_then(|ip| {
        let parts: Vec<&str> = ip.split('.').collect();
        if parts.len() == 4 {
            Some(format!("{}.{}.{}.*", parts[0], parts[1], parts[2]))
        } else {
            None
        }
    });

    let label = ssid
        .clone()
        .or_else(|| subnet.clone())
        .unwrap_or_else(|| "—".to_string());

    Network { ssid, subnet, label }
}

/// Endpoints that DPI commonly breaks. A successful HTTPS request (status
/// below 400) proves that DNS, TCP and the TLS handshake all survive, which a
/// bare TCP connect does not: DPI resets many connections after the handshake.
const PROBES: &[&str] = &[
    "https://www.youtube.com/generate_204",
    "https://discord.com/",
    "https://www.google.com/generate_204",
    "https://www.cloudflare.com/cdn-cgi/trace",
];

pub async fn reachability() -> (usize, usize) {
    let total = PROBES.len();
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .connect_timeout(Duration::from_secs(3))
        .redirect(reqwest::redirect::Policy::limited(2))
        .no_proxy()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) ZapretNova/0.5")
        .build()
    {
        Ok(client) => client,
        Err(_) => return (0, total),
    };
    let mut tasks = Vec::with_capacity(total);
    for url in PROBES {
        let client = client.clone();
        tasks.push(tokio::spawn(async move {
            match client.get(*url).send().await {
                Ok(resp) => resp.status().as_u16() < 400,
                Err(_) => false,
            }
        }));
    }
    let mut ok = 0usize;
    for task in tasks {
        if matches!(task.await, Ok(true)) {
            ok += 1;
        }
    }
    (ok, total)
}

fn dir_size(path: &Path) -> u64 {
    let mut size = 0u64;
    let entries = match std::fs::read_dir(path) {
        Ok(e) => e,
        Err(_) => return 0,
    };
    for entry in entries.flatten() {
        match entry.metadata() {
            Ok(meta) if meta.is_file() => size += meta.len(),
            Ok(meta) if meta.is_dir() => size += dir_size(&entry.path()),
            _ => {}
        }
    }
    size
}

fn appdata() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(PathBuf::from)
}

/// Removes Discord's caches. Returns (freed bytes, removed directories).
pub fn clean_discord_cache() -> Result<(u64, u64), String> {
    let base = appdata().ok_or("Не найден каталог APPDATA")?;
    let mut freed = 0u64;
    let mut removed = 0u64;
    for channel in ["discord", "discordptb", "discordcanary", "discorddevelopment"] {
        for cache in ["Cache", "Code Cache", "GPUCache", "DawnCache", "ShaderCache", "CachedData"] {
            let path = base.join(channel).join(cache);
            if !path.is_dir() {
                continue;
            }
            let size = dir_size(&path);
            if std::fs::remove_dir_all(&path).is_ok() {
                freed += size;
                removed += 1;
            }
        }
    }
    if removed == 0 {
        return Err("Кэш Discord не найден (или Discord не установлен)".into());
    }
    Ok((freed, removed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipv4_token_check() {
        assert!(looks_like_ipv4("192.168.1.10"));
        assert!(!looks_like_ipv4("192.168.1"));
        assert!(!looks_like_ipv4("9999.1.1.1"));
        assert!(!looks_like_ipv4("hello"));
    }

    #[test]
    fn subnet_is_trimmed() {
        let ip = "10.20.30.40";
        let parts: Vec<&str> = ip.split('.').collect();
        let subnet = format!("{}.{}.{}.*", parts[0], parts[1], parts[2]);
        assert_eq!(subnet, "10.20.30.*");
    }
}