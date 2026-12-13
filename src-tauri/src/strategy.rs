use serde::Serialize;
use std::path::Path;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Strategy {
    pub id: String,
    pub name: String,
    pub group: String,
    pub variant: String,
    pub args: String,
    pub desyncs: Vec<String>,
    pub features: Vec<String>,
    pub ports: Vec<String>,
    /// Source `.bat` file, used for export.
    pub file: String,
}

/// Joins `^`-continued lines into single logical command lines.
fn logical_lines(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        if let Some(stripped) = line.strip_suffix('^') {
            cur.push_str(stripped);
            cur.push(' ');
        } else {
            cur.push_str(line);
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur);
    }
    out
}

fn tokenize(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut in_quote = false;
    for ch in s.chars() {
        match ch {
            '"' => {
                in_quote = !in_quote;
                cur.push(ch);
            }
            ' ' | '\t' if !in_quote => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn tidy_list(value: &str) -> String {
    let mut s = value.to_string();
    while s.contains(",,") {
        s = s.replace(",,", ",");
    }
    s.trim_matches(',').to_string()
}

fn substitute(
    text: &str,
    engine: &Path,
    game_tcp: &str,
    game_udp: &str,
) -> String {
    let bin = format!("{}\\", engine.join("bin").display());
    let lists = format!("{}\\", engine.join("lists").display());
    let dp0 = format!("{}\\", engine.display());
    text.replace("%BIN%", &bin)
        .replace("%LISTS%", &lists)
        .replace("%~dp0", &dp0)
        .replace("%GameFilterTCP%", game_tcp)
        .replace("%GameFilterUDP%", game_udp)
}

fn analyze(args: &str) -> (Vec<String>, Vec<String>) {
    let mut desyncs: Vec<String> = Vec::new();
    for part in args.split_whitespace() {
        if let Some(v) = part.strip_prefix("--dpi-desync=") {
            for d in v.trim_matches('"').split(',') {
                let d = d.trim();
                if !d.is_empty() && !desyncs.iter().any(|x| x == d) {
                    desyncs.push(d.to_string());
                }
            }
        }
    }

    let mut features: Vec<String> = Vec::new();
    let mut add = |name: &str, needle: &str| {
        if args.contains(needle) && !features.iter().any(|x| x == name) {
            features.push(name.to_string());
        }
    };
    add("quic", "--dpi-desync-fake-quic");
    add("discord", "--dpi-desync-fake-discord");
    add("stun", "--dpi-desync-fake-stun");
    add("seqovl", "--dpi-desync-split-seqovl=");
    add("anyproto", "--dpi-desync-any-protocol=1");
    add("ipid-zero", "--ip-id=zero");
    add("cutoff", "--dpi-desync-cutoff=");
    add("fooling", "--dpi-desync-fooling=");
    add("autottl", "--dpi-desync-autottl");
    add("badseq", "--dpi-desync-badseq");
    add("hostfakesplit", "--dpi-desync-hostfakesplit");
    add("l7-discord", "--filter-l7=discord");
    add("fake-tls", "--dpi-desync-fake-tls=");

    (desyncs, features)
}

fn ports(args: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in args.split_whitespace() {
        for prefix in ["--wf-tcp=", "--wf-udp="] {
            if let Some(v) = part.strip_prefix(prefix) {
                let v = v.trim_matches('"');
                out.push(format!(
                    "{}: {}",
                    prefix.trim_start_matches("--wf-").trim_end_matches('='),
                    v
                ));
            }
        }
    }
    out
}

pub fn parse_bat(
    text: &str,
    engine: &Path,
    game_tcp: &str,
    game_udp: &str,
) -> Option<(String, Vec<String>, Vec<String>)> {
    parse_command(text, "winws.exe", engine, game_tcp, game_udp, false)
}

/// The YouTube "WS" mode lives in `utils/youtube_ws.enabled` (`mode=...`).
/// Upstream defaults to `ws-disorder` when the file is missing. The strings are
/// the ones `service.bat` would build at launch time.
fn youtube_ws_vars(engine: &Path) -> (String, String) {
    let file = engine.join("utils").join("youtube_ws.enabled");
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let mode = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("mode="))
        .map(|m| m.trim().to_ascii_lowercase())
        .unwrap_or_else(|| {
            // No file: upstream switches the mode on with `ws-disorder`.
            "ws-disorder".to_string()
        });
    let options =
        "--wf-tcp-empty=1 --ipcache-hostname=1 --lua-init=@\"..\\lua\\wssize-compensate.lua\" --lua-init=@\"..\\lua\\wssize-retry.lua\"";
    let actions = match mode.as_str() {
        "disabled" => return (String::new(), String::new()),
        "ws-fake" => {
            "--lua-desync=fake:blob=gz:tcp_seq=-10000:tcp_ack=-66000:ip_id=zero:repeats=5 --lua-desync=multidisorder:pos=1,midsld:ip_id=zero"
        }
        "ws-disorder2" => "--lua-desync=multidisorder:pos=1,sld+2,midsld+2,endhost-3:ip_id=zero",
        _ => "--lua-desync=multidisorder:pos=1,midsld-1:ip_id=zero",
    };
    let profile = format!(
        "--name=GooglevideoWS --filter-tcp=443 --hostlist-domains=googlevideo.com --payload=all --in-range=-s1 --lua-desync=wssize_first_retry --lua-desync=wssize_compensate --in-range=x --lua-desync=wssize:wsize=1:scale=1 --payload=tls_client_hello {actions} --new"
    );
    (options.to_string(), profile)
}

/// Substitutes the variables the Flowseal 2.x `.bat` files rely on, including
/// the YouTube WS profile that `service.bat` normally injects.
fn substitute2(
    text: &str,
    engine: &Path,
    game_tcp: &str,
    game_udp: &str,
) -> String {
    let (ws_options, ws_profile) = youtube_ws_vars(engine);
    let lua = format!("{}\\", engine.join("lua").display());
    substitute(text, engine, game_tcp, game_udp)
        .replace("%LUA%", &lua)
        .replace("%YoutubeWSOptions%", &ws_options)
        .replace("%YoutubeWSProfile%", &ws_profile)
        // `service.bat` resolves these from `bin`, but our service runs with
        // the System32 working directory, so make them absolute.
        .replace("@\"..\\lua\\", &format!("@\"{lua}"))
}

fn analyze2(args: &str) -> (Vec<String>, Vec<String>) {
    let mut desyncs: Vec<String> = Vec::new();
    for part in args.split_whitespace() {
        if let Some(v) = part.strip_prefix("--lua-desync=") {
            let name = v.trim_matches('"').split(':').next().unwrap_or_default();
            if !name.is_empty() && !desyncs.iter().any(|x| x == name) {
                desyncs.push(name.to_string());
            }
        }
    }
    let mut features: Vec<String> = Vec::new();
    let mut add = |name: &str, needle: &str| {
        if args.contains(needle) && !features.iter().any(|x| x == name) {
            features.push(name.to_string());
        }
    };
    add("quic", "blob=quic_");
    add("discord", "blob=ACTIVE_DISCORD");
    add("stun", "blob=stun");
    add("wssize", "wssize");
    add("seqovl", "seqovl=");
    add("ip-id-zero", "ip_id=zero");
    add("udplen", "lua-desync=udplen");
    add("ipcache", "--ipcache-hostname=1");
    add("tcp-empty", "--wf-tcp-empty=1");
    add("import", "--import=");
    add("out-range", "--out-range=");
    (desyncs, features)
}

/// Flowseal 2.x (`winws2.exe`) strategy file: same shell layout, but Lua
/// desync primitives, `--wf-tcp-out`, and the injected YouTube WS profile.
pub fn parse_bat2(
    text: &str,
    engine: &Path,
    game_tcp: &str,
    game_udp: &str,
) -> Option<(String, Vec<String>, Vec<String>)> {
    parse_command2(text, "winws2.exe", engine, game_tcp, game_udp)
}

fn parse_command(
    text: &str,
    exe: &str,
    engine: &Path,
    game_tcp: &str,
    game_udp: &str,
    second_gen: bool,
) -> Option<(String, Vec<String>, Vec<String>)> {
    let joined = logical_lines(text);
    let line = joined.iter().find(|l| l.contains(exe))?;
    let pos = line.find(exe)?;
    let mut rest = line[pos + exe.len()..].trim_start();
    if let Some(stripped) = rest.strip_prefix('"') {
        rest = stripped;
    }
    let rest = if second_gen {
        substitute2(rest, engine, game_tcp, game_udp)
    } else {
        substitute(rest, engine, game_tcp, game_udp)
    };

    let mut args: Vec<String> = Vec::new();
    let mut skip_section = false;
    for token in tokenize(&rest) {
        if skip_section {
            if token == "--new" {
                skip_section = false;
            }
            continue;
        }
        // An option left without a value (e.g. game filter turned off) invalidates
        // the whole filter section up to the next --new marker.
        if token.starts_with("--") && token.ends_with('=') {
            skip_section = true;
            continue;
        }
        if token.starts_with("--wf-tcp=")
            || token.starts_with("--wf-udp=")
            || token.starts_with("--wf-tcp-out=")
            || token.starts_with("--wf-udp-out=")
        {
            let (head, tail) = token.split_once('=').unwrap_or((token.as_str(), ""));
            args.push(format!("{}={}", head, tidy_list(tail)));
        } else {
            args.push(token);
        }
    }

    if args.is_empty() {
        return None;
    }
    let joined_args = args.join(" ");
    let (desyncs, features) = if second_gen {
        analyze2(&joined_args)
    } else {
        analyze(&joined_args)
    };
    Some((joined_args, desyncs, features))
}

fn parse_command2(
    text: &str,
    exe: &str,
    engine: &Path,
    game_tcp: &str,
    game_udp: &str,
) -> Option<(String, Vec<String>, Vec<String>)> {
    parse_command(text, exe, engine, game_tcp, game_udp, true)
}

fn variant_key(name: &str) -> (u32, u32, String) {
    // "general" -> first, "general (ALT2)" -> by number, "… (EXP)" -> last
    let lower = name.to_lowercase();
    if lower == "general" {
        return (0, 0, lower);
    }
    let digits: String = lower
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    let num = digits.parse::<u32>().unwrap_or(0);
    (1, num, lower)
}

fn scan_dir(
    dir: &Path,
    engine: &Path,
    game_tcp: &str,
    game_udp: &str,
    custom: bool,
    second_gen: bool,
) -> Vec<Strategy> {
    let mut out: Vec<Strategy> = Vec::new();
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return out,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("bat") {
            continue;
        }
        let stem = match path.file_stem().and_then(|s| s.to_str()) {
            Some(s) => s.to_string(),
            None => continue,
        };
        if stem.eq_ignore_ascii_case("service") {
            continue;
        }
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(_) => continue,
        };
        let parsed = if second_gen {
            parse_bat2(&text, engine, game_tcp, game_udp)
        } else {
            parse_bat(&text, engine, game_tcp, game_udp)
        };
        let Some((args, desyncs, features)) = parsed else {
            continue;
        };
        let (group, variant) = match stem.split_once(" (") {
            Some((g, v)) => (g.to_string(), v.trim_end_matches(')').to_string()),
            None => (stem.clone(), String::new()),
        };
        let (id, group) = if custom {
            (format!("custom:{stem}"), "custom".to_string())
        } else {
            (stem.clone(), group)
        };
        out.push(Strategy {
            id,
            name: stem.clone(),
            group,
            variant,
            ports: ports(&args),
            args,
            desyncs,
            features,
            file: path.to_string_lossy().to_string(),
        });
    }
    out.sort_by_key(|s| variant_key(&s.name));
    out
}

pub fn scan(engine: &Path, game_tcp: &str, game_udp: &str) -> Vec<Strategy> {
    scan_dir(engine, engine, game_tcp, game_udp, false, false)
}

/// Same for the Flowseal zapret2 tree (`winws2.exe` + Lua `.bat`).
pub fn scan2(engine: &Path, game_tcp: &str, game_udp: &str) -> Vec<Strategy> {
    scan_dir(engine, engine, game_tcp, game_udp, false, true)
}

/// Strategies the user dropped into their own folder (survive engine updates).
pub fn scan_custom(engine: &Path, game_tcp: &str, game_udp: &str) -> Vec<Strategy> {
    scan_dir(
        &crate::paths::strategies_dir(),
        engine,
        game_tcp,
        game_udp,
        true,
        false,
    )
}

/// Drops `--ipset…` arguments when the IPSet filter is disabled.
pub fn with_ipset(args: &str, enabled: bool) -> String {
    if enabled {
        return args.to_string();
    }
    tokenize(args)
        .into_iter()
        .filter(|t| !t.starts_with("--ipset"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLOWSEAL2: &str = r#"
@echo off
set "BIN=%~dp0bin\"
set "LISTS=%~dp0lists\"
set "LUA=%~dp0lua\"
start "zapret: %~n0" /min "%BIN%winws2.exe" --wf-tcp-out=80,443,%GameFilterTCP% --wf-udp-out=443,%GameFilterUDP% ^
--lua-init=@"%LUA%blobs.lua" ^
--template=i ^
%YoutubeWSOptions% ^
--ipset-exclude="%LISTS%ipset-exclude.txt" --new ^
%YoutubeWSProfile% ^
--name="Youtube" --filter-tcp=443 --hostlist="%LISTS%list-google.txt" ^
--payload=tls_client_hello --lua-desync=multisplit:pos=1:seqovl=681:seqovl_pattern=tls_google:ip_id=zero --new
"#;

    #[test]
    fn flowseal2_bat_is_parsed_with_ws_profile() {
        let engine = Path::new(r"C:\ZapretNova\engine2");
        let (args, desyncs, features) =
            parse_bat2(FLOWSEAL2, engine, "1024", "").expect("parsed");
        assert!(args.starts_with("--wf-tcp-out=80,443,1024"));
        assert!(args.contains(r#"--lua-init=@"C:\ZapretNova\engine2\lua\blobs.lua""#));
        assert!(args.contains("--name=GooglevideoWS"));
        assert!(args.contains("--lua-desync=wssize_first_retry"));
        assert!(args.contains(r#"--lua-init=@"C:\ZapretNova\engine2\lua\wssize-compensate.lua""#));
        assert!(!args.contains(r#"@"..\lua"#));
        assert!(desyncs.iter().any(|d| d == "multisplit"));
        assert!(features.iter().any(|f| f == "wssize"));
    }

    #[test]
    fn youtube_ws_can_be_disabled() {
        let engine = Path::new(r"C:\ZapretNova\engine2");
        let text = FLOWSEAL2.replace("%YoutubeWSProfile%", "").replace("%GameFilterTCP%", "");
        let (args, _, _) = parse_bat2(&text, engine, "", "").expect("parsed");
        assert!(!args.contains("GooglevideoWS"));
        assert!(!args.contains("wf-tcp-out=80,443,,"));
    }

    #[test]
    fn classic_parser_still_uses_winws() {
        let engine = Path::new(r"C:\ZapretNova\engine");
        let text = r#"start "zapret" /min "%BIN%winws.exe" --wf-tcp=80,443 --wf-udp=443 ^
--dpi-desync=fake,split --dpi-desync-fake-tls="%BIN%tls.bin""#;
        let (args, desyncs, _) = parse_bat(text, engine, "", "").expect("parsed");
        assert!(args.contains("--dpi-desync=fake,split"));
        assert!(desyncs.contains(&"fake".to_string()));
    }
}