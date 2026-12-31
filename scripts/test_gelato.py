"""The disposable server of test_server.py with the Gelato plugin, a stand-in for AIOStreams and a
stand-in for Seerr: http://127.0.0.1:8098, everything in target/jf.

    python scripts/test_gelato.py      set up and keep running (Ctrl+C stops)

The plugin is the released one. The addon knows two films that are not on the server: "Gelato Dream"
has a stream, "Gelato Ghost" has none. Seerr listens on http://127.0.0.1:5055 and accepts the user
admin with the password test; what is requested is printed. Run test_server.py once before, it makes
the media.
"""
import base64
import hashlib
import io
import json
import struct
import threading
import time
import urllib.parse
import urllib.request
import zipfile
import zlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import test_server as t
from test_plugins import Handler, wait

VERSION = "0.26.33.0"
RELEASE = f"https://github.com/lostb1t/Gelato/releases/download/v{VERSION}/gelato_{VERSION}"
PLUGIN = "94ea4e14-8163-4989-96fe-0a2094bc2d6a"
# Where Seerr usually listens, so GStream finds and connects it by itself.
ADDON, SEERR = 8101, 5055
CLIP = t.ROOT / "media" / "movies" / "H264 AAC (2001)" / "H264 AAC (2001).mp4"
NEXT = time.localtime().tm_year + 1
TITLES = {
    "tt9000001": {"name": "Gelato Dream", "year": 2021, "tmdb": 9000001, "streams": True},
    "tt9000002": {"name": "Gelato Ghost", "year": 2022, "tmdb": 9000002, "streams": False},
    # Not out yet, but Gelato has an entry with sources (of something else), and Seerr calls it available.
    "tt9000004": {"name": "Gelato Tomorrow", "year": NEXT, "tmdb": 9000004, "streams": True, "day": f"{NEXT}-04-28", "status": 5},
}


# What only Seerr knows: some asked for already, one that the server has.
WISHES = [
    {"name": "Wish on its Way", "year": 2024, "tmdb": 9000010, "status": 3, "genres": [18]},
    {"name": "Wish Requested", "year": 2025, "tmdb": 9000011, "status": 2, "genres": [35]},
    {"name": "Wish Nobody Made", "year": 2023, "tmdb": 9000012, "genres": [27]},
    {"name": "H264 AAC", "year": 2001, "tmdb": 9000013, "genres": [18]},
    {"name": "Wish for Next Year", "year": NEXT, "tmdb": 9000014, "genres": [878], "day": f"{NEXT}-05-07"},
    {"name": "Wish Refused", "year": NEXT, "tmdb": 9000015, "genres": [27], "day": f"{NEXT}-06-01"},
]


def meta(ident):
    title = TITLES[ident]
    return {"id": ident, "type": "movie", "name": title["name"], "imdb_id": ident, "_tmdbId": str(title["tmdb"]),
            "releaseInfo": str(title["year"]), "year": title["year"], "released": f"{title['year']}-03-01T00:00:00.000Z",
            "description": "A film that only the stand-in addon knows.", "genres": ["Drama"], "runtime": "1 min"}


class Addon(Handler):
    def do_GET(self):
        path = urllib.parse.unquote(urllib.parse.urlsplit(self.path).path)
        print("addon:", path, flush=True)
        if path == "/manifest.json":
            catalog = lambda kind: {"type": kind, "id": "search", "name": "Search", "extra": [{"name": "search"}]}
            return self.data({"id": "test.addon", "name": "Test", "version": "1.0.0", "types": ["movie", "series"],
                              "resources": [{"name": n, "types": ["movie", "series"], "idPrefixes": ["tt"]} for n in ("catalog", "meta", "stream")],
                              "catalogs": [catalog("movie"), catalog("series")]})
        if path == "/clip.mp4":
            return self.file(CLIP)
        parts = path.strip("/").removesuffix(".json").split("/")
        if parts[0] == "catalog":
            term = parts[-1].removeprefix("search=").lower()
            found = [meta(i) for i, x in TITLES.items() if parts[1] == "movie" and term in x["name"].lower()]
            return self.data({"metas": found})
        ident = parts[-1]
        if ident not in TITLES:
            return self.data({"error": "not found"}, 404)
        if parts[0] == "meta":
            return self.data({"meta": meta(ident)})
        if parts[0] == "stream":
            time.sleep(4)  # as long as a real search, so that the waiting can be seen
            streams = [{"name": "Test 1080p", "title": "Gelato.Dream.2021.1080p.mp4", "url": f"http://127.0.0.1:{ADDON}/clip.mp4",
                        "behaviorHints": {"filename": "Gelato.Dream.2021.1080p.mp4"}}] if TITLES[ident]["streams"] else []
            return self.data({"streams": streams})
        self.data({"error": "not found"}, 404)


# Accounts of the server, filled in by `setup`, for the requests below.
PEOPLE = {}


def person(number, name, rights):
    return {"id": number, "displayName": name, "permissions": rights, "jellyfinUserId": PEOPLE.get(name, "")}


def requests(tmdb):
    """Who asked: one request an administrator approved, one that was approved as it was made."""
    full, admin = person(5, "full", 32), person(1, "admin", 2)
    made = {"status": 2, "createdAt": "2026-01-02T10:00:00.000Z", "seasons": []}
    if tmdb == 9000001:
        return [{**made, "requestedBy": full, "modifiedBy": admin}]
    if tmdb == 9000004:
        return [{**made, "requestedBy": admin, "modifiedBy": admin}]
    return []


def listed(ident, title, status=None):
    entry = {"id": title["tmdb"], "mediaType": "movie", "title": title["name"], "releaseDate": title.get("day", f"{title['year']}-03-01"),
             "overview": "From the stand-in for Seerr.", "voteAverage": 7.4, "genreIds": title.get("genres", [18])}
    if status:
        entry["mediaInfo"] = {"status": status}
    return entry


class Seerr(Handler):
    def signed_in(self):
        return "connect.sid=test" in self.headers.get("Cookie", "")

    def do_GET(self):
        url = urllib.parse.urlsplit(self.path)
        path = url.path.removeprefix("/api/v1")
        if path == "/status":
            return self.data({"version": "test", "commitTag": "test"})
        if not self.signed_in():
            return self.data({"message": "not signed in"}, 403)
        if path == "/auth/me":
            return self.data({"id": 1, "permissions": 2})
        everything = [listed(i, x, x.get("status")) for i, x in TITLES.items()] + [listed("", x, x.get("status")) for x in WISHES]
        if path == "/request":
            # Like the real one: only numbers, and one that was declined.
            asked = [{"type": "movie", "status": 2, "media": {"tmdbId": x["tmdb"], "status": x["status"]}} for x in WISHES if x.get("status")]
            return self.data({"results": asked + [{"type": "movie", "status": 3, "media": {"tmdbId": 9000001}}]})
        if path.startswith("/movie/"):
            found = [e for e in everything if str(e["id"]) == path.split("/")[-1]]
            if not found:
                return self.data({"message": "not found"}, 404)
            info = {**found[0].get("mediaInfo", {}), "requests": requests(found[0]["id"])}
            return self.data({**found[0], "mediaInfo": info})
        if path == "/search":
            term = urllib.parse.unquote(dict(p.split("=", 1) for p in url.query.split("&"))["query"]).lower()
            # The real one finds a title by its number of IMDb.
            if term.startswith("imdb:"):
                return self.data({"results": [listed(i, x) for i, x in TITLES.items() if i == term[5:]]})
            extra = listed("", {"tmdb": 9000003, "name": "Gelato Unknown", "year": 2020}, 2)
            return self.data({"results": [e for e in everything + [extra] if term in e["title"].lower()]})
        if path.startswith("/discover/tv"):
            return self.data({"results": []})
        if path.startswith("/discover/"):
            return self.data({"results": everything})
        self.data({"message": "not found"}, 404)

    def do_POST(self):
        path = self.path.removeprefix("/api/v1")
        body = json.loads(self.rfile.read(int(self.headers.get("Content-Length", 0))) or b"{}")
        if path == "/auth/jellyfin/quickconnect/initiate":
            q = t.call("POST", "/QuickConnect/Initiate")
            return self.data({"code": q["Code"], "secret": q["Secret"]})
        quick = path == "/auth/jellyfin/quickconnect/authenticate"
        if quick:
            try:
                print("seerr quick connect:", t.call("POST", "/Users/AuthenticateWithQuickConnect", {"Secret": body["secret"]})["User"]["Name"], flush=True)
            except OSError:
                return self.data({"message": "not allowed"}, 403)
        if quick or path == "/auth/jellyfin":
            if not quick and (body.get("username"), body.get("password")) != ("admin", "test"):
                return self.data({"message": "wrong"}, 401)
            self.send_response(200)
            self.send_header("Set-Cookie", "connect.sid=test; Path=/; HttpOnly")
            self.send_header("Content-Length", "2")
            self.end_headers()
            self.wfile.write(b"{}")
            return
        if path == "/request" and self.signed_in():
            print("seerr request:", json.dumps(body), flush=True)
            time.sleep(1.2)
            if body["mediaId"] == 9000015:
                return self.data({"message": "Movie Quota exceeded."}, 403)
            for x in [*WISHES, *TITLES.values()]:
                if x["tmdb"] == body["mediaId"]:
                    x["status"] = max(x.get("status", 0), 2)
            return self.data({"id": 1, "status": 1, "media": {"status": 2}}, 201)
        if path == "/auth/logout":
            return self.data({"status": "ok"})
        self.data({"message": "not found"}, 404)


def install(data):
    to = data / "plugins" / f"Gelato_{VERSION}"
    if to.exists():
        return
    raw = urllib.request.urlopen(RELEASE + ".zip", timeout=120).read()
    md5 = urllib.request.urlopen(RELEASE + ".md5", timeout=60).read().decode().split()[0]
    assert hashlib.md5(raw).hexdigest() == md5.lower(), "Gelato download"
    zipfile.ZipFile(io.BytesIO(raw)).extractall(to)


def setup(tok):
    folders = {}
    for name, kind in (("Gelato Movies", "movies"), ("Gelato Shows", "tvshows")):
        folder = t.ROOT / "gelato" / kind
        folder.mkdir(parents=True, exist_ok=True)
        folders[kind] = folder
        if not any(f["Name"] == name for f in t.call("GET", "/Library/VirtualFolders", token=tok)):
            offline = [{"Type": k, "MetadataFetchers": [], "ImageFetchers": []} for k in ("Movie", "Series", "Season", "Episode")]
            options = {"LibraryOptions": {"EnableInternetProviders": False, "PathInfos": [{"Path": str(folder)}], "TypeOptions": offline}}
            t.call("POST", f"/Library/VirtualFolders?name={urllib.parse.quote(name)}&collectionType={kind}&refreshLibrary=false", options, tok)
    path = f"/Plugins/{PLUGIN}/Configuration"
    config = wait("Gelato", lambda: t.call("GET", path, token=tok))
    config.update(Url=f"http://127.0.0.1:{ADDON}/manifest.json", MoviePath=str(folders["movies"]), SeriesPath=str(folders["tvshows"]),
                  RecommendedRemoteTitles=False, PersonRemoteTitles=False)
    t.call("POST", path, config, tok)
    t.call("POST", "/Library/Refresh", None, tok)
    taste(tok)
    accounts(tok)
    print("Gelato is set up", flush=True)


def picture(color):
    """A plain square, as the picture of an account."""
    raw = b"".join(b"\x00" + bytes(color) * 64 for _ in range(64))
    chunk = lambda name, data: struct.pack(">I", len(data)) + name + data + struct.pack(">I", zlib.crc32(name + data))
    head = struct.pack(">IIBBBBB", 64, 64, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", head) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")


def accounts(tok):
    colors = {"admin": (196, 72, 56), "full": (52, 120, 190)}
    for user in t.call("GET", "/Users", token=tok):
        PEOPLE[user["Name"]] = user["Id"]
        if user["Name"] in colors:
            send = urllib.request.Request(f"{t.BASE}/UserImage?userId={user['Id']}", base64.b64encode(picture(colors[user["Name"]])),
                                          {"Authorization": f'MediaBrowser Token="{tok}"', "Content-Type": "image/png"}, method="POST")
            urllib.request.urlopen(send, timeout=30)


def taste(tok):
    """Genres, people and ratings for the films, and a history for admin, so that suggestions have something to go by."""
    me = t.call("GET", "/Users/Me", token=tok)["Id"]
    films = t.call("GET", "/Items?recursive=true&includeItemTypes=Movie&sortBy=SortName", token=tok)["Items"]
    kinds = [["Drama", "Crime"], ["Comedy"], ["Horror", "Thriller"], ["Drama", "Romance"]]
    for n, film in enumerate(f for f in films if not f["Name"].startswith("Gelato")):
        item = t.call("GET", f"/Items/{film['Id']}?userId={me}", token=tok)
        people = [{"Name": f"Actor {n % 3}", "Type": "Actor", "Role": "x"}, {"Name": f"Director {n % 5}", "Type": "Director"}]
        item.update(Genres=kinds[n % 4], People=people, CommunityRating=6 + n % 4)
        t.call("POST", f"/Items/{film['Id']}", item, tok)
        if n % 4 == 0 and n < 16:
            t.call("POST", f"/UserPlayedItems/{film['Id']}?userId={me}", None, tok)


def main():
    t.DATA = t.ROOT / "gelato-data"
    install(t.DATA)
    for port, handler in ((ADDON, Addon), (SEERR, Seerr)):
        threading.Thread(target=ThreadingHTTPServer(("127.0.0.1", port), handler).serve_forever, daemon=True).start()
    t.READY = lambda: setup(t.login("admin")["AccessToken"])
    t.main()


if __name__ == "__main__":
    main()
