//! Telegram proxy: MTProto over WebSocket via the official TgWsProxy build.
//!
//! Upstream ships a tray GUI binary, so it is treated as a managed component:
//! an isolated portable profile (`--portable`), silent first run, tracked
//! lifetime, and its log surfaced in the Telegram tab.

use serde::Serialize;
use std::io::{Read, Seek, SeekFrom};
use std::net::{SocketAddr, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};
use log::info;

use crate::config::{valid_secret, Config};
use crate::paths;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const API: &str = "https://api.github.com/repos/Flowseal/tg-ws-proxy/releases/latest";
const ASSET: &str = "TgWsProxy_windows.exe";
const IMAGE: &str = "TgWsProxy.exe";

static CHILD: Mutex<Option<Child>> = Mutex::new(None);
static STARTED: Mutex<Option<u64>> = Mutex::new(None);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TgStatus {
    pub installed: bool,
    pub running: bool,
    pub listening: bool,
    pub pid: Option<u32>,
    pub port: u16,
    pub secret: String,
    pub link: String,
    pub version: Option<String>,
    pub log_path: String,
    pub since: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TgRelease {
    pub version: String,
    pub url: String,
    pub size: u64,
    pub published: String,
    #[serde(default)]
    pub digest: Option<String>,
}

fn exe() -> PathBuf {
    paths::tgproxy_dir().join(IMAGE)
}

fn profile() -> PathBuf {
    paths::tgproxy_dir().join("TgWsProxy_data")
}

fn config_file() -> PathBuf {
    profile().join("config.json")
}

fn log_file() -> PathBuf {
    profile().join("proxy.log")
}

fn version_file() -> PathBuf {
    paths::tgproxy_dir().join(".version")
}

/// The executable replaced by the last update, kept for rollback.
fn prev_exe() -> PathBuf {
    paths::tgproxy_dir().join("TgWsProxy.prev.exe")
}

fn prev_version_file() -> PathBuf {
    paths::tgproxy_dir().join(".version.prev")
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn link(cfg: &Config) -> String {
    format!(
        "tg://proxy?server=127.0.0.1&port={}&secret=dd{}",
        cfg.tg_port, cfg.tg_secret
    )
}

fn is_listening(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok()
}

fn tasklist_pid(image: &str) -> Option<u32> {
    let out = Command::new("tasklist")
        .args(["/FI", &format!("IMAGENAME eq {image}"), "/FO", "CSV", "/NH"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        let cols: Vec<&str> = line.split("\",\"").collect();
        if cols.len() > 1 {
            let pid = cols[1].trim_matches('"').trim();
            if let Ok(pid) = pid.parse::<u32>() {
                return Some(pid);
            }
        }
    }
    None
}

pub fn status(cfg: &Config) -> TgStatus {
    let pid = tasklist_pid(IMAGE);
    TgStatus {
        installed: exe().is_file(),
        running: pid.is_some(),
        listening: is_listening(cfg.tg_port),
        pid,
        port: cfg.tg_port,
        secret: cfg.tg_secret.clone(),
        link: link(cfg),
        version: std::fs::read_to_string(version_file())
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        log_path: log_file().to_string_lossy().to_string(),
        since: *STARTED.lock().unwrap(),
    }
}

/// Last `n` lines of the upstream log (reads at most the tail of the file).
pub fn tail(n: usize) -> Vec<String> {
    let Ok(mut f) = std::fs::File::open(log_file()) else {
        return Vec::new();
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let from = len.saturating_sub(96 * 1024);
    if from > 0 {
        let _ = f.seek(SeekFrom::Start(from));
    }
    let mut buf = Vec::new();
    let _ = f.take(96 * 1024).read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf);
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let start = lines.len().saturating_sub(n);
    lines[start..].iter().map(|s| s.to_string()).collect()
}

fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent("ZapretNova/0.1 (+https://github.com/Flowseal/tg-ws-proxy)")
        .timeout(Duration::from_secs(180))
        .build()
        .unwrap_or_default()
}

pub async fn fetch_latest() -> Result<TgRelease, String> {
    let value: serde_json::Value = http()
        .get(API)
        .send()
        .await
        .map_err(|e| format!("Нет связи с GitHub: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Некорректный ответ GitHub: {e}"))?;
    let version = value
        .get("tag_name")
        .and_then(|v| v.as_str())
        .ok_or("В релизе нет тега")?
        .trim()
        .trim_start_matches('v')
        .to_string();
    let asset = value
        .get("assets")
        .and_then(|v| v.as_array())
        .and_then(|arr| {
            arr.iter()
                .find(|a| a.get("name").and_then(|n| n.as_str()) == Some(ASSET))
        })
        .ok_or(format!("В релизе нет {ASSET}"))?;
    Ok(TgRelease {
        version,
        url: asset
            .get("browser_download_url")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        size: asset.get("size").and_then(|v| v.as_u64()).unwrap_or(0),
        published: asset
            .get("updated_at")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        digest: asset
            .get("digest")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
    })
}

fn emit(app: Option<&AppHandle>, stage: &str, detail: &str) {
    if let Some(app) = app {
        let _ = app.emit(
            "tg-progress",
            serde_json::json!({ "stage": stage, "detail": detail }),
        );
    }
}

pub async fn install(app: Option<&AppHandle>) -> Result<TgRelease, String> {
    let rel = fetch_latest().await?;
    emit(app, "download", &rel.version);
    let resp = http()
        .get(&rel.url)
        .send()
        .await
        .map_err(|e| format!("Не удалось скачать прокси: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub вернул код {}", resp.status()));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Ошибка загрузки: {e}"))?;
    if bytes.len() < 1_000_000 {
        return Err("Загруженный файл повреждён".into());
    }
    crate::update::verify_digest(&bytes, rel.digest.as_deref())?;
    emit(app, "install", "распаковка");
    stop();
    let dest = exe();
    let tmp = paths::tmp_dir().join(IMAGE);
    std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
    if dest.exists() {
        // Keep the file we are about to replace so the user can roll back.
        if std::fs::copy(&dest, prev_exe()).is_ok() {
            if let Some(v) = std::fs::read_to_string(version_file())
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
            {
                let _ = std::fs::write(prev_version_file(), v);
            }
        }
        let _ = std::fs::remove_file(&dest);
    }
    std::fs::rename(&tmp, &dest).map_err(|e| format!("Не удалось установить прокси: {e}"))?;
    std::fs::write(version_file(), &rel.version).map_err(|e| e.to_string())?;
    emit(app, "done", &rel.version);
    Ok(rel)
}

pub fn rollback_available() -> bool {
    prev_exe().is_file()
}

pub fn previous_version() -> Option<String> {
    std::fs::read_to_string(prev_version_file())
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Swaps the component back to the build it had before the last update.
pub async fn rollback(app: Option<&AppHandle>) -> Result<String, String> {
    if !rollback_available() {
        return Err("Предыдущая версия компонента недоступна".into());
    }
    emit(app, "install", "возврат к предыдущей версии");
    stop();
    let dest = exe();
    let prev = prev_exe();
    let swap = paths::tgproxy_dir().join("TgWsProxy.swap.exe");
    let _ = std::fs::remove_file(&swap);

    if dest.exists() {
        std::fs::copy(&dest, &swap).map_err(|e| format!("Не удалось сохранить текущую версию: {e}"))?;
    }
    std::fs::copy(&prev, &dest).map_err(|e| format!("Не удалось вернуть компонент: {e}"))?;
    if swap.exists() {
        let _ = std::fs::rename(&swap, &prev);
    } else {
        let _ = std::fs::remove_file(&prev);
    }

    let current = std::fs::read_to_string(version_file()).ok();
    let old = std::fs::read_to_string(prev_version_file()).ok();
    if let Some(old) = old.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let _ = std::fs::write(version_file(), old);
    }
    if let Some(cur) = current.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let _ = std::fs::write(prev_version_file(), cur);
    }

    let version = std::fs::read_to_string(version_file())
        .ok()
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    emit(app, "done", &version);
    Ok(version)
}

/// Merges our keys into the upstream config, keeping everything else intact.
fn write_config(cfg: &Config) -> Result<(), String> {
    std::fs::create_dir_all(profile()).map_err(|e| e.to_string())?;
    let mut obj = std::fs::read_to_string(config_file())
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let secret = if valid_secret(&cfg.tg_secret) {
        cfg.tg_secret.clone()
    } else {
        crate::config::random_secret()
    };
    obj.insert("host".into(), serde_json::json!("127.0.0.1"));
    obj.insert("port".into(), serde_json::json!(cfg.tg_port));
    obj.insert("secret".into(), serde_json::json!(secret));
    obj.insert("autostart".into(), serde_json::json!(false));
    obj.insert("check_updates".into(), serde_json::json!(false));
    let text = serde_json::to_string_pretty(&serde_json::Value::Object(obj))
        .map_err(|e| e.to_string())?;
    std::fs::write(config_file(), text).map_err(|e| e.to_string())?;
    // Suppress the upstream first-run and IPv6 notice windows.
    let _ = std::fs::write(profile().join(".first_run_done_mtproto"), "");
    let _ = std::fs::write(profile().join(".ipv6_warned"), "");
    Ok(())
}

pub fn stop() {
    info!("Stopping Telegram proxy");
    if let Some(mut child) = CHILD.lock().unwrap().take() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let _ = Command::new("taskkill")
        .args(["/IM", IMAGE, "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    *STARTED.lock().unwrap() = None;
}

pub async fn start(cfg: &Config) -> Result<TgStatus, String> {
    if !exe().is_file() {
        return Err("Компонент TgWsProxy не установлен".into());
    }
    let ours = tasklist_pid(IMAGE).is_some();
    if ours {
        // Already running: give it a moment to bind before restarting.
        for _ in 0..40 {
            if is_listening(cfg.tg_port) {
                return Ok(status(cfg));
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        stop();
    } else if is_listening(cfg.tg_port) {
        return Err(format!(
            "Порт {} занят другим приложением — выберите другой порт",
            cfg.tg_port
        ));
    }

    write_config(cfg)?;
    let mut command = Command::new(exe());
    command
        .arg("--portable")
        .current_dir(paths::tgproxy_dir())
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let child = command
        .spawn()
        .map_err(|e| format!("Не удалось запустить прокси: {e}"))?;
    *CHILD.lock().unwrap() = Some(child);
    *STARTED.lock().unwrap() = Some(now_secs());

    let mut exited = false;
    for _ in 0..140 {
        tokio::time::sleep(Duration::from_millis(150)).await;
        if is_listening(cfg.tg_port) {
            return Ok(status(cfg));
        }
        if let Ok(mut guard) = CHILD.lock() {
            if let Some(child) = guard.as_mut() {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    exited = true;
                }
            }
        }
        if exited {
            break;
        }
    }

    let hint = tail(1).join(" ");
    stop();
    Err(if hint.is_empty() {
        "Прокси не запустился — смотрите журнал компонента".to_string()
    } else {
        format!("Прокси не запустился: {hint}")
    })
}

pub async fn restart(cfg: &Config) -> Result<TgStatus, String> {
    stop();
    start(cfg).await
}