use serde::{Deserialize, Serialize};
use std::sync::Mutex;

use crate::paths;

pub const SERVICE_NAME: &str = "zapretnova";

/// A strategy bound to a network (Wi-Fi SSID or IP subnet).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct NetworkProfile {
    pub id: String,
    pub name: String,
    /// Exact Wi-Fi name to match, case-insensitive. Empty = ignore.
    pub ssid: String,
    /// IPv4 subnet prefix like `192.168.1.` to match. Empty = ignore.
    pub subnet: String,
    pub strategy: String,
    pub enabled: bool,
}

impl NetworkProfile {
    pub fn matches(&self, ssid: Option<&str>, subnet: Option<&str>) -> bool {
        let ssid_ok = !self.ssid.trim().is_empty()
            && ssid
                .map(|s| s.eq_ignore_ascii_case(self.ssid.trim()))
                .unwrap_or(false);
        let subnet_ok = !self.subnet.trim().is_empty()
            && subnet
                .map(|s| s.starts_with(self.subnet.trim()))
                .unwrap_or(false);
        ssid_ok || subnet_ok
    }
}

/// Lifetime counters, persisted in config.json.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Stats {
    pub total_seconds: u64,
    pub starts: u64,
    pub restarts: u64,
    pub outages: u64,
    pub last_outage: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    pub locale: String,
    /// "dark", "light" or "system".
    pub theme: String,
    /// Active DPI engine: "zapret" (classic winws) or "zapret2" (winws2).
    pub engine: String,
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

    /// Global hotkey that toggles the bypass.
    pub hotkey_enabled: bool,
    pub hotkey: String,
    /// Windows toast notifications for start/stop/errors.
    pub notifications: bool,
    /// Watchdog: restart the bypass when the connection dies.
    pub watchdog_enabled: bool,
    /// Probe interval in seconds.
    pub watchdog_interval: u32,
    /// When a restart does not help, try the next strategy from the auto-tune ranking.
    pub watchdog_switch: bool,
    /// Strategy per network.
    pub network_profiles: Vec<NetworkProfile>,
    /// Daily window when the bypass should be on, e.g. 18:00 – 02:00.
    pub schedule_enabled: bool,
    pub schedule_on: String,
    pub schedule_off: String,
    /// False only on a fresh install: the first-run wizard shows up then.
    pub onboarded: bool,
    pub stats: Stats,
    /// Version the updater was about to install; checked on the next start to
    /// tell the user whether the update really happened.
    pub pending_update: Option<String>,
    /// Periodic background check for new app/engine releases.
    pub update_check_enabled: bool,
    /// Hours between automatic checks (6, 12 or 24).
    pub update_check_interval: u32,
    /// Unix time of the last automatic check.
    pub last_update_check: Option<u64>,
    /// Versions already announced, so one release is not reported over and over.
    pub notified_updates: String,
    /// Strategy to bring back up on the next launch after an update stopped it.
    pub resume_bypass: Option<String>,
    /// Ask Windows to use DNS-over-HTTPS (best effort, needs administrator).
    pub doh_enabled: bool,
    /// Disable IPv6 at the system level so winws only sees IPv4 traffic.
    pub ipv6_disabled: bool,
    /// Probe only the user's own sites during auto-tune.
    pub tune_custom_only: bool,

    /// AI helper: the user's own OpenAI-compatible endpoint and key.
    pub ai_enabled: bool,
    pub ai_provider: String,
    pub ai_base_url: String,
    pub ai_model: String,
    pub ai_key: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            locale: "ru".into(),
            theme: "dark".into(),
            engine: "zapret".into(),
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
            hotkey_enabled: false,
            hotkey: "Ctrl+Alt+Z".into(),
            notifications: true,
            watchdog_enabled: false,
            watchdog_interval: 30,
            watchdog_switch: true,
            network_profiles: Vec::new(),
            schedule_enabled: false,
            schedule_on: "18:00".into(),
            schedule_off: "02:00".into(),
            onboarded: false,
            stats: Stats::default(),
            pending_update: None,
            update_check_enabled: true,
            update_check_interval: 12,
            last_update_check: None,
            notified_updates: String::new(),
            resume_bypass: None,
            doh_enabled: false,
            ipv6_disabled: false,
            tune_custom_only: false,
            ai_enabled: false,
            ai_provider: "openrouter".into(),
            ai_base_url: String::new(),
            ai_model: "deepseek/deepseek-chat".into(),
            ai_key: String::new(),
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
        if self.hotkey.trim().is_empty() {
            self.hotkey = "Ctrl+Alt+Z".into();
        }
        self.watchdog_interval = self.watchdog_interval.clamp(10, 900);
        self.update_check_interval = self.update_check_interval.clamp(1, 168);
        if !matches!(self.locale.as_str(), "ru" | "en") {
            self.locale = "ru".into();
        }
        if !matches!(self.theme.as_str(), "dark" | "light" | "system") {
            self.theme = "dark".into();
        }
        if !matches!(self.engine.as_str(), "zapret" | "zapret2") {
            self.engine = "zapret".into();
        }
        self.custom_sites.retain(|s| !s.trim().is_empty());
        self.network_profiles.retain(|p| !p.id.is_empty());
        for p in self.network_profiles.iter_mut() {
            p.ssid = p.ssid.trim().to_string();
            p.subnet = p.subnet.trim().to_string();
        }
        if let Some(v) = self.pending_update.as_ref() {
            let v = v.trim().trim_start_matches(['v', 'V']).to_string();
            self.pending_update = if v.is_empty() { None } else { Some(v) };
        }
        if let Some(v) = self.resume_bypass.as_ref() {
            let v = v.trim().to_string();
            self.resume_bypass = if v.is_empty() { None } else { Some(v) };
        }
        if crate::schedule::parse_hhmm(&self.schedule_on).is_none() {
            self.schedule_on = "18:00".into();
        }
        if crate::schedule::parse_hhmm(&self.schedule_off).is_none() {
            self.schedule_off = "02:00".into();
        }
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
    let raw = std::fs::read_to_string(paths::config_path()).ok();
    let mut cfg: Config = raw
        .as_deref()
        .and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or_default();
    // Configs written before the first-run wizard existed belong to people who
    // already know the app: never show them the wizard after an update.
    let mut migrated = false;
    if let Some(text) = raw.as_deref() {
        let known = serde_json::from_str::<serde_json::Value>(text)
            .ok()
            .map(|v| v.get("onboarded").is_some())
            .unwrap_or(false);
        if !known {
            cfg.onboarded = true;
            migrated = true;
        }
    }
    let before = cfg.tg_secret.clone();
    cfg.normalize();
    if cfg.tg_secret != before || migrated {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_shape() {
        let s = random_secret();
        assert!(valid_secret(&s), "generated secret must be 32 hex chars: {s}");
        assert!(!valid_secret(""));
        assert!(!valid_secret(&s[..31]));
        assert!(!valid_secret("zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz"));
    }

    #[test]
    fn normalize_clamps_values() {
        let mut cfg = Config {
            tg_secret: "bad".into(),
            tg_port: 1,
            watchdog_interval: 0,
            theme: "neon".into(),
            hotkey: "  ".into(),
            locale: "uk".into(),
            ..Config::default()
        };
        cfg.normalize();
        assert!(valid_secret(&cfg.tg_secret));
        assert_eq!(cfg.tg_port, 1443);
        assert_eq!(cfg.watchdog_interval, 10);
        assert_eq!(cfg.theme, "dark");
        assert_eq!(cfg.hotkey, "Ctrl+Alt+Z");
        // Languages that are no longer shipped fall back to Russian.
        assert_eq!(cfg.locale, "ru");
        cfg.locale = "en".into();
        cfg.normalize();
        assert_eq!(cfg.locale, "en");
        cfg.engine = "unknown".into();
        cfg.normalize();
        assert_eq!(cfg.engine, "zapret");
        cfg.engine = "zapret2".into();
        cfg.normalize();
        assert_eq!(cfg.engine, "zapret2");
    }

    #[test]
    fn profile_matching() {
        let p = NetworkProfile {
            id: "1".into(),
            name: "Home".into(),
            ssid: "MyWifi".into(),
            subnet: "192.168.1.".into(),
            strategy: "s".into(),
            enabled: true,
        };
        assert!(p.matches(Some("mywifi"), None));
        assert!(p.matches(None, Some("192.168.1.")));
        assert!(p.matches(None, Some("192.168.1.42")));
        assert!(!p.matches(Some("other"), Some("10.0.0.")));
        assert!(!p.matches(None, None));
    }

    #[test]
    fn builds_battle_ports() {
        let mut cfg = Config::default();
        assert_eq!(cfg.game_tcp_effective(), "12");
        cfg.game_filter = true;
        assert_eq!(cfg.game_tcp_effective(), "1024-65535");
    }
}