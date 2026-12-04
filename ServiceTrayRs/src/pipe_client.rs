use crate::ipc_protocol::PIPE_NAME;
use windows::core::HSTRING;
use windows::Win32::Foundation::{CloseHandle, ERROR_MORE_DATA, GENERIC_READ, GENERIC_WRITE, GetLastError};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_NONE, OPEN_EXISTING,
};
use windows::Win32::System::Pipes::{
    SetNamedPipeHandleState, WaitNamedPipeW, PIPE_READMODE_MESSAGE,
};

pub fn send_request(request_json: &str, timeout_ms: u32) -> Result<String, String> {
    let wpipe = HSTRING::from(PIPE_NAME);
    unsafe {
        if WaitNamedPipeW(&wpipe, timeout_ms) == false {
            return Err(
                "{\"status\":\"error\",\"error\":\"ServiceManager tray application is not running or pipe is busy.\"}"
                    .to_string(),
            );
        }

        let h_pipe = CreateFileW(
            &wpipe,
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_SHARE_NONE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
        .map_err(|e| {
            format!(
                "{{\"status\":\"error\",\"error\":\"Failed to open named pipe ({})\"}}",
                e.message()
            )
        })?;

        let mode = PIPE_READMODE_MESSAGE;
        let _ = SetNamedPipeHandleState(h_pipe, Some(&mode), None, None);

        let mut bytes_written = 0u32;
        if WriteFile(h_pipe, Some(request_json.as_bytes()), Some(&mut bytes_written), None).is_err() {
            let _ = CloseHandle(h_pipe);
            return Err("{\"status\":\"error\",\"error\":\"Failed to write to named pipe\"}".to_string());
        }

        let mut response = Vec::new();
        let mut buf = vec![0u8; 4096];
        loop {
            let mut bytes_read = 0u32;
            match ReadFile(h_pipe, Some(&mut buf), Some(&mut bytes_read), None) {
                Ok(()) => {
                    if bytes_read > 0 {
                        response.extend_from_slice(&buf[..bytes_read as usize]);
                    }
                    break;
                }
                Err(e) => {
                    if GetLastError() == ERROR_MORE_DATA {
                        if bytes_read > 0 {
                            response.extend_from_slice(&buf[..bytes_read as usize]);
                        }
                        continue;
                    }
                    let _ = CloseHandle(h_pipe);
                    return Err(format!(
                        "{{\"status\":\"error\",\"error\":\"Failed to read response from named pipe ({})\"}}",
                        e.message()
                    ));
                }
            }
        }

        let _ = CloseHandle(h_pipe);

        if response.is_empty() {
            return Err("{\"status\":\"error\",\"error\":\"Empty response from named pipe\"}".to_string());
        }

        Ok(String::from_utf8_lossy(&response).into_owned())
    }
}
