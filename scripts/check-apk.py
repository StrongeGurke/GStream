#!/usr/bin/env python3
"""Checks what an APK of GStream holds, as far as the licences and F-Droid care.

    python3 scripts/check-apk.py APK arm64-v8a [x86_64]

Fails if a pet picture that may not go into an APK is inside, also when it is built into a library,
if the app asks for other permissions than the ones listed below, if a licence text is missing, if there is code from
Google's or AndroidX libraries, or if the architectures aren't the ones named.
"""
import re
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# The internet, and what music that goes on out of sight needs. All are granted without asking.
PERMISSIONS = {"android.permission." + name for name in
               ("INTERNET", "FOREGROUND_SERVICE", "FOREGROUND_SERVICE_MEDIA_PLAYBACK", "WAKE_LOCK")}
LICENCES = [
    "assets/LICENSE",
    "assets/THIRD_PARTY.md",
    # The notices of the Rust libraries and of the font, which are inside of libgstream.so.
    "assets/licenses/rust-crates.txt",
    "assets/licenses/inter-ofl.txt",
    "assets/native-licenses/mpv-LICENSE.LGPL.txt",
    "assets/native-licenses/ffmpeg-COPYING.LGPLv3.txt",
    "assets/native-licenses/mbedtls-LICENSE.txt",
    "assets/native-licenses/dav1d-COPYING.txt",
    "assets/native-licenses/libass-COPYING.txt",
]


def pictures():
    """Files that must not be in the APK: see docs/F-DROID.md, "Pictures and other assets"."""
    # Poring is a fan picture of a character that belongs to Gravity. The cats may only be passed on
    # inside of GStream.exe.
    return [*sorted((ROOT / "assets" / "pets").rglob("*.png")),
            *sorted((ROOT / "assets" / "pets").rglob("*.json")),
            *sorted((ROOT / "assets" / "pets").rglob("*.gspet"))]


def permissions(manifest):
    """Every permission a binary AndroidManifest names, whichever way its strings are encoded."""
    found = set()
    for text in (manifest.decode("utf-16-le", "ignore"), manifest[1:].decode("utf-16-le", "ignore"),
                 manifest.decode("utf-8", "ignore")):
        found.update(re.findall(r"android\.permission\.[A-Z_0-9]+", text))
    return found


def problems(apk, abis):
    out = []
    with zipfile.ZipFile(apk) as z:
        names = z.namelist()
        forbidden = {p.relative_to(ROOT).as_posix(): p.read_bytes() for p in pictures()}
        if not forbidden:
            out.append("no pet files found in assets/pets: nothing was compared")
        for name in names:
            data = z.read(name)
            out += [f"{name} holds {source}" for source, content in forbidden.items() if content in data]
            if name.startswith("classes") and name.endswith(".dex"):
                out += [f"{name} has code from {who.decode()}" for who in (b"Lcom/google/", b"Landroidx/") if who in data]
        asked = permissions(z.read("AndroidManifest.xml"))
        if asked != PERMISSIONS:
            out.append(f"permissions are {sorted(asked)}, expected {sorted(PERMISSIONS)}")
        out += [f"{name} is missing" for name in LICENCES if name not in names]
        inside = {n.split("/")[1] for n in names if n.startswith("lib/")}
        if inside != set(abis):
            out.append(f"architectures are {sorted(inside)}, expected {sorted(abis)}")
        out += [f"lib/{abi}/{lib} is missing" for abi in abis for lib in ("libgstream.so", "libmpv.so")
                if f"lib/{abi}/{lib}" not in names]
    return out


def main():
    if len(sys.argv) < 3:
        raise SystemExit(__doc__)
    found = problems(sys.argv[1], sys.argv[2:])
    for problem in found:
        print("FAIL:", problem)
    if found:
        raise SystemExit(1)
    print("APK checks passed:", sys.argv[1])


if __name__ == "__main__":
    main()
