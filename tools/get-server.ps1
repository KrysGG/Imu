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

# A trimmed Java runtime Imu ships, so users need no Java install. Built with jlink from the JDK 21
# on PATH. Modules: everything `jdeps --print-module-deps` finds in the jar, plus what extensions
# load at run time (TLS crypto, CJK charsets, locale date formats, XML). Delete server\jre to rebuild.
# The installer puts it at runtime\jre, not beside the jar: run from here, the server can't start.
$jre = Join-Path $dir "jre"
$modules = "java.base,java.desktop,java.instrument,java.naming,java.net.http,java.prefs,java.rmi," +
    "java.scripting,java.security.jgss,java.sql,java.xml,java.management,jdk.attach,jdk.jfr," +
    "jdk.management,jdk.net,jdk.unsupported,jdk.xml.dom,jdk.crypto.ec,jdk.crypto.cryptoki," +
    "jdk.charsets,jdk.localedata,jdk.zipfs,jdk.javadoc,jdk.jdi,jdk.internal.vm.ci"
if (-not (Test-Path (Join-Path $jre "bin\java.exe"))) {
    $v = (cmd /c "jlink --version 2>&1" | Out-String).Trim()
    if ($v -notmatch '^21\.') { throw "Building the bundled runtime needs JDK 21 on PATH (found: $v)" }
    Write-Host "Building the bundled Java runtime ..."
    & jlink --add-modules $modules --strip-debug --no-header-files --no-man-pages --compress=zip-6 --output $jre
    if ($LASTEXITCODE -ne 0) { throw "jlink failed" }
}
Write-Host "OK: $jre"
