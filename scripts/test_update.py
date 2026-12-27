"""Stands in for GitHub, to try the updater with debug builds: http://127.0.0.1:8111.

    python scripts/test_update.py VERSION EXE [KIND]

EXE is a debug build with that version in Cargo.toml. KIND is what to publish:
    good       a proper release (default)
    changed    the archive was changed after signing
    unsigned   no signature
    foreign    signed with another key
    slow       good, but 2 MB/s
Prints what to set for GStream. The key only lives as long as this script.
"""
import hashlib
import io
import json
import subprocess
import sys
import tempfile
import time
import zipfile
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PORT = 8111
version, exe, kind = sys.argv[1], Path(sys.argv[2]), (sys.argv[3:] or ["good"])[0]


def openssl(*args, data=None):
    return subprocess.run(["openssl", *args], input=data, capture_output=True, check=True).stdout


def key(folder, name):
    pem = Path(folder) / name
    pem.write_bytes(openssl("genpkey", "-algorithm", "ed25519"))
    return pem, openssl("pkey", "-in", str(pem), "-pubout", "-outform", "DER")[-32:].hex()


def archive():
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, compresslevel=1) as z:
        z.write(exe, "GStream/GStream.exe")
        z.write(ROOT / "vendor" / "libmpv-2.dll", "GStream/libmpv-2.dll")
        z.write(ROOT / "THIRD_PARTY.md", "GStream/THIRD_PARTY.md")
        z.writestr("GStream/licenses/from-the-update.txt", version)
    return out.getvalue()


with tempfile.TemporaryDirectory() as folder:
    pem, public = key(folder, "a.pem")
    name = f"GStream-{version}-portable-x64.zip"
    data = archive()
    sums = f"{hashlib.sha256(data).hexdigest()}  {name}\n".encode()
    (Path(folder) / "sums").write_bytes(sums)
    signer = key(folder, "b.pem")[0] if kind == "foreign" else pem
    signature = openssl("pkeyutl", "-sign", "-rawin", "-inkey", str(signer), "-in", str(Path(folder) / "sums"))
if kind == "changed":
    data = data[:5000] + bytes([data[5000] ^ 1]) + data[5001:]
FILES = {name: data, "SHA256SUMS.txt": sums, "SHA256SUMS.txt.sig": signature}
if kind == "unsigned":
    del FILES["SHA256SUMS.txt.sig"]
NOTES = "**New**\n- A test release with **bold** text, `code` and a [link](https://example.org)\n- Another point\n\n**Fixed**\n- Nothing, really"
LIST = [{"tag_name": f"v{version}", "published_at": "2026-12-28T10:00:00Z", "body": NOTES}, {"tag_name": "deps", "prerelease": True}]


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_):
        print(self.command, self.path, flush=True)

    def do_GET(self):
        path = self.path.split("?")[0]
        if path == "/api":
            body = json.dumps(LIST).encode()
        else:
            body = FILES.get(path.rsplit("/", 1)[-1]) if path.startswith(f"/download/v{version}/") else None
        self.send_response(200 if body is not None else 404)
        self.send_header("Content-Length", str(len(body or b"")))
        self.end_headers()
        step = 1 << 20
        for i in range(0, len(body or b""), step):
            self.wfile.write(body[i : i + step])
            if kind == "slow":
                time.sleep(0.5)


print(f"GSTREAM_UPDATES=http://127.0.0.1:{PORT} GSTREAM_UPDATE_KEY={public}", flush=True)
ThreadingHTTPServer(("127.0.0.1", PORT), Handler).serve_forever()
