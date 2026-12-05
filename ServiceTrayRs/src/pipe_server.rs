use crate::ipc_protocol::PIPE_NAME;
use crate::logger;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use windows::core::HSTRING;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_IO_PENDING, ERROR_PIPE_CONNECTED, GetLastError, HANDLE, HLOCAL,
    INVALID_HANDLE_VALUE, LocalFree, WAIT_OBJECT_0,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FlushFileBuffers, ReadFile, WriteFile, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_OVERLAPPED,
    FILE_SHARE_NONE, OPEN_EXISTING, PIPE_ACCESS_DUPLEX,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_MESSAGE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_MESSAGE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows::Win32::System::Threading::{
    CreateEventW, ResetEvent, SetEvent, WaitForMultipleObjects, WaitForSingleObject, INFINITE,
};
use windows::Win32::System::IO::{CancelIo, GetOverlappedResult, OVERLAPPED};

pub type RequestHandler = Arc<dyn Fn(&str) -> String + Send + Sync>;

struct SendHandle(HANDLE);
unsafe impl Send for SendHandle {}
unsafe impl Sync for SendHandle {}

pub struct NamedPipeServer {
    running: Arc<AtomicBool>,
    stop_event: SendHandle,
    worker: Option<JoinHandle<()>>,
}

impl NamedPipeServer {
    pub fn start(handler: RequestHandler) -> Self {
        let stop_handle = unsafe { CreateEventW(None, true, false, None).unwrap_or(HANDLE::default()) };
        let running = Arc::new(AtomicBool::new(true));

        let r_clone = Arc::clone(&running);
        let stop_raw = stop_handle.0 as usize;

        let worker = thread::spawn(move || {
            server_worker(r_clone, HANDLE(stop_raw as *mut _), handler);
        });

        logger::info(&format!("Named Pipe IPC Server started on {PIPE_NAME}"));

        Self {
            running,
            stop_event: SendHandle(stop_handle),
            worker: Some(worker),
        }
    }

    pub fn stop(&mut self) {
        if !self.running.swap(false, Ordering::SeqCst) {
            return;
        }
        unsafe {
            if !self.stop_event.0.is_invalid() {
                let _ = SetEvent(self.stop_event.0);
            }
            let wpipe = HSTRING::from(PIPE_NAME);
            if let Ok(h_wake) = CreateFileW(
                &wpipe,
                0xC000_0000, // GENERIC_READ | GENERIC_WRITE
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            ) {
                if !h_wake.is_invalid() {
                    let _ = CloseHandle(h_wake);
                }
            }
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
        logger::info("Named Pipe IPC Server stopped.");
    }
}

impl Drop for NamedPipeServer {
    fn drop(&mut self) {
        self.stop();
        unsafe {
            if !self.stop_event.0.is_invalid() {
                let _ = CloseHandle(self.stop_event.0);
                self.stop_event.0 = HANDLE::default();
            }
        }
    }
}

fn server_worker(running: Arc<AtomicBool>, stop_event: HANDLE, handler: RequestHandler) {
    let wpipe = HSTRING::from(PIPE_NAME);

    while running.load(Ordering::SeqCst) {
        unsafe {
            let mut p_sd = PSECURITY_DESCRIPTOR::default();
            let mut sa = SECURITY_ATTRIBUTES::default();
            let sa_opt = if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &HSTRING::from("D:P(A;;GA;;;OW)"),
                SDDL_REVISION_1,
                &mut p_sd,
                None,
            )
            .is_ok()
            {
                sa.nLength = std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32;
                sa.lpSecurityDescriptor = p_sd.0;
                sa.bInheritHandle = false.into();
                Some(&sa as *const SECURITY_ATTRIBUTES)
            } else {
                logger::warn("Failed to build owner-only pipe security descriptor.");
                None
            };

            let h_pipe = CreateNamedPipeW(
                &wpipe,
                PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                65536,
                65536,
                5000,
                sa_opt,
            );

            if !p_sd.0.is_null() {
                let _ = LocalFree(HLOCAL(p_sd.0));
            }

            if h_pipe == INVALID_HANDLE_VALUE || h_pipe.is_invalid() {
                let err = GetLastError();
                logger::error(&format!("CreateNamedPipeW failed with error: {}", err.0));
                thread::sleep(std::time::Duration::from_millis(500));
                continue;
            }

            let Ok(connect_evt) = CreateEventW(None, true, false, None) else {
                let _ = CloseHandle(h_pipe);
                continue;
            };
            let mut ov_connect = OVERLAPPED {
                hEvent: connect_evt,
                ..Default::default()
            };

            let mut connected = false;
            if ConnectNamedPipe(h_pipe, Some(&mut ov_connect)).is_ok() {
                connected = true;
            } else {
                let err = GetLastError();
                if err == ERROR_IO_PENDING {
                    let events = [connect_evt, stop_event];
                    let wait = WaitForMultipleObjects(&events, false, INFINITE);
                    if wait == WAIT_OBJECT_0 {
                        connected = true;
                    } else {
                        let _ = CancelIo(h_pipe);
                        let _ = CloseHandle(connect_evt);
                        let _ = CloseHandle(h_pipe);
                        break;
                    }
                } else if err == ERROR_PIPE_CONNECTED {
                    connected = true;
                }
            }
            let _ = CloseHandle(connect_evt);

            if connected && running.load(Ordering::SeqCst) {
                let mut buffer = vec![0u8; 65536];
                let mut bytes_read = 0u32;

                if let Ok(read_evt) = CreateEventW(None, true, false, None) {
                    let _ = ResetEvent(read_evt);
                    let mut ov_read = OVERLAPPED {
                        hEvent: read_evt,
                        ..Default::default()
                    };

                    let mut read_ok = ReadFile(
                        h_pipe,
                        Some(&mut buffer),
                        Some(&mut bytes_read),
                        Some(&mut ov_read),
                    )
                    .is_ok();

                    if !read_ok && GetLastError() == ERROR_IO_PENDING {
                        let events = [read_evt, stop_event];
                        let wait = WaitForMultipleObjects(&events, false, 5000);
                        if wait == WAIT_OBJECT_0 {
                            read_ok = GetOverlappedResult(h_pipe, &ov_read, &mut bytes_read, false).is_ok();
                        }
                    }
                    let _ = CloseHandle(read_evt);

                    if read_ok && bytes_read > 0 {
                        let request = String::from_utf8_lossy(&buffer[..bytes_read as usize]).into_owned();
                        logger::debug(&format!("IPC Pipe Request: {request}"));

                        let response = handler(&request);
                        logger::debug(&format!("IPC Pipe Response: {response}"));

                        if let Ok(write_evt) = CreateEventW(None, true, false, None) {
                            let mut ov_write = OVERLAPPED {
                                hEvent: write_evt,
                                ..Default::default()
                            };
                            let mut bytes_written = 0u32;
                            let _ = WriteFile(
                                h_pipe,
                                Some(response.as_bytes()),
                                Some(&mut bytes_written),
                                Some(&mut ov_write),
                            );
                            WaitForSingleObject(write_evt, 5000);
                            let _ = CloseHandle(write_evt);
                        }
                        let _ = FlushFileBuffers(h_pipe);
                    }
                }

                let _ = DisconnectNamedPipe(h_pipe);
            }

            let _ = CloseHandle(h_pipe);
        }
    }
}
