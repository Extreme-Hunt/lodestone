# Builds Lodestone and installs it for the current user. No administrator
# rights needed. Run it again to update.
#   scripts\install-windows.ps1              build and install
#   scripts\install-windows.ps1 -Uninstall   remove the program only
param([switch]$Uninstall)
$ErrorActionPreference = 'Stop'

$toolchain = 'stable-x86_64-pc-windows-gnu'
$dest = Join-Path $env:LOCALAPPDATA 'Programs\Lodestone'
$exe = Join-Path $dest 'Lodestone.exe'
$shortcut = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Lodestone.lnk'

function Stop-WithMessage($text) {
    Write-Host "error: $text" -ForegroundColor Red
    exit 1
}

if ((Get-ItemProperty 'HKCU:\Software\Lodestone' -ErrorAction SilentlyContinue).InstallDir) {
    Stop-WithMessage 'Lodestone was installed with its installer. Update it with a newer installer, or remove it under Settings, Apps.'
}
if (Get-Process -Name Lodestone -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }) {
    Stop-WithMessage 'Lodestone is open. Close it (also in the system tray) and run this again. Games may stay open.'
}

if ($Uninstall) {
    foreach ($path in $shortcut, $dest) {
        if (Test-Path $path) { Remove-Item $path -Recurse -Force }
    }
    # From "Start Lodestone when you sign in to your computer".
    $explorer = 'HKCU:\Software\Microsoft\Windows\CurrentVersion'
    foreach ($list in "$explorer\Run", "$explorer\Explorer\StartupApproved\Run") {
        Remove-ItemProperty $list -Name Lodestone -ErrorAction SilentlyContinue
    }
    Write-Host 'Lodestone is removed. These are kept; delete them yourself if you want to:'
    Write-Host "  logins, settings, games and Java:  $(Join-Path $env:LOCALAPPDATA 'Lodestone')"
    Write-Host "  what the games keep, also several GB: .runelite and hdos in $env:USERPROFILE,"
    Write-Host "    and $(Join-Path $env:ProgramData 'Jagex')"
    Write-Host "  RuneLite folders of version 0.5.0 and older: $(Join-Path $env:USERPROFILE 'Games\Jagex-Profiles')"
    Write-Host 'To sign out at Jagex too, remove the accounts in Lodestone before uninstalling.'
    exit 0
}

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Stop-WithMessage 'Rust is not installed. Get it from https://rustup.rs'
}
if (-not ((rustup toolchain list) -match "^$toolchain")) {
    Stop-WithMessage "The Rust GNU toolchain is missing. Run: rustup toolchain install $toolchain"
}
foreach ($tool in 'gcc', 'windres') {
    if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) {
        Stop-WithMessage "$tool is not on PATH. Install MSYS2 (https://www.msys2.org) with mingw-w64-x86_64-gcc and add its mingw64\bin folder to PATH."
    }
}
$webview = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
$runtime = "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\$webview", "HKCU:\Software\Microsoft\EdgeUpdate\Clients\$webview" |
    Where-Object { Test-Path $_ }
if (-not $runtime) {
    Write-Warning "Microsoft's WebView2 Runtime was not found. Signing in needs it: https://developer.microsoft.com/microsoft-edge/webview2"
}

$repo = Split-Path $PSScriptRoot
Push-Location $repo
try {
    cargo "+$toolchain" build --release --locked
    if ($LASTEXITCODE -ne 0) { Stop-WithMessage 'The build failed.' }
    $target = Resolve-Path $(if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' })
}
finally { Pop-Location }

New-Item -ItemType Directory -Force $dest | Out-Null
# The program doesn't start without this file; the build puts it there.
Copy-Item (Join-Path $target 'release\WebView2Loader.dll') $dest -Force
Copy-Item (Join-Path $target 'release\lodestone.exe') $exe -Force

New-Item -ItemType Directory -Force (Split-Path $shortcut) | Out-Null
$link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
$link.TargetPath = $exe
$link.WorkingDirectory = $dest
$link.Description = 'Launcher for your Jagex accounts'
$link.Save()

Write-Host "Installed $exe"
Write-Host 'Open Lodestone from the Start menu.'
