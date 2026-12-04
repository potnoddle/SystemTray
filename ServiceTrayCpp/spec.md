# ServiceTrayCpp – Specification

## 1. Purpose

Native Windows system-tray utility that allows the user to start and stop arbitrary processes, Windows services, Docker containers, and scripts via a context menu, CLI, Named Pipe IPC, or native MCP server. All configuration lives in an external YAML file.

Designed for maximum lightness: pure Win32, C++17, no managed runtime, no heavy frameworks.

## 2. Target Platform

- Windows 10 (1809+) / Windows 11
- ARM64 and x64
- C++17 compiler (Clang/MinGW or MSVC)

## 3. Functional Requirements

### 3.1 System Tray & Traffic-Light Rules

- Message-only window + `Shell_NotifyIconW`.
- Single tray icon with an alpha-composited 32×32 traffic-light status badge matching the menu status dots:
  - **Yellow (`RGB(250, 204, 21)`)**: Any service is changing state (`Starting` or `Stopping`)
  - **Green (`RGB(34, 197, 94)`)**: Any service is `Running` (and none are changing state)
  - **Red (`RGB(239, 68, 68)`)**: All services are `Stopped`
- Dynamic tooltip showing live status and running count (e.g. `Service Manager — 3/19 running`, `Starting (1) | 2/19 running`, `All stopped (0/19)`).
- Left-click or right-click opens the context menu.

### 3.2 Context Menu

- Ungrouped services appear as top-level items with live status dots and `Start` / `Stop` / `Open Web UI` submenus (clicking the service row directly toggles Start/Stop).
- Grouped services appear under a first-level group popup whose dot reflects the same 3-color rule (Yellow = any changing, Green = any running, Red = none running), expanding to:
  - individual services (each with live status dot and `Start` / `Stop` / `Open Web UI`)
  - separator
  - `Start all`
  - `Stop all`
- Additional items:
  - `Reload config`
  - `Open config folder`
  - `Exit`

### 3.3 Configuration & Monitoring

- File: `services.yaml` (fallback template: `config\services.default.yaml`)
- Search order:
  1. Same directory as the executable
  2. `config\services.yaml` relative to the executable
- Background polling every 1.5 seconds via `check_port` (80ms non-blocking TCP connect to `127.0.0.1`) and `check_process` (`CreateToolhelp32Snapshot`).
- Supports `open`, `auto_open`, and `requires_docker` (cascading `Starting` state and 90s Docker startup timeout).

### 3.4 Command Execution

- Commands launched with `CreateProcessW` → `cmd.exe /c <command>`
- `CREATE_NO_WINDOW` flag
- Asynchronous (fire-and-forget)

### 3.5 Named Pipe IPC, CLI & Native MCP Server

- **Named Pipe**: `\\.\pipe\ServiceManager` (`PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE`) supporting `list` (with optional `group` filter), `get_service`, `status`, `start`, `stop`, `restart`, `start_group`, `stop_group`, `reload`.
- **CLI**: `--list`, `--status`, `--start <name>`, `--stop <name>`, `--restart <name>`, `--start-group <group>`, `--stop-group <group>`, `--reload`, `--json`, `--mcp`, `-h/--help`.
- **MCP (`--mcp`)**: JSON-RPC 2.0 over stdin/stdout exposing `list_services`, `start_service`, `stop_service`, `restart_service`, `get_service_status`, `start_group`, and `stop_group`.

### 3.6 Single Instance & Logging

- Named mutex `ServiceManager_SingleInstance` prevents duplicate tray instances.
- Thread-safe rotating 5 MB logger (`service_manager.log` → `service_manager.log.old`).

## 4. File Layout

```
ServiceTrayCpp/
├── CMakeLists.txt
├── README.md
├── spec.md
├── config/
│   └── services.default.yaml
└── src/
    ├── CliHandler.cpp / .h
    ├── Config.cpp / .h
    ├── IpcProtocol.h
    ├── JsonHelper.h
    ├── Logger.cpp / .h
    ├── McpServer.cpp / .h
    ├── NamedPipeClient.cpp / .h
    ├── NamedPipeServer.cpp / .h
    ├── TrayApp.cpp / .h
    ├── gear.ico
    ├── main.cpp
    └── resource.rc
```
