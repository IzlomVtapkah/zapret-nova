use serde::Serialize;
use std::time::Duration;
use tokio::process::Command;

use crate::autotune;
use crate::config::SERVICE_NAME;
use crate::paths;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Resolves a host through the system DNS (what the browser uses).
async fn system_addrs(host: &str) -> Vec<String> {
    let host = host.to_string();
    tokio::task::spawn_blocking(move || {
        use std::net::ToSocketAddrs;
        (host.as_str(), 443u16)
            .to_socket_addrs()
            .map(|addrs| addrs.map(|addr| addr.ip().to_string()).collect::<Vec<_>>())
            .unwrap_or_default()
    })
    .await
    .unwrap_or_default()
}

/// Resolves a host through Cloudflare DoH, which the ISP cannot rewrite.
async fn doh_addrs(client: &reqwest::Client, host: &str) -> Option<Vec<String>> {
    let url = format!("https://cloudflare-dns.com/dns-query?name={host}&type=A");
    let resp = client
        .get(url)
        .header("accept", "application/dns-json")
        .timeout(Duration::from_secs(6))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let value: serde_json::Value = resp.json().await.ok()?;
    let answers = value.get("Answer")?.as_array()?;
    Some(
        answers
            .iter()
            .filter_map(|answer| answer.get("data")?.as_str().map(str::to_string))
            .collect(),
    )
}

/// Returns the page text when HTTP is hijacked by a captive portal.
async fn captive_portal(client: &reqwest::Client) -> Option<String> {
    let resp = client
        .get("http://www.msftconnecttest.com/connecttest.txt")
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body = resp.text().await.ok()?;
    if body.trim_start().starts_with("Microsoft Connect Test") {
        None
    } else {
        Some(body.trim().chars().take(120).collect())
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub id: String,
    pub level: String,
    pub data: serde_json::Value,
}

fn check(id: &str, level: &str, data: serde_json::Value) -> Check {
    Check {
        id: id.to_string(),
        level: level.to_string(),
        data,
    }
}

async fn run(exe: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(exe)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .await
        .ok()?;
    let mut text = String::from_utf8_lossy(&out.stdout).to_string();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    Some(text)
}

/// Reads a single value from the registry via `reg query`.
async fn reg_value(key: &str, name: &str) -> Option<String> {
    let text = run("reg", &["query", key, "/v", name]).await?;
    for line in text.lines() {
        let trimmed = line.trim_start();
        let Some(rest) = trimmed.strip_prefix(name) else {
            continue;
        };
        if !rest.chars().next().is_some_and(|c| c.is_whitespace()) {
            continue;
        }
        let ty = rest.split_whitespace().next()?;
        let pos = line.find(ty)?;
        return Some(line[pos + ty.len()..].trim().to_string());
    }
    None
}

fn path_issues() -> Vec<String> {
    let mut found = Vec::new();
    let mut targets = vec![paths::engine_dir()];
    if paths::engine2_dir().exists() {
        targets.push(paths::engine2_dir());
    }
    if let Ok(exe) = std::env::current_exe() {
        targets.push(exe);
    }
    for p in targets {
        let s = p.to_string_lossy().to_string();
        if s.chars().any(|c| !c.is_ascii()) {
            found.push(format!("{s} — не-ASCII в пути"));
        }
        if s.to_lowercase().contains("onedrive") {
            found.push(format!("{s} — внутри OneDrive"));
        }
    }
    found
}

fn extract_state(text: &str) -> Option<String> {
    for token in [
        "RUNNING",
        "STOPPED",
        "STOP_PENDING",
        "START_PENDING",
        "PAUSE_PENDING",
        "PAUSED",
    ] {
        if text.contains(token) {
            return Some(token.to_string());
        }
    }
    None
}

/// Returns whether the service is registered and its current state.
///
/// `sc.exe` prints its headers in the OEM code page (CP866 on Russian Windows),
/// so the localized `SERVICE_NAME`/`ИМЯ_СЛУЖБЫ` label does not survive a UTF-8
/// read. The state token (`RUNNING`, `STOPPED`, …) is always English, and a
/// missing service only prints the `1060` error without any state line, so that
/// is what we key on.
pub async fn service_info(name: &str) -> (bool, Option<String>) {
    let Some(text) = run("sc.exe", &["query", name]).await else {
        return (false, None);
    };
    if text.contains("1060") || text.to_lowercase().contains("does not exist") {
        return (false, None);
    }
    let state = extract_state(&text);
    (state.is_some(), state)
}

pub async fn tasklist_pid(image: &str) -> Option<u32> {
    let text = run(
        "tasklist",
        &["/FI", &format!("IMAGENAME eq {image}"), "/FO", "CSV", "/NH"],
    )
    .await?;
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

fn hosts_suspicious() -> Vec<String> {
    let path = r"C:\Windows\System32\drivers\etc\hosts";
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let lower = line.to_lowercase();
        let blocking = lower.starts_with("127.0.0.1")
            || lower.starts_with("0.0.0.0")
            || lower.starts_with("::1");
        let target = ["youtube.com", "youtu.be", "discord.com", "discordapp", "googlevideo", "ytimg"]
            .iter()
            .any(|d| lower.contains(d));
        if blocking && target {
            out.push(line.to_string());
        }
    }
    out
}

pub async fn detect_conflicts() -> Vec<String> {
    let mut conflicts: Vec<String> = Vec::new();
    for name in [
        "zapret",
        "GoodbyeDPI",
        "goodbyedpi",
        "discordfix_zapret",
        "winws1",
        "winws2",
    ] {
        let (reg, state) = service_info(name).await;
        if reg && state.as_deref() == Some("RUNNING") {
            conflicts.push(format!("service:{name}"));
        }
    }
    for image in ["goodbyedpi.exe", "GoodbyeDPI.exe", "spoofdpi.exe", "nfqws.exe"] {
        if tasklist_pid(image).await.is_some() {
            conflicts.push(format!("process:{image}"));
        }
    }
    conflicts
}

pub async fn run_all(custom_sites: &[String], engine: &str) -> Vec<Check> {
    let mut checks: Vec<Check> = Vec::new();
    let selected2 = engine == "zapret2";

    // 1. Engine presence / version
    let installed = autotune::engine_ready_for(engine);
    let version = if selected2 {
        paths::installed_engine2_version()
    } else {
        paths::installed_version()
    };
    let latest = if selected2 {
        match tokio::time::timeout(
            std::time::Duration::from_secs(8),
            crate::zapret2::fetch_latest(),
        )
        .await
        {
            Ok(Ok(r)) => Some(r.version),
            _ => None,
        }
    } else {
        match tokio::time::timeout(
            std::time::Duration::from_secs(8),
            crate::engine::fetch_latest(),
        )
        .await
        {
            Ok(Ok(r)) => Some(r.version),
            _ => None,
        }
    };
    let outdated = match (&version, &latest) {
        (Some(v), Some(l)) => v != l,
        _ => false,
    };
    let level = if !installed {
        "error"
    } else if outdated {
        "warn"
    } else {
        "ok"
    };
    checks.push(check(
        "engine",
        level,
        serde_json::json!({
            "installed": installed,
            "version": version,
            "latest": latest,
            "outdated": outdated,
            "engine": if selected2 { "zapret2" } else { "zapret" },
            "path": if selected2 { paths::engine2_dir() } else { paths::engine_dir() }.to_string_lossy(),
        }),
    ));

    // 2. Privileges
    checks.push(check(
        "privileges",
        "info",
        serde_json::json!({ "elevated": crate::elevate::is_admin() }),
    ));

    // 3. Current process state
    let pid = if selected2 {
        match tasklist_pid("winws2.exe").await {
            Some(p) => Some(p),
            None => tasklist_pid("winws.exe").await,
        }
    } else {
        match tasklist_pid("winws.exe").await {
            Some(p) => Some(p),
            None => tasklist_pid("winws2.exe").await,
        }
    };
    let (service_installed, service_state) = service_info(SERVICE_NAME).await;
    let mode = if service_state.as_deref() == Some("RUNNING") {
        "service"
    } else if pid.is_some() {
        "host"
    } else {
        "off"
    };
    checks.push(check(
        "runtime",
        if pid.is_some() { "ok" } else { "info" },
        serde_json::json!({ "running": pid.is_some(), "pid": pid, "mode": mode }),
    ));

    // 4. Our service
    checks.push(check(
        "service",
        "info",
        serde_json::json!({ "installed": service_installed, "state": service_state }),
    ));

    // 5. WinDivert driver (also catches a driver left loaded with no process)
    let (windivert_installed, windivert_state) = service_info("windivert").await;
    let stuck = windivert_installed && windivert_state.as_deref() == Some("RUNNING") && pid.is_none();
    // WinDivert loads the driver from the engine folder, not System32.
    let driver = if selected2 {
        paths::engine2_bin()
    } else {
        paths::engine_bin()
    }
    .join("WinDivert64.sys");
    let driver_present = driver.is_file();
    checks.push(check(
        "windivert",
        if !windivert_installed {
            "info"
        } else if stuck || !driver_present {
            "warn"
        } else {
            "ok"
        },
        serde_json::json!({
            "installed": windivert_installed,
            "state": windivert_state,
            "stuck": stuck,
            "driver": driver.to_string_lossy(),
            "filePresent": driver_present,
        }),
    ));

    // 6. Base Filtering Engine — WinDivert is useless without it
    let (bfe_installed, bfe_state) = service_info("bfe").await;
    let bfe_running = bfe_state.as_deref() == Some("RUNNING");
    checks.push(check(
        "bfe",
        if bfe_running { "ok" } else { "error" },
        serde_json::json!({ "installed": bfe_installed, "state": bfe_state, "running": bfe_running }),
    ));

    // 7. TCP timestamps (some providers/middleboxes behave better without them)
    let timestamps = match run("netsh", &["interface", "tcp", "show", "global"]).await {
        Some(text) => {
            let mut result: Option<bool> = None;
            for line in text.lines() {
                let lower = line.to_lowercase();
                if lower.contains("timestamps") || lower.contains("метки времени") {
                    if lower.contains("disabled") || lower.contains("отключ") {
                        result = Some(false);
                    } else if lower.contains("enabled") || lower.contains("включ") {
                        result = Some(true);
                    }
                    break;
                }
            }
            result
        }
        None => None,
    };
    checks.push(check(
        "timestamps",
        if timestamps == Some(false) { "warn" } else { "ok" },
        serde_json::json!({ "enabled": timestamps }),
    ));

    // 8. System proxy — a dead proxy breaks every site
    let proxy_enable = reg_value(
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
        "ProxyEnable",
    )
    .await;
    let proxy_server = reg_value(
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
        "ProxyServer",
    )
    .await;
    let proxy_on = proxy_enable
        .as_deref()
        .map(|v| v.trim() != "0x0" && v.trim() != "0")
        .unwrap_or(false);
    checks.push(check(
        "proxy",
        if proxy_on { "warn" } else { "ok" },
        serde_json::json!({ "enabled": proxy_on, "server": proxy_server }),
    ));

    // 9. Encrypted DNS (DoH): without it the ISP can still spoof answers
    let doh = reg_value(
        r"HKLM\SYSTEM\CurrentControlSet\Services\Dnscache\Parameters",
        "EnableAutoDoh",
    )
    .await;
    let doh_on = doh
        .as_deref()
        .and_then(|v| {
            let v = v.trim();
            if let Some(hex) = v.strip_prefix("0x") {
                u32::from_str_radix(hex, 16).ok()
            } else {
                v.parse::<u32>().ok()
            }
        })
        .is_some_and(|v| v >= 2);
    checks.push(check(
        "dns",
        if doh_on { "ok" } else { "info" },
        serde_json::json!({ "enabled": doh_on }),
    ));

    let http = autotune::http_probe_client();

    // 9b. DNS integrity: a poisoned answer cannot be fixed by packet tricks.
    let system_dns = system_addrs("www.youtube.com").await;
    let doh_dns = doh_addrs(&http, "www.youtube.com").await;
    let dns_spoofed = match &doh_dns {
        Some(doh) if !doh.is_empty() && !system_dns.is_empty() => {
            system_dns.iter().all(|ip| !doh.contains(ip))
        }
        _ => false,
    };
    let dns_level = if system_dns.is_empty() {
        "error"
    } else if dns_spoofed {
        "warn"
    } else {
        "ok"
    };
    checks.push(check(
        "dnsIntegrity",
        dns_level,
        serde_json::json!({
            "system": system_dns,
            "doh": doh_dns,
            "spoofed": dns_spoofed,
        }),
    ));

    // 9c. Captive portal / HTTP interception.
    let captive = captive_portal(&http).await;
    checks.push(check(
        "captive",
        if captive.is_some() { "warn" } else { "ok" },
        serde_json::json!({ "page": captive }),
    ));

    // 6. Competing tools
    let conflicts = detect_conflicts().await;
    checks.push(check(
        "conflicts",
        if conflicts.is_empty() { "ok" } else { "warn" },
        serde_json::json!({ "items": conflicts }),
    ));

    // 7. VPNs and tunnels that fight with the bypass
    let mut vpns: Vec<String> = Vec::new();
    for image in [
        "openvpn.exe",
        "wireguard.exe",
        "wireguard-go.exe",
        "amneziawg.exe",
        "nordvpnd.exe",
        "ProtonVPN.exe",
        "windscribe.exe",
        "v2ray.exe",
        "xray.exe",
        "sing-box.exe",
        "nekoray.exe",
        "tun2socks.exe",
        "outline.exe",
    ] {
        if tasklist_pid(image).await.is_some() {
            vpns.push(image.to_string());
        }
    }
    checks.push(check(
        "vpn",
        if vpns.is_empty() { "ok" } else { "warn" },
        serde_json::json!({ "items": vpns }),
    ));

    // 7. Live connectivity
    let mut probes = autotune::probe_all(&http).await;
    let custom = autotune::probe_custom(&http, custom_sites).await;
    let custom_count = custom.len();
    probes.extend(custom);
    let summary = autotune::summarize(&probes);
    let video_skipped = probes.iter().any(|p| p.kind == "video" && p.skipped);
    let level = if summary.ok == 0 {
        "error"
    } else if summary.ok == summary.total && !video_skipped {
        "ok"
    } else {
        "warn"
    };
    checks.push(check(
        "connectivity",
        level,
        serde_json::json!({
            "summary": summary,
            "probes": probes,
            "customCount": custom_count,
            "bypassRunning": pid.is_some(),
        }),
    ));

    // 8. hosts file hijacks
    let suspicious = hosts_suspicious();
    checks.push(check(
        "hosts",
        if suspicious.is_empty() { "ok" } else { "warn" },
        serde_json::json!({ "entries": suspicious }),
    ));

    // 9. Lists (classic) or Lua scripts (zapret2)
    let mut missing: Vec<String> = Vec::new();
    // How stale the IPSet list is. Refreshed automatically by the app after 30 days.
    let ipset_age = crate::engine::ipset_age_days(if selected2 { "zapret2" } else { "zapret" });
    if selected2 {
        for name in [
            "zapret-lib.lua",
            "zapret-antidpi.lua",
            "zapret-auto.lua",
        ] {
            if !paths::engine2_lua().join(name).is_file() {
                missing.push(name.to_string());
            }
        }
    } else {
        for name in [
            "list-general.txt",
            "list-exclude.txt",
            "ipset-all.txt",
        ] {
            let p = paths::engine_lists().join(name);
            match std::fs::metadata(&p) {
                Ok(m) if m.len() > 0 => {}
                _ => missing.push(name.to_string()),
            }
        }
    }
    checks.push(check(
        "lists",
        if missing.is_empty() && ipset_age.map_or(true, |d| d <= 45) {
            "ok"
        } else {
            "warn"
        },
        serde_json::json!({
            "missing": missing,
            "ipsetAgeDays": ipset_age,
        }),
    ));

    // 11. Install path quirks: non-ASCII breaks winws, OneDrive breaks files
    let issues = path_issues();
    checks.push(check(
        "path",
        if issues.is_empty() { "ok" } else { "warn" },
        serde_json::json!({
            "items": issues,
            "path": paths::data_root().to_string_lossy(),
        }),
    ));

    checks
}
