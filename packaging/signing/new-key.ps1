# Makes the key that signs updates of Lodestone. Once, and only by its maker.
#
#   pwsh -File packaging\signing\new-key.ps1
#
# The private part is protected with a password, and is in ~\lodestone-signing.
# docs/developing.md tells how to give it to GitHub. The public part goes into Lodestone, which refuses every
# update that isn't signed with this key. Without the key or its password no
# Lodestone can update itself any more, so keep a copy of the file elsewhere.
#Requires -Version 7
$ErrorActionPreference = 'Stop'

$private = Join-Path $HOME 'lodestone-signing/update-key.pem'
$public = Join-Path (Split-Path (Split-Path $PSScriptRoot)) 'assets/keys/lodestone-update.der'
if (Test-Path $private) { throw "There is a key already: $private" }

Write-Host "`nThis makes the key that signs updates of Lodestone."
Write-Host "Choose a password of at least 12 characters. GitHub needs it too; nobody can recover it.`n"
while ($true) {
    $password = Read-Host 'Password' -MaskInput
    if ($password.Length -lt 12) { Write-Host 'That is too short.'; continue }
    if ((Read-Host 'The same password again' -MaskInput) -ceq $password) { break }
    Write-Host 'Those were not the same.'
}

$key = [Security.Cryptography.RSA]::Create(4096)
$protection = [Security.Cryptography.PbeParameters]::new('Aes256Cbc', 'SHA256', 600000)
New-Item -ItemType Directory -Force (Split-Path $private) | Out-Null
[IO.File]::WriteAllText($private, $key.ExportEncryptedPkcs8PrivateKeyPem($password.ToCharArray(), $protection) + "`n")
# Only now is it certain that the password opens it.
$check = [Security.Cryptography.RSA]::Create()
$check.ImportFromEncryptedPem([IO.File]::ReadAllText($private), $password.ToCharArray())
[IO.File]::WriteAllBytes($public, $check.ExportSubjectPublicKeyInfo())

Write-Host "`nDone. The key is in $private"
Write-Host 'Copy that file to a USB stick, and keep the password somewhere else.'
