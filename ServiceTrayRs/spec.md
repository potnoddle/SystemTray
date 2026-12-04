# ServiceTrayRs – Specification

## 1. Purpose

Native Rust Windows system-tray utility for starting and stopping arbitrary processes, Windows services, Docker containers, and scripts via a context menu, CLI, Named Pipe IPC, or native MCP server. All configuration lives in `services.yaml`.

Designed for memory safety, zero runtime dependencies, and sub-megabyte binary size using pure Win32 (`windows` crate).

## 2. Target Platform

- Windows 10 (1809+) / Windows 11
- ARM64 (`aarch64-pc-windows-gnullvm` / `aarch64-pc-windows-msvc`) and x64
- Rust 2021 edition

## 3. Functional Requirements

### 3.1 System Tray & Traffic-Light Rules

- Hidden Win32 message-only window (`HWND_MESSAGE`) + `Shell_NotifyIconW`.
- Single tray icon compositing `gear.ico` with a 32×32 traffic-light status badge:
  - **Yellow (`RGB(250, 204, 21)`)**: Any service is changing state (`Starting` or `Stopping`)
  - **Green (`RGB(34, 197, 94)`)**: Any service is `Running` (and none are changing state)
  - **Red (`RGB(239, 68, 68)`)**: All services are `Stopped`
- Dynamic tooltip showing live running/transitioning counts and `TaskbarCreated` recovery.
- Left-click and right-click open the context menu.

### 3.2 Context Menu

- Ungrouped services appear as top-level items with live 16×16 colored dot bitmaps and `Start` / `Stop` / `Open Web UI` submenus (`WH_MSGFILTER` direct-click toggle).
- Grouped services appear under a first-level group popup whose dot follows the same 3-color rule (Yellow = any changing, Green = any running, Red = none running), expanding to:
  - individual services (each with live status dot and `Start` / `Stop` / `Open Web UI`)
  - separator
  - `Start all`
  - `Stop all`
- Additional items: `Reload config`, `Open config folder`, `Exit`.

### 3.3 Configuration & Monitoring

- File: `services.yaml` (fallback template: `config\services.default.yaml`).
- Search order:
  1. Same directory as the executable
  2. `config\services.yaml` relative to the executable
- Background polling every 1.5 seconds via TCP port check (`127.0.0.1:check_port`, 80ms timeout) and Win32 `CreateToolhelp32Snapshot` process check (`check_process`).
- Supports `open`, `auto_open`, and `requires_docker` (90s Docker timeout + cascading `Starting` state).

### 3.4 Named Pipe IPC, CLI & Native MCP Server

- **Named Pipe**: `\\.\pipe\ServiceManager` (`PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE`) supporting `list` (with optional `group` filter), `get_service`, `status`, `start`, `stop`, `restart`, `start_group`, `stop_group`, `reload`.
- **CLI**: `--list`, `--status`, `--start <name>`, `--stop <name>`, `--restart <name>`, `--start-group <group>`, `--stop-group <group>`, `--reload`, `--json`, `--mcp`, `-h/--help`.
- **MCP (`--mcp`)**: JSON-RPC 2.0 over stdin/stdout exposing `list_services`, `start_service`, `stop_service`, `restart_service`, `get_service_status`, `start_group`, and `stop_group`.

### 3.5 Single Instance & Logging

- Named mutex `ServiceManager_SingleInstance` prevents duplicate tray instances.
- Thread-safe rotating 5 MB logger (`service_manager.log` → `service_manager.log.old`).

## 4. File Layout

```
ServiceTrayRs/
├── Cargo.toml
├── Cargo.lock
├── build.rs
├── README.md
├── spec.md
├── gear.ico
├── config/
│   └── services.default.yaml
└── src/
    ├── cli.rs
    ├── config.rs
    ├── icons.rs
    ├── ipc_protocol.rs
    ├── logger.rs
    ├── main.rs
    ├── mcp.rs
    ├── monitor.rs
    ├── pipe_client.rs
    ├── pipe_server.rs
    └── tray.rs
```
