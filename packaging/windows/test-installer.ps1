# Installs, updates and removes the Windows installer for real, under another
# name and in another folder, so your own Lodestone isn't touched. Then it opens and
# updates the portable one.
#
#   powershell -ExecutionPolicy Bypass -File packaging\windows\test-installer.ps1
$ErrorActionPreference = 'Stop'

$name = 'Lodestone Installer Test'
$code = '4C0B8C0E-6B0E-4B0B-9C55-2C2A3C7E11D7'
$folder = Join-Path $env:LOCALAPPDATA "Programs\$name"
$exe = Join-Path $folder 'Lodestone.exe'
$shortcut = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\$name.lnk"
$key = "HKCU:\Software\$name"
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$work = Join-Path ([IO.Path]::GetTempPath()) "lodestone-installer-$([Guid]::NewGuid().ToString('N'))"
$shell = (Get-Process -Id $PID).Path
$failed = $false

function Test-That($what, $ok) {
    if ($ok) { Write-Host "ok    $what" } else { Write-Host "WRONG $what" -ForegroundColor Red; $script:failed = $true }
}
function New-Installer($version) {
    $out = Join-Path $work "$version.msi"
    & $shell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'package.ps1') `
        -Name $name -UpgradeCode $code -Version $version -Out $out | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "Building installer $version failed." }
    $out
}
function Invoke-Installer($arguments) {
    $run = Start-Process msiexec.exe -ArgumentList "$arguments /qn /norestart /l*v `"$work\msi.log`"" -PassThru -Wait
    $run.ExitCode
}
function Close-Lodestone($process) {
    if (-not $process) { return }
    $null = $process.CloseMainWindow()
    if (-not $process.WaitForExit(10000)) { $process.Kill(); $process.WaitForExit() }
}
# Returns the Lodestone that opens afterwards.
function Update-Itself($open, $installer, $hash, $exe = $script:exe) {
    $copy = Join-Path $work 'lodestone-update.exe'
    Copy-Item $exe $copy -Force
    Copy-Item (Join-Path (Split-Path $exe) 'WebView2Loader.dll') $work -Force
    $start = New-Object Diagnostics.ProcessStartInfo $copy
    $start.UseShellExecute = $false
    $start.EnvironmentVariables['LOCALAPPDATA'] = $work
    $start.Arguments = "--finish-update $($open.Id) `"$exe`" `"$installer`" $hash 0.0.2"
    $helper = [Diagnostics.Process]::Start($start)
    Start-Sleep 1
    if ($helper.HasExited) { Write-Host 'WRONG it did not wait' -ForegroundColor Red; $script:failed = $true }
    Close-Lodestone $open
    if (-not $helper.WaitForExit(120000)) { $helper.Kill(); return }
    Start-Sleep 5
    Get-Process Lodestone -ErrorAction SilentlyContinue | Where-Object Path -eq $exe | Select-Object -First 1
}
function Get-Installed {
    # Windows keeps 64-bit programs of one user in the list of the whole computer.
    $lists = 'HKCU:', 'HKLM:' | ForEach-Object { "$_\Software\Microsoft\Windows\CurrentVersion\Uninstall\*" }
    @(Get-ItemProperty $lists -ErrorAction SilentlyContinue |
        Where-Object { $_.PSObject.Properties['DisplayName'] -and $_.DisplayName -eq $name })
}
function Test-Starts {
    [bool](Get-ItemProperty $run -ErrorAction SilentlyContinue).PSObject.Properties[$name]
}
function Test-Clean {
    -not ((Test-Path $folder) -or (Test-Path $shortcut) -or (Test-Path $key) -or (Get-Installed) -or (Test-Starts))
}

if (-not (Test-Clean)) { throw "Something of '$name' is still here from an earlier run. Remove it first." }
# The installer refuses to run then, also this one.
if (Get-Process Lodestone -ErrorAction SilentlyContinue) { throw 'Close Lodestone first.' }
New-Item -ItemType Directory $work | Out-Null
try {
    $old = New-Installer '0.0.1'
    $new = New-Installer '0.0.2'
    $built = Join-Path (Split-Path (Split-Path $PSScriptRoot)) 'target\installer\Lodestone.exe'
    if ($env:CARGO_TARGET_DIR) { $built = Join-Path $env:CARGO_TARGET_DIR 'installer\Lodestone.exe' }
    $right = (Get-FileHash $built).Hash

    # As scripts\install-windows.ps1 leaves it, with another build of the same version.
    New-Item -ItemType Directory $folder | Out-Null
    Copy-Item $built $exe
    $bytes = [IO.File]::ReadAllBytes($exe)
    [IO.File]::WriteAllBytes($exe, $bytes + [byte[]](1, 2, 3))

    Test-That 'installs without an administrator' ((Invoke-Installer "/i `"$old`"") -eq 0)
    Test-That 'replaces what the script had installed' ((Get-FileHash $exe).Hash -eq $right)
    Test-That 'all files are there' ((Test-Path "$folder\WebView2Loader.dll") -and (Test-Path "$folder\Licences.html"))
    $link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
    Test-That 'the Start menu entry opens it' ((Test-Path $shortcut) -and $link.TargetPath -eq $exe)
    Test-That 'install-windows.ps1 can see it' ((Get-ItemProperty $key).InstallDir -eq "$folder\")
    Test-That 'listed once, as 0.0.1' ("$((Get-Installed).DisplayVersion)" -eq '0.0.1')

    # With its own folder, so your accounts aren't touched.
    $start = New-Object Diagnostics.ProcessStartInfo $exe
    $start.UseShellExecute = $false
    $start.EnvironmentVariables['LOCALAPPDATA'] = $work
    $open = [Diagnostics.Process]::Start($start)
    Start-Sleep 4
    Test-That 'refuses while Lodestone is open' (-not $open.HasExited -and (Invoke-Installer "/i `"$new`"") -eq 1603)

    # As the setting in Lodestone does.
    Set-ItemProperty $run -Name $name -Value "`"$exe`""
    # As Lodestone does it itself: a copy waits until it has closed. First with another hash.
    $wrong = Update-Itself $open $new ('0' * 64)
    $said = Get-Content (Join-Path $work 'Lodestone\log.txt') -Raw -ErrorAction SilentlyContinue
    Test-That 'refuses a changed installer' ("$((Get-Installed).DisplayVersion)" -eq '0.0.1')
    Test-That 'opens again and tells why' ($wrong -and "$said" -like '*changed after its download*')
    # As of another user of this PC.
    New-Item -ItemType Directory "$work\other" | Out-Null
    Copy-Item "$folder\*" "$work\other"
    $start.FileName = "$work\other\Lodestone.exe"
    $start.EnvironmentVariables['LOCALAPPDATA'] = "$work\other"
    $other = [Diagnostics.Process]::Start($start)
    $start.EnvironmentVariables['LOCALAPPDATA'] = $work
    Start-Sleep 4
    $updated = Update-Itself $wrong $new (Get-FileHash $new).Hash.ToLowerInvariant()
    Test-That 'updates itself and opens again, also while another Lodestone is open' (
        $updated -and -not $other.HasExited -and "$((Get-Installed).DisplayVersion)" -eq '0.0.2')
    Close-Lodestone $other
    Close-Lodestone $updated
    Test-That 'listed once, as 0.0.2' ("$((Get-Installed).DisplayVersion)" -eq '0.0.2')
    Test-That 'still starts with Windows' (Test-Starts)
    Test-That 'works after the update' ((Get-FileHash $exe).Hash -eq $right)
    Test-That 'refuses an older version' ((Invoke-Installer "/i `"$old`"") -eq 1603)
    Test-That 'and leaves the newer one' ("$((Get-Installed).DisplayVersion)" -eq '0.0.2' -and (Test-Path $exe))

    Test-That 'removes' ((Invoke-Installer "/x `"$new`"") -eq 0)
    Test-That 'and leaves nothing behind' (Test-Clean)

    $zip = Join-Path $work '0.0.2.zip'
    Expand-Archive $zip "$work\portable"
    $portable = "$work\portable\Lodestone\Lodestone.exe"
    $all = @(Get-ChildItem "$work\portable" -Recurse -File).Count
    Test-That 'the .zip has all files' ($all -eq 5 -and (Get-FileHash $portable).Hash -eq $right)
    # So that an update has something to replace.
    [IO.File]::WriteAllBytes($portable, $bytes + [byte[]](1, 2, 3))
    $start.FileName = $portable
    $open = [Diagnostics.Process]::Start($start)
    Start-Sleep 4
    Test-That 'the portable one opens' (-not $open.HasExited)
    Remove-Item (Join-Path $work 'Lodestone\log.txt') -ErrorAction SilentlyContinue
    $wrong = Update-Itself $open $zip ('0' * 64) $portable
    $said = Get-Content (Join-Path $work 'Lodestone\log.txt') -Raw -ErrorAction SilentlyContinue
    Test-That 'it refuses a changed .zip and tells why' ($wrong -and "$said" -like '*changed after its download*' -and
        (Get-FileHash $portable).Hash -ne $right)
    $updated = Update-Itself $wrong $zip (Get-FileHash $zip).Hash.ToLowerInvariant() $portable
    Test-That 'it updates itself and opens again' ($updated -and (Get-FileHash $portable).Hash -eq $right)
    Test-That 'and keeps only its own files' (@(Get-ChildItem "$work\portable" -Recurse -File).Count -eq $all)
    Close-Lodestone $updated
    Test-That 'and installs nothing' (Test-Clean)
}
finally {
    foreach ($entry in Get-Installed) { $null = Invoke-Installer "/x $($entry.PSChildName)" }
    Remove-ItemProperty $run -Name $name -ErrorAction SilentlyContinue
    Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
}
if ($failed) { exit 1 }
