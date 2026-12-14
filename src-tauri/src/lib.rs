pub mod ai;
pub mod autostart;
pub mod autotune;
pub mod config;
pub mod diag;
pub mod elevate;
pub mod engine;
pub mod host;
pub mod netmon;
pub mod paths;
pub mod schedule;
pub mod strategy;
pub mod tgproxy;
pub mod update;
pub mod zapret2;

use serde::Serialize;
use std::os::windows::process::CommandExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, State, WindowEvent};
use tauri::Listener;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tauri_plugin_notification::NotificationExt;
use log::{debug, info, warn, error};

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
    availability: Mutex<Vec<bool>>,
    network: Mutex<netmon::Network>,
    compact: Mutex<bool>,
    /// Result of the update that was in progress when the app last closed.
    update_note: Mutex<Option<UpdateNote>>,
    /// Set when the user stops the Telegram proxy on purpose, so the health
    /// watcher does not immediately start it again.
    tg_manual_stop: Mutex<bool>,
}

/// Shown once after a restart that followed an update attempt.
struct UpdateNote {
    ok: bool,
    version: String,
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
    stats: config::Stats,
    availability: Vec<bool>,
    network: netmon::Network,
    app_version: String,
    compact: bool,
    /// False when the app itself is not elevated (the helper still asks for
    /// UAC, but some setups need the whole app restarted as administrator).
    elevated: bool,
    /// Set once, right after an update, so the UI can confirm or reject it.
    updated_to: Option<String>,
    update_failed: Option<String>,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn strategies_for(cfg: &Config) -> Vec<Strategy> {
    let tcp = cfg.game_tcp_effective();
    let udp = cfg.game_udp_effective();
    if cfg.engine == "zapret2" {
        if !zapret2::ready() {
            return Vec::new();
        }
        // Built-in profiles take the raw game lists; the shared `.bat`
        // substitution trick ("12" for disabled) is not needed here.
        let (game_tcp, game_udp) = if cfg.game_filter {
            (cfg.game_tcp.clone(), cfg.game_udp.clone())
        } else {
            (String::new(), String::new())
        };
        let list = zapret2::strategies(&game_tcp, &game_udp);
        return list
            .into_iter()
            .map(|mut s| {
                s.args = strategy::with_ipset(&s.args, cfg.ipset_enabled);
                s
            })
            .collect();
    }
    if !autotune::engine_ready() {
        return Vec::new();
    }
    let engine = paths::engine_dir();
    let mut list = strategy::scan(&engine, &tcp, &udp);
    list.extend(strategy::scan_custom(&engine, &tcp, &udp));
    for s in list.iter_mut() {
        s.args = strategy::with_ipset(&s.args, cfg.ipset_enabled);
    }
    list
}

fn engine_ready_for(engine: &str) -> bool {
    autotune::engine_ready_for(engine)
}

fn driver_ready_for(engine: &str) -> bool {
    if engine == "zapret2" {
        zapret2::driver_ready()
    } else {
        engine::driver_ready()
    }
}

/// Downloads the engine selected in the config.
async fn install_engine(
    app: &AppHandle,
    engine: &str,
    version: Option<String>,
) -> Result<engine::Release, String> {
    if engine == "zapret2" {
        zapret2::install(Some(app), version).await
    } else {
        engine::install(Some(app), version).await
    }
}

/// PID of winws.exe or winws2.exe, preferring the selected engine.
async fn running_pid(engine: &str) -> Option<u32> {
    let primary = if engine == "zapret2" { "winws2.exe" } else { "winws.exe" };
    let secondary = if engine == "zapret2" { "winws.exe" } else { "winws2.exe" };
    if let Some(pid) = diag::tasklist_pid(primary).await {
        return Some(pid);
    }
    diag::tasklist_pid(secondary).await
}

async fn runtime_now(state: &State<'_, AppState>) -> Runtime {
    let (service_installed, service_state) = diag::service_info(SERVICE_NAME).await;
    let service_running = service_state.as_deref() == Some("RUNNING");
    let client = state.host.try_lock().ok().and_then(|g| g.as_ref().cloned());
    let engine = state.cfg.0.lock().unwrap().engine.clone();

    let mut pid: Option<u32> = None;
    let mut mode = "off";

    if service_running {
        mode = "service";
        pid = running_pid(&engine).await;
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
        if let Some(found) = running_pid(&engine).await {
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
    let note = state.update_note.lock().unwrap().take();
    let engine_info = EngineInfo {
        installed: engine_ready_for(&cfg.engine),
        version: if cfg.engine == "zapret2" {
            paths::installed_engine2_version()
        } else {
            paths::installed_version()
        },
        path: if cfg.engine == "zapret2" {
            paths::engine2_dir()
        } else {
            paths::engine_dir()
        }
        .to_string_lossy()
        .to_string(),
    };
    Ok(Snapshot {
        config: cfg,
        engine: engine_info,
        strategies,
        runtime,
        busy,
        logs,
        conflicts,
        tg,
        stats: state.cfg.0.lock().unwrap().stats.clone(),
        availability: state.availability.lock().unwrap().clone(),
        network: state.network.lock().unwrap().clone(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        compact: *state.compact.lock().unwrap(),
        elevated: elevate::is_admin(),
        updated_to: note.as_ref().filter(|n| n.ok).map(|n| n.version.clone()),
        update_failed: note
            .as_ref()
            .filter(|n| !n.ok)
            .map(|n| n.version.clone()),
    })
}

#[tauri::command]
async fn engine_check(state: State<'_, AppState>) -> Result<engine::Release, String> {
    let engine = state.cfg.0.lock().unwrap().engine.clone();
    if engine == "zapret2" {
        zapret2::fetch_latest().await
    } else {
        engine::fetch_latest().await
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct QuickCheck {
    summary: autotune::ProbeSummary,
    probes: Vec<autotune::Probe>,
    bypass_running: bool,
}

/// One-click "does the bypass actually work" check for the main screen.
#[tauri::command]
async fn quick_check(state: State<'_, AppState>) -> Result<QuickCheck, String> {
    let custom = { state.cfg.0.lock().unwrap().custom_sites.clone() };
    let http = autotune::http_probe_client();
    let probes = autotune::probe_quick(&http, &custom).await;
    let summary = autotune::summarize(&probes);
    let bypass_running = runtime_now(&state).await.running;
    Ok(QuickCheck {
        summary,
        probes,
        bypass_running,
    })
}

#[tauri::command]
async fn engine_install(
    app: AppHandle,
    state: State<'_, AppState>,
    version: Option<String>,
) -> Result<Snapshot, String> {
    engine_install_impl(app, state, version).await
}

/// Shared implementation of install and repair: stops the bypass, swaps the
/// engine tree, then keeps the selected strategy and resumes the bypass.
async fn engine_install_impl(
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
    let resume = running_state(&app).await;
    let engine = state.cfg.0.lock().unwrap().engine.clone();
    let result = async {
        // WinDivert holds the binaries, so stop the bypass before swapping files.
        if let Some(client) = state.host.lock().await.clone() {
            let _ = client
                .call(serde_json::json!({ "cmd": "service", "op": "stop", "name": SERVICE_NAME }))
                .await;
            let _ = client.call(serde_json::json!({ "cmd": "stop" })).await;
        }
        install_engine(&app, &engine, version).await
    }
    .await;
    *state.busy.lock().unwrap() = None;

    match result {
        Ok(_release) => {
            let mut cfg = state.cfg.0.lock().unwrap().clone();
            // An engine update can add or drop strategies. Keep the user's pick
            // when it is still present instead of clearing it on every update.
            let still_there = cfg
                .selected_strategy
                .as_ref()
                .is_some_and(|sel| strategies_for(&cfg).iter().any(|s| &s.name == sel));
            if !still_there {
                cfg.selected_strategy = None;
            }
            config::save(&cfg);
            *state.cfg.0.lock().unwrap() = cfg;
            // Bring the bypass back if it was on before the update.
            if let Some((id, mode)) = resume {
                let _ = start_impl(&app, id, mode).await;
            }
            get_snapshot(state).await
        }
        Err(err) => Err(err),
    }
}

/// Checks that the selected engine has all the files it needs.
#[tauri::command]
async fn engine_verify(state: State<'_, AppState>) -> Result<engine::EngineHealth, String> {
    let engine = state.cfg.0.lock().unwrap().engine.clone();
    Ok(engine::health(&engine))
}

/// Re-downloads the version that is currently installed, replacing a tree that
/// lost files (antivirus, failed update, partial cleanup).
#[tauri::command]
async fn engine_repair(app: AppHandle, state: State<'_, AppState>) -> Result<Snapshot, String> {
    let engine = state.cfg.0.lock().unwrap().engine.clone();
    let version = if engine == "zapret2" {
        paths::installed_engine2_version()
    } else {
        paths::installed_version()
    };
    engine_install_impl(app, state, version).await
}

/// Refreshes the IPSet list from the upstream repo.
#[tauri::command]
async fn ipset_refresh(state: State<'_, AppState>) -> Result<usize, String> {
    let engine = state.cfg.0.lock().unwrap().engine.clone();
    engine::refresh_ipset(&engine).await
}

/// Re-registers the global hotkey according to the current config.
fn apply_hotkey(app: &AppHandle) {
    let (enabled, combo) = app
        .try_state::<AppState>()
        .map(|s| {
            let cfg = s.cfg.0.lock().unwrap();
            (cfg.hotkey_enabled, cfg.hotkey.clone())
        })
        .unwrap_or((false, String::new()));

    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    if enabled {
        if let Ok(shortcut) = combo.trim().parse::<Shortcut>() {
            let _ = gs.register(shortcut);
        }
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
    let engine_changed = cfg.engine != prev.engine;
    if engine_changed {
        // Strategies belong to one engine; never carry a stale pick across.
        cfg.selected_strategy = None;
        cfg.resume_bypass = None;
    }
    if cfg.update_check_enabled != prev.update_check_enabled
        || cfg.update_check_interval != prev.update_check_interval
    {
        // A new setting applies right away instead of after the old interval.
        cfg.last_update_check = None;
    }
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
    if cfg.hotkey_enabled != prev.hotkey_enabled || cfg.hotkey != prev.hotkey {
        apply_hotkey(&app);
    }

    // A new port or secret only takes effect after the proxy restarts.
    if (cfg.tg_port != prev.tg_port || cfg.tg_secret != prev.tg_secret)
        && tgproxy::status(&cfg).running
    {
        let _ = tgproxy::restart(&cfg).await;
    }
    // Turning "run with the app" back on clears an earlier manual stop.
    if cfg.tg_enabled && !prev.tg_enabled {
        *state.tg_manual_stop.lock().unwrap() = false;
    }
    if engine_changed {
        let _ = stop_impl(&app).await;
    }
    Ok(cfg)
}

fn notify(app: &AppHandle, title: &str, body: &str) {
    let enabled = app
        .try_state::<AppState>()
        .map(|s| s.cfg.0.lock().unwrap().notifications)
        .unwrap_or(false);
    if !enabled {
        return;
    }
    let _ = app.notification().builder().title(title).body(body).show();
}

fn accumulate_uptime(app: &AppHandle) {
    let state = app.state::<AppState>();
    let since = state.started_at.lock().unwrap().take();
    if let Some(since) = since {
        let secs = now_secs().saturating_sub(since);
        let mut cfg = state.cfg.0.lock().unwrap();
        cfg.stats.total_seconds = cfg.stats.total_seconds.saturating_add(secs);
        config::save(&cfg);
    }
}

fn bump_stats(app: &AppHandle, f: impl FnOnce(&mut config::Stats)) {
    let state = app.state::<AppState>();
    let mut cfg = state.cfg.0.lock().unwrap();
    f(&mut cfg.stats);
    config::save(&cfg);
}

async fn start_impl(app: &AppHandle, id: String, mode: String) -> Result<Runtime, String> {
    let state = app.state::<AppState>();
    let cfg = { state.cfg.0.lock().unwrap().clone() };
    info!("Starting bypass with strategy={}, mode={}, engine={}", id, mode, cfg.engine);
    
    // A missing WinDivert driver (removed by a cleaner or antivirus, or left
    // behind by a half-finished engine update) makes the engine die with
    // "cannot find the file specified". Re-fetch it instead of failing with a
    // cryptic log line.
    if !engine_ready_for(&cfg.engine) || !driver_ready_for(&cfg.engine) {
        let detail = if engine_ready_for(&cfg.engine) {
            warn!("WinDivert driver missing, reinstalling...");
            "Восстановление драйвера WinDivert"
        } else {
            warn!("Engine not ready, reinstalling...");
            "Установка движка"
        };
        let _ = app.emit(
            "engine-progress",
            serde_json::json!({ "stage": "repair", "detail": detail }),
        );
        install_engine(app, &cfg.engine, None)
            .await
            .map_err(|e| {
                error!("Engine repair failed: {}", e);
                format!("Не удалось восстановить движок: {e}")
            })?;
    }
    let (exe, cwd) = autotune::winws_paths(&cfg.engine)
        .ok_or("Движок не установлен — скачайте его")?;
    let strategies = strategies_for(&cfg);
    let chosen = strategies
        .iter()
        .find(|s| s.id == id)
        .cloned()
        .ok_or("Стратегия не найдена")?;
    debug!("Selected strategy: {} ({})", chosen.name, chosen.id);

    let client = host::ensure(app).await?;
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
    bump_stats(app, |s| s.starts = s.starts.saturating_add(1));

    let mut cfg = cfg;
    cfg.selected_strategy = Some(chosen.id);
    cfg.mode = mode;
    config::save(&cfg);
    *state.cfg.0.lock().unwrap() = cfg;

    tokio::time::sleep(Duration::from_millis(500)).await;
    let rt = runtime_now(&state).await;
    let _ = app.emit("runtime-changed", ());
    if !rt.running {
        let msg = "Движок остановился сразу после запуска — причина в разделе «Журнал»";
        notify(app, "Zapret Nova", "Не удалось запустить обход");
        return Err(msg.into());
    }
    refresh_tray(app);
    notify(app, "Zapret Nova", "Обход включён");
    Ok(rt)
}

async fn stop_impl(app: &AppHandle) -> Result<Runtime, String> {
    let state = app.state::<AppState>();
    let was_running = runtime_now(&state).await.running;
    info!("Stopping bypass (was_running={})", was_running);

    // A helper from an earlier session may be gone while its winws.exe still
    // runs. Asking for elevation is then the only way to stop an elevated
    // process, so make sure a helper exists whenever something is running.
    let mut client = state.host.lock().await.clone();
    let (service_installed, _) = diag::service_info(SERVICE_NAME).await;
    if client.is_none() && (was_running || service_installed) {
        // Elevate once, up front. Without the helper an elevated winws.exe or a
        // registered service cannot be stopped at all (UAC cancellation ends here).
        match host::ensure(app).await {
            Ok(fresh) => {
                *state.host.lock().await = Some(fresh.clone());
                client = Some(fresh);
            }
            Err(e) => {
                error!("Failed to elevate for stop: {}", e);
                return Err(format!(
                    "Нужны права администратора, чтобы остановить обход: {e}"
                ))
            }
        }
    }

    if let Some(client) = &client {
        let _ = client
            .call(serde_json::json!({ "cmd": "service", "op": "remove", "name": SERVICE_NAME }))
            .await;
        let _ = client.call(serde_json::json!({ "cmd": "stop" })).await;
    }

    // Give WinDivert time to unload, then check reality instead of flags.
    let mut rt = runtime_now(&state).await;
    for attempt in 0..4 {
        if !rt.running {
            break;
        }
        if attempt == 2 {
            // Process exit can lag behind the kill request; force one last try
            // before reporting a failure.
            if let Some(client) = state.host.lock().await.clone() {
                let _ = client.call(serde_json::json!({ "cmd": "kill" })).await;
            }
        }
        tokio::time::sleep(Duration::from_millis(450)).await;
        rt = runtime_now(&state).await;
    }

    if rt.running {
        // Keep the uptime clock and the selected strategy: the bypass is still
        // live, so pretending it stopped would corrupt the statistics.
        let _ = app.emit("runtime-changed", ());
        refresh_tray(app);
        return Err(format!(
            "Движок всё ещё работает (PID {}) — нажмите «Остановить и удалить движок» в настройках",
            rt.pid.unwrap_or(0)
        ));
    }

    accumulate_uptime(app);
    *state.started_at.lock().unwrap() = None;
    *state.active_strategy.lock().unwrap() = None;
    let _ = app.emit("runtime-changed", ());
    refresh_tray(app);
    notify(app, "Zapret Nova", "Обход выключен");
    Ok(rt)
}

/// Returns the strategy id and mode of the bypass that is running right now.
async fn running_state(app: &AppHandle) -> Option<(String, String)> {
    let state = app.state::<AppState>();
    let rt = runtime_now(&state).await;
    if !rt.running {
        return None;
    }
    let id = rt
        .strategy
        .clone()
        .or_else(|| state.cfg.0.lock().unwrap().selected_strategy.clone())?;
    let mode = if rt.mode == "service" { "service" } else { "host" }.to_string();
    Some((id, mode))
}

/// Records the running strategy so the next launch can bring it back after an
/// update stopped it (engine swap in-session or the app installer relaunch).
async fn remember_resume(app: &AppHandle) {
    let Some((id, _)) = running_state(app).await else {
        return;
    };
    let state = app.state::<AppState>();
    let mut cfg = state.cfg.0.lock().unwrap();
    if cfg.resume_bypass.is_none() {
        cfg.resume_bypass = Some(id);
        config::save(&cfg);
    }
}

async fn toggle_impl(app: &AppHandle) {
    let state = app.state::<AppState>();
    let rt = runtime_now(&state).await;
    if rt.running {
        let _ = stop_impl(app).await;
    } else {
        let cfg = state.cfg.0.lock().unwrap().clone();
        let id = cfg
            .selected_strategy
            .clone()
            .or_else(|| strategies_for(&cfg).first().map(|s| s.id.clone()));
        if let Some(id) = id {
            let _ = start_impl(app, id, cfg.mode).await;
        }
    }
}

#[tauri::command]
async fn start_bypass(
    app: AppHandle,
    _state: State<'_, AppState>,
    id: String,
    mode: String,
) -> Result<Runtime, String> {
    start_impl(&app, id, mode).await
}

#[tauri::command]
async fn stop_bypass(app: AppHandle, _state: State<'_, AppState>) -> Result<Runtime, String> {
    stop_impl(&app).await
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ApplyOutcome {
    runtime: Runtime,
    reachable: bool,
    reverted: bool,
    /// Whether a real YouTube segment loaded through the new strategy.
    video_ok: Option<bool>,
}

/// Applies a strategy, verifies connectivity within `check_secs` (default 15)
/// and automatically falls back to the previous one when the new strategy
/// leaves the user offline (A/B trial).
#[tauri::command]
async fn apply_strategy_safe(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    mode: String,
    check_secs: Option<u64>,
) -> Result<ApplyOutcome, String> {
    {
        let mut busy = state.busy.lock().unwrap();
        if busy.is_some() {
            return Err("Другая операция уже выполняется".into());
        }
        *busy = Some("apply".into());
    }
    let previous = running_state(&app).await;
    let original_selected = state.cfg.0.lock().unwrap().selected_strategy.clone();

    let result = async {
        let rt = start_impl(&app, id.clone(), mode.clone()).await?;

        let deadline = now_secs() + check_secs.unwrap_or(15).clamp(5, 60);
        let mut reachable = false;
        loop {
            let (count, total) = netmon::reachability().await;
            if total > 0 && count > 0 {
                reachable = true;
                break;
            }
            if now_secs() >= deadline {
                break;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }

        if reachable {
            let http = autotune::http_probe_client();
            let video_ok = match tokio::time::timeout(
                Duration::from_secs(12),
                autotune::probe_video(&http),
            )
            .await
            {
                Ok(probe) => {
                    if probe.skipped {
                        None
                    } else {
                        Some(probe.ok)
                    }
                }
                Err(_) => Some(false),
            };
            return Ok(ApplyOutcome {
                runtime: rt,
                reachable: true,
                reverted: false,
                video_ok,
            });
        }

        // The new strategy did not restore connectivity — go back.
        if let Some((prev_id, prev_mode)) = previous {
            let _ = start_impl(&app, prev_id, prev_mode).await;
            Ok(ApplyOutcome {
                runtime: runtime_now(&state).await,
                reachable: false,
                reverted: true,
                video_ok: None,
            })
        } else {
            let _ = stop_impl(&app).await;
            {
                let mut cfg = state.cfg.0.lock().unwrap();
                cfg.selected_strategy = original_selected;
                config::save(&cfg);
            }
            Ok(ApplyOutcome {
                runtime: runtime_now(&state).await,
                reachable: false,
                reverted: false,
                video_ok: None,
            })
        }
    }
    .await;

    *state.busy.lock().unwrap() = None;
    refresh_tray(&app);
    result
}

/// Applies the DoH / IPv6 toggles to Windows through the elevated helper.
#[tauri::command]
async fn apply_network_tweaks(
    app: AppHandle,
    state: State<'_, AppState>,
    doh_enabled: bool,
    ipv6_disabled: bool,
) -> Result<(), String> {
    let client = host_client(&app, &state).await?;
    client
        .call(serde_json::json!({ "cmd": "doh", "enable": doh_enabled }))
        .await?;
    client
        .call(serde_json::json!({ "cmd": "ipv6", "enable": !ipv6_disabled }))
        .await?;
    Ok(())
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
    for image in ["winws.exe", "winws2.exe"] {
        let _ = std::process::Command::new("taskkill")
            .args(["/IM", image, "/F"])
            .creation_flags(0x0800_0000)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    accumulate_uptime(&app);
    *state.started_at.lock().unwrap() = None;
    *state.active_strategy.lock().unwrap() = None;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let rt = runtime_now(&state).await;
    refresh_tray(&app);
    let _ = app.emit("runtime-changed", ());
    Ok(rt)
}

/// Fully removes both engine trees (classic + zapret2) and their rollback
/// copies. User lists are kept in `lists-keep`, config and strategies stay.
#[tauri::command]
async fn engine_remove(app: AppHandle, state: State<'_, AppState>) -> Result<Runtime, String> {
    let client = host::ensure(&app).await?;
    *state.host.lock().await = Some(client.clone());
    let _ = client
        .call(serde_json::json!({ "cmd": "service", "op": "remove", "name": SERVICE_NAME }))
        .await;
    let _ = client.call(serde_json::json!({ "cmd": "stop" })).await;
    tokio::time::sleep(Duration::from_millis(300)).await;

    let removed = engine::remove_installed();
    accumulate_uptime(&app);
    *state.started_at.lock().unwrap() = None;
    *state.active_strategy.lock().unwrap() = None;
    let rt = runtime_now(&state).await;
    refresh_tray(&app);
    let _ = app.emit("runtime-changed", ());
    if removed {
        Ok(rt)
    } else {
        Err("Движок не был установлен".into())
    }
}

/// Unregisters the WinDivert kernel service and deletes its driver files.
/// The next bypass start installs a fresh driver automatically.
#[tauri::command]
async fn driver_remove(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let client = host::ensure(&app).await?;
    *state.host.lock().await = Some(client.clone());
    let _ = client.call(serde_json::json!({ "cmd": "stop" })).await;
    client
        .call(serde_json::json!({ "cmd": "windivert", "op": "remove" }))
        .await?;
    engine::remove_driver_files();
    *state.started_at.lock().unwrap() = None;
    *state.active_strategy.lock().unwrap() = None;
    refresh_tray(&app);
    let _ = app.emit("runtime-changed", ());
    Ok(())
}

/// Clears logs, temporary files and the saved tune report.
#[tauri::command]
async fn traces_clear() -> Result<(), String> {
    engine::clear_traces();
    Ok(())
}

/// Asks the optional AI helper (user's own OpenAI-compatible key).
#[tauri::command]
async fn ai_ask(
    state: State<'_, AppState>,
    messages: Vec<ai::AiMessage>,
    context: Option<String>,
) -> Result<String, String> {
    let cfg = state.cfg.0.lock().unwrap().clone();
    ai::ask(&cfg, messages, context).await
}

#[tauri::command]
async fn run_diagnostics(state: State<'_, AppState>) -> Result<Vec<diag::Check>, String> {
    let (custom, engine) = {
        let cfg = state.cfg.0.lock().unwrap();
        (cfg.custom_sites.clone(), cfg.engine.clone())
    };
    Ok(diag::run_all(&custom, &engine).await)
}

#[tauri::command]
async fn run_tune(
    app: AppHandle,
    _state: State<'_, AppState>,
    ids: Vec<String>,
) -> Result<TuneReport, String> {
    tune_now(&app, ids).await
}

/// Shared by the Tune tab and the tray "Auto-tune" action.
async fn tune_now(app: &AppHandle, ids: Vec<String>) -> Result<TuneReport, String> {
    let state = app.state::<AppState>();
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
    let (exe, cwd) = autotune::winws_paths(&cfg.engine).ok_or("Движок не установлен")?;

    let confirm = ids.is_empty();
    let result = autotune::run(
        app.clone(),
        state.cancel.clone(),
        ids,
        strategies,
        exe,
        cwd,
        SERVICE_NAME.to_string(),
        cfg.custom_sites.clone(),
        cfg.tune_custom_only,
        confirm,
    )
    .await;

    *state.busy.lock().unwrap() = None;

    if let Ok(report) = &result {
        let mut cfg = { state.cfg.0.lock().unwrap().clone() };
        cfg.last_tune = Some(report.clone());
        config::save(&cfg);
        *state.cfg.0.lock().unwrap() = cfg;
        refresh_tray(app);
    }
    accumulate_uptime(app);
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

/// Notification-area icon: a rounded tile in the status colour with a white
/// lightning bolt. Green = bypass on, grey = off, amber = busy.
fn status_icon(running: bool, busy: bool) -> Image<'static> {
    fn in_poly(x: f32, y: f32, poly: &[(f32, f32)]) -> bool {
        let mut inside = false;
        let mut j = poly.len() - 1;
        for i in 0..poly.len() {
            let (xi, yi) = poly[i];
            let (xj, yj) = poly[j];
            if (yi > y) != (yj > y)
                && x < (xj - xi) * (y - yi) / (yj - yi) + xi
            {
                inside = !inside;
            }
            j = i;
        }
        inside
    }

    const BOLT: [(f32, f32); 6] = [
        (19.6, 2.6),
        (8.4, 18.2),
        (14.8, 18.2),
        (12.4, 29.4),
        (23.6, 13.8),
        (17.2, 13.8),
    ];
    let (r, g, b) = if busy {
        (245u8, 158u8, 11u8)
    } else if running {
        (34u8, 197u8, 94u8)
    } else {
        (100u8, 116u8, 139u8)
    };
    let mut rgba = vec![0u8; 32 * 32 * 4];
    for y in 0..32u32 {
        for x in 0..32u32 {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let idx = ((y * 32 + x) * 4) as usize;
            // Signed distance to a rounded square, for a soft edge.
            let qx = (px - 16.0).abs() - 7.0;
            let qy = (py - 16.0).abs() - 7.0;
            let dist = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - 6.0;
            if dist > 0.5 {
                continue;
            }
            let alpha = if dist > -0.5 {
                ((0.5 - dist) * 255.0).clamp(0.0, 255.0) as u8
            } else {
                255
            };
            if in_poly(px, py, &BOLT) {
                rgba[idx] = 250;
                rgba[idx + 1] = 250;
                rgba[idx + 2] = 252;
                rgba[idx + 3] = 255;
            } else {
                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
                rgba[idx + 3] = alpha;
            }
        }
    }
    Image::new_owned(rgba, 32, 32)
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
    let compact = MenuItem::with_id(
        app,
        "tray-compact",
        if ru { "Компактный режим" } else { "Compact mode" },
        true,
        None::<&str>,
    )?;
    let tg = MenuItem::with_id(
        app,
        "tray-tg",
        if ru { "Telegram-прокси" } else { "Telegram proxy" },
        true,
        None::<&str>,
    )?;
    let check = MenuItem::with_id(
        app,
        "tray-check",
        if ru { "Проверить обход" } else { "Check bypass" },
        true,
        None::<&str>,
    )?;
    let autotune = MenuItem::with_id(
        app,
        "tray-autotune",
        if ru { "Автоподбор" } else { "Auto-tune" },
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

    Menu::with_items(
        app,
        &[&show, &toggle, &check, &autotune, &compact, &tg, &submenu, &separator, &quit],
    )
}

fn refresh_tray(app: &AppHandle) {
    if let Ok(menu) = tray_menu(app) {
        if let Some(tray) = app.tray_by_id("main") {
            let _ = tray.set_menu(Some(menu));

            let (running, busy, ru, strategy, since) = app
                .try_state::<AppState>()
                .map(|s| {
                    let cfg = s.cfg.0.lock().unwrap();
                    let active = s.active_strategy.lock().unwrap().clone();
                    let since = *s.started_at.lock().unwrap();
                    let running = active.is_some();
                    let name = active
                        .clone()
                        .or_else(|| cfg.selected_strategy.clone())
                        .and_then(|id| strategies_for(&cfg).into_iter().find(|x| x.id == id))
                        .map(|x| x.name)
                        .unwrap_or_else(|| "—".to_string());
                    (
                        running,
                        s.busy.lock().unwrap().is_some(),
                        cfg.locale != "en",
                        name,
                        since,
                    )
                })
                .unwrap_or((false, false, true, "—".to_string(), None));

            let uptime = since
                .map(|s| now_secs().saturating_sub(s))
                .filter(|_| running);
            let tip = if busy {
                if ru { "Zapret Nova — выполняется…".to_string() } else { "Zapret Nova — working…".to_string() }
            } else if running {
                let up = uptime
                    .map(|s| {
                        let m = s / 60;
                        let h = m / 60;
                        if h > 0 {
                            format!("{h}ч {m:02}м")
                        } else {
                            format!("{m}м")
                        }
                    })
                    .unwrap_or_default();
                if ru {
                    if up.is_empty() {
                        format!("Zapret Nova — обход включён · {strategy}")
                    } else {
                        format!("Zapret Nova — обход включён · {strategy} · {up}")
                    }
                } else if up.is_empty() {
                    format!("Zapret Nova — bypass on · {strategy}")
                } else {
                    format!("Zapret Nova — bypass on · {strategy} · {up}")
                }
            } else if ru {
                "Zapret Nova — обход выключен".to_string()
            } else {
                "Zapret Nova — bypass off".to_string()
            };
            let _ = tray.set_icon(Some(status_icon(running, busy)));
            let _ = tray.set_tooltip(Some(tip));
        }
    }
}

fn on_tray_menu(app: &AppHandle, id: &str) {
    match id {
        "tray-show" => show_main(app),
        "tray-compact" => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let state = app.state::<AppState>();
                let _ = set_compact_inner(&app, &state, true);
            });
        }
        "tray-tg" => {
            show_main(app);
            let _ = app.emit("goto-tab", "telegram");
        }
        "tray-check" => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let custom = {
                    let state = app.state::<AppState>();
                    state.cfg.0.lock().unwrap().custom_sites.clone()
                };
                let http = autotune::http_probe_client();
                let probes = autotune::probe_quick(&http, &custom).await;
                let summary = autotune::summarize(&probes);
                let ru = {
                    let state = app.state::<AppState>();
                    state.cfg.0.lock().unwrap().locale != "en"
                };
                let body = if ru {
                    format!("Доступно {}/{} сайтов", summary.ok, summary.total)
                } else {
                    format!("{}/{} sites reachable", summary.ok, summary.total)
                };
                notify(&app, "Zapret Nova", &body);
                let _ = app.emit(
                    "quick-check-done",
                    serde_json::json!({ "summary": summary, "probes": probes }),
                );
            });
        }
        "tray-autotune" => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                match tune_now(&app, Vec::new()).await {
                    Ok(report) => {
                        let best = report.best.clone().unwrap_or_default();
                        let ru = {
                            let state = app.state::<AppState>();
                            state.cfg.0.lock().unwrap().locale != "en"
                        };
                        let body = if best.is_empty() {
                            if ru { "Автоподбор завершён".to_string() } else { "Auto-tune finished".to_string() }
                        } else if ru {
                            format!("Лучшая стратегия: {best}")
                        } else {
                            format!("Best strategy: {best}")
                        };
                        notify(&app, "Zapret Nova", &body);
                        let _ = app.emit("goto-tab", "tune");
                    }
                    Err(e) => notify(&app, "Zapret Nova", &e),
                }
            });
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
                toggle_impl(&app).await;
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
                        let _ = start_impl(&app, strat_id, cfg.mode).await;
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
    if found.file.is_empty() {
        // Built-in engine profiles have no source file: export the command line.
        let base = found
            .name
            .chars()
            .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect::<String>();
        let dest = paths::exports_dir().join(format!("{base}.txt"));
        std::fs::write(&dest, &found.args).map_err(|e| format!("Не удалось сохранить: {e}"))?;
        return Ok(dest.to_string_lossy().to_string());
    }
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
    let result = match autotune::winws_paths(&cfg.engine) {
        Some((exe, cwd)) => {
            autotune::run(
                app.clone(),
                state.cancel.clone(),
                vec![id],
                strategies,
                exe,
                cwd,
                SERVICE_NAME.to_string(),
                cfg.custom_sites.clone(),
                cfg.tune_custom_only,
                false,
            )
            .await
        }
        None => Err("Движок не установлен".into()),
    };
    *state.busy.lock().unwrap() = None;

    let report = result?;
    if was_running {
        if let Some(prev) = previous {
            let _ = start_impl(&app, prev, cfg.mode.clone()).await;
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
    *state.tg_manual_stop.lock().unwrap() = false;
    refresh_tray(&app);
    Ok(st)
}

#[tauri::command]
async fn tg_stop(app: AppHandle, state: State<'_, AppState>) -> Result<tgproxy::TgStatus, String> {
    tgproxy::stop();
    *state.tg_manual_stop.lock().unwrap() = true;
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
        "engine2" => paths::engine2_dir(),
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
                Duration::from_secs(3),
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

/// Relaunches the whole app elevated. The current instance only exits after
/// Windows accepted the UAC prompt, so a cancelled prompt keeps it running.
#[tauri::command]
async fn app_restart_admin(app: AppHandle) -> Result<(), String> {
    if elevate::is_admin() {
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| exe.clone());
    elevate::run_elevated_window(&exe, "", &dir)?;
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

// ---------------------------------------------------------------------------
// Compact mode
// ---------------------------------------------------------------------------

fn set_compact_inner(
    app: &AppHandle,
    state: &State<'_, AppState>,
    on: bool,
) -> Result<(), String> {
    let Some(w) = app.get_webview_window("main") else {
        return Err("окно не найдено".into());
    };
    if on {
        let _ = w.set_resizable(false);
        let _ = w.set_min_size(Some(tauri::Size::Logical(LogicalSize::new(360.0, 150.0))));
        let _ = w.set_size(tauri::Size::Logical(LogicalSize::new(460.0, 210.0)));
        let _ = w.set_always_on_top(true);
    } else {
        let _ = w.set_resizable(true);
        let _ = w.set_always_on_top(false);
        let _ = w.set_min_size(Some(tauri::Size::Logical(LogicalSize::new(900.0, 640.0))));
        let _ = w.set_size(tauri::Size::Logical(LogicalSize::new(1200.0, 820.0)));
        let _ = w.center();
    }
    *state.compact.lock().unwrap() = on;
    let _ = app.emit("compact-changed", on);
    refresh_tray(app);
    Ok(())
}

#[tauri::command]
fn set_compact(app: AppHandle, state: State<'_, AppState>, on: bool) -> Result<(), String> {
    set_compact_inner(&app, &state, on)
}

// ---------------------------------------------------------------------------
// Maintenance extras: diagnostics export, config backup, Discord cache
// ---------------------------------------------------------------------------

#[tauri::command]
async fn export_diagnostics(state: State<'_, AppState>) -> Result<String, String> {
    use std::fmt::Write as _;

    let custom = state.cfg.0.lock().unwrap().custom_sites.clone();
    let cfg = state.cfg.0.lock().unwrap().clone();
    let checks = diag::run_all(&custom, &cfg.engine).await;
    let logs = state.logs.lock().unwrap().clone();

    let mut out = String::new();
    let _ = writeln!(out, "Zapret Nova {} — отчёт диагностики", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(out, "Создан: {}", now_secs());
    let _ = writeln!(out, "ОС: {}", std::env::consts::OS);
    let _ = writeln!(out, "Режим: {}", cfg.mode);
    let _ = writeln!(out, "Стратегия: {:?}", cfg.selected_strategy);
    let _ = writeln!(out, "Тема: {}", cfg.theme);
    let _ = writeln!(out, "IPSet: {}\n", cfg.ipset_enabled);
    for c in &checks {
        let _ = writeln!(out, "[{}] {}", c.level, c.id);
        let _ = writeln!(out, "    {}", serde_json::to_string(&c.data).unwrap_or_default());
    }
    let _ = writeln!(out, "\n--- журнал (последние {} строк) ---", logs.len().min(300));
    for line in logs.iter().rev().take(300).rev() {
        let _ = writeln!(out, "{line}");
    }

    let path = paths::exports_dir().join(format!("diagnostics-{}.txt", now_secs()));
    std::fs::write(&path, out).map_err(|e| format!("Не удалось сохранить отчёт: {e}"))?;
    Ok(path.to_string_lossy().to_string())
}

#[tauri::command]
fn config_export() -> Result<String, String> {
    let cfg = config::load();
    let text = serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?;
    let path = paths::exports_dir().join(format!("zapret-nova-config-{}.json", now_secs()));
    std::fs::write(&path, text).map_err(|e| format!("Не удалось сохранить настройки: {e}"))?;
    Ok(path.to_string_lossy().to_string())
}

fn pick_file(filter: &str, title: &str) -> Result<Option<String>, String> {
    let script = format!(
        r#"Add-Type -AssemblyName System.Windows.Forms | Out-Null
$d = New-Object System.Windows.Forms.OpenFileDialog
$d.Filter = '{filter}'
$d.Title = '{title}'
if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{ $d.FileName }}"#
    );
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-STA", "-Command", &script])
        .creation_flags(0x0800_0000)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("Не удалось открыть диалог: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Ok(if text.is_empty() { None } else { Some(text) })
}

#[tauri::command]
async fn config_import(app: AppHandle, state: State<'_, AppState>) -> Result<Config, String> {
    let Some(path) = pick_file(
        "Zapret Nova config (*.json)|*.json|All files (*.*)|*.*",
        "Zapret Nova: выберите файл настроек",
    )?
    else {
        return Err("Импорт отменён".into());
    };
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let mut cfg: Config = serde_json::from_str(&text).map_err(|e| format!("Плохой файл: {e}"))?;
    // Whoever imports a config already knows the app; skip the wizard.
    cfg.onboarded = true;
    cfg.normalize();
    config::save(&cfg);
    *state.cfg.0.lock().unwrap() = cfg.clone();
    let _ = autostart::sync(cfg.run_at_login);
    apply_hotkey(&app);
    refresh_tray(&app);
    Ok(cfg)
}

#[tauri::command]
async fn config_reset(app: AppHandle, state: State<'_, AppState>) -> Result<Config, String> {
    let locale = state.cfg.0.lock().unwrap().locale.clone();
    let mut cfg = Config::default();
    cfg.locale = locale;
    cfg.normalize();
    config::save(&cfg);
    *state.cfg.0.lock().unwrap() = cfg.clone();
    let _ = autostart::sync(cfg.run_at_login);
    apply_hotkey(&app);
    refresh_tray(&app);
    Ok(cfg)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CleanResult {
    freed_bytes: u64,
    removed: u64,
}

#[tauri::command]
fn discord_clean() -> Result<CleanResult, String> {
    let (freed_bytes, removed) = netmon::clean_discord_cache()?;
    Ok(CleanResult {
        freed_bytes,
        removed,
    })
}

// ---------------------------------------------------------------------------
// Self-update
// ---------------------------------------------------------------------------

#[tauri::command]
async fn app_update_check() -> Result<update::AppRelease, String> {
    update::check().await
}

#[tauri::command]
async fn app_update_install(
    app: AppHandle,
    state: State<'_, AppState>,
    url: String,
    name: String,
    version: String,
    digest: Option<String>,
) -> Result<String, String> {
    let setup = name.to_ascii_lowercase().ends_with("-setup.exe");
    let path = update::download(&url, &name, digest.as_deref()).await?;
    remember_resume(&app).await;
    {
        // The next start compares this with its own version and reports the
        // outcome, because the UI is gone by the time the installer runs.
        let mut cfg = state.cfg.0.lock().unwrap();
        cfg.pending_update = Some(version);
        config::save(&cfg);
    }
    update::run_update(&path, setup)?;
    shutdown(&app).await;
    app.exit(0);
    Ok(path.to_string_lossy().to_string())
}

/// One card for every updatable piece: the app, the engine and the proxy.
#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct UpdateScan {
    app: Option<update::AppRelease>,
    app_previous: Option<update::PreviousRelease>,
    app_error: Option<String>,
    engine_latest: Option<engine::Release>,
    engine_current: Option<String>,
    engine_available: bool,
    engine_prev: Option<String>,
    engine_error: Option<String>,
    tg_latest: Option<tgproxy::TgRelease>,
    tg_current: Option<String>,
    tg_available: bool,
    tg_installed: bool,
    tg_prev: Option<String>,
    tg_error: Option<String>,
}

#[tauri::command]
async fn updates_scan(state: State<'_, AppState>) -> Result<UpdateScan, String> {
    let cfg = state.cfg.0.lock().unwrap().clone();
    let (app, previous, tg) = tokio::join!(
        update::check(),
        update::previous(),
        tgproxy::fetch_latest()
    );
    let engine = if cfg.engine == "zapret2" {
        zapret2::fetch_latest().await
    } else {
        engine::fetch_latest().await
    };

    let engine_current = if cfg.engine == "zapret2" {
        paths::installed_engine2_version()
    } else {
        paths::installed_version()
    };
    let engine_available = match (&engine, &engine_current) {
        (Ok(rel), Some(cur)) => {
            engine_ready_for(&cfg.engine) && update::is_newer_version(&rel.version, cur)
        }
        _ => false,
    };
    let engine_prev = if cfg.engine == "zapret2" {
        None
    } else {
        engine::previous_version()
    };
    let tg_state = tgproxy::status(&cfg);
    let tg_available = match (&tg, &tg_state.version) {
        (Ok(rel), Some(cur)) => tg_state.installed && update::is_newer_version(&rel.version, cur),
        _ => false,
    };

    Ok(UpdateScan {
        app: app.as_ref().ok().cloned(),
        app_previous: previous.as_ref().ok().and_then(|v| v.clone()),
        app_error: app.err(),
        engine_latest: engine.as_ref().ok().cloned(),
        engine_current,
        engine_available,
        engine_prev,
        engine_error: engine.err(),
        tg_latest: tg.as_ref().ok().cloned(),
        tg_current: tg_state.version,
        tg_available,
        tg_installed: tg_state.installed,
        tg_prev: tgproxy::previous_version(),
        tg_error: tg.err(),
    })
}

/// Updates engine and proxy in turn, then hands over to the app installer,
/// which closes the window. Progress is reported through `update-progress`.
#[tauri::command]
async fn update_all(app: AppHandle, state: State<'_, AppState>) -> Result<String, String> {
    {
        let mut busy = state.busy.lock().unwrap();
        if busy.is_some() {
            return Err("Другая операция уже выполняется".into());
        }
        *busy = Some("updates".into());
    }
    let mut done: Vec<String> = Vec::new();
    let engine_name = state.cfg.0.lock().unwrap().engine.clone();

    // 1. Engine, if a newer build exists.
    let engine_outdated = {
        let latest = if engine_name == "zapret2" {
            zapret2::fetch_latest().await
        } else {
            engine::fetch_latest().await
        };
        match latest {
            Ok(rel) => {
                let current = if engine_name == "zapret2" {
                    paths::installed_engine2_version().unwrap_or_default()
                } else {
                    paths::installed_version().unwrap_or_default()
                };
                engine_ready_for(&engine_name) && update::is_newer_version(&rel.version, &current)
            }
            Err(_) => false,
        }
    };
    if engine_outdated {
        let _ = app.emit(
            "update-progress",
            serde_json::json!({ "component": "engine", "stage": "start" }),
        );
        let resume = running_state(&app).await;
        if let Some(client) = state.host.lock().await.clone() {
            let _ = client
                .call(serde_json::json!({ "cmd": "service", "op": "stop", "name": SERVICE_NAME }))
                .await;
            let _ = client.call(serde_json::json!({ "cmd": "stop" })).await;
        }
        if let Err(e) = install_engine(&app, &engine_name, None).await {
            *state.busy.lock().unwrap() = None;
            return Err(format!("Движок: {e}"));
        }
        let mut cfg = state.cfg.0.lock().unwrap().clone();
        let still_there = cfg
            .selected_strategy
            .as_ref()
            .is_some_and(|sel| strategies_for(&cfg).iter().any(|s| &s.id == sel));
        if !still_there {
            cfg.selected_strategy = None;
        }
        config::save(&cfg);
        *state.cfg.0.lock().unwrap() = cfg;
        if let Some((id, mode)) = resume {
            let _ = start_impl(&app, id, mode).await;
        }
        done.push("engine".into());
    }

    // 2. Telegram proxy, only when it is actually installed.
    let cfg = state.cfg.0.lock().unwrap().clone();
    let tg_state = tgproxy::status(&cfg);
    let tg_outdated = match tgproxy::fetch_latest().await {
        Ok(rel) => match &tg_state.version {
            Some(cur) => tg_state.installed && update::is_newer_version(&rel.version, cur),
            None => tg_state.installed,
        },
        Err(_) => false,
    };
    if tg_outdated {
        let _ = app.emit(
            "update-progress",
            serde_json::json!({ "component": "tg", "stage": "start" }),
        );
        if let Err(e) = tgproxy::install(Some(&app)).await {
            *state.busy.lock().unwrap() = None;
            return Err(format!("Telegram-прокси: {e}"));
        }
        done.push("tg".into());
    }

    // 3. The app itself, last: the installer needs the window to be gone.
    let app_release = update::check().await.ok().filter(|r| r.available);
    if let Some(rel) = app_release {
        let _ = app.emit(
            "update-progress",
            serde_json::json!({ "component": "app", "stage": "start" }),
        );
        let setup = rel.name.to_ascii_lowercase().ends_with("-setup.exe");
        let path = match update::download(&rel.url, &rel.name, rel.digest.as_deref()).await {
            Ok(path) => path,
            Err(e) => {
                *state.busy.lock().unwrap() = None;
                return Err(e);
            }
        };
        remember_resume(&app).await;
        {
            let mut cfg = state.cfg.0.lock().unwrap();
            cfg.pending_update = Some(rel.version.clone());
            config::save(&cfg);
        }
        if let Err(e) = update::run_update(&path, setup) {
            *state.busy.lock().unwrap() = None;
            return Err(e);
        }
        shutdown(&app).await;
        app.exit(0);
    }

    *state.busy.lock().unwrap() = None;
    Ok(done.join(","))
}

#[tauri::command]
async fn engine_rollback(app: AppHandle, state: State<'_, AppState>) -> Result<Snapshot, String> {
    if state.cfg.0.lock().unwrap().engine == "zapret2" {
        return Err("Откат доступен только для классического движка".into());
    }
    {
        let mut busy = state.busy.lock().unwrap();
        if busy.is_some() {
            return Err("Другая операция уже выполняется".into());
        }
        *busy = Some("engine".into());
    }
    let resume = running_state(&app).await;
    let result = async {
        if let Some(client) = state.host.lock().await.clone() {
            let _ = client
                .call(serde_json::json!({ "cmd": "service", "op": "stop", "name": SERVICE_NAME }))
                .await;
            let _ = client.call(serde_json::json!({ "cmd": "stop" })).await;
        }
        engine::rollback(Some(&app)).await
    }
    .await;
    *state.busy.lock().unwrap() = None;
    result?;

    let mut cfg = state.cfg.0.lock().unwrap().clone();
    let still_there = cfg
        .selected_strategy
        .as_ref()
        .is_some_and(|sel| strategies_for(&cfg).iter().any(|s| &s.name == sel));
    if !still_there {
        cfg.selected_strategy = None;
    }
    config::save(&cfg);
    *state.cfg.0.lock().unwrap() = cfg;
    if let Some((id, mode)) = resume {
        let _ = start_impl(&app, id, mode).await;
    }
    refresh_tray(&app);
    get_snapshot(state).await
}

#[tauri::command]
async fn tg_rollback(app: AppHandle, state: State<'_, AppState>) -> Result<Snapshot, String> {
    {
        let mut busy = state.busy.lock().unwrap();
        if busy.is_some() {
            return Err("Другая операция уже выполняется".into());
        }
        *busy = Some("tg".into());
    }
    let result = tgproxy::rollback(Some(&app)).await;
    *state.busy.lock().unwrap() = None;
    result?;
    let snapshot = get_snapshot(state).await?;
    refresh_tray(&app);
    Ok(snapshot)
}

/// Periodic silent check. Notifies once per new release and tells the UI so
/// the header chip lights up without the user pressing anything.
async fn update_watch(app: &AppHandle) {
    let (enabled, interval, last, locale, notified, engine) = {
        let state = app.state::<AppState>();
        let cfg = state.cfg.0.lock().unwrap();
        (
            cfg.update_check_enabled,
            cfg.update_check_interval.max(1) as u64,
            cfg.last_update_check,
            cfg.locale.clone(),
            cfg.notified_updates.clone(),
            cfg.engine.clone(),
        )
    };
    // Keep the IPSet list fresh when the filter is on, independently of
    // release notifications. Applies on the next engine start.
    let ipset_stale = {
        let state = app.state::<AppState>();
        state.cfg.0.lock().unwrap().ipset_enabled
            && engine::ipset_age_days(&engine).is_some_and(|days| days >= 30)
    };
    if ipset_stale {
        if let Ok(count) = engine::refresh_ipset(&engine).await {
            let _ = app.emit("ipset-refreshed", count);
        }
    }
    if !enabled {
        return;
    }
    let now = now_secs();
    if let Some(last) = last {
        if now < last.saturating_add(interval * 3600) {
            return;
        }
    }

    let app_new = update::check()
        .await
        .ok()
        .filter(|r| r.available)
        .map(|r| r.version);
    let latest_engine = if engine == "zapret2" {
        zapret2::fetch_latest().await
    } else {
        engine::fetch_latest().await
    };
    let engine_new = latest_engine.ok().and_then(|r| {
        let current = if engine == "zapret2" {
            paths::installed_engine2_version().unwrap_or_default()
        } else {
            paths::installed_version().unwrap_or_default()
        };
        if engine_ready_for(&engine) && update::is_newer_version(&r.version, &current) {
            Some(r.version)
        } else {
            None
        }
    });

    let mut parts = Vec::new();
    if let Some(v) = &app_new {
        parts.push(format!("app:{v}"));
    }
    if let Some(v) = &engine_new {
        parts.push(format!("engine:{v}"));
    }
    let key = parts.join("|");

    {
        let state = app.state::<AppState>();
        let mut cfg = state.cfg.0.lock().unwrap();
        cfg.last_update_check = Some(now);
        cfg.notified_updates = key.clone();
        config::save(&cfg);
    }

    if key.is_empty() || key == notified {
        return;
    }
    let ru = locale != "en";
    let mut names = Vec::new();
    if let Some(v) = &app_new {
        names.push(format!("Zapret Nova {v}"));
    }
    if let Some(v) = &engine_new {
        names.push(format!("{} {v}", if ru { "движок" } else { "engine" }));
    }
    let body = if ru {
        format!("Доступно обновление: {}", names.join(", "))
    } else {
        format!("Update available: {}", names.join(", "))
    };
    notify(app, "Zapret Nova", &body);
    let _ = app.emit(
        "updates-found",
        serde_json::json!({ "app": app_new, "engine": engine_new }),
    );
}


#[tauri::command]
fn notify_test(app: AppHandle) {
    let _ = app
        .notification()
        .builder()
        .title("Zapret Nova")
        .body("Уведомления работают")
        .show();
}

#[tauri::command]
async fn current_network() -> Result<netmon::Network, String> {
    Ok(netmon::current().await)
}

// ---------------------------------------------------------------------------
// Watchdog helpers
// ---------------------------------------------------------------------------

/// Next strategy in the auto-tune ranking after `current`.
fn next_ranked_strategy(cfg: &Config, current: &str) -> Option<String> {
    let report = cfg.last_tune.as_ref()?;
    let mut results = report.results.clone();
    results.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    let ids: Vec<String> = results
        .into_iter()
        .filter(|r| r.score > 0.0 && !r.id.is_empty())
        .map(|r| r.id)
        .collect();
    if ids.is_empty() {
        return None;
    }
    let pos = ids.iter().position(|id| id == current).unwrap_or(0);
    ids.get(pos + 1)
        .cloned()
        .or_else(|| ids.first().cloned().filter(|id| id != current))
}

async fn watchdog_step(app: &AppHandle) {
    let state = app.state::<AppState>();
    let cfg = state.cfg.0.lock().unwrap().clone();
    if !cfg.watchdog_enabled {
        return;
    }
    if state.busy.lock().unwrap().is_some() {
        return;
    }
    let rt = runtime_now(&state).await;
    if !rt.running {
        return;
    }
    let (ok, total) = netmon::reachability().await;
    if ok > 0 {
        return;
    }

    let now = now_secs();
    bump_stats(app, |s| {
        s.outages = s.outages.saturating_add(1);
        s.last_outage = Some(now);
    });
    let _ = app.emit(
        "watchdog-event",
        serde_json::json!({ "phase": "outage", "ok": ok, "total": total }),
    );
    notify(
        app,
        "Zapret Nova",
        "Сайты недоступны — перезапускаю обход",
    );

    let mode = if rt.mode == "service" { "service" } else { "host" }.to_string();
    let current = rt
        .strategy
        .clone()
        .or_else(|| cfg.selected_strategy.clone());
    let Some(current) = current else {
        return;
    };

    let _ = stop_impl(app).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let _ = start_impl(app, current.clone(), mode.clone()).await;
    bump_stats(app, |s| s.restarts = s.restarts.saturating_add(1));
    let _ = app.emit(
        "watchdog-event",
        serde_json::json!({ "phase": "restart", "strategy": current }),
    );

    tokio::time::sleep(Duration::from_secs(6)).await;
    let (ok2, _) = netmon::reachability().await;
    if ok2 == 0 && cfg.watchdog_switch {
        if let Some(next) = next_ranked_strategy(&cfg, &current) {
            let _ = start_impl(app, next.clone(), mode).await;
            bump_stats(app, |s| s.restarts = s.restarts.saturating_add(1));
            let _ = app.emit(
                "watchdog-event",
                serde_json::json!({ "phase": "switch", "strategy": next }),
            );
        }
    }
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
    info!(
        "Zapret Nova {} starting on {}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS
    );

    let mut cfg = config::load();
    info!("Config loaded: engine={}, locale={}", cfg.engine, cfg.locale);
    
    engine::cleanup_stale();
    zapret2::cleanup_stale();
    engine::ensure_user_lists();

    // The previous session closed to install an update: either the version
    // changed (success) or the installer never ran to completion (failure).
    let update_note = cfg.pending_update.take().map(|version| {
        config::save(&cfg);
        UpdateNote {
            ok: version == env!("CARGO_PKG_VERSION"),
            version,
        }
    });

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        let app = app.clone();
                        tauri::async_runtime::spawn(async move {
                            toggle_impl(&app).await;
                        });
                    }
                })
                .build(),
        )
        .manage(AppState {
            cfg: config::ConfigState(Mutex::new(cfg.clone())),
            host: tokio::sync::Mutex::new(None),
            logs: Mutex::new(vec![]),
            busy: Mutex::new(None),
            cancel: Arc::new(AtomicBool::new(false)),
            started_at: Mutex::new(None),
            active_strategy: Mutex::new(None),
            conflicts: Mutex::new(Vec::new()),
            availability: Mutex::new(Vec::new()),
            network: Mutex::new(netmon::Network::default()),
            compact: Mutex::new(false),
            update_note: Mutex::new(update_note),
            tg_manual_stop: Mutex::new(false),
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
            apply_hotkey(&handle);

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
                    tokio::time::sleep(Duration::from_secs(45)).await;
                }
            });

            // Connectivity history for the status sparkline and the watchdog.
            let monitor_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    let (ok, total) = netmon::reachability().await;
                    let net = netmon::current().await;
                    if let Some(state) = monitor_handle.try_state::<AppState>() {
                        {
                            let mut history = state.availability.lock().unwrap();
                            history.push(total > 0 && ok > 0);
                            if history.len() > 60 {
                                let extra = history.len() - 60;
                                history.drain(0..extra);
                            }
                        }
                        *state.network.lock().unwrap() = net;
                    }
                    tokio::time::sleep(Duration::from_secs(30)).await;
                }
            });

            // Watchdog: restarts the bypass when the connection dies.
            let watchdog_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                let mut last_probe = 0u64;
                let mut last_action = 0u64;
                loop {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    let interval = watchdog_handle
                        .try_state::<AppState>()
                        .map(|s| s.cfg.0.lock().unwrap().watchdog_interval as u64)
                        .unwrap_or(30);
                    let now = now_secs();
                    if now < last_probe.saturating_add(interval) {
                        continue;
                    }
                    last_probe = now;

                    let running = {
                        let state = watchdog_handle.state::<AppState>();
                        let cfg_enabled = state.cfg.0.lock().unwrap().watchdog_enabled;
                        if !cfg_enabled {
                            false
                        } else if state.busy.lock().unwrap().is_some() {
                            false
                        } else {
                            runtime_now(&state).await.running
                        }
                    };
                    if !running {
                        continue;
                    }
                    let (ok, _) = netmon::reachability().await;
                    if ok > 0 {
                        continue;
                    }
                    if now < last_action.saturating_add(60) {
                        continue;
                    }
                    last_action = now;
                    watchdog_step(&watchdog_handle).await;
                }
            });

            // Telegram proxy health: bring the component back when it dies on
            // its own. A manual stop in the UI suppresses this until restart.
            let tg_health_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_secs(20)).await;
                let mut last_err: Option<String> = None;
                loop {
                    let state = tg_health_handle.state::<AppState>();
                    let (cfg, manual, busy) = {
                        let cfg = state.cfg.0.lock().unwrap().clone();
                        (
                            cfg,
                            *state.tg_manual_stop.lock().unwrap(),
                            state.busy.lock().unwrap().is_some(),
                        )
                    };
                    let st = if cfg.tg_enabled && !manual && !busy {
                        Some(tgproxy::status(&cfg))
                    } else {
                        None
                    };
                    if let Some(st) = st {
                        if st.installed && !st.running {
                            match tgproxy::start(&cfg).await {
                                Ok(_) => {
                                    last_err = None;
                                    let _ = tg_health_handle
                                        .emit("tg-health", serde_json::json!({ "ok": true }));
                                    let _ = tg_health_handle.emit("runtime-changed", ());
                                }
                                Err(err) => {
                                    // Report each distinct failure once, not every tick.
                                    if last_err.as_deref() != Some(err.as_str()) {
                                        let _ = tg_health_handle.emit(
                                            "tg-health",
                                            serde_json::json!({ "ok": false, "error": err }),
                                        );
                                        last_err = Some(err);
                                    }
                                }
                            }
                        } else if st.running && last_err.take().is_some() {
                            let _ = tg_health_handle.emit("runtime-changed", ());
                        }
                    }
                    tokio::time::sleep(Duration::from_secs(30)).await;
                }
            });

            // Daily schedule: turns the bypass on/off at the window edges.
            let sched_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                let mut last: Option<bool> = None;
                loop {
                    tokio::time::sleep(Duration::from_secs(20)).await;
                    let (enabled, on, off) = {
                        let state = sched_handle.state::<AppState>();
                        let cfg = state.cfg.0.lock().unwrap();
                        (
                            cfg.schedule_enabled,
                            schedule::parse_hhmm(&cfg.schedule_on).unwrap_or(18 * 60),
                            schedule::parse_hhmm(&cfg.schedule_off).unwrap_or(2 * 60),
                        )
                    };
                    if !enabled {
                        last = None;
                        continue;
                    }
                    let inside = schedule::in_window(on, off, schedule::local_minutes());
                    if last == Some(inside) {
                        continue;
                    }
                    last = Some(inside);

                    let state = sched_handle.state::<AppState>();
                    if state.busy.lock().unwrap().is_some() {
                        // Another operation is running; retry on the next tick.
                        last = None;
                        continue;
                    }
                    let running = runtime_now(&state).await.running;
                    let cfg = state.cfg.0.lock().unwrap().clone();
                    if inside && !running {
                        let id = cfg.selected_strategy.clone().or_else(|| {
                            strategies_for(&cfg).first().map(|s| s.id.clone())
                        });
                        let Some(id) = id else { continue };
                        // One attempt per window edge: a cancelled UAC prompt
                        // must not turn into a prompt every 20 seconds.
                        match start_impl(&sched_handle, id, cfg.mode.clone()).await {
                            Ok(_) => notify(&sched_handle, "Zapret Nova", "Расписание: обход включён"),
                            Err(e) => notify(
                                &sched_handle,
                                "Zapret Nova",
                                &format!("Расписание: не удалось включить обход — {e}"),
                            ),
                        }
                    } else if !inside && running {
                        match stop_impl(&sched_handle).await {
                            Ok(_) => notify(&sched_handle, "Zapret Nova", "Расписание: обход выключен"),
                            Err(e) => notify(
                                &sched_handle,
                                "Zapret Nova",
                                &format!("Расписание: не удалось выключить обход — {e}"),
                            ),
                        }
                    }
                }
            });

            // Network profiles: switch the strategy when the Wi-Fi/subnet changes.
            let net_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                let mut last_label = String::new();
                loop {
                    tokio::time::sleep(Duration::from_secs(20)).await;
                    let net = netmon::current().await;
                    if net.label == "—" || net.label == last_label {
                        continue;
                    }
                    last_label = net.label.clone();
                    let state = net_handle.state::<AppState>();
                    *state.network.lock().unwrap() = net.clone();
                    let cfg = state.cfg.0.lock().unwrap().clone();
                    let Some(profile) = cfg
                        .network_profiles
                        .iter()
                        .find(|p| p.enabled && p.matches(net.ssid.as_deref(), net.subnet.as_deref()))
                        .cloned()
                    else {
                        continue;
                    };
                    let rt = runtime_now(&state).await;
                    if !rt.running || state.busy.lock().unwrap().is_some() {
                        continue;
                    }
                    if rt.strategy.as_deref() == Some(profile.strategy.as_str()) {
                        continue;
                    }
                    let mode = if rt.mode == "service" { "service" } else { "host" }.to_string();
                    let _ = start_impl(&net_handle, profile.strategy.clone(), mode).await;
                    notify(
                        &net_handle,
                        "Zapret Nova",
                        &format!("Сеть «{}»: включена стратегия профиля", net.label),
                    );
                }
            });

            // Periodic update check: app + engine, silent unless something new
            // is out. Runs in Rust so a hidden window does not stop it.
            let upd_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_secs(45)).await;
                loop {
                    update_watch(&upd_handle).await;
                    tokio::time::sleep(Duration::from_secs(600)).await;
                }
            });

            // Telegram proxy, if the user wants it running with the app.
            if cfg.tg_enabled {
                let tg_handle = handle.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(1200)).await;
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

            // Detect a bypass that survived an app restart (service mode).
            let detect_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_millis(800)).await;
                if let Some(state) = detect_handle.try_state::<AppState>() {
                    let rt = runtime_now(&state).await;
                    if rt.running {
                        let cfg = state.cfg.0.lock().unwrap().clone();
                        if state.active_strategy.lock().unwrap().is_none() {
                            *state.active_strategy.lock().unwrap() =
                                rt.strategy.clone().or(cfg.selected_strategy.clone());
                        }
                        if state.started_at.lock().unwrap().is_none() {
                            *state.started_at.lock().unwrap() = Some(now_secs());
                        }
                        refresh_tray(&detect_handle);
                    }
                }
            });

            let _ = autostart::sync(cfg.run_at_login);

            // Bring back a bypass that an update stopped, if it was on before.
            let resume_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_millis(2600)).await;
                let state = resume_handle.state::<AppState>();
                let (resume, mode, engine) = {
                    let mut cfg = state.cfg.0.lock().unwrap();
                    (cfg.resume_bypass.take(), cfg.mode.clone(), cfg.engine.clone())
                };
                let Some(id) = resume else {
                    return;
                };
                {
                    let mut cfg = state.cfg.0.lock().unwrap();
                    cfg.resume_bypass = None;
                    config::save(&cfg);
                }
                if state.busy.lock().unwrap().is_some() {
                    return;
                }
                if !engine_ready_for(&engine) {
                    return;
                }
                if runtime_now(&state).await.running {
                    return;
                }
                let _ = start_impl(&resume_handle, id, mode).await;
            });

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
            quick_check,
            set_config,
            start_bypass,
            stop_bypass,
            apply_strategy_safe,
            apply_network_tweaks,
            force_cleanup,
            engine_remove,
            driver_remove,
            traces_clear,
            ai_ask,
            engine_verify,
            engine_repair,
            ipset_refresh,
            run_diagnostics,
            export_diagnostics,
            run_tune,
            cancel_tune,
            last_tune_result,
            read_user_list,
            write_user_list,
            open_folder,
            clear_logs,
            quit_app,
            app_restart_admin,
            reconnect_host,
            hide_window,
            set_compact,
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
            open_link,
            config_export,
            config_import,
            config_reset,
            discord_clean,
            app_update_check,
            app_update_install,
            updates_scan,
            update_all,
            engine_rollback,
            tg_rollback,
            notify_test,
            current_network
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_hotkey_parses() {
        let cfg = Config::default();
        assert!(
            cfg.hotkey.parse::<Shortcut>().is_ok(),
            "default hotkey {:?} must be accepted by the shortcut parser",
            cfg.hotkey
        );
    }

    #[test]
    fn hotkey_variants_parse() {
        for combo in ["Ctrl+Alt+Z", "ctrl+shift+f9", "Alt+F1"] {
            assert!(combo.parse::<Shortcut>().is_ok(), "{combo} should parse");
        }
    }
}
