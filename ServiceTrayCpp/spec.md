# ServiceTrayCpp – Specification

## 1. Purpose

Native Windows system-tray utility that allows the user to start and stop arbitrary processes, Windows services, Docker containers, and scripts via a context menu. All configuration lives in an external YAML file.

Designed for maximum lightness: pure Win32, C++17, no managed runtime, no heavy frameworks.

## 2. Target Platform

- Windows 10 (1809+) / Windows 11
- x64 (primary)
- C++17 compiler

## 3. Functional Requirements

### 3.1 System Tray

- Message-only window + `Shell_NotifyIcon`.
- Single tray icon with an alpha-composited traffic-light status badge (Green = at least one running, Amber = starting, Orange = stopping, Red = all stopped).
- Dynamic tooltip showing live status and running count (e.g. `Service Manager — 3/15 running`, `Starting (1) | 2/15 running`, `All stopped (0/15)`).
- Left-click or right-click (context menu activation) opens the menu.

### 3.2 Context Menu

- Ungrouped services appear as top-level items, each with Start / Stop submenu.
- Grouped services appear under a group popup that contains:
  - Start all
  - Stop all
  - separator
  - individual services (each with Start / Stop)
- Additional items:
  - Reload config
  - Open config folder
  - Exit

### 3.3 Configuration

- File: `services.yaml`
- Search order:
  1. Same directory as the executable
  2. `config\services.yaml` relative to the executable
- On first run, a sample file is created automatically.
- Format: restricted YAML subset (see parser notes).

#### Schema

```yaml
services:
  - name: string
    start: string
    stop: string
    group: string          # optional

groups:                      # optional
  <key>:
    description: string
```

### 3.4 Command Execution

- Commands launched with `CreateProcess` → `cmd.exe /c <command>`
- `CREATE_NO_WINDOW` flag
- Asynchronous (fire-and-forget)
- No elevation handling in v1

### 3.5 Groups

- Services with a non-empty `group` field are placed under that group.
- “Start all” / “Stop all” iterate matching services and execute the corresponding command.

### 3.6 Single Instance

- Named mutex prevents multiple instances.

## 4. Non-Functional Requirements

- Extremely small executable (typically well under 1 MB when statically linked with MinGW/MSVC).
- Low idle memory.
- Instant startup.
- Zero network activity.
- Zero telemetry.
- No external DLL dependencies beyond standard Windows system libraries (when built appropriately).

## 5. Dependencies

- Windows SDK (shell32, user32, etc.)
- No third-party libraries required.
- YAML handling is a purpose-built minimal parser (not a full YAML implementation).

## 6. Build

CMake-based:

```bash
cmake -B build -G "Visual Studio 17 2022" -A x64
cmake --build build --config Release
```

Or Ninja / MinGW as preferred.

## 7. Error Handling

- Missing config → sample written + continue
- Parse failure → empty menu / last known good
- CreateProcess failure → silently ignored in v1 (can be extended with balloon tips)

## 8. File Layout

```
ServiceTrayCpp/
├── CMakeLists.txt
├── README.md
├── spec.md
├── config/
│   └── services.yaml
└── src/
    ├── main.cpp
    ├── Config.h
    ├── Config.cpp
    ├── TrayApp.h
    └── TrayApp.cpp
```

## 9. Future Extension Points

- Custom tray icon (.ico)
- Balloon notifications on success/failure
- Live status checks + checkmarks
- Elevated command support
- Full YAML library (yaml-cpp) if richer configs are needed
