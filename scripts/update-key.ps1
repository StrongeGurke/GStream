# Creates the key that signs releases, once. Every GStream accepts updates only with its signature.
#   ./scripts/update-key.ps1 -Backup D:\safe\gstream-update-key.pem
# Public half: assets/update.pub, to be committed. Private half: the repository secret UPDATE_KEY and
# the backup, which belongs into a password manager. If both are lost, installed versions can't update.
param([Parameter(Mandatory)][string]$Backup, [string]$Repo = "StrongeGurke/GStream")
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot
$public = "$root\assets\update.pub"
if ((Get-Content $public -Raw -ErrorAction SilentlyContinue) -match "\S") { throw "There is a key already. A new one would lock out everybody who has the old one." }
if (Test-Path $Backup) { throw "$Backup exists already" }
$Backup = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Backup)
if ($Backup.StartsWith("$root\", [StringComparison]::OrdinalIgnoreCase)) { throw "Keep the backup outside of the repository" }
$openssl = "$env:ProgramFiles\Git\usr\bin\openssl.exe", "$env:ProgramFiles\Git\mingw64\bin\openssl.exe" | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $openssl) { $openssl = (Get-Command openssl).Source }

& $openssl genpkey -algorithm ed25519 -out $Backup
if ($LASTEXITCODE) { throw "openssl failed" }
$der = [IO.Path]::GetTempFileName()
& $openssl pkey -in $Backup -pubout -outform DER -out $der
if ($LASTEXITCODE) { throw "openssl failed" }
$bytes = [IO.File]::ReadAllBytes($der); Remove-Item $der
$hex = -join ($bytes[-32..-1] | ForEach-Object { $_.ToString("x2") })
# From a file, so that the key is in no command line.
cmd /c "gh secret set UPDATE_KEY --repo $Repo < `"$Backup`""
if ($LASTEXITCODE) { Remove-Item $Backup; throw "gh could not store the secret" }
[IO.File]::WriteAllText($public, "$hex`n")
"Commit assets/update.pub, then move $Backup into your password manager."
