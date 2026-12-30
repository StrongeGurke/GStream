#!/usr/bin/env bash
# Drives a debug build for manual checks without touching mouse or keyboard.
#   drive.sh start            isolated profile in target/drive
#   drive.sh do "click 100 50" "type hello" "key ctrl+F" "sleep 2" "shot a.png"
#   drive.sh stop
# GS=name uses another profile, for tests with two clients; SLOT=1 places the second one.
# The window goes to a monitor beside the primary one, if there is one.
cd "$(dirname "$0")/.." || exit 1
d=target/${GS:-drive}; mkdir -p $d
case $1 in
start)
  : > $d/input; rm -f $d/pid
  GSTREAM_PROFILE="$(cygpath -wa $d)" GSTREAM_DRIVE="$(cygpath -wa $d/input)" ./target/debug/GStream.exe > $d/log 2>&1 &
  for _ in {1..40}; do [ -s $d/pid ] && break; sleep 0.25; done; sleep 2
  # Off the primary monitor. A fully covered window stops drawing, so a second client gets its own place.
  powershell -NoProfile -ExecutionPolicy Bypass -File scripts/shot.ps1 -Id "$(cat $d/pid)" -Aside -Slot "${SLOT:-0}";;
tile) # drive.sh tile a.png b.png … -> target/drive/tile.png
  shift; w="$(cygpath -wa $d)"
  powershell -NoProfile -ExecutionPolicy Bypass -File scripts/montage.ps1 "$w\\tile.png" "${@/#/$w\\}";;
stop)
  # Only the build from this checkout, never an installed GStream.
  powershell -NoProfile -c "Get-Process GStream -EA 0 | ? Path -eq '$(cygpath -wa target/debug/GStream.exe)' | Stop-Process; sleep 1";;
do)
  for c in "${@:2}"; do
    case $c in
    sleep*) sleep "${c#* }";;
    size*) # size 800 560
      w=${c#* }; powershell -NoProfile -ExecutionPolicy Bypass -File scripts/shot.ps1 -Id "$(cat $d/pid)" -W "${w% *}" -H2 "${w#* }";;
    shot*) powershell -NoProfile -ExecutionPolicy Bypass -File scripts/shot.ps1 -Id "$(cat $d/pid)" -Out "$(cygpath -wa "$d/${c#* }")"
      cp $d/symbols "$d/${c#* }.symbols";;
    snap*) # snap a.png CMD: capture right after CMD, for things that vanish again
      set -- $c; f=$2; shift 2
      powershell -NoProfile -ExecutionPolicy Bypass -File scripts/shot.ps1 -Id "$(cat $d/pid)" -Out "$(cygpath -wa "$d/$f")" &
      sleep 0.9; echo "$*" >> $d/input; wait;;
    *) echo "$c" >> $d/input; sleep 0.25;;
    esac
  done;;
esac
