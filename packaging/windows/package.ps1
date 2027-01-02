# Builds the Windows downloads in dist: lodestone-<version>-windows-x64.msi, the
# installer, and the same in a .zip, which only has to be unpacked.
#
#   powershell -ExecutionPolicy Bypass -File packaging\windows\package.ps1
#
# Needs what scripts\install-windows.ps1 needs, and:
#   dotnet tool install --global wix --version 5.0.2
#   wix extension add -g WixToolset.UI.wixext/5.0.2 WixToolset.Util.wixext/5.0.2
#   cargo install cargo-about --locked --features cli
#
# -Name, -UpgradeCode and -Version are for packaging\windows\test-installer.ps1.
param(
    [string]$Name = 'Lodestone',
    [string]$UpgradeCode = 'DE3F9048-1D92-4C22-A315-1464F0014EA7',
    [string]$Version,
    [string]$Out
)
$ErrorActionPreference = 'Stop'

$toolchain = if ($env:RUSTUP_TOOLCHAIN) { $env:RUSTUP_TOOLCHAIN } else { 'stable-x86_64-pc-windows-gnu' }
$root = Split-Path (Split-Path $PSScriptRoot)
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
$files = Join-Path $target 'installer'

function Stop-WithMessage($text) {
    Write-Host "error: $text" -ForegroundColor Red
    exit 1
}

foreach ($tool in 'cargo', 'gcc', 'windres', 'wix', 'cargo-about') {
    if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) {
        Stop-WithMessage "$tool is not on PATH. See the top of this script."
    }
}

Push-Location $root
try {
    if (-not $Version) {
        $Version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
    }
    # Windows Installer compares three numbers.
    if ($Version -notmatch '^\d{1,3}\.\d{1,3}\.\d{1,5}$') { Stop-WithMessage "The version $Version isn't like 1.2.3." }
    if (-not $Out) { $Out = Join-Path $root "dist\lodestone-$Version-windows-x64.msi" }

    # Rust puts the paths of source files in the program, and with them your Windows user name.
    $before = $env:CARGO_ENCODED_RUSTFLAGS
    # So that Lodestone may replace itself by a newer installer (src\update.rs).
    $env:LODESTONE_PACKAGED = '1'
    $env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$HOME=~"
    try { cargo "+$toolchain" build --release --locked }
    finally {
        $env:CARGO_ENCODED_RUSTFLAGS = $before
        Remove-Item Env:LODESTONE_PACKAGED
    }
    if ($LASTEXITCODE -ne 0) { Stop-WithMessage 'The build failed.' }
    $program = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes((Join-Path $target 'release\lodestone.exe')))
    foreach ($path in $HOME, $HOME.Replace('\', '/')) {
        if ($program.IndexOf($path, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
            Stop-WithMessage "The program contains $path."
        }
    }

    New-Item -ItemType Directory -Force $files, (Split-Path $Out) | Out-Null
    Copy-Item (Join-Path $target 'release\lodestone.exe') (Join-Path $files 'Lodestone.exe') -Force
    Copy-Item (Join-Path $target 'release\WebView2Loader.dll') $files -Force

    $licences = Join-Path $files 'Licences.html'
    & (Join-Path $root 'packaging\licences\collect.ps1') -Target x86_64-pc-windows-gnu -Out $licences

    wix build packaging\windows\lodestone.wxs -arch x64 -pdbtype none `
        -ext WixToolset.UI.wixext/5.0.2 -ext WixToolset.Util.wixext/5.0.2 `
        -d "Name=$Name" -d "UpgradeCode=$UpgradeCode" -d "Version=$Version" -d "Root=$root" -d "Files=$files" `
        -o $Out
    if ($LASTEXITCODE -ne 0) { Stop-WithMessage 'Building the installer failed.' }

    # src\platform\windows\update.rs replaces these files. By Portable.txt it knows
    # that nobody installed them.
    Copy-Item LICENSE (Join-Path $files 'LICENSE.txt') -Force
    Set-Content (Join-Path $files 'Portable.txt') -Encoding utf8 -Value @(
        'This Lodestone does not need to be installed: open Lodestone.exe.'
        'Keep all files in this folder together, also this one: with it Lodestone can update itself.'
        ''
        'Your accounts and settings are not in this folder. They stay on this computer, for your Windows user only.'
        'If you let Lodestone start by itself, switch that off in Settings before you move or delete the folder.'
    )
    $zip = [IO.Path]::ChangeExtension([IO.Path]::GetFullPath($Out), 'zip')
    Remove-Item $zip -ErrorAction SilentlyContinue
    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    $archive = [IO.Compression.ZipFile]::Open($zip, 'Create')
    try {
        foreach ($name in 'Lodestone.exe', 'WebView2Loader.dll', 'Licences.html', 'LICENSE.txt', 'Portable.txt') {
            $null = [IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                $archive, (Join-Path $files $name), "Lodestone/$name", 'Optimal')
        }
    }
    finally { $archive.Dispose() }
}
finally { Pop-Location }

Write-Host "Built $Out and $zip"
