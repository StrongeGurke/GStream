#!/usr/bin/env python3
"""Drives the real app on a running Android emulator against scripts/test_server.py.

    python3 scripts/android-smoke.py [screenshot folder]

Expects the APK to be installed, one device in `adb devices` that allows `adb root` (the AOSP
images of the emulator do), the Jellyfin test server on this computer, and a 1080x2340 screen at
440 dpi (AVD profile `pixel_5`): the taps are positions.
Signs in as `full`, plays a film and checks on the server that it arrives as direct play, then
checks pause on leaving, rotation and the way back. Then has the server tell the app to play one
file of each video codec. Also checks that the public catalogue starts switched off. Fails on any
crash of the app.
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
# One per video codec of the test server, all in software on the emulator.
CODECS = ["H264 10bit AC3 (2002)", "HEVC 10bit EAC3 ASS (2003)", "HEVC HDR10 TrueHD (2004)",
          "AV1 10bit Opus (2005)", "VP9 Vorbis (2006)", "MPEG2 MP2 (2007)"]
# What went wrong but doesn't stop the run, so that one run shows everything.
FAILURES = []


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


def picture():
    """Whether the test picture is on screen: its colour bars, where a film sits in portrait."""
    raw = adb("exec-out", "screencap")
    width, height = int.from_bytes(raw[:4], "little"), int.from_bytes(raw[4:8], "little")
    pixels = raw[len(raw) - width * height * 4:]
    colourful = 0
    for x in (90, 270, 450, 630, 810, 990):
        at = (1000 * width + x) * 4
        rgb = pixels[at:at + 3]
        colourful += max(rgb) - min(rgb) > 60
    return colourful >= 4


def check(ok, what):
    print("ok" if ok else "FAILED", what, flush=True)
    if not ok:
        FAILURES.append(what)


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


def admin():
    global ADMIN
    ADMIN = ADMIN or call("/Users/AuthenticateByName", {"Username": "admin", "Pw": "test"})["AccessToken"]
    return ADMIN


def app_sessions():
    return [s for s in call("/Sessions?activeWithinSeconds=120", token=admin()) if s["Client"] == "GStream"]


def tell(path):
    """A remote control command to the app, through the server."""
    session = app_sessions()[0]["Id"]
    auth = f'MediaBrowser Client="smoke", Device="smoke", DeviceId="smoke", Version="1", Token="{admin()}"'
    request = urllib.request.Request(f"{SERVER}/Sessions/{session}/{path}", b"", {"Authorization": auth})
    urllib.request.urlopen(request, timeout=30).read()


def playing(name=FILM):
    """What the server says the app plays: position in seconds, paused, play method."""
    for session in app_sessions():
        item = session.get("NowPlayingItem")
        if item and item["Name"] == name:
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


def codecs():
    """Each file of `CODECS` must arrive as it is and show a picture that moves on."""
    films = call("/Items?recursive=true&includeItemTypes=Movie", token=admin())["Items"]
    ids = {f["Name"]: f["Id"] for f in films}
    for name in CODECS:
        tell(f"Playing?itemIds={ids[name]}&playCommand=PlayNow")
        end = time.time() + 90
        state = None
        while time.time() < end and not (state and state[0] > 4 and not state[1]):
            time.sleep(3)
            state = playing(name)
        seen = picture()
        shot(f"20-{name.split(' (')[0].replace(' ', '-')}")
        check(state is not None and state[0] > 4 and state[2] == "DirectPlay" and seen,
              f"{name}: server says {state}, picture on screen: {seen}")
        tell("Playing/Stop")
        time.sleep(6)


def defaults():
    """The public catalogue is not a free service: off until somebody switches it on."""
    config = json.loads(shell(f"cat /data/data/{APP}/files/settings/config.json"))
    check(config["requests"]["popular"] is False, "popular titles from Cinemeta start off")
    check(config["discovery"]["search_outside"] is False, "search in Cinemeta starts off")


def main():
    adb("root")
    adb("wait-for-device")
    SHOTS.mkdir(parents=True, exist_ok=True)
    # Before the app ever ran: whatever the system's own bars look like here isn't its doing.
    shot("00-launcher")
    (SHOTS / "window.txt").write_text(shell("dumpsys window windows | grep -E -A14 'Window #.*(StatusBar|NavigationBar)'; true"))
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
    check(picture(), "the paused picture is there after turning back")
    shot("11b-portrait-again")

    key("KEYCODE_HOME", 8)
    shell(f"am start -n {APP}/app.gstream.android.MainActivity")
    time.sleep(10)
    seen = picture()
    shot("12-back-again")
    assert running(), "the app is gone after coming back"
    # A key that does nothing, but makes the app draw a frame: tells a stale system snapshot from
    # what the app itself believes it shows.
    key("KEYCODE_SHIFT_LEFT", 4)
    after = picture()
    shot("12b-after-a-key")
    check(seen, "the paused picture is there right after coming back")
    check(after, "the paused picture is there after the first frame since coming back")
    check(bool((p := playing()) and p[1]), f"the film is still paused, not gone: {playing()}")

    key("KEYCODE_BACK", 6)              # out of the player, into the small one
    shot("13-mini-player")
    tell("Playing/Stop")
    time.sleep(6)
    codecs()
    defaults()

    log = adb("logcat", "-d").decode(errors="replace")
    (SHOTS / "logcat.txt").write_text(log)
    bad = [l for l in log.splitlines() if ("panicked" in l and "GStream" in l) or f"Process: {APP}" in l
           or ("Fatal signal" in l and "gstream" in l)]
    assert not bad, "\n".join(bad)
    assert running()
    assert not FAILURES, "\n".join(FAILURES)
    print("all checks passed")


if __name__ == "__main__":
    main()
