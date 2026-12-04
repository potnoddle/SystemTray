use crate::logger;
use crate::pipe_client;
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};

fn build_tools_list(id: &Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": {
            "tools": [
                {
                    "name": "list_services",
                    "description": "List all managed services, their groups, ports, and live running states.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "group": { "type": "string", "description": "Optional group name to filter by" }
                        },
                        "required": []
                    }
                },
                {
                    "name": "start_service",
                    "description": "Start a service by its exact name.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "name": { "type": "string", "description": "Exact name of the service to start" }
                        },
                        "required": ["name"]
                    }
                },
                {
                    "name": "stop_service",
                    "description": "Stop a running service by its exact name.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "name": { "type": "string", "description": "Exact name of the service to stop" }
                        },
                        "required": ["name"]
                    }
                },
                {
                    "name": "restart_service",
                    "description": "Restart a service by its exact name.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "name": { "type": "string", "description": "Exact name of the service to restart" }
                        },
                        "required": ["name"]
                    }
                },
                {
                    "name": "get_service_status",
                    "description": "Get real-time running status and details for a specific service.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "name": { "type": "string", "description": "Exact name of the service" }
                        },
                        "required": ["name"]
                    }
                },
                {
                    "name": "start_group",
                    "description": "Start all services in a specific group.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "group": { "type": "string", "description": "Name of the group to start" }
                        },
                        "required": ["group"]
                    }
                },
                {
                    "name": "stop_group",
                    "description": "Stop all services in a specific group.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "group": { "type": "string", "description": "Name of the group to stop" }
                        },
                        "required": ["group"]
                    }
                }
            ]
        }
    })
}

fn make_tool_result(id: &Value, text: &str, is_error: bool) -> Value {
    let mut res = json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": {
            "content": [{ "type": "text", "text": text }]
        }
    });
    if is_error {
        res["result"]["isError"] = Value::Bool(true);
    }
    res
}

fn send_line(out: &mut impl Write, val: &Value) {
    if let Ok(s) = serde_json::to_string(val) {
        let _ = writeln!(out, "{s}");
        let _ = out.flush();
    }
}

pub fn run_stdio_server() -> i32 {
    logger::info("MCP Stdio Server session started.");

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out_lock = stdout.lock();

    for line_res in stdin.lock().lines() {
        let Ok(line) = line_res else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        logger::debug(&format!("MCP Request: {trimmed}"));

        let Ok(root) = serde_json::from_str::<Value>(trimmed) else {
            send_line(
                &mut out_lock,
                &json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": "Parse error" }
                }),
            );
            continue;
        };

        let method = root.get("method").and_then(Value::as_str).unwrap_or("");
        let id = root.get("id").cloned().unwrap_or(Value::Null);

        match method {
            "initialize" => {
                let resp = json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "protocolVersion": "2024-11-05",
                        "capabilities": { "tools": {} },
                        "serverInfo": { "name": "servicemanager", "version": "1.0.0" }
                    }
                });
                send_line(&mut out_lock, &resp);
            }
            "notifications/initialized" => {
                logger::debug("MCP Client initialized.");
            }
            "ping" => {
                send_line(&mut out_lock, &json!({ "jsonrpc": "2.0", "id": id, "result": {} }));
            }
            "tools/list" => {
                let resp = build_tools_list(&id);
                send_line(&mut out_lock, &resp);
            }
            "tools/call" => {
                let params = root.get("params").unwrap_or(&Value::Null);
                let tool_name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let args = params.get("arguments").unwrap_or(&Value::Null);

                let get_arg = |k: &str| args.get(k).and_then(Value::as_str).unwrap_or("");

                let pipe_req = match tool_name {
                    "list_services" => {
                        let group = get_arg("group");
                        if group.is_empty() {
                            json!({ "action": "list" })
                        } else {
                            json!({ "action": "list", "group": group })
                        }
                    }
                    "get_service_status" => json!({ "action": "get_service", "service": get_arg("name") }),
                    "start_service" => json!({ "action": "start", "service": get_arg("name") }),
                    "stop_service" => json!({ "action": "stop", "service": get_arg("name") }),
                    "restart_service" => json!({ "action": "restart", "service": get_arg("name") }),
                    "start_group" => json!({ "action": "start_group", "group": get_arg("group") }),
                    "stop_group" => json!({ "action": "stop_group", "group": get_arg("group") }),
                    _ => {
                        send_line(
                            &mut out_lock,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "error": { "code": -32601, "message": format!("Unknown tool: {tool_name}") }
                            }),
                        );
                        continue;
                    }
                };

                let req_str = pipe_req.to_string();
                match pipe_client::send_request(&req_str, 5000) {
                    Ok(resp_str) => {
                        let res = make_tool_result(&id, &resp_str, false);
                        send_line(&mut out_lock, &res);
                    }
                    Err(err_str) => {
                        let msg = format!("Error communicating with ServiceManager tray app: {err_str}");
                        let res = make_tool_result(&id, &msg, true);
                        send_line(&mut out_lock, &res);
                    }
                }
            }
            _ => {
                if !id.is_null() {
                    send_line(
                        &mut out_lock,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": { "code": -32601, "message": format!("Method not found: {method}") }
                        }),
                    );
                }
            }
        }
    }

    logger::info("MCP Stdio Server session ended.");
    0
}
