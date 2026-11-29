<#
.SYNOPSIS
    Builds SystemTray projects (ServiceTrayCpp and/or ServiceTrayNet).
.DESCRIPTION
    Auto-detects the host platform (ARM64 vs x64) unless an explicit target
    architecture is passed with -Arch.
.PARAMETER Project
    Which project to build: Cpp, Net, or All. Default: Cpp.
.PARAMETER Arch
    Target architecture: auto (default, checks current platform), arm64, or x64.
.PARAMETER Config
    Build configuration: Release (default) or Debug.
.PARAMETER Clean
    Cleans the build directory before building.
.EXAMPLE
    .\build.ps1
    # Auto-detects host platform (e.g. ARM64) and builds ServiceTrayCpp

    .\build.ps1 -Project All
    # Builds both Cpp and Net targeting the auto-detected platform

    .\build.ps1 -Arch x64
    # Cross-compiles or forces x64 build
#>
[CmdletBinding()]
param (
    [ValidateSet('Cpp', 'Net', 'All')]
    [string]$Project = 'Cpp',

    [ValidateSet('auto', 'arm64', 'x64')]
    [string]$Arch = 'auto',

    [ValidateSet('Release', 'Debug')]
    [string]$Config = 'Release',

    [switch]$Clean,

    [switch]$Install,

    [string]$InstallDir = ''
)

$ErrorActionPreference = 'Stop'

# 1. Detect current platform
$hostArch = switch ([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture) {
    ([System.Runtime.InteropServices.Architecture]::Arm64) { 'arm64' }
    ([System.Runtime.InteropServices.Architecture]::X64)   { 'x64' }
    ([System.Runtime.InteropServices.Architecture]::X86)   { 'x86' }
    ([System.Runtime.InteropServices.Architecture]::Arm)   { 'arm' }
    default { 'x64' }
}

$targetArch = if ($Arch -eq 'auto') { $hostArch } else { $Arch.ToLowerInvariant() }
$archSelectionReason = if ($Arch -eq 'auto') { "(auto-detected from current host)" } else { "(explicitly selected)" }

Write-Host "========================================" -ForegroundColor Cyan
Write-Host " SystemTray Build Script" -ForegroundColor Cyan
Write-Host "========================================" -ForegroundColor Cyan
Write-Host " Host Platform   : $hostArch"
Write-Host " Target Platform : $targetArch $archSelectionReason"
Write-Host " Project(s)      : $Project"
Write-Host " Configuration   : $Config"
Write-Host "========================================" -ForegroundColor Cyan

$scriptRoot = $PSScriptRoot
$outDir = Join-Path $scriptRoot "build"

if ($Clean -and (Test-Path $outDir)) {
    Write-Host "Cleaning build directory: $outDir" -ForegroundColor Yellow
    Remove-Item -Recurse -Force $outDir
}

# -------------------------------------------------------------------------
# Helper: Setup C++ toolchain for target architecture
# -------------------------------------------------------------------------
function Find-CppToolchain([string]$arch) {
    # Check if cmake is already available on PATH
    $cmakeCmd = Get-Command cmake.exe -ErrorAction SilentlyContinue

    if (-not $cmakeCmd) {
        # Check standard MSYS2 environments
        $msysPaths = @()
        if ($arch -eq 'arm64') {
            $msysPaths += "C:\msys64\clangarm64\bin"
        } else {
            $msysPaths += "C:\msys64\ucrt64\bin", "C:\msys64\clang64\bin", "C:\msys64\mingw64\bin"
        }

        foreach ($p in $msysPaths) {
            if (Test-Path (Join-Path $p "cmake.exe")) {
                Write-Host "Found toolchain in $p, prepending to PATH..." -ForegroundColor DarkGray
                $env:PATH = "$p;$env:PATH"
                $cmakeCmd = Get-Command cmake.exe -ErrorAction SilentlyContinue
                break
            }
        }
    }

    return $cmakeCmd
}

# -------------------------------------------------------------------------
# Build ServiceTrayCpp
# -------------------------------------------------------------------------
function Build-ServiceTrayCpp([string]$arch, [string]$cfg) {
    Write-Host "`n--- Building ServiceTrayCpp ($arch, $cfg) ---" -ForegroundColor Green
    $cmake = Find-CppToolchain $arch

    if (-not $cmake) {
        Write-Error "CMake could not be found. Please install CMake or MSYS2 (with clangarm64 / ucrt64)."
        return
    }

    $cppBuildDir = Join-Path $scriptRoot "build\cpp-$arch"
    $generator = "Ninja"

    # If ninja is not present, check for MSVC / nmake
    if (-not (Get-Command ninja.exe -ErrorAction SilentlyContinue)) {
        if (Get-Command nmake.exe -ErrorAction SilentlyContinue) {
            $generator = "NMake Makefiles"
        } else {
            # Let CMake choose default generator (e.g. Visual Studio)
            $generator = ""
        }
    }

    $cmakeArgs = @("-S", "ServiceTrayCpp", "-B", $cppBuildDir, "-DCMAKE_BUILD_TYPE=$cfg")
    if ($generator) {
        $cmakeArgs += @("-G", $generator)
    } elseif ($arch -eq 'arm64') {
        $cmakeArgs += @("-A", "ARM64")
    } elseif ($arch -eq 'x64') {
        $cmakeArgs += @("-A", "x64")
    }

    Write-Host "Configuring: cmake $($cmakeArgs -join ' ')" -ForegroundColor DarkGray
    & cmake @cmakeArgs
    if ($LASTEXITCODE -ne 0) { throw "CMake configuration failed." }

    Write-Host "Compiling: cmake --build $cppBuildDir --config $cfg" -ForegroundColor DarkGray
    & cmake --build $cppBuildDir --config $cfg
    if ($LASTEXITCODE -ne 0) { throw "Compilation failed." }

    $binName = "ServiceManager.exe"
    $binPath = Join-Path $cppBuildDir $binName
    if (-not (Test-Path $binPath)) {
        $binPath = Join-Path $cppBuildDir "$cfg\$binName"
    }

    if (Test-Path $binPath) {
        Write-Host "Successfully built: $binPath" -ForegroundColor Green
    }
}

# -------------------------------------------------------------------------
# Build ServiceTrayNet
# -------------------------------------------------------------------------
function Build-ServiceTrayNet([string]$arch, [string]$cfg) {
    Write-Host "`n--- Building ServiceTrayNet ($arch, $cfg) ---" -ForegroundColor Green

    $dotnetCmd = Get-Command dotnet.exe -ErrorAction SilentlyContinue
    if (-not $dotnetCmd) {
        Write-Warning "dotnet CLI not found on PATH. Skipping ServiceTrayNet."
        return
    }

    $sdks = & dotnet --list-sdks 2>&1
    if (-not $sdks -or $sdks.Count -eq 0) {
        Write-Warning ".NET SDK is not installed (only .NET Runtime is present). To compile ServiceTrayNet, install the .NET 8 SDK from https://dotnet.microsoft.com/download/dotnet/8.0."
        return
    }

    $netPublishDir = Join-Path $scriptRoot "build\net-$arch"
    $rid = "win-$arch"
    $projPath = Join-Path $scriptRoot "ServiceTrayNet\ServiceTrayNet.csproj"

    Write-Host "Publishing: dotnet publish -c $cfg -r $rid -o $netPublishDir" -ForegroundColor DarkGray
    & dotnet publish $projPath -c $cfg -r $rid --self-contained false -p:PublishSingleFile=true -o $netPublishDir
    if ($LASTEXITCODE -ne 0) { throw ".NET build failed." }

    Write-Host "Successfully published: $netPublishDir\ServiceTrayNet.exe" -ForegroundColor Green
}

# -------------------------------------------------------------------------
# Execution
# -------------------------------------------------------------------------
if ($Project -in @('Cpp', 'All')) {
    Build-ServiceTrayCpp -arch $targetArch -cfg $Config
}

if ($Project -in @('Net', 'All')) {
    Build-ServiceTrayNet -arch $targetArch -cfg $Config
}

# -------------------------------------------------------------------------
# Installation
# -------------------------------------------------------------------------
function Install-ServiceManager([string]$targetDir, [string]$arch, [string]$cfg) {
    Write-Host "`n--- Installing ServiceTrayCpp to $targetDir ---" -ForegroundColor Green

    $binPath = Join-Path $scriptRoot "build\cpp-$arch\ServiceManager.exe"
    if (-not (Test-Path $binPath)) {
        $binPath = Join-Path $scriptRoot "build\cpp-$arch\$cfg\ServiceManager.exe"
    }
    if (-not (Test-Path $binPath)) {
        throw "Binary not found at $binPath. Run build first."
    }

    # Stop running instance if any
    $running = Get-Process -Name "ServiceManager" -ErrorAction SilentlyContinue
    if ($running) {
        Write-Host "Stopping running ServiceManager (PID: $($running.Id -join ', '))..." -ForegroundColor Yellow
        $running | Stop-Process -Force
        Start-Sleep -Milliseconds 600
    }

    if (-not (Test-Path $targetDir)) {
        New-Item -ItemType Directory -Path $targetDir -Force | Out-Null
    }

    $targetConfigDir = Join-Path $targetDir "config"
    if (-not (Test-Path $targetConfigDir)) {
        New-Item -ItemType Directory -Path $targetConfigDir -Force | Out-Null
    }

    # Copy binary and icon
    Copy-Item -Path $binPath -Destination (Join-Path $targetDir "ServiceManager.exe") -Force
    Write-Host "Copied ServiceManager.exe -> $targetDir" -ForegroundColor DarkGray

    $iconSrc = Join-Path $scriptRoot "ServiceTrayCpp\src\gear.ico"
    if (Test-Path $iconSrc) {
        Copy-Item -Path $iconSrc -Destination (Join-Path $targetDir "gear.ico") -Force
    }

    # Copy services.default.yaml
    $defConfigSrc = Join-Path $scriptRoot "ServiceTrayCpp\config\services.default.yaml"
    if (Test-Path $defConfigSrc) {
        Copy-Item -Path $defConfigSrc -Destination (Join-Path $targetConfigDir "services.default.yaml") -Force
    }

    # If services.yaml does not exist at destination, copy from source or default
    $destYaml = Join-Path $targetConfigDir "services.yaml"
    if (-not (Test-Path $destYaml)) {
        $srcYaml = Join-Path $scriptRoot "ServiceTrayCpp\config\services.yaml"
        if (Test-Path $srcYaml) {
            Copy-Item -Path $srcYaml -Destination $destYaml -Force
            Write-Host "Initialized $destYaml from workspace." -ForegroundColor DarkGray
        } elseif (Test-Path $defConfigSrc) {
            Copy-Item -Path $defConfigSrc -Destination $destYaml -Force
            Write-Host "Initialized $destYaml from default template." -ForegroundColor DarkGray
        }
    }

    # Ensure Startup shortcut
    $startupDir = [System.IO.Path]::Combine($env:APPDATA, "Microsoft\Windows\Start Menu\Programs\Startup")
    $shortcutPath = Join-Path $startupDir "ServiceManager.lnk"
    try {
        $wsh = New-Object -ComObject WScript.Shell
        $sc = $wsh.CreateShortcut($shortcutPath)
        $sc.TargetPath = Join-Path $targetDir "ServiceManager.exe"
        $sc.WorkingDirectory = $targetDir
        $sc.Description = "ServiceTray Service Manager"
        $sc.Save()
        Write-Host "Startup shortcut verified: $shortcutPath" -ForegroundColor DarkGray
    } catch {
        Write-Warning "Could not update startup shortcut: $_"
    }

    # Launch newly installed process (detached via WMI so it persists independently of the caller shell)
    Write-Host "Launching ServiceManager.exe from $targetDir..." -ForegroundColor Green
    $exeTarget = Join-Path $targetDir "ServiceManager.exe"
    try {
        Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{
            CommandLine = "`"$exeTarget`""
            CurrentDirectory = $targetDir
        } | Out-Null
    } catch {
        Start-Process -FilePath $exeTarget -WorkingDirectory $targetDir
    }

    Start-Sleep -Milliseconds 800
    $newProc = Get-Process -Name "ServiceManager" -ErrorAction SilentlyContinue
    if ($newProc) {
        Write-Host "ServiceManager is running (PID: $($newProc.Id))." -ForegroundColor Green
    } else {
        Write-Warning "Process did not stay running. Check configuration or logs."
    }
}

if ($Install) {
    $resolvedInstallDir = $InstallDir
    if (-not $resolvedInstallDir) {
        if (Test-Path "C:\AI\tray") {
            $resolvedInstallDir = "C:\AI\tray"
        } else {
            $resolvedInstallDir = Join-Path $env:LOCALAPPDATA "Programs\ServiceManager"
        }
    }
    Install-ServiceManager -targetDir $resolvedInstallDir -arch $targetArch -cfg $Config
}

Write-Host "`nBuild process complete." -ForegroundColor Cyan
