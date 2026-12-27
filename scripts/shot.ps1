param([int]$Id, [string]$Out, [int]$MoveX = -1, [int]$W, [int]$H2)
# Captures the GStream window from the screen, native video included.
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;using System.Runtime.InteropServices;
public class W{[DllImport("user32.dll")]public static extern bool SetProcessDPIAware();
[DllImport("user32.dll")]public static extern bool GetWindowRect(IntPtr h,out R r);
[DllImport("user32.dll")]public static extern bool ClientToScreen(IntPtr h,ref P p);
[DllImport("user32.dll")]public static extern bool SetWindowPos(IntPtr h,IntPtr a,int x,int y,int w,int e,uint f);
public struct P{public int X,Y;}
public struct R{public int L,T,Ri,B;}}
'@
[void][W]::SetProcessDPIAware()
$h = (Get-Process -Id $Id).MainWindowHandle
if ($h -eq [IntPtr]::Zero) { "no window"; exit 1 }
if ($MoveX -ge 0) { [void][W]::SetWindowPos($h, 0, $MoveX, 60, 0, 0, 0x15); exit }
if ($W) { [void][W]::SetWindowPos($h, 0, 0, 0, $W, $H2, 0x16); exit }
$r = New-Object W+R; [void][W]::GetWindowRect($h, [ref]$r)
$b = New-Object Drawing.Bitmap ($r.Ri - $r.L), ($r.B - $r.T)
$g = [Drawing.Graphics]::FromImage($b)
# On top for a moment, without taking the focus.
[void][W]::SetWindowPos($h, [IntPtr](-1), 0, 0, 0, 0, 0x53); Start-Sleep -Milliseconds 500
$g.CopyFromScreen($r.L, $r.T, 0, 0, $b.Size)
[void][W]::SetWindowPos($h, [IntPtr](-2), 0, 0, 0, 0, 0x53)
$b.Save($Out); "$($b.Width)x$($b.Height)"
# Where the content starts, for symbols.py.
$c = New-Object W+P; [void][W]::ClientToScreen($h, [ref]$c)
Set-Content "$Out.origin" "$($c.X - $r.L) $($c.Y - $r.T)"
