use std::path::PathBuf;

/// True when the build should keep everything next to the executable instead
/// of in `%LOCALAPPDATA%\ZapretNova`. Triggered by the `--portable` flag, the
/// `ZAPRET_NOVA_PORTABLE` environment variable, or a marker file placed next to
/// the exe (`portable.txt` / `zapret-nova.portable`).
pub fn portable() -> bool {
    if std::env::var_os("ZAPRET_NOVA_PORTABLE").is_some() {
        return true;
    }
    if std::env::args().any(|a| a == "--portable") {
        return true;
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.to_path_buf()))
    {
        for marker in ["portable.txt", "zapret-nova.portable", "portable"] {
            if dir.join(marker).is_file() {
                return true;
            }
        }
    }
    false
}

pub fn data_root() -> PathBuf {
    if let Some(dir) = std::env::var_os("ZAPRET_NOVA_HOME") {
        let p = PathBuf::from(dir);
        let _ = std::fs::create_dir_all(&p);
        return p;
    }
    if portable() {
        // Everything (config, engine, logs) lives beside the executable.
        let p = std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));
        return p;
    }
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let p = base.join("ZapretNova");
    let _ = std::fs::create_dir_all(&p);
    p
}

pub fn engine_dir() -> PathBuf {
    data_root().join("engine")
}

/// The engine tree that was in place before the last update. Kept for rollback.
pub fn engine_prev_dir() -> PathBuf {
    data_root().join("engine.prev")
}

pub fn engine_bin() -> PathBuf {
    engine_dir().join("bin")
}

pub fn engine_lists() -> PathBuf {
    engine_dir().join("lists")
}

/// Second-generation engine (`winws2.exe` + Lua scripts). Kept apart from the
/// classic tree so both can be installed at the same time.
pub fn engine2_dir() -> PathBuf {
    data_root().join("engine2")
}

pub fn engine2_bin() -> PathBuf {
    engine2_dir().join("bin")
}

pub fn engine2_lua() -> PathBuf {
    engine2_dir().join("lua")
}

/// Fake payload blobs shipped in zapret2's `files/fake` (e.g. real captured
/// Google QUIC Initials used to defeat SNI-based DPI).
pub fn engine2_fake() -> PathBuf {
    engine2_dir().join("files").join("fake")
}

pub fn engine2_version_file() -> PathBuf {
    engine2_dir().join(".version")
}

pub fn installed_engine2_version() -> Option<String> {
    std::fs::read_to_string(engine2_version_file())
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn config_path() -> PathBuf {
    data_root().join("config.json")
}

pub fn host_lock_path() -> PathBuf {
    data_root().join("host.json")
}

pub fn logs_dir() -> PathBuf {
    let p = data_root().join("logs");
    let _ = std::fs::create_dir_all(&p);
    p
}

pub fn winws_log() -> PathBuf {
    logs_dir().join("winws.log")
}

pub fn tmp_dir() -> PathBuf {
    let p = data_root().join("tmp");
    let _ = std::fs::create_dir_all(&p);
    p
}

/// User-supplied `.bat` strategies; survives engine reinstalls.
pub fn strategies_dir() -> PathBuf {
    let p = data_root().join("strategies");
    let _ = std::fs::create_dir_all(&p);
    p
}

/// Exported strategy copies.
pub fn exports_dir() -> PathBuf {
    let p = data_root().join("exports");
    let _ = std::fs::create_dir_all(&p);
    p
}

pub fn hosts_backup() -> PathBuf {
    data_root().join("hosts.bak")
}

pub fn tgproxy_dir() -> PathBuf {
    let p = data_root().join("tgproxy");
    let _ = std::fs::create_dir_all(&p);
    p
}

pub fn version_file() -> PathBuf {
    engine_dir().join(".version")
}

pub fn installed_version() -> Option<String> {
    std::fs::read_to_string(version_file())
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}
