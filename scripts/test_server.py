"""A real, disposable Jellyfin server for playback tests: http://127.0.0.1:8098.

Put the portable server from https://repo.jellyfin.org into target/jf/app/jellyfin, then:
    python scripts/test_server.py          generate media, set up and keep running (Ctrl+C stops)
    python scripts/test_server.py --many   the same with 3000 films and 3000 episodes, to measure search
    python scripts/test_server.py --speed  adds two large films, see scripts/latency.py
    python scripts/test_server.py --art    adds a library with covers: made-up titles and generated
                                           pictures, with progress and favorites for `full`

Accounts, all with the password "test":
    admin       administrator
    full        normal user, everything allowed
    direct      normal user without video transcoding, audio transcoding and remuxing
    limited     like direct, plus a server-side 1 Mbit/s limit for remote clients
Listens on this computer only. Everything lives in target/jf.
"""
import colorsys
import json
import struct
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
import zipfile
import zlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent / "target" / "jf"
APP, MEDIA, DATA = ROOT / "app" / "jellyfin", ROOT / "media", ROOT / "data"
MANY = "--many" in sys.argv
ART = "--art" in sys.argv
if MANY:
    MEDIA, DATA = ROOT / "many", ROOT / "many-data"
READY = None  # called once the server runs
BASE, FILES, TUNER = "http://127.0.0.1:8098", 8099, 8097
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


def pgs(y=620, w=200, times=((1, 50),)):
    """A minimal graphical subtitle (.sup): a white box, from second 1 to 50 unless told otherwise."""
    x, h, out, n = 640 - w // 2, 40, b"", 0

    def seg(at, kind, data):
        nonlocal out
        out += b"PG" + struct.pack(">IIBH", int(at * 90000), 0, kind, len(data)) + data

    line = b"\x00" + bytes([0x80 | 0x40 | (w >> 8), w & 255, 1]) + b"\x00\x00"
    rle = line * h
    comp = lambda n, state, objs: struct.pack(">HHBHBBBB", 1280, 720, 0x10, n, state, 0, 0, objs)
    window = b"\x01" + struct.pack(">BHHHH", 0, x, y, w, h)
    for start, end in times:
        seg(start, 0x16, comp(n, 0x80, 1) + struct.pack(">HBBHH", 0, 0, 0, x, y))
        seg(start, 0x17, window)
        seg(start, 0x14, bytes([0, 0, 1, 235, 128, 128, 255]))
        seg(start, 0x15, struct.pack(">HBB", 0, 0, 0xC0) + (len(rle) + 4).to_bytes(3, "big") + struct.pack(">HH", w, h) + rle)
        seg(start, 0x80, b"")
        seg(end, 0x16, comp(n + 1, 0, 0))
        seg(end, 0x17, window)
        seg(end, 0x80, b"")
        n += 2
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
    if "--speed" in sys.argv:
        big()
    src = (MEDIA / "movies/H264 AAC (2001)/H264 AAC (2001).mp4").read_bytes()

    def put(path, data):
        p = MEDIA / "movies" / path
        p.parent.mkdir(parents=True, exist_ok=True)
        if not p.exists():
            p.write_bytes(data)

    put("External PGS (2014)/External PGS (2014).mp4", src)
    put("External PGS (2014)/External PGS (2014).default.eng.sup", pgs())
    # Two kinds of picture subtitles for both places at once: a short box and a long one.
    often = [(i * 4, i * 4 + 3.5) for i in range(14)]
    put("Picture subtitles (2025)/Picture subtitles (2025).mp4", src)
    put("Picture subtitles (2025)/Picture subtitles (2025).default.eng.sup", pgs(640, 200, often))
    put("Picture subtitles (2025)/Picture subtitles (2025).ger.sup", pgs(560, 400, often))
    put("Picture subtitles (2025)/Picture subtitles (2025).fre.srt", SRT.encode())
    put("External SRT (2015)/External SRT (2015).mp4", src)
    put("External SRT (2015)/External SRT (2015).default.eng.srt", SRT.encode())
    # One track inside, two next to it: for two at the same time.
    put("Subtitles (2024)/Subtitles (2024).mkv", (MEDIA / "movies/HEVC 10bit EAC3 ASS (2003)/HEVC 10bit EAC3 ASS (2003).mkv").read_bytes())
    for code, text in (("ger", "Deutsch"), ("fre", "Français")):
        lines = "".join(f"{n + 1}\n00:00:{n * 5:02},000 --> 00:00:{n * 5 + 5:02},000\n{text} {n + 1}\n\n" for n in range(11))
        put(f"Subtitles (2024)/Subtitles (2024).{code}.srt", lines.encode())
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


def big():
    """Five minutes with the bitrate of a Blu-ray, for measuring. The index is at the end."""
    part = ROOT / "part.mkv"
    if not part.exists():
        ffmpeg(part, "-f", "lavfi", "-i", "testsrc2=s=1920x1080:r=24:d=20,noise=alls=40:allf=t", "-f", "lavfi", "-i", "sine=440:d=20", "-c:v", "libx264",
               "-preset", "ultrafast", "-b:v", "20M", "-maxrate", "20M", "-bufsize", "20M", "-g", "48", "-c:a", "ac3")
    for name in ("Speed (2030).mkv", "Speed (2031).mp4"):
        out = MEDIA / "movies" / name.rsplit(".", 1)[0] / name
        if not out.exists():
            out.parent.mkdir(parents=True, exist_ok=True)
            ffmpeg(out, "-stream_loop", "14", "-i", part, "-c", "copy")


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


CHANNELS = [  # number, name, file, video, audio
    ("1", "Test One HD", "1080i.ts", "H264", "AC3"),
    ("2", "Test Two SD", "576i.ts", "MPEG2", "MPEG"),
    ("3", "No signal", None, "H264", "AC3"),
]


class Tuner(BaseHTTPRequestHandler):
    """A network tuner with two receivers. Speaks the documented HTTP interface of an HDHomeRun."""
    protocol_version = "HTTP/1.1"
    busy = threading.Semaphore(2)

    def answer(self, body):
        data = json.dumps(body).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def refuse(self, why):
        self.send_response(503)
        self.send_header("X-HDHomeRun-Error", why)
        self.send_header("Content-Length", "0")
        self.end_headers()

    def do_GET(self):
        here = f"http://127.0.0.1:{TUNER}"
        if self.path.startswith("/discover.json"):
            return self.answer({"FriendlyName": "HDHomeRun QUATTRO", "ModelNumber": "HDHR5-4DT", "FirmwareName": "hdhomerun5_dvbt", "FirmwareVersion": "20240101",
                                "DeviceID": "12345678", "DeviceAuth": "test", "BaseURL": here, "LineupURL": f"{here}/lineup.json", "TunerCount": 2})
        if self.path.startswith("/lineup.json"):
            return self.answer([{"GuideNumber": n, "GuideName": name, "VideoCodec": v, "AudioCodec": a, "HD": int("HD" in name), "URL": f"{here}/auto/v{n}"} for n, name, _, v, a in CHANNELS])
        channel = next((c for c in CHANNELS if self.path.split("?")[0] == f"/auto/v{c[0]}"), None)
        if not channel:
            return self.send_error(404)
        if not self.busy.acquire(blocking=False):
            return self.refuse("805 All Tuners In Use")
        sender = None
        try:
            if not channel[2]:
                return self.refuse("807 No Video Data")
            sender = subprocess.Popen([APP / "ffmpeg.exe", "-v", "error", "-re", "-stream_loop", "-1", "-i", ROOT / "tv" / channel[2], "-c", "copy", "-f", "mpegts", "-"], stdout=subprocess.PIPE)
            self.send_response(200)
            self.send_header("Content-Type", "video/mpeg")
            self.send_header("Connection", "close")
            self.end_headers()
            while data := sender.stdout.read(188 * 100):
                self.wfile.write(data)
        except OSError:
            pass
        finally:
            self.close_connection = True
            if sender:
                sender.kill()
            self.busy.release()

    def log_message(self, *_):
        pass


def tv():
    """Interlaced broadcasts as they come over the air, and a guide for them."""
    for name, size, video in (("1080i.ts", "1920x1080", ["libx264", "-preset", "veryfast", "-x264opts", "tff=1", "-g", "25"]), ("576i.ts", "720x576", ["mpeg2video", "-b:v", "5M", "-g", "12"])):
        ffmpeg(ROOT / "tv" / name, "-f", "lavfi", "-i", f"testsrc2=s={size}:r=50:d=20", "-f", "lavfi", "-i", "sine=440:d=20", "-vf", "tinterlace=interleave_top,fieldorder=tff,format=yuv420p",
               "-c:v", *video, "-flags", "+ilme+ildct", "-c:a", "ac3" if "1080" in name else "mp2")
    start = int(time.time()) // 3600 * 3600 - 3600
    stamp = lambda t: time.strftime("%Y%m%d%H%M%S +0000", time.gmtime(t))
    out = "".join(f'<channel id="{n}"><display-name>{n}</display-name><display-name>{name}</display-name></channel>' for n, name, *_ in CHANNELS)
    for n, name, *_ in CHANNELS:
        for i in range(48):
            a = start + i * 1800
            out += f'<programme start="{stamp(a)}" stop="{stamp(a + 1800)}" channel="{n}"><title>{name}: Show {i % 6 + 1}</title><desc>Test programme.</desc><episode-num system="xmltv_ns">0.{i}.</episode-num></programme>'
    (ROOT / "tv" / "guide.xml").write_text(f'<?xml version="1.0" encoding="UTF-8"?><tv>{out}</tv>', encoding="utf-8")


def connect_tuner():
    tok = login("admin")["AccessToken"]
    live = call("GET", "/System/Configuration/livetv", None, tok)
    if not live["TunerHosts"]:
        call("POST", "/LiveTv/TunerHosts", {"Type": "hdhomerun", "Url": f"http://127.0.0.1:{TUNER}"}, tok)
        call("POST", "/LiveTv/ListingProviders?validateListings=false", {"Type": "xmltv", "Path": str(ROOT / "tv" / "guide.xml"), "EnableAllTuners": True}, tok)
    task = next(t for t in call("GET", "/ScheduledTasks", None, tok) if t["Key"] == "RefreshGuide")
    call("POST", f"/ScheduledTasks/Running/{task['Id']}", None, tok)


def ffmpeg(out, *args):
    if not out.exists():
        out.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run([APP / "ffmpeg.exe", "-v", "error", "-y", *args, out], check=True)


def rar5(files):
    """A RAR 5 archive without compression, as comics often are."""
    def number(n):
        out = b""
        while n > 127:
            out, n = out + bytes([n & 127 | 128]), n >> 7
        return out + bytes([n])

    def block(head, data=b""):
        head = number(len(head)) + head
        return struct.pack("<I", zlib.crc32(head)) + head + data

    out = b"Rar!\x1a\x07\x01\x00" + block(bytes([1, 0, 0]))
    for name, data in files:
        size = number(len(data))
        out += block(bytes([2, 2]) + size + bytes([4]) + size + bytes([0]) + struct.pack("<I", zlib.crc32(data)) + bytes([0, 1, len(name)]) + name.encode(), data)
    return out + block(bytes([5, 0, 0]))


def pdf(pages):
    kids = " ".join(f"{4 + n * 2} 0 R" for n in range(pages))
    objects = ["<</Type/Catalog/Pages 2 0 R>>", f"<</Type/Pages/Count {pages}/Kids[{kids}]>>", "<</Type/Font/Subtype/Type1/BaseFont/Times-Roman>>"]
    for n in range(pages):
        lines = "".join(f"0 -18 Td (Line {i} of page {n + 1}: small print to judge how sharp the page is drawn, 0123456789.) Tj " for i in range(1, 36))
        draw = f"0.2 0.4 0.8 rg 60 {700 - n * 20} 120 8 re f 0 g BT /F 26 Tf 60 760 Td (Chapter {n + 1}) Tj /F 11 Tf 0 -20 Td {lines}ET"
        objects.append(f"<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Resources<</Font<</F 3 0 R>>>>/Contents {5 + n * 2} 0 R>>")
        objects.append(f"<</Length {len(draw)}>>stream\n{draw}\nendstream")
    out, table = "%PDF-1.4\n", ""
    for n, o in enumerate(objects):
        table += f"{len(out):010} 00000 n \n"
        out += f"{n + 1} 0 obj{o}endobj\n"
    size = len(objects) + 1
    return f"{out}xref\n0 {size}\n0000000000 65535 f \n{table}trailer<</Size {size}/Root 1 0 R>>\nstartxref\n{len(out)}\n%%EOF".encode()


def others():
    """Small shows, music, books and photos."""
    small = ["-f", "lavfi", "-i", "testsrc2=s=640x360:r=24:d=40", "-f", "lavfi", "-i", "sine=440:d=40", "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac"]
    for s, e in ((1, 1), (1, 2), (1, 3), (2, 1)):
        ffmpeg(MEDIA / f"shows/Test Show (2020)/Season {s:02}/Test Show S{s:02}E{e:02}.mkv", *small)
    ffmpeg(MEDIA / "photos/Clip.mp4", *small)
    for n in range(1, 13):
        ffmpeg(MEDIA / f"photos/{'Trip/' if n > 8 else ''}Photo {n:02}.jpg", "-f", "lavfi", "-i", f"testsrc2=s=1600x{900 if n % 3 else 2400}:r=1:d={n}", "-ss", str(n - 1), "-frames:v", "1")
    for album in ("First", "Second"):
        for n in range(1, 4):
            song = MEDIA / f"music/Test Artist/{album} Album/{n:02} {album} Song {n}.mp3"
            ffmpeg(song, "-f", "lavfi", "-i", f"sine={200 * n + 100}:d=30", "-metadata", f"title={album} Song {n}", "-metadata", "artist=Test Artist", "-metadata", "album_artist=Test Artist",
                   "-metadata", f"album={album} Album", "-metadata", f"track={n}", "-metadata", "genre=Test")
            song.with_suffix(".lrc").write_text("".join(f"[00:{i * 3:02}.00]Line {i + 1} of the lyrics\n" for i in range(10)))
    ffmpeg(MEDIA / "books/Test Author/Audio Book/Audio Book.mp3", "-f", "lavfi", "-i", "sine=150:d=1500", "-metadata", "title=Audio Book", "-metadata", "artist=Test Author")
    comic = MEDIA / "books/Test Author/Comic/Comic.cbz"
    if not comic.exists():
        comic.parent.mkdir(parents=True, exist_ok=True)
        with zipfile.ZipFile(comic, "w") as z:
            for n in range(1, 11):
                page = ROOT / "page.png"
                page.unlink(missing_ok=True)
                ffmpeg(page, "-f", "lavfi", "-i", f"testsrc2=s=800x1200:r=1:d={n}", "-ss", str(n - 1), "-frames:v", "1")
                z.write(page, f"{n}.png")  # 10 sorts before 2 unless read as numbers
    rar = MEDIA / "books/Test Author/Rar Comic/Rar Comic.cbr"
    if not rar.exists():
        rar.parent.mkdir(parents=True, exist_ok=True)
        with zipfile.ZipFile(comic) as z:
            rar.write_bytes(rar5([(n, z.read(n)) for n in z.namelist()]))
    document = MEDIA / "books/Test Author/Document/Document.pdf"
    if not document.exists():
        document.parent.mkdir(parents=True, exist_ok=True)
        document.write_bytes(pdf(12))
    book = MEDIA / "books/Test Author/Novel/Novel.epub"
    if not book.exists():
        book.parent.mkdir(parents=True, exist_ok=True)
        with zipfile.ZipFile(book, "w", zipfile.ZIP_DEFLATED) as z:
            z.writestr("mimetype", "application/epub+zip", zipfile.ZIP_STORED)
            z.writestr("META-INF/container.xml", '<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles>'
                       '<rootfile full-path="OEBPS/book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>')
            items = "".join(f'<item id="c{n}" href="text/chapter%20{n}.xhtml" media-type="application/xhtml+xml"/>' for n in range(1, 6))
            spine = "".join(f'<itemref idref="c{n}"/>' for n in range(1, 6))
            z.writestr("OEBPS/book.opf", '<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/">'
                       f'<dc:identifier id="id">test</dc:identifier><dc:title>Novel</dc:title><dc:creator>Test Author</dc:creator><dc:language>en</dc:language></metadata><manifest>{items}</manifest><spine>{spine}</spine></package>')
            for n in range(1, 6):
                text = "".join(f"<p>Paragraph {i} of chapter {n} with <em>emphasis</em>, <strong>weight</strong> &amp; an entity&#8212;enough words to wrap over several lines of the page.</p>" for i in range(1, 25))
                z.writestr(f"OEBPS/text/chapter {n}.xhtml", f'<?xml version="1.0" encoding="utf-8"?><!DOCTYPE html><html xmlns="http://www.w3.org/1999/xhtml"><head><title>x</title><style>p {{ color: red }}</style></head>'
                           f"<body><h1>Chapter {n}</h1>{text}</body></html>")


def many():
    words = "Silent River Golden Night Broken Star Hidden Garden Last Winter Paper Moon Iron Harbor Lost Signal Distant Light".split()
    for n in range(3000):
        name = f"{words[n % 18]} {words[(n * 7 + 3) % 18]} {n} ({1950 + n % 75})"
        put = MEDIA / "movies" / name / f"{name}.strm"
        put.parent.mkdir(parents=True, exist_ok=True)
        put.write_text(f"http://127.0.0.1:{FILES}/range/movie.mp4")
    for n in range(3000):
        show = f"{words[n // 20 % 18]} Series {n // 20}"
        put = MEDIA / "shows" / show / "Season 01" / f"{show} S01E{n % 20 + 1:02}.strm"
        put.parent.mkdir(parents=True, exist_ok=True)
        put.write_text(f"http://127.0.0.1:{FILES}/range/movie.mp4")


# Made up for the tests, as are the pictures: nothing of anybody else's is shown anywhere.
ADJECTIVES = "Amber Quiet Northern Crimson Silver Hollow Electric Velvet Distant Paper Salt Glass".split()
NOUNS = "Harbor Orchard Signal Meridian Lantern Tide Summit Archive Garden Comet Station Voyage".split()
GENRES = ["Adventure", "Drama", "Mystery", "Science Fiction", "Comedy", "Documentary"]
SHOWS_ART = ["The Lighthouse Ledger", "Orbit of Days", "Fieldnotes", "Night Ferry", "Copper Valley", "Signal & Sand"]


def colour(h, l, sat=0.55):
    r, g, b = colorsys.hls_to_rgb(h % 1.0, l, sat)
    return f"0x{int(r * 255):02x}{int(g * 255):02x}{int(b * 255):02x}"


def picture(path, w, h, n):
    """A calm abstract picture: a sky, a sun and two hills, different for every `n`."""
    if path.exists():
        return
    path.parent.mkdir(parents=True, exist_ok=True)
    hue = (n * 0.137) % 1.0
    top, bottom = colour(hue, 0.16), colour(hue + 0.09, 0.46)
    sun = colorsys.hls_to_rgb((hue + 0.5) % 1.0, 0.72, 0.7)
    cx, cy, r = w * (0.3 + (n % 5) * 0.1), h * (0.28 + (n % 3) * 0.07), min(w, h) * 0.17
    hill = lambda base, amp, freq, shift: f"gt(Y,H*{base}+H*{amp}*sin(X/W*{freq}+{shift}))"
    far, near = hill(0.66, 0.07, 5 + n % 4, n), hill(0.80, 0.05, 3 + n % 3, n * 2)
    channel = lambda c, value: (f"{c}='if({near},{c}(X,Y)*0.22,if({far},{c}(X,Y)*0.5,"
                                f"if(lt(hypot(X-{cx:.0f},Y-{cy:.0f}),{r:.0f}),{value * 255:.0f},{c}(X,Y))))'")
    draw = "geq=" + ":".join(channel(c, v) for c, v in zip("rgb", sun))
    source = f"gradients=s={w}x{h}:c0={top}:c1={bottom}:x0=0:y0=0:x1=0:y1={h}:nb_colors=2:d=1:r=1"
    ffmpeg(path, "-f", "lavfi", "-i", source, "-vf", "format=rgb24," + draw, "-frames:v", "1", "-q:v", "3")


def nfo(path, kind, title, year, n):
    if not path.exists():
        genre = GENRES[n % len(GENRES)]
        plot = f"{title} is a made-up {genre.lower()} title that only exists to test the interface."
        rating = 5.8 + (n * 7 % 35) / 10
        path.write_text(f"<{kind}><title>{title}</title><year>{year}</year><genre>{genre}</genre>"
                        f"<rating>{rating}</rating><plot>{plot}</plot></{kind}>")


def art():
    """Films and shows with posters and backdrops, so that the interface has something to show."""
    for n in range(48):
        title = f"{ADJECTIVES[n % 12]} {NOUNS[(n * 5 + n // 12) % 12]}"
        year = 1991 + n * 7 % 34
        folder = MEDIA / "movies" / f"{title} ({year})"
        folder.mkdir(parents=True, exist_ok=True)
        (folder / f"{title} ({year}).strm").write_text(f"http://127.0.0.1:{FILES}/range/movie.mp4")
        nfo(folder / "movie.nfo", "movie", title, year, n)
        picture(folder / "poster.jpg", 600, 900, n)
        picture(folder / "fanart.jpg", 1600, 900, n)
    for n, title in enumerate(SHOWS_ART):
        folder = MEDIA / "shows" / f"{title} (2021)"
        nfo_path = folder / "tvshow.nfo"
        folder.mkdir(parents=True, exist_ok=True)
        nfo(nfo_path, "tvshow", title, 2021, n + 3)
        picture(folder / "poster.jpg", 600, 900, n + 50)
        picture(folder / "fanart.jpg", 1600, 900, n + 50)
        for e in range(1, 9):
            episode = folder / "Season 01" / f"{title} S01E{e:02}.strm"
            episode.parent.mkdir(parents=True, exist_ok=True)
            episode.write_text(f"http://127.0.0.1:{FILES}/range/movie.mp4")
            picture(episode.with_name(f"{title} S01E{e:02}-thumb.jpg"), 960, 540, n * 10 + e)


def lived_in():
    """Something begun, something watched and something liked, so that Home has its rows."""
    session = login("full")
    tok, user = session["AccessToken"], session["User"]["Id"]

    def find(kinds, name=None):
        found = call("GET", f"/Items?userId={user}&recursive=true&includeItemTypes={kinds}&sortBy=SortName"
                     + (f"&searchTerm={urllib.parse.quote(name)}" if name else ""), token=tok)
        return found["Items"]

    films = [f for f in find("Movie") if f["Name"].split()[0] in ADJECTIVES]
    for n, film in enumerate(films[:12]):
        body = {"PlaybackPositionTicks": (8 + n * 3) * 600_000_000, "LastPlayedDate": f"2025-06-{28 - n:02}T20:00:00Z"}
        call("POST", f"/UserItems/{film['Id']}/UserData?userId={user}", body, tok)
    for film in films[12:24]:
        call("POST", f"/UserFavoriteItems/{film['Id']}?userId={user}", token=tok)
    for series in find("Series"):
        if series["Name"] in SHOWS_ART:
            first = call("GET", f"/Shows/{series['Id']}/Episodes?userId={user}&limit=1", token=tok)["Items"]
            call("POST", f"/UserPlayedItems/{first[0]['Id']}?userId={user}", token=tok)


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
    kinds = {"movies": "Movie", "tvshows": "Series,Season,Episode", "music": "MusicAlbum,MusicArtist,Audio", "books": "Book,AudioBook", "homevideos": "Photo,Video"}
    for name, kind, folder in (("Movies", "movies", "movies"), ("Shows", "tvshows", "shows"), ("Music", "music", "music"), ("Books", "books", "books"), ("Photos", "homevideos", "photos")):
        if (MEDIA / folder).exists():
            offline = [{"Type": t, "MetadataFetchers": [], "ImageFetchers": []} for t in kinds[kind].split(",")]
            options = {"LibraryOptions": {"EnableInternetProviders": False, "EnablePhotos": True, "PathInfos": [{"Path": str(MEDIA / folder)}], "TypeOptions": offline}}
            call("POST", f"/Library/VirtualFolders?name={name}&collectionType={kind}&refreshLibrary=false", options, tok)
    call("POST", "/Library/Refresh", None, tok)
    for name in ("full", "direct", "limited"):
        user = call("POST", "/Users/New", {"Name": name, "Password": "test"}, tok)
        policy = user["Policy"]
        if name == "full":
            policy.update(EnableCollectionManagement=True, EnableLiveTvManagement=True)
        else:
            policy.update(EnableVideoPlaybackTranscoding=False, EnableAudioPlaybackTranscoding=False, EnablePlaybackRemuxing=False)
        if name == "limited":
            policy["RemoteClientBitrateLimit"] = 1_000_000
        call("POST", f"/Users/{user['Id']}/Policy", policy, tok)


def settle():
    """Once the library is read: short test files may be resumed, and `full` has a history."""
    tok = login("admin")["AccessToken"]
    config = call("GET", "/System/Configuration", token=tok)
    config.update(MinResumeDurationSeconds=0, MinResumePct=1, MaxResumePct=99)
    call("POST", "/System/Configuration", config, tok)
    end = time.time() + 600
    while time.time() < end:
        films = call("GET", "/Items?recursive=true&includeItemTypes=Movie", token=tok)["TotalRecordCount"]
        shows = call("GET", "/Items?recursive=true&includeItemTypes=Episode", token=tok)["TotalRecordCount"]
        tasks = call("GET", "/ScheduledTasks", token=tok)
        if films > 48 and shows >= 48 and all(t["State"] == "Idle" for t in tasks if t["Key"] == "RefreshLibrary"):
            break
        time.sleep(3)
    lived_in()


def main():
    if MANY:
        many()
    else:
        media()
        others()
        tv()
        if ART:
            art()
    config = DATA / "config" / "network.xml"
    if not config.exists():
        config.parent.mkdir(parents=True, exist_ok=True)
        config.write_text("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<NetworkConfiguration><InternalHttpPort>8098</InternalHttpPort><PublicHttpPort>8098</PublicHttpPort>"
                          "<AutoDiscovery>false</AutoDiscovery><EnableIPv6>false</EnableIPv6><LocalNetworkAddresses><string>127.0.0.1</string></LocalNetworkAddresses></NetworkConfiguration>")
    files = ThreadingHTTPServer(("127.0.0.1", FILES), Files)
    threading.Thread(target=files.serve_forever, daemon=True).start()
    tuner = ThreadingHTTPServer(("127.0.0.1", TUNER), Tuner)
    threading.Thread(target=tuner.serve_forever, daemon=True).start()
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
        elif not READY:
            call("POST", "/Library/Refresh", None, login("admin")["AccessToken"])  # new test media
        if ART:
            settle()
        if READY:
            READY()
        elif not MANY:
            connect_tuner()
        print("ready:", BASE, info["Version"], flush=True)
        server.wait()
    except KeyboardInterrupt:
        pass
    finally:
        server.terminate()


if __name__ == "__main__":
    sys.exit(main())
