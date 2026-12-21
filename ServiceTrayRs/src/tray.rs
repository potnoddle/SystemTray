use crate::config::{self, Config};
use crate::icons::{
    create_circle_bitmap, create_status_tray_icon, load_base_icon, safe_delete_bitmap,
    safe_destroy_icon, COLOR_CHANGING, COLOR_RUNNING, COLOR_STOPPED,
};
use crate::ipc_protocol::{
    ServiceListItem, CMD_GET_SERVICE, CMD_LIST, CMD_RELOAD, CMD_RESTART, CMD_START,
    CMD_START_GROUP, CMD_STATUS, CMD_STOP, CMD_STOP_GROUP,
};
use crate::logger;
use crate::monitor::{
    check_all_services, check_service_running, RuntimeServiceState, ServiceState, TrayStatus,
};
use crate::pipe_server::NamedPipeServer;
use serde_json::json;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::mem::size_of;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::HBITMAP;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{
    CreateProcessW, GetCurrentThreadId, CREATE_NO_WINDOW, PROCESS_INFORMATION,
    STARTF_USESHOWWINDOW, STARTUPINFOW,
};
use windows::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO,
    NIIF_WARNING, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CallNextHookEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DispatchMessageW, GetCursorPos, GetMenuItemCount, GetMenuItemRect, GetMessageW, PostMessageW,
    PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SetForegroundWindow,
    SetMenuDefaultItem, SetMenuItemInfoW, SetWindowsHookExW, TrackPopupMenu,
    TranslateMessage, UnhookWindowsHookEx, HHOOK, HMENU, MENUITEMINFOW, MENU_ITEM_FLAGS,
    MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MIIM_BITMAP, MIIM_ID, MSG, MSGF_MENU, SW_HIDE,
    SW_SHOWNORMAL, TPM_RIGHTBUTTON, WH_MSGFILTER, WM_APP, WM_COMMAND, WM_CONTEXTMENU, WM_DESTROY,
    WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WM_USER, WNDCLASSEXW, WS_OVERLAPPED,
};

pub const WINDOW_CLASS_NAME: &str = "ServiceManagerClass";
pub const WINDOW_TITLE: &str = "Service Manager";

const ID_BASE_SERVICE: u32 = 1000;
const ID_RELOAD: u32 = 9001;
const ID_OPEN_CONFIG: u32 = 9002;
const ID_EXIT: u32 = 9003;

const WM_TRAY_CALLBACK: u32 = WM_APP + 1;
const WM_USER_IPC_START: u32 = WM_USER + 100;
const WM_USER_IPC_STOP: u32 = WM_USER + 101;
const WM_USER_IPC_RESTART: u32 = WM_USER + 102;
const WM_USER_IPC_START_GROUP: u32 = WM_USER + 103;
const WM_USER_IPC_STOP_GROUP: u32 = WM_USER + 104;
const WM_USER_POLL_COMPLETE: u32 = WM_USER + 106;
pub const WM_USER_PING_AND_RESTORE_TRAY: u32 = WM_USER + 107;
pub const TRAY_PING_ACK: usize = 0x534D_4F4B; // "SMOK"

#[derive(Clone, Copy)]
enum MenuAction {
    ServiceStart(usize),
    ServiceStop(usize),
    ServiceRestart(usize),
    ServiceToggle(usize),
    ServiceOpen(usize),
    GroupStartAll(usize), // index into group_names
    GroupStopAll(usize),
}

struct TrackedMenuInfo {
    h_menu: HMENU,
    service_index_by_pos: Vec<Option<usize>>,
}

struct MonitorSignal {
    stop: bool,
    wake_now: bool,
}

struct SharedState {
    config: Config,
    states: Vec<RuntimeServiceState>,
    last_tray_status: TrayStatus,
    pending_to_start: Vec<(String, String)>,
    pending_to_restart: Vec<usize>,
    pending_to_open: Vec<(String, String)>,
}

struct AppContext {
    h_inst: HINSTANCE,
    hwnd: HWND,
    config_path: PathBuf,
    shared: Arc<Mutex<SharedState>>,
    pipe_server: Option<NamedPipeServer>,
    monitor_signal: Arc<(Mutex<MonitorSignal>, Condvar)>,
    monitor_thread: Option<JoinHandle<()>>,

    h_menu: HMENU,
    menu_map: HashMap<u32, MenuAction>,
    group_names: Vec<String>,
    tracked_menus: Vec<TrackedMenuInfo>,
    h_msg_hook: HHOOK,

    bmp_running: HBITMAP,
    bmp_changing: HBITMAP,
    bmp_stopped: HBITMAP,

    base_icon: windows::Win32::UI::WindowsAndMessaging::HICON,
    owns_base_icon: bool,
    icon_running: windows::Win32::UI::WindowsAndMessaging::HICON,
    icon_changing: windows::Win32::UI::WindowsAndMessaging::HICON,
    icon_stopped: windows::Win32::UI::WindowsAndMessaging::HICON,

    nid: NOTIFYICONDATAW,
    tray_added: bool,
    last_tray_status: TrayStatus,
    last_tray_tooltip: String,
    taskbar_created_msg: u32,
}

static APP_PTR: AtomicUsize = AtomicUsize::new(0);
static IPC_GROUPS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();

fn push_ipc_group(group: String) -> usize {
    let lock = IPC_GROUPS.get_or_init(|| Mutex::new(Vec::new()));
    let mut guard = lock.lock().unwrap();
    guard.push(group);
    guard.len() - 1
}

fn take_ipc_group(idx: usize) -> Option<String> {
    let lock = IPC_GROUPS.get()?;
    let guard = lock.lock().ok()?;
    guard.get(idx).cloned()
}

fn copy_wide_trunc(dst: &mut [u16], src: &str) {
    dst.fill(0);
    let max_len = dst.len().saturating_sub(1);
    for (i, ch) in src.encode_utf16().take(max_len).enumerate() {
        dst[i] = ch;
    }
}

fn get_dependency_indices_locked(cfg: &Config, index: usize) -> Vec<usize> {
    let mut deps = Vec::new();
    let Some(s) = cfg.services.get(index) else {
        return deps;
    };

    let mut add_dep = |j: usize| {
        if j != index && !deps.contains(&j) {
            deps.push(j);
        }
    };

    for dep_name in &s.depends_on {
        if let Some(j) = cfg.services.iter().position(|x| &x.name == dep_name) {
            add_dep(j);
        }
    }

    let is_self_docker =
        s.check_process.eq_ignore_ascii_case("com.docker.backend.exe") || s.name == "Docker Desktop";
    if s.requires_docker && !is_self_docker {
        if let Some(j) = cfg.services.iter().position(|d| {
            d.check_process.eq_ignore_ascii_case("com.docker.backend.exe")
                || d.name == "Docker Desktop"
        }) {
            add_dep(j);
        }
    }

    deps
}

impl AppContext {
    fn init(&mut self) -> bool {
        unsafe {
            self.taskbar_created_msg = RegisterWindowMessageW(&HSTRING::from("TaskbarCreated"));
            let class_name = HSTRING::from(WINDOW_CLASS_NAME);

            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(wnd_proc),
                hInstance: self.h_inst,
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };

            if RegisterClassExW(&wc) == 0 {
                logger::error("RegisterClassExW failed");
                return false;
            }

            let win_title = HSTRING::from(WINDOW_TITLE);
            // Use a hidden top-level window (no WS_VISIBLE) instead of HWND_MESSAGE
            // so TaskbarCreated broadcasts are received and FindWindowW can locate us.
            let hwnd = CreateWindowExW(
                Default::default(),
                &class_name,
                &win_title,
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                None,
                None,
                self.h_inst,
                None,
            );
            let Ok(hwnd) = hwnd else {
                logger::error("CreateWindowExW failed");
                return false;
            };
            self.hwnd = hwnd;

            let cfg = match config::load_config(&self.config_path) {
                Some(c) => c,
                None => {
                    config::create_sample_config(&self.config_path);
                    config::load_config(&self.config_path).unwrap_or_default()
                }
            };

            {
                let mut guard = self.shared.lock().unwrap();
                guard.states = vec![RuntimeServiceState::default(); cfg.services.len()];
                guard.config = cfg;
            }

            self.init_tray_icons();
            self.init_status_bitmaps();

            self.nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            self.nid.hWnd = self.hwnd;
            self.nid.uID = 1;
            self.nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
            self.nid.uCallbackMessage = WM_TRAY_CALLBACK;
            self.nid.hIcon = self.get_tray_status_icon(TrayStatus::Stopped);
            copy_wide_trunc(&mut self.nid.szTip, "Service Manager");

            if Shell_NotifyIconW(NIM_ADD, &self.nid) == false {
                logger::error("Shell_NotifyIconW NIM_ADD failed");
                return false;
            }
            self.tray_added = true;
            self.last_tray_status = TrayStatus::Stopped;
            self.last_tray_tooltip = "Service Manager".to_string();

            poll_service_states(&self.shared);
            self.drain_poll_actions();
            self.build_menu();

            let shared_mon = Arc::clone(&self.shared);
            let signal_mon = Arc::clone(&self.monitor_signal);
            let hwnd_mon = self.hwnd.0 as usize;
            let handle = std::thread::spawn(move || {
                let (lock, cvar) = &*signal_mon;
                loop {
                    {
                        let guard = lock.lock().unwrap();
                        let (mut guard, _) = cvar
                            .wait_timeout_while(guard, Duration::from_millis(1500), |s| {
                                !s.stop && !s.wake_now
                            })
                            .unwrap();
                        if guard.stop {
                            break;
                        }
                        guard.wake_now = false;
                    }
                    poll_service_states(&shared_mon);
                    let _ = PostMessageW(
                        HWND(hwnd_mon as *mut _),
                        WM_USER_POLL_COMPLETE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            });
            self.monitor_thread = Some(handle);

            let shared_clone = Arc::clone(&self.shared);
            let hwnd_raw = self.hwnd.0 as usize;
            let server = NamedPipeServer::start(Arc::new(move |req| {
                handle_ipc_request(&shared_clone, HWND(hwnd_raw as *mut _), req)
            }));
            self.pipe_server = Some(server);

            true
        }
    }

    fn init_status_bitmaps(&mut self) {
        if self.bmp_running.is_invalid() {
            self.bmp_running = create_circle_bitmap(COLOR_RUNNING, 16);
        }
        if self.bmp_changing.is_invalid() {
            self.bmp_changing = create_circle_bitmap(COLOR_CHANGING, 16);
        }
        if self.bmp_stopped.is_invalid() {
            self.bmp_stopped = create_circle_bitmap(COLOR_STOPPED, 16);
        }
    }

    fn cleanup_status_bitmaps(&mut self) {
        safe_delete_bitmap(&mut self.bmp_running);
        safe_delete_bitmap(&mut self.bmp_changing);
        safe_delete_bitmap(&mut self.bmp_stopped);
    }

    fn get_state_bitmap(&self, st: ServiceState) -> HBITMAP {
        match st {
            ServiceState::Running => self.bmp_running,
            ServiceState::Starting | ServiceState::Stopping => self.bmp_changing,
            ServiceState::Stopped => self.bmp_stopped,
        }
    }

    fn init_tray_icons(&mut self) {
        self.cleanup_tray_icons();
        let (base, owns) = load_base_icon(self.h_inst);
        self.base_icon = base;
        self.owns_base_icon = owns;

        self.icon_running = create_status_tray_icon(self.base_icon, COLOR_RUNNING, 32);
        self.icon_changing = create_status_tray_icon(self.base_icon, COLOR_CHANGING, 32);
        self.icon_stopped = create_status_tray_icon(self.base_icon, COLOR_STOPPED, 32);
    }

    fn cleanup_tray_icons(&mut self) {
        safe_destroy_icon(&mut self.icon_running);
        safe_destroy_icon(&mut self.icon_changing);
        safe_destroy_icon(&mut self.icon_stopped);
        if self.owns_base_icon {
            safe_destroy_icon(&mut self.base_icon);
        } else {
            self.base_icon = Default::default();
        }
        self.owns_base_icon = false;
    }

    fn get_tray_status_icon(&self, st: TrayStatus) -> windows::Win32::UI::WindowsAndMessaging::HICON {
        let icon = match st {
            TrayStatus::Running => self.icon_running,
            TrayStatus::Starting | TrayStatus::Stopping => self.icon_changing,
            TrayStatus::Stopped => self.icon_stopped,
        };
        if !icon.is_invalid() {
            icon
        } else {
            self.base_icon
        }
    }

    fn ensure_tray_icon_visible(&mut self) {
        self.nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        self.nid.hIcon = self.get_tray_status_icon(self.last_tray_status);
        copy_wide_trunc(&mut self.nid.szTip, &self.last_tray_tooltip);
        unsafe {
            if Shell_NotifyIconW(NIM_MODIFY, &self.nid) == false {
                logger::warn("Tray icon missing from shell; re-adding via NIM_ADD.");
                if Shell_NotifyIconW(NIM_ADD, &self.nid) == true {
                    self.tray_added = true;
                    self.update_tray_icon(true);
                } else {
                    logger::error("Shell_NotifyIconW NIM_ADD failed while restoring tray icon.");
                }
            }
        }
    }

    fn update_tray_icon(&mut self, force: bool) {
        let (total, running, starting, stopping) = {
            let guard = self.shared.lock().unwrap();
            let total = guard.config.services.len();
            let mut running = 0usize;
            let mut starting = 0usize;
            let mut stopping = 0usize;
            for st in &guard.states {
                match st.state {
                    ServiceState::Running => running += 1,
                    ServiceState::Starting => starting += 1,
                    ServiceState::Stopping => stopping += 1,
                    ServiceState::Stopped => {}
                }
            }
            (total, running, starting, stopping)
        };

        let (status, tooltip) = if starting > 0 {
            (
                TrayStatus::Starting,
                format!("Service Manager \u{2014} Starting ({starting}) | {running}/{total} running"),
            )
        } else if stopping > 0 {
            (
                TrayStatus::Stopping,
                format!("Service Manager \u{2014} Stopping ({stopping}) | {running}/{total} running"),
            )
        } else if running > 0 {
            (
                TrayStatus::Running,
                format!("Service Manager \u{2014} {running}/{total} running"),
            )
        } else {
            (
                TrayStatus::Stopped,
                format!("Service Manager \u{2014} All stopped (0/{total})"),
            )
        };

        {
            let mut guard = self.shared.lock().unwrap();
            guard.last_tray_status = status;
        }

        if !self.tray_added {
            return;
        }
        if !force && status == self.last_tray_status && tooltip == self.last_tray_tooltip {
            return;
        }

        self.last_tray_status = status;
        self.last_tray_tooltip = tooltip.clone();

        self.nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        self.nid.hIcon = self.get_tray_status_icon(status);
        copy_wide_trunc(&mut self.nid.szTip, &tooltip);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &self.nid);
        }
    }

    fn trigger_monitor_poll(&self) {
        let (lock, cvar) = &*self.monitor_signal;
        if let Ok(mut guard) = lock.lock() {
            guard.wake_now = true;
            cvar.notify_one();
        }
    }

    fn drain_poll_actions(&mut self) {
        let (to_start, to_restart, to_open) = {
            let mut guard = self.shared.lock().unwrap();
            (
                std::mem::take(&mut guard.pending_to_start),
                std::mem::take(&mut guard.pending_to_restart),
                std::mem::take(&mut guard.pending_to_open),
            )
        };

        for (cmd, name) in to_start {
            self.run_command(&cmd, &name, "Start");
        }
        for idx in to_restart {
            self.start_service_item(idx);
        }
        for (target, name) in to_open {
            self.open_url_or_command(&target, &name);
        }

        self.update_tray_icon(false);
    }

    fn start_service_item(&mut self, index: usize) {
        let mut visited = HashSet::new();
        self.start_service_item_internal(index, &mut visited);
        self.update_tray_icon(false);
    }

    fn start_service_item_internal(&mut self, index: usize, visited: &mut HashSet<usize>) {
        if !visited.insert(index) {
            return;
        }

        let (svc_copy, cur_state, deps) = {
            let guard = self.shared.lock().unwrap();
            if index >= guard.config.services.len() {
                return;
            }
            let s = guard.config.services[index].clone();
            let st = guard
                .states
                .get(index)
                .map(|r| r.state)
                .unwrap_or(ServiceState::Stopped);
            let deps = get_dependency_indices_locked(&guard.config, index);
            (s, st, deps)
        };

        if cur_state == ServiceState::Running || cur_state == ServiceState::Starting {
            logger::info(&format!(
                "Skipping start for '{}': already {}",
                svc_copy.name,
                cur_state.as_str()
            ));
            return;
        }

        if cur_state == ServiceState::Stopped && check_service_running(&svc_copy) {
            let mut guard = self.shared.lock().unwrap();
            if let Some(st) = guard.states.get_mut(index) {
                st.state = ServiceState::Running;
                st.pending_start = false;
            }
            logger::info(&format!(
                "Skipping start for '{}': already running live",
                svc_copy.name
            ));
            return;
        }

        for dep_idx in &deps {
            self.start_service_item_internal(*dep_idx, visited);
        }

        let (wait_for_deps, cmd, name) = {
            let mut guard = self.shared.lock().unwrap();
            if index >= guard.config.services.len() || index >= guard.states.len() {
                return;
            }
            let s = guard.config.services[index].clone();
            let mut wait = false;
            for dep_idx in &deps {
                if let Some(dep_st) = guard.states.get(*dep_idx) {
                    if dep_st.state != ServiceState::Running {
                        wait = true;
                        break;
                    }
                }
            }

            let now = unsafe { GetTickCount64() };
            guard.states[index].state = ServiceState::Starting;
            guard.states[index].transition_start_ms = now;
            guard.states[index].pending_start = wait;
            guard.states[index].pending_restart = false;
            if s.auto_open {
                guard.states[index].pending_auto_open = true;
            }
            (wait, s.start, s.name)
        };

        if wait_for_deps {
            logger::info(&format!(
                "Queued start for '{name}': waiting for dependencies to become Running."
            ));
        } else {
            self.run_command(&cmd, &name, "Start");
        }
    }

    fn stop_service_item(&mut self, index: usize) {
        self.stop_service_item_internal(index, false);
    }

    fn stop_service_item_internal(&mut self, index: usize, keep_pending_restart: bool) {
        let (cmd, name) = {
            let mut guard = self.shared.lock().unwrap();
            if index >= guard.config.services.len() {
                return;
            }
            let s = guard.config.services[index].clone();
            if index < guard.states.len() {
                guard.states[index].state = ServiceState::Stopping;
                guard.states[index].transition_start_ms = unsafe { GetTickCount64() };
                guard.states[index].pending_auto_open = false;
                guard.states[index].pending_start = false;
                if !keep_pending_restart {
                    guard.states[index].pending_restart = false;
                }
            }
            (s.stop, s.name)
        };

        self.update_tray_icon(false);
        self.run_command(&cmd, &name, "Stop");
    }

    fn restart_service_item(&mut self, index: usize) {
        let (st, name) = {
            let mut guard = self.shared.lock().unwrap();
            if index >= guard.config.services.len() || index >= guard.states.len() {
                return;
            }
            let st = guard.states[index].state;
            let name = guard.config.services[index].name.clone();
            if st == ServiceState::Stopping {
                guard.states[index].pending_restart = true;
                logger::info(&format!("Restart queued for '{name}' while stopping."));
                return;
            }
            if st == ServiceState::Running || st == ServiceState::Starting {
                guard.states[index].pending_restart = true;
                guard.states[index].pending_start = false;
            }
            (st, name)
        };

        if st == ServiceState::Running || st == ServiceState::Starting {
            logger::info(&format!("Restarting '{name}': stopping first."));
            self.stop_service_item_internal(index, true);
        } else {
            logger::info(&format!("Restarting '{name}': currently stopped, starting directly."));
            self.start_service_item(index);
        }
    }

    fn toggle_service(&mut self, index: usize) {
        let st = {
            let guard = self.shared.lock().unwrap();
            guard
                .states
                .get(index)
                .map(|s| s.state)
                .unwrap_or(ServiceState::Stopped)
        };
        if st == ServiceState::Running || st == ServiceState::Starting {
            self.stop_service_item(index);
        } else {
            self.start_service_item(index);
        }
    }

    fn start_group(&mut self, group: &str) {
        let indices: Vec<usize> = {
            let guard = self.shared.lock().unwrap();
            guard
                .config
                .services
                .iter()
                .enumerate()
                .filter(|(_, s)| s.group == group)
                .map(|(i, _)| i)
                .collect()
        };
        for idx in indices {
            self.start_service_item(idx);
        }
    }

    fn stop_group(&mut self, group: &str) {
        let indices: Vec<usize> = {
            let guard = self.shared.lock().unwrap();
            guard
                .config
                .services
                .iter()
                .enumerate()
                .filter(|(_, s)| s.group == group)
                .map(|(i, _)| i)
                .collect()
        };
        for idx in indices {
            self.stop_service_item(idx);
        }
    }

    fn reload_config(&mut self) {
        let Some(cfg) = config::load_config(&self.config_path) else {
            self.show_balloon(
                "Service Manager",
                "Reload failed: could not read services.yaml (keeping previous config).",
                false,
            );
            return;
        };

        {
            let mut guard = self.shared.lock().unwrap();
            guard.states = vec![RuntimeServiceState::default(); cfg.services.len()];
            guard.pending_to_start.clear();
            guard.pending_to_restart.clear();
            guard.pending_to_open.clear();
            guard.config = cfg;
        }

        poll_service_states(&self.shared);
        self.drain_poll_actions();
        self.build_menu();
        self.update_tray_icon(true);
        self.trigger_monitor_poll();
        self.show_balloon("Service Manager", "Configuration reloaded.", true);
    }

    fn show_balloon(&mut self, title: &str, text: &str, info: bool) {
        let mut n = self.nid;
        n.uFlags = NIF_INFO;
        copy_wide_trunc(&mut n.szInfoTitle, title);
        copy_wide_trunc(&mut n.szInfo, text);
        n.dwInfoFlags = if info { NIIF_INFO } else { NIIF_WARNING };
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &n);
        }
    }

    fn run_command(&mut self, cmd: &str, name: &str, action: &str) {
        if cmd.is_empty() {
            return;
        }
        logger::info(&format!("Executing command [{action} {name}]: {cmd}"));

        let full = format!("cmd.exe /c {cmd}");
        let mut wide: Vec<u16> = full.encode_utf16().chain(std::iter::once(0)).collect();

        let si = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            dwFlags: STARTF_USESHOWWINDOW,
            wShowWindow: SW_HIDE.0 as u16,
            ..Default::default()
        };
        let mut pi = PROCESS_INFORMATION::default();

        unsafe {
            if CreateProcessW(
                None,
                PWSTR(wide.as_mut_ptr()),
                None,
                None,
                false,
                CREATE_NO_WINDOW,
                None,
                None,
                &si,
                &mut pi,
            )
            .is_ok()
            {
                let _ = CloseHandle(pi.hThread);
                let _ = CloseHandle(pi.hProcess);
                logger::info(&format!("Process successfully launched for {name}"));
            } else {
                let err = GetLastError();
                logger::error(&format!(
                    "Failed to create process for {name} (error {})",
                    err.0
                ));
                self.show_balloon("Failed to run command", &format!("{action} {name}"), false);
            }
        }
    }

    fn open_url_or_command(&mut self, target: &str, name: &str) {
        if target.is_empty() {
            return;
        }
        let lower = target.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            let wop = HSTRING::from("open");
            let wtarget = HSTRING::from(target);
            unsafe {
                let res = ShellExecuteW(
                    HWND::default(),
                    &wop,
                    &wtarget,
                    None,
                    None,
                    SW_SHOWNORMAL,
                );
                if (res.0 as isize) <= 32 {
                    self.show_balloon("Failed to open Web UI", name, false);
                }
            }
        } else {
            logger::warn(&format!("Blocked non-HTTP open target for '{name}': {target}"));
            self.show_balloon("Blocked unsafe open target", name, false);
        }
    }

    fn open_config_folder(&self) {
        if let Some(dir) = self.config_path.parent() {
            let wop = HSTRING::from("open");
            let wdir = HSTRING::from(dir.as_os_str());
            unsafe {
                let _ = ShellExecuteW(HWND::default(), &wop, &wdir, None, None, SW_SHOWNORMAL);
            }
        }
    }

    fn build_menu(&mut self) {
        unsafe {
            if !self.h_menu.is_invalid() {
                let _ = DestroyMenu(self.h_menu);
                self.h_menu = HMENU::default();
            }
            self.menu_map.clear();
            self.group_names.clear();
            self.tracked_menus.clear();

            let Ok(root_menu) = CreatePopupMenu() else {
                return;
            };
            self.h_menu = root_menu;
            self.init_status_bitmaps();

            let (services_snap, groups_snap, states_snap) = {
                let guard = self.shared.lock().unwrap();
                (
                    guard.config.services.clone(),
                    guard.config.groups.clone(),
                    guard.states.iter().map(|s| s.state).collect::<Vec<_>>(),
                )
            };

            let mut grouped: BTreeMap<String, Vec<usize>> = BTreeMap::new();
            let mut ungrouped: Vec<usize> = Vec::new();
            for (i, s) in services_snap.iter().enumerate() {
                if !s.group.is_empty() {
                    grouped.entry(s.group.clone()).or_default().push(i);
                } else {
                    ungrouped.push(i);
                }
            }

            let mut root_tracked = TrackedMenuInfo {
                h_menu: self.h_menu,
                service_index_by_pos: Vec::new(),
            };

            let mut next_id = ID_BASE_SERVICE;

            for idx in &ungrouped {
                let s = &services_snap[*idx];
                let st = states_snap.get(*idx).copied().unwrap_or(ServiceState::Stopped);
                self.append_service_submenu(self.h_menu, &mut root_tracked, *idx, s, st, &mut next_id);
            }

            for (gname, indices) in &grouped {
                let Ok(group_menu) = CreatePopupMenu() else {
                    continue;
                };
                let mut group_tracked = TrackedMenuInfo {
                    h_menu: group_menu,
                    service_index_by_pos: Vec::new(),
                };

                let title = groups_snap
                    .get(gname)
                    .map(|g| g.description.as_str())
                    .filter(|d| !d.is_empty())
                    .unwrap_or(gname.as_str());

                for idx in indices {
                    let s = &services_snap[*idx];
                    let st = states_snap.get(*idx).copied().unwrap_or(ServiceState::Stopped);
                    self.append_service_submenu(
                        group_menu,
                        &mut group_tracked,
                        *idx,
                        s,
                        st,
                        &mut next_id,
                    );
                }

                let _ = AppendMenuW(group_menu, MF_SEPARATOR, 0, None);
                group_tracked.service_index_by_pos.push(None);

                let g_idx = self.group_names.len();
                self.group_names.push(gname.clone());

                let start_all_id = next_id;
                next_id += 1;
                let stop_all_id = next_id;
                next_id += 1;

                let _ = AppendMenuW(group_menu, MF_STRING, start_all_id as usize, &HSTRING::from("Start all"));
                group_tracked.service_index_by_pos.push(None);
                let _ = AppendMenuW(group_menu, MF_STRING, stop_all_id as usize, &HSTRING::from("Stop all"));
                group_tracked.service_index_by_pos.push(None);

                self.menu_map.insert(start_all_id, MenuAction::GroupStartAll(g_idx));
                self.menu_map.insert(stop_all_id, MenuAction::GroupStopAll(g_idx));

                let _ = AppendMenuW(
                    self.h_menu,
                    MF_STRING | MF_POPUP,
                    group_menu.0 as usize,
                    &HSTRING::from(title),
                );
                root_tracked.service_index_by_pos.push(None);
                self.tracked_menus.push(group_tracked);

                // First-level group dot rule:
                // - Yellow: any service changing state
                // - Green:  any service running (none changing)
                // - Red:    none running or changing
                let mut running_count = 0usize;
                let mut starting_count = 0usize;
                let mut stopping_count = 0usize;
                for idx in indices {
                    let st = states_snap.get(*idx).copied().unwrap_or(ServiceState::Stopped);
                    match st {
                        ServiceState::Running => running_count += 1,
                        ServiceState::Starting => starting_count += 1,
                        ServiceState::Stopping => stopping_count += 1,
                        ServiceState::Stopped => {}
                    }
                }

                let h_group_bmp = if starting_count > 0 || stopping_count > 0 {
                    self.bmp_changing
                } else if running_count > 0 {
                    self.bmp_running
                } else {
                    self.bmp_stopped
                };

                let mii_group = MENUITEMINFOW {
                    cbSize: size_of::<MENUITEMINFOW>() as u32,
                    fMask: MIIM_BITMAP,
                    hbmpItem: h_group_bmp,
                    ..Default::default()
                };
                let group_pos = (GetMenuItemCount(self.h_menu) - 1) as u32;
                let _ = SetMenuItemInfoW(self.h_menu, group_pos, true, &mii_group);
            }

            self.tracked_menus.push(root_tracked);

            if !ungrouped.is_empty() || !grouped.is_empty() {
                let _ = AppendMenuW(self.h_menu, MF_SEPARATOR, 0, None);
            }
            let _ = AppendMenuW(self.h_menu, MF_STRING, ID_RELOAD as usize, &HSTRING::from("Reload config"));
            let _ = AppendMenuW(
                self.h_menu,
                MF_STRING,
                ID_OPEN_CONFIG as usize,
                &HSTRING::from("Open config folder"),
            );
            let _ = AppendMenuW(self.h_menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(self.h_menu, MF_STRING, ID_EXIT as usize, &HSTRING::from("Exit"));
        }
    }

    unsafe fn append_service_submenu(
        &mut self,
        parent_menu: HMENU,
        tracked: &mut TrackedMenuInfo,
        idx: usize,
        s: &config::ServiceItem,
        st: ServiceState,
        next_id: &mut u32,
    ) {
        let Ok(sub) = CreatePopupMenu() else {
            return;
        };

        let start_id = *next_id;
        *next_id += 1;
        let stop_id = *next_id;
        *next_id += 1;
        let restart_id = *next_id;
        *next_id += 1;
        let open_id = *next_id;
        *next_id += 1;

        let mut start_flags: MENU_ITEM_FLAGS = MF_STRING;
        let mut stop_flags: MENU_ITEM_FLAGS = MF_STRING;
        let mut restart_flags: MENU_ITEM_FLAGS = MF_STRING;
        let mut open_flags: MENU_ITEM_FLAGS = MF_STRING;

        match st {
            ServiceState::Running => {
                start_flags |= MF_GRAYED;
            }
            ServiceState::Starting => {
                start_flags |= MF_GRAYED;
                restart_flags |= MF_GRAYED;
            }
            ServiceState::Stopping | ServiceState::Stopped => {
                stop_flags |= MF_GRAYED;
                restart_flags |= MF_GRAYED;
                open_flags |= MF_GRAYED;
            }
        }

        let has_open = !s.open.is_empty() || s.check_port > 0;
        let _ = AppendMenuW(sub, start_flags, start_id as usize, &HSTRING::from("Start"));
        let _ = AppendMenuW(sub, stop_flags, stop_id as usize, &HSTRING::from("Stop"));
        let _ = AppendMenuW(sub, restart_flags, restart_id as usize, &HSTRING::from("Restart"));
        if has_open {
            let _ = AppendMenuW(sub, open_flags, open_id as usize, &HSTRING::from("Open Web UI"));
            self.menu_map.insert(open_id, MenuAction::ServiceOpen(idx));
        }
        self.menu_map.insert(start_id, MenuAction::ServiceStart(idx));
        self.menu_map.insert(stop_id, MenuAction::ServiceStop(idx));
        self.menu_map.insert(restart_id, MenuAction::ServiceRestart(idx));

        let toggle_id = *next_id;
        *next_id += 1;
        self.menu_map.insert(toggle_id, MenuAction::ServiceToggle(idx));

        let _ = AppendMenuW(
            parent_menu,
            MF_STRING | MF_POPUP,
            sub.0 as usize,
            &HSTRING::from(s.name.as_str()),
        );
        tracked.service_index_by_pos.push(Some(idx));

        let mii = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_BITMAP | MIIM_ID,
            wID: toggle_id,
            hbmpItem: self.get_state_bitmap(st),
            ..Default::default()
        };
        let item_pos = (GetMenuItemCount(parent_menu) - 1) as u32;
        let _ = SetMenuItemInfoW(parent_menu, item_pos, true, &mii);
        let default_id = if st == ServiceState::Running || st == ServiceState::Starting {
            stop_id
        } else {
            start_id
        };
        let _ = SetMenuDefaultItem(sub, default_id, 0);
    }

    fn show_context_menu(&mut self) {
        self.build_menu();

        unsafe {
            if let Ok(hook) = SetWindowsHookExW(
                WH_MSGFILTER,
                Some(menu_msg_filter_proc),
                None,
                GetCurrentThreadId(),
            ) {
                self.h_msg_hook = hook;
            }

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = TrackPopupMenu(self.h_menu, TPM_RIGHTBUTTON, pt.x, pt.y, 0, self.hwnd, None);

            if !self.h_msg_hook.is_invalid() {
                let _ = UnhookWindowsHookEx(self.h_msg_hook);
                self.h_msg_hook = HHOOK::default();
            }

            let _ = PostMessageW(self.hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        }

        self.trigger_monitor_poll();
    }
}

fn poll_service_states(shared: &Arc<Mutex<SharedState>>) {
    let services_copy = {
        let mut guard = shared.lock().unwrap();
        let len = guard.config.services.len();
        if guard.states.len() != len {
            guard.states.resize(len, RuntimeServiceState::default());
        }
        guard.config.services.clone()
    };

    let running_results: Vec<bool> = check_all_services(&services_copy);
    let now = unsafe { GetTickCount64() };
    let mut to_open: Vec<(String, String)> = Vec::new();
    let mut to_start: Vec<(String, String)> = Vec::new();
    let mut to_restart: Vec<usize> = Vec::new();

    {
        let mut guard = shared.lock().unwrap();
        if guard.states.len() == services_copy.len() {
            for (i, s) in services_copy.iter().enumerate() {
                let is_running = running_results[i];
                let deps = get_dependency_indices_locked(&guard.config, i);
                let start_timeout_ms: u64 = if s.requires_docker
                    || s.check_process.eq_ignore_ascii_case("com.docker.backend.exe")
                    || s.name == "Docker Desktop"
                {
                    90_000
                } else {
                    15_000
                };

                let cur_state = guard.states[i].state;
                let cur_pending_start = guard.states[i].pending_start;
                let cur_transition_ms = guard.states[i].transition_start_ms;

                match cur_state {
                    ServiceState::Starting => {
                        if cur_pending_start {
                            let mut all_deps_running = true;
                            let mut any_dep_failed = false;
                            for dep_idx in deps {
                                if let Some(dep_st) = guard.states.get(dep_idx) {
                                    if dep_st.state != ServiceState::Running {
                                        all_deps_running = false;
                                        if dep_st.state == ServiceState::Stopped {
                                            any_dep_failed = true;
                                        }
                                    }
                                }
                            }

                            if all_deps_running {
                                guard.states[i].pending_start = false;
                                guard.states[i].transition_start_ms = now;
                                to_start.push((s.start.clone(), s.name.clone()));
                            } else if any_dep_failed || now.saturating_sub(cur_transition_ms) > 120_000 {
                                guard.states[i].pending_start = false;
                                guard.states[i].pending_auto_open = false;
                                guard.states[i].state = ServiceState::Stopped;
                                logger::warn(&format!("Dependency startup failed or timed out for '{}'", s.name));
                            }
                        } else if is_running {
                            guard.states[i].state = ServiceState::Running;
                            if guard.states[i].pending_auto_open {
                                guard.states[i].pending_auto_open = false;
                                let target = if !s.open.is_empty() {
                                    s.open.clone()
                                } else if s.check_port > 0 {
                                    format!("http://127.0.0.1:{}", s.check_port)
                                } else {
                                    String::new()
                                };
                                if !target.is_empty() {
                                    to_open.push((target, s.name.clone()));
                                }
                            }
                        } else if now.saturating_sub(cur_transition_ms) > start_timeout_ms {
                            guard.states[i].state = ServiceState::Stopped;
                            guard.states[i].pending_auto_open = false;
                        }
                    }
                    ServiceState::Stopping => {
                        if !is_running {
                            guard.states[i].state = ServiceState::Stopped;
                            guard.states[i].pending_auto_open = false;
                            if guard.states[i].pending_restart {
                                guard.states[i].pending_restart = false;
                                to_restart.push(i);
                            }
                        } else if now.saturating_sub(cur_transition_ms) > 15_000 {
                            guard.states[i].state = ServiceState::Running;
                            guard.states[i].pending_restart = false;
                        }
                    }
                    _ => {
                        guard.states[i].state = if is_running {
                            ServiceState::Running
                        } else {
                            ServiceState::Stopped
                        };
                        if !is_running {
                            guard.states[i].pending_auto_open = false;
                        }
                    }
                }
            }
            guard.pending_to_start.extend(to_start);
            guard.pending_to_restart.extend(to_restart);
            guard.pending_to_open.extend(to_open);
        }
    }
}

impl Drop for AppContext {
    fn drop(&mut self) {
        {
            let (lock, cvar) = &*self.monitor_signal;
            if let Ok(mut guard) = lock.lock() {
                guard.stop = true;
                cvar.notify_one();
            }
        }
        if let Some(handle) = self.monitor_thread.take() {
            let _ = handle.join();
        }
        if let Some(mut srv) = self.pipe_server.take() {
            srv.stop();
        }
        self.cleanup_status_bitmaps();
        if !self.hwnd.is_invalid() && self.tray_added {
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &self.nid);
            }
            self.tray_added = false;
        }
        self.cleanup_tray_icons();
        if !self.h_menu.is_invalid() {
            unsafe {
                let _ = DestroyMenu(self.h_menu);
            }
            self.h_menu = HMENU::default();
        }
    }
}

fn handle_ipc_request(shared: &Arc<Mutex<SharedState>>, hwnd: HWND, req_json: &str) -> String {
    let Ok(req) = serde_json::from_str::<crate::ipc_protocol::IpcRequest>(req_json) else {
        logger::warn(&format!("Invalid IPC JSON: {req_json}"));
        return "{\"status\":\"error\",\"error\":\"Invalid JSON request\"}".to_string();
    };

    let action = req.action.as_str();
    logger::info(&format!("IPC Action received: {action}"));

    match action {
        CMD_LIST => {
            let guard = shared.lock().unwrap();
            let items: Vec<ServiceListItem> = guard
                .config
                .services
                .iter()
                .enumerate()
                .filter(|(_, s)| req.group.is_empty() || s.group == req.group)
                .map(|(i, s)| {
                    let st = guard
                        .states
                        .get(i)
                        .map(|r| r.state)
                        .unwrap_or(ServiceState::Stopped);
                    ServiceListItem {
                        name: s.name.clone(),
                        group: s.group.clone(),
                        state: st.as_str().to_string(),
                        port: s.check_port,
                        process: s.check_process.clone(),
                        open: s.open.clone(),
                    }
                })
                .collect();

            json!({
                "status": "ok",
                "traffic_light": guard.last_tray_status.as_traffic_light(),
                "services": items
            })
            .to_string()
        }
        CMD_GET_SERVICE => {
            let guard = shared.lock().unwrap();
            if let Some((i, s)) = guard
                .config
                .services
                .iter()
                .enumerate()
                .find(|(_, s)| s.name == req.service)
            {
                let st = guard
                    .states
                    .get(i)
                    .map(|r| r.state)
                    .unwrap_or(ServiceState::Stopped);
                let item = ServiceListItem {
                    name: s.name.clone(),
                    group: s.group.clone(),
                    state: st.as_str().to_string(),
                    port: s.check_port,
                    process: s.check_process.clone(),
                    open: s.open.clone(),
                };
                json!({
                    "status": "ok",
                    "service": item
                })
                .to_string()
            } else {
                logger::warn(&format!("IPC get_service requested for unknown service: {}", req.service));
                json!({
                    "status": "error",
                    "error": format!("Service not found: {}", req.service)
                })
                .to_string()
            }
        }
        CMD_STATUS => {
            let guard = shared.lock().unwrap();
            let mut running = 0usize;
            let mut starting = 0usize;
            let mut stopping = 0usize;
            let mut stopped = 0usize;
            for st in &guard.states {
                match st.state {
                    ServiceState::Running => running += 1,
                    ServiceState::Starting => starting += 1,
                    ServiceState::Stopping => stopping += 1,
                    ServiceState::Stopped => stopped += 1,
                }
            }

            json!({
                "status": "ok",
                "traffic_light": guard.last_tray_status.as_traffic_light(),
                "total": guard.config.services.len(),
                "running": running,
                "starting": starting,
                "stopping": stopping,
                "stopped": stopped
            })
            .to_string()
        }
        CMD_START | CMD_STOP | CMD_RESTART => {
            let (found_idx, cur_st) = {
                let guard = shared.lock().unwrap();
                let idx = guard
                    .config
                    .services
                    .iter()
                    .position(|s| s.name == req.service);
                let st = idx
                    .and_then(|i| guard.states.get(i).map(|r| r.state))
                    .unwrap_or(ServiceState::Stopped);
                (idx, st)
            };
            let Some(idx) = found_idx else {
                logger::warn(&format!("IPC {action} requested for unknown service: {}", req.service));
                return json!({
                    "status": "error",
                    "error": format!("Service not found: {}", req.service)
                })
                .to_string();
            };

            if action == CMD_START {
                if cur_st == ServiceState::Running {
                    return json!({
                        "status": "ok",
                        "message": format!("{} is already running (use restart to stop and start it)", req.service)
                    })
                    .to_string();
                }
                if cur_st == ServiceState::Starting {
                    return json!({
                        "status": "ok",
                        "message": format!("{} is already starting", req.service)
                    })
                    .to_string();
                }
            }

            let msg = match action {
                CMD_START => WM_USER_IPC_START,
                CMD_STOP => WM_USER_IPC_STOP,
                _ => WM_USER_IPC_RESTART,
            };
            unsafe {
                let _ = PostMessageW(hwnd, msg, WPARAM(idx), LPARAM(0));
            }
            let verb = match action {
                CMD_START => "Start",
                CMD_STOP => "Stop",
                _ => "Restart",
            };
            json!({
                "status": "ok",
                "message": format!("{verb} initiated for {}", req.service)
            })
            .to_string()
        }
        CMD_START_GROUP | CMD_STOP_GROUP => {
            let grp_idx = push_ipc_group(req.group.clone());
            let msg = if action == CMD_START_GROUP {
                WM_USER_IPC_START_GROUP
            } else {
                WM_USER_IPC_STOP_GROUP
            };
            unsafe {
                let _ = PostMessageW(hwnd, msg, WPARAM(grp_idx), LPARAM(0));
            }
            let verb = if action == CMD_START_GROUP { "Start" } else { "Stop" };
            json!({
                "status": "ok",
                "message": format!("{verb} group initiated for {}", req.group)
            })
            .to_string()
        }
        CMD_RELOAD => {
            unsafe {
                let _ = PostMessageW(hwnd, WM_COMMAND, WPARAM(ID_RELOAD as usize), LPARAM(0));
            }
            "{\"status\":\"ok\",\"message\":\"Configuration reload requested\"}".to_string()
        }
        _ => {
            logger::warn(&format!("IPC Unknown action received: {action}"));
            json!({
                "status": "error",
                "error": format!("Unknown action: {action}")
            })
            .to_string()
        }
    }
}

unsafe extern "system" fn menu_msg_filter_proc(n_code: i32, w_param: WPARAM, l_param: LPARAM) -> LRESULT {
    let ptr = APP_PTR.load(Ordering::SeqCst) as *mut AppContext;
    if n_code == MSGF_MENU as i32 && !ptr.is_null() {
        let app = &mut *ptr;
        let p_msg = &*(l_param.0 as *const MSG);
        if p_msg.message == WM_LBUTTONUP {
            let pt = p_msg.pt;
            for tm in &app.tracked_menus {
                let count = GetMenuItemCount(tm.h_menu);
                for pos in 0..count {
                    let mut rc = RECT::default();
                    if GetMenuItemRect(p_msg.hwnd, tm.h_menu, pos as u32, &mut rc).is_ok() {
                        if pt.x >= rc.left && pt.x <= rc.right && pt.y >= rc.top && pt.y <= rc.bottom {
                            if let Some(Some(svc_idx)) = tm.service_index_by_pos.get(pos as usize) {
                                let svc_idx = *svc_idx;
                                let _ = PostMessageW(app.hwnd, WM_NULL, WPARAM(0), LPARAM(0));
                                let _ = PostMessageW(
                                    app.hwnd,
                                    WM_USER + 105,
                                    WPARAM(svc_idx),
                                    LPARAM(0),
                                );
                                return LRESULT(1);
                            }
                        }
                    }
                }
            }
        }
    }
    CallNextHookEx(HHOOK::default(), n_code, w_param, l_param)
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, w_param: WPARAM, l_param: LPARAM) -> LRESULT {
    let ptr = APP_PTR.load(Ordering::SeqCst) as *mut AppContext;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, w_param, l_param);
    }
    let app = &mut *ptr;

    if app.taskbar_created_msg != 0 && msg == app.taskbar_created_msg {
        logger::info("TaskbarCreated received; restoring tray icon.");
        app.ensure_tray_icon_visible();
        return LRESULT(0);
    }

    match msg {
        WM_USER_PING_AND_RESTORE_TRAY => {
            logger::info("Startup health ping received; verifying system tray icon visibility.");
            app.ensure_tray_icon_visible();
            LRESULT(TRAY_PING_ACK as isize)
        }
        WM_USER_POLL_COMPLETE => {
            app.drain_poll_actions();
            LRESULT(0)
        }
        WM_TRAY_CALLBACK => {
            let lp = l_param.0 as u32;
            if lp == WM_RBUTTONUP || lp == WM_LBUTTONUP || lp == WM_CONTEXTMENU {
                app.show_context_menu();
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (w_param.0 & 0xFFFF) as u32;
            if let Some(&entry) = app.menu_map.get(&id) {
                match entry {
                    MenuAction::ServiceToggle(idx) => app.toggle_service(idx),
                    MenuAction::ServiceStart(idx) => app.start_service_item(idx),
                    MenuAction::ServiceStop(idx) => app.stop_service_item(idx),
                    MenuAction::ServiceRestart(idx) => app.restart_service_item(idx),
                    MenuAction::ServiceOpen(idx) => {
                        let target = {
                            let guard = app.shared.lock().unwrap();
                            guard.config.services.get(idx).map(|s| {
                                let t = if !s.open.is_empty() {
                                    s.open.clone()
                                } else if s.check_port > 0 {
                                    format!("http://127.0.0.1:{}", s.check_port)
                                } else {
                                    String::new()
                                };
                                (t, s.name.clone())
                            })
                        };
                        if let Some((t, name)) = target {
                            app.open_url_or_command(&t, &name);
                        }
                    }
                    MenuAction::GroupStartAll(g_idx) => {
                        if let Some(gname) = app.group_names.get(g_idx).cloned() {
                            app.start_group(&gname);
                        }
                    }
                    MenuAction::GroupStopAll(g_idx) => {
                        if let Some(gname) = app.group_names.get(g_idx).cloned() {
                            app.stop_group(&gname);
                        }
                    }
                }
            } else if id == ID_RELOAD {
                app.reload_config();
            } else if id == ID_OPEN_CONFIG {
                app.open_config_folder();
            } else if id == ID_EXIT {
                logger::info("ID_EXIT clicked, calling PostQuitMessage(0)");
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        WM_USER_IPC_START => {
            app.start_service_item(w_param.0);
            LRESULT(0)
        }
        WM_USER_IPC_STOP => {
            app.stop_service_item(w_param.0);
            LRESULT(0)
        }
        WM_USER_IPC_RESTART => {
            app.restart_service_item(w_param.0);
            LRESULT(0)
        }
        WM_USER_IPC_START_GROUP => {
            if let Some(g) = take_ipc_group(w_param.0) {
                app.start_group(&g);
            }
            LRESULT(0)
        }
        WM_USER_IPC_STOP_GROUP => {
            if let Some(g) = take_ipc_group(w_param.0) {
                app.stop_group(&g);
            }
            LRESULT(0)
        }
        x if x == WM_USER + 105 => {
            app.toggle_service(w_param.0);
            LRESULT(0)
        }
        WM_DESTROY => {
            logger::info("WM_DESTROY received, calling PostQuitMessage(0)");
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, w_param, l_param),
    }
}

pub fn run(h_inst: HINSTANCE) -> i32 {
    let app = Box::new(AppContext {
        h_inst,
        hwnd: HWND::default(),
        config_path: config::get_config_path(),
        shared: Arc::new(Mutex::new(SharedState {
            config: Config::default(),
            states: Vec::new(),
            last_tray_status: TrayStatus::Stopped,
            pending_to_start: Vec::new(),
            pending_to_restart: Vec::new(),
            pending_to_open: Vec::new(),
        })),
        pipe_server: None,
        monitor_signal: Arc::new((
            Mutex::new(MonitorSignal {
                stop: false,
                wake_now: false,
            }),
            Condvar::new(),
        )),
        monitor_thread: None,
        h_menu: HMENU::default(),
        menu_map: HashMap::new(),
        group_names: Vec::new(),
        tracked_menus: Vec::new(),
        h_msg_hook: HHOOK::default(),
        bmp_running: HBITMAP::default(),
        bmp_changing: HBITMAP::default(),
        bmp_stopped: HBITMAP::default(),
        base_icon: Default::default(),
        owns_base_icon: false,
        icon_running: Default::default(),
        icon_changing: Default::default(),
        icon_stopped: Default::default(),
        nid: NOTIFYICONDATAW::default(),
        tray_added: false,
        last_tray_status: TrayStatus::Stopped,
        last_tray_tooltip: String::new(),
        taskbar_created_msg: 0,
    });

    let raw_ptr = Box::into_raw(app);
    APP_PTR.store(raw_ptr as usize, Ordering::SeqCst);

    let init_ok = unsafe { (*raw_ptr).init() };
    let exit_code = if !init_ok {
        logger::error("Failed to initialize Service Manager.");
        1
    } else {
        let mut msg = MSG::default();
        unsafe {
            while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        msg.wParam.0 as i32
    };

    APP_PTR.store(0, Ordering::SeqCst);
    unsafe {
        drop(Box::from_raw(raw_ptr));
    }
    exit_code
}
