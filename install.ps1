# Installs the newest GStream release for the current user, without administrator rights:
#   irm https://raw.githubusercontent.com/StrongeGurke/GStream/main/install.ps1 | iex
# It downloads the setup from GitHub, compares its checksum and runs it.
& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue' # Windows PowerShell downloads far slower with it.
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor 'Tls12'

    $from = 'https://github.com/StrongeGurke/GStream/releases/latest/download'
    $name = 'GStream-setup-x64.exe'
    $dir = Join-Path $env:TEMP ('GStream-install-' + [guid]::NewGuid())
    New-Item -ItemType Directory $dir | Out-Null
    try {
        $setup = Join-Path $dir $name
        $sums = Join-Path $dir 'SHA256SUMS.txt'
        Write-Host 'Downloading GStream...'
        Invoke-WebRequest "$from/SHA256SUMS.txt" -OutFile $sums -UseBasicParsing
        Invoke-WebRequest "$from/$name" -OutFile $setup -UseBasicParsing
        $line = Get-Content $sums | Where-Object { $_.EndsWith(" $name") }
        if (-not $line -or (Get-FileHash $setup -Algorithm SHA256).Hash -ne ($line -split ' ')[0]) {
            throw 'The download does not match its checksum. Nothing was installed.'
        }
        Write-Host 'Installing...'
        $done = Start-Process $setup '/SILENT', '/NORESTART' -Wait -PassThru
        if ($done.ExitCode -ne 0) { throw "The setup ended with code $($done.ExitCode)." }
        $app = Join-Path $env:LOCALAPPDATA 'Programs\GStream\GStream.exe'
        if (Test-Path $app) { Start-Process $app }
        Write-Host 'GStream is installed.'
    }
    finally {
        Remove-Item $dir -Recurse -Force -ErrorAction SilentlyContinue
    }
}
