<#
.SYNOPSIS
    Installs (or uninstalls) ServiceManager (Rust, C++, or .NET) on Windows.
.DESCRIPTION
    Auto-detects host architecture (ARM64 vs x64), builds the selected project
    if needed, deploys ServiceManager.exe and assets to the target directory,
    configures the Windows Startup shortcut, optionally registers the native MCP
    server in Antigravity, and launches ServiceManager in the system tray.
.PARAMETER Project
    Which implementation to install: Rust (default), Cpp, or Net.
.PARAMETER Arch
    Target architecture: auto (default, detects host), arm64, or x64.
.PARAMETER Config
    Build configuration: Release (default) or Debug.
.PARAMETER InstallDir
    Destination folder. Defaults to C:\AI\tray if present, otherwise
    $env:LOCALAPPDATA\Programs\ServiceManager.
.PARAMETER Rebuild
    Forces a clean/fresh build via build.ps1 before installing.
.PARAMETER NoBuild
    Skips building automatically; fails if the compiled binary does not exist.
.PARAMETER RegisterMcp
    Registers or updates the 'servicemanager' MCP server entry in
    $env:USERPROFILE\.gemini\config\mcp_config.json.
.PARAMETER NoStartup
    Skips creating or updating the Windows Startup folder shortcut.
.PARAMETER NoLaunch
    Skips launching ServiceManager.exe after installation.
.PARAMETER Uninstall
    Stops ServiceManager in InstallDir, removes the Startup shortcut, and
    removes ServiceManager.exe and gear.ico (preserves config\services.yaml).
.EXAMPLE
    .\install.ps1
    # Builds (if needed) and installs ServiceTrayRs cleanly

    .\install.ps1 -Project Cpp -Rebuild
    # Rebuilds ServiceTrayCpp and installs it

    .\install.ps1 -Project Rust -RegisterMcp
    # Installs ServiceTrayRs and registers it as an MCP server in Antigravity

    .\install.ps1 -Uninstall
    # Uninstalls ServiceManager while keeping user config
#>
[CmdletBinding()]
param (
    [ValidateSet('Cpp', 'Rust', 'Net')]
    [string]$Project = 'Rust',

    [ValidateSet('auto', 'arm64', 'x64')]
    [string]$Arch = 'auto',

    [ValidateSet('Release', 'Debug')]
    [string]$Config = 'Release',

    [string]$InstallDir = '',

    [switch]$Rebuild,

    [switch]$NoBuild,

    [switch]$RegisterMcp,

    [switch]$NoStartup,

    [switch]$NoLaunch,

    [switch]$Uninstall
)

$ErrorActionPreference = 'Stop'

# 1. Detect host architecture
$hostArch = switch ([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture) {
    ([System.Runtime.InteropServices.Architecture]::Arm64) { 'arm64' }
    ([System.Runtime.InteropServices.Architecture]::X64)   { 'x64' }
    ([System.Runtime.InteropServices.Architecture]::X86)   { 'x86' }
    ([System.Runtime.InteropServices.Architecture]::Arm)   { 'arm' }
    default { 'x64' }
}

$targetArch = if ($Arch -eq 'auto') { $hostArch } else { $Arch.ToLowerInvariant() }
$scriptRoot = $PSScriptRoot

# 2. Resolve destination directory
$resolvedInstallDir = $InstallDir
if (-not $resolvedInstallDir) {
    if (Test-Path "C:\AI\tray") {
        $resolvedInstallDir = "C:\AI\tray"
    } else {
        $resolvedInstallDir = Join-Path $env:LOCALAPPDATA "Programs\ServiceManager"
    }
}

$exeTarget = Join-Path $resolvedInstallDir "ServiceManager.exe"
$startupDir = [System.IO.Path]::Combine($env:APPDATA, "Microsoft\Windows\Start Menu\Programs\Startup")
$shortcutPath = Join-Path $startupDir "ServiceManager.lnk"

function Stop-InstalledProcess([string]$targetExePath) {
    $running = Get-Process -Name "ServiceManager", "ServiceTrayRs", "ServiceTrayNet" -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -and ([string]::Equals($_.Path, $targetExePath, [System.StringComparison]::OrdinalIgnoreCase)) }

    if ($running) {
        Write-Host "Stopping running ServiceManager (PID: $($running.Id -join ', '))..." -ForegroundColor Yellow
        $running | Stop-Process -Force
        Start-Sleep -Milliseconds 600
    }
}

# 3. Handle Uninstall
if ($Uninstall) {
    Write-Host "========================================" -ForegroundColor Cyan
    Write-Host " ServiceManager Uninstaller" -ForegroundColor Cyan
    Write-Host "========================================" -ForegroundColor Cyan
    Write-Host " Install Dir : $resolvedInstallDir"
    Write-Host "========================================" -ForegroundColor Cyan

    Stop-InstalledProcess -targetExePath $exeTarget

    if (-not $NoStartup -and (Test-Path $shortcutPath)) {
        Remove-Item -Path $shortcutPath -Force
        Write-Host "Removed Startup shortcut: $shortcutPath" -ForegroundColor DarkGray
    }

    foreach ($fileName in @("ServiceManager.exe", "gear.ico")) {
        $p = Join-Path $resolvedInstallDir $fileName
        if (Test-Path $p) {
            Remove-Item -Path $p -Force
            Write-Host "Removed $p" -ForegroundColor DarkGray
        }
    }

    $userYaml = Join-Path $resolvedInstallDir "config\services.yaml"
    if (Test-Path $userYaml) {
        Write-Host "Preserved user configuration: $userYaml" -ForegroundColor Yellow
    }

    Write-Host "`nUninstall complete." -ForegroundColor Green
    exit 0
}

Write-Host "========================================" -ForegroundColor Cyan
Write-Host " SystemTray Installer" -ForegroundColor Cyan
Write-Host "========================================" -ForegroundColor Cyan
Write-Host " Project     : $Project"
Write-Host " Platform    : $targetArch"
Write-Host " Config      : $Config"
Write-Host " Install Dir : $resolvedInstallDir"
Write-Host "========================================" -ForegroundColor Cyan

# 4. Locate expected source artifacts
function Resolve-SourceBinary([string]$proj, [string]$arch, [string]$cfg) {
    if ($proj -eq 'Rust') {
        return Join-Path $scriptRoot "build\rs-$arch\ServiceTrayRs.exe"
    } elseif ($proj -eq 'Net') {
        return Join-Path $scriptRoot "build\net-$arch\ServiceTrayNet.exe"
    } else {
        $p1 = Join-Path $scriptRoot "build\cpp-$arch\ServiceManager.exe"
        if (Test-Path $p1) { return $p1 }
        return Join-Path $scriptRoot "build\cpp-$arch\$cfg\ServiceManager.exe"
    }
}

$binPath = Resolve-SourceBinary -proj $Project -arch $targetArch -cfg $Config

if ($Rebuild -or (-not (Test-Path $binPath))) {
    if ($NoBuild -and -not $Rebuild) {
        throw "Compiled binary not found at $binPath (and -NoBuild was specified)."
    }

    $buildScript = Join-Path $scriptRoot "build.ps1"
    if (-not (Test-Path $buildScript)) {
        throw "build.ps1 not found at $buildScript."
    }

    Write-Host "Building $Project ($targetArch, $Config)..." -ForegroundColor Green
    & $buildScript -Project $Project -Arch $targetArch -Config $Config
    if ($LASTEXITCODE -ne 0) {
        throw "Build failed with exit code $LASTEXITCODE."
    }

    $binPath = Resolve-SourceBinary -proj $Project -arch $targetArch -cfg $Config
}

if (-not (Test-Path $binPath)) {
    throw "Binary not found at $binPath after build."
}

$projDir = switch ($Project) {
    'Rust' { Join-Path $scriptRoot "ServiceTrayRs" }
    'Net'  { Join-Path $scriptRoot "ServiceTrayNet" }
    default { Join-Path $scriptRoot "ServiceTrayCpp" }
}

# 5. Stop running instance at target path before overwriting
Stop-InstalledProcess -targetExePath $exeTarget

# 6. Deploy files
if (-not (Test-Path $resolvedInstallDir)) {
    New-Item -ItemType Directory -Path $resolvedInstallDir -Force | Out-Null
}

$targetConfigDir = Join-Path $resolvedInstallDir "config"
if (-not (Test-Path $targetConfigDir)) {
    New-Item -ItemType Directory -Path $targetConfigDir -Force | Out-Null
}

Copy-Item -Path $binPath -Destination $exeTarget -Force
Write-Host "Installed $binPath -> $exeTarget" -ForegroundColor Green

$iconCandidates = @(
    (Join-Path $projDir "gear.ico"),
    (Join-Path $projDir "src\gear.ico"),
    (Join-Path $scriptRoot "ServiceTrayCpp\src\gear.ico")
)
foreach ($ic in $iconCandidates) {
    if (Test-Path $ic) {
        Copy-Item -Path $ic -Destination (Join-Path $resolvedInstallDir "gear.ico") -Force
        break
    }
}

$defConfigSrc = Join-Path $projDir "config\services.default.yaml"
if (Test-Path $defConfigSrc) {
    Copy-Item -Path $defConfigSrc -Destination (Join-Path $targetConfigDir "services.default.yaml") -Force
}

$destYaml = Join-Path $targetConfigDir "services.yaml"
if (-not (Test-Path $destYaml)) {
    $srcYaml = Join-Path $projDir "config\services.yaml"
    if (Test-Path $srcYaml) {
        Copy-Item -Path $srcYaml -Destination $destYaml -Force
        Write-Host "Initialized $destYaml from workspace." -ForegroundColor DarkGray
    } elseif (Test-Path $defConfigSrc) {
        Copy-Item -Path $defConfigSrc -Destination $destYaml -Force
        Write-Host "Initialized $destYaml from default template." -ForegroundColor DarkGray
    }
}

# 7. Configure Startup shortcut
if (-not $NoStartup) {
    try {
        if (-not (Test-Path $startupDir)) {
            New-Item -ItemType Directory -Path $startupDir -Force | Out-Null
        }
        $wsh = New-Object -ComObject WScript.Shell
        $sc = $wsh.CreateShortcut($shortcutPath)
        $sc.TargetPath = $exeTarget
        $sc.WorkingDirectory = $resolvedInstallDir
        $sc.Description = "ServiceTray Service Manager"
        $sc.Save()
        Write-Host "Startup shortcut configured: $shortcutPath" -ForegroundColor DarkGray
    } catch {
        Write-Warning "Could not update startup shortcut: $_"
    }
}

# 8. Optionally register MCP server in Antigravity
if ($RegisterMcp) {
    $mcpConfigPath = Join-Path $env:USERPROFILE ".gemini\config\mcp_config.json"
    if (Test-Path $mcpConfigPath) {
        try {
            $cfg = Get-Content $mcpConfigPath -Raw | ConvertFrom-Json
            if (-not $cfg.mcpServers) {
                $cfg | Add-Member -MemberType NoteProperty -Name "mcpServers" -Value ([PSCustomObject]@{}) -Force
            }
            $cfg.mcpServers | Add-Member -MemberType NoteProperty -Name "servicemanager" -Value ([PSCustomObject]@{
                command = $exeTarget
                args    = @("--mcp")
            }) -Force
            $cfg | ConvertTo-Json -Depth 10 | Set-Content $mcpConfigPath -Encoding UTF8
            Write-Host "Registered 'servicemanager' MCP server in $mcpConfigPath" -ForegroundColor Green
        } catch {
            Write-Warning "Failed to update ${mcpConfigPath}: $_"
        }
    } else {
        Write-Warning "Antigravity MCP config not found at $mcpConfigPath; skipping MCP registration."
    }
}

# 9. Launch detached tray process
if (-not $NoLaunch) {
    Write-Host "Launching $exeTarget..." -ForegroundColor Green
    try {
        Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{
            CommandLine      = "`"$exeTarget`""
            CurrentDirectory = $resolvedInstallDir
        } | Out-Null
    } catch {
        Start-Process -FilePath $exeTarget -WorkingDirectory $resolvedInstallDir
    }

    Start-Sleep -Milliseconds 800
    $newProc = Get-Process -Name "ServiceManager" -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -and ([string]::Equals($_.Path, $exeTarget, [System.StringComparison]::OrdinalIgnoreCase)) }
    if ($newProc) {
        Write-Host "ServiceManager is running (PID: $($newProc.Id -join ', '))." -ForegroundColor Green
    } else {
        Write-Warning "Process did not stay running. Check configuration or logs in $resolvedInstallDir."
    }
}

Write-Host "`nInstallation complete." -ForegroundColor Cyan
