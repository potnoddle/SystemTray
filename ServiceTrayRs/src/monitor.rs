use crate::config::ServiceItem;
use std::mem::size_of;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceState {
    Stopped,
    Starting,
    Running,
    Stopping,
}

impl ServiceState {
    pub fn as_str(self) -> &'static str {
        match self {
            ServiceState::Stopped => "Stopped",
            ServiceState::Starting => "Starting",
            ServiceState::Running => "Running",
            ServiceState::Stopping => "Stopping",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayStatus {
    Stopped,
    Starting,
    Stopping,
    Running,
}

impl TrayStatus {
    pub fn as_traffic_light(self) -> &'static str {
        match self {
            TrayStatus::Running => "green",
            TrayStatus::Starting | TrayStatus::Stopping => "yellow",
            TrayStatus::Stopped => "red",
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RuntimeServiceState {
    pub state: ServiceState,
    pub transition_start_ms: u64,
    pub pending_auto_open: bool,
    pub pending_start: bool,
    pub pending_restart: bool,
}

impl Default for ServiceState {
    fn default() -> Self {
        ServiceState::Stopped
    }
}

pub fn check_service_running(svc: &ServiceItem) -> bool {
    if svc.check_port > 0 {
        let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), svc.check_port);
        return TcpStream::connect_timeout(&addr, Duration::from_millis(80)).is_ok();
    }

    if !svc.check_process.is_empty() {
        let target = svc.check_process.to_ascii_lowercase();
        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return false;
            };
            let mut pe = PROCESSENTRY32W {
                dwSize: size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut found = false;
            if Process32FirstW(snap, &mut pe).is_ok() {
                loop {
                    let len = pe
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(pe.szExeFile.len());
                    let exe_name = String::from_utf16_lossy(&pe.szExeFile[..len]).to_ascii_lowercase();
                    if exe_name == target {
                        found = true;
                        break;
                    }
                    if Process32NextW(snap, &mut pe).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
            return found;
        }
    }

    false
}
