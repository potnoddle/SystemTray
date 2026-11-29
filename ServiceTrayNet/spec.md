# ServiceTrayNet – Specification

## 1. Purpose

Provide a minimal-footprint Windows system-tray utility that lets the user start and stop arbitrary services / processes / scripts via a context menu. All configuration is externalized in a YAML file so that services can be added or removed without recompilation.

## 2. Target Platform

- Windows 10 version 1809+ / Windows 11
- .NET 8 (windows desktop)
- x64 (primary); AnyCPU also acceptable

## 3. Functional Requirements

### 3.1 System Tray

- Application runs with no main window (WinExe + ApplicationContext).
- Displays a single NotifyIcon in the notification area.
- Icon is loaded from `app.ico` if present; otherwise falls back to a system icon.
- Tooltip text: “ServiceTrayNet”.

### 3.2 Context Menu

Right-click (or configured activation) shows a context menu containing:

1. One menu item per ungrouped service.  
   Each expands to **Start** and **Stop**.

2. One top-level item per defined group.  
   Each group expands to:
   - ▶ Start all (group-name)
   - ■ Stop all (group-name)
   - separator
   - individual services of that group (each with Start / Stop)

3. Separator

4. **Reload config** – re-reads the YAML and rebuilds the menu without restarting the process.

5. **Open config folder** – opens Explorer at the directory containing the active `services.yaml`.

6. Separator

7. **Exit** – hides the icon and terminates the application.

### 3.3 Configuration

- File name: `services.yaml`
- Search order:
  1. Same directory as the executable
  2. `config\services.yaml` relative to the executable
- If the file is missing on first run, a sample configuration is written automatically.
- Format: YAML (camelCase keys preferred, but YamlDotNet is tolerant).

#### Schema

```yaml
services:
  - name: string          # required – display name
    start: string         # command executed on Start
    stop: string          # command executed on Stop
    group: string         # optional – group key

groups:                     # optional
  <group-key>:
    description: string     # nicer title shown in the menu
```

### 3.4 Command Execution

- Commands are launched with:
  ```
  cmd.exe /c <command>
  ```
- `CreateNoWindow = true`
- Working directory = application base directory
- Execution is asynchronous (does not block the UI thread)
- Failures surface as balloon-tip notifications

### 3.5 Groups

- A service belongs to a group when the `group` field is non-empty.
- Group ordering follows the order of first appearance in the `services` list.
- “Start all” / “Stop all” iterate the services that currently belong to that group and execute the corresponding command for each.

## 4. Non-Functional Requirements

- Startup time < 1 s on a typical machine
- Idle memory footprint as low as practical for a .NET WinForms tray app
- No network activity
- No telemetry
- Single-file publish supported (`PublishSingleFile=true`)
- Framework-dependent deployment preferred for smallest size; self-contained also possible

## 5. Dependencies

| Package     | Version | Purpose              |
|-------------|---------|----------------------|
| YamlDotNet  | 16.x    | YAML deserialization |

No other third-party packages.

## 6. Build & Publish

```bash
dotnet publish -c Release -r win-x64 --self-contained false -p:PublishSingleFile=true -o publish
```

Resulting layout:

```
publish/
  ServiceTrayNet.exe
  services.yaml          (or config/services.yaml)
  app.ico                 (optional)
```

## 7. Error Handling

- Missing config → sample is created + warning dialog
- Invalid YAML → error dialog, empty menu
- Command launch failure → balloon tip with exception message
- Non-zero exit codes are currently ignored (can be extended later)

## 8. Future Extension Points (out of scope for v1)

- Live status checking and check-marks / colored icons
- Elevated command execution (UAC)
- Notifications on success/failure (currently minimal)
- Hot-key support
- Multiple config profiles

## 9. File Layout of Distribution

```
ServiceTrayNet/
├── README.md
├── spec.md
├── ServiceTrayNet.csproj
├── app.ico                 (optional placeholder)
├── config/
│   └── services.yaml
└── src/
    └── Program.cs
```
