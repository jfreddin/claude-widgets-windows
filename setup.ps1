# Claude Widgets for Windows: one-command setup.
#
#   powershell -ExecutionPolicy Bypass -File .\setup.ps1
#
# 1. checks for Rust (cargo) and the C++ build tools
# 2. builds the host:          cargo build --release
# 3. installs the Claude skill: %USERPROFILE%\.claude\skills\windows-claude-widgets\SKILL.md
# 4. creates the Desktop shortcut "Claude Widgets.lnk"
# 5. starts the widgets
#
# Safe to run again (after a git pull, say): it stops the running host first, rebuilds,
# refreshes the skill and the shortcut, and starts the host again.
# Works in Windows PowerShell 5.1 (built into Windows 11) and PowerShell 7.

[CmdletBinding()]
param(
    # Where personal Claude skills live. Change only for testing.
    [string]$SkillsDir = (Join-Path $env:USERPROFILE ".claude\skills"),
    [switch]$NoShortcut,
    [switch]$NoLaunch
)

$ErrorActionPreference = "Stop"
$root = $PSScriptRoot
$exe = Join-Path $root "target\release\desk-widgets.exe"

function Step($text) { Write-Host ""; Write-Host "==> $text" -ForegroundColor Cyan }
function Done($text) { Write-Host "    $text" -ForegroundColor Green }
function Fail($lines) {
    Write-Host ""
    foreach ($l in $lines) { Write-Host $l -ForegroundColor Yellow }
    Write-Host ""
    exit 1
}

# ---- 1. Rust and the C++ build tools --------------------------------------------
Step "Checking for Rust"
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    # rustup puts cargo here; a terminal opened before the install doesn't have it on PATH yet.
    $cargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
    if (Test-Path (Join-Path $cargoBin "cargo.exe")) { $env:PATH = "$cargoBin;$env:PATH" }
}
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Fail @(
        "Rust is not installed. Install these two things, then open a NEW terminal and run setup again:",
        "",
        "  1. Visual Studio C++ Build Tools (the Rust compiler needs its linker):",
        "       winget install Microsoft.VisualStudio.2022.BuildTools --override `"--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended`"",
        "     or download 'Build Tools for Visual Studio' from https://visualstudio.microsoft.com/visual-cpp-build-tools/",
        "     and tick 'Desktop development with C++'.",
        "",
        "  2. Rust, through rustup:",
        "       winget install Rustlang.Rustup",
        "     or download rustup-init.exe from https://rustup.rs and accept the defaults.",
        "",
        "WebView2 is already part of Windows 11, so there is nothing else to install."
    )
}
Done ((& cargo --version) -join " ")

$webview2 = "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
if (-not (Test-Path $webview2)) {
    Write-Host "    Note: WebView2 Runtime not found in the registry. Windows 11 ships it; if widgets" -ForegroundColor Yellow
    Write-Host "    stay blank, install it from https://developer.microsoft.com/microsoft-edge/webview2/" -ForegroundColor Yellow
}

# ---- 2. Build ---------------------------------------------------------------------
# A running host locks the exe, so stop this clone's host before rebuilding.
$running = Get-Process desk-widgets -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -and ($_.Path -ieq $exe) }
if ($running) {
    Step "Stopping the running widgets host so it can be rebuilt"
    $running | Stop-Process -Force
    Start-Sleep -Milliseconds 800
}

Step "Building the widget host (the first build takes a few minutes)"
Push-Location $root
try {
    & cargo build --release
    $code = $LASTEXITCODE
} finally {
    Pop-Location
}
if ($code -ne 0 -or -not (Test-Path $exe)) {
    Fail @(
        "The build failed (see the errors above).",
        "If they mention 'link.exe' or 'linker', the Visual Studio C++ Build Tools are missing:",
        "  winget install Microsoft.VisualStudio.2022.BuildTools --override `"--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended`"",
        "then open a new terminal and run setup again."
    )
}
Done "Built $exe"

# ---- 3. Claude skill ------------------------------------------------------------
Step "Installing the Claude skill"
$template = Join-Path $root ".claude\skills\windows-claude-widgets\SKILL.md"
$skillDir = Join-Path $SkillsDir "windows-claude-widgets"
$skillFile = Join-Path $skillDir "SKILL.md"
$text = [IO.File]::ReadAllText($template)
$text = $text.Replace("{{PROJECT_DIR}}", $root)
$text = $text -replace "`r`n", "`n"          # LF, whatever git checked out
New-Item -ItemType Directory -Force -Path $skillDir | Out-Null
if (Test-Path $skillFile) {
    $old = [IO.File]::ReadAllText($skillFile)
    if ($old -ne $text) {
        Copy-Item $skillFile "$skillFile.bak" -Force
        Done "Saved your previous copy as SKILL.md.bak"
    }
}
[IO.File]::WriteAllText($skillFile, $text, (New-Object System.Text.UTF8Encoding($false)))
Done "Installed $skillFile"
Done "It points Claude at $root\widgets"

# ---- 4. Desktop shortcut ----------------------------------------------------------
if (-not $NoShortcut) {
    Step "Creating the Desktop shortcut"
    $p = Start-Process -FilePath $exe -ArgumentList "--create-shortcut" -WorkingDirectory $root -Wait -PassThru
    if ($p.ExitCode -eq 0) { Done "Claude Widgets.lnk is on your Desktop" }
    else { Write-Host "    Could not create the shortcut (exit $($p.ExitCode)); the tray menu has 'Add Desktop shortcut'." -ForegroundColor Yellow }
}

# ---- 5. Start ---------------------------------------------------------------------
if (-not $NoLaunch) {
    Step "Starting the widgets"
    # Detached: the host keeps running after this window closes. A second launch
    # only opens the Widget Manager in the running host.
    Start-Process -FilePath $exe -WorkingDirectory $root | Out-Null
    Done "Widgets are on your desktop. The tray icon (four tiles) opens the Widget Manager."
}

Write-Host ""
Write-Host "All set. Ask Claude for a new widget in any chat, e.g. 'Make me a desktop widget with a 25-minute focus timer'." -ForegroundColor Green
Write-Host ""
