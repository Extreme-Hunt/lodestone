# Signs the draft of a release, so that Lodestone can update itself to it. Do
# this before publishing: without it people only get the Download button.
#
#   pwsh -File packaging\signing\sign-release.ps1 1.2.3
#
# Needs GitHub's tool (gh), the key of new-key.ps1, and its password. Windows keeps
# the password after the first time, encrypted for this user on this computer;
# delete password.txt next to the key to be asked again. Run it from
# the source code of that release, as you know it: GitHub's word for what it was
# built from isn't enough, because the signature protects against someone who
# got into GitHub.
#Requires -Version 7.4
param([Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

$repository = 'Extreme-Hunt/lodestone'
$tag = "v$Version"
$private = Join-Path $HOME 'lodestone-signing/update-key.pem'
$saved = Join-Path $HOME 'lodestone-signing/password.txt'
$public = Join-Path (Split-Path (Split-Path $PSScriptRoot)) 'assets/keys/lodestone-update.der'
$names = 'windows-x64.msi', 'windows-x64.zip', 'linux-amd64.deb', 'linux-x86_64.rpm', 'linux-x86_64.tar.gz',
    'linux-x86_64.AppImage', 'macos-universal.dmg', 'macos-arm64.dmg' |
    ForEach-Object { "lodestone-$Version-$_" }
$work = Join-Path ([IO.Path]::GetTempPath()) "lodestone-signing-$([Guid]::NewGuid().ToString('N'))"

$release = gh release view $tag --repo $repository --json "isDraft,targetCommitish" | ConvertFrom-Json
if (-not $release.isDraft) { throw "$tag is public already. Sign a release before publishing it." }
$root = Split-Path (Split-Path $PSScriptRoot)
$commit = git -C $root rev-parse HEAD
if (git -C $root status --porcelain) { throw "$root has changes that aren't committed." }
if ($release.targetCommitish -ne $commit) {
    throw "The draft is built from $($release.targetCommitish), but this folder has $commit."
}
$before = git -C $root describe --tags --abbrev=0 "$commit^"
Write-Host "Changes since ${before}:"
git -C $root --no-pager log --format='  %h %s' "$before..$commit"
if ((Read-Host "`nDo you know these changes, and do you want to release them? (yes/no)") -ne 'yes') { throw 'Not signed.' }
New-Item -ItemType Directory $work | Out-Null
try {
    Write-Host "Downloading the draft of $Version..."
    gh release download $tag --repo $repository --dir $work
    $files = foreach ($name in $names) {
        $file = Join-Path $work $name
        # That GitHub built it from the source code, and nobody changed it since.
        gh attestation verify $file --repo $repository --source-digest $commit `
            --signer-workflow "$repository/.github/workflows/release.yml" --deny-self-hosted-runners | Out-Null
        Write-Host "ok    GitHub built $name"
        [ordered]@{
            name   = $name
            size   = (Get-Item $file).Length
            sha256 = (Get-FileHash $file -Algorithm SHA256).Hash.ToLowerInvariant()
        }
    }
    $list = [ordered]@{ version = $Version; files = @($files) } | ConvertTo-Json -Depth 3 -Compress
    $bytes = [Text.Encoding]::UTF8.GetBytes($list)

    $key = [Security.Cryptography.RSA]::Create()
    # Unreadable for another user or on another computer: then it asks again.
    $password = if ($IsWindows -and (Test-Path $saved)) {
        try { Get-Content $saved -Raw | ConvertTo-SecureString } catch { }
    }
    while ($true) {
        $asked = -not $password
        if ($asked) { $password = Read-Host "`nPassword of the signing key" -AsSecureString }
        if (-not $password.Length) { $password = $null; continue }
        try {
            $plain = (ConvertFrom-SecureString $password -AsPlainText).ToCharArray()
            $key.ImportFromEncryptedPem([IO.File]::ReadAllText($private), $plain)
            break
        }
        catch [Security.Cryptography.CryptographicException] {
            Write-Host "$(if ($asked) { 'That' } else { 'The saved one' }) is not the password."
            $password = $null
        }
    }
    # Only Windows encrypts it.
    if ($asked -and $IsWindows) {
        ConvertFrom-SecureString $password | Set-Content $saved -NoNewline
        Write-Host 'Windows keeps the password for the next time, encrypted.'
    }
    $signature = $key.SignData($bytes, 'SHA256', [Security.Cryptography.RSASignaturePadding]::Pkcs1)

    # With the key that is in Lodestone.
    $check = [Security.Cryptography.RSA]::Create()
    $check.ImportSubjectPublicKeyInfo([IO.File]::ReadAllBytes($public), [ref]$null)
    if (-not $check.VerifyData($bytes, $signature, 'SHA256', [Security.Cryptography.RSASignaturePadding]::Pkcs1)) {
        throw "This key doesn't belong to the one in Lodestone."
    }
    $signed = Join-Path $work "lodestone-$Version-update.txt"
    [IO.File]::WriteAllText($signed, [Convert]::ToBase64String($signature) + "`n" + $list)
    gh release upload $tag $signed --repo $repository --clobber
    Write-Host "`nSigned. Lodestone can update itself to $Version once the draft is published."
}
finally { Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue }
