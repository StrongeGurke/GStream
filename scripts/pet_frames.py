"""How evenly the pets move, from what a debug build of scripts/drive.sh writes to `pet`.

    python scripts/pet_frames.py target/drive/pet [assets/pets/cats.gspet]

A frame of an animation that lasts 1/9 s must stay for 111 ms. This lists how far the real times are off, how often the
picture was drawn for nothing, and how evenly a walking pet gets on.
"""
import json, statistics as st, sys, zipfile
from pathlib import Path

lines = [l.split() for l in Path(sys.argv[1]).read_text().splitlines()]
pack = sys.argv[2] if len(sys.argv) > 2 else "assets/pets/cats.gspet"
anims = json.loads(zipfile.ZipFile(pack).read("pet.json"))["animations"]
for who in ("screen", "studio"):
    rows = [(float(t), int(a), int(f), float(x), float(y)) for t, w, a, f, x, y in lines if w == who]
    if len(rows) < 3:
        continue
    print(f"== {who}: {len(rows)} drawings in {(rows[-1][0] - rows[0][0]) / 1000:.0f} s")
    gaps = [b[0] - a[0] for a, b in zip(rows, rows[1:])]
    changes = [r for i, r in enumerate(rows) if i == 0 or r[1:] != rows[i - 1][1:]]
    print(f"   {len(changes)} of them showed something new")
    by = {}
    start = rows[0]
    prev = rows[0]
    for r in rows[1:]:
        if r[1:3] != prev[1:3]:
            if start is not rows[0] and r[1] == prev[1] and len(anims[r[1]]["cells"]) > 1:
                by.setdefault(r[1], []).append(r[0] - start[0])
            start = r
        prev = r
    for a, times in sorted(by.items()):
        want = 1000 / anims[a]["fps"]
        off = [t - want for t in times]
        print(f"   {anims[a]['id']:18} {len(times):4} frames, wanted {want:6.1f} ms, got {st.mean(times):6.1f}, off by up to {max(map(abs, off)):5.1f}, spread {st.pstdev(times):5.1f}")
    # Walking: how far it got per drawing, and how long that took.
    moves = [(b[0] - a[0], abs(b[3] - a[3])) for a, b in zip(rows, rows[1:]) if b[3] != a[3] and abs(b[3] - a[3]) < 40]
    if len(moves) > 5:
        t = [m[0] for m in moves]
        v = [m[1] / m[0] * 1000 for m in moves]
        print(f"   walking: a step every {st.mean(t):.1f} ms (spread {st.pstdev(t):.1f}, longest {max(t):.0f}), {st.mean(v):.0f} points/s, spread {st.pstdev(v):.0f}")
