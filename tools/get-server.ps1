# Downloads the Suwayomi-Server jar that Imu bundles and checks it against its pinned SHA-256.
# The jar (about 175 MB) is too big for the repository, so it is fetched instead.
# Usage: powershell -ExecutionPolicy Bypass -File tools\get-server.ps1
$ErrorActionPreference = "Stop"

$version = "v2.4.2373"
$name = "Suwayomi-Server-$version.jar"
$sha256 = "dd05d523cc785b7acf90c9feac0bc84c53d5fb3af5ab2a33653646e2076e5217"
$url = "https://github.com/Suwayomi/Suwayomi-Server/releases/download/$version/$name"

$dir = Join-Path $PSScriptRoot "..\server"
New-Item -ItemType Directory -Force $dir | Out-Null
$out = Join-Path $dir $name

if (-not (Test-Path $out)) {
    Write-Host "Downloading $name ..."
    Invoke-WebRequest $url -OutFile "$out.part" -UseBasicParsing
    Move-Item "$out.part" $out
}

$got = (Get-FileHash $out -Algorithm SHA256).Hash.ToLower()
if ($got -ne $sha256) {
    Remove-Item $out
    throw "Checksum mismatch for $name (got $got). The file was deleted; try again."
}
Write-Host "OK: $out"
