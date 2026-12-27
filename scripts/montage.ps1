# Tiles screenshots into one image: montage.ps1 out.png a.png b.png …
param([string]$Out, [Parameter(ValueFromRemainingArguments)][string[]]$In)
Add-Type -AssemblyName System.Drawing
$w = 960; $h = 600; $cols = 2; $rows = [Math]::Ceiling($In.Count / $cols)
$b = New-Object Drawing.Bitmap ($w * $cols), ($h * $rows)
$g = [Drawing.Graphics]::FromImage($b); $g.InterpolationMode = 'HighQualityBicubic'
for ($i = 0; $i -lt $In.Count; $i++) {
    $img = [Drawing.Image]::FromFile($In[$i]); $k = [Math]::Min($w / $img.Width, $h / $img.Height)
    $g.DrawImage($img, ($i % $cols) * $w, [Math]::Floor($i / $cols) * $h, [int]($img.Width * $k), [int]($img.Height * $k)); $img.Dispose()
}
$b.Save($Out)
