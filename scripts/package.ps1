# Builds dist/: installer, portable zip and checksums. Needs Inno Setup 6 and vendor/libmpv-2.dll.
# -Sign takes the thumbprint of a code signing certificate in the user's store (Authenticode), see
# docs/RELEASING.md. Without it the files stay unsigned, as they are today.
param([string]$Exe = "target\release\GStream.exe", [string]$Sign = $env:GSTREAM_SIGN_THUMBPRINT)
$ErrorActionPreference = "Stop"
Set-Location (Split-Path $PSScriptRoot)
$version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
foreach ($f in $Exe, "vendor\libmpv-2.dll") { if (-not (Test-Path $f)) { throw "$f is missing" } }

function Add-Signature([string]$File) {
    if (-not $Sign) { return }
    $tool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" -EA 0 | Sort-Object FullName | Select-Object -Last 1
    if (-not $tool) { throw "signtool.exe is missing, it is part of the Windows SDK" }
    & $tool.FullName sign /sha1 $Sign /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 /d GStream $File
    if ($LASTEXITCODE) { throw "signing $File failed" }
}

$stage = "target\package\GStream"
if (Test-Path target\package) { Remove-Item target\package -Recurse -Force }
New-Item -ItemType Directory -Force "$stage\licenses", dist | Out-Null
Copy-Item $Exe "$stage\GStream.exe"
Add-Signature "$stage\GStream.exe"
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
Add-Signature "dist\GStream-$version-setup-x64.exe"

$files = "GStream-$version-setup-x64.exe", "GStream-$version-portable-x64.zip"
$sums = $files | ForEach-Object { "$((Get-FileHash dist\$_ -Algorithm SHA256).Hash.ToLower())  $_" }
[IO.File]::WriteAllText("$PWD\dist\SHA256SUMS.txt", ($sums -join "`n") + "`n")
Get-ChildItem dist | ForEach-Object { "{0,-40} {1:N1} MB" -f $_.Name, ($_.Length / 1MB) }
