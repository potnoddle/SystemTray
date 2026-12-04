# ServiceTrayNet – Specification

## 1. Purpose

Provide a minimal-footprint Windows system-tray utility that lets the user start and stop arbitrary services, processes, Docker containers, and scripts via a context menu, CLI, Named Pipe IPC, or native MCP server. All configuration is externalized in `services.yaml`.

## 2. Target Platform

- Windows 10 version 1809+ / Windows 11
- .NET 8 (`net8.0-windows`)
- ARM64 (`win-arm64`) and x64 (`win-x64`)

## 3. Functional Requirements

### 3.1 System Tray & Traffic-Light Rules

- Application runs with no main window (`WinExe` + `ApplicationContext`).
- Displays a single `NotifyIcon` using `gear.ico` composited with a 32×32 traffic-light status badge:
  - **Yellow (`RGB(250, 204, 21)`)**: Any service is changing state (`Starting` or `Stopping`)
  - **Green (`RGB(34, 197, 94)`)**: Any service is `Running` (and none are changing state)
  - **Red (`RGB(239, 68, 68)`)**: All services are `Stopped`
- Dynamic tooltip showing live running/transitioning counts.
- Left-click and right-click open the context menu.

### 3.2 Context Menu

- Ungrouped services appear as top-level items with live 16×16 colored dot icons and `Start` / `Stop` / `Open Web UI` submenus (clicking a service row toggles Start/Stop).
- Grouped services appear under a first-level group item whose dot follows the same 3-color rule (Yellow = any changing, Green = any running, Red = none running), expanding to:
  - individual services of that group
  - separator
  - `Start all`
  - `Stop all`
- Additional items: `Reload config`, `Open config folder`, `Exit`.

### 3.3 Configuration & Monitoring

- File name: `services.yaml` (fallback template: `config\services.default.yaml`).
- Search order:
  1. Same directory as the executable
  2. `config\services.yaml` relative to the executable
- Background polling every 1.5 seconds via TCP port check (`127.0.0.1:check_port`, 80ms timeout) and process check (`check_process`).
- Supports `open`, `auto_open`, and `requires_docker` (90s Docker timeout + cascading `Starting` state).

### 3.4 Named Pipe IPC, CLI & Native MCP Server

- **Named Pipe**: `\\.\pipe\ServiceManager` (`PipeTransmissionMode.Message`) supporting `list` (with optional `group` filter), `get_service`, `status`, `start`, `stop`, `restart`, `start_group`, `stop_group`, `reload`.
- **CLI**: `--list`, `--status`, `--start <name>`, `--stop <name>`, `--restart <name>`, `--start-group <group>`, `--stop-group <group>`, `--reload`, `--json`, `--mcp`, `-h/--help`.
- **MCP (`--mcp`)**: JSON-RPC 2.0 over stdin/stdout exposing `list_services`, `start_service`, `stop_service`, `restart_service`, `get_service_status`, `start_group`, and `stop_group`.

### 3.5 Single Instance & Logging

- Named mutex `ServiceManager_SingleInstance` prevents duplicate tray instances.
- Thread-safe rotating 5 MB logger (`service_manager.log` → `service_manager.log.old`).

## 4. Dependencies

| Package    | Version | Purpose              |
|------------|---------|----------------------|
| YamlDotNet | 16.x    | YAML deserialization |

## 5. File Layout

```
ServiceTrayNet/
├── README.md
├── spec.md
├── ServiceTrayNet.csproj
├── gear.ico
├── config/
│   └── services.default.yaml
└── src/
    ├── CliHandler.cs
    ├── IpcProtocol.cs
    ├── Logger.cs
    ├── McpServer.cs
    ├── Models.cs
    ├── NamedPipeClient.cs
    ├── NamedPipeServer.cs
    └── Program.cs
```
