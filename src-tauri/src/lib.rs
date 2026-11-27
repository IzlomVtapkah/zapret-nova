pub mod autostart;
pub mod autotune;
pub mod config;
pub mod diag;
pub mod elevate;
pub mod engine;
pub mod host;
pub mod paths;
pub mod strategy;
pub mod tgproxy;

use serde::Serialize;
use std::os::windows::process::CommandExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri::Listener;

use autotune::TuneReport;
use config::{Config, SERVICE_NAME};
use strategy::Strategy;

pub struct AppState {
    cfg: config::ConfigState,
    host: tokio::sync::Mutex<Option<Arc<host::HostClient>>>,
    logs: Mutex<Vec<String>>,
    busy: Mutex<Option<String>>,
    cancel: Arc<AtomicBool>,
    started_at: Mutex<Option<u64>>,
    active_strategy: Mutex<Option<String>>,
    conflicts: Mutex<Vec<String>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct EngineInfo {
    installed: bool,
    version: Option<String>,
    path: String,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct Runtime {
    running: bool,
    mode: String,
    pid: Option<u32>,
    strategy: Option<String>,
    since: Option<u64>,
    service_installed: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    config: Config,
    engine: EngineInfo,
    strategies: Vec<Strategy>,
    runtime: Runtime,
    busy: Option<String>,
    logs: Vec<String>,
    conflicts: Vec<String>,
    tg: tgproxy::TgStatus,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn strategies_for(cfg: &Config) -> Vec<Strategy> {
    if !autotune::engine_ready() {
        return Vec::new();
    }
    let tcp = cfg.game_tcp_effective();
    let udp = cfg.game_udp_effective();
    let engine = paths::engine_dir();
    let mut list = strategy::scan(&engine, &tcp, &udp);
    list.extend(strategy::scan_custom(&engine, &tcp, &udp));
    for s in list.iter_mut() {
        s.args = strategy::with_ipset(&s.args, cfg.ipset_enabled);
    }
    list
}

async fn runtime_now(state: &AppState) -> Runtime {
    let (service_installed, service_state) = diag::service_info(SERVICE_NAME).await;
    let service_running = service_state.as_deref() == Some("RUNNING");
    let client = state.host.try_lock().ok().and_then(|g| g.as_ref().cloned());

    let mut pid: Option<u32> = None;
    let mut mode = "off";

    if service_running {
        mode = "service";
        pid = diag::tasklist_pid("winws.exe").await;
    } else if let Some(client) = client {
        // Ask the helper: it knows exactly which process it spawned, so a
        // foreign winws.exe cannot be mistaken for ours.
        if let Ok(v) = client.call(serde_json::json!({ "cmd": "status" })).await {
            if v.get("running").and_then(|x| x.as_bool()) == Some(true) {
                mode = "host";
                pid = v.get("pid").and_then(|x| x.as_u64()).map(|x| x as u32);
            }
        }
    }

    if pid.is_none() && mode == "off" {
        // Orphan (left over after a crash) or another launcher.
        if let Some(found) = diag::tasklist_pid("winws.exe").await {
            mode = "host";
            pid = Some(found);
        }
    }

    let since = *state.started_at.lock().unwrap();
    let strategy = state.active_strategy.lock().unwrap().clone();
    Runtime {
        running: pid.is_some(),
        mode: mode.to_string(),
        pid,
        strategy,
        since: if pid.is_some() { since } else { None },
        service_installed,
    }
}

#[tauri::command]
async fn get_snapshot(state: State<'_, AppState>) -> Result<Snapshot, String> {
    let cfg = { state.cfg.0.lock().unwrap().clone() };
    let strategies = strategies_for(&cfg);
    let runtime = runtime_now(&state).await;
    let logs = state.logs.lock().unwrap().clone();
    let busy = state.busy.lock().unwrap().clone();
    let conflicts = state.conflicts.lock().unwrap().clone();
    let tg = tgproxy::status(&cfg);
    Ok(Snapshot {
        config: cfg,
        engine: EngineInfo {
            installed: autotune::engine_ready(),
            version: paths::installed_version(),
            path: paths::engine_dir().to_string_lossy().to_string(),
        },
        strategies,
        runtime,
        busy,
        logs,
        conflicts,
        tg,
    })
}

#[tauri::command]
async fn engine_check() -> Result<engine::Release, String> {
    engine::fetch_latest().await
}

#[tauri::command]
async fn engine_install(
    app: AppHandle,
    state: State<'_, AppState>,
    version: Option<String>,
) -> Result<Snapshot, String> {
    {
        let mut busy = state.busy.lock().unwrap();
        if busy.is_some() {
            return Err("Другая операция уже выполняется".into());
        }
        *busy = Some("engine".into());
    }
    let result = async {
        // WinDivert holds the binaries, so stop the bypass before swapping files.
        if let Some(client) = state.host.lock().await.clone() {
            let _ = client
                .call(serde_json::json!({ "cmd": "service", "op": "stop", "name": SERVICE_NAME }))
                .await;
            let _ = client.call(serde_json::json!({ "cmd": "stop" })).await;
        }
        engine::install(Some(&app), version).await
    }
    .await;
    *state.busy.lock().unwrap() = None;

    match result {
        Ok(_release) => {
            let mut cfg = state.cfg.0.lock().unwrap().clone();
            cfg.selected_strategy = None;
            config::save(&cfg);
            *state.cfg.0.lock().unwrap() = cfg;
            get_snapshot(state).await
        }
        Err(err) => Err(err),
    }
}

#[tauri::command]
async fn set_config(
    app: AppHandle,
    state: State<'_, AppState>,
    patch: serde_json::Value,
) -> Result<Config, String> {
    let mut current = serde_json::to_value(state.cfg.0.lock().unwrap().clone())
        .map_err(|e| e.to_string())?;
    if let (Some(obj), Some(patch)) = (current.as_object_mut(), patch.as_object()) {
        for (k, v) in patch {
            obj.insert(k.clone(), v.clone());
        }
    }
    let mut cfg: Config = serde_json::from_value(current).map_err(|e| e.to_string())?;
    cfg.normalize();
    let prev = state.cfg.0.lock().unwrap().clone();
    if cfg.run_at_login != prev.run_at_login {
        autostart::sync(cfg.run_at_login)?;
    }
    config::save(&cfg);
    *state.cfg.0.lock().unwrap() = cfg.clone();

    // The tray menu follows the locale and the selected strategy.
    if cfg.locale != prev.locale
        || cfg.selected_strategy != prev.selected_strategy
        || cfg.ipset_enabled != prev.ipset_enabled
    {
        refresh_tray(&app);
    }

    // A new port or secret only takes effect after the proxy restarts.
    if (cfg.tg_port != prev.tg_port || cfg.tg_secret != prev.tg_secret)
        && tgproxy::status(&cfg).running
    {
        let _ = tgproxy::restart(&cfg).await;
    }
    Ok(cfg)
}

#[tauri::command]
async fn start_bypass(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    mode: String,
) -> Result<Runtime, String> {
    let (exe, cwd) = autotune::winws_paths().ok_or("Движок не установлен — скачайте его")?;
    let cfg = { state.cfg.0.lock().unwrap().clone() };
    let strategies = strategies_for(&cfg);
    let chosen = strategies
        .iter()
        .find(|s| s.id == id)
        .cloned()
        .ok_or("Стратегия не найдена")?;

    let client = host::ensure(&app).await?;
    *state.host.lock().await = Some(client.clone());

    if mode == "service" {
        let _ = client.call(serde_json::json!({ "cmd": "stop" })).await;
        client
            .call(serde_json::json!({
                "cmd": "service",
                "op": "install",
                "name": SERVICE_NAME,
                "exe": exe,
                "args": chosen.args,
            }))
            .await?;
        client
            .call(serde_json::json!({ "cmd": "service", "op": "start", "name": SERVICE_NAME }))
            .await?;
    } else {
        let (installed, _) = diag::service_info(SERVICE_NAME).await;
        if installed {
            let _ = client
                .call(serde_json::json!({ "cmd": "service", "op": "remove", "name": SERVICE_NAME }))
                .await;
        }
        client
            .call(serde_json::json!({
                "cmd": "start",
                "exe": exe,
                "args": chosen.args,
                "cwd": cwd,
            }))
            .await?;
    }

    *state.started_at.lock().unwrap() = Some(now_secs());
    *state.active_strategy.lock().unwrap() = Some(chosen.id.clone());

    let mut cfg = cfg;
    cfg.selected_strategy = Some(chosen.id);
    cfg.mode = mode;
    config::save(&cfg);
    *state.cfg.0.lock().unwrap() = cfg;

    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    let rt = runtime_now(&state).await;
    let _ = app.emit("runtime", &rt);
    if !rt.running {
        return Err(
            "winws.exe остановился сразу после запуска — причина в разделе «Журнал»".into(),
        );
    }
    refresh_tray(&app);
    Ok(rt)
}

#[tauri::command]
async fn stop_bypass(app: AppHandle, state: State<'_, AppState>) -> Result<Runtime, String> {
    if let Some(client) = state.host.lock().await.clone() {
        let _ = client
            .call(serde_json::json!({ "cmd": "service", "op": "remove", "name": SERVICE_NAME }))
            .await;
        let _ = client.call(serde_json::json!({ "cmd": "stop" })).await;
    } else {
        // No privileged helper yet: try stopping a service registered earlier.
        let (installed, _) = diag::service_info(SERVICE_NAME).await;
        if installed {
            let client = host::ensure(&app).await?;
            *state.host.lock().await = Some(client.clone());
            let _ = client
                .call(serde_json::json!({ "cmd": "service", "op": "remove", "name": SERVICE_NAME }))
                .await;
        }
    }
    *state.started_at.lock().unwrap() = None;
    *state.active_strategy.lock().unwrap() = None;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let rt = runtime_now(&state).await;
    let _ = app.emit("runtime", &rt);
    refresh_tray(&app);
    Ok(rt)
}

/// Force-stops every winws.exe process and removes the Windows service.
/// Used when the bypass hangs or will not turn off by itself.
#[tauri::command]
async fn force_cleanup(app: AppHandle, state: State<'_, AppState>) -> Result<Runtime, String> {
    let client = host::ensure(&app).await?;
    *state.host.lock().await = Some(client.clone());
    let _ = client.call(serde_json::json!({ "cmd": "stop" })).await;
    let _ = client
        .call(serde_json::json!({ "cmd": "service", "op": "remove", "name": SERVICE_NAME }))
        .await;
    // Extra safety net for stray processes started outside our helper.
    let _ = std::process::Command::new("taskkill")
        .args(["/IM", "winws.exe", "/F"])
        .creation_flags(0x0800_0000)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    *state.started_at.lock().unwrap() = None;
    *state.active_strategy.lock().unwrap() = None;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let rt = runtime_now(&state).await;
    let _ = app.emit("runtime-changed", ());
    Ok(rt)
}

#[tauri::command]
async fn run_diagnostics(state: State<'_, AppState>) -> Result<Vec<diag::Check>, String> {
    let custom = state.cfg.0.lock().unwrap().custom_sites.clone();
    Ok(diag::run_all(&custom).await)
}

#[tauri::command]
async fn run_tune(
    app: AppHandle,
    state: State<'_, AppState>,
    ids: Vec<String>,
) -> Result<TuneReport, String> {
    {
        let mut busy = state.busy.lock().unwrap();
        if busy.is_some() {
            return Err("Другая операция уже выполняется".into());
        }
        *busy = Some("tune".into());
    }
    state.cancel.store(false, Ordering::SeqCst);

    let cfg = { state.cfg.0.lock().unwrap().clone() };
    let strategies = strategies_for(&cfg);
    let (exe, cwd) = autotune::winws_paths().ok_or("Движок не установлен")?;

    let result = autotune::run(
        app.clone(),
        state.cancel.clone(),
        ids,
        strategies,
        exe,
        cwd,
        SERVICE_NAME.to_string(),
    )
    .await;

    *state.busy.lock().unwrap() = None;

    if let Ok(report) = &result {
        let mut cfg = { state.cfg.0.lock().unwrap().clone() };
        cfg.last_tune = Some(report.clone());
        config::save(&cfg);
        *state.cfg.0.lock().unwrap() = cfg;
    }
    *state.started_at.lock().unwrap() = None;
    *state.active_strategy.lock().unwrap() = None;
    result
}

#[tauri::command]
fn cancel_tune(state: State<'_, AppState>) {
    state.cancel.store(true, Ordering::SeqCst);
}

#[tauri::command]
fn last_tune_result(state: State<'_, AppState>) -> Option<TuneReport> {
    state.cfg.0.lock().unwrap().last_tune.clone()
}

fn user_list_path(kind: &str) -> Option<std::path::PathBuf> {
    let name = match kind {
        "domains" => "list-general-user.txt",
        "exclude-domains" => "list-exclude-user.txt",
        "exclude-ips" => "ipset-exclude-user.txt",
        _ => return None,
    };
    Some(paths::engine_lists().join(name))
}

#[tauri::command]
fn read_user_list(kind: String) -> Result<String, String> {
    let path = user_list_path(&kind).ok_or("Неизвестный список")?;
    Ok(std::fs::read_to_string(path).unwrap_or_default())
}

#[tauri::command]
fn write_user_list(kind: String, content: String) -> Result<(), String> {
    let path = user_list_path(&kind).ok_or("Неизвестный список")?;
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(path, content).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Tray menu
// ---------------------------------------------------------------------------

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn tray_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let state = app.state::<AppState>();
    let cfg = state.cfg.0.lock().unwrap().clone();
    let ru = cfg.locale != "en";
    let strategies = strategies_for(&cfg);
    let running = state.active_strategy.lock().unwrap().is_some();

    let show = MenuItem::with_id(
        app,
        "tray-show",
        if ru { "Открыть" } else { "Open" },
        true,
        None::<&str>,
    )?;
    let toggle_label = if running {
        if ru { "Выключить обход" } else { "Stop bypass" }
    } else if ru {
        "Включить обход"
    } else {
        "Start bypass"
    };
    let toggle = MenuItem::with_id(app, "tray-toggle", toggle_label, true, None::<&str>)?;
    let tg = MenuItem::with_id(
        app,
        "tray-tg",
        if ru { "Telegram-прокси" } else { "Telegram proxy" },
        true,
        None::<&str>,
    )?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(
        app,
        "tray-quit",
        if ru { "Выход" } else { "Quit" },
        true,
        None::<&str>,
    )?;

    let mut items: Vec<MenuItem<tauri::Wry>> = Vec::new();
    for s in strategies.iter().take(40) {
        let label = if cfg.selected_strategy.as_deref() == Some(s.id.as_str()) {
            format!("✓ {}", s.name)
        } else {
            format!("   {}", s.name)
        };
        items.push(MenuItem::with_id(
            app,
            format!("tray-strat:{}", s.id),
            label,
            true,
            None::<&str>,
        )?);
    }
    let refs: Vec<&dyn tauri::menu::IsMenuItem<tauri::Wry>> = items
        .iter()
        .map(|i| i as &dyn tauri::menu::IsMenuItem<tauri::Wry>)
        .collect();
    let submenu = Submenu::with_items(
        app,
        if ru { "Стратегия" } else { "Strategy" },
        true,
        &refs,
    )?;

    Menu::with_items(app, &[&show, &toggle, &tg, &submenu, &separator, &quit])
}

fn refresh_tray(app: &AppHandle) {
    if let Ok(menu) = tray_menu(app) {
        if let Some(tray) = app.tray_by_id("main") {
            let _ = tray.set_menu(Some(menu));
        }
    }
}

fn on_tray_menu(app: &AppHandle, id: &str) {
    match id {
        "tray-show" => show_main(app),
        "tray-tg" => {
            show_main(app);
            let _ = app.emit("goto-tab", "telegram");
        }
        "tray-quit" => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                shutdown(&app).await;
                app.exit(0);
            });
        }
        "tray-toggle" => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let state = app.state::<AppState>();
                let rt = runtime_now(&state).await;
                if rt.running {
                    let _ = stop_bypass(app.clone(), app.state::<AppState>()).await;
                } else {
                    let cfg = state.cfg.0.lock().unwrap().clone();
                    let id = cfg
                        .selected_strategy
                        .clone()
                        .or_else(|| strategies_for(&cfg).first().map(|s| s.id.clone()));
                    if let Some(id) = id {
                        let _ =
                            start_bypass(app.clone(), app.state::<AppState>(), id, cfg.mode).await;
                    }
                }
                refresh_tray(&app);
            });
        }
        _ => {
            if let Some(strat_id) = id.strip_prefix("tray-strat:") {
                let strat_id = strat_id.to_string();
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    let state = app.state::<AppState>();
                    let was_running = runtime_now(&state).await.running;
                    let mut cfg = state.cfg.0.lock().unwrap().clone();
                    cfg.selected_strategy = Some(strat_id.clone());
                    config::save(&cfg);
                    *state.cfg.0.lock().unwrap() = cfg.clone();
                    if was_running {
                        let _ = start_bypass(
                            app.clone(),
                            app.state::<AppState>(),
                            strat_id,
                            cfg.mode,
                        )
                        .await;
                    }
                    refresh_tray(&app);
                });
            }
        }
    }
}

// ---------------------------------------------------------------------------
// hosts, strategy tools, Telegram
// ---------------------------------------------------------------------------

async fn host_client(
    app: &AppHandle,
    state: &State<'_, AppState>,
) -> Result<Arc<host::HostClient>, String> {
    let client = host::ensure(app).await?;
    *state.host.lock().await = Some(client.clone());
    Ok(client)
}

#[tauri::command]
async fn hosts_read(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    let client = host_client(&app, &state).await?;
    client
        .call(serde_json::json!({ "cmd": "hosts", "op": "read" }))
        .await
}

#[tauri::command]
async fn hosts_save(
    app: AppHandle,
    state: State<'_, AppState>,
    text: String,
) -> Result<serde_json::Value, String> {
    let client = host_client(&app, &state).await?;
    client
        .call(serde_json::json!({ "cmd": "hosts", "op": "write", "text": text }))
        .await
}

#[tauri::command]
async fn hosts_backup(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    let client = host_client(&app, &state).await?;
    client
        .call(serde_json::json!({ "cmd": "hosts", "op": "backup" }))
        .await
}

#[tauri::command]
async fn hosts_restore(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    let client = host_client(&app, &state).await?;
    client
        .call(serde_json::json!({ "cmd": "hosts", "op": "restore" }))
        .await
}

#[tauri::command]
fn export_strategy(state: State<'_, AppState>, id: String) -> Result<String, String> {
    let cfg = state.cfg.0.lock().unwrap().clone();
    let found = strategies_for(&cfg)
        .into_iter()
        .find(|s| s.id == id)
        .ok_or("Стратегия не найдена")?;
    let src = std::path::Path::new(&found.file);
    let name = src.file_name().ok_or("У стратегии нет файла")?;
    let dest = paths::exports_dir().join(name);
    std::fs::copy(src, &dest).map_err(|e| format!("Не удалось сохранить копию: {e}"))?;
    Ok(dest.to_string_lossy().to_string())
}

/// Opens a file dialog (via PowerShell) and copies the chosen `.bat` files
/// into the user strategy folder. Returns how many were imported.
#[tauri::command]
fn import_strategies() -> Result<usize, String> {
    let script = r#"Add-Type -AssemblyName System.Windows.Forms | Out-Null
$d = New-Object System.Windows.Forms.OpenFileDialog
$d.Filter = 'Zapret strategy (*.bat)|*.bat|All files (*.*)|*.*'
$d.Multiselect = $true
$d.Title = 'Zapret Nova: select .bat strategies'
if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { $d.FileNames -join "`n" }"#;
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-STA", "-Command", script])
        .creation_flags(0x0800_0000)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("Не удалось открыть диалог: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut count = 0usize;
    for line in text.lines() {
        let p = line.trim();
        if p.is_empty() {
            continue;
        }
        let src = std::path::Path::new(p);
        let is_bat = src
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("bat"))
            .unwrap_or(false);
        if !is_bat {
            continue;
        }
        if let Some(name) = src.file_name() {
            let dest = paths::strategies_dir().join(name);
            if std::fs::copy(src, &dest).is_ok() {
                count += 1;
            }
        }
    }
    Ok(count)
}

#[tauri::command]
async fn test_strategy(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<autotune::TuneResult, String> {
    {
        let mut busy = state.busy.lock().unwrap();
        if busy.is_some() {
            return Err("Другая операция уже выполняется".into());
        }
        *busy = Some("test".into());
    }
    state.cancel.store(false, Ordering::SeqCst);

    let cfg = state.cfg.0.lock().unwrap().clone();
    let previous = state
        .active_strategy
        .lock()
        .unwrap()
        .clone()
        .or_else(|| cfg.selected_strategy.clone());
    let was_running = runtime_now(&state).await.running;
    let strategies = strategies_for(&cfg);
    let result = match autotune::winws_paths() {
        Some((exe, cwd)) => {
            autotune::run(
                app.clone(),
                state.cancel.clone(),
                vec![id],
                strategies,
                exe,
                cwd,
                SERVICE_NAME.to_string(),
            )
            .await
        }
        None => Err("Движок не установлен".into()),
    };
    *state.busy.lock().unwrap() = None;

    let report = result?;
    if was_running {
        if let Some(prev) = previous {
            let _ = start_bypass(app.clone(), app.state::<AppState>(), prev, cfg.mode.clone())
                .await;
        }
    }
    report
        .results
        .into_iter()
        .next()
        .ok_or_else(|| "Стратегия не проверена".to_string())
}

#[tauri::command]
async fn tg_status(state: State<'_, AppState>) -> Result<tgproxy::TgStatus, String> {
    let cfg = state.cfg.0.lock().unwrap().clone();
    Ok(tgproxy::status(&cfg))
}

#[tauri::command]
async fn tg_check() -> Result<tgproxy::TgRelease, String> {
    tgproxy::fetch_latest().await
}

#[tauri::command]
async fn tg_install(app: AppHandle, state: State<'_, AppState>) -> Result<Snapshot, String> {
    {
        let mut busy = state.busy.lock().unwrap();
        if busy.is_some() {
            return Err("Другая операция уже выполняется".into());
        }
        *busy = Some("tg".into());
    }
    let result = tgproxy::install(Some(&app)).await;
    *state.busy.lock().unwrap() = None;
    result?;
    let snapshot = get_snapshot(state).await?;
    refresh_tray(&app);
    Ok(snapshot)
}

#[tauri::command]
async fn tg_start(app: AppHandle, state: State<'_, AppState>) -> Result<tgproxy::TgStatus, String> {
    let cfg = state.cfg.0.lock().unwrap().clone();
    let st = tgproxy::start(&cfg).await?;
    refresh_tray(&app);
    Ok(st)
}

#[tauri::command]
async fn tg_stop(app: AppHandle, state: State<'_, AppState>) -> Result<tgproxy::TgStatus, String> {
    tgproxy::stop();
    let cfg = state.cfg.0.lock().unwrap().clone();
    refresh_tray(&app);
    Ok(tgproxy::status(&cfg))
}

#[tauri::command]
fn tg_logs() -> Vec<String> {
    tgproxy::tail(300)
}

#[tauri::command]
async fn tg_regen_secret(state: State<'_, AppState>) -> Result<Config, String> {
    let mut cfg = state.cfg.0.lock().unwrap().clone();
    cfg.tg_secret = config::random_secret();
    config::save(&cfg);
    *state.cfg.0.lock().unwrap() = cfg.clone();
    if tgproxy::status(&cfg).running {
        let _ = tgproxy::restart(&cfg).await;
    }
    Ok(cfg)
}

#[tauri::command]
fn copy_text(text: String) -> Result<(), String> {
    use std::io::Write;
    let mut child = std::process::Command::new("clip.exe")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(0x0800_0000)
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(stdin) = child.stdin.as_mut() {
        stdin
            .write_all(text.as_bytes())
            .map_err(|e| e.to_string())?;
    }
    let _ = child.wait();
    Ok(())
}

#[tauri::command]
fn open_link(url: String) -> Result<(), String> {
    // `tg://proxy…` links carry `&` between parameters. Launching them through
    // `cmd /c start` lets cmd's own parser split the URL at each `&`, so only
    // the part before `port=` reaches the protocol handler and Telegram reports
    // an invalid proxy link. Hand the whole string to the shell directly instead.
    if !(url.starts_with("tg://") || url.starts_with("https://") || url.starts_with("http://")) {
        return Err("Неподдерживаемая ссылка".into());
    }
    open_url_shell(&url)
}

#[cfg(windows)]
fn open_url_shell(url: &str) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;

    fn wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            hwnd: isize,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            n_show_cmd: i32,
        ) -> isize;
    }

    let operation = wide("open");
    let file = wide(url);
    // ShellExecuteW returns a value greater than 32 on success.
    let ret = unsafe {
        ShellExecuteW(
            0,
            operation.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1, // SW_SHOWNORMAL
        )
    };
    if ret > 32 {
        Ok(())
    } else {
        Err(format!("Не удалось открыть ссылку (код {ret})"))
    }
}

#[cfg(not(windows))]
fn open_url_shell(url: &str) -> Result<(), String> {
    std::process::Command::new("xdg-open")
        .arg(url)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn open_folder(kind: String) -> Result<(), String> {
    let path = match kind.as_str() {
        "engine" => paths::engine_dir(),
        "lists" => paths::engine_lists(),
        "logs" => paths::logs_dir(),
        "strategies" => paths::strategies_dir(),
        "exports" => paths::exports_dir(),
        "tgproxy" => paths::tgproxy_dir(),
        _ => paths::data_root(),
    };
    let _ = std::fs::create_dir_all(&path);
    std::process::Command::new("explorer")
        .arg(&path)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn clear_logs(state: State<'_, AppState>) {
    state.logs.lock().unwrap().clear();
    let _ = std::fs::write(paths::winws_log(), "");
}

async fn shutdown(app: &AppHandle) {
    tgproxy::stop();
    if let Some(state) = app.try_state::<AppState>() {
        if let Some(client) = state.host.lock().await.clone() {
            let _ = tokio::time::timeout(
                std::time::Duration::from_secs(3),
                client.call(serde_json::json!({ "cmd": "exit" })),
            )
            .await;
        }
    }
    let _ = std::fs::remove_file(paths::host_lock_path());
}

#[tauri::command]
async fn quit_app(app: AppHandle) -> Result<(), String> {
    shutdown(&app).await;
    app.exit(0);
    Ok(())
}

#[tauri::command]
async fn reconnect_host(app: AppHandle, state: State<'_, AppState>) -> Result<bool, String> {
    let client = host::ensure(&app).await?;
    *state.host.lock().await = Some(client);
    Ok(true)
}

#[tauri::command]
async fn hide_window(app: AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
    Ok(())
}

pub fn selftest() {
    let rt = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(_) => return,
    };
    rt.block_on(async {
        if autotune::engine_ready() {
            println!(
                "ENGINE OK {} (cached)",
                paths::installed_version().unwrap_or_default()
            );
        } else {
            match engine::install(None, None).await {
                Ok(r) => println!("ENGINE OK {} ({} bytes)", r.version, r.size),
                Err(e) => {
                    eprintln!("ENGINE FAIL {e}");
                    return;
                }
            }
        }
        engine::ensure_user_lists();
        let cfg = config::load();
        let list = strategy::scan(
            &paths::engine_dir(),
            &cfg.game_tcp_effective(),
            &cfg.game_udp_effective(),
        );
        println!("STRATEGIES {}", list.len());
        let custom = strategy::scan_custom(
            &paths::engine_dir(),
            &cfg.game_tcp_effective(),
            &cfg.game_udp_effective(),
        );
        println!("CUSTOM {}", custom.len());
        println!("TG SECRET OK {}", config::valid_secret(&cfg.tg_secret));
        println!("IPSET {}", cfg.ipset_enabled);
        for s in &list {
            println!(
                "  {} | {} | {} | {}",
                s.id,
                s.desyncs.join("+"),
                s.features.join("+"),
                &s.args[..s.args.len().min(200)]
            );
        }
    });
}

pub fn run() {
    let cfg = config::load();
    engine::ensure_user_lists();

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(AppState {
            cfg: config::ConfigState(Mutex::new(cfg.clone())),
            host: tokio::sync::Mutex::new(None),
            logs: Mutex::new(vec![]),
            busy: Mutex::new(None),
            cancel: Arc::new(AtomicBool::new(false)),
            started_at: Mutex::new(None),
            active_strategy: Mutex::new(None),
            conflicts: Mutex::new(Vec::new()),
        })
        .setup(move |app| {
            let handle = app.handle().clone();

            let icon = app.default_window_icon().cloned();
            let mut builder = TrayIconBuilder::with_id("main")
                .tooltip("Zapret Nova")
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| on_tray_menu(app, event.id.as_ref()))
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main(tray.app_handle());
                    }
                });
            if let Some(icon) = icon {
                builder = builder.icon(icon);
            }
            let _ = builder.build(app);
            refresh_tray(&handle);

            // Keep a mirror of engine log lines for late-joining UI.
            let listener_handle = handle.clone();
            app.listen("engine-log", move |event| {
                let Ok(line) = serde_json::from_str::<String>(event.payload()) else {
                    return;
                };
                let state = listener_handle.state::<AppState>();
                if let Ok(mut logs) = state.logs.lock() {
                    logs.push(line);
                    if logs.len() > 1000 {
                        let extra = logs.len() - 1000;
                        logs.drain(0..extra);
                    }
                }
            });

            let evt_handle = handle.clone();
            app.listen("engine-event", move |_event| {
                let _ = evt_handle.emit("runtime-changed", serde_json::Value::Null);
            });

            let conflict_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    let items = diag::detect_conflicts().await;
                    if let Some(state) = conflict_handle.try_state::<AppState>() {
                        *state.conflicts.lock().unwrap() = items;
                    }
                    tokio::time::sleep(std::time::Duration::from_secs(45)).await;
                }
            });

            // Telegram proxy, if the user wants it running with the app.
            if cfg.tg_enabled {
                let tg_handle = handle.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
                    if let Some(state) = tg_handle.try_state::<AppState>() {
                        let cfg = state.cfg.0.lock().unwrap().clone();
                        let _ = tgproxy::start(&cfg).await;
                    }
                });
            }

            // Restore the tail of the previous session's log so the Журнал window
            // is useful right after a restart.
            if let Some(state) = handle.try_state::<AppState>() {
                if let Ok(text) = std::fs::read_to_string(paths::winws_log()) {
                    let all: Vec<&str> = text.lines().collect();
                    let start = all.len().saturating_sub(400);
                    let mut logs = state.logs.lock().unwrap();
                    for line in &all[start..] {
                        logs.push((*line).to_string());
                    }
                }
            }

            let _ = autostart::sync(cfg.run_at_login);

            let launch_minimized =
                cfg.start_minimized || std::env::args().any(|a| a == "--minimized");
            if launch_minimized {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.hide();
                }
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                let close_to_tray = app
                    .try_state::<AppState>()
                    .map(|s| s.cfg.0.lock().unwrap().close_to_tray)
                    .unwrap_or(false);
                if close_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                } else {
                    api.prevent_close();
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        shutdown(&app).await;
                        app.exit(0);
                    });
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            engine_check,
            engine_install,
            set_config,
            start_bypass,
            stop_bypass,
            force_cleanup,
            run_diagnostics,
            run_tune,
            cancel_tune,
            last_tune_result,
            read_user_list,
            write_user_list,
            open_folder,
            clear_logs,
            quit_app,
            reconnect_host,
            hide_window,
            hosts_read,
            hosts_save,
            hosts_backup,
            hosts_restore,
            export_strategy,
            import_strategies,
            test_strategy,
            tg_status,
            tg_check,
            tg_install,
            tg_start,
            tg_stop,
            tg_logs,
            tg_regen_secret,
            copy_text,
            open_link
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}