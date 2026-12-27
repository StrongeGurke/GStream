# Builds assets/icon.ico and assets/icon-256.png from assets/logo-mark.png.
Add-Type -AssemblyName System.Drawing
$assets = Join-Path $PSScriptRoot '..\assets'
$mark = [Drawing.Bitmap]::FromFile((Resolve-Path "$assets\logo-mark.png"))

# Bounds of the visible part.
$minX = $mark.Width; $minY = $mark.Height; $maxX = 0; $maxY = 0
for ($y = 0; $y -lt $mark.Height; $y += 4) {
    for ($x = 0; $x -lt $mark.Width; $x += 4) {
        if ($mark.GetPixel($x, $y).A -gt 24) {
            $minX = [Math]::Min($minX, $x); $maxX = [Math]::Max($maxX, $x)
            $minY = [Math]::Min($minY, $y); $maxY = [Math]::Max($maxY, $y)
        }
    }
}
$source = New-Object Drawing.Rectangle $minX, $minY, ($maxX - $minX), ($maxY - $minY)

function New-Icon([int]$size) {
    $b = New-Object Drawing.Bitmap $size, $size
    $g = [Drawing.Graphics]::FromImage($b)
    $g.SmoothingMode = 'AntiAlias'; $g.InterpolationMode = 'HighQualityBicubic'; $g.PixelOffsetMode = 'HighQuality'
    $d = $size * 0.44
    $path = New-Object Drawing.Drawing2D.GraphicsPath
    $path.AddArc(0, 0, $d, $d, 180, 90); $path.AddArc($size - $d, 0, $d, $d, 270, 90)
    $path.AddArc($size - $d, $size - $d, $d, $d, 0, 90); $path.AddArc(0, $size - $d, $d, $d, 90, 90)
    $path.CloseFigure()
    $g.FillPath([Drawing.Brushes]::Black, $path)
    $k = $size * 0.76 / [Math]::Max($source.Width, $source.Height)
    $w = $source.Width * $k; $h = $source.Height * $k
    $to = New-Object Drawing.Rectangle ([int](($size - $w) / 2)), ([int](($size - $h) / 2)), ([int]$w), ([int]$h)
    $g.DrawImage($mark, $to, $source, 'Pixel')
    $g.Dispose()
    $m = New-Object IO.MemoryStream
    $b.Save($m, [Drawing.Imaging.ImageFormat]::Png)
    , $m.ToArray()
}

$sizes = 16, 20, 24, 32, 40, 48, 64, 128, 256
$images = foreach ($s in $sizes) { , (New-Icon $s) }
[IO.File]::WriteAllBytes("$assets\icon-256.png", $images[-1])
$out = New-Object IO.BinaryWriter ([IO.File]::Create("$assets\icon.ico"))
$out.Write([uint16]0); $out.Write([uint16]1); $out.Write([uint16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $n = [byte]($sizes[$i] % 256)
    $out.Write($n); $out.Write($n); $out.Write([uint16]0); $out.Write([uint16]1); $out.Write([uint16]32)
    $out.Write([uint32]$images[$i].Length); $out.Write([uint32]$offset)
    $offset += $images[$i].Length
}
foreach ($i in $images) { $out.Write($i) }
$out.Close()
