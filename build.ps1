<#
.SYNOPSIS
    Builds SystemTray projects (ServiceTrayCpp, ServiceTrayNet, and/or ServiceTrayRs).
.DESCRIPTION
    Auto-detects the host platform (ARM64 vs x64) unless an explicit target
    architecture is passed with -Arch.
.PARAMETER Project
    Which project to build: Cpp, Net, Rust, or All. Default: Cpp.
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
    [ValidateSet('Cpp', 'Net', 'Rust', 'All')]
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
# Build ServiceTrayRs (Rust)
# -------------------------------------------------------------------------
function Build-ServiceTrayRust([string]$arch, [string]$cfg) {
    Write-Host "`n--- Building ServiceTrayRs ($arch, $cfg) ---" -ForegroundColor Green

    $cargoCmd = Get-Command cargo.exe -ErrorAction SilentlyContinue
    if (-not $cargoCmd) {
        throw "cargo.exe not found on PATH. Please install Rust from https://rustup.rs/."
    }

    $hasMsvcLink = $null -ne (Get-Command link.exe -ErrorAction SilentlyContinue)
    $prevToolchain = $env:RUSTUP_TOOLCHAIN
    $rustTarget = if ($arch -eq 'arm64') {
        if (-not $hasMsvcLink -and (Test-Path "C:\msys64\clangarm64\bin")) {
            Write-Host "Using MSYS2 clangarm64 + gnullvm toolchain for ARM64..." -ForegroundColor DarkGray
            $env:PATH = "C:\msys64\clangarm64\bin;$env:PATH"
            $env:RUSTUP_TOOLCHAIN = "stable-aarch64-pc-windows-gnullvm"
            "aarch64-pc-windows-gnullvm"
        } else {
            "aarch64-pc-windows-msvc"
        }
    } else {
        if (-not $hasMsvcLink -and (Test-Path "C:\msys64\clang64\bin")) {
            $env:PATH = "C:\msys64\clang64\bin;$env:PATH"
            "x86_64-pc-windows-gnullvm"
        } else {
            "x86_64-pc-windows-msvc"
        }
    }

    $manifestPath = Join-Path $scriptRoot "ServiceTrayRs\Cargo.toml"
    $cargoArgs = @("build", "--manifest-path", $manifestPath, "--target", $rustTarget)
    $profileDir = "debug"
    if ($cfg -eq 'Release') {
        $cargoArgs += "--release"
        $profileDir = "release"
    }

    Write-Host "Compiling: cargo $($cargoArgs -join ' ')" -ForegroundColor DarkGray
    try {
        & cargo @cargoArgs
        if ($LASTEXITCODE -ne 0) { throw "Rust compilation failed." }
    } finally {
        if ($null -eq $prevToolchain) {
            Remove-Item Env:RUSTUP_TOOLCHAIN -ErrorAction SilentlyContinue
        } else {
            $env:RUSTUP_TOOLCHAIN = $prevToolchain
        }
    }

    $builtExe = Join-Path $scriptRoot "ServiceTrayRs\target\$rustTarget\$profileDir\ServiceTrayRs.exe"
    if (-not (Test-Path $builtExe)) {
        throw "Expected Rust binary not found at $builtExe"
    }

    $rsOutDir = Join-Path $scriptRoot "build\rs-$arch"
    $rsConfigDir = Join-Path $rsOutDir "config"
    New-Item -ItemType Directory -Path $rsConfigDir -Force | Out-Null

    Copy-Item -Path $builtExe -Destination (Join-Path $rsOutDir "ServiceTrayRs.exe") -Force

    $iconSrc = Join-Path $scriptRoot "ServiceTrayRs\gear.ico"
    if (Test-Path $iconSrc) {
        Copy-Item -Path $iconSrc -Destination (Join-Path $rsOutDir "gear.ico") -Force
    }

    $defCfg = Join-Path $scriptRoot "ServiceTrayRs\config\services.default.yaml"
    if (Test-Path $defCfg) {
        Copy-Item -Path $defCfg -Destination (Join-Path $rsConfigDir "services.default.yaml") -Force
    }

    $userCfg = Join-Path $scriptRoot "ServiceTrayRs\config\services.yaml"
    if (Test-Path $userCfg) {
        Copy-Item -Path $userCfg -Destination (Join-Path $rsConfigDir "services.yaml") -Force
    }

    Write-Host "Successfully built: $rsOutDir\ServiceTrayRs.exe" -ForegroundColor Green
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

if ($Project -in @('Rust', 'All')) {
    Build-ServiceTrayRust -arch $targetArch -cfg $Config
}

# -------------------------------------------------------------------------
# Installation
# -------------------------------------------------------------------------
if ($Install) {
    $installScript = Join-Path $scriptRoot "install.ps1"
    if (-not (Test-Path $installScript)) {
        throw "install.ps1 not found at $installScript."
    }

    $installProj = if ($Project -eq 'All') { 'Cpp' } else { $Project }
    $installArgs = @{
        Project = $installProj
        Arch    = $targetArch
        Config  = $Config
        NoBuild = $true
    }
    if ($InstallDir) {
        $installArgs['InstallDir'] = $InstallDir
    }

    & $installScript @installArgs
}

Write-Host "`nBuild process complete." -ForegroundColor Cyan
