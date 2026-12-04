# SystemTray

A lightweight Windows system-tray service manager and controller with live traffic-light status indicators, process/port monitoring, and group controls.

Driven entirely by external YAML configuration (`services.yaml`), allowing you to control local AI models, web applications, Docker containers, dev tools, and arbitrary background scripts with one click.

## Available Implementations

- **[ServiceTrayCpp](ServiceTrayCpp/)**: Ultra-lightweight native C++17 implementation using pure Win32 API. No runtime dependencies, sub-megabyte footprint, custom GDI traffic-light tray icon with live status dot badges.
- **[ServiceTrayRs](ServiceTrayRs/)**: Native Rust implementation using pure Win32 (`windows` crate) with identical features, memory safety, Named Pipe IPC, CLI, and native MCP server.
- **[ServiceTrayNet](ServiceTrayNet/)**: C# .NET 8 implementation with Windows Forms tray support and YamlDotNet configuration parsing.

## Quick Start

1. Copy the example configuration to create your active configuration:
   ```cmd
   copy ServiceTrayCpp\config\services.default.yaml ServiceTrayCpp\config\services.yaml
   ```
   *(or for .NET: `copy ServiceTrayNet\config\services.default.yaml ServiceTrayNet\config\services.yaml`)*

2. Edit `services.yaml` with your commands, ports, or processes.
3. Build using the smart build script (auto-detects ARM64 vs x64):
   ```powershell
   .\build.ps1
   ```

## Building

The repository includes a PowerShell build script (`build.ps1`) that automatically checks your machine's architecture (`arm64` or `x64`):

```powershell
# Auto-detects host platform (e.g. ARM64) and builds ServiceTrayCpp:
.\build.ps1

# Build the Rust version:
.\build.ps1 -Project Rust

# Build all projects (Cpp, Net, Rust):
.\build.ps1 -Project All

# Override target architecture explicitly:
.\build.ps1 -Arch x64
.\build.ps1 -Arch arm64

# Clean rebuild:
.\build.ps1 -Clean

# Build and install locally:
.\build.ps1 -Install
```

## Installing

Use `install.ps1` to build (if needed), deploy `ServiceManager.exe` and configs, configure the Windows Startup shortcut, optionally register the MCP server in Antigravity, and launch in the system tray:

```powershell
# Install the Rust version (auto-detects ARM64/x64, builds if missing):
.\install.ps1

# Install the C++ version and force a rebuild:
.\install.ps1 -Project Cpp -Rebuild

# Install Rust version and register native MCP server in Antigravity:
.\install.ps1 -Project Rust -RegisterMcp

# Uninstall (preserves config\services.yaml):
.\install.ps1 -Uninstall
```

## CLI & MCP Server Support

`ServiceTrayCpp` features a Windows Named Pipe IPC (`\\.\pipe\ServiceManager`) enabling full external control without any open network ports:

- **CLI Commands:**
  ```powershell
  ServiceManager.exe --list
  ServiceManager.exe --status
  ServiceManager.exe --start "<service-name>"
  ServiceManager.exe --stop "<service-name>"
  ServiceManager.exe --list --json
  ```
- **Native C++ MCP Server (`--mcp`):**
  Direct Model Context Protocol stdio support for Claude Desktop, Gemini, Antigravity, and Cursor with zero Python dependencies.

## Configuration Example

See `config/services.default.yaml` in each project for a documented template:

```yaml
services:
  - name: "Local Web Server"
    start: 'powershell.exe -NoProfile -Command "Start-Process python -ArgumentList ''-m http.server 8080'' -WindowStyle Hidden"'
    stop:  'powershell.exe -NoProfile -Command "Get-Process -Name python -ErrorAction SilentlyContinue | Stop-Process -Force"'
    open:  'http://localhost:8080'
    auto_open: true
    group: "Web Applications"
    check_port: 8080
```
