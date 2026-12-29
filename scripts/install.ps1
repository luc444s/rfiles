# One-run installer for rfiles on Windows (and cross-platform PowerShell).
# Detects Windows (win32), or Linux Wayland/X11 when run with PowerShell on Linux.
param(
    [ValidateSet("wayland", "x11", "win32")]
    [string]$Backend,
    [switch]$DryRun
)

$ErrorActionPreference = "Stop"

function Fail([string]$Message, [int]$Code = 1) {
    [Console]::Error.WriteLine("install: $Message")
    exit $Code
}

$RepoDir = Split-Path -Parent $PSScriptRoot

$IsWin = $true
if (Get-Variable -Name IsWindows -ErrorAction SilentlyContinue) {
    $IsWin = $IsWindows
}

if ($IsWin) {
    $OsName = "windows"
    if (-not $Backend) { $Backend = "win32" }
    elseif ($Backend -ne "win32") { Fail "backend '$Backend' is not valid on Windows (use win32)" 2 }
} else {
    $OsName = "linux"
    if (-not $Backend) {
        if ($env:WAYLAND_DISPLAY -or $env:XDG_SESSION_TYPE -eq "wayland") {
            $Backend = "wayland"
        } elseif ($env:DISPLAY -or $env:XDG_SESSION_TYPE -eq "x11") {
            $Backend = "x11"
        } else {
            Fail "could not detect a Wayland or X11 session; set WAYLAND_DISPLAY/DISPLAY or pass -Backend wayland|x11"
        }
    }
    if ($Backend -notin @("wayland", "x11")) {
        Fail "backend '$Backend' is not valid on Linux" 2
    }
}

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Fail "cargo was not found. Install Rust from https://rustup.rs and rerun."
}

$CargoArgs = @("install", "--path", $RepoDir, "--locked", "--force")
if ($Backend -eq "x11") {
    $CargoArgs += @("--no-default-features", "--features", "x11")
} elseif ($Backend -eq "win32") {
    $CargoArgs += @("--no-default-features", "--features", "win32")
}

Write-Host "install: detected OS=$OsName backend=$Backend"
if ($DryRun) {
    Write-Host ("install: cargo " + ($CargoArgs -join " "))
    exit 0
}

& cargo @CargoArgs
if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
}

$BinDir = if ($env:CARGO_INSTALL_ROOT) {
    Join-Path $env:CARGO_INSTALL_ROOT "bin"
} elseif ($env:CARGO_HOME) {
    Join-Path $env:CARGO_HOME "bin"
} else {
    Join-Path $HOME ".cargo/bin"
}
$Bin = Join-Path $BinDir "rfiles"
if ($IsWin) { $Bin += ".exe" }
if (Test-Path $Bin) {
    Write-Host "install: installed $Bin"
} else {
    Write-Host "install: cargo finished; check cargo's bin directory for rfiles"
}
