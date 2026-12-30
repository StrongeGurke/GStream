"""A server that misbehaves, and somebody who clicks at random. Looks for crashes and hangs.

    python scripts/test_chaos.py proxy              http://127.0.0.1:8103 in front of port 8098
    python scripts/test_chaos.py monkey DIR [N]     N random actions for the app of drive.sh in DIR

The proxy behaves while the file target/chaos.off exists, so that somebody can sign in first.
The monkey only clicks below the navigation and the tabs of the settings, so that it can't sign out
or erase anything. Sign in through the proxy with the profile, then run both and read the app's log.
"""
import random
import sys
import time
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

PORT, SERVER = 8103, "http://127.0.0.1:8098"
CALM = Path(__file__).resolve().parent.parent / "target" / "chaos.off"
# What happens to a request, and how often.
FATES = {"pass": 60, "slow": 10, "error": 8, "gone": 5, "garbage": 7, "cut": 5, "drop": 5}
JUNK = [b"", b"null", b"[]", b"{}", b"<html>oops</html>", b'{"Items":null}', b'{"Items":[{"Id":1}]}', b'{"Items":[{}]}',
        b'{"Items":[{"Id":"x","Name":null,"Type":"?","RunTimeTicks":-1,"ProductionYear":99999}],"TotalRecordCount":-5}']
TERMS = ["", " ", "a", "Test", "%", "&x=1", "../..", "\"quoted\"", "O'Brien", "日本語", "🎬🐕", "local:", "-1", "x" * 400]


class Proxy(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def send(self, status, body, headers=()):
        self.send_response(status)
        for name, value in headers:
            self.send_header(name, value)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    def handle_one(self):
        length = int(self.headers.get("Content-Length") or 0)
        data = self.rfile.read(length) if length else None
        fate = "pass" if CALM.exists() else random.choices(list(FATES), FATES.values())[0]
        if fate == "drop" or "/socket" in self.path:
            self.close_connection = True
            return
        if fate == "error":
            return self.send(random.choice([500, 502, 503, 429]), b"no")
        if fate == "gone":
            return self.send(404, b"")
        if fate == "slow":
            time.sleep(random.uniform(2, 12))
        headers = {k: v for k, v in self.headers.items() if k.lower() not in ("host", "connection", "accept-encoding")}
        try:
            res = urllib.request.urlopen(urllib.request.Request(SERVER + self.path, data, headers, method=self.command), timeout=60)
        except urllib.error.HTTPError as e:
            res = e
        body = res.read()
        keep = [(k, v) for k, v in res.headers.items() if k.lower() in ("content-type", "content-range", "accept-ranges")]
        if fate == "garbage":
            body = random.choice(JUNK)
        if fate == "cut":
            # Announces more than arrives.
            self.send_response(res.status)
            self.send_header("Content-Length", str(len(body) + 100))
            self.end_headers()
            self.wfile.write(body[: len(body) // 2])
            self.close_connection = True
            return
        self.send(res.status, body, keep)

    def safe(self):
        try:
            self.handle_one()
        except OSError:
            self.close_connection = True

    do_GET = do_POST = do_DELETE = do_HEAD = safe


def monkey(folder, count):
    point = lambda: (random.randint(20, 1330), random.randint(260, 780))
    with open(Path(folder) / "input", "a", encoding="utf-8") as out:
        def do(line, pause=0.0):
            out.write(line + "\n")
            out.flush()
            time.sleep(pause or random.choice([0.02, 0.05, 0.1, 0.3, 0.9]))

        for n in range(count):
            act = random.choices(["click", "wheel", "back", "home", "search", "drag", "double", "burst"],
                                 [34, 14, 14, 8, 10, 10, 5, 5])[0]
            x, y = point()
            if act == "click":
                do(f"click {x} {y}")
            elif act == "wheel":
                do(f"move {x} {y}")
                do(f"wheel {random.choice([-2000, -600, -120, 120, 600, 2000])}")
            elif act == "back":
                do("key Escape")
            elif act == "home":
                do("key ctrl+H")
            elif act == "search":
                do("key ctrl+F", 0.4)
                do("key ctrl+A")
                do("type " + random.choice(TERMS))
            elif act == "drag":
                do(f"down {x} {y}", 0.02)
                for _ in range(random.randint(2, 12)):
                    x, y = point()
                    do(f"move {x} {y}", 0.02)
                do(f"up {x} {y}")
            elif act == "double":
                do(f"click {x} {y}", 0.02)
                do(f"click {x} {y}")
            else:
                for _ in range(15):
                    do(random.choice([f"click {x} {y}", "key Escape"]), 0.01)
            if n % 100 == 99:
                print(n + 1, "actions", flush=True)


if __name__ == "__main__":
    if sys.argv[1] == "proxy":
        ThreadingHTTPServer(("127.0.0.1", PORT), Proxy).serve_forever()
    else:
        monkey(sys.argv[2], int(sys.argv[3]) if len(sys.argv) > 3 else 600)
