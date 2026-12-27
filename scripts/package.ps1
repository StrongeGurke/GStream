# Builds dist/: installer, portable zip and checksums. Needs Inno Setup 6 and vendor/libmpv-2.dll.
param([string]$Exe = "target\release\GStream.exe")
$ErrorActionPreference = "Stop"
Set-Location (Split-Path $PSScriptRoot)
$version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
foreach ($f in $Exe, "vendor\libmpv-2.dll") { if (-not (Test-Path $f)) { throw "$f is missing" } }

$stage = "target\package\GStream"
if (Test-Path target\package) { Remove-Item target\package -Recurse -Force }
New-Item -ItemType Directory -Force "$stage\licenses", dist | Out-Null
Copy-Item $Exe "$stage\GStream.exe"
Copy-Item vendor\libmpv-2.dll, LICENSE, THIRD_PARTY.md $stage
Copy-Item licenses\*.txt "$stage\licenses"
Copy-Item assets\fonts\OFL.txt "$stage\licenses\inter-ofl.txt"
python scripts\licenses.py "$stage\licenses\rust-crates.txt"
if ($LASTEXITCODE) { throw "license list failed" }

$zip = "dist\GStream-$version-portable-x64.zip"
if (Test-Path $zip) { Remove-Item $zip }
Compress-Archive $stage $zip

$iscc = "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe" |
  Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw "Inno Setup 6 is missing: winget install JRSoftware.InnoSetup" }
& $iscc /Qp "/DVersion=$version" installer\gstream.iss
if ($LASTEXITCODE) { throw "installer failed" }

$files = "GStream-$version-setup-x64.exe", "GStream-$version-portable-x64.zip"
$sums = $files | ForEach-Object { "$((Get-FileHash dist\$_ -Algorithm SHA256).Hash.ToLower())  $_" }
[IO.File]::WriteAllText("$PWD\dist\SHA256SUMS.txt", ($sums -join "`n") + "`n")
Get-ChildItem dist | ForEach-Object { "{0,-40} {1:N1} MB" -f $_.Name, ($_.Length / 1MB) }
