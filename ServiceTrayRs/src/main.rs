#![windows_subsystem = "windows"]

mod cli;
mod config;
mod icons;
mod ipc_protocol;
mod logger;
mod mcp;
mod monitor;
mod pipe_client;
mod pipe_server;
mod tray;

use logger::LogLevel;
use windows::core::HSTRING;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HINSTANCE};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;

fn main() {
    let log_path = config::exe_dir().join("service_manager.log");
    logger::init(log_path, LogLevel::Info);

    let args: Vec<String> = std::env::args().collect();
    if cli::handle_command_line(&args) {
        return;
    }

    unsafe {
        let mutex_name = HSTRING::from("ServiceManager_SingleInstance");
        let mutex = CreateMutexW(None, true, &mutex_name).ok();
        if GetLastError() == ERROR_ALREADY_EXISTS {
            logger::info("Another ServiceManager instance is already running. Exiting.");
            if let Some(m) = mutex {
                let _ = CloseHandle(m);
            }
            return;
        }

        logger::info("Launching ServiceTrayRs system-tray interface.");
        let h_inst: HINSTANCE = GetModuleHandleW(None)
            .map(|h| HINSTANCE(h.0))
            .unwrap_or_default();

        let code = tray::run(h_inst);

        if let Some(m) = mutex {
            let _ = CloseHandle(m);
        }
        logger::info("ServiceTrayRs system-tray interface terminated.");
        if code != 0 {
            std::process::exit(code);
        }
    }
}
