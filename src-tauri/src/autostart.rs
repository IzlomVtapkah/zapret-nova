//! Autostart of the companion app (not the bypass) via the per-user Run key.
//!
//! The bypass itself is started by the `zapretnova` service; this only makes the
//! tray window appear after login so the user can see state and logs.

use std::process::{Command, Stdio};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "Zapret Nova";

fn reg(args: &[&str]) -> bool {
    let mut cmd = Command::new("reg.exe");
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.status().map(|s| s.success()).unwrap_or(false)
}

/// Path of the running executable, if it can be determined.
pub fn exe_path() -> Option<String> {
    std::env::current_exe()
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
}

/// Whether the Run value is present.
pub fn is_enabled() -> bool {
    reg(&["query", RUN_KEY, "/v", VALUE])
}

/// Create or remove the Run value so that its state matches `on`.
///
/// Debug builds are left alone: the dev watcher restarts the binary from
/// `target\debug`, and pointing the login entry there would be a trap.
pub fn sync(on: bool) -> Result<(), String> {
    if cfg!(debug_assertions) {
        return Ok(());
    }
    if on {
        let exe = exe_path().ok_or("Не удалось определить путь к приложению")?;
        let value = format!("\"{exe}\" --minimized");
        if reg(&["add", RUN_KEY, "/v", VALUE, "/t", "REG_SZ", "/d", &value, "/f"]) {
            Ok(())
        } else {
            Err("Не удалось включить автозапуск (reg add)".into())
        }
    } else if reg(&["delete", RUN_KEY, "/v", VALUE, "/f"]) || !is_enabled() {
        Ok(())
    } else {
        Err("Не удалось отключить автозапуск (reg delete)".into())
    }
}