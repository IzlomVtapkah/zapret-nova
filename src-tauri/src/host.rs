use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::tcp::OwnedWriteHalf;
use tokio::net::{TcpListener, TcpStream};
use tokio::process::Command;
use tokio::sync::{broadcast, oneshot, Mutex as AsyncMutex};

use crate::paths;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Splits a raw Windows command line into arguments, honouring quotes.
fn split_args(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut in_quote = false;
    let mut have = false;
    for ch in s.chars() {
        match ch {
            '"' => {
                in_quote = !in_quote;
                have = true;
            }
            c if c.is_whitespace() && !in_quote => {
                if have {
                    out.push(std::mem::take(&mut cur));
                    have = false;
                }
            }
            c => {
                cur.push(c);
                have = true;
            }
        }
    }
    if have {
        out.push(cur);
    }
    out
}

// ---------------------------------------------------------------------------
// Client side (runs inside the GUI process, no privileges needed)
// ---------------------------------------------------------------------------

pub struct HostClient {
    pub port: u16,
    writer: AsyncMutex<OwnedWriteHalf>,
    pending: Arc<std::sync::Mutex<HashMap<u64, oneshot::Sender<Value>>>>,
    next: AtomicU64,
}

impl HostClient {
    async fn connect(port: u16, token: String, app: AppHandle) -> Result<Arc<Self>, String> {
        let stream = tokio::time::timeout(
            Duration::from_secs(4),
            TcpStream::connect(("127.0.0.1", port)),
        )
        .await
        .map_err(|_| "таймаут подключения".to_string())?
        .map_err(|e| e.to_string())?;
        stream.set_nodelay(true).ok();

        let (rd, mut wr) = stream.into_split();
        wr.write_all(format!("{}\n", json!({ "token": token })).as_bytes())
            .await
            .map_err(|e| e.to_string())?;

        let mut reader = BufReader::new(rd);
        let mut hello = String::new();
        tokio::time::timeout(Duration::from_secs(4), reader.read_line(&mut hello))
            .await
            .map_err(|_| "таймаут рукопожатия".to_string())?
            .map_err(|e| e.to_string())?;
        let ok = serde_json::from_str::<Value>(hello.trim())
            .ok()
            .and_then(|v| v.get("ok").and_then(|x| x.as_bool()))
            .unwrap_or(false);
        if !ok {
            return Err("привилегированный процесс отверг подключение".into());
        }

        let pending: Arc<std::sync::Mutex<HashMap<u64, oneshot::Sender<Value>>>> =
            Arc::new(std::sync::Mutex::new(HashMap::new()));
        let client = Arc::new(Self {
            port,
            writer: AsyncMutex::new(wr),
            pending: pending.clone(),
            next: AtomicU64::new(1),
        });

        let app_for_reader = app.clone();
        tauri::async_runtime::spawn(async move {
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                let text = line.trim();
                if text.is_empty() {
                    continue;
                }
                let Ok(v) = serde_json::from_str::<Value>(text) else {
                    continue;
                };
                if let Some(id) = v.get("id").and_then(|x| x.as_u64()) {
                    if let Some(tx) = pending.lock().ok().and_then(|mut m| m.remove(&id)) {
                        let _ = tx.send(v);
                    }
                } else if let Some(ev) = v.get("ev").and_then(|x| x.as_str()) {
                    match ev {
                        "log" => {
                            let _ = app_for_reader.emit(
                                "engine-log",
                                v.get("line").cloned().unwrap_or(Value::Null),
                            );
                        }
                        _ => {
                            let _ = app_for_reader.emit("engine-event", v.clone());
                        }
                    }
                }
            }
            if let Ok(mut m) = pending.lock() {
                m.clear();
            }
            let _ = app_for_reader.emit("host-lost", Value::Null);
        });

        Ok(client)
    }

    pub async fn call(&self, payload: Value) -> Result<Value, String> {
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        if let Ok(mut m) = self.pending.lock() {
            m.insert(id, tx);
        }
        let mut msg = payload;
        msg["id"] = json!(id);
        {
            let mut w = self.writer.lock().await;
            w.write_all((msg.to_string() + "\n").as_bytes())
                .await
                .map_err(|e| format!("Связь с привилегированным процессом потеряна: {e}"))?;
        }
        match tokio::time::timeout(Duration::from_secs(180), rx).await {
            Ok(Ok(v)) => {
                if v.get("ok").and_then(|x| x.as_bool()) == Some(true) {
                    Ok(v)
                } else {
                    Err(v
                        .get("error")
                        .and_then(|x| x.as_str())
                        .unwrap_or("неизвестная ошибка")
                        .to_string())
                }
            }
            Ok(Err(_)) => Err("Связь с привилегированным процессом прервана".into()),
            Err(_) => Err("Привилегированный процесс не ответил вовремя".into()),
        }
    }
}

fn random_token() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mixing = nanos.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    format!("{:032x}{:08x}", mixing, std::process::id())
}

/// Connects to an already running privileged host or starts a new one
/// (this is the only place where the user sees a UAC prompt).
pub async fn ensure(app: &AppHandle) -> Result<Arc<HostClient>, String> {
    if let Ok(text) = std::fs::read_to_string(paths::host_lock_path()) {
        if let Ok(lock) = serde_json::from_str::<crate::elevate::HostLock>(&text) {
            if let Ok(client) = HostClient::connect(lock.port, lock.token.clone(), app.clone()).await {
                return Ok(client);
            }
        }
    }

    let port = {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0))
            .map_err(|e| format!("Нет свободного порта: {e}"))?;
        listener.local_addr().map_err(|e| e.to_string())?.port()
    };
    let token = random_token();
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
    crate::elevate::run_elevated(&exe, &format!("--host {port} {token}"), &dir)?;

    for _ in 0..360 {
        tokio::time::sleep(Duration::from_millis(250)).await;
        if let Ok(client) = HostClient::connect(port, token.clone(), app.clone()).await {
            let lock = crate::elevate::HostLock {
                port,
                token: token.clone(),
                pid: 0,
            };
            if let Ok(text) = serde_json::to_string(&lock) {
                let _ = std::fs::write(paths::host_lock_path(), text);
            }
            return Ok(client);
        }
    }
    Err("Не удалось запустить привилегированный процесс (UAC не подтверждён?)".into())
}

// ---------------------------------------------------------------------------
// Server side (privileged host process)
// ---------------------------------------------------------------------------

struct Shared {
    token: String,
    child: AsyncMutex<Option<tokio::process::Child>>,
    logfile: std::sync::Mutex<std::fs::File>,
    clients: broadcast::Sender<String>,
}

pub fn run_host(port: u16, token: String) {
    let rt = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(_) => std::process::exit(1),
    };
    rt.block_on(async move {
        if let Err(err) = serve(port, token).await {
            let _ = std::fs::write(
                paths::logs_dir().join("host-error.log"),
                format!("{err}\n"),
            );
        }
    });
    std::process::exit(0);
}

async fn serve(port: u16, token: String) -> Result<(), String> {
    let listener = TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|e| e.to_string())?;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(paths::winws_log())
        .map_err(|e| e.to_string())?;
    let (tx, _) = broadcast::channel::<String>(4096);
    let shared = Arc::new(Shared {
        token,
        child: AsyncMutex::new(None),
        logfile: std::sync::Mutex::new(file),
        clients: tx,
    });

    loop {
        let (stream, _) = match listener.accept().await {
            Ok(v) => v,
            Err(_) => continue,
        };
        let shared = shared.clone();
        tokio::spawn(async move {
            let _ = handle_conn(stream, shared).await;
        });
    }
}

fn log_line(shared: &Shared, line: &str) {
    use std::io::Write;
    if let Ok(mut f) = shared.logfile.lock() {
        let _ = writeln!(f, "{line}");
        let _ = f.flush();
    }
    let _ = shared
        .clients
        .send(json!({ "ev": "log", "line": line }).to_string());
}

async fn handle_conn(stream: TcpStream, shared: Arc<Shared>) -> Result<(), String> {
    stream.set_nodelay(true).ok();
    let (rd, wr) = stream.into_split();
    let mut reader = BufReader::new(rd);
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .await
        .map_err(|e| e.to_string())?;
    let auth = serde_json::from_str::<Value>(line.trim()).unwrap_or(Value::Null);
    if auth.get("token").and_then(|v| v.as_str()) != Some(shared.token.as_str()) {
        let mut wr = wr;
        let _ = wr.write_all(b"{\"ok\":false}\n").await;
        return Ok(());
    }

    let wr = Arc::new(AsyncMutex::new(wr));
    wr.lock()
        .await
        .write_all(b"{\"ok\":true,\"elevated\":true}\n")
        .await
        .map_err(|e| e.to_string())?;

    let mut events = shared.clients.subscribe();
    let forwarder = {
        let wr = wr.clone();
        tokio::spawn(async move {
            loop {
                match events.recv().await {
                    Ok(msg) => {
                        if wr
                            .lock()
                            .await
                            .write_all((msg + "\n").as_bytes())
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
        })
    };

    loop {
        line.clear();
        match reader.read_line(&mut line).await {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let id = req.get("id").cloned().unwrap_or(Value::Null);
        let mut resp = dispatch(&shared, &req).await;
        resp["id"] = id;
        if wr
            .lock()
            .await
            .write_all((resp.to_string() + "\n").as_bytes())
            .await
            .is_err()
        {
            break;
        }
    }
    forwarder.abort();
    Ok(())
}

/// Windows keeps a WinDivert service registered even after its .sys file is
/// gone (engine folder replaced, cleaner, antivirus). WinDivert then cannot
/// start it and winws dies with "The system cannot find the file specified",
/// so drop the broken registration and let WinDivert install a fresh one.
async fn clear_stale_windivert() {
    let Ok(out) = Command::new("sc.exe")
        .args(["qc", "WinDivert"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .await
    else {
        return;
    };
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let path = text
        .lines()
        .find(|l| l.to_ascii_lowercase().contains("windivert64.sys"))
        .and_then(|l| l.split("\\??\\").nth(1))
        .map(|p| p.trim().to_string());
    let Some(path) = path else {
        return;
    };
    if std::path::Path::new(&path).is_file() {
        return;
    }
    for op in ["stop", "delete"] {
        let _ = Command::new("sc.exe")
            .args([op, "WinDivert"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .await;
    }
}

async fn stop_child(shared: &Shared) -> bool {
    let mut guard = shared.child.lock().await;
    if let Some(child) = guard.as_mut() {
        let _ = child.start_kill();
        let _ = tokio::time::timeout(Duration::from_secs(4), child.wait()).await;
        *guard = None;
        true
    } else {
        false
    }
}

/// Kills every winws / winws2 process, including processes this helper never
/// spawned: a leftover from a previous app run, a service started by an earlier
/// version, or a process launched by another tool. Only an elevated helper can
/// do this, which is why it must not rely on the child handle alone.
async fn kill_leftovers() -> bool {
    let mut killed = false;
    for image in ["winws.exe", "winws2.exe"] {
        match Command::new("taskkill")
            .args(["/IM", image, "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .output()
            .await
        {
            // taskkill exits with 128 when there was nothing to kill.
            Ok(out) => killed |= out.status.success(),
            Err(_) => {}
        }
    }
    killed
}

async fn dispatch(shared: &Arc<Shared>, req: &Value) -> Value {
    let cmd = req.get("cmd").and_then(|v| v.as_str()).unwrap_or_default();
    match cmd {
        "ping" => json!({ "ok": true, "elevated": crate::elevate::is_admin() }),
        "service_query" => {
            let name = req
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or(crate::config::SERVICE_NAME);
            let (installed, state) = crate::diag::service_info(name).await;
            json!({ "ok": true, "installed": installed, "state": state })
        }
        "start" => {
            let exe = req.get("exe").and_then(|v| v.as_str()).unwrap_or_default();
            let args = req.get("args").and_then(|v| v.as_str()).unwrap_or_default();
            let cwd = req.get("cwd").and_then(|v| v.as_str()).unwrap_or_default();
            if exe.is_empty() {
                return json!({ "ok": false, "error": "не указан путь к движку" });
            }
            clear_stale_windivert().await;
            stop_child(shared).await;
            // Kill leftovers from earlier sessions / other launchers.
            for image in ["winws.exe", "winws2.exe"] {
                let _ = Command::new("taskkill")
                    .args(["/IM", image, "/F"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .output()
                    .await;
            }
            tokio::time::sleep(Duration::from_millis(300)).await;

            let mut command = Command::new(exe);
            command
                .current_dir(cwd)
                .creation_flags(CREATE_NO_WINDOW)
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .kill_on_drop(true);
            for arg in split_args(args) {
                command.arg(arg);
            }
            let mut child = match command.spawn() {
                Ok(c) => c,
                Err(e) => {
                    return json!({ "ok": false, "error": format!("движок не запустился: {e}") })
                }
            };
            let pid = child.id().unwrap_or(0);

            if let Some(out) = child.stdout.take() {
                let shared = Arc::clone(shared);
                tokio::spawn(async move {
                    let mut lines = BufReader::new(out).lines();
                    while let Ok(Some(l)) = lines.next_line().await {
                        log_line(&shared, &l);
                    }
                });
            }
            if let Some(err) = child.stderr.take() {
                let shared = Arc::clone(shared);
                tokio::spawn(async move {
                    let mut lines = BufReader::new(err).lines();
                    while let Ok(Some(l)) = lines.next_line().await {
                        log_line(&shared, &l);
                    }
                });
            }

            *shared.child.lock().await = Some(child);
            let _ = shared
                .clients
                .send(json!({ "ev": "state", "running": true, "pid": pid }).to_string());
            json!({ "ok": true, "pid": pid })
        }
        "stop" => {
            let stopped = stop_child(shared).await;
            // Never trust the child handle alone: a winws.exe left over from a
            // previous session (or started by another launcher) would survive
            // and keep the UI showing "enabled" forever.
            let killed = kill_leftovers().await;
            if stopped || killed {
                let _ = shared
                    .clients
                    .send(json!({ "ev": "state", "running": false }).to_string());
            }
            json!({ "ok": true, "stopped": stopped, "killed": killed })
        }
        "kill" => {
            stop_child(shared).await;
            let killed = kill_leftovers().await;
            if killed {
                let _ = shared
                    .clients
                    .send(json!({ "ev": "state", "running": false }).to_string());
            }
            json!({ "ok": true, "killed": killed })
        }
        "status" => {
            let mut guard = shared.child.lock().await;
            let mut running = false;
            let mut pid = 0u32;
            if let Some(child) = guard.as_mut() {
                match child.try_wait() {
                    Ok(Some(status)) => {
                        let _ = shared.clients.send(
                            json!({ "ev": "state", "running": false, "code": status.code() })
                                .to_string(),
                        );
                        *guard = None;
                    }
                    Ok(None) => {
                        running = true;
                        pid = child.id().unwrap_or(0);
                    }
                    Err(_) => {}
                }
            }
            json!({ "ok": true, "running": running, "pid": pid })
        }
        "service" => {
            let op = req.get("op").and_then(|v| v.as_str()).unwrap_or_default();
            let name = req
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("zapretnova")
                .to_string();

            let output = match op {
                "install" => {
                    let exe = req.get("exe").and_then(|v| v.as_str()).unwrap_or_default();
                    let args = req.get("args").and_then(|v| v.as_str()).unwrap_or_default();
                    let bin = format!("\"{exe}\" {args}");
                    let _ = Command::new("sc.exe")
                        .args(["stop", &name])
                        .creation_flags(CREATE_NO_WINDOW)
                        .output()
                        .await;
                    let _ = Command::new("sc.exe")
                        .args(["delete", &name])
                        .creation_flags(CREATE_NO_WINDOW)
                        .output()
                        .await;
                    let out = Command::new("sc.exe")
                        .args([
                            "create",
                            &name,
                            "binPath=",
                            &bin,
                            "start=",
                            "auto",
                            "DisplayName=",
                            "Zapret Nova",
                            "type=",
                            "own",
                        ])
                        .creation_flags(CREATE_NO_WINDOW)
                        .output()
                        .await;
                    let out2 = Command::new("sc.exe")
                        .args(["description", &name, "Zapret DPI bypass (Zapret Nova)"])
                        .creation_flags(CREATE_NO_WINDOW)
                        .output()
                        .await;
                    match out {
                        Ok(a) => {
                            let _ = out2;
                            a
                        }
                        Err(e) => {
                            return json!({ "ok": false, "error": format!("sc.exe: {e}") })
                        }
                    }
                }
                "remove" => {
                    let _ = Command::new("sc.exe")
                        .args(["stop", &name])
                        .creation_flags(CREATE_NO_WINDOW)
                        .output()
                        .await;
                    tokio::time::sleep(Duration::from_millis(600)).await;
                    for image in ["winws.exe", "winws2.exe"] {
                        let _ = Command::new("taskkill")
                            .args(["/IM", image, "/F"])
                            .creation_flags(CREATE_NO_WINDOW)
                            .output()
                            .await;
                    }
                    match Command::new("sc.exe")
                        .args(["delete", &name])
                        .creation_flags(CREATE_NO_WINDOW)
                        .output()
                        .await
                    {
                        Ok(o) => o,
                        Err(e) => return json!({ "ok": false, "error": format!("sc.exe: {e}") }),
                    }
                }
                "start" | "stop" => {
                    match Command::new("sc.exe")
                        .args([op, &name])
                        .creation_flags(CREATE_NO_WINDOW)
                        .output()
                        .await
                    {
                        Ok(o) => o,
                        Err(e) => return json!({ "ok": false, "error": format!("sc.exe: {e}") }),
                    }
                }
                _ => return json!({ "ok": false, "error": "неизвестная операция со службой" }),
            };

            let out = String::from_utf8_lossy(&output.stdout).to_string();
            let err = String::from_utf8_lossy(&output.stderr).to_string();
            let ok = output.status.success();
            let error = if ok {
                String::new()
            } else {
                format!("{out}{err}")
            };
            json!({
                "ok": ok,
                "code": output.status.code(),
                "out": out,
                "err": err,
                "error": error
            })
        }
        "windivert" => {
            // Drops the WinDivert kernel service registration. The driver is
            // installed on demand by winws, so a clean uninstall just removes
            // the service and lets the next start register it again.
            let op = req.get("op").and_then(|v| v.as_str()).unwrap_or("remove");
            if op != "remove" {
                return json!({ "ok": false, "error": "неизвестная операция с драйвером" });
            }
            for image in ["winws.exe", "winws2.exe"] {
                let _ = Command::new("taskkill")
                    .args(["/IM", image, "/F"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .output()
                    .await;
            }
            let _ = Command::new("sc.exe")
                .args(["stop", "WinDivert"])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .await;
            tokio::time::sleep(Duration::from_millis(500)).await;
            match Command::new("sc.exe")
                .args(["delete", "WinDivert"])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .await
            {
                Ok(o) => {
                    let text = format!(
                        "{}{}",
                        String::from_utf8_lossy(&o.stdout),
                        String::from_utf8_lossy(&o.stderr)
                    );
                    // 1060 = service does not exist, which is the goal state.
                    json!({ "ok": o.status.success() || text.contains("1060"), "out": text })
                }
                Err(e) => json!({ "ok": false, "error": format!("sc.exe: {e}") }),
            }
        }
        "hosts" => {
            let op = req.get("op").and_then(|v| v.as_str()).unwrap_or_default();
            let path = std::path::Path::new(r"C:\Windows\System32\drivers\etc\hosts");
            match op {
                "read" => match std::fs::read_to_string(path) {
                    Ok(text) => json!({
                        "ok": true,
                        "path": path.to_string_lossy(),
                        "text": text,
                        "backup": paths::hosts_backup().is_file(),
                    }),
                    Err(e) => json!({
                        "ok": false,
                        "error": format!("Не удалось прочитать hosts: {e}"),
                    }),
                },
                "write" => {
                    let text = req.get("text").and_then(|v| v.as_str()).unwrap_or_default();
                    let normalized: String =
                        text.lines().map(|l| format!("{l}\r\n")).collect();
                    let _ = std::fs::copy(path, paths::hosts_backup());
                    match std::fs::write(path, normalized) {
                        Ok(_) => json!({ "ok": true }),
                        Err(e) => json!({
                            "ok": false,
                            "error": format!("Не удалось записать hosts: {e}"),
                        }),
                    }
                }
                "backup" => match std::fs::copy(path, paths::hosts_backup()) {
                    Ok(_) => json!({
                        "ok": true,
                        "backup": paths::hosts_backup().to_string_lossy(),
                    }),
                    Err(e) => json!({
                        "ok": false,
                        "error": format!("Не удалось создать копию: {e}"),
                    }),
                },
                "restore" => {
                    let text = match std::fs::read_to_string(paths::hosts_backup()) {
                        Ok(t) => t,
                        Err(_) => return json!({ "ok": false, "error": "Резервной копии нет" }),
                    };
                    match std::fs::write(path, text) {
                        Ok(_) => json!({ "ok": true }),
                        Err(e) => json!({
                            "ok": false,
                            "error": format!("Не удалось восстановить hosts: {e}"),
                        }),
                    }
                }
                _ => json!({ "ok": false, "error": "неизвестная операция с hosts" }),
            }
        }
        "doh" => {
            // Best-effort DNS-over-HTTPS: EnableAutoDoh=2 turns it on for all
            // Windows DNS servers that publish a DoH template.
            let enable = req.get("enable").and_then(|v| v.as_bool()).unwrap_or(false);
            let value = if enable { "2" } else { "0" };
            let out = Command::new("reg.exe")
                .args([
                    "add",
                    r"HKLM\SYSTEM\CurrentControlSet\Services\Dnscache\Parameters",
                    "/v",
                    "EnableAutoDoh",
                    "/t",
                    "REG_DWORD",
                    "/d",
                    value,
                    "/f",
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .await;
            match out {
                Ok(o) => json!({ "ok": o.status.success(), "enabled": enable }),
                Err(e) => json!({ "ok": false, "error": format!("reg.exe: {e}") }),
            }
        }
        "ipv6" => {
            // Disable IPv6 via DisabledComponents (0xFF) or restore it (0).
            let enable = req.get("enable").and_then(|v| v.as_bool()).unwrap_or(true);
            let value = if enable { "0" } else { "0xFF" };
            let out = Command::new("reg.exe")
                .args([
                    "add",
                    r"HKLM\SYSTEM\CurrentControlSet\Services\Tcpip6\Parameters",
                    "/v",
                    "DisabledComponents",
                    "/t",
                    "REG_DWORD",
                    "/d",
                    value,
                    "/f",
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .await;
            match out {
                Ok(o) => json!({ "ok": o.status.success(), "enabled": enable }),
                Err(e) => json!({ "ok": false, "error": format!("reg.exe: {e}") }),
            }
        }
        "exit" => {
            stop_child(shared).await;
            tokio::spawn(async {
                tokio::time::sleep(Duration::from_millis(300)).await;
                std::process::exit(0);
            });
            json!({ "ok": true })
        }
        _ => json!({ "ok": false, "error": "неизвестная команда" }),
    }
}