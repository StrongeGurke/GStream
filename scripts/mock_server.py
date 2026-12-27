"""Local stand-in for a Jellyfin server, for features the public demo server has no content for.

Forwards to https://demo.jellyfin.org/stable and adds subtitles, media segments, a second
version and Live TV. Run it, then connect GStream to http://127.0.0.1:8097.
"""
import datetime as dt
import json
import re
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

UP = "https://demo.jellyfin.org/stable"
T = 10_000_000
PREFS = {}
SRT = "".join(f"{i+1}\n00:{i*4//60:02}:{i*4%60:02},000 --> 00:{(i*4+3)//60:02}:{(i*4+3)%60:02},500\nSubtitle line {i+1}\n\n" for i in range(200))


def iso(minutes):
    base = dt.datetime.now(dt.timezone.utc).replace(minute=0, second=0, microsecond=0)
    return (base + dt.timedelta(minutes=minutes)).strftime("%Y-%m-%dT%H:%M:%S.0000000Z")


def program(ch, n):
    return {"Id": f"p{ch}-{n}", "Name": f"Show {ch}.{n}", "Type": "Program", "ChannelId": f"ch{ch}", "StartDate": iso(n * 30 * ch),
            "EndDate": iso((n + 1) * 30 * ch), "Overview": "A test program.", "UserData": {}}


def extra(path, body):
    """Answers that replace the upstream ones."""
    if m := re.match(r"/MediaSegments/(\w+)", path):
        seg = lambda kind, a, b: {"Id": kind, "ItemId": m[1], "Type": kind, "StartTicks": a * T, "EndTicks": b * T}
        return {"Items": [seg("Intro", 3, 40), seg("Outro", 80, 88)], "TotalRecordCount": 2, "StartIndex": 0}
    if path.startswith("/LiveTv/Channels"):
        ch = [{"Id": f"ch{i}", "Name": f"Channel {i}", "Type": "TvChannel", "MediaType": "Video", "ChannelNumber": str(i),
               "CurrentProgram": program(i, 0), "UserData": {}} for i in range(1, 9)]
        return {"Items": ch, "TotalRecordCount": len(ch), "StartIndex": 0}
    if path.startswith("/LiveTv/Programs"):
        p = [program(c, n) for c in range(1, 9) for n in range(24 // c)]
        return {"Items": p, "TotalRecordCount": len(p), "StartIndex": 0}
    if path.startswith("/LiveTv/"):
        return {"Items": [], "TotalRecordCount": 0, "StartIndex": 0}
    if path.startswith("/Users/Configuration"):  # never touch the shared demo account
        PREFS.update(json.loads(body))
        return b""
    if path.startswith("/mock.srt"):
        return SRT.encode()


def patch(path, v):
    if path.startswith("/Users/Me"):
        v["Configuration"].update(PREFS)
    if path.startswith("/UserViews"):
        v["Items"].append({"Id": "livetv", "Name": "Live TV", "Type": "UserView", "CollectionType": "livetv", "UserData": {}})
    if re.match(r"/Items/\w+/PlaybackInfo", path):
        for s in v.get("MediaSources", []):
            n = len(s["MediaStreams"])
            for k, (lang, name) in enumerate([("eng", "English"), ("deu", "German (forced)")]):
                s["MediaStreams"].append({"Index": n + k, "Type": "Subtitle", "Codec": "subrip", "Language": lang, "DisplayTitle": name + " - SUBRIP - External",
                                          "IsExternal": True, "IsTextSubtitleStream": True, "SupportsExternalStream": True, "DeliveryMethod": "External",
                                          "DeliveryUrl": f"/mock.srt?{k}"})
    return v


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def handle_all(self):
        n = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(n) if n else None
        if "/socket" in self.path:
            return self.answer(404, b"")
        if (e := extra(self.path, body)) is not None:
            return self.answer(200, e if isinstance(e, bytes) else json.dumps(e).encode())
        keep = {k: v for k, v in self.headers.items() if k.lower() in ("authorization", "content-type", "range", "user-agent")}
        req = urllib.request.Request(UP + self.path, body, keep, method=self.command)
        try:
            up = urllib.request.urlopen(req, timeout=30)
        except urllib.error.HTTPError as err:
            return self.answer(err.code, err.read())
        kind = up.headers.get("Content-Type", "")
        if "json" in kind:
            return self.answer(up.status, json.dumps(patch(self.path, json.loads(up.read() or b"null"))).encode())
        self.send_response(up.status)
        for h in ("Content-Type", "Content-Length", "Content-Range", "Accept-Ranges"):
            if up.headers.get(h):
                self.send_header(h, up.headers[h])
        if not up.headers.get("Content-Length"):
            self.send_header("Connection", "close")
            self.close_connection = True
        self.end_headers()
        while chunk := up.read(1 << 16):
            self.wfile.write(chunk)

    def answer(self, code, data):
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    do_GET = do_POST = do_DELETE = do_HEAD = handle_all

    def log_message(self, *_):
        pass


if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", 8097), Handler).serve_forever()
