# Builds the Windows installer: dist\lodestone-<version>-windows-x64.msi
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

$toolchain = 'stable-x86_64-pc-windows-gnu'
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
    $env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$HOME=~"
    try { cargo "+$toolchain" build --release --locked }
    finally { $env:CARGO_ENCODED_RUSTFLAGS = $before }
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
    cargo about generate --locked --fail -c packaging\licences\about.toml -o $licences packaging\licences\page.hbs
    if ($LASTEXITCODE -ne 0) { Stop-WithMessage 'Collecting the licences failed.' }
    $utf8 = New-Object Text.UTF8Encoding $false
    $text = [IO.File]::ReadAllText($licences, $utf8)
    # What cargo-about can't find: files inside a crate or the program with a licence of their own.
    foreach ($file in 'LICENSE', 'assets\fonts\Cabin-OFL.txt', 'assets\fonts\Cinzel-OFL.txt', 'packaging\licences\Hack.txt',
        'packaging\licences\EmojiIcons.txt', 'packaging\licences\WebView2Loader.txt') {
        $mark = '@' + ([IO.Path]::GetFileNameWithoutExtension($file) -replace '-OFL').ToUpper() + '@'
        if (-not $text.Contains($mark)) { Stop-WithMessage "page.hbs has no $mark." }
        $licence = [IO.File]::ReadAllText((Join-Path $root $file), $utf8)
        $text = $text.Replace($mark, [Net.WebUtility]::HtmlEncode($licence))
    }
    [IO.File]::WriteAllText($licences, $text, $utf8)

    wix build packaging\windows\lodestone.wxs -arch x64 -pdbtype none `
        -ext WixToolset.UI.wixext/5.0.2 -ext WixToolset.Util.wixext/5.0.2 `
        -d "Name=$Name" -d "UpgradeCode=$UpgradeCode" -d "Version=$Version" -d "Root=$root" -d "Files=$files" `
        -o $Out
    if ($LASTEXITCODE -ne 0) { Stop-WithMessage 'Building the installer failed.' }
}
finally { Pop-Location }

Write-Host "Built $Out"
