# ServiceTrayRs

Native Rust Windows system-tray application for starting and stopping services, Docker containers, local LLM servers, and arbitrary commands—with zero runtime dependencies.

## Features

- Native Win32 system-tray icon with live RAG traffic-light status badge (Green = running, Orange = starting/stopping, Red = all stopped) and dynamic hover tooltip
- Left/right-click context menu with live service & group status dots (Green = all running, Orange = some running or changing state, Red = all stopped)
- Individual **Start / Stop / Open Web UI** per service (clicking a service toggles Start/Stop)
- Named groups with **Start all / Stop all**
- **Windows Named Pipe IPC (`\\.\pipe\ServiceManager`)** for fast, zero-port local control
- **Command-Line Interface (CLI)**: control services directly via `ServiceTrayRs.exe --list`, `--start`, `--stop`, `--status`, `--json`, etc.
- **Native Rust MCP Server (`--mcp`)**: standard Model Context Protocol (JSON-RPC 2.0 over stdio) for Antigravity, Claude Desktop, Gemini, and Cursor
- **Structured Error Logging**: rotating 5 MB log file (`service_manager.log`)
- Single-instance guard

## Requirements

- Windows 10 / 11 (ARM64 or x64)
- Rust toolchain (`rustc` + `cargo`)

## Build

From the repository root using the platform-detecting build script:

```powershell
# Auto-detects host platform (ARM64 / x64) and builds ServiceTrayRs:
.\build.ps1 -Project Rust

# Build and install as ServiceManager.exe:
.\build.ps1 -Project Rust -Install
```

Or directly with Cargo:

```powershell
# Using MSVC target:
cargo build --release --manifest-path ServiceTrayRs/Cargo.toml

# Using LLVM/MinGW target (e.g. MSYS2 clangarm64):
cargo build --release --manifest-path ServiceTrayRs/Cargo.toml --target aarch64-pc-windows-gnullvm
```

## CLI & MCP Usage

```powershell
ServiceTrayRs.exe --list
ServiceTrayRs.exe --status
ServiceTrayRs.exe --start "Langflow (Port 7860)"
ServiceTrayRs.exe --stop "Langflow (Port 7860)"
ServiceTrayRs.exe --list --json
ServiceTrayRs.exe --mcp
```
