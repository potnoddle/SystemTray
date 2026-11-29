# SystemTray

A lightweight Windows system-tray service manager and controller with live traffic-light status indicators, process/port monitoring, and group controls.

Driven entirely by external YAML configuration (`services.yaml`), allowing you to control local AI models, web applications, Docker containers, dev tools, and arbitrary background scripts with one click.

## Available Implementations

- **[ServiceTrayCpp](ServiceTrayCpp/)**: Ultra-lightweight native C++17 implementation using pure Win32 API. No runtime dependencies, sub-megabyte footprint, custom GDI traffic-light tray icon with live status dot badges.
- **[ServiceTrayNet](ServiceTrayNet/)**: C# .NET 8 implementation with Windows Forms tray support and YamlDotNet configuration parsing.

## Quick Start

1. Copy the example configuration to create your active configuration:
   ```cmd
   copy ServiceTrayCpp\config\services.default.yaml ServiceTrayCpp\config\services.yaml
   ```
   *(or for .NET: `copy ServiceTrayNet\config\services.default.yaml ServiceTrayNet\config\services.yaml`)*

2. Edit `services.yaml` with your commands, ports, or processes.
3. Build and run either **ServiceTrayCpp** or **ServiceTrayNet**.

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
