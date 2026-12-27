"""Checks where symbols really are on a screenshot.

  symbols.py PROFILE_DIR SHOT.png [...]

A debug build that runs under `drive.sh` writes the wanted center of every symbol next to
each screenshot. This finds the painted pixels around each one and prints how far their middle is from
there, in physical pixels. Rounding to whole pixels allows up to half a pixel, plus as much for
the blurred edge. Run it on a screen where nothing moves.
"""
import pathlib
import struct
import sys
import zlib


def read_png(path):
    """Rows of (r, g, b), for the 8 bit files that shot.ps1 writes."""
    data, at, packed = path.read_bytes(), 8, b""
    while at < len(data):
        size, kind = struct.unpack(">I4s", data[at:at + 8])
        if kind == b"IHDR":
            width, height, _, color = struct.unpack(">IIBB", data[at + 8:at + 18])
        elif kind == b"IDAT":
            packed += data[at + 8:at + 8 + size]
        at += size + 12
    n, raw = {2: 3, 6: 4}[color], zlib.decompress(packed)
    stride, before, rows = width * n, bytearray(width * n), []
    for y in range(height):
        start = y * (stride + 1)
        how, row = raw[start], bytearray(raw[start + 1:start + 1 + stride])
        if how == 1:
            for i in range(n, stride):
                row[i] = (row[i] + row[i - n]) & 255
        elif how == 2:
            row = bytearray((a + b) & 255 for a, b in zip(row, before))
        elif how == 3:
            for i in range(stride):
                row[i] = (row[i] + ((row[i - n] if i >= n else 0) + before[i]) // 2) & 255
        elif how == 4:
            for i in range(stride):
                a, c = (row[i - n], before[i - n]) if i >= n else (0, 0)
                b = before[i]
                pa, pb, pc = abs(b - c), abs(a - c), abs(a + b - 2 * c)
                row[i] = (row[i] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        rows.append([tuple(row[i:i + 3]) for i in range(0, stride, n)])
        before = row
    return rows

folder = pathlib.Path(sys.argv[1])
image = read_png(folder / sys.argv[2])
left, top0 = map(int, (folder / (sys.argv[2] + ".origin")).read_text(encoding="utf-8-sig").split())
# The triangles are centered by area, see OPTICAL in symbol.rs.
OPTICAL = {"e3d0": 0.094, "e6a6": 0.062, "e6a8": -0.062}
worst, bad, skipped = 0.0, 0, 0
for line in sorted(set((folder / (sys.argv[2] + ".symbols")).read_text().split("\n"))):
    if not line:
        continue
    code, x, y, size = line.split()
    x, y, size = float(x) + left, float(y) + top0, float(size)
    half = size * 0.55
    box = [int(x - half), int(y - half), int(x + half) + 1, int(y + half) + 1]
    if box[0] < 0 or box[1] < 0 or box[2] > len(image[0]) or box[3] > len(image):
        skipped += 1
        continue
    part = [row[box[0]:box[2]] for row in image[box[1]:box[3]]]
    ground = part[0][0]
    corners = [part[0][0], part[0][-1], part[-1][0], part[-1][-1]]
    if max(abs(a - b) for c in corners for a, b in zip(c, ground)) > 12:
        skipped += 1  # On a picture or too close to something else.
        continue
    ink = [[max(abs(a - b) for a, b in zip(c, ground)) for c in row] for row in part]
    top = max(max(r) for r in ink)
    if top < 25:
        skipped += 1
        continue

    def middle(lines):
        """Edges with the share of the outermost pixels that is covered."""
        cover = [max(l) / top for l in lines]
        first = next(i for i, c in enumerate(cover) if c > 0.12)
        last = next(i for i in range(len(cover) - 1, -1, -1) if cover[i] > 0.12)
        return ((first + 1 - cover[first]) + (last + cover[last])) / 2

    dx = box[0] + middle(list(zip(*ink))) - x - OPTICAL.get(code, 0) * size
    dy = box[1] + middle(ink) - y
    off = max(abs(dx), abs(dy))
    worst = max(worst, off)
    if off > 1.0:
        bad += 1
        print(f"  U+{code} at {x:.1f},{y:.1f} size {size:.1f}: off by {dx:+.2f},{dy:+.2f}")
    elif "-v" in sys.argv:
        print(f"  U+{code} {dx:+.2f},{dy:+.2f}")
print(f"{sys.argv[2]}: worst {worst:.2f} px, {bad} off, {skipped} not measurable")
sys.exit(bad > 0)
