#!/usr/bin/env python3
"""Drives the real app on a running Android emulator against scripts/test_server.py.

    python3 scripts/android-smoke.py [screenshot folder]

Expects the APK to be installed, one device in `adb devices`, the Jellyfin test server on this
computer, and a 1080x2340 screen at 440 dpi (AVD profile `pixel_5`): the taps are positions.
Signs in as `full`, plays a film and checks on the server that it arrives as direct play, then
checks pause on leaving, rotation and the way back. Fails on any crash of the app.
"""
import json
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

APP = "io.github.strongegurke.gstream"
SERVER = "http://127.0.0.1:8098"
FILM = "Two audio tracks (2011)"
SHOTS = Path(sys.argv[1] if len(sys.argv) > 1 else "target/android-shots")


def adb(*args, **kw):
    return subprocess.run(["adb", *args], check=True, capture_output=True, timeout=300, **kw).stdout


def shell(command):
    return adb("shell", command).decode(errors="replace").strip()


def tap(x, y, wait=4):
    shell(f"input tap {x} {y}")
    time.sleep(wait)


def text(value, wait=4):
    shell(f"input text '{value.replace(' ', '%s')}'")
    time.sleep(wait)


def key(code, wait=3):
    shell(f"input keyevent {code}")
    time.sleep(wait)


def shot(name):
    SHOTS.mkdir(parents=True, exist_ok=True)
    (SHOTS / f"{name}.png").write_bytes(adb("exec-out", "screencap", "-p"))
    print("screenshot", name, flush=True)


def running():
    return subprocess.run(["adb", "shell", "pidof", APP], capture_output=True).returncode == 0


def call(path, body=None, token=None):
    auth = 'MediaBrowser Client="smoke", Device="smoke", DeviceId="smoke", Version="1"'
    if token:
        auth += f', Token="{token}"'
    data = None if body is None else json.dumps(body).encode()
    request = urllib.request.Request(SERVER + path, data, {"Authorization": auth, "Content-Type": "application/json"})
    return json.loads(urllib.request.urlopen(request, timeout=30).read())


ADMIN = None


def playing():
    """What the server says the app plays: position in seconds, paused, play method."""
    global ADMIN
    ADMIN = ADMIN or call("/Users/AuthenticateByName", {"Username": "admin", "Pw": "test"})["AccessToken"]
    for session in call("/Sessions?activeWithinSeconds=120", token=ADMIN):
        item = session.get("NowPlayingItem")
        if session["Client"] == "GStream" and item and item["Name"] == FILM:
            state = session["PlayState"]
            return state.get("PositionTicks", 0) / 1e7, state.get("IsPaused"), state.get("PlayMethod")
    return None


def until(what, check, seconds=90):
    end = time.time() + seconds
    while time.time() < end:
        value = check()
        if value:
            print(what, value, flush=True)
            return value
        time.sleep(3)
    shot("failed")
    raise SystemExit(f"timed out: {what}")


def main():
    shell("settings put system accelerometer_rotation 0")
    shell("settings put system user_rotation 0")
    # The first full screen of a new device explains itself over the app.
    shell("settings put secure immersive_mode_confirmations confirmed")
    adb("logcat", "-c")
    shell(f"pm clear {APP}")
    shell(f"am start -W -n {APP}/app.gstream.android.MainActivity")
    time.sleep(10)
    shot("01-welcome")

    tap(818, 2103)                      # Get started
    tap(540, 725)                       # the address
    text("10.0.2.2:8098")
    shot("02-server")
    key("KEYCODE_ENTER", 10)
    shot("03-sign-in")
    tap(540, 903)                       # user name
    text("full")
    key("KEYCODE_TAB")
    text("test")
    key("KEYCODE_ENTER", 12)
    shot("04-hardware")
    for _ in range(4):
        tap(838, 2103, 5)               # Continue
    shot("05-all-set")
    tap(809, 2103, 12)                  # Start watching
    shot("06-home")

    tap(520, 248)                       # search
    text(FILM[:9], 8)
    shot("07-search")
    key("KEYCODE_ENTER", 8)             # opens the top result
    shot("08-film")
    tap(250, 787)                       # Play
    position = until("playing", lambda: (p := playing()) and p[0] > 3 and not p[1] and p)
    assert position[2] == "DirectPlay", position
    shot("09-playing")

    tap(540, 700)                       # pause, shows the controls
    until("paused", lambda: (p := playing()) and p[1] and p)
    shot("10-paused")

    shell("settings put system user_rotation 1")
    time.sleep(8)
    shot("11-landscape")
    shell("settings put system user_rotation 0")
    time.sleep(8)

    key("KEYCODE_HOME", 8)
    shell(f"am start -n {APP}/app.gstream.android.MainActivity")
    time.sleep(10)
    shot("12-back-again")
    assert running(), "the app is gone after coming back"

    key("KEYCODE_BACK", 6)              # out of the player, into the small one
    shot("13-mini-player")

    log = adb("logcat", "-d").decode(errors="replace")
    (SHOTS / "logcat.txt").write_text(log)
    bad = [l for l in log.splitlines() if ("panicked" in l and "GStream" in l) or f"Process: {APP}" in l
           or ("Fatal signal" in l and "gstream" in l)]
    assert not bad, "\n".join(bad)
    assert running()
    print("all checks passed")


if __name__ == "__main__":
    main()
