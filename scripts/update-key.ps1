# Puts the key that signs releases into the GitHub environment "release". See docs/RELEASING.md.
#   ./scripts/update-key.ps1 -Backup D:\safe\gstream-update-key.pem
# First run: creates the key, stores the private half in the backup and in the environment secret
# UPDATE_KEY, and the public half in assets/update.pub.
# With a backup that exists: uploads that key again, after a failed run or to restore the secret.
# The backup is never deleted or overwritten: if it is lost as well, installed versions can't update.
param([Parameter(Mandatory)][string]$Backup, [string]$Repo = "StrongeGurke/GStream")
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot
$public = "$root\assets\update.pub"
$known = "$(Get-Content $public -Raw -ErrorAction SilentlyContinue)".Trim()
$Backup = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Backup)
if ($Backup.StartsWith("$root\", [StringComparison]::OrdinalIgnoreCase)) { throw "Keep the backup outside of the repository" }
$restore = Test-Path -LiteralPath $Backup
if ($known -and -not $restore) { throw "There is a key already, give its backup. A new one would lock out everybody who has the old one." }

# Without the restriction, any branch could use the secret.
$setup = "Set up the environment first, see docs/RELEASING.md"
$environment = gh api "repos/$Repo/environments/release"
if ($LASTEXITCODE) { throw "The environment 'release' can't be read. $setup" }
if (-not ($environment | ConvertFrom-Json).deployment_branch_policy.custom_branch_policies) { throw "The environment 'release' is open to every branch and tag. $setup" }
$policies = gh api "repos/$Repo/environments/release/deployment-branch-policies"
if ($LASTEXITCODE) { throw "The deployment rules can't be read. $setup" }
$rules = @(($policies | ConvertFrom-Json).branch_policies | ForEach-Object { "$($_.type) $($_.name)" })
if ($rules.Count -ne 1 -or $rules[0] -cne "tag v*") { throw "The only deployment rule has to be the tag 'v*'. $setup" }

$openssl = "$env:ProgramFiles\Git\usr\bin\openssl.exe", "$env:ProgramFiles\Git\mingw64\bin\openssl.exe" | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $openssl) { $openssl = (Get-Command openssl).Source }
if (-not $restore) {
    & $openssl genpkey -algorithm ed25519 -out $Backup
    if ($LASTEXITCODE) { throw "openssl failed" }
}
$der = [IO.Path]::GetTempFileName()
try {
    & $openssl pkey -in $Backup -pubout -outform DER -out $der
    if ($LASTEXITCODE) { throw "openssl can't read $Backup, it is left as it is" }
    $bytes = [IO.File]::ReadAllBytes($der)
} finally { Remove-Item $der }
$hex = -join ($bytes[-32..-1] | ForEach-Object { $_.ToString("x2") })
if ($known -and $known -ne $hex) { throw "$Backup is not the key of assets/update.pub" }

# From a file, so that the key is in no command line.
cmd /c "gh secret set UPDATE_KEY --repo $Repo --env release < `"$Backup`""
if ($LASTEXITCODE) { throw "gh could not store the secret. The key is in $Backup, run this again with the same path." }
[IO.File]::WriteAllText($public, "$hex`n")
if ($known) { "The secret is restored." } else { "Commit assets/update.pub, then move $Backup into your password manager." }
