use crate::config::ServiceItem;
use std::collections::HashSet;
use std::ffi::c_void;
use std::mem::size_of;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, ERROR_INSUFFICIENT_BUFFER, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCP6ROW, MIB_TCP6TABLE, MIB_TCPROW_LH, MIB_TCPTABLE,
    TCP_TABLE_BASIC_LISTENER,
};
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};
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

fn collect_tcp_ports_v4(ports: &mut HashSet<u16>) -> bool {
    let mut size: u32 = 0;
    let first = unsafe {
        GetExtendedTcpTable(None, &mut size, false, AF_INET.0 as u32, TCP_TABLE_BASIC_LISTENER, 0)
    };
    if first != ERROR_INSUFFICIENT_BUFFER.0 && first != NO_ERROR.0 {
        return false;
    }

    for _ in 0..3 {
        if size == 0 {
            size = 4096;
        }
        let words = ((size as usize) + size_of::<u32>() - 1) / size_of::<u32>();
        let mut buf: Vec<u32> = vec![0; words];
        let mut buf_size = (buf.len() * size_of::<u32>()) as u32;
        let ret = unsafe {
            GetExtendedTcpTable(
                Some(buf.as_mut_ptr() as *mut c_void),
                &mut buf_size,
                false,
                AF_INET.0 as u32,
                TCP_TABLE_BASIC_LISTENER,
                0,
            )
        };
        if ret == NO_ERROR.0 {
            let byte_len = buf.len() * size_of::<u32>();
            if byte_len < size_of::<u32>() {
                return true;
            }
            let table = buf.as_ptr() as *const MIB_TCPTABLE;
            unsafe {
                let count = (*table).dwNumEntries as usize;
                let base_ptr = (*table).table.as_ptr();
                let header_bytes = (base_ptr as usize).saturating_sub(table as usize);
                let max_count = byte_len.saturating_sub(header_bytes) / size_of::<MIB_TCPROW_LH>();
                let safe_count = count.min(max_count);
                let rows = std::slice::from_raw_parts(base_ptr, safe_count);
                for row in rows {
                    let port = u16::from_be((row.dwLocalPort & 0xFFFF) as u16);
                    if port > 0 {
                        ports.insert(port);
                    }
                }
            }
            return true;
        }
        if ret == ERROR_INSUFFICIENT_BUFFER.0 {
            size = buf_size.saturating_add(1024);
            continue;
        }
        return false;
    }

    false
}

fn collect_tcp_ports_v6(ports: &mut HashSet<u16>) -> bool {
    let mut size: u32 = 0;
    let first = unsafe {
        GetExtendedTcpTable(None, &mut size, false, AF_INET6.0 as u32, TCP_TABLE_BASIC_LISTENER, 0)
    };
    if first != ERROR_INSUFFICIENT_BUFFER.0 && first != NO_ERROR.0 {
        return false;
    }

    for _ in 0..3 {
        if size == 0 {
            size = 4096;
        }
        let words = ((size as usize) + size_of::<u32>() - 1) / size_of::<u32>();
        let mut buf: Vec<u32> = vec![0; words];
        let mut buf_size = (buf.len() * size_of::<u32>()) as u32;
        let ret = unsafe {
            GetExtendedTcpTable(
                Some(buf.as_mut_ptr() as *mut c_void),
                &mut buf_size,
                false,
                AF_INET6.0 as u32,
                TCP_TABLE_BASIC_LISTENER,
                0,
            )
        };
        if ret == NO_ERROR.0 {
            let byte_len = buf.len() * size_of::<u32>();
            if byte_len < size_of::<u32>() {
                return true;
            }
            let table = buf.as_ptr() as *const MIB_TCP6TABLE;
            unsafe {
                let count = (*table).dwNumEntries as usize;
                let base_ptr = (*table).table.as_ptr();
                let header_bytes = (base_ptr as usize).saturating_sub(table as usize);
                let max_count = byte_len.saturating_sub(header_bytes) / size_of::<MIB_TCP6ROW>();
                let safe_count = count.min(max_count);
                let rows = std::slice::from_raw_parts(base_ptr, safe_count);
                for row in rows {
                    let port = u16::from_be((row.dwLocalPort & 0xFFFF) as u16);
                    if port > 0 {
                        ports.insert(port);
                    }
                }
            }
            return true;
        }
        if ret == ERROR_INSUFFICIENT_BUFFER.0 {
            size = buf_size.saturating_add(1024);
            continue;
        }
        return false;
    }

    false
}

fn get_listening_tcp_ports() -> Option<HashSet<u16>> {
    let mut ports = HashSet::new();
    let ok_v4 = collect_tcp_ports_v4(&mut ports);
    let ok_v6 = collect_tcp_ports_v6(&mut ports);
    if ok_v4 || ok_v6 {
        Some(ports)
    } else {
        None
    }
}

fn get_running_processes() -> HashSet<String> {
    let mut procs = HashSet::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return procs;
        };
        let mut pe = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut pe).is_ok() {
            loop {
                let len = pe
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(pe.szExeFile.len());
                let exe_name = String::from_utf16_lossy(&pe.szExeFile[..len]).to_ascii_lowercase();
                if !exe_name.is_empty() {
                    procs.insert(exe_name);
                }
                if Process32NextW(snap, &mut pe).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    procs
}

fn check_port_fallback(port: u16) -> bool {
    let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);
    TcpStream::connect_timeout(&addr, Duration::from_millis(80)).is_ok()
}

pub fn check_all_services(services: &[ServiceItem]) -> Vec<bool> {
    let need_ports = services.iter().any(|s| s.check_port > 0);
    let need_procs = services
        .iter()
        .any(|s| s.check_port == 0 && !s.check_process.is_empty());

    let listening_ports = if need_ports {
        get_listening_tcp_ports()
    } else {
        None
    };

    let running_procs = if need_procs {
        get_running_processes()
    } else {
        HashSet::new()
    };

    services
        .iter()
        .map(|svc| {
            if svc.check_port > 0 {
                match &listening_ports {
                    Some(ports) => ports.contains(&svc.check_port),
                    None => check_port_fallback(svc.check_port),
                }
            } else if !svc.check_process.is_empty() {
                running_procs.contains(&svc.check_process.to_ascii_lowercase())
            } else {
                false
            }
        })
        .collect()
}

pub fn check_service_running(svc: &ServiceItem) -> bool {
    if svc.check_port > 0 {
        if let Some(ports) = get_listening_tcp_ports() {
            return ports.contains(&svc.check_port);
        }
        return check_port_fallback(svc.check_port);
    }

    if !svc.check_process.is_empty() {
        let target = svc.check_process.to_ascii_lowercase();
        return get_running_processes().contains(&target);
    }

    false
}
