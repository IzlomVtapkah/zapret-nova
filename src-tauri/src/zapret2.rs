//! Second-generation engine: `bol-van/zapret2` (`winws2.exe`).
//!
//! Unlike the classic engine there are no `.bat` strategies in the release:
//! zapret2 ships Lua scripts and a packet manipulator, so the GUI defines its
//! own profiles using the documented `--lua-desync` primitives. The release zip
//! is installed into a separate `engine2` folder so both engines can coexist
//! and the user can switch back at any time.

use std::io::Read;
use std::path::Path;
use tauri::{AppHandle, Emitter};

use crate::engine::Release;
use crate::paths;
use crate::strategy::Strategy;

const REPO: &str = "bol-van/zapret2";

/// Real captured Google QUIC Initial (SNI `www.google.com`). Many providers
/// (e.g. Russian ISPs) block YouTube/googlevideo by the SNI inside the QUIC
/// Initial. Sending a decoy Initial with an *allowed* SNI tricks the stateful
/// DPI into letting the flow through — this is exactly what the classic
/// Flowseal profiles do. zapret2's built-in `fake_default_quic` is a version-0
/// packet with no SNI, which is not enough for these providers.
const QUIC_GOOGLE_BLOB: &[u8] =
    include_bytes!("../assets/fake/quic_initial_www_google_com.bin");

fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent("ZapretNova/0.4 (+https://github.com/bol-van/zapret2)")
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .unwrap_or_default()
}

fn emit_stage(app: Option<&AppHandle>, stage: &str, detail: &str) {
    if let Some(app) = app {
        let _ = app.emit(
            "engine-progress",
            serde_json::json!({ "stage": stage, "detail": detail }),
        );
    }
}

/// Newest zapret2 release that carries the Windows zip.
pub async fn fetch_latest() -> Result<Release, String> {
    let value: serde_json::Value = http()
        .get(format!(
            "https://api.github.com/repos/{REPO}/releases/latest"
        ))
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
            arr.iter().find(|a| {
                a.get("name")
                    .and_then(|n| n.as_str())
                    .is_some_and(|n| n.ends_with(".zip") && !n.contains("openwrt"))
            })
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

/// Extracts only the Windows binaries and the top-level Lua scripts.
fn extract(zip_path: &Path, dest: &Path) -> Result<(), String> {
    let file = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("Повреждён архив: {e}"))?;
    let mut bin = 0usize;
    let mut lua = 0usize;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_string();
        let parts: Vec<&str> = name.split('/').collect();
        let rel = if parts.len() == 4
            && parts[1] == "binaries"
            && parts[2] == "windows-x86_64"
        {
            bin += 1;
            Some(format!("bin/{}", parts[3]))
        } else if parts.len() == 3 && parts[1] == "lua" && parts[2].ends_with(".lua") {
            lua += 1;
            Some(format!("lua/{}", parts[2]))
        } else if parts.len() == 4
            && parts[1] == "files"
            && parts[2] == "fake"
            && parts[3].ends_with(".bin")
        {
            // Real fake payloads (QUIC/TLS/HTTP captures) used by the profiles.
            Some(format!("files/fake/{}", parts[3]))
        } else {
            None
        };
        let Some(rel) = rel else { continue };
        let out = dest.join(rel);
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut buf = Vec::with_capacity(entry.size() as usize);
        entry
            .read_to_end(&mut buf)
            .map_err(|e| e.to_string())?;
        std::fs::write(&out, buf).map_err(|e| e.to_string())?;
    }
    if bin == 0 || lua == 0 {
        return Err("В архиве нет windows-x86_64 или lua".into());
    }
    Ok(())
}

fn stamp() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn remove_tree_retry(path: &Path) {
    for _ in 0..6 {
        if !path.exists() {
            return;
        }
        if std::fs::remove_dir_all(path).is_ok() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
}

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

/// Clears `engine2.new` / `engine2.old-*` left behind by an interrupted install
/// or by a file that was still locked right after the swap.
pub fn cleanup_stale() {
    let Ok(entries) = std::fs::read_dir(paths::data_root()) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name == "engine2.new" || name.starts_with("engine2.old-") {
            remove_tree_retry(&entry.path());
        }
    }
}

/// Downloads and installs the Windows build of zapret2 into `engine2`.
pub async fn install(app: Option<&AppHandle>, version: Option<String>) -> Result<Release, String> {
    // zapret2 publishes a single rolling Windows zip, so a pinned older version
    // cannot be downloaded from the API. Refuse instead of mislabelling files.
    let release = match version {
        Some(v) if !v.is_empty() => {
            let r = fetch_latest().await?;
            if r.version != v {
                return Err(format!(
                    "Доступна только последняя версия zapret2 ({})",
                    r.version
                ));
            }
            r
        }
        _ => fetch_latest().await?,
    };

    emit_stage(app, "download", &format!("Скачивание zapret2 {}", release.version));
    let resp = http()
        .get(&release.url)
        .send()
        .await
        .map_err(|e| format!("Не удалось скачать zapret2: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub вернул код {}", resp.status()));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Ошибка загрузки: {e}"))?;
    crate::update::verify_digest(&bytes, release.digest.as_deref())?;

    let tmp = paths::tmp_dir();
    let zip_path = tmp.join(format!("zapret2-{}.zip", release.version));
    std::fs::write(&zip_path, &bytes).map_err(|e| e.to_string())?;

    emit_stage(app, "extract", "Распаковка zapret2");
    let extract_dir = tmp.join("zapret2-extract");
    let _ = std::fs::remove_dir_all(&extract_dir);
    std::fs::create_dir_all(&extract_dir).map_err(|e| e.to_string())?;
    let zp = zip_path.clone();
    let ed = extract_dir.clone();
    let extracted = tokio::task::spawn_blocking(move || extract(&zp, &ed))
        .await
        .map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&zip_path);
    extracted?;

    emit_stage(app, "install", "Установка zapret2");
    let staging = paths::data_root().join("engine2.new");
    remove_tree_retry(&staging);
    if let Err(e) = std::fs::rename(&extract_dir, &staging) {
        let _ = std::fs::remove_dir_all(&extract_dir);
        return Err(format!("Не удалось подготовить zapret2: {e}"));
    }

    let engine = paths::engine2_dir();
    if engine.exists() {
        let old = paths::data_root().join(format!("engine2.old-{}", stamp()));
        remove_tree_retry(&old);
        if rename_retry(&engine, &old).is_err() {
            remove_tree_retry(&staging);
            return Err("Не удалось заменить zapret2: папка занята".into());
        }
        remove_tree_retry(&old);
    }
    if let Err(e) = rename_retry(&staging, &engine) {
        return Err(format!("Не удалось установить zapret2: {e}"));
    }

    std::fs::write(paths::engine2_version_file(), &release.version)
        .map_err(|e| e.to_string())?;

    if !ready() || !driver_ready() {
        return Err(
            "zapret2 установлен не полностью: нет winws2.exe, WinDivert64.sys или Lua-скриптов"
                .into(),
        );
    }
    emit_stage(app, "done", &release.version);
    Ok(release)
}

/// True when winws2 and the Lua scripts needed by the profiles are present.
pub fn ready() -> bool {
    let bin = paths::engine2_bin();
    let lua = paths::engine2_lua();
    bin.join("winws2.exe").is_file()
        && lua.join("zapret-lib.lua").is_file()
        && lua.join("zapret-antidpi.lua").is_file()
        && lua.join("zapret-auto.lua").is_file()
}

pub fn driver_ready() -> bool {
    paths::engine2_bin().join("WinDivert64.sys").is_file()
}

/// Executable and working directory used to launch the engine.
pub fn run_paths() -> Option<(String, String)> {
    if !ready() {
        return None;
    }
    let bin = paths::engine2_bin();
    Some((
        bin.join("winws2.exe").to_string_lossy().to_string(),
        bin.to_string_lossy().to_string(),
    ))
}

fn lua_args() -> String {
    let lua = paths::engine2_lua();
    let p = lua.display();
    // Load the real Google QUIC fake as the `quic_google` blob. If an
    // already-installed engine predates `files/fake`, materialise the blob
    // from the embedded copy so no full engine re-download is required.
    let mut blobs = String::new();
    let fake_dir = paths::engine2_fake();
    let _ = std::fs::create_dir_all(&fake_dir);
    let quic = fake_dir.join("quic_initial_www_google_com.bin");
    if !quic.is_file() {
        let _ = std::fs::write(&quic, QUIC_GOOGLE_BLOB);
    }
    if quic.is_file() {
        blobs.push_str(&blob_arg("quic_google", &quic));
    }
    // The `@` must sit before the quotes, exactly as the upstream examples do.
    format!(
        "{blobs}--lua-init=@\"{p}\\zapret-lib.lua\" --lua-init=@\"{p}\\zapret-antidpi.lua\" --lua-init=@\"{p}\\zapret-auto.lua\""
    )
}

/// Builds a `--blob` argument. The exact grammar is `<name>:@<file>` — the
/// colon after the name is mandatory, otherwise the parser reads the drive
/// letter of the path as part of the identifier (`bad identifier 'x@C'`).
fn blob_arg(name: &str, path: &std::path::Path) -> String {
    format!("--blob={name}:@\"{}\" ", path.display())
}

fn merge_ports(base: &[&str], extra: &str) -> String {
    let mut parts: Vec<String> = base.iter().map(|s| s.to_string()).collect();
    for p in extra.split(',') {
        let p = p.trim();
        if !p.is_empty() && !parts.iter().any(|x| x == p) {
            parts.push(p.to_string());
        }
    }
    parts.join(",")
}

fn wf_args(game_tcp: &str, game_udp: &str) -> String {
    let tcp = merge_ports(&["80", "443", "2053", "2083", "2087", "2096", "8443"], game_tcp);
    let udp = merge_ports(&["443", "19294-19344", "50000-50100"], game_udp);
    // Outgoing only: winws2 pulls the matching responses in through conntrack,
    // so separate `-in` filters would just intercept more packets for no gain.
    format!(
        "--wf-tcp-out={tcp} --wf-udp-out={udp} --wf-filter-lan=1"
    )
}

fn ports_of(args: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in args.split_whitespace() {
        if let Some(v) = part.strip_prefix("--wf-tcp-out=") {
            out.push(format!("tcp: {v}"));
        } else if let Some(v) = part.strip_prefix("--wf-udp-out=") {
            out.push(format!("udp: {v}"));
        }
    }
    out
}

/// Builds `--new`-separated profiles for one strategy variant. Each profile
/// covers HTTP/80 and TLS/443 and (via a fake) QUIC/443. The TCP profiles keep
/// `--out-range=-d10`, so only the first packets of a connection are inspected:
/// the handshake is what DPI looks at, and skipping the rest of the stream
/// keeps CPU low.
fn profile_set(variant: &str, game_tcp: &str, game_udp: &str) -> String {
    const HTTP: &str = "--filter-tcp=80 --filter-l7=http --out-range=-d10 --payload=http_req";
    const TLS: &str =
        "--filter-tcp=443 --filter-l7=tls --out-range=-d10 --payload=tls_client_hello";
    const QUIC: &str = "--filter-udp=443 --filter-l7=quic --payload=quic_initial";
    const QUIC_FAKE: &str = "--lua-desync=fake:blob=quic_google:repeats=6";

    // HTTP / TLS / QUIC desync chains — every action already carries its
    // `--lua-desync=` prefix. `oob` and `wssize` are wired up separately below
    // because they need non-standard filters.
    let (http, tls, quic) = match variant {
        "multisplit" => (
            "--lua-desync=multisplit:pos=method+2",
            "--lua-desync=multisplit:pos=1,midsld",
            QUIC_FAKE,
        ),
        "multidisorder" => (
            "--lua-desync=multidisorder:pos=method+2",
            "--lua-desync=multidisorder:pos=1,midsld",
            QUIC_FAKE,
        ),
        "fakedsplit" => (
            "--lua-desync=fakedsplit:pos=method+2:pattern=fake_default_http:tcp_md5",
            "--lua-desync=fakedsplit:pos=1:pattern=fake_default_tls:tcp_md5",
            QUIC_FAKE,
        ),
        "fakeddisorder" => (
            "--lua-desync=fakeddisorder:pos=method+2:pattern=fake_default_http:tcp_md5",
            "--lua-desync=fakeddisorder:pos=1:pattern=fake_default_tls:tcp_md5",
            QUIC_FAKE,
        ),
        "hostfake" => (
            "--lua-desync=hostfakesplit:tcp_md5",
            "--lua-desync=hostfakesplit:tcp_md5",
            QUIC_FAKE,
        ),
        "fake-hostfake" => (
            "--lua-desync=fake:blob=fake_default_http:tcp_md5 --lua-desync=hostfakesplit:tcp_md5",
            "--lua-desync=fake:blob=fake_default_tls:tcp_md5:tcp_seq=-10000 --lua-desync=hostfakesplit:tcp_md5",
            QUIC_FAKE,
        ),
        "syndata" => (
            "--lua-desync=syndata:blob=fake_default_http:tcp_md5",
            "--lua-desync=syndata:blob=fake_default_tls:tcp_md5",
            QUIC_FAKE,
        ),
        "seqovl" => (
            "--lua-desync=multisplit:pos=method+2:seqovl=1",
            "--lua-desync=multisplit:pos=midsld:seqovl=1",
            QUIC_FAKE,
        ),
        "fake" => (
            "--lua-desync=fake:blob=fake_default_http:tcp_md5",
            "--lua-desync=fake:blob=fake_default_tls:tcp_md5:tcp_seq=-10000",
            QUIC_FAKE,
        ),
        "alt" => (
            "--lua-desync=fake:blob=fake_default_http:tcp_md5 --lua-desync=multisplit:pos=method+2,midsld",
            "--lua-desync=fake:blob=fake_default_tls:tcp_md5:tcp_seq=-10000 --lua-desync=multisplit:pos=1,midsld",
            "--lua-desync=fake:blob=quic_google:repeats=8",
        ),
        // "standard" and anything unknown fall back to the reference profile
        // from `config.default`.
        _ => (
            "--lua-desync=fake:blob=fake_default_http:tcp_md5 --lua-desync=multisplit:pos=method+2",
            "--lua-desync=fake:blob=fake_default_tls:tcp_md5:tcp_seq=-10000 --lua-desync=multidisorder:pos=1,midsld",
            QUIC_FAKE,
        ),
    };

    let mut out = String::new();
    if variant == "oob" {
        // OOB shifts sequence numbers and inserts a byte into the first data
        // packet. It cannot be payload-filtered, so it hooks the first packet
        // of every TCP flow via `--in-range=-s1`.
        out.push_str("--filter-tcp=80 --in-range=-s1 --lua-desync=oob:urp=b --new ");
        out.push_str("--filter-tcp=443 --in-range=-s1 --lua-desync=oob:urp=b --new ");
    } else if variant == "syndata" {
        // syndata injects a payload into the TCP SYN, so it must run on the
        // handshake without a `--payload` filter (the SYN carries no payload).
        out.push_str("--filter-tcp=80 --lua-desync=syndata:blob=fake_default_http:tcp_md5 --new ");
        out.push_str("--filter-tcp=443 --lua-desync=syndata:blob=fake_default_tls:tcp_md5 --new ");
    } else if variant == "wssize" {
        // wssize spoofs the TCP window in the handshake, so the TLS part also
        // drops the `--payload` filter; HTTP keeps a plain fake fallback.
        out.push_str(&format!(
            "{HTTP} --lua-desync=fake:blob=fake_default_http:tcp_md5 --new "
        ));
        out.push_str("--filter-tcp=443 --lua-desync=wssize:wsize=1:scale=6 --new ");
    } else {
        out.push_str(&format!("{HTTP} {http} --new "));
        out.push_str(&format!("{TLS} {tls} --new "));
    }
    out.push_str(&format!("{QUIC} {quic}"));

    if !game_tcp.trim().is_empty() {
        out.push_str(&format!(
            " --new --filter-tcp={game_tcp} --lua-desync=multisplit:pos=1"
        ));
    }
    if !game_udp.trim().is_empty() {
        out.push_str(&format!(
            " --new --filter-udp={game_udp} --lua-desync=multisplit:pos=1"
        ));
    }
    out
}

/// Human-readable desync tags shown as chips in the Strategies tab.
fn desyncs_of(variant: &str) -> Vec<String> {
    let tags: &[&str] = match variant {
        "standard" => &["fake", "multisplit", "multidisorder"],
        "alt" => &["fake", "multisplit"],
        "fake" => &["fake"],
        "multisplit" => &["multisplit"],
        "multidisorder" => &["multidisorder"],
        "fakedsplit" => &["fake", "fakedsplit"],
        "fakeddisorder" => &["fake", "fakeddisorder"],
        "hostfake" => &["fake", "hostfakesplit"],
        "fake-hostfake" => &["fake", "hostfakesplit"],
        "syndata" => &["syndata", "fake"],
        "seqovl" => &["multisplit", "seqovl"],
        "oob" => &["oob"],
        "wssize" => &["wssize", "fake"],
        _ => &["fake"],
    };
    tags.iter().map(|s| s.to_string()).collect()
}

/// Profiles shown in the Strategies tab when the zapret2 engine is selected.
/// `game_tcp` / `game_udp` are already empty when the game filter is off.
pub fn strategies(game_tcp: &str, game_udp: &str) -> Vec<Strategy> {
    if !ready() {
        return Vec::new();
    }
    let wf = wf_args(game_tcp, game_udp);
    let lua = lua_args();
    // Ordered from "most likely" to "last resort". `standard` mirrors the
    // upstream `config.default`; the rest cover the blockcheck2 technique
    // families (fake / split / disorder / faked / hostfake / syndata / seqovl /
    // oob / wssize). Autotune sweeps them in this order.
    let defs: [(&str, &str, &str); 13] = [
        ("z2:standard", "zapret2 · Standard", "standard"),
        ("z2:alt", "zapret2 · Alternative", "alt"),
        ("z2:fake", "zapret2 · Simple fake", "fake"),
        ("z2:multisplit", "zapret2 · Multisplit", "multisplit"),
        ("z2:multidisorder", "zapret2 · Multidisorder", "multidisorder"),
        ("z2:fakedsplit", "zapret2 · Fake split", "fakedsplit"),
        ("z2:fakeddisorder", "zapret2 · Fake disorder", "fakeddisorder"),
        ("z2:hostfake", "zapret2 · Host-fake split", "hostfake"),
        ("z2:fake-hostfake", "zapret2 · Fake + host-fake", "fake-hostfake"),
        ("z2:syndata", "zapret2 · SYN data", "syndata"),
        ("z2:seqovl", "zapret2 · Seq-overlap", "seqovl"),
        ("z2:oob", "zapret2 · OOB byte", "oob"),
        ("z2:wssize", "zapret2 · Window size", "wssize"),
    ];
    defs.into_iter()
        .map(|(id, name, variant)| {
            let args = format!("{wf} {lua} {}", profile_set(variant, game_tcp, game_udp));
            Strategy {
                id: id.to_string(),
                name: name.to_string(),
                group: "zapret2".to_string(),
                variant: String::new(),
                ports: ports_of(&args),
                args,
                desyncs: desyncs_of(variant),
                features: vec!["fake-tls".to_string(), "quic".to_string()],
                file: String::new(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_ports_are_used() {
        let args = wf_args("", "");
        assert!(args.contains("--wf-tcp-out=80,443,2053,2083,2087,2096,8443"));
        assert!(args.contains("--wf-udp-out=443,19294-19344,50000-50100"));
        // Responses come back through conntrack, so no incoming filters.
        assert!(!args.contains("--wf-tcp-in"));
        assert!(!args.contains("--wf-udp-in"));
    }

    #[test]
    fn merge_ports_appends_without_duplicates() {
        assert_eq!(merge_ports(&["443"], "443,5000-6000"), "443,5000-6000");
        assert_eq!(merge_ports(&["443"], " , "), "443");
        assert_eq!(merge_ports(&["443"], "8443"), "443,8443");
    }

    #[test]
    fn profiles_are_new_separated() {
        // http, tls and quic => exactly two separators.
        assert_eq!(profile_set("standard", "", "").matches("--new").count(), 2);
        assert_eq!(profile_set("alt", "", "").matches("--new").count(), 2);
        assert_eq!(profile_set("fake", "", "").matches("--new").count(), 2);
        assert!(!profile_set("standard", "", "").contains(",,"));
    }

    #[test]
    fn game_ports_add_two_more_profiles() {
        let off = profile_set("standard", "", "");
        assert!(!off.contains("--filter-tcp=,"));
        assert!(!off.contains("--filter-udp=,"));

        let on = profile_set("standard", "1024-65535", "1024-65535");
        assert_eq!(on.matches("--new").count(), 4);
        assert!(on.contains("--filter-tcp=1024-65535 --lua-desync=multisplit:pos=1"));
        assert!(on.contains("--filter-udp=1024-65535 --lua-desync=multisplit:pos=1"));
    }

    #[test]
    fn every_variant_is_well_formed() {
        let variants = [
            "standard",
            "alt",
            "fake",
            "multisplit",
            "multidisorder",
            "fakedsplit",
            "fakeddisorder",
            "hostfake",
            "fake-hostfake",
            "syndata",
            "seqovl",
            "oob",
            "wssize",
        ];
        for v in variants {
            let p = profile_set(v, "", "");
            // http + tls + quic => exactly two separators, three profiles.
            assert_eq!(p.matches("--new").count(), 2, "variant {v}: profile count");
            assert!(p.starts_with("--filter-tcp=80"), "variant {v}: http first");
            assert!(
                p.contains("--filter-udp=443 --filter-l7=quic"),
                "variant {v}: quic block"
            );
            assert!(!p.contains(",,"), "variant {v}: empty port list");
            assert!(!p.contains("  "), "variant {v}: double space");
        }
    }

    #[test]
    fn oob_hooks_first_packet_without_payload_filter() {
        let p = profile_set("oob", "", "");
        assert!(p.contains("--in-range=-s1 --lua-desync=oob:urp=b"));
        // OOB cannot be payload-filtered, so no payload filter on the TCP part.
        assert!(!p.contains("--payload=http_req"));
        assert!(p.contains("--filter-udp=443"));
    }

    #[test]
    fn fake_hostfake_chains_two_instances() {
        let p = profile_set("fake-hostfake", "", "");
        assert!(p.contains(
            "--lua-desync=fake:blob=fake_default_http:tcp_md5 --lua-desync=hostfakesplit:tcp_md5"
        ));
    }

    #[test]
    fn blob_arg_has_mandatory_colon() {
        // Regression: `name@file` made winws2 die with "bad identifier 'x@C'".
        // The grammar is `name:@file`.
        let p = std::path::Path::new("C:\\dir\\fake.bin");
        let a = blob_arg("quic_google", p);
        assert_eq!(a, "--blob=quic_google:@\"C:\\dir\\fake.bin\" ");
        assert!(a.starts_with("--blob=quic_google:@\""));
    }

    #[test]
    fn quic_uses_real_google_blob_not_placeholder() {
        for v in [
            "standard",
            "alt",
            "fake",
            "multisplit",
            "multidisorder",
            "fakedsplit",
            "fakeddisorder",
            "hostfake",
            "fake-hostfake",
            "syndata",
            "seqovl",
            "oob",
            "wssize",
        ] {
            let p = profile_set(v, "", "");
            assert!(!p.contains("fake_default_quic"), "variant {v} still uses placeholder");
            assert!(p.contains("blob=quic_google"), "variant {v} missing real quic blob");
        }
    }
}
