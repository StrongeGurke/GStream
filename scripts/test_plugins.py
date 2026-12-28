"""The disposable server of test_server.py with TorBoxfin and Protonfin, which hand out films
through relays on the server: http://127.0.0.1:8098, everything in target/jf.

    python scripts/test_plugins.py            set up and keep running (Ctrl+C stops)
    python scripts/test_plugins.py --direct   TorBoxfin answers with redirects instead of relaying

The plugins are the released ones; TorBox and Proton Drive are replaced by small local stand-ins,
so no account is needed. Run test_server.py once before, it makes the media.
Accounts besides those of test_server.py:
    relay       remuxing and audio transcoding allowed, video transcoding not
"""
import base64
import hashlib
import hmac
import io
import json
import os
import re
import shutil
import sys
import threading
import time
import urllib.parse
import urllib.request
import zipfile
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

import test_server as t

PLUGINS = {
    "TorBoxfin": ("1.3.1.1", "7d3f6c2a-5b19-4e8e-9a43-1c0e2f9b8d51", "v1.3.1/torboxfin_1.3.1.1_jellyfin-12.zip", "196efa5e16dc5e9ce6edfb9e0f23078c"),
    "Protonfin": ("1.3.0.1", "c0ad8f38-0b15-459c-a423-acf8763534ce", "v1.3.0/protonfin_1.3.0.1_jellyfin-12.zip", "751d1468c3ae72c645852fe70166b446"),
}
KEY, TORBOX = "test-key-0000000000000000", 8100
DRIVE = t.ROOT / "drive"
FILMS = t.ROOT / "media" / "movies"
# Name in the cloud -> film made by test_server.py
CLOUD = {
    "Relay Hevc.2010.1080p.BluRay.x265.mkv": "HEVC 10bit EAC3 ASS (2003).mkv",
    "Relay Avc.2011.1080p.WEB.h264.mp4": "H264 AAC (2001).mp4",
    "Relay Dts.2012.1080p.BluRay.DTS.mkv": "H264 DTS SRT (2010).mkv",
}
PROTON = {
    "Movies/Drive Hevc (2013)/Drive Hevc (2013).mkv": "HEVC 10bit EAC3 ASS (2003).mkv",
    "Movies/Drive Avc (2014)/Drive Avc (2014).mp4": "H264 AAC (2001).mp4",
    "Music/Test Artist/First Album/01 First Song 1.mp3": "../music/Test Artist/First Album/01 First Song 1.mp3",
    "Movies/Drive Tracks (2015)/Drive Tracks (2015).mkv": "Two audio tracks (2011).mkv",
}


def film(name):
    if name.startswith(".."):
        return FILMS / name
    return FILMS / name.rsplit(".", 1)[0] / name


def inside(rel):
    """A path below DRIVE. Requests name files, so they must not lead anywhere else."""
    # Before resolving anything: resolving \\host\share would already connect to that host.
    if os.path.splitdrive(rel)[0] or rel.startswith(("/", "\\")):
        raise ValueError("outside of the drive")
    base = os.path.realpath(DRIVE)
    path = os.path.realpath(os.path.join(base, rel))
    if path != base and not path.startswith(base + os.sep):
        raise ValueError("outside of the drive")
    return Path(path)


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def data(self, data, status=200):
        body = json.dumps(data).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    def file(self, path):
        size = path.stat().st_size
        start, end = 0, size - 1
        r = re.fullmatch(r"bytes=(\d*)-(\d*)", self.headers.get("Range", ""))
        if r:
            start = int(r[1]) if r[1] else size - int(r[2])
            end = min(int(r[2]), size - 1) if r[1] and r[2] else size - 1
        self.send_response(206 if r else 200)
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Connection", "close")  # ffmpeg stumbles over reusing it with this server
        self.send_header("Content-Type", "application/octet-stream")
        self.send_header("Content-Length", str(end - start + 1))
        if r:
            self.send_header("Content-Range", f"bytes {start}-{end}/{size}")
        self.end_headers()
        if self.command == "HEAD":
            return
        try:
            with path.open("rb") as f:
                f.seek(start)
                left = end - start + 1
                while left:
                    block = f.read(min(left, 1 << 18))
                    self.wfile.write(block)
                    left -= len(block)
        except OSError:
            self.close_connection = True

    def do_HEAD(self):
        self.do_GET()


class TorBox(Handler):
    def do_GET(self):
        url = urllib.parse.urlsplit(self.path)
        q = dict(urllib.parse.parse_qsl(url.query))
        names = list(CLOUD)
        if url.path.startswith("/cdn/"):
            # Signed links of real storage refuse a second kind of authorization.
            if self.headers.get("Authorization"):
                return self.data({"error": "Only one auth mechanism allowed"}, 400)
            return self.file(film(CLOUD[names[int(url.path[5:])]]))
        if self.headers.get("Authorization") != "Bearer " + KEY:
            return self.data({"success": False, "detail": "invalid", "data": None}, 401)
        ok = lambda d: self.data({"success": True, "detail": "ok", "data": d})
        if url.path.endswith("/user/me"):
            return ok({"plan": 2, "email": "test@example.invalid"})
        if url.path.endswith("/downloads/mylist"):
            return ok([] if q.get("offset", "0") != "0" else [
                {"id": n, "download_type": "torrent", "download_present": True, "name": name.rsplit(".", 1)[0],
                 "files": [{"id": 0, "name": f"{name.rsplit('.', 1)[0]}/{name}", "size": film(CLOUD[name]).stat().st_size}]}
                for n, name in enumerate(names)])
        if url.path.endswith("/requestdl"):
            return ok(f"http://127.0.0.2:{TORBOX}/cdn/{q['torrent_id']}")
        self.data({"success": False, "detail": "not found", "data": None}, 404)


class Bridge(Handler):
    """What Protonfin's own bridge answers, in front of a local folder."""

    def do_POST(self):
        self.rfile.read(int(self.headers.get("Content-Length", 0)))
        self.data({"queued": 0})

    def do_GET(self):
        url = urllib.parse.urlsplit(self.path)
        parts = url.path.split("/")
        plain = lambda i: inside(base64.urlsafe_b64decode(i + "=" * (-len(i) % 4)).decode())
        if parts[1] == "s":
            name = urllib.parse.unquote(parts[3])
            mac = hmac.new(os.environ["PROTONFIN_STREAM_KEY"].encode(), name.encode(), hashlib.sha256).digest()
            if base64.urlsafe_b64encode(mac).decode()[:32] != parts[2]:
                return self.data({"error": "Forbidden"}, 403)
            return self.file(plain(name))
        if self.headers.get("Authorization") != "Bearer " + os.environ["PROTONFIN_TOKEN"]:
            return self.data({"error": "Unauthorized"}, 401)
        if url.path == "/status":
            return self.data({"version": "0.0.0-test", "signedIn": True, "login": {"state": "idle", "url": None, "message": None},
                              "changes": {"watching": False, "count": 0}})
        if url.path == "/list":
            q = dict(urllib.parse.parse_qsl(url.query))
            at = plain(q["id"]) if "id" in q else inside(q["path"].removeprefix("/my-files").strip("/"))
            return self.data([{
                "id": base64.urlsafe_b64encode(f.relative_to(DRIVE).as_posix().encode()).decode().rstrip("="), "name": f.name,
                "type": "folder" if f.is_dir() else "file", "size": None if f.is_dir() else f.stat().st_size,
                "modified": "2026-01-01T00:00:00.000Z"} for f in sorted(at.iterdir())])
        self.data({"error": "Not found"}, 404)


def bridge():
    server = ThreadingHTTPServer(("127.0.0.1", int(os.environ["PROTONFIN_PORT"])), Bridge)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    sys.stdin.read()  # ends together with Jellyfin


def install(data):
    for name, (version, _, path, md5) in PLUGINS.items():
        to = data / "plugins" / f"{name}_{version}"
        if to.exists():
            continue
        raw = urllib.request.urlopen(f"https://github.com/StrongeGurke/{name}/releases/download/{path}", timeout=60).read()
        assert hashlib.md5(raw).hexdigest() == md5, name
        zipfile.ZipFile(io.BytesIO(raw)).extractall(to)


def wait(what, check, seconds=120):
    end = time.time() + seconds
    while time.time() < end:
        try:
            if r := check():
                return r
        except (OSError, KeyError, ValueError):
            pass
        time.sleep(1)
    raise SystemExit("timed out: " + what)


def setup(tok):
    def config(name, **values):
        path = f"/Plugins/{PLUGINS[name][1]}/Configuration"
        t.call("POST", path, t.call("GET", path, token=tok) | values, tok)

    config("TorBoxfin", MinVideoSizeMb=0, RefreshMinutes=1440, DirectFromTorBox="--direct" in sys.argv)
    config("Protonfin", NativeEnabled=True, BridgePath=str(t.ROOT / "bridge.cmd"), EnvironmentMode="inherit", AutoUpdate=False,
           Mappings=[{"Name": "Movies", "RemotePath": "/my-files/Movies", "Enabled": True},
                     {"Name": "Music", "RemotePath": "/my-files/Music", "Enabled": True}])
    films = lambda: t.call("GET", "/Items?Recursive=true&IncludeItemTypes=Movie&Fields=Path", token=tok)["Items"]
    if len(films()) < 6:
        t.call("POST", "/TorBoxfin/Key", {"ApiKey": KEY}, tok)
        wait("bridge", lambda: t.call("GET", "/Protonfin/Native/Status", token=tok)["running"])
        t.call("POST", "/TorBoxfin/Sync", None, tok)
        t.call("POST", "/Protonfin/Native/Update", None, tok)
        wait("plugins", lambda: len(list(t.DATA.rglob("*.strm"))) >= 7)
        t.call("POST", "/TorBoxfin/Libraries?folder=Movies&library=TorBox", None, tok)
        t.call("POST", "/Protonfin/Native/Libraries?folder=Movies&library=Proton&type=movies", None, tok)
        t.call("POST", "/Protonfin/Native/Libraries?folder=Music&library=ProtonMusic&type=music", None, tok)
        wait("films", lambda: len(films()) >= 6)
    if not any(u["Name"] == "relay" for u in t.call("GET", "/Users", token=tok)):
        user = t.call("POST", "/Users/New", {"Name": "relay", "Password": "test"}, tok)
        user["Policy"].update(EnableVideoPlaybackTranscoding=False, EnableAudioPlaybackTranscoding=True, EnablePlaybackRemuxing=True)
        t.call("POST", f"/Users/{user['Id']}/Policy", user["Policy"], tok)
    print("films:", ", ".join(sorted(f["Name"] for f in films())), flush=True)


def main():
    for name, source in PROTON.items():
        to = DRIVE / name
        if not to.exists():
            to.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(film(source), to)
    (t.ROOT / "bridge.cmd").write_text(f'@"{sys.executable}" "{Path(__file__).resolve()}" bridge\n')
    data = t.ROOT / "plugin-data"
    install(data)
    os.environ["TORBOXFIN_API_BASE"] = f"http://127.0.0.1:{TORBOX}"
    for host in ("127.0.0.1", "127.0.0.2"):  # the API and its storage
        threading.Thread(target=ThreadingHTTPServer((host, TORBOX), TorBox).serve_forever, daemon=True).start()
    # No libraries of its own: the plugins make theirs.
    t.MEDIA, t.DATA, t.MANY = t.ROOT / "none", data, True
    t.many = lambda: None
    t.READY = lambda: setup(t.login("admin")["AccessToken"])
    t.main()


if __name__ == "__main__":
    bridge() if "bridge" in sys.argv else main()
