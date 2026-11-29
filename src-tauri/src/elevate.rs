use serde::{Deserialize, Serialize};
use std::path::Path;

#[link(name = "shell32")]
unsafe extern "system" {
    fn ShellExecuteW(
        hwnd: isize,
        op: *const u16,
        file: *const u16,
        params: *const u16,
        dir: *const u16,
        show: i32,
    ) -> isize;
    fn IsUserAnAdmin() -> i32;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn is_admin() -> bool {
    unsafe { IsUserAnAdmin() != 0 }
}

/// Spawns the given executable elevated. Returns Err when the user declines UAC.
pub fn run_elevated(exe: &Path, params: &str, dir: &Path) -> Result<(), String> {
    shell_execute(exe, params, dir, 0) // SW_HIDE
}

/// Same, but shows the new window — used to relaunch the app itself elevated.
pub fn run_elevated_window(exe: &Path, params: &str, dir: &Path) -> Result<(), String> {
    shell_execute(exe, params, dir, 1) // SW_SHOWNORMAL
}

fn shell_execute(exe: &Path, params: &str, dir: &Path, show: i32) -> Result<(), String> {
    let op = wide("runas");
    let file = wide(&exe.to_string_lossy());
    let p = wide(params);
    let d = wide(&dir.to_string_lossy());
    let r = unsafe {
        ShellExecuteW(
            0,
            op.as_ptr(),
            file.as_ptr(),
            p.as_ptr(),
            d.as_ptr(),
            show,
        )
    };
    if r as isize > 32 {
        Ok(())
    } else {
        Err(format!(
            "Не удалось запросить права администратора (код {}). Скорее всего, запрос UAC отклонён.",
            r as isize
        ))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostLock {
    pub port: u16,
    pub token: String,
    pub pid: u32,
}
