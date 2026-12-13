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

/// Upstream switched the release to the zapret2 core in 2.0.0: the zip now
/// contains `bin/winws2.exe` plus Lua scripts and no `.bat` strategies. The
/// classic engine (`.bat` + `winws.exe`) therefore stays on the newest 1.x
/// release, while 2.x is served by the separate `zapret2` engine.
fn classic_tag(tag: &str) -> bool {
    tag.trim()
        .trim_start_matches('v')
        .split('.')
        .next()
        .and_then(|major| major.parse::<u32>().ok())
        .is_some_and(|major| major <= 1)
}

pub(crate) fn release_from(value: &serde_json::Value) -> Option<Release> {
    let tag = value
        .get("tag_name")
        .and_then(|v| v.as_str())?
        .trim()
        .trim_start_matches('v')
        .to_string();
    let asset = value
        .get("assets")
        .and_then(|v| v.as_array())?
        .iter()
        .find(|a| {
            a.get("name")
                .and_then(|n| n.as_str())
                .is_some_and(|n| n.ends_with(".zip"))
        })?;

    Some(Release {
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

pub(crate) async fn fetch_releases() -> Result<Vec<serde_json::Value>, String> {
    let list: Vec<serde_json::Value> = http()
        .get("https://api.github.com/repos/Flowseal/zapret-discord-youtube/releases?per_page=60")
        .send()
        .await
        .map_err(|e| format!("Нет связи с GitHub: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Некорректный ответ GitHub: {e}"))?;
    Ok(list.into_iter().filter(|r| {
        !r.get("draft").and_then(|v| v.as_bool()).unwrap_or(false)
            && !r.get("prerelease").and_then(|v| v.as_bool()).unwrap_or(false)
    }).collect())
}

/// Latest classic (1.x) engine release.
pub async fn fetch_latest() -> Result<Release, String> {
    fetch_classic(None).await
}

/// Picks the newest classic release, or an exact tag when one is requested.
fn pick_release<'a>(
    releases: &'a [serde_json::Value],
    version: Option<&str>,
) -> Option<&'a serde_json::Value> {
    match version.map(str::trim).filter(|v| !v.is_empty()) {
        Some(wanted) => releases.iter().find(|r| {
            r.get("tag_name")
                .and_then(|v| v.as_str())
                .is_some_and(|t| t.trim().trim_start_matches('v') == wanted.trim_start_matches('v'))
        }),
        None => releases.iter().find(|r| {
            r.get("tag_name")
                .and_then(|v| v.as_str())
                .is_some_and(classic_tag)
        }),
    }
}

/// One specific classic release, or the newest one when `version` is empty.
pub async fn fetch_classic(version: Option<&str>) -> Result<Release, String> {
    let releases = fetch_releases().await?;
    let picked = pick_release(&releases, version);
    picked
        .and_then(release_from)
        .ok_or_else(|| match version {
            Some(v) => format!("Релиз {v} не найден"),
            None => "Не найден классический движок (1.x)".to_string(),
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

/// Directory with the domain / IPSet lists of the selected engine.
pub fn lists_for(engine: &str) -> PathBuf {
    if engine == "zapret2" {
        paths::engine2_dir().join("lists")
    } else {
        paths::engine_lists()
    }
}

/// Upstream keeps the live IPSet list in `.service/` and rebuilds it regularly.
pub const IPSET_URL: &str =
    "https://raw.githubusercontent.com/Flowseal/zapret-discord-youtube/refs/heads/main/.service/ipset-service.txt";

/// Age of `ipset-all.txt` in whole days.
pub fn ipset_age_days(engine: &str) -> Option<u64> {
    let meta = std::fs::metadata(lists_for(engine).join("ipset-all.txt")).ok()?;
    let modified = meta.modified().ok()?;
    let age = std::time::SystemTime::now().duration_since(modified).ok()?;
    Some(age.as_secs() / 86_400)
}

/// Downloads the current upstream IPSet list and atomically replaces the local
/// one, keeping the previous copy as `ipset-all.txt.backup`. Returns the number
/// of addresses written.
pub async fn refresh_ipset(engine: &str) -> Result<usize, String> {
    let resp = http()
        .get(IPSET_URL)
        .send()
        .await
        .map_err(|e| format!("Нет связи с GitHub: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub вернул код {}", resp.status()));
    }
    let text = resp
        .text()
        .await
        .map_err(|e| format!("Ошибка загрузки списка: {e}"))?;
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();
    // A real list is a few thousand CIDR blocks; anything tiny is an error page.
    if lines.len() < 100 || !lines.iter().all(|l| l.contains('/')) {
        return Err("Список IPSet выглядит повреждённым".into());
    }

    let dir = lists_for(engine);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let target = dir.join("ipset-all.txt");
    if target.is_file() {
        let _ = std::fs::copy(&target, dir.join("ipset-all.txt.backup"));
    }
    let tmp = dir.join("ipset-all.txt.tmp");
    std::fs::write(&tmp, format!("{}\n", lines.join("\n"))).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &target).map_err(|e| e.to_string())?;
    Ok(lines.len())
}

/// Result of the engine integrity check shown in Settings / Diagnostics.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineHealth {
    pub engine: String,
    pub installed: bool,
    pub version: Option<String>,
    /// Human-readable list of missing or empty files.
    pub problems: Vec<String>,
}

/// Verifies that the selected engine tree is complete and usable.
pub fn health(engine: &str) -> EngineHealth {
    let (root, exe) = if engine == "zapret2" {
        (paths::engine2_dir(), "winws2.exe")
    } else {
        (paths::engine_dir(), "winws.exe")
    };
    let nonempty = |p: &Path| std::fs::metadata(p).map(|m| m.len() > 0).unwrap_or(false);
    let mut problems = Vec::new();

    if !root.is_dir() {
        problems.push("Движок не установлен".to_string());
    } else {
        let bin = root.join("bin");
        for name in [exe, "WinDivert64.sys", "WinDivert.dll"] {
            if !nonempty(&bin.join(name)) {
                problems.push(format!("Нет или пуст bin/{name}"));
            }
        }
        if engine == "zapret2" {
            let lua = root.join("lua");
            for name in ["zapret-lib.lua", "zapret-antidpi.lua"] {
                if !nonempty(&lua.join(name)) {
                    problems.push(format!("Нет или пуст lua/{name}"));
                }
            }
            if !nonempty(&lua.join("blobs.lua")) && !nonempty(&lua.join("zapret-auto.lua")) {
                problems.push("Нет lua/blobs.lua".to_string());
            }
        }
        if !nonempty(&root.join("lists").join("list-general.txt")) {
            problems.push("Пуст lists/list-general.txt".to_string());
        }
        let has_bat = std::fs::read_dir(&root).ok().is_some_and(|dir| {
            dir.flatten().any(|entry| {
                entry
                    .path()
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("bat"))
            })
        });
        if !has_bat {
            problems.push("Нет файлов стратегий .bat".to_string());
        }
    }

    EngineHealth {
        engine: engine.to_string(),
        installed: problems.is_empty(),
        version: if engine == "zapret2" {
            paths::installed_engine2_version()
        } else {
            paths::installed_version()
        },
        problems,
    }
}

pub fn ensure_user_lists() {
    let lists = paths::engine_lists();
    let _ = std::fs::create_dir_all(&lists);
    // Lists kept across a full engine removal are restored on the fresh install.
    let kept = paths::data_root().join("lists-keep");
    if let Ok(entries) = std::fs::read_dir(&kept) {
        for entry in entries.flatten() {
            let target = lists.join(entry.file_name());
            if entry.path().is_file() && !target.exists() {
                let _ = std::fs::copy(entry.path(), &target);
            }
        }
    }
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
    let release = fetch_classic(version.as_deref()).await?;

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

    let root = find_root(&extract_dir)
        .ok_or("В архиве нет bin/winws.exe: возможно, это сборка на ядре zapret2")?;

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
pub(crate) fn remove_tree_retry(path: &Path) {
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

/// Keeps the user's own `*-user.txt` lists so a full engine removal does not
/// throw away their domains/ipsets. Restored by `ensure_user_lists` on the
/// next install.
fn keep_user_lists(engine: &Path) -> bool {
    let lists = engine.join("lists");
    let Ok(entries) = std::fs::read_dir(&lists) else {
        return false;
    };
    let keep = paths::data_root().join("lists-keep");
    let _ = std::fs::create_dir_all(&keep);
    let mut any = false;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.ends_with("-user.txt") && entry.path().is_file() {
            if std::fs::copy(entry.path(), keep.join(&name)).is_ok() {
                any = true;
            }
        }
    }
    any
}

/// Removes both engine trees, rollback leftovers and version markers.
/// User lists are copied to `lists-keep` first; config and strategies stay.
pub fn remove_installed() -> bool {
    keep_user_lists(&paths::engine_dir());
    let mut removed = false;
    for dir in [
        paths::engine_dir(),
        paths::engine_prev_dir(),
        paths::engine2_dir(),
    ] {
        if dir.exists() {
            remove_tree_retry(&dir);
            removed = true;
        }
    }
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
    removed
}

/// Deletes the WinDivert driver files shipped with both engines. The kernel
/// service registration is dropped separately by the elevated helper.
pub fn remove_driver_files() -> bool {
    let mut removed = false;
    for dir in [paths::engine_bin(), paths::engine2_bin()] {
        for name in ["WinDivert64.sys", "WinDivert.dll"] {
            let file = dir.join(name);
            if file.is_file() && std::fs::remove_file(&file).is_ok() {
                removed = true;
            }
        }
    }
    removed
}

/// Clears logs, temporary files and the last tune report. Configuration,
/// user lists and imported strategies are untouched.
pub fn clear_traces() {
    for dir in [paths::logs_dir(), paths::tmp_dir()] {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    remove_tree_retry(&p);
                } else {
                    let _ = std::fs::remove_file(&p);
                }
            }
        }
    }
    let _ = std::fs::remove_file(paths::data_root().join("last-tune.json"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn release(tag: &str) -> serde_json::Value {
        json!({
            "tag_name": tag,
            "draft": false,
            "prerelease": false,
            "published_at": "2026-01-01T00:00:00Z",
            "body": "",
            "assets": [{
                "name": format!("zapret-discord-youtube-{tag}.zip"),
                "browser_download_url": "https://example.test/x.zip",
                "size": 1795254
            }]
        })
    }

    #[test]
    fn classic_tag_stays_on_one_x() {
        assert!(classic_tag("1.10.4"));
        assert!(classic_tag("v1.9.9d"));
        assert!(!classic_tag("2.0.0"));
        assert!(!classic_tag("2.0.0-rc3"));
    }

    #[test]
    fn latest_classic_is_picked_not_zapret2() {
        let list = vec![release("2.0.0"), release("1.10.4"), release("1.10.3")];
        let picked = pick_release(&list, None).and_then(release_from).unwrap();
        assert_eq!(picked.version, "1.10.4");
    }

    #[test]
    fn exact_version_is_honoured() {
        let list = vec![release("2.0.0"), release("1.10.3"), release("1.10.4")];
        let picked = pick_release(&list, Some("1.10.3"))
            .and_then(release_from)
            .unwrap();
        assert_eq!(picked.version, "1.10.3");
    }
}
