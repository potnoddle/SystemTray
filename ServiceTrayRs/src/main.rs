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
use std::thread;
use std::time::Duration;
use windows::core::HSTRING;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HINSTANCE, HWND, LPARAM, WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcessId, OpenProcess, TerminateProcess, WaitForSingleObject,
    PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetWindowThreadProcessId, SendMessageTimeoutW, HWND_MESSAGE,
    SMTO_ABORTIFHUNG, SMTO_BLOCK,
};

unsafe fn find_existing_tray_window() -> Option<HWND> {
    let class_name = HSTRING::from(tray::WINDOW_CLASS_NAME);
    let win_title = HSTRING::from(tray::WINDOW_TITLE);

    if let Ok(hwnd) = FindWindowW(&class_name, &win_title) {
        if !hwnd.is_invalid() {
            return Some(hwnd);
        }
    }

    // Fallback for older builds that used a message-only window.
    if let Ok(hwnd) = FindWindowExW(HWND_MESSAGE, None, &class_name, &win_title) {
        if !hwnd.is_invalid() {
            return Some(hwnd);
        }
    }

    None
}

unsafe fn verify_or_restart_existing(mutex_name: &HSTRING, existing_mutex: Option<HANDLE>) -> Option<HANDLE> {
    let mut existing_hwnd = None;
    for _ in 0..3 {
        existing_hwnd = find_existing_tray_window();
        if existing_hwnd.is_some() {
            break;
        }
        thread::sleep(Duration::from_millis(250));
    }

    let Some(hwnd) = existing_hwnd else {
        logger::warn("Another ServiceManager mutex exists but no tray window was found. Exiting.");
        if let Some(m) = existing_mutex {
            let _ = CloseHandle(m);
        }
        return None;
    };

    let mut ack: usize = 0;
    let res = SendMessageTimeoutW(
        hwnd,
        tray::WM_USER_PING_AND_RESTORE_TRAY,
        WPARAM(0),
        LPARAM(0),
        SMTO_ABORTIFHUNG | SMTO_BLOCK,
        2000,
        Some(&mut ack),
    );

    if res.0 != 0 && ack == tray::TRAY_PING_ACK {
        logger::info(
            "Another ServiceManager instance is already running, responsive, and its tray icon was verified. Exiting.",
        );
        if let Some(m) = existing_mutex {
            let _ = CloseHandle(m);
        }
        return None;
    }

    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid != 0 && pid != GetCurrentProcessId() {
        logger::warn(&format!(
            "Existing ServiceManager instance (PID {pid}) is frozen or unresponsive. Terminating and restarting..."
        ));
        if let Some(m) = existing_mutex {
            let _ = CloseHandle(m);
        }
        if let Ok(h_proc) = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid) {
            let _ = TerminateProcess(h_proc, 1);
            WaitForSingleObject(h_proc, 3000);
            let _ = CloseHandle(h_proc);
        } else {
            logger::error(&format!("Failed to open hung ServiceManager process (PID {pid}) for termination."));
            return None;
        }

        for _ in 0..10 {
            if let Ok(new_mutex) = CreateMutexW(None, true, mutex_name) {
                if GetLastError() != ERROR_ALREADY_EXISTS {
                    return Some(new_mutex);
                }
                let _ = CloseHandle(new_mutex);
            }
            thread::sleep(Duration::from_millis(100));
        }

        logger::error("Failed to acquire single-instance mutex after terminating hung instance.");
        return None;
    }

    logger::error("Existing ServiceManager instance is unresponsive, but its PID could not be terminated.");
    if let Some(m) = existing_mutex {
        let _ = CloseHandle(m);
    }
    None
}

fn main() {
    let log_path = config::exe_dir().join("service_manager.log");
    logger::init(log_path, LogLevel::Info);

    let args: Vec<String> = std::env::args().collect();
    if cli::handle_command_line(&args) {
        return;
    }

    unsafe {
        let mutex_name = HSTRING::from("ServiceManager_SingleInstance");
        let mut mutex = CreateMutexW(None, true, &mutex_name).ok();
        if GetLastError() == ERROR_ALREADY_EXISTS {
            mutex = verify_or_restart_existing(&mutex_name, mutex);
            if mutex.is_none() {
                return;
            }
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
