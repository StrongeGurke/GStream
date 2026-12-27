#!/bin/bash
# Repeatable resource measurement of the debug build: scripts/perf.sh [label]
# Needs scripts/mock_server.py running and a signed-in profile GS=mock (scripts/drive.sh).
cd "$(dirname "$0")/.."; export GS=mock; D="bash scripts/drive.sh"; d='target\mock'
m() { powershell -NoProfile -ExecutionPolicy Bypass -File scripts/perf.ps1 -Name "$1" -Dir "$d" -Seconds "${2:-8}"; }
# Topmost while measuring: a covered window doesn't draw, which would falsify everything.
win() { powershell -NoProfile -c "Add-Type -Name U -Namespace N -MemberDefinition '[DllImport(\"user32.dll\")]public static extern bool ShowWindow(IntPtr h,int c);[DllImport(\"user32.dll\")]public static extern bool SetWindowPos(IntPtr h,IntPtr a,int x,int y,int w,int e,uint f);'; \$h=[IntPtr]$hwnd; [void][N.U]::ShowWindow(\$h,$1); [void][N.U]::SetWindowPos(\$h,[IntPtr](-1),0,0,0,0,0x13)"; }
echo "== ${1:-perf} $(git rev-parse --short HEAD)"
$D stop; $D start
# While minimized, Windows reports a helper window as the main one, so remember the real one.
hwnd=$(powershell -NoProfile -c "[int](Get-Process -Id $(cat target/mock/pid)).MainWindowHandle")
win 9; sleep 3
m "home idle"
# Resources are released 8 seconds after the window was hidden.
win 6; sleep 10; m "home minimized" 6; win 9
$D do "click 480 41" "sleep 3"; m "library idle" 6
( for i in 1 2 3 4 5; do echo "click 400 41" >> target/mock/input; sleep 1; echo "click 515 41" >> target/mock/input; sleep 1; done ) & m "navigation" 9; wait
$D do "click 340 330" "sleep 2" "click 350 604" "sleep 7" "move 700 400"; m "video, controls" 6
$D do "sleep 3"; m "video, plain" 8
win 6; sleep 1; m "video minimized" 6; win 9
$D do "key Escape" "sleep 1.5"; m "video mini-player" 6
$D stop
