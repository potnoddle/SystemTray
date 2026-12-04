use std::ffi::CString;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use windows::core::PCSTR;
use windows::Win32::System::Diagnostics::Debug::OutputDebugStringA;
use windows::Win32::System::SystemInformation::GetLocalTime;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogLevel {
    Debug = 0,
    Info = 1,
    Warn = 2,
    Error = 3,
}

impl LogLevel {
    fn as_str(self) -> &'static str {
        match self {
            LogLevel::Debug => "DEBUG",
            LogLevel::Info => "INFO ",
            LogLevel::Warn => "WARN ",
            LogLevel::Error => "ERROR",
        }
    }
}

struct LoggerState {
    log_path: PathBuf,
    file: Option<File>,
    min_level: LogLevel,
}

const MAX_LOG_SIZE: u64 = 5 * 1024 * 1024;
static LOGGER: OnceLock<Mutex<LoggerState>> = OnceLock::new();

fn current_timestamp() -> String {
    let st = unsafe { GetLocalTime() };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond, st.wMilliseconds
    )
}

fn output_debug(msg: &str) {
    if let Ok(cstr) = CString::new(msg) {
        unsafe {
            OutputDebugStringA(PCSTR(cstr.as_ptr() as *const u8));
        }
    }
}

fn rotate_if_necessary(path: &Path, file: &mut Option<File>) {
    if let Ok(meta) = fs::metadata(path) {
        if meta.len() >= MAX_LOG_SIZE {
            *file = None;
            let mut backup = path.as_os_str().to_os_string();
            backup.push(".old");
            let backup_path = PathBuf::from(backup);
            let _ = fs::remove_file(&backup_path);
            let _ = fs::rename(path, &backup_path);
        }
    }
}

pub fn init(log_path: PathBuf, min_level: LogLevel) {
    let mutex = LOGGER.get_or_init(|| {
        Mutex::new(LoggerState {
            log_path: PathBuf::new(),
            file: None,
            min_level,
        })
    });

    if let Ok(mut state) = mutex.lock() {
        if let Some(parent) = log_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        rotate_if_necessary(&log_path, &mut state.file);
        let file = OpenOptions::new().create(true).append(true).open(&log_path).ok();
        state.log_path = log_path;
        state.min_level = min_level;
        state.file = file;

        let banner = format!("\n=== ServiceManager Logging Started [{}] ===\n", current_timestamp());
        output_debug(&banner);
        if let Some(f) = state.file.as_mut() {
            let _ = f.write_all(banner.as_bytes());
            let _ = f.flush();
        }
    }
}

pub fn log(level: LogLevel, msg: &str) {
    let Some(mutex) = LOGGER.get() else {
        return;
    };
    let Ok(mut state) = mutex.lock() else {
        return;
    };
    if level < state.min_level {
        return;
    }

    let line = format!("[{}] [{}] {}\n", current_timestamp(), level.as_str(), msg);
    output_debug(&line);

    let path = state.log_path.clone();
    rotate_if_necessary(&path, &mut state.file);
    if state.file.is_none() && !path.as_os_str().is_empty() {
        state.file = OpenOptions::new().create(true).append(true).open(&path).ok();
    }
    if let Some(f) = state.file.as_mut() {
        let _ = f.write_all(line.as_bytes());
        let _ = f.flush();
    }
}

#[allow(dead_code)]
pub fn debug(msg: &str) {
    log(LogLevel::Debug, msg);
}

pub fn info(msg: &str) {
    log(LogLevel::Info, msg);
}

pub fn warn(msg: &str) {
    log(LogLevel::Warn, msg);
}

pub fn error(msg: &str) {
    log(LogLevel::Error, msg);
}
