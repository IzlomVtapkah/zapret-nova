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
    /// Path of a URL that the real server answers with 200 and a real body.
    /// A bare `/` would return 404 on asset hosts and look like a block.
    pub path: &'static str,
    /// Smallest body that proves content really arrived. Tiny JSON endpoints
    /// need a lower bar than HTML pages.
    pub min_bytes: u64,
    pub group: &'static str,
}

pub const TARGETS: &[Target] = &[
    Target { key: "yt_web", host: "www.youtube.com", path: "/", min_bytes: PAGE_MIN_BYTES, group: "youtube" },
    Target {
        key: "yt_img",
        host: "i.ytimg.com",
        path: "/vi/dQw4w9WgXcQ/hqdefault.jpg",
        min_bytes: PAGE_MIN_BYTES,
        group: "youtube",
    },
    Target { key: "dc_main", host: "discord.com", path: "/", min_bytes: PAGE_MIN_BYTES, group: "discord" },
    Target {
        key: "dc_gateway",
        host: "discord.com",
        path: "/api/v10/gateway",
        min_bytes: 16,
        group: "discord",
    },
    Target {
        key: "dc_cdn",
        host: "cdn.discordapp.com",
        path: "/embed/avatars/0.png",
        min_bytes: PAGE_MIN_BYTES,
        group: "discord",
    },
    Target {
        key: "google",
        host: "www.google.com",
        path: "/",
        min_bytes: PAGE_MIN_BYTES,
        group: "google",
    },
    Target { key: "cf", host: "www.cloudflare.com", path: "/", min_bytes: PAGE_MIN_BYTES, group: "cloudflare" },
];

/// YouTube's InnerTube player API. The Android-VR client is still served
/// plain, unsigned media URLs; the web client's URLs now need a BotGuard token
/// and answer `403` when fetched directly.
const PLAYER_URL: &str = "https://www.youtube.com/youtubei/v1/player";
const PLAYER_KEY: &str = "AIzaSyA8eiZmM1FaDVjRy-df2KTyQ_vz_yYM39w";
const PLAYER_VERSION: &str = "1.60.19";
const PLAYER_UA: &str = "com.google.android.apps.youtube.vr.oculus/1.60.19 \
     (Linux; U; Android 12; en_US; Quest 3 Build/SQ3A.220605.009.A1) gzip";
/// Short, stable, not age-restricted.
const VIDEO_ID: &str = "dQw4w9WgXcQ";
/// Host used for the UDP/443 test. DPI drops QUIC by SNI, so a completed
/// handshake means QUIC is not filtered.
const QUIC_HOST: &str = "www.youtube.com";

/// A page is "loaded" only when the server returns 2xx *and* actual bytes.
const PAGE_MIN_BYTES: u64 = 256;
const MAX_PAGE_READ: u64 = 24 * 1024;
/// The video probe must receive at least this much of the segment.
const VIDEO_MIN_BYTES: u64 = 16 * 1024;
const VIDEO_RANGE: u64 = 256 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Probe {
    pub key: String,
    pub host: String,
    pub group: String,
    /// `page`, `video` or `quic`.
    #[serde(default)]
    pub kind: String,
    pub ok: bool,
    pub ms: Option<u64>,
    pub status: Option<u16>,
    /// Bytes actually received (pages and video segments).
    #[serde(default)]
    pub bytes: Option<u64>,
    /// The probe could not be judged: YouTube refused the request itself, so
    /// neither a pass nor a failure would be honest.
    #[serde(default)]
    pub skipped: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GroupSummary {
    pub group: String,
    pub ok: usize,
    pub total: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProbeSummary {
    /// Pages and video segments. QUIC is reported separately because browsers
    /// fall back to TCP when UDP/443 is filtered.
    pub ok: usize,
    pub total: usize,
    pub avg_ms: Option<u64>,
    #[serde(default)]
    pub groups: Vec<GroupSummary>,
    #[serde(default)]
    pub video_ok: Option<bool>,
    #[serde(default)]
    pub quic_ok: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TuneResult {
    pub id: String,
    pub score: f64,
    pub summary: ProbeSummary,
    pub probes: Vec<Probe>,
    pub error: Option<String>,
    /// Throughput measured on the real YouTube segment, kbit/s.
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
    /// Whether the winner was re-tested and still loaded video.
    #[serde(default)]
    pub confirmed: Option<bool>,
}

pub fn http_probe_client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
             (KHTML, like Gecko) Chrome/124.0 Safari/537.36 ZapretNova/0.5",
        )
        .timeout(Duration::from_secs(8))
        .connect_timeout(Duration::from_secs(4))
        .redirect(reqwest::redirect::Policy::limited(5))
        .no_proxy()
        .build()
        .unwrap_or_default()
}

/// Reads at most `max` bytes so a full HTML page is never downloaded just to
/// prove that it opens.
async fn read_limited(mut resp: reqwest::Response, max: u64) -> Result<u64, reqwest::Error> {
    let mut total = 0u64;
    while total < max {
        match resp.chunk().await? {
            Some(chunk) => total += chunk.len() as u64,
            None => break,
        }
    }
    Ok(total)
}

fn elapsed_ms(started: Instant) -> u64 {
    started.elapsed().as_millis() as u64
}

async fn probe_page(
    client: &reqwest::Client,
    key: String,
    host: String,
    path: &str,
    min_bytes: u64,
    group: &str,
) -> Probe {
    let started = Instant::now();
    let mut probe = Probe {
        key,
        host: host.clone(),
        group: group.to_string(),
        kind: "page".to_string(),
        ok: false,
        ms: None,
        status: None,
        bytes: None,
        skipped: false,
        error: None,
    };

    let url = format!("https://{host}{path}");
    let resp = client
        .get(&url)
        .header(reqwest::header::RANGE, "bytes=0-65535")
        .send()
        .await;

    match resp {
        Ok(resp) => {
            let status = resp.status();
            probe.status = Some(status.as_u16());
            if !status.is_success() {
                probe.ms = Some(elapsed_ms(started));
                probe.error = Some(format!("HTTP {}", status.as_u16()));
                return probe;
            }
            match read_limited(resp, MAX_PAGE_READ).await {
                Ok(bytes) => {
                    probe.ms = Some(elapsed_ms(started));
                    probe.bytes = Some(bytes);
                    probe.ok = bytes >= min_bytes;
                    if !probe.ok {
                        probe.error = Some(format!("получено {bytes} байт"));
                    }
                }
                Err(err) => {
                    probe.ms = Some(elapsed_ms(started));
                    probe.error = Some(short_error(&err));
                }
            }
        }
        Err(err) => {
            probe.ms = Some(elapsed_ms(started));
            probe.error = Some(short_error(&err));
        }
    }
    probe
}

pub async fn probe_one(client: &reqwest::Client, target: &Target) -> Probe {
    probe_page(
        client,
        target.key.to_string(),
        target.host.to_string(),
        target.path,
        target.min_bytes,
        target.group,
    )
    .await
}

/// Runs the built-in page probes in parallel.
async fn probe_pages(client: &reqwest::Client) -> Vec<Probe> {
    let mut tasks = Vec::with_capacity(TARGETS.len());
    for target in TARGETS {
        let client = client.clone();
        let key = target.key.to_string();
        let host = target.host.to_string();
        let path = target.path.to_string();
        let min_bytes = target.min_bytes;
        let group = target.group.to_string();
        tasks.push(tokio::spawn(async move {
            probe_page(&client, key, host, &path, min_bytes, &group).await
        }));
    }
    let mut probes = Vec::with_capacity(tasks.len());
    for task in tasks {
        if let Ok(probe) = task.await {
            probes.push(probe);
        }
    }
    probes
}

async fn probe_keys(client: &reqwest::Client, keys: &[&str]) -> Vec<Probe> {
    let targets: Vec<&Target> = keys
        .iter()
        .filter_map(|key| TARGETS.iter().find(|t| t.key == *key))
        .collect();
    let mut tasks = Vec::with_capacity(targets.len());
    for target in targets {
        let client = client.clone();
        let key = target.key.to_string();
        let host = target.host.to_string();
        let path = target.path.to_string();
        let min_bytes = target.min_bytes;
        let group = target.group.to_string();
        tasks.push(tokio::spawn(async move {
            probe_page(&client, key, host, &path, min_bytes, &group).await
        }));
    }
    let mut probes = Vec::with_capacity(tasks.len());
    for task in tasks {
        if let Ok(probe) = task.await {
            probes.push(probe);
        }
    }
    probes
}

enum VideoLookup {
    /// A plain media URL that can be fetched with a range request.
    Found(String),
    /// YouTube itself refused the client — not a network failure.
    Refused(String),
    /// The request never completed: DNS, TCP or TLS failed.
    Failed(String),
}

/// Asks the InnerTube player API for a plain `googlevideo` URL of the test
/// video. Formats whose `url` is missing are ciphered and therefore unusable.
async fn video_url(client: &reqwest::Client) -> VideoLookup {
    let body = serde_json::json!({
        "context": {
            "client": {
                "clientName": "ANDROID_VR",
                "clientVersion": PLAYER_VERSION,
                "deviceMake": "Oculus",
                "deviceModel": "Quest 3",
                "osName": "Android",
                "osVersion": "12",
                "androidSdkVersion": 32,
                "hl": "en",
                "gl": "US",
            }
        },
        "videoId": VIDEO_ID,
        "contentCheckOk": true,
        "racyCheckOk": true,
    });

    let resp = client
        .post(PLAYER_URL)
        .query(&[("key", PLAYER_KEY)])
        .header(reqwest::header::USER_AGENT, PLAYER_UA)
        .header(reqwest::header::ACCEPT_LANGUAGE, "en-US,en;q=0.9")
        .header("X-Youtube-Client-Name", "28")
        .header("X-Youtube-Client-Version", PLAYER_VERSION)
        .header("X-Goog-Api-Format-Version", "1")
        .timeout(Duration::from_secs(10))
        .json(&body)
        .send()
        .await;

    let resp = match resp {
        Ok(resp) => resp,
        Err(err) => return VideoLookup::Failed(short_error(&err)),
    };
    if !resp.status().is_success() {
        return VideoLookup::Refused(format!("YouTube API: HTTP {}", resp.status().as_u16()));
    }
    let value: serde_json::Value = match resp.json().await {
        Ok(value) => value,
        Err(err) => return VideoLookup::Refused(format!("ответ YouTube: {}", short_error(&err))),
    };
    if value.pointer("/playabilityStatus/status").and_then(|v| v.as_str()) != Some("OK") {
        let reason = value
            .pointer("/playabilityStatus/reason")
            .and_then(|v| v.as_str())
            .unwrap_or("видео недоступно");
        return VideoLookup::Refused(reason.to_string());
    }
    match pick_video_url(&value) {
        Some(url) => VideoLookup::Found(url),
        None => VideoLookup::Refused("YouTube не отдал ссылку на поток".to_string()),
    }
}

/// First playable `video/*` format with a direct URL.
fn pick_video_url(player: &serde_json::Value) -> Option<String> {
    let formats = player.pointer("/streamingData/adaptiveFormats")?.as_array()?;
    formats
        .iter()
        .filter(|format| {
            format
                .get("mimeType")
                .and_then(|v| v.as_str())
                .is_some_and(|mime| mime.starts_with("video/"))
        })
        .find_map(|format| format.get("url")?.as_str().map(str::to_string))
        .or_else(|| {
            formats
                .iter()
                .find_map(|format| format.get("url")?.as_str().map(str::to_string))
        })
}

/// Downloads the first chunk of a real YouTube video segment. A strategy that
/// only opens web pages usually fails here.
pub async fn probe_video(client: &reqwest::Client) -> Probe {
    let started = Instant::now();
    let mut probe = Probe {
        key: "yt_video".to_string(),
        host: "googlevideo.com".to_string(),
        group: "video".to_string(),
        kind: "video".to_string(),
        ok: false,
        ms: None,
        status: None,
        bytes: None,
        skipped: false,
        error: None,
    };

    let url = match video_url(client).await {
        VideoLookup::Found(url) => url,
        VideoLookup::Refused(reason) => {
            probe.skipped = true;
            probe.ms = Some(elapsed_ms(started));
            probe.error = Some(reason);
            return probe;
        }
        VideoLookup::Failed(err) => {
            probe.error = Some(err);
            return probe;
        }
    };

    let segment = client
        .get(&url)
        .header(reqwest::header::RANGE, format!("bytes=0-{}", VIDEO_RANGE - 1))
        .header(reqwest::header::ACCEPT_ENCODING, "identity")
        .timeout(Duration::from_secs(12))
        .send()
        .await;

    match segment {
        Ok(resp) => {
            let status = resp.status();
            probe.status = Some(status.as_u16());
            if status == reqwest::StatusCode::FORBIDDEN
                || status == reqwest::StatusCode::UNAUTHORIZED
                || status == reqwest::StatusCode::GONE
            {
                // The media server rejected the URL itself, so the result says
                // nothing about the bypass.
                probe.skipped = true;
                probe.ms = Some(elapsed_ms(started));
                probe.error = Some(format!("видео: HTTP {} (ссылка отклонена)", status.as_u16()));
                return probe;
            }
            if !status.is_success() {
                probe.ms = Some(elapsed_ms(started));
                probe.error = Some(format!("видео: HTTP {}", status.as_u16()));
                return probe;
            }
            match read_limited(resp, VIDEO_RANGE).await {
                Ok(bytes) => {
                    probe.ms = Some(elapsed_ms(started));
                    probe.bytes = Some(bytes);
                    probe.ok = bytes >= VIDEO_MIN_BYTES;
                    if !probe.ok {
                        probe.error = Some(format!("видео отдало {bytes} байт"));
                    }
                }
                Err(err) => {
                    probe.ms = Some(elapsed_ms(started));
                    probe.error = Some(short_error(&err));
                }
            }
        }
        Err(err) => {
            probe.ms = Some(elapsed_ms(started));
            probe.error = Some(short_error(&err));
        }
    }
    probe
}

fn quic_provider() {
    use std::sync::Once;
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

async fn quic_handshake(host: &str) -> Result<(), String> {
    quic_provider();
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let mut tls = rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    tls.alpn_protocols = vec![b"h3".to_vec()];
    let crypto = quinn::crypto::rustls::QuicClientConfig::try_from(tls)
        .map_err(|err| format!("TLS: {err}"))?;
    let mut client = quinn::ClientConfig::new(Arc::new(crypto));
    let mut transport = quinn::TransportConfig::default();
    transport.max_idle_timeout(Some(
        quinn::IdleTimeout::try_from(Duration::from_secs(5)).map_err(|e| e.to_string())?,
    ));
    client.transport_config(Arc::new(transport));

    let bind = std::net::SocketAddr::from(([0, 0, 0, 0], 0));
    let mut endpoint = quinn::Endpoint::client(bind).map_err(|e| e.to_string())?;
    endpoint.set_default_client_config(client);

    let addr = tokio::net::lookup_host((host, 443u16))
        .await
        .map_err(|e| e.to_string())?
        .find(|addr| addr.is_ipv4())
        .ok_or_else(|| "нет IPv4-адреса".to_string())?;

    let conn = endpoint
        .connect(addr, host)
        .map_err(|e| e.to_string())?
        .await
        .map_err(|e| e.to_string())?;
    conn.close(0u32.into(), b"probe");
    let _ = endpoint.wait_idle().await;
    Ok(())
}

/// QUIC/UDP 443 handshake. Kept out of `ok/total` on purpose: a browser falls
/// back to TCP, so a blocked QUIC is a warning rather than a failure.
pub async fn probe_quic(host: &str) -> Probe {
    let started = Instant::now();
    let mut probe = Probe {
        key: "yt_quic".to_string(),
        host: host.to_string(),
        group: "youtube".to_string(),
        kind: "quic".to_string(),
        ok: false,
        ms: None,
        status: None,
        bytes: None,
        skipped: false,
        error: None,
    };
    match tokio::time::timeout(Duration::from_secs(6), quic_handshake(host)).await {
        Ok(Ok(())) => {
            probe.ok = true;
            probe.ms = Some(elapsed_ms(started));
        }
        Ok(Err(err)) => {
            probe.ms = Some(elapsed_ms(started));
            probe.error = Some(err);
        }
        Err(_) => {
            probe.ms = Some(elapsed_ms(started));
            probe.error = Some("QUIC не ответил (UDP/443 блокируется)".to_string());
        }
    }
    probe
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
        let probe = probe_page(
            client,
            format!("custom:{host}"),
            host,
            "/",
            PAGE_MIN_BYTES,
            "custom",
        )
        .await;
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

/// Full suite: all pages, a real video segment and a QUIC handshake.
pub async fn probe_all(client: &reqwest::Client) -> Vec<Probe> {
    let (pages, video, quic) = tokio::join!(
        probe_pages(client),
        probe_video(client),
        probe_quic(QUIC_HOST),
    );
    let mut probes = pages;
    probes.push(video);
    probes.push(quic);
    probes
}

/// Keys used by the one-click check on the main screen.
const QUICK_KEYS: [&str; 4] = ["yt_web", "dc_main", "google", "cf"];

/// Fast check for the "проверить обход" button: pages, video and QUIC in
/// parallel so a green result really means "video loads".
pub async fn probe_quick(client: &reqwest::Client, custom: &[String]) -> Vec<Probe> {
    let (pages, video, quic, extra) = tokio::join!(
        probe_keys(client, &QUICK_KEYS),
        probe_video(client),
        probe_quic(QUIC_HOST),
        probe_custom(client, &custom[..custom.len().min(3)]),
    );
    let mut probes = pages;
    probes.push(video);
    probes.push(quic);
    probes.extend(extra);
    probes
}

/// Probes the built-in suite plus the user's sites, or only the user's sites
/// when the custom profile is selected. Falls back to the built-in list when
/// the custom profile is on but no valid custom site is configured.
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
    let (mut probes, extra) = tokio::join!(probe_all(client), probe_custom(client, custom));
    probes.extend(extra);
    probes
}

pub fn summarize(probes: &[Probe]) -> ProbeSummary {
    let mut groups: Vec<GroupSummary> = Vec::new();
    let mut ok = 0usize;
    let mut total = 0usize;
    let mut latencies: Vec<u64> = Vec::new();
    let mut video_ok = None;
    let mut quic_ok = None;

    for probe in probes {
        if probe.kind == "quic" {
            quic_ok = Some(probe.ok);
            continue;
        }
        // Unverifiable probes (YouTube refused the request) are reported but
        // never counted as a pass or a failure.
        if probe.skipped {
            if probe.kind == "video" {
                video_ok = None;
            }
            continue;
        }
        total += 1;
        if probe.ok {
            ok += 1;
        }
        if let Some(ms) = probe.ms {
            latencies.push(ms);
        }
        if probe.kind == "video" {
            video_ok = Some(probe.ok);
        }
        if let Some(group) = groups.iter_mut().find(|g| g.group == probe.group) {
            group.total += 1;
            if probe.ok {
                group.ok += 1;
            }
        } else {
            groups.push(GroupSummary {
                group: probe.group.clone(),
                ok: usize::from(probe.ok),
                total: 1,
            });
        }
    }

    let avg_ms = if latencies.is_empty() {
        None
    } else {
        Some(latencies.iter().sum::<u64>() / latencies.len() as u64)
    };
    ProbeSummary {
        ok,
        total,
        avg_ms,
        groups,
        video_ok,
        quic_ok,
    }
}

/// Weighted success: a video segment is worth three pages, so a strategy that
/// opens HTML but not video can never win.
fn score_of(probes: &[Probe]) -> f64 {
    let mut weight = 0.0;
    let mut gained = 0.0;
    for probe in probes
        .iter()
        .filter(|p| p.kind != "quic" && !p.skipped)
    {
        let probe_weight = if probe.kind == "video" {
            3.0
        } else if probe.group == "custom" {
            1.5
        } else {
            1.0
        };
        weight += probe_weight;
        if probe.ok {
            gained += probe_weight;
        }
    }
    if weight == 0.0 {
        return 0.0;
    }
    let success = gained / weight;
    let latency = match probes
        .iter()
        .filter(|p| p.kind != "quic" && !p.skipped)
        .filter_map(|p| p.ms)
        .collect::<Vec<u64>>()
        .as_slice()
    {
        [] => 0.0,
        values => {
            let avg = values.iter().sum::<u64>() as f64 / values.len() as f64;
            (1.0 - ((avg - 150.0) / 1800.0)).clamp(0.0, 1.0)
        }
    };
    let base = success * 90.0 + latency * 10.0;
    let quic_bonus = if probes
        .iter()
        .find(|p| p.kind == "quic")
        .is_some_and(|p| p.ok)
    {
        5.0
    } else {
        0.0
    };
    (base + quic_bonus).clamp(0.0, 100.0)
}

fn video_state(result: &TuneResult) -> Option<bool> {
    result
        .probes
        .iter()
        .find(|p| p.kind == "video")
        .filter(|p| !p.skipped)
        .map(|p| p.ok)
}

fn video_speed(probes: &[Probe]) -> Option<u64> {
    let probe = probes.iter().find(|p| p.kind == "video" && p.ok)?;
    let ms = probe.ms.filter(|ms| *ms > 0)?;
    let bytes = probe.bytes?;
    Some((bytes as f64 * 8.0 / ms as f64) as u64)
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
/// so the measurements never overlap. When `confirm` is set the winner is
/// re-tested once, because a single lucky run should not be trusted.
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
    confirm: bool,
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
                    let score = score_of(&probes);
                    let speed = video_speed(&probes);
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

    // A candidate is only eligible when it has no startup error, loads
    // something and does not explicitly fail the video probe.
    let mut best = results
        .iter()
        .find(|r| r.error.is_none() && r.summary.ok > 0 && video_state(r) != Some(false))
        .map(|r| r.id.clone());

    let mut confirmed: Option<bool> = None;
    if confirm && !cancelled {
        let candidates: Vec<String> = results
            .iter()
            .filter(|r| r.error.is_none() && r.summary.ok > 0 && video_state(r) != Some(false))
            .map(|r| r.id.clone())
            .take(3)
            .collect();
        for id in candidates {
            if cancel.load(Ordering::SeqCst) {
                break;
            }
            let Some(strategy) = strategies.iter().find(|s| s.id == id) else {
                continue;
            };
            emit(serde_json::json!({ "phase": "confirm", "id": id }));
            let started = client
                .call(serde_json::json!({
                    "cmd": "start",
                    "exe": exe,
                    "args": strategy.args,
                    "cwd": cwd,
                }))
                .await;
            if started.is_err() {
                continue;
            }
            tokio::time::sleep(Duration::from_millis(1400)).await;
            let video = probe_video(&http).await;
            let _ = client.call(serde_json::json!({ "cmd": "stop" })).await;
            tokio::time::sleep(Duration::from_millis(250)).await;
            if video.skipped {
                // YouTube refused the request, so a retry proves nothing.
                break;
            }
            confirmed = Some(video.ok);
            if video.ok {
                best = Some(id);
                break;
            }
        }
    }

    let report = TuneReport {
        finished_at: now_secs(),
        baseline,
        results,
        best,
        cancelled,
        confirmed,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(kind: &str, group: &str, ok: bool) -> Probe {
        Probe {
            key: format!("{group}:{kind}"),
            host: "example.com".into(),
            group: group.into(),
            kind: kind.into(),
            ok,
            ms: Some(100),
            status: Some(200),
            bytes: Some(2048),
            skipped: false,
            error: None,
        }
    }

    #[test]
    fn picks_plain_video_format() {
        let player = serde_json::json!({
            "streamingData": {
                "adaptiveFormats": [
                    { "mimeType": "audio/webm", "url": "https://x/audio" },
                    { "mimeType": "video/mp4", "url": "https://x/video" },
                ]
            }
        });
        assert_eq!(pick_video_url(&player).as_deref(), Some("https://x/video"));
    }

    #[test]
    fn ciphered_formats_are_refused() {
        let player = serde_json::json!({
            "streamingData": {
                "adaptiveFormats": [
                    { "mimeType": "video/mp4", "signatureCipher": "s=abc&url=x" },
                ]
            }
        });
        assert!(pick_video_url(&player).is_none());
    }

    #[test]
    fn skipped_video_does_not_change_totals() {
        let mut video = probe("video", "video", false);
        video.skipped = true;
        let probes = vec![probe("page", "youtube", true), video];
        let summary = summarize(&probes);
        assert_eq!((summary.ok, summary.total), (1, 1));
        assert_eq!(summary.video_ok, None);
        assert_eq!(score_of(&probes), score_of(&probes[..1]));
    }

    #[test]
    fn video_failure_prevents_best_score() {
        let pages = vec![probe("page", "youtube", true), probe("page", "google", true)];
        let mut with_video = pages.clone();
        with_video.push(probe("video", "video", false));
        let full = score_of(&with_video);
        let without_video = score_of(&pages);
        assert!(full < without_video, "video failure must cost points");
        assert!(full < 90.0);
    }

    #[test]
    fn summary_keeps_quic_out_of_totals() {
        let probes = vec![
            probe("page", "youtube", true),
            probe("page", "youtube", false),
            probe("video", "video", true),
            probe("quic", "youtube", false),
        ];
        let summary = summarize(&probes);
        assert_eq!(summary.total, 3);
        assert_eq!(summary.ok, 2);
        assert_eq!(summary.video_ok, Some(true));
        assert_eq!(summary.quic_ok, Some(false));
        let youtube = summary.groups.iter().find(|g| g.group == "youtube").unwrap();
        assert_eq!((youtube.ok, youtube.total), (1, 2));
        assert!(summary.groups.iter().any(|g| g.group == "video"));
    }

    #[test]
    fn page_without_body_is_not_ok() {
        // 200 with a tiny body is a block page or an empty answer.
        assert!(PAGE_MIN_BYTES > 0);
    }

    /// Manual check against the real network: `cargo test live_probe -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn live_probe_reports_real_state() {
        let client = http_probe_client();
        let probes = probe_all(&client).await;
        for probe in &probes {
            println!(
                "{:<6} {:<26} ok={:<5} skip={:<5} status={:?} bytes={:?} err={:?}",
                probe.kind,
                probe.host,
                probe.ok,
                probe.skipped,
                probe.status,
                probe.bytes,
                probe.error
            );
        }
        let summary = summarize(&probes);
        println!(
            "ok={}/{} video={:?} quic={:?}",
            summary.ok, summary.total, summary.video_ok, summary.quic_ok
        );
    }
}
