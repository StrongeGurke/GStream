param([int]$Id, [string]$File)
# Fills in the file dialog that GStream has open.
Add-Type @'
using System;using System.Runtime.InteropServices;using System.Text;
public class P{delegate bool E(IntPtr h,IntPtr l);
[DllImport("user32.dll")]static extern bool EnumWindows(E e,IntPtr l);
[DllImport("user32.dll")]static extern uint GetWindowThreadProcessId(IntPtr h,out uint p);
[DllImport("user32.dll",CharSet=CharSet.Unicode)]static extern int GetClassName(IntPtr h,StringBuilder s,int n);
[DllImport("user32.dll")]public static extern IntPtr GetWindow(IntPtr h,uint c);
[DllImport("user32.dll")]static extern IntPtr GetDlgItem(IntPtr h,int id);
[DllImport("user32.dll",CharSet=CharSet.Unicode)]static extern IntPtr SendMessage(IntPtr h,uint m,IntPtr w,string l);
[DllImport("user32.dll")]static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);
public static IntPtr Dialog(uint id){IntPtr f=IntPtr.Zero;EnumWindows((h,l)=>{uint p;GetWindowThreadProcessId(h,out p);var s=new StringBuilder(64);GetClassName(h,s,64);if(p==id&&s.ToString()=="#32770"){f=h;return false;}return true;},IntPtr.Zero);return f;}
public static void Pick(IntPtr d,string file){SendMessage(GetDlgItem(d,1148),0xC,IntPtr.Zero,file);PostMessage(d,0x111,(IntPtr)1,GetDlgItem(d,1));}}
'@
foreach ($n in 1..20) { $d = [P]::Dialog($Id); if ($d -ne [IntPtr]::Zero) { break }; Start-Sleep -Milliseconds 250 }
if ($d -eq [IntPtr]::Zero) { 'no dialog'; exit 1 }
[P]::Pick($d, $File)
"picked, owner $([P]::GetWindow($d, 4))"
