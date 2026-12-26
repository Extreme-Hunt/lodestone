# Signs the draft of a release, so that Lodestone can update itself to it. Do
# this before publishing: without it people only get the Download button.
#
#   pwsh -File packaging\signing\sign-release.ps1 1.2.3
#
# Needs GitHub's tool (gh), the key of new-key.ps1, and its password.
#Requires -Version 7
param([Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

$repository = 'Extreme-Hunt/lodestone'
$tag = "v$Version"
$private = Join-Path $HOME 'lodestone-signing/update-key.pem'
$public = Join-Path (Split-Path (Split-Path $PSScriptRoot)) 'assets/keys/lodestone-update.der'
$names = 'windows-x64.msi', 'linux-amd64.deb', 'linux-x86_64.tar.gz', 'macos-arm64.dmg' |
    ForEach-Object { "lodestone-$Version-$_" }
$work = Join-Path ([IO.Path]::GetTempPath()) "lodestone-signing-$([Guid]::NewGuid().ToString('N'))"

$release = gh release view $tag --repo $repository --json isDraft, targetCommitish | ConvertFrom-Json
if (-not $release.isDraft) { throw "$tag is public already. Sign a release before publishing it." }
New-Item -ItemType Directory $work | Out-Null
try {
    Write-Host "Downloading the draft of $Version..."
    gh release download $tag --repo $repository --dir $work
    $files = foreach ($name in $names) {
        $file = Join-Path $work $name
        # That GitHub built it from the source code, and nobody changed it since.
        gh attestation verify $file --repo $repository --source-digest $release.targetCommitish `
            --signer-workflow "$repository/.github/workflows/release.yml" | Out-Null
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
    while ($true) {
        $password = Read-Host "`nPassword of the signing key" -MaskInput
        try { $key.ImportFromEncryptedPem([IO.File]::ReadAllText($private), $password.ToCharArray()); break }
        catch [Security.Cryptography.CryptographicException] { Write-Host 'That is not the password.' }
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
