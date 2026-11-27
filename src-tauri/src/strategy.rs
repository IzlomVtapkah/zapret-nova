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
    let joined = logical_lines(text);
    let line = joined.iter().find(|l| l.contains("winws.exe"))?;
    let pos = line.find("winws.exe")?;
    let mut rest = line[pos + "winws.exe".len()..].trim_start();
    if let Some(stripped) = rest.strip_prefix('"') {
        rest = stripped;
    }
    let rest = substitute(rest, engine, game_tcp, game_udp);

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
        if token.starts_with("--wf-tcp=") || token.starts_with("--wf-udp=") {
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
    let (desyncs, features) = analyze(&joined_args);
    Some((joined_args, desyncs, features))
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
        let Some((args, desyncs, features)) = parse_bat(&text, engine, game_tcp, game_udp) else {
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
    scan_dir(engine, engine, game_tcp, game_udp, false)
}

/// Strategies the user dropped into their own folder (survive engine updates).
pub fn scan_custom(engine: &Path, game_tcp: &str, game_udp: &str) -> Vec<Strategy> {
    scan_dir(
        &crate::paths::strategies_dir(),
        engine,
        game_tcp,
        game_udp,
        true,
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