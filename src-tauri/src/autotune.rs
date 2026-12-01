use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

use crate::host::{self, HostClient};
use crate::paths;
use crate::strategy::Strategy;

pub struct Target {
    pub key: &'static str,
    pub host: &'static str,
    pub group: &'static str,
}

pub const TARGETS: &[Target] = &[
    Target { key: "yt_web", host: "www.youtube.com", group: "youtube" },
    Target { key: "yt_img", host: "i.ytimg.com", group: "youtube" },
    Target { key: "yt_redirect", host: "redirector.googlevideo.com", group: "youtube" },
    Target { key: "dc_main", host: "discord.com", group: "discord" },
    Target { key: "dc_gateway", host: "gateway.discord.gg", group: "discord" },
    Target { key: "dc_cdn", host: "cdn.discordapp.com", group: "discord" },
    Target { key: "google", host: "www.google.com", group: "google" },
    Target { key: "cf", host: "www.cloudflare.com", group: "cloudflare" },
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Probe {
    pub key: String,
    pub host: String,
    pub group: String,
    pub ok: bool,
    pub ms: Option<u64>,
    pub status: Option<u16>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProbeSummary {
    pub ok: usize,
    pub total: usize,
    pub avg_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TuneResult {
    pub id: String,
    pub score: f64,
    pub summary: ProbeSummary,
    pub probes: Vec<Probe>,
    pub error: Option<String>,
    /// Measured download throughput in kbit/s (best effort, may be absent).
    #[serde(default)]
    pub speed_kbps: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TuneReport {
    pub finished_at: u64,
    pub baseline: ProbeSummary,
    pub results: Vec<TuneResult>,
    pub best: Option<String>,
    pub cancelled: bool,
}

pub fn http_probe_client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) ZapretNova/0.1")
        .timeout(Duration::from_secs(6))
        .connect_timeout(Duration::from_secs(4))
        .redirect(reqwest::redirect::Policy::limited(3))
        .no_proxy()
        .build()
        .unwrap_or_default()
}

pub async fn probe_one(client: &reqwest::Client, target: &Target) -> Probe {
    probe_host(
        client,
        target.key.to_string(),
        target.host.to_string(),
        target.group,
    )
    .await
}

async fn probe_host(client: &reqwest::Client, key: String, host: String, group: &str) -> Probe {
    let url = format!("https://{host}/");
    let started = Instant::now();
    match client.head(&url).send().await {
        Ok(resp) => {
            let ms = started.elapsed().as_millis() as u64;
            Probe {
                key,
                host,
                group: group.to_string(),
                ok: true,
                ms: Some(ms),
                status: Some(resp.status().as_u16()),
                error: None,
            }
        }
        Err(err) => Probe {
            key,
            host,
            group: group.to_string(),
            ok: false,
            ms: None,
            status: None,
            error: Some(short_error(&err)),
        },
    }
}

/// Turns user input such as "https://example.com/path" into a bare host name.
pub fn normalize_host(input: &str) -> Option<String> {
    let mut raw = input.trim().to_lowercase();
    for scheme in ["https://", "http://"] {
        if let Some(rest) = raw.strip_prefix(scheme) {
            raw = rest.to_string();
        }
    }
    let host = raw
        .split(['/', '?', '#'])
        .next()?
        .rsplit('@')
        .next()?
        .trim_end_matches('.');
    let host = host.split(':').next()?;
    if host.len() < 4 || !host.contains('.') {
        return None;
    }
    if !host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    {
        return None;
    }
    Some(host.to_string())
}

/// Probes the user's own sites; invalid or repeated entries are skipped.
pub async fn probe_custom(client: &reqwest::Client, sites: &[String]) -> Vec<Probe> {
    let mut probes: Vec<Probe> = Vec::new();
    for site in sites {
        let Some(host) = normalize_host(site) else {
            continue;
        };
        if TARGETS.iter().any(|t| t.host == host) {
            continue;
        }
        if probes.iter().any(|p| p.host == host) {
            continue;
        }
        let probe = probe_host(client, format!("custom:{host}"), host, "custom").await;
        probes.push(probe);
    }
    probes
}

fn short_error(err: &reqwest::Error) -> String {
    if err.is_timeout() {
        "таймаут".into()
    } else if err.is_connect() {
        "нет соединения".into()
    } else if err.is_request() {
        "сбой запроса".into()
    } else {
        err.to_string().chars().take(120).collect()
    }
}

pub async fn probe_all(client: &reqwest::Client) -> Vec<Probe> {
    let mut probes = Vec::with_capacity(TARGETS.len());
    for target in TARGETS {
        probes.push(probe_one(client, target).await);
    }
    probes
}

/// Keys used by the one-click check on the main screen: one probe per service.
const QUICK_KEYS: [&str; 4] = ["yt_web", "dc_main", "google", "cf"];

/// A small, fast subset of [`probe_all`] for the "проверить обход" button.
pub async fn probe_quick(client: &reqwest::Client, custom: &[String]) -> Vec<Probe> {
    let targets: Vec<&Target> = QUICK_KEYS
        .iter()
        .filter_map(|key| TARGETS.iter().find(|t| t.key == *key))
        .collect();
    let mut probes: Vec<Probe> = Vec::with_capacity(targets.len() + 3);
    if let [a, b, c, d] = targets.as_slice() {
        let (pa, pb, pc, pd) = tokio::join!(
            probe_one(client, a),
            probe_one(client, b),
            probe_one(client, c),
            probe_one(client, d),
        );
        probes.extend([pa, pb, pc, pd]);
    } else {
        for target in targets {
            probes.push(probe_one(client, target).await);
        }
    }
    let extra = &custom[..custom.len().min(3)];
    probes.extend(probe_custom(client, extra).await);
    probes
}

/// Probes the built-in targets plus the user's sites, or only the user's sites
/// when the custom profile is selected. Falls back to the built-in list when the
/// custom profile is on but no valid custom site is configured.
async fn probe_suite(
    client: &reqwest::Client,
    custom: &[String],
    custom_only: bool,
) -> Vec<Probe> {
    if custom_only {
        let probes = probe_custom(client, custom).await;
        if !probes.is_empty() {
            return probes;
        }
        return probe_all(client).await;
    }
    let mut probes = probe_all(client).await;
    probes.extend(probe_custom(client, custom).await);
    probes
}

pub fn summarize(probes: &[Probe]) -> ProbeSummary {
    let total = probes.len();
    let ok = probes.iter().filter(|p| p.ok).count();
    let latencies: Vec<u64> = probes.iter().filter_map(|p| p.ms).collect();
    let avg_ms = if latencies.is_empty() {
        None
    } else {
        Some(latencies.iter().sum::<u64>() / latencies.len() as u64)
    };
    ProbeSummary { ok, total, avg_ms }
}

/// Best-effort download throughput (kbit/s) through the current bypass.
/// Uses Cloudflare's speed endpoint; a failure just returns None.
pub async fn speed_kbps(client: &reqwest::Client) -> Option<u64> {
    let url = "https://speed.cloudflare.com/__down?bytes=500000";
    let started = Instant::now();
    let resp = client.get(url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let bytes = resp.bytes().await.ok()?;
    let secs = started.elapsed().as_secs_f64();
    if secs <= 0.0 || bytes.is_empty() {
        return None;
    }
    let kbps = (bytes.len() as f64 * 8.0 / 1000.0 / secs) as u64;
    Some(kbps)
}

fn score_of(summary: &ProbeSummary) -> f64 {
    if summary.total == 0 {
        return 0.0;
    }
    let success = summary.ok as f64 / summary.total as f64;
    let latency = match summary.avg_ms {
        Some(ms) => (1.0 - ((ms as f64 - 150.0) / 1800.0)).clamp(0.0, 1.0),
        None => 0.0,
    };
    ((success * 85.0) + latency * 15.0) * 10.0 / 10.0
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

async fn stop_bypass(client: &Arc<HostClient>, service_name: &str) -> Result<(), String> {
    let _ = client
        .call(serde_json::json!({ "cmd": "service", "op": "stop", "name": service_name }))
        .await;
    client.call(serde_json::json!({ "cmd": "stop" })).await?;
    tokio::time::sleep(Duration::from_millis(400)).await;
    Ok(())
}

/// Sequential strategy sweep. Each candidate is started, probed and stopped,
/// so the measurements never overlap.
pub async fn run(
    app: AppHandle,
    cancel: Arc<AtomicBool>,
    mut ids: Vec<String>,
    strategies: Vec<Strategy>,
    exe: String,
    cwd: String,
    service_name: String,
    custom_sites: Vec<String>,
    custom_only: bool,
) -> Result<TuneReport, String> {
    let client = host::ensure(&app).await?;
    let http = http_probe_client();

    if ids.is_empty() {
        ids = strategies.iter().map(|s| s.id.clone()).collect();
    }

    let emit = |payload: serde_json::Value| {
        let _ = app.emit("tune-progress", payload);
    };

    emit(serde_json::json!({ "phase": "baseline" }));
    stop_bypass(&client, &service_name).await?;
    let baseline_probes = probe_suite(&http, &custom_sites, custom_only).await;
    let baseline = summarize(&baseline_probes);
    emit(serde_json::json!({ "phase": "baseline-done", "summary": baseline }));

    let total = ids.len();
    let mut results: Vec<TuneResult> = Vec::new();

    for (index, id) in ids.iter().enumerate() {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        let Some(strategy) = strategies.iter().find(|s| &s.id == id) else {
            continue;
        };
        emit(serde_json::json!({ "phase": "testing", "index": index, "total": total, "id": id }));

        let started = client
            .call(serde_json::json!({
                "cmd": "start",
                "exe": exe,
                "args": strategy.args,
                "cwd": cwd,
            }))
            .await;

        let result = match started {
            Err(err) => TuneResult {
                id: id.clone(),
                score: 0.0,
                summary: ProbeSummary::default(),
                probes: Vec::new(),
                error: Some(err),
                speed_kbps: None,
            },
            Ok(_) => {
                tokio::time::sleep(Duration::from_millis(1600)).await;
                let status = client.call(serde_json::json!({ "cmd": "status" })).await;
                let alive = status
                    .ok()
                    .and_then(|v| v.get("running").and_then(|x| x.as_bool()))
                    .unwrap_or(false);
                if !alive {
                    TuneResult {
                        id: id.clone(),
                        score: 0.0,
                        summary: ProbeSummary::default(),
                        probes: Vec::new(),
                        error: Some("winws завершился сразу после запуска".into()),
                        speed_kbps: None,
                    }
                } else {
                    let probes = probe_suite(&http, &custom_sites, custom_only).await;
                    let summary = summarize(&probes);
                    let score = score_of(&summary);
                    let speed = if summary.ok > 0 {
                        speed_kbps(&http).await
                    } else {
                        None
                    };
                    TuneResult {
                        id: id.clone(),
                        score,
                        summary,
                        probes,
                        error: None,
                        speed_kbps: speed,
                    }
                }
            }
        };

        emit(serde_json::json!({ "phase": "result", "index": index, "total": total, "result": result }));
        results.push(result);
        let _ = client.call(serde_json::json!({ "cmd": "stop" })).await;
        tokio::time::sleep(Duration::from_millis(350)).await;
    }

    let cancelled = cancel.load(Ordering::SeqCst);
    results.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    let best = results
        .iter()
        .find(|r| r.error.is_none() && r.summary.ok > 0)
        .map(|r| r.id.clone());

    let report = TuneReport {
        finished_at: now_secs(),
        baseline,
        results,
        best,
        cancelled,
    };
    if let Ok(text) = serde_json::to_string(&report) {
        let _ = std::fs::write(paths::data_root().join("last-tune.json"), text);
    }
    emit(serde_json::json!({ "phase": "done", "report": report }));
    Ok(report)
}

pub fn load_last_report() -> Option<TuneReport> {
    std::fs::read_to_string(paths::data_root().join("last-tune.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
}

pub fn winws_paths(engine: &str) -> Option<(String, String)> {
    if engine == "zapret2" {
        return crate::zapret2::run_paths();
    }
    let exe = paths::engine_bin().join("winws.exe");
    if !exe.is_file() {
        return None;
    }
    Some((
        exe.to_string_lossy().to_string(),
        paths::engine_bin().to_string_lossy().to_string(),
    ))
}

/// Classic engine: `bin/winws.exe` is present.
pub fn engine_ready() -> bool {
    Path::new(&paths::engine_bin().join("winws.exe")).is_file()
}

/// Whether the selected engine is installed and complete.
pub fn engine_ready_for(engine: &str) -> bool {
    if engine == "zapret2" {
        crate::zapret2::ready()
    } else {
        engine_ready()
    }
}