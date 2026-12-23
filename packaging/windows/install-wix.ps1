# Installs WiX 5.0.2 for release.yml, from downloads checked against the hashes
# below. By hand it's easier with the commands at the top of package.ps1.
#
#   packaging\windows\install-wix.ps1 -ToolPath <folder>
#
# It stays at 5.0.2: later versions have other licence terms.
param([Parameter(Mandatory)][string]$ToolPath)
$ErrorActionPreference = 'Stop'

$version = '5.0.2'
$hashes = [ordered]@{
    'wix'                    = 'f30ef0c74e2a986126539c5780be93ac24e8136eaf723b1937b26272703ae173'
    'wixtoolset.ui.wixext'   = '5ef2c707614b9f70b6bbadd2d4abcb4124efee215e9b16bfbc80113079a604c7'
    'wixtoolset.util.wixext' = 'dda1cc1b4d3b2305b1246f167c6af6fcded5000be84b3bbff3dda4f442bf4740'
}
$work = Join-Path ([IO.Path]::GetTempPath()) "lodestone-wix-$([Guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory $work | Out-Null
try {
    foreach ($id in $hashes.Keys) {
        $file = Join-Path $work "$id.$version.nupkg"
        Invoke-WebRequest "https://api.nuget.org/v3-flatcontainer/$id/$version/$id.$version.nupkg" -OutFile $file -UseBasicParsing
        if ((Get-FileHash $file).Hash -ne $hashes[$id]) { throw "$id isn't the file that was checked." }
    }
    # The checked files are the only source. "wix extension" reads this from the current folder.
    $config = Join-Path $work 'nuget.config'
    "<configuration><packageSources><clear /><add key=`"checked`" value=`"$work`" /></packageSources></configuration>" |
        Set-Content $config -Encoding UTF8
    dotnet tool install wix --version $version --tool-path $ToolPath --configfile $config
    if ($LASTEXITCODE -ne 0) { throw 'Installing WiX failed.' }
    Push-Location $work
    try {
        foreach ($name in 'UI', 'Util') {
            & (Join-Path $ToolPath 'wix.exe') extension add -g "WixToolset.$name.wixext/$version"
            if ($LASTEXITCODE -ne 0) { throw "Installing the WiX extension $name failed." }
        }
    }
    finally { Pop-Location }
}
finally { Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue }
