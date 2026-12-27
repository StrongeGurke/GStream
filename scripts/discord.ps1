# Stands in for the Discord app: answers on a named pipe and writes down what it is told.
#   powershell -File scripts/discord.ps1 [-Log file] [-Refuse]
# Start GStream (debug build) with GSTREAM_DISCORD_PIPE=gstream-mock, so nothing reaches the real one.
param([string]$Name = 'gstream-mock', [string]$Log = 'target/discord.log', [switch]$Refuse)
$Log = [IO.Path]::GetFullPath([IO.Path]::Combine((Get-Location).Path, $Log))
function Write-Line($text) { [IO.File]::AppendAllText($Log, "$(Get-Date -Format HH:mm:ss.f) $text`n") }
function Read-Exact($pipe, $n) {
    $b = New-Object byte[] $n; $at = 0
    while ($at -lt $n) { $r = $pipe.Read($b, $at, $n - $at); if ($r -le 0) { return $null }; $at += $r }
    , $b
}
function Send-Frame($pipe, $op, $json) {
    $body = [Text.Encoding]::UTF8.GetBytes($json)
    $f = [BitConverter]::GetBytes([int]$op) + [BitConverter]::GetBytes([int]$body.Length) + $body
    $pipe.Write($f, 0, $f.Length); $pipe.Flush()
}
while ($true) {
    $pipe = New-Object IO.Pipes.NamedPipeServerStream("$Name-0", 'InOut', 1, 'Byte', 'Asynchronous')
    $pipe.WaitForConnection(); Write-Line 'connected'
    try {
        while ($head = Read-Exact $pipe 8) {
            $op = [BitConverter]::ToInt32($head, 0); $size = [BitConverter]::ToInt32($head, 4)
            $text = [Text.Encoding]::UTF8.GetString((Read-Exact $pipe $size)); Write-Line "$op $text"
            if ($op -eq 0 -and $Refuse) { Send-Frame $pipe 2 '{"code":4000,"message":"Invalid Client ID"}'; break }
            if ($op -eq 0) { Send-Frame $pipe 1 '{"cmd":"DISPATCH","evt":"READY","data":{"v":1}}' }
            if ($op -eq 1) { Send-Frame $pipe 1 ('{"cmd":"SET_ACTIVITY","evt":null,"nonce":"' + ($text | ConvertFrom-Json).nonce + '"}') }
        }
    } catch { Write-Line "error $_" }
    Write-Line 'gone'; $pipe.Dispose()
}
