use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter};

use crate::paths;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub version: String,
    pub url: String,
    pub size: u64,
    pub published: String,
    pub notes: String,
    /// `sha256:<hex>` from the GitHub API when available.
    #[serde(default)]
    pub digest: Option<String>,
}

fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent("ZapretNova/0.1 (+https://github.com/Flowseal/zapret-discord-youtube)")
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .unwrap_or_default()
}

pub async fn fetch_latest() -> Result<Release, String> {
    let value: serde_json::Value = http()
        .get("https://api.github.com/repos/Flowseal/zapret-discord-youtube/releases/latest")
        .send()
        .await
        .map_err(|e| format!("Нет связи с GitHub: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Некорректный ответ GitHub: {e}"))?;

    let tag = value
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
                .find(|a| a.get("name").and_then(|n| n.as_str()).is_some_and(|n| n.ends_with(".zip")))
        })
        .ok_or("В релизе нет zip-архива")?;

    Ok(Release {
        version: tag,
        url: asset
            .get("browser_download_url")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        size: asset.get("size").and_then(|v| v.as_u64()).unwrap_or(0),
        published: value
            .get("published_at")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        notes: value
            .get("body")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .chars()
            .take(1200)
            .collect(),
        digest: asset
            .get("digest")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
    })
}

fn emit_stage(app: Option<&AppHandle>, stage: &str, detail: &str) {
    if let Some(app) = app {
        let _ = app.emit(
            "engine-progress",
            serde_json::json!({ "stage": stage, "detail": detail }),
        );
    }
}

fn extract_zip(zip_path: &Path, dest: &Path) -> Result<(), String> {
    let file = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("Повреждён архив: {e}"))?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = entry
            .enclosed_name()
            .ok_or("Недопустимый путь в архиве")?
            .to_path_buf();
        let out = dest.join(name);
        if entry.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut buf = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut buf).map_err(|e| e.to_string())?;
        std::fs::write(&out, buf).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Returns the directory that actually holds bin/ lists/ and the .bat files.
fn find_root(dir: &Path) -> Option<PathBuf> {
    if dir.join("bin").join("winws.exe").is_file() {
        return Some(dir.to_path_buf());
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() && p.join("bin").join("winws.exe").is_file() {
            return Some(p);
        }
    }
    None
}

fn copy_user_lists(from: &Path, to: &Path) {
    let src = from.join("lists");
    let dst = to.join("lists");
    let _ = std::fs::create_dir_all(&dst);
    let Ok(entries) = std::fs::read_dir(&src) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy().to_string();
        if name_str.contains("-user.txt") && entry.path().is_file() {
            let _ = std::fs::copy(entry.path(), dst.join(&name));
        }
    }
}

/// The driver file WinDivert loads from next to winws.exe. If it disappears
/// (cleaner, antivirus, half-finished engine update) winws dies with a cryptic
/// "cannot find the file specified", so the app checks it explicitly.
pub fn driver_ready() -> bool {
    paths::engine_bin().join("WinDivert64.sys").is_file()
}

pub fn ensure_user_lists() {
    let lists = paths::engine_lists();
    let _ = std::fs::create_dir_all(&lists);
    for name in [
        "list-general-user.txt",
        "list-exclude-user.txt",
        "ipset-exclude-user.txt",
    ] {
        let p = lists.join(name);
        if !p.exists() {
            let _ = std::fs::write(&p, "");
        }
    }
    // ipset-all.txt is generated by service.bat normally; without it the ipset
    // filters would be skipped, so keep the shipped backup as the working copy.
    let ipset = lists.join("ipset-all.txt");
    let backup = lists.join("ipset-all.txt.backup");
    if backup.is_file() {
        let need_copy = match (std::fs::metadata(&ipset), std::fs::metadata(&backup)) {
            (Ok(a), Ok(b)) => a.len() < 1024 && b.len() > 1024,
            _ => true,
        };
        if need_copy {
            let _ = std::fs::copy(&backup, &ipset);
        }
    }
}

/// Downloads and installs the engine. Old user lists are preserved.
pub async fn install(app: Option<&AppHandle>, version: Option<String>) -> Result<Release, String> {
    let release = match version {
        Some(v) if !v.is_empty() => {
            let mut r = fetch_latest().await?;
            if r.version != v {
                r.version = v;
            }
            r
        }
        _ => fetch_latest().await?,
    };

    emit_stage(app, "download", &format!("Скачивание {}", release.version));
    let resp = http()
        .get(&release.url)
        .send()
        .await
        .map_err(|e| format!("Не удалось скачать движок: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub вернул код {}", resp.status()));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Ошибка загрузки: {e}"))?;
    crate::update::verify_digest(&bytes, release.digest.as_deref())?;

    let tmp = paths::tmp_dir();
    let zip_path = tmp.join(format!("engine-{}.zip", release.version));
    std::fs::write(&zip_path, &bytes).map_err(|e| e.to_string())?;

    emit_stage(app, "extract", "Распаковка архива");
    let extract_dir = tmp.join("extract");
    let _ = std::fs::remove_dir_all(&extract_dir);
    std::fs::create_dir_all(&extract_dir).map_err(|e| e.to_string())?;
    let zp = zip_path.clone();
    let ed = extract_dir.clone();
    tokio::task::spawn_blocking(move || extract_zip(&zp, &ed))
        .await
        .map_err(|e| e.to_string())??;

    let root = find_root(&extract_dir).ok_or("В архиве нет bin/winws.exe")?;

    emit_stage(app, "install", "Установка движка");
    let engine = paths::engine_dir();
    let backup_lists = tmp.join("user-lists");
    let _ = std::fs::remove_dir_all(&backup_lists);
    if engine.is_dir() {
        copy_user_lists(&engine, &backup_lists);
    }

    let staging = paths::data_root().join("engine.new");
    let _ = std::fs::remove_dir_all(&staging);
    let root2 = root.clone();
    let staging2 = staging.clone();
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        std::fs::create_dir_all(&staging2).map_err(|e| e.to_string())?;
        let entries = std::fs::read_dir(&root2).map_err(|e| e.to_string())?;
        for entry in entries.flatten() {
            let from = entry.path();
            let to = staging2.join(entry.file_name());
            if from.is_dir() {
                copy_dir(&from, &to)?;
            } else {
                std::fs::copy(&from, &to).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())??;

    // Move the previous tree aside under a unique name. A fixed `engine.old`
    // breaks the *next* attempt: while a WinDivert driver still holds an old
    // .sys open, the folder cannot be deleted, so the rename would fail onto an
    // existing directory and leave the app with no engine at all.
    let old = paths::data_root().join(format!("engine.old-{}", stamp()));
    remove_tree_retry(&old);
    let moved_old = if engine.exists() {
        rename_retry(&engine, &old).map_err(|e| format!("Не удалось заменить движок: {e}"))?;
        true
    } else {
        false
    };
    if let Err(e) = rename_retry(&staging, &engine) {
        // Put the working engine back instead of leaving the user with none.
        if moved_old {
            let _ = std::fs::rename(&old, &engine);
        }
        return Err(format!("Не удалось установить движок: {e}"));
    }
    // Keep the tree we just replaced as `engine.prev` so the user can roll
    // back without a download. Only the newest previous tree is kept.
    if moved_old {
        let prev = paths::engine_prev_dir();
        remove_tree_retry(&prev);
        if rename_retry(&old, &prev).is_err() {
            // Not fatal: the new engine works, rollback is just not offered.
            remove_tree_retry(&old);
        }
    }
    let _ = std::fs::remove_dir_all(&extract_dir);
    let _ = std::fs::remove_file(&zip_path);
    copy_user_lists(&backup_lists, &engine);
    let _ = std::fs::remove_dir_all(&backup_lists);

    std::fs::write(paths::version_file(), &release.version).map_err(|e| e.to_string())?;
    ensure_user_lists();
    if !paths::engine_bin().join("winws.exe").is_file() || !driver_ready() {
        return Err("Движок установлен не полностью: нет bin/winws.exe или WinDivert64.sys".into());
    }
    emit_stage(app, "done", &release.version);
    Ok(release)
}

/// True when a complete tree from the previous update is still on disk.
pub fn rollback_available() -> bool {
    paths::engine_prev_dir().join("bin").join("winws.exe").is_file()
}

/// Version recorded inside the kept previous tree.
pub fn previous_version() -> Option<String> {
    std::fs::read_to_string(paths::engine_prev_dir().join(".version"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Swaps the current engine with the tree kept from before the last update.
/// Works offline and keeps both directions: after rolling back, the newer tree
/// becomes `engine.prev`, so the same button switches back.
pub async fn rollback(app: Option<&AppHandle>) -> Result<String, String> {
    let engine = paths::engine_dir();
    let prev = paths::engine_prev_dir();
    if !rollback_available() {
        return Err("Предыдущая версия движка недоступна".into());
    }
    emit_stage(app, "install", "Возврат к предыдущей версии движка");

    // Lists belong to the user and survive updates, so carry them over.
    let backup_lists = paths::tmp_dir().join("rollback-lists");
    let _ = std::fs::remove_dir_all(&backup_lists);
    copy_user_lists(&engine, &backup_lists);

    let tmp = paths::data_root().join(format!("engine.rollback-{}", stamp()));
    remove_tree_retry(&tmp);
    rename_retry(&engine, &tmp).map_err(|e| format!("Не удалось заменить движок: {e}"))?;
    if let Err(e) = rename_retry(&prev, &engine) {
        let _ = rename_retry(&tmp, &engine);
        return Err(format!("Не удалось вернуть движок: {e}"));
    }
    if rename_retry(&tmp, &prev).is_err() {
        // The newer tree could not be kept; rollback still succeeded.
        remove_tree_retry(&tmp);
    }
    copy_user_lists(&backup_lists, &engine);
    let _ = std::fs::remove_dir_all(&backup_lists);
    ensure_user_lists();

    let version = paths::installed_version().unwrap_or_default();
    if !paths::engine_bin().join("winws.exe").is_file() || !driver_ready() {
        return Err("Возврат выполнен не полностью: нет bin/winws.exe или WinDivert64.sys".into());
    }
    emit_stage(app, "done", &version);
    Ok(version)
}

fn stamp() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}/// Renames a path, retrying briefly: a driver still releasing its image or an
/// antivirus scan can block the move for a moment.
fn rename_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut last = None;
    for _ in 0..6 {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
        }
    }
    Err(last.unwrap_or_else(|| std::io::Error::new(std::io::ErrorKind::Other, "rename failed")))
}

/// Deletes a directory tree, retrying briefly: antivirus or a driver that is
/// still unloading can hold a file open for a moment. A file that stays locked
/// is simply left for `cleanup_stale` on the next start (and for the reboot).
fn remove_tree_retry(path: &Path) {
    for _ in 0..6 {
        if !path.exists() {
            return;
        }
        match std::fs::remove_dir_all(path) {
            Ok(()) => return,
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(250)),
        }
    }
}

/// Sweeps leftovers of earlier installs that could not be deleted because a
/// driver still had an old file open. Runs once at startup, before anything
/// else touches the data folder.
pub fn cleanup_stale() {
    if let Ok(entries) = std::fs::read_dir(paths::data_root()) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with("engine.old")
                || name == "engine.new"
                || name.starts_with("engine.rollback")
            {
                remove_tree_retry(&entry.path());
            }
        }
    }
    let tmp = paths::tmp_dir();
    remove_tree_retry(&tmp.join("extract"));
    remove_tree_retry(&tmp.join("user-lists"));
}

fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
    for entry in std::fs::read_dir(from).map_err(|e| e.to_string())?.flatten() {
        let src = entry.path();
        let dst = to.join(entry.file_name());
        if src.is_dir() {
            copy_dir(&src, &dst)?;
        } else {
            std::fs::copy(&src, &dst).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
