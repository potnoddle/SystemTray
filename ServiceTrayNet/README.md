# ServiceTrayNet

Lightweight Windows system-tray application for starting and stopping services, processes, Docker containers, Llama instances, and arbitrary commands.

Everything is driven by a single YAML configuration file. Add or remove services without recompiling.

## Features

- System-tray icon with live RAG traffic-light status badge (Green = running, Orange = starting/stopping, Red = all stopped) and dynamic hover tooltip
- Left/right-click context menu with live service & group status dots (Green = all running, Orange = some running or changing state, Red = all stopped)
- Individual **Start / Stop / Open Web UI** per service (clicking a service toggles Start/Stop)
- Named groups with **Start all** / **Stop all**
- **Windows Named Pipe IPC (`\\.\pipe\ServiceManager`)** for fast, zero-port local control
- **Command-Line Interface (CLI)**: control services directly via `ServiceTrayNet.exe --list`, `--start`, `--stop`, `--status`, `--json`, etc.
- **Native MCP Server (`--mcp`)**: standard Model Context Protocol (JSON-RPC 2.0 over stdio) for Antigravity, Claude Desktop, Gemini, and Cursor
- **Structured Error Logging**: rotating 5MB log file (`service_manager.log`)
- Arbitrary commands (`net start/stop`, `.cmd` files, `docker`, `taskkill`, PowerShell one-liners, etc.)
- Reload config at runtime
- Open config folder from the menu
- Single-instance guard
- Single-file publish friendly
- Minimal dependencies (only YamlDotNet)

## Requirements

- Windows 10 / 11
- .NET 8 Desktop Runtime (or SDK if you want to build)

Download runtime: https://dotnet.microsoft.com/download/dotnet/8.0

## Quick start (pre-built)

1. Extract the ZIP.
2. Copy `config\services.default.yaml` to `config\services.yaml` (or `services.yaml` next to the exe) and edit with your real paths and commands.
3. Run `ServiceTrayNet.exe`.
4. Right-click the tray icon.

To start with Windows, create a shortcut to the exe and place it in:

```
%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup
```

## Build from source

```bash
# Requires .NET 8 SDK
dotnet restore
dotnet build -c Release

# Optional: single-file publish (framework-dependent, small; use win-arm64 on ARM64 or win-x64 on x64)
dotnet publish -c Release -r win-arm64 --self-contained false -p:PublishSingleFile=true -o publish
```

The published binary will be in the `publish` folder together with `services.default.yaml`.

## Configuration

See `config/services.default.yaml` for a complete example.

Key points:

- `services` – list of items
  - `name` – display name
  - `start` – command to run on Start
  - `stop` – command to run on Stop
  - `group` – optional group name
- `groups` – optional metadata for nicer group titles

Commands are executed with `cmd.exe /c ...`.  
Use full paths when needed. Quote service names that contain spaces.

### Examples of useful commands

```yaml
# Windows service
start: 'net start "My Service Name"'
stop:  'net stop "My Service Name"'

# Docker
start: 'docker start my-container'
stop:  'docker stop my-container'

# Docker Compose
start: 'docker compose -f C:\path\docker-compose.yml up -d'
stop:  'docker compose -f C:\path\docker-compose.yml down'

# Batch file
start: 'C:\tools\start-llama.cmd'
stop:  'C:\tools\stop-llama.cmd'

# Kill by image name
stop: 'taskkill /F /IM llama-server.exe'
```

## CLI & MCP Usage

When `ServiceTrayNet.exe` is running in the tray:

```powershell
ServiceTrayNet.exe --list
ServiceTrayNet.exe --status
ServiceTrayNet.exe --start "Langflow (Port 7860)"
ServiceTrayNet.exe --stop "Langflow (Port 7860)"
ServiceTrayNet.exe --list --json
ServiceTrayNet.exe --mcp
```

## Menu structure

```
Some Utility            → Start / Stop
─────────────────────
All Llama instances
  Llama 8B              → Start / Stop
  Llama 70B             → Start / Stop
  ───────────────────
  Start all
  Stop all
Docker & system services
  ...
  ───────────────────
  Start all
  Stop all
─────────────────────
Reload config
Open config folder
─────────────────────
Exit
```

## License

MIT – free for personal and commercial use.
