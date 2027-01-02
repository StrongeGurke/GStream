#!/usr/bin/env python3
"""Drives the real app on a running Android emulator against scripts/test_server.py.

    python3 scripts/android-smoke.py [screenshot folder [the installed APK]]

Expects the APK to be installed, one device in `adb devices` that allows `adb root` (the AOSP
images of the emulator do), the Jellyfin test server started with `--art` on this computer, and a
1080x2340 screen at 440 dpi (AVD profile `pixel_5`): the taps are positions.
Signs in as `full` and checks the gestures on Home (up and down, sideways, diagonal, fast), the
dock, the sheets and the search with its keyboard. Then plays a film and checks on the server that
it arrives as direct play, has the server seek, resume and switch tracks, and checks pause on
leaving, rotation, the way back and the small player on the dock. Then has the server tell the app
to play one file of each video codec, and looks at Home lying down and on a small phone and a
tablet. Also checks that the public catalogue starts switched off. Fails on any crash of the app. With the APK named, also checks that installing it over itself keeps the sign-in,
and that uninstalling leaves nothing behind.

What was scrolled and opened the app says itself while a file `perf` lies beside its settings.
"""
import json
import re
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
# Pixels per point of the Pixel 5, the safe area it leaves between the status and navigation bar,
# and the dock's distance from its bottom. As in `ui/island/mobile.rs`.
SCALE = 2.75
TOP, BOTTOM = 136, 2208
WIDTH = 1080 / SCALE
# The five places of the dock and about how wide their names are in points.
PLACES = {"Home": 38, "Discover": 60, "Search": 47, "Libraries": 62, "Account": 55}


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


def screen():
    """The colour of any pixel of what is on screen now."""
    raw = adb("exec-out", "screencap")
    width, height = int.from_bytes(raw[:4], "little"), int.from_bytes(raw[4:8], "little")
    pixels = raw[len(raw) - width * height * 4:]
    return lambda x, y: pixels[(y * width + x) * 4:][:3]


def picture():
    """Whether the test picture is on screen: its colour bars, where a film sits in portrait."""
    at = screen()
    colours = [at(x, 1000) for x in (90, 270, 450, 630, 810, 990)]
    return sum(max(rgb) - min(rgb) > 60 for rgb in colours) >= 4


def subtitles():
    """Whether white letters of a fitting size show near the lower edge of the picture: there,
    and not reaching higher up. A line is on for 3.5 of every 4 seconds, so a few looks are
    taken."""
    for _ in range(3):
        at = screen()

        def white(top, bottom):
            return sum(min(at(x, y)) > 225 for x in range(420, 660, 3) for y in range(top, bottom, 3))

        if white(1420, 1456) > 20:
            return white(1300, 1380) == 0
        time.sleep(1.3)
    return False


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


def tell(path, body=None):
    """A remote control command to the app, through the server."""
    session = app_sessions()[0]["Id"]
    auth = f'MediaBrowser Client="smoke", Device="smoke", DeviceId="smoke", Version="1", Token="{admin()}"'
    data = b"" if body is None else json.dumps(body).encode()
    headers = {"Authorization": auth, "Content-Type": "application/json"}
    request = urllib.request.Request(f"{SERVER}/Sessions/{session}/{path}", data, headers)
    urllib.request.urlopen(request, timeout=30).read()


def state(name=FILM):
    """The server's whole play state of the app, while it plays `name`."""
    for session in app_sessions():
        item = session.get("NowPlayingItem")
        if item and item["Name"] == name:
            return session["PlayState"]
    return {}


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


def controls():
    """Seek while paused, play on, switch the audio track and the subtitles, pause again. The film
    is paused when this starts and when it ends."""
    films = call("/Items?recursive=true&includeItemTypes=Movie&fields=MediaStreams", token=admin())["Items"]
    streams = next(f for f in films if f["Name"] == FILM)["MediaStreams"]
    audio = [s["Index"] for s in streams if s["Type"] == "Audio"]
    text_track = next(s["Index"] for s in streams if s["Type"] == "Subtitle")

    tell("Playing/Seek?seekPositionTicks=200000000")
    until("seeked while paused", lambda: (p := playing()) and 18 < p[0] < 23 and p[1] and p)
    time.sleep(5)
    check(picture(), "the picture is there after seeking while paused")
    shot("10b-seeked")

    tell("Playing/Unpause")
    until("playing on", lambda: (p := playing()) and p[0] > 22 and not p[1] and p)

    tell("Command", {"Name": "SetAudioStreamIndex", "Arguments": {"Index": str(audio[1])}})
    time.sleep(8)
    now = state()
    check(now.get("AudioStreamIndex") == audio[1] and not now.get("IsPaused"),
          f"the other audio track plays: {now.get('AudioStreamIndex')}, expected {audio[1]}")

    tell("Command", {"Name": "SetSubtitleStreamIndex", "Arguments": {"Index": str(text_track)}})
    time.sleep(6)
    seen = subtitles()
    shot("10c-subtitles")
    check(state().get("SubtitleStreamIndex") == text_track and seen,
          f"the subtitles show: server says {state().get('SubtitleStreamIndex')}, on screen: {seen}")

    tell("Playing/Pause")
    until("paused again", lambda: (p := playing()) and p[1] and p)
    time.sleep(3)
    check(picture(), "the picture is there when paused a second time")


def memory(when):
    """The app's memory as Android counts it, for the log and the artifacts. Nothing is asserted:
    one run says how much, not whether it grows without end."""
    summary = shell(f"dumpsys meminfo {APP}")
    total = next((l.strip() for l in summary.splitlines() if "TOTAL PSS" in l or l.strip().startswith("TOTAL ")), "?")
    print("memory", when, total, flush=True)
    with (SHOTS / "meminfo.txt").open("a") as f:
        f.write(f"==== {when}\n{summary}\n")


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


def log(tag):
    """What the app said about `tag` since the log was cleared."""
    lines = adb("logcat", "-d", "-s", "GStream").decode(errors="replace").splitlines()
    # Each line starts with the module that wrote it, which may be named like the tag.
    return [l.rsplit(f"{tag}: ", 1)[1] for l in lines if f"{tag}: " in l]


def place(x, y):
    """Puts a finger down and takes it back, which presses nothing, and returns where the page
    and the row under it stand, in points."""
    before = len(log("touch"))
    shell(f"input motionevent DOWN {x} {y}")
    time.sleep(0.4)
    shell(f"input motionevent CANCEL {x} {y}")
    time.sleep(0.8)
    said = log("touch")[before:]
    if not said:
        return None, None
    page, row = re.match(r"page=(-?\d+) row=(-?\d+)", said[-1]).groups()
    return int(page), int(row)


def swipe(x0, y0, x1, y1, ms=300, wait=4):
    # Long enough for a list to come to rest: at the speed the app starts with it rolls longer.
    shell(f"input swipe {x0} {y0} {x1} {y1} {ms}")
    time.sleep(wait)


def find_row():
    """A height of the screen at which a row of covers lies."""
    for y in range(700, 1800, 90):
        row = place(900, y)[1]
        if row is not None and row >= 0:
            return y
    return None


def gestures():
    """The rows of Home: a finger goes up and down or sideways, by how it moves."""
    # Slowly, so that the page stops where the finger leaves it and not at its end.
    for _ in range(2):
        swipe(540, 1700, 540, 700, 900)
    y = find_row()
    check(y is not None, "a row of covers is on screen after scrolling Home")
    if y is None:
        return
    shot("06b-rows")
    pages = len(log("nav"))

    # Sideways moves the row alone.
    page0, row0 = place(900, y)
    swipe(900, y, 300, y + 20)
    page1, row1 = place(900, y)
    check(row1 - row0 > 100 and abs(page1 - page0) <= 2,
          f"sideways over a row moves the row only: row {row0} to {row1}, page {page0} to {page1}")
    shot("06c-row-moved")

    # And back past its start: it comes to rest there, and the page stays.
    swipe(200, y, 900, y, 150, 3.5)
    swipe(200, y, 900, y, 150, 3.5)
    page2, row2 = place(900, y)
    check(row2 == 0 and abs(page2 - page1) <= 2, f"at its start a row rests: row {row2}, page {page2}")

    # Up and down over the row moves the page. The row moves with it, so it is found again.
    swipe(540, y, 560, y - 300, 400)
    low = find_row()
    page3, _ = place(900, y)
    check(page3 - page2 > 60, f"up and down over a row moves the page: {page2} to {page3}")
    y = low if low is not None else y
    page3, row3 = place(900, y)
    check(row3 == 0, f"and leaves the rows where they are: {row3}")
    swipe(560, y - 100, 540, y + 250, 400)
    page4, _ = place(900, y)
    check(page3 - page4 > 60, f"and back down again: {page3} to {page4}")

    # Half and half is the page's, mostly sideways the row's.
    y = find_row() or y
    page5, row5 = place(900, y)
    swipe(800, y, 500, y - 300, 400)
    page6, _ = place(900, y)
    check(page6 - page5 > 60, f"a diagonal moves the page: {page5} to {page6}")
    y = find_row() or y
    page6, row6 = place(900, y)
    check(row6 == row5 or row6 == 0, f"and no row: {row6}")
    swipe(900, y, 420, y - 180, 400)
    page7, row7 = place(900, y)
    check(row7 - row6 > 80 and abs(page7 - page6) <= 2,
          f"a flat diagonal moves the row: row {row6} to {row7}, page {page6} to {page7}")

    # A fast one isn't lost, even if a slow frame brings all of it at once. Whether it rolls on
    # beyond the finger is only said, not checked: egui judges the speed from the last 100 ms, and
    # a frame of this software-rendered emulator can take that long by itself. The headless tests
    # in `ui/touch.rs` check the momentum at 60 frames a second.
    swipe(540, 900, 540, 1700, 300, 3)
    swipe(540, 900, 540, 1700, 300, 3)
    page8, _ = place(900, y)
    swipe(540, 1500, 540, 1200, 60, 3)
    page9, _ = place(900, y)
    check(page9 - page8 > 60, f"a fast swipe moves the page: {page8} to {page9}")
    print(f"note: the finger went {300 / SCALE:.0f} points, the page {page9 - page8}", flush=True)

    # One row after another, and nothing was opened by any of it.
    for _ in range(3):
        swipe(540, 1500, 540, 900, 250)
        row = find_row()
        if row is not None:
            swipe(900, row, 300, row, 250)
    check(log("nav")[pages:] == [], f"no swipe opened anything: {log('nav')[pages:]}")
    shot("06d-further-down")
    for _ in range(5):
        swipe(540, 800, 540, 1900, 150, 1.5)


def dock_x(target, active, names=True):
    """Where the middle of a place of the dock is, in pixels, while `active` is the open one."""
    widths = [56 + (PLACES[p] + 8 if p == active and names else 0) for p in PLACES]
    x = WIDTH / 2 - sum(widths) / 2
    for name, width in zip(PLACES, widths):
        if name == target:
            return round((x + 28 if not (name == active and names) else x + width / 2) * SCALE)
        x += width
    raise KeyError(target)


DOCK_Y = round(BOTTOM - (8 + 32) * SCALE)


def dock(target, active, wait=2.5):
    tap(dock_x(target, active), DOCK_Y, wait)


def opened(what, since):
    said = log("nav")[since:]
    check(any(what in line for line in said), f"{what} opened: {said}")


def keyboard():
    return "mInputShown=true" in shell("dumpsys input_method | grep -o 'mInputShown=[a-z]*'")


def navigation():
    since = len(log("nav"))
    dock("Discover", "Home", 5)
    opened("Discover", since)
    shot("06e-discover")
    since = len(log("nav"))
    dock("Home", "Discover", 4)
    opened("Home", since)

    since = len(log("nav"))
    dock("Libraries", "Home")
    opened("panel Libraries", since)
    shot("06f-libraries")
    key("KEYCODE_BACK")

    since = len(log("nav"))
    dock("Account", "Home")
    opened("panel Profile", since)
    shot("06g-account")
    key("KEYCODE_BACK")

    # Quickly from place to place: whatever is on its way turns round.
    for target, active in [("Discover", "Home"), ("Home", "Discover"), ("Libraries", "Home")]:
        tap(dock_x(target, active), DOCK_Y, 0.3)
    key("KEYCODE_BACK", 0.3)
    for _ in range(3):
        tap(dock_x("Search", "Home"), DOCK_Y, 0.5)
        key("KEYCODE_BACK", 0.5)
        key("KEYCODE_BACK", 0.5)
    time.sleep(3)
    assert running(), "the app is gone after switching quickly"
    shot("06h-after-switching")


def search():
    since = len(log("nav"))
    dock("Search", "Home", 3)
    opened("Search", since)
    check(keyboard(), "the keyboard opens with the search")
    shot("07a-search-open")
    text(FILM[:9], 8)
    check(keyboard(), "the keyboard stays while results arrive")
    shot("07-search")

    since = len(log("nav"))
    key("KEYCODE_BACK")                  # closes the keyboard only
    check(not keyboard() and log("nav")[since:] == [], "back closes the keyboard first")
    shot("07b-keyboard-closed")
    tap(540, round(BOTTOM - (8 + 28) * SCALE), 3)    # into the field, which is at the bottom now
    check(keyboard(), "a tap into the field brings the keyboard back")

    key("KEYCODE_BACK")
    key("KEYCODE_BACK", 4)
    opened("Home", since)
    shot("07c-search-closed")
    dock("Search", "Home", 3)            # with what was typed still there
    key("KEYCODE_ENTER", 8)              # opens the top result


def find_play():
    """The height of the wide white button of a title's page."""
    at = screen()
    band = []
    for y in range(300, 2000, 6):
        white = sum(min(at(x, y)) > 225 for x in range(70, 1011, 20))
        if white > 38:
            band.append(y)
        elif band:
            break
    check(bool(band), "the Play button is there")
    return (band[0] + band[-1]) // 2 if band else 1000


def colourful(x, y):
    rgb = screen()(x, y)
    return max(rgb) - min(rgb) > 60


def small_player():
    """The film playing small: a bar on the dock, which stays usable."""
    bar = round(BOTTOM - (8 + 64 + 8 + 32) * SCALE)
    at = screen()
    seen = sum(max(p) - min(p) > 60 for p in (at(x, bar) for x in range(40, 320, 35)))
    check(seen >= 3, f"the picture is in the bar on the dock ({seen} spots of colour)")
    shot("13-mini-player")
    since = len(log("nav"))
    dock("Libraries", "Home")
    opened("panel Libraries", since)
    shot("13b-mini-player-and-sheet")
    key("KEYCODE_BACK")
    check(bool(playing()), "the film is still loaded")
    tap(700, bar, 6)                     # the bar opens the player again
    check(picture(), "a tap on the bar brings the film back")
    shot("13c-full-again")
    key("KEYCODE_BACK", 5)
    tap(round((WIDTH - 8 - 28) * SCALE), bar, 6)     # stops it
    check(playing() is None, f"the bar's button stops the film: {playing()}")


def shapes():
    """Home lying down, after a rest in the background, on a small phone and on a tablet."""
    shell("settings put system user_rotation 1")
    time.sleep(8)
    shot("30-home-landscape")
    swipe(1100, 800, 1100, 300, 300, 3)
    shot("30b-home-landscape-scrolled")
    shell("settings put system user_rotation 0")
    time.sleep(8)
    key("KEYCODE_HOME", 10)
    shell(f"am start -n {APP}/app.gstream.android.MainActivity")
    time.sleep(8)
    assert running(), "the app is gone after a rest"
    shot("31-home-back-again")
    for name, size, density in [("32-small-phone", "720x1440", 320), ("33-tablet", "1600x2400", 320)]:
        shell(f"wm size {size}")
        shell(f"wm density {density}")
        time.sleep(10)
        shot(f"{name}-home")
        assert running(), f"the app is gone at {size}"
    shell("wm size reset")
    shell("wm density reset")
    time.sleep(8)


def update_and_removal(apk):
    """An update keeps the sign-in and the settings; uninstalling takes everything with it."""
    adb("install", "-r", apk)
    since = len(log("nav"))
    shell(f"am start -W -n {APP}/app.gstream.android.MainActivity")
    time.sleep(12)
    said = log("nav")[since:]
    shot("40-after-update")
    check(any("Home" in line for line in said), f"still signed in after installing over it: {said}")
    adb("uninstall", APP)
    check(APP not in shell("pm list packages"), "uninstalled")
    check(shell(f"ls -d /data/data/{APP} 2>/dev/null || true") == "", "and its data with it")
    adb("install", apk)
    shell(f"am start -W -n {APP}/app.gstream.android.MainActivity")
    time.sleep(12)
    shot("41-installed-afresh")
    check(running(), "a fresh install starts")
    saved = shell(f"cat /data/data/{APP}/files/settings/config.json 2>/dev/null || true")
    check(not saved or not json.loads(saved)["accounts"], "without a sign-in")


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
    adb("logcat", "-G", "16M")
    adb("logcat", "-c")
    shell(f"pm clear {APP}")
    # Somebody is measuring: the app says in the log what it scrolls and opens.
    data = f"/data/data/{APP}"
    shell(f"mkdir -p {data}/files/settings && touch {data}/files/settings/perf && "
          f"chown -R $(stat -c %u:%g {data}) {data}/files && restorecon -R {data}/files")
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
    memory("signed in, on Home, nothing played yet")

    since = len(log("nav"))
    tap(495, 1537, 6)                   # Details of the title in the spotlight
    check(len(log("nav")) > since, f"the spotlight's title opens: {log('nav')[since:]}")
    shot("06a-title")
    key("KEYCODE_BACK", 4)

    gestures()
    memory("after scrolling Home up, down and sideways")
    navigation()
    search()
    shot("08-film")
    tap(540, find_play())               # Play
    position = until("playing", lambda: (p := playing()) and p[0] > 3 and not p[1] and p)
    assert position[2] == "DirectPlay", position
    shot("09-playing")

    tap(540, 700)                       # pause, shows the controls
    until("paused", lambda: (p := playing()) and p[1] and p)
    shot("10-paused")
    controls()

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
    key("KEYCODE_BACK", 4)              # from the film's page back to the search
    if keyboard():
        key("KEYCODE_BACK")
    key("KEYCODE_BACK", 4)              # and to Home
    small_player()
    codecs()
    memory("after eight videos, nothing playing")
    shapes()
    defaults()
    if len(sys.argv) > 2:
        update_and_removal(sys.argv[2])

    everything = adb("logcat", "-d").decode(errors="replace")
    (SHOTS / "logcat.txt").write_text(everything)
    (SHOTS / "perf.txt").write_text("\n".join(log("perf")))
    bad = [l for l in everything.splitlines() if ("panicked" in l and "GStream" in l) or f"Process: {APP}" in l
           or ("Fatal signal" in l and "gstream" in l)]
    assert not bad, "\n".join(bad)
    assert running()
    assert not FAILURES, "\n".join(FAILURES)
    print("all checks passed")


if __name__ == "__main__":
    main()
