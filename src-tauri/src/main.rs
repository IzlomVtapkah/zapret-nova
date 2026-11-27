#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Headless privileged host: every action that needs administrator rights
    // (spawning winws.exe, managing the service) goes through this process, so
    // the user only sees a single UAC prompt per app session.
    let args: Vec<String> = std::env::args().collect();
    if args.len() > 1 && args[1] == "--selftest" {
        zapret_nova_lib::selftest();
        return;
    }
    if args.len() >= 4 && args[1] == "--host" {
        let port: u16 = args[2].parse().unwrap_or(0);
        zapret_nova_lib::host::run_host(port, args[3].clone());
        return;
    }

    zapret_nova_lib::run();
}