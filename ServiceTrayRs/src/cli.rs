use crate::mcp;
use crate::pipe_client;
use serde_json::{json, Value};
use std::fs::OpenOptions;
use std::io::{self, Write};
use windows::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows::Win32::Storage::FileSystem::{GetFileType, FILE_TYPE_DISK, FILE_TYPE_PIPE};
use windows::Win32::System::Console::{
    AttachConsole, GetStdHandle, ATTACH_PARENT_PROCESS, STD_OUTPUT_HANDLE,
};

enum CliOut {
    Stdout(io::Stdout),
    ConsoleFile(std::fs::File),
}

impl CliOut {
    fn open() -> Self {
        unsafe {
            let h_out = GetStdHandle(STD_OUTPUT_HANDLE).unwrap_or(INVALID_HANDLE_VALUE);
            let ftype = if !h_out.is_invalid() {
                GetFileType(h_out)
            } else {
                windows::Win32::Storage::FileSystem::FILE_TYPE_UNKNOWN
            };

            if ftype == FILE_TYPE_PIPE || ftype == FILE_TYPE_DISK {
                return CliOut::Stdout(io::stdout());
            }

            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
            if let Ok(f) = OpenOptions::new().write(true).open("CONOUT$") {
                return CliOut::ConsoleFile(f);
            }
        }
        CliOut::Stdout(io::stdout())
    }

    fn write_str(&mut self, s: &str) {
        match self {
            CliOut::Stdout(out) => {
                let _ = out.write_all(s.as_bytes());
                let _ = out.flush();
            }
            CliOut::ConsoleFile(f) => {
                let _ = f.write_all(s.as_bytes());
                let _ = f.flush();
            }
        }
    }
}

fn help_text() -> &'static str {
    "ServiceTrayRs - Windows System Tray & Service Controller CLI\n\n\
Usage: ServiceTrayRs.exe [options]\n\n\
Options:\n\
  --list                 List all services and their live running states\n\
  --status               Show overall status summary (counts & traffic light)\n\
  --start <name>         Start a service by name\n\
  --stop <name>          Stop a service by name\n\
  --restart <name>       Restart a service by name\n\
  --start-group <group>  Start all services in a group\n\
  --stop-group <group>   Stop all services in a group\n\
  --reload               Reload services.yaml configuration\n\
  --json                 Output responses in raw JSON (for scripts/tools)\n\
  --mcp                  Run as a native Model Context Protocol (MCP) server over stdio\n\
  -h, --help             Show this help message\n\n\
Without options, ServiceTrayRs launches in the Windows system tray.\n"
}

fn format_services_table(json_str: &str) -> String {
    let mut out = String::new();
    out.push('\n');
    out.push_str(&format!(
        "{:<34}{:<20}{:<12}{:<8}{}\n",
        "NAME", "GROUP", "STATUS", "PORT", "DETAILS"
    ));
    out.push_str(&"-".repeat(85));
    out.push('\n');

    if let Ok(root) = serde_json::from_str::<Value>(json_str) {
        if let Some(arr) = root.get("services").and_then(Value::as_array) {
            for svc in arr {
                let name = svc.get("name").and_then(Value::as_str).unwrap_or("");
                let group = svc.get("group").and_then(Value::as_str).unwrap_or("");
                let state = svc.get("state").and_then(Value::as_str).unwrap_or("");
                let port = svc.get("port").and_then(Value::as_u64).unwrap_or(0);
                let proc_name = svc.get("process").and_then(Value::as_str).unwrap_or("");
                let open_url = svc.get("open").and_then(Value::as_str).unwrap_or("");

                let disp_name = if name.chars().count() > 32 {
                    let truncated: String = name.chars().take(31).collect();
                    format!("{truncated}~")
                } else {
                    name.to_string()
                };
                let disp_group = if group.is_empty() { "-" } else { group };
                let disp_port = if port == 0 {
                    "-".to_string()
                } else {
                    port.to_string()
                };
                let details = if !proc_name.is_empty() {
                    format!("proc: {proc_name}")
                } else {
                    open_url.to_string()
                };

                out.push_str(&format!(
                    "{:<34}{:<20}{:<12}{:<8}{}\n",
                    disp_name, disp_group, state, disp_port, details
                ));
            }
        }
    }
    out.push('\n');
    out
}

pub fn handle_command_line(args: &[String]) -> bool {
    if args.len() <= 1 {
        return false;
    }

    let flags = &args[1..];
    if flags.iter().any(|a| a == "--mcp") {
        mcp::run_stdio_server();
        return true;
    }

    let mut out = CliOut::open();
    let json_output = flags.iter().any(|a| a == "--json");

    let mut action_name = "";
    let mut pipe_req: Option<Value> = None;

    let mut i = 0;
    while i < flags.len() {
        match flags[i].as_str() {
            "-h" | "--help" | "/?" => {
                out.write_str(help_text());
                return true;
            }
            "--list" => {
                action_name = "list";
                pipe_req = Some(json!({ "action": "list" }));
                break;
            }
            "--status" => {
                action_name = "status";
                pipe_req = Some(json!({ "action": "status" }));
                break;
            }
            "--reload" => {
                action_name = "reload";
                pipe_req = Some(json!({ "action": "reload" }));
                break;
            }
            "--start" if i + 1 < flags.len() => {
                action_name = "start";
                pipe_req = Some(json!({ "action": "start", "service": flags[i + 1] }));
                break;
            }
            "--stop" if i + 1 < flags.len() => {
                action_name = "stop";
                pipe_req = Some(json!({ "action": "stop", "service": flags[i + 1] }));
                break;
            }
            "--restart" if i + 1 < flags.len() => {
                action_name = "restart";
                pipe_req = Some(json!({ "action": "restart", "service": flags[i + 1] }));
                break;
            }
            "--start-group" if i + 1 < flags.len() => {
                action_name = "start_group";
                pipe_req = Some(json!({ "action": "start_group", "group": flags[i + 1] }));
                break;
            }
            "--stop-group" if i + 1 < flags.len() => {
                action_name = "stop_group";
                pipe_req = Some(json!({ "action": "stop_group", "group": flags[i + 1] }));
                break;
            }
            _ => {}
        }
        i += 1;
    }

    let Some(req_val) = pipe_req else {
        out.write_str(help_text());
        return true;
    };

    let req_str = req_val.to_string();
    let (ok, resp_str) = match pipe_client::send_request(&req_str, 5000) {
        Ok(r) => (true, r),
        Err(e) => (false, e),
    };

    if json_output {
        out.write_str(&format!("{resp_str}\n"));
        return true;
    }

    if !ok {
        let err_msg = serde_json::from_str::<Value>(&resp_str)
            .ok()
            .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_string))
            .unwrap_or(resp_str);
        out.write_str(&format!(
            "Error: {err_msg}\n(Make sure the ServiceManager tray app is running)\n"
        ));
        return true;
    }

    if action_name == "list" {
        out.write_str(&format_services_table(&resp_str));
    } else if action_name == "status" {
        if let Ok(v) = serde_json::from_str::<Value>(&resp_str) {
            let light = v.get("traffic_light").and_then(Value::as_str).unwrap_or("");
            let total = v.get("total").and_then(Value::as_u64).unwrap_or(0);
            let running = v.get("running").and_then(Value::as_u64).unwrap_or(0);
            let starting = v.get("starting").and_then(Value::as_u64).unwrap_or(0);
            let stopping = v.get("stopping").and_then(Value::as_u64).unwrap_or(0);
            let stopped = v.get("stopped").and_then(Value::as_u64).unwrap_or(0);
            out.write_str(&format!(
                "\nServiceManager Status:\n  Traffic Light : {light}\n  Running       : {running} / {total}\n  Starting      : {starting}\n  Stopping      : {stopping}\n  Stopped       : {stopped}\n\n"
            ));
        }
    } else if let Ok(v) = serde_json::from_str::<Value>(&resp_str) {
        let st = v.get("status").and_then(Value::as_str).unwrap_or("");
        let msg = v
            .get("message")
            .and_then(Value::as_str)
            .or_else(|| v.get("error").and_then(Value::as_str))
            .unwrap_or(&resp_str);
        out.write_str(&format!("[{st}] {msg}\n"));
    }

    true
}
