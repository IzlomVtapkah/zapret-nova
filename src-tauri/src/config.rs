use serde::{Deserialize, Serialize};
use std::sync::Mutex;

use crate::paths;

pub const SERVICE_NAME: &str = "zapretnova";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    pub locale: String,
    pub theme: String,
    pub selected_strategy: Option<String>,
    /// Preferred way to run the bypass: "host" (on demand) or "service" (boot).
    pub mode: String,
    pub game_filter: bool,
    pub game_tcp: String,
    pub game_udp: String,
    pub close_to_tray: bool,
    pub start_minimized: bool,
    /// Start the app itself (tray) when the user logs in.
    pub run_at_login: bool,
    /// Extra hosts the connectivity check probes on top of the built-in list.
    pub custom_sites: Vec<String>,
    /// Strip `--ipset…` from strategy args (some providers need it off).
    pub ipset_enabled: bool,
    /// Start the Telegram proxy together with the app.
    pub tg_enabled: bool,
    pub tg_port: u16,
    /// 32 hex characters, shared with Telegram in the proxy link.
    pub tg_secret: String,
    pub theming_accent: String,
    pub last_tune: Option<crate::autotune::TuneReport>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            locale: "ru".into(),
            theme: "dark".into(),
            selected_strategy: None,
            mode: "host".into(),
            game_filter: false,
            game_tcp: "1024-65535".into(),
            game_udp: "1024-65535".into(),
            close_to_tray: true,
            start_minimized: false,
            run_at_login: true,
            custom_sites: Vec::new(),
            ipset_enabled: true,
            tg_enabled: false,
            tg_port: 1443,
            tg_secret: String::new(),
            theming_accent: "aurora".into(),
            last_tune: None,
        }
    }
}

impl Config {
    /// Keeps derived fields sane after loading, patching or upgrading.
    pub fn normalize(&mut self) {
        if !valid_secret(&self.tg_secret) {
            self.tg_secret = random_secret();
        }
        if self.tg_port < 1024 {
            self.tg_port = 1443;
        }
        self.custom_sites.retain(|s| !s.trim().is_empty());
    }

    pub fn game_tcp_effective(&self) -> String {
        if self.game_filter {
            self.game_tcp.clone()
        } else {
            "12".into()
        }
    }

    pub fn game_udp_effective(&self) -> String {
        if self.game_filter {
            self.game_udp.clone()
        } else {
            "12".into()
        }
    }
}

pub fn valid_secret(secret: &str) -> bool {
    secret.len() == 32 && secret.chars().all(|c| c.is_ascii_hexdigit())
}

/// Random 32-hex-char secret for the Telegram proxy link.
pub fn random_secret() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    use std::time::{SystemTime, UNIX_EPOCH};
    let mut out = String::with_capacity(32);
    for i in 0..2u64 {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0)
            ^ i.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut h = RandomState::new().build_hasher();
        h.write_u64(nanos);
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}

pub struct ConfigState(pub Mutex<Config>);

pub fn load() -> Config {
    let mut cfg = match std::fs::read_to_string(paths::config_path()) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
        Err(_) => Config::default(),
    };
    let before = cfg.tg_secret.clone();
    cfg.normalize();
    if cfg.tg_secret != before {
        save(&cfg);
    }
    cfg
}

pub fn save(cfg: &Config) {
    let path = paths::config_path();
    let tmp = path.with_extension("json.tmp");
    if let Ok(text) = serde_json::to_string_pretty(cfg) {
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}
