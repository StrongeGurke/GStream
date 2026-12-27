# Resource use of a running debug GStream: perf.ps1 -Name idle -Dir target\drive [-Seconds 10]
param([string]$Name = "now", [string]$Dir = "target\drive", [int]$Seconds = 10)
$id = [int](Get-Content "$Dir\pid"); $p = Get-Process -Id $id; $f = "$Dir\frames"
$frames = { if (Test-Path $f) { [int64](Get-Content $f) } else { 0 } }
$cpu = $p.TotalProcessorTime.TotalSeconds; $n = & $frames; $t = Get-Date
$gpu = 0; $rounds = [math]::Max(1, [int]($Seconds / 2) - 1)
$s = Get-Counter "\GPU Engine(pid_$($id)_*)\Utilization Percentage" -SampleInterval 2 -MaxSamples $rounds -EA SilentlyContinue
foreach ($x in $s) { $gpu += ($x.CounterSamples | Where-Object { $_.Path -match "engtype_(3D|VideoDecode|VideoProcessing|Copy)" } | Measure-Object CookedValue -Sum).Sum }
$p.Refresh(); $d = ((Get-Date) - $t).TotalSeconds
$mem = (Get-Counter "\GPU Process Memory(pid_$($id)_*)\Dedicated Usage" -EA SilentlyContinue).CounterSamples | Measure-Object CookedValue -Sum
"{0,-22} cpu {1,5:N2}%  gpu {2,5:N1}%  fps {3,5:N1}  ram {4,4:N0} MB  private {5,4:N0} MB  vram {6,4:N0} MB  threads {7}" -f $Name, (($p.TotalProcessorTime.TotalSeconds - $cpu) / $d * 100), ($gpu / $rounds), (((& $frames) - $n) / $d), ($p.WorkingSet64 / 1MB), ($p.PrivateMemorySize64 / 1MB), ($mem.Sum / 1MB), $p.Threads.Count
