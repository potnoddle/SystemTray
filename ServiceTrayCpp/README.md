# ServiceTrayCpp

Ultra-lightweight native Windows system-tray application for starting and stopping services, Docker containers, Llama instances, and arbitrary commands.

Written in modern C++17 using only the Win32 API. No .NET runtime, no Qt, no Electron.

## Features

- Native system-tray icon with live RAG traffic-light status badge (Green = any running, Yellow = changing state, Red = all stopped) and dynamic hover tooltip
- Left/right-click context menu with live service & group status dots (Green = any running, Yellow = changing state, Red = all stopped)
- Individual **Start / Stop / Open Web UI** per service (clicking a service toggles Start/Stop)
- Named groups with **Start all / Stop all**
- **Windows Named Pipe IPC (`\\.\pipe\ServiceManager`)** for fast, zero-port local control
- **Command-Line Interface (CLI)**: control services directly via `ServiceManager.exe --list`, `--start`, `--stop`, `--status`, etc.
- **Native C++ MCP Server (`--mcp`)**: standard Model Context Protocol (JSON-RPC over stdio) for Claude Desktop, Gemini, Antigravity, and Cursor with zero Python dependencies
- **Structured Error Logging**: rotating 5MB log file (`service_manager.log`) with timestamped levels and zero log-spamming
- YAML configuration (simple subset parser – no external YAML library required)
- Reload config at runtime
- Open config folder from the menu
- Single-instance guard
- Extremely small footprint

## Requirements

- Windows 10 / 11
- CMake 3.16+
- A C++17 compiler (MSVC, Clang-cl, or MinGW)

## Build

```bash
mkdir build
cd build
cmake .. -G "Visual Studio 17 2022" -A x64   # or Ninja, etc.
cmake --build . --config Release
```

The executable and a copy of `config/services.yaml` will appear in the build output directory.

### MinGW example

```bash
mkdir build && cd build
cmake .. -G Ninja -DCMAKE_BUILD_TYPE=Release
ninja
```

## Usage

1. Copy `config/services.default.yaml` to `config/services.yaml` (or `services.yaml` next to the .exe) and edit with your real commands.
2. Run `ServiceManager.exe`.
3. Right-click the tray icon.

To start automatically with Windows, place a shortcut in the Startup folder:

```
%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup
```

## CLI Usage

When `ServiceManager.exe` is already running in the tray, you can control it directly from any command prompt or PowerShell session:

```powershell
# List all services and their runtime status:
ServiceManager.exe --list

# Show overall traffic light and running/stopped counts:
ServiceManager.exe --status

# Start or stop a specific service:
ServiceManager.exe --start "Langflow (Port 7860)"
ServiceManager.exe --stop "Langflow (Port 7860)"
ServiceManager.exe --restart "Langflow (Port 7860)"

# Start or stop an entire group:
ServiceManager.exe --start-group "Local Models"
ServiceManager.exe --stop-group "Infrastructure"

# Get machine-parseable JSON:
ServiceManager.exe --list --json
ServiceManager.exe --status --json
```

## Model Context Protocol (MCP) Server

`ServiceManager.exe` embeds a native C++ Model Context Protocol server communicating via JSON-RPC 2.0 over standard I/O (`stdin`/`stdout`).

Add it to your MCP client (Antigravity, Claude Desktop, Cursor):

```json
{
  "mcpServers": {
    "servicemanager": {
      "command": "C:\\AI\\tray\\ServiceManager.exe",
      "args": ["--mcp"]
    }
  }
}
```

Exposed MCP tools:
- `list_services`: Returns all services with live statuses, ports, and groups.
- `start_service`: Starts a service by name.
- `stop_service`: Stops a service by name.
- `restart_service`: Restarts a service by name.
- `get_service_status`: Queries live health and details for a specific service.
- `start_group`: Starts all services in a group.
- `stop_group`: Stops all services in a group.

## Configuration

See `config/services.default.yaml` for a full example.

```yaml
services:
  - name: "Docker Desktop"
    start: 'net start "com.docker.service"'
    stop:  'net stop "com.docker.service"'
    group: "Infrastructure"

  - name: "Llama 8B"
    start: 'C:\tools\llama\start-8b.cmd'
    stop:  'C:\tools\llama\stop-8b.cmd'
    group: "Llama"

groups:
  Llama:
    description: "All Llama instances"
```

Commands are executed as `cmd.exe /c <command>` with a hidden window.

## Menu layout

```
Docker Desktop          → Start / Stop
Some Utility            → Start / Stop
────────────────────────
All Llama instances
  Start all
  Stop all
  ────────────────
  Llama 8B              → Start / Stop
  Llama 70B             → Start / Stop
Docker & system services
  ...
────────────────────────
Reload config
Open config folder
────────────────────────
Exit
```

## Notes

- The YAML parser is a **minimal subset** tailored to this config format. It is not a full YAML 1.2 implementation. Stick to the shown style (quoted strings, simple keys) for best results.
- No administrative elevation is performed. If a command needs elevation, run the whole tray app elevated or use a scheduled task / `runas`.
- The tray icon currently uses the default application icon. You can replace it later by loading a custom `.ico`.

## License

MIT
