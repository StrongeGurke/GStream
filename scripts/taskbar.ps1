param([string]$Out)
# Captures only GStream's own button in the Windows taskbar.
Add-Type -AssemblyName System.Drawing, UIAutomationClient, UIAutomationTypes
Add-Type 'using System.Runtime.InteropServices;public class D{[DllImport("user32.dll")]public static extern bool SetProcessDPIAware();}'
[void][D]::SetProcessDPIAware()
$A = [Windows.Automation.AutomationElement]
$bar = $A::RootElement.FindFirst('Children', (New-Object Windows.Automation.PropertyCondition($A::ClassNameProperty, 'Shell_TrayWnd')))
$all = $bar.FindAll('Descendants', (New-Object Windows.Automation.PropertyCondition($A::ControlTypeProperty, [Windows.Automation.ControlType]::Button)))
$found = @($all | Where-Object { $_.Current.Name -like '*GStream*' })
if (!$found) { "no button"; exit 1 }
foreach ($f in $found) { "$($f.Current.Name): $($f.Current.BoundingRectangle)" }
$r = $found[-1].Current.BoundingRectangle
$b = New-Object Drawing.Bitmap ([int]$r.Width), ([int]$r.Height)
[Drawing.Graphics]::FromImage($b).CopyFromScreen([int]$r.X, [int]$r.Y, 0, 0, $b.Size)
$b.Save($Out)
