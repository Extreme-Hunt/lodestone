# Writes the page with the licences of everything in the program for one system,
# or for several together: -Target aarch64-apple-darwin, x86_64-apple-darwin
#
#   packaging/licences/collect.ps1 -Target x86_64-pc-windows-gnu -Out Licences.html
#
# Needs cargo-about: cargo install cargo-about --version 0.9.3 --locked --features cli
param(
    [Parameter(Mandatory)][string[]]$Target,
    [Parameter(Mandatory)][string]$Out
)
$ErrorActionPreference = 'Stop'

$root = Split-Path (Split-Path $PSScriptRoot)
$Out = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out)
Push-Location $root
try {
    $targets = $Target | ForEach-Object { '--target', $_ }
    cargo about generate --locked --fail @targets -c packaging/licences/about.toml -o $Out packaging/licences/page.hbs
    if ($LASTEXITCODE -ne 0) { throw 'Collecting the licences failed.' }
    $utf8 = New-Object Text.UTF8Encoding $false
    $text = [IO.File]::ReadAllText($Out, $utf8)
    # What cargo-about can't find: files inside a crate or the program with a licence of their own.
    $files = 'LICENSE', 'assets/fonts/NotoSans-OFL.txt', 'assets/fonts/Cinzel-OFL.txt',
    'assets/fonts/RuneScape-CC0.txt', 'packaging/licences/Hack.txt',
    'packaging/licences/EmojiIcons.txt', 'packaging/licences/Chromium.txt'
    if ($Target -like '*windows*') {
        $files += 'WebView2Loader', 'MinGW', 'WiX' | ForEach-Object { "packaging/licences/$_.txt" }
    }
    else { $text = $text -replace '(?s)<!-- Windows -->.*<!-- /Windows -->\s*' }
    foreach ($file in $files) {
        $mark = '@' + ([IO.Path]::GetFileNameWithoutExtension($file) -replace '-OFL|-CC0').ToUpper() + '@'
        if (-not $text.Contains($mark)) { throw "page.hbs has no $mark." }
        $licence = [IO.File]::ReadAllText((Join-Path $root $file), $utf8)
        $text = $text.Replace($mark, [Net.WebUtility]::HtmlEncode($licence))
    }
    # Rust brings a page of its own about what every program gets from it.
    $rust = Join-Path (rustc --print sysroot) 'share/doc/rust/COPYRIGHT-library.html'
    if ([IO.File]::ReadAllText($rust, $utf8) -notmatch '(?s)<body>\s*<h1>.*?</h1>(.*)</body>') { throw "$rust is another page now." }
    $text = $text.Replace('@RUST@', $Matches[1])
    if ($text -cmatch '<pre>@[A-Z0-9]+@</pre>') { throw "Nothing fills $($Matches[0])." }
    [IO.File]::WriteAllText($Out, $text, $utf8)
}
finally { Pop-Location }
