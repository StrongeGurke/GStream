"""A real, disposable Jellyfin server for playback tests: http://127.0.0.1:8098.

Put the portable server from https://repo.jellyfin.org into target/jf/app/jellyfin, then:
    python scripts/test_server.py          generate media, set up and keep running (Ctrl+C stops)

Accounts, all with the password "test":
    admin       administrator
    full        normal user, everything allowed
    direct      normal user without video transcoding, audio transcoding and remuxing
    limited     like direct, plus a server-side 1 Mbit/s limit for remote clients
Listens on this computer only. Everything lives in target/jf.
"""
import json
import struct
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent / "target" / "jf"
APP, MEDIA, DATA = ROOT / "app" / "jellyfin", ROOT / "media", ROOT / "data"
BASE, FILES = "http://127.0.0.1:8098", 8099
SRT = "".join(f"{i+1}\n00:00:{i*4:02},000 --> 00:00:{i*4+3:02},500\nSubtitle line {i+1}\n\n" for i in range(15))

V = ["-f", "lavfi", "-i", "testsrc2=s=1280x720:r=24:d=60"]
A = ["-f", "lavfi", "-i", "sine=440:d=60"]
A2 = ["-f", "lavfi", "-i", "sine=880:d=60"]
A6 = ["-f", "lavfi", "-i", "sine=300:d=60,pan=5.1|c0=c0|c1=c0|c2=c0|c3=c0|c4=c0|c5=c0"]
SUB = ["-i", str(ROOT / "s.srt")]
X264 = ["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"]
X265 = ["-c:v", "libx265", "-preset", "ultrafast", "-pix_fmt", "yuv420p10le", "-x265-params"]
HDR = ("log-level=error:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:hdr10=1:max-cll=1000,400:"
       "master-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(10000000,1)")
MOVIES = {
    "H264 AAC (2001).mp4": V + A + X264 + ["-c:a", "aac"],
    "H264 10bit AC3 (2002).mkv": V + A6 + ["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p10le", "-c:a", "ac3"],
    "HEVC 10bit EAC3 ASS (2003).mkv": V + A6 + SUB + X265 + ["log-level=error", "-c:a", "eac3", "-c:s", "ass", "-disposition:s:0", "default"],
    "HEVC HDR10 TrueHD (2004).mkv": V + A6 + X265 + [HDR, "-color_primaries", "bt2020", "-color_trc", "smpte2084", "-colorspace", "bt2020nc",
                                                    "-c:a", "truehd", "-strict", "-2"],
    "AV1 10bit Opus (2005).webm": V + A + ["-c:v", "libsvtav1", "-preset", "12", "-pix_fmt", "yuv420p10le", "-c:a", "libopus"],
    "VP9 Vorbis (2006).webm": V + A + ["-c:v", "libvpx-vp9", "-deadline", "realtime", "-cpu-used", "8", "-c:a", "libvorbis"],
    "MPEG2 MP2 (2007).ts": V + A + ["-c:v", "mpeg2video", "-b:v", "6M", "-c:a", "mp2"],
    "XviD MP3 (2008).avi": V + A + ["-c:v", "mpeg4", "-vtag", "XVID", "-c:a", "libmp3lame"],
    "WMV2 WMA (2009).wmv": V + A + ["-c:v", "wmv2", "-b:v", "4M", "-c:a", "wmav2"],
    "H264 DTS SRT (2010).mkv": V + A6 + SUB + X264 + ["-c:a", "dca", "-strict", "-2", "-c:s", "srt"],
    "Two audio tracks (2011).mkv": V + A + A2 + SUB + ["-map", "0", "-map", "1", "-map", "2", "-map", "3", "-metadata:s:a:0", "language=eng",
                                                      "-metadata:s:a:1", "language=deu"] + X264 + ["-c:a:0", "flac", "-c:a:1", "aac", "-c:s", "srt"],
    "ProRes PCM (2012).mov": V + A + ["-t", "15", "-c:v", "prores_ks", "-c:a", "pcm_s16le"],
    "MOV text (2013).mp4": V + A + SUB + X264 + ["-c:a", "aac", "-c:s", "mov_text", "-disposition:s:0", "default"],
}


def pgs():
    """A minimal graphical subtitle (.sup): a white box from second 1 to 50."""
    w, h, out = 200, 40, b""

    def seg(at, kind, data):
        nonlocal out
        out += b"PG" + struct.pack(">IIBH", int(at * 90000), 0, kind, len(data)) + data

    line = b"\x00" + bytes([0x80 | 0x40 | (w >> 8), w & 255, 1]) + b"\x00\x00"
    rle = line * h
    comp = lambda n, state, objs: struct.pack(">HHBHBBBB", 1280, 720, 0x10, n, state, 0, 0, objs)
    seg(1, 0x16, comp(0, 0x80, 1) + struct.pack(">HBBHH", 0, 0, 0, 540, 620))
    seg(1, 0x17, b"\x01" + struct.pack(">BHHHH", 0, 540, 620, w, h))
    seg(1, 0x14, bytes([0, 0, 1, 235, 128, 128, 255]))
    seg(1, 0x15, struct.pack(">HBB", 0, 0, 0xC0) + (len(rle) + 4).to_bytes(3, "big") + struct.pack(">HH", w, h) + rle)
    seg(1, 0x80, b"")
    seg(50, 0x16, comp(1, 0, 0))
    seg(50, 0x17, b"\x01" + struct.pack(">BHHHH", 0, 540, 620, w, h))
    seg(50, 0x80, b"")
    return out


def media():
    (ROOT / "s.srt").parent.mkdir(parents=True, exist_ok=True)
    (ROOT / "s.srt").write_text(SRT)
    jobs = []
    for name, args in MOVIES.items():
        out = MEDIA / "movies" / name.rsplit(".", 1)[0] / name
        if not out.exists():
            out.parent.mkdir(parents=True, exist_ok=True)
            jobs.append(subprocess.Popen([APP / "ffmpeg.exe", "-v", "error", "-y", *args, out], stderr=subprocess.DEVNULL))
    for j in jobs:
        assert j.wait() == 0, j.args
    src = (MEDIA / "movies/H264 AAC (2001)/H264 AAC (2001).mp4").read_bytes()

    def put(path, data):
        p = MEDIA / "movies" / path
        p.parent.mkdir(parents=True, exist_ok=True)
        if not p.exists():
            p.write_bytes(data)

    put("External PGS (2014)/External PGS (2014).mp4", src)
    put("External PGS (2014)/External PGS (2014).default.eng.sup", pgs())
    put("External SRT (2015)/External SRT (2015).mp4", src)
    put("External SRT (2015)/External SRT (2015).default.eng.srt", SRT.encode())
    put("Two versions (2016)/Two versions (2016) - 1080p.mkv", (MEDIA / "movies/HEVC 10bit EAC3 ASS (2003)/HEVC 10bit EAC3 ASS (2003).mkv").read_bytes())
    put("Two versions (2016)/Two versions (2016) - 720p.mp4", src)
    # Broken on purpose: intact header, garbage as content.
    put("Broken file (2017)/Broken file (2017).mkv", b"\x1aE\xdf\xa3" + bytes(range(256)) * 4000)
    put("Remote (2018)/Remote (2018).strm", f"http://127.0.0.1:{FILES}/range/movie.mp4".encode())
    put("Remote without ranges (2019)/Remote without ranges (2019).strm", f"http://127.0.0.1:{FILES}/plain/movie.mkv".encode())
    two = (MEDIA / "movies/Two audio tracks (2011)/Two audio tracks (2011).mkv").read_bytes()
    put("Bad video codec (2021)/Bad video codec (2021) - A.mkv", two.replace(b"V_MPEG4/ISO/AVC", b"V_MPEG4/ISO/AVX", 1))
    put("Bad video codec (2021)/Bad video codec (2021) - B.mp4", src)
    put("Bad audio codec (2022)/Bad audio codec (2022).mkv", two.replace(b"A_FLAC", b"A_FLXX", 1))
    put("Remote flaky (2023)/Remote flaky (2023).strm", f"http://127.0.0.1:{FILES}/flaky/movie.mp4".encode())
    put("Remote gone (2020)/Remote gone (2020).strm", f"http://127.0.0.1:{FILES}/gone/movie.mkv".encode())


class Files(BaseHTTPRequestHandler):
    """The remote end of the .strm items."""
    protocol_version = "HTTP/1.1"

    def do_GET(self):
        kind = self.path.split("/")[1]
        ranged = kind in ("range", "flaky")
        name = "H264 AAC (2001).mp4" if ranged else "Two audio tracks (2011).mkv"
        data = (MEDIA / "movies" / name.rsplit(".", 1)[0] / name).read_bytes()
        if kind == "gone":
            self.send_response(404)
            self.send_header("Content-Length", "0")
            return self.end_headers()
        start, end, r = 0, len(data) - 1, self.headers.get("Range")
        if ranged and r:
            a, _, b = r.removeprefix("bytes=").partition("-")
            start, end = int(a or 0), int(b) if b else end
        self.send_response(206 if ranged and r else 200)
        if ranged:
            self.send_header("Accept-Ranges", "bytes")
            if r:
                self.send_header("Content-Range", f"bytes {start}-{end}/{len(data)}")
        self.send_header("Content-Type", "video/mp4" if ranged else "video/x-matroska")
        self.send_header("Content-Length", str(end - start + 1))
        self.end_headers()
        try:
            if self.command == "GET":
                if kind == "flaky" and end - start > 20_000_000:  # breaks off in the middle
                    end = start + 20_000_000
                    self.close_connection = True
                self.wfile.write(data[start:end + 1])
        except OSError:
            self.close_connection = True

    do_HEAD = do_GET

    def log_message(self, *_):
        pass


def call(method, path, body=None, token=None):
    auth = 'MediaBrowser Client="Setup", Device="Test", DeviceId="setup", Version="1"' + (f', Token="{token}"' if token else "")
    req = urllib.request.Request(BASE + path, None if body is None else json.dumps(body).encode(), {"Authorization": auth, "Content-Type": "application/json", "Accept": "application/json; profile=\"PascalCase\""}, method=method)
    raw = urllib.request.urlopen(req, timeout=60).read()
    return json.loads(raw) if raw else None


def login(name):
    return call("POST", "/Users/AuthenticateByName", {"Username": name, "Pw": "test"})


def configure():
    call("POST", "/Startup/Configuration", {"UICulture": "en-US", "MetadataCountryCode": "US", "PreferredMetadataLanguage": "en"})
    call("GET", "/Startup/User")
    call("POST", "/Startup/User", {"Name": "admin", "Password": "test"})
    call("POST", "/Startup/Complete")
    tok = login("admin")["AccessToken"]
    options = {"LibraryOptions": {"EnableInternetProviders": False, "PathInfos": [{"Path": str(MEDIA / "movies")}],
                                  "TypeOptions": [{"Type": "Movie", "MetadataFetchers": [], "ImageFetchers": []}]}}
    call("POST", "/Library/VirtualFolders?name=Movies&collectionType=movies&refreshLibrary=true", options, tok)
    for name in ("full", "direct", "limited"):
        user = call("POST", "/Users/New", {"Name": name, "Password": "test"}, tok)
        policy = user["Policy"]
        if name != "full":
            policy.update(EnableVideoPlaybackTranscoding=False, EnableAudioPlaybackTranscoding=False, EnablePlaybackRemuxing=False)
        if name == "limited":
            policy["RemoteClientBitrateLimit"] = 1_000_000
        call("POST", f"/Users/{user['Id']}/Policy", policy, tok)


def main():
    media()
    config = DATA / "config" / "network.xml"
    if not config.exists():
        config.parent.mkdir(parents=True, exist_ok=True)
        config.write_text("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<NetworkConfiguration><InternalHttpPort>8098</InternalHttpPort><PublicHttpPort>8098</PublicHttpPort>"
                          "<AutoDiscovery>false</AutoDiscovery><EnableIPv6>false</EnableIPv6><LocalNetworkAddresses><string>127.0.0.1</string></LocalNetworkAddresses></NetworkConfiguration>")
    files = ThreadingHTTPServer(("127.0.0.1", FILES), Files)
    threading.Thread(target=files.serve_forever, daemon=True).start()
    args = [APP / "jellyfin.exe", "--datadir", DATA, "--configdir", DATA / "config", "--cachedir", DATA / "cache", "--logdir", DATA / "log", "--nowebclient"]
    server = subprocess.Popen(args, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        while True:
            assert server.poll() is None, "the server stopped"
            try:
                info = call("GET", "/System/Info/Public")
                if "StartupWizardCompleted" in info:  # missing while it still starts
                    break
            except (OSError, ValueError):
                pass
            time.sleep(0.5)
        if not info["StartupWizardCompleted"]:
            configure()
        print("ready:", BASE, info["Version"], flush=True)
        server.wait()
    except KeyboardInterrupt:
        pass
    finally:
        server.terminate()


if __name__ == "__main__":
    sys.exit(main())
