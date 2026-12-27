"""The disposable server of test_server.py with the released Trakt plugin: http://127.0.0.1:8098.

    python scripts/test_trakt.py            set up and keep running (Ctrl+C stops)

No Trakt account is involved. trakt.tv is replaced by a stand-in on this PC: the plugin's address of it
is overwritten in the unpacked copy, the rest is the original. Run test_server.py once before.
    http://127.0.0.1:8112/__approve   what entering the code on trakt.tv/activate does
    http://127.0.0.1:8112/__log       everything the plugin sent, without its tokens
"""
import hashlib
import io
import json
import shutil
import threading
import urllib.request
import zipfile
from http.server import ThreadingHTTPServer

import test_plugins as p
import test_server as t

URL = "https://github.com/jellyfin/jellyfin-plugin-trakt/releases/download/v33/trakt_33.0.0.0.zip"
SHA256 = "24bfc26881041d4827f439c26fb640f5a618380e44dfd30d36d41a44fe5ed846"
PLUGIN = "4fe3201e-d6ae-4f2e-8917-e12bda571281"
REAL, OURS = "https://api.trakt.tv", "http://127.1:8112/aa"  # of the same length
MEDIA = {
    "movies/Known Film (2003) [tmdbid-603]/Known Film (2003) [tmdbid-603].mkv": "H264 AAC (2001).mp4",
    "movies/Other Film (2010) [tmdbid-604]/Other Film (2010) [tmdbid-604].mkv": "H264 AAC (2001).mp4",
    "shows/Known Show (2008) [tmdbid-1396]/Season 01/Known Show S01E01.mkv": "H264 AAC (2001).mp4",
}
TOKENS = {"access_token": "fake-access-token", "refresh_token": "fake-refresh-token", "expires_in": 7776000,
          "token_type": "bearer", "scope": "public", "created_at": 1700000000}
WHEN = "2026-12-01T10:00:00.000Z"
FILM = {"title": "Known Film", "year": 2003, "ids": {"trakt": 1, "slug": "known-film", "imdb": None, "tmdb": 603}}


class Trakt(p.Handler):
    approved, log = False, []

    def handle_any(self):
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        path = self.path.split("?")[0].removeprefix("/aa")
        if path == "/__approve":
            Trakt.approved = True
            return self.data({"approved": True})
        if path == "/__log":
            return self.data(Trakt.log)
        sent = json.loads(body) if body else None
        secret = path.startswith("/oauth")
        Trakt.log.append({"call": f"{self.command} {path}", "body": "(hidden)" if secret else sent})
        if path == "/oauth/device/code":
            Trakt.approved = False
            return self.data({"device_code": "fake-device-code", "user_code": "ABCD1234", "verification_url": "https://trakt.tv/activate",
                              "expires_in": 600, "interval": 1})
        if path == "/oauth/device/token":
            return self.data(TOKENS) if Trakt.approved else self.data({}, 400)
        if path.startswith("/oauth"):
            return self.data(TOKENS if path == "/oauth/token" else {})
        if self.headers.get("Authorization") != "Bearer " + TOKENS["access_token"]:
            return self.data({}, 401)
        if path == "/sync/last_activities":
            kind = {k: WHEN for k in ("watched_at", "collected_at", "rated_at", "paused_at", "hidden_at", "commented_at")}
            return self.data({"all": WHEN, "movies": kind, "episodes": kind, "shows": kind, "seasons": kind})
        if path == "/sync/watched/movies":
            return self.data([{"plays": 1, "last_watched_at": WHEN, "last_updated_at": WHEN, "movie": FILM}])
        if path == "/recommendations/movies":
            return self.data([FILM, {"title": "Not Here", "year": 2020, "ids": {"trakt": 2, "slug": "not-here", "tmdb": 99}}])
        if path == "/recommendations/shows":
            return self.data([{"title": "Known Show", "year": 2008, "ids": {"trakt": 3, "slug": "known-show", "tmdb": 1396}}])
        if self.command == "GET":
            return self.data([])
        nothing = {"movies": [], "shows": [], "seasons": [], "episodes": [], "people": []}
        self.data({"added": {"movies": 1, "episodes": 0}, "not_found": nothing, "action": "start", "progress": 1}, 201)

    do_GET = do_POST = do_DELETE = handle_any


def install(data):
    to = data / "plugins" / "Trakt_33.0.0.0"
    if to.exists():
        return
    raw = urllib.request.urlopen(URL, timeout=60).read()
    assert hashlib.sha256(raw).hexdigest() == SHA256
    zipfile.ZipFile(io.BytesIO(raw)).extractall(to)
    dll = to / "Trakt.dll"
    code = dll.read_bytes()
    old, new = REAL.encode("utf-16-le"), OURS.encode("utf-16-le")
    assert len(old) == len(new) and old in code
    dll.write_bytes(code.replace(old, new))


def main():
    root = t.ROOT / "trakt-media"
    for name, source in MEDIA.items():
        to = root / name
        if not to.exists():
            to.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(p.film(source), to)
    data = t.ROOT / "trakt-data"
    install(data)
    threading.Thread(target=ThreadingHTTPServer(("127.0.0.1", 8112), Trakt).serve_forever, daemon=True).start()
    t.MEDIA, t.DATA, t.MANY = root, data, True
    t.many = lambda: None
    t.READY = lambda: print("trakt:", t.call("GET", "/Plugins", token=t.login("admin")["AccessToken"])[0]["Status"], flush=True)
    t.main()


if __name__ == "__main__":
    main()
