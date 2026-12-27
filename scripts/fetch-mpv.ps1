# Downloads the pinned libmpv build into vendor/ and checks its SHA-256.
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
$file = "mpv-dev-lgpl-x86_64-20261226-git-b7b815eabe.7z"
$hash = "9919897592937602b174658177b70ed88b73a6a713ea44fcf805cb611222b18c"
# Upstream removes old builds after a while, so this repository keeps a copy.
$urls = @(
  "https://github.com/zhongfly/mpv-winbuild/releases/download/2026-12-26-b7b815eabe/$file",
  "https://github.com/StrongeGurke/GStream/releases/download/deps/$file"
)
$vendor = Join-Path (Split-Path $PSScriptRoot) "vendor"
$dll = Join-Path $vendor "libmpv-2.dll"
if (Test-Path $dll) { "libmpv is already there: $dll"; exit 0 }
New-Item -ItemType Directory -Force $vendor | Out-Null
$archive = Join-Path $vendor $file
foreach ($url in $urls) {
  try { Invoke-WebRequest $url -OutFile $archive -UseBasicParsing; break } catch { Write-Warning "$url failed: $_" }
}
if (-not (Test-Path $archive)) { throw "libmpv could not be downloaded" }
if ((Get-FileHash $archive -Algorithm SHA256).Hash -ne $hash) {
  Remove-Item $archive
  throw "libmpv archive has the wrong checksum"
}
$7z = "$env:ProgramFiles\7-Zip\7z.exe"
if (Test-Path $7z) { & $7z e $archive "-o$vendor" libmpv-2.dll -y | Out-Null }
else { & "$env:SystemRoot\System32\tar.exe" -xf $archive -C $vendor libmpv-2.dll }
if (-not (Test-Path $dll)) { throw "libmpv-2.dll could not be unpacked" }
Remove-Item $archive
"libmpv is ready: $dll"
