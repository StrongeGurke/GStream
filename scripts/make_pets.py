"""Turns the downloaded art into the pet packs GStream reads (docs/PETS.md). Needs Pillow.

    python scripts/make_pets.py cats PACK.zip          -> assets/pets/cats.gspet (not in git)
    python scripts/make_pets.py poring FOLDER          -> assets/pets/poring/
    python scripts/make_pets.py secrets                -> gh secret set PET_CATS_1..n

The cats' licence allows them inside of a program but not as files of their own, so their pack is
only ever built into GStream.exe. The build works without it, then only Poring is there.
"""
import base64, glob, io, json, os, subprocess, sys, zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent / "assets" / "pets"
SECRET = 41_000  # GitHub takes a little less than 48 KB each, encrypted


def anim(id, name, row, count=None, fps=8, cells=None, pose="sit", side="front", ground=48, repeat=False, **more):
    cells = cells or [[c, row] for c in range(count)]
    return dict(id=id, name=name, cells=cells, fps=fps, pose=pose, side=side, ground=ground, repeat=repeat, **more)


def cats():
    a = []
    add = lambda *x, **y: a.append(anim(*x, **y))
    # The pictures of rows 0, 1, 6 and 7 are single poses.
    for i, side in enumerate(("front", "back", "left", "right")):
        add(f"sit-{side}", "Sit", 0, cells=[[i, 0]], side=side, roles=["rest"])
        g = (53, 51, 48, 48)[i]
        add(f"stand-{side}", "Stand", 0, cells=[[i, 1]], side=side, pose="stand", ground=g, roles=["rest"])
    for i, side in enumerate(("left", "right")):
        add(f"lie-{side}", "Lie", 0, cells=[[i, 6]], side=side, pose="lie", ground=46, roles=["rest"])
        add(f"lie-back-{side}", "Lie, turned away", 0, cells=[[4 + i, 6]], side=side, pose="lie", ground=45, roles=["rest"])
        add(f"crouch-{side}", "Crouch", 0, cells=[[1 + i, 7]], side=side, pose="crouch", ground=45, fps=5, roles=["settle"])
        # The sleeping poses of row 6 are the first frames of rows 44 to 55.
        for n, (row, g) in enumerate(((44, 46), (48, 42), (50, 41), (52, 44), (54, 45))):
            add(f"sleep-{n + 1}-{side}", f"Sleep {n + 1}", row + i, 2, fps=1, pose="lie", side=side, ground=g, repeat=True, roles=["sleep"])
        add(f"sleep-back-{side}", "Sleep, turned away", 46 + i, 2, fps=1, pose="lie", side=side, ground=45, repeat=True, roles=["sleep"])
    add("crouch-front", "Crouch", 0, cells=[[0, 7]], pose="crouch", ground=49, fps=5, roles=["settle"])
    # The sheet with text has the names of these two rows the wrong way round.
    for row, side, g in ((2, "front", 53), (3, "back", 51), (4, "left", 48), (5, "right", 48)):
        add(f"walk-{side}", "Walk", row, 6, fps=9, pose="stand", side=side, ground=g, repeat=True, stride=4, roles=["walk"])
    for row, side, g, n in ((8, "front", 55, 4), (9, "back", 50, 4), (11, "left", 48, 5), (10, "right", 48, 5)):
        add(f"run-{side}", "Run", row, n, fps=12, pose="stand", side=side, ground=g, repeat=True, stride=9, roles=["run"])
    add("lick-sit", "Wash a paw", 12, 8, fps=6, rounds=2, roles=["idle", "groom"])
    add("lick-lie", "Wash a paw, lying", 13, 8, fps=6, rounds=2, pose="lie", side="left", ground=46, roles=["idle", "groom"])
    add("meow-sit", "Meow", 14, 3, fps=5, rounds=2, roles=["idle", "talk"])
    add("meow-lie", "Meow, lying", 15, 3, fps=5, rounds=2, pose="lie", side="left", ground=46, roles=["idle", "talk"])
    add("meow-stand", "Meow, standing", 16, 3, fps=5, rounds=2, pose="stand", ground=53, roles=["idle", "talk"])
    for i, side in enumerate(("left", "right")):
        add(f"scratch-{side}", "Scratch", 17 + i, 8, fps=10, rounds=2, side=side, roles=["idle"], lively=True)
        add(f"tail-sit-{side}", "Tail, sitting", 21 + i, 5, fps=6, rounds=2, side=side, roles=["idle"])
        add(f"tail-stand-{side}", "Tail, standing", 25 + i, 5, fps=6, rounds=2, pose="stand", side=side, roles=["idle"])
        add(f"tail-lie-{side}", "Tail, lying", 27 + i, 3, fps=4, rounds=3, pose="lie", side=side, ground=46, roles=["idle"])
    add("tail-sit-front", "Tail, sitting", 19, 5, fps=6, rounds=2, roles=["idle", "happy", "dance"])
    add("tail-sit-back", "Tail, sitting", 20, 5, fps=6, rounds=2, side="back", roles=["idle"])
    add("tail-stand-front", "Tail, standing", 23, 5, fps=6, rounds=2, pose="stand", ground=53, roles=["idle", "happy", "dance"])
    add("tail-stand-back", "Tail, standing", 24, 5, fps=6, rounds=2, pose="stand", side="back", ground=51, roles=["idle"])
    for row, paw, pose, side, g, roles in (
        (29, "right", "stand", "front", 53, ["play"]), (30, "left", "stand", "front", 53, ["play"]),
        (32, "left", "stand", "left", 48, ["play"]), (33, "right", "stand", "left", 48, ["play"]),
        (34, "left", "stand", "right", 48, ["play"]), (35, "right", "stand", "right", 48, ["play"]),
        (36, "right", "sit", "front", 48, ["wave", "idle"]), (37, "left", "sit", "front", 48, ["wave", "idle"]),
        (39, "left", "sit", "left", 48, ["play"]), (40, "right", "sit", "left", 48, ["play"]),
        (41, "left", "sit", "right", 48, ["play"]), (42, "right", "sit", "right", 48, ["play"]),
    ):
        add(f"paw-{paw}-{pose}-{side}", f"{paw.title()} paw, {'standing' if pose == 'stand' else 'sitting'}", row, 11, fps=14, pose=pose, side=side, ground=g, roles=roles, lively=True)
    add("paw-stand-back", "Paw, standing", 31, 5, fps=10, pose="stand", side="back", ground=51, roles=["idle"], lively=True)
    add("paw-sit-back", "Paw, sitting", 38, 5, fps=10, side="back", roles=["idle"], lively=True)
    add("yawn", "Yawn", 43, 7, fps=6, roles=["idle", "yawn"])
    for row, side, g, n in ((56, "front", 53, 10), (57, "back", 51, 8), (58, "left", 48, 10), (59, "right", 48, 10)):
        add(f"eat-{side}", "Eat", row, n, fps=8, pose="stand", side=side, ground=g, roles=["eat"])
    for i, side in enumerate(("left", "right")):
        # Row 60 has one stray pixel in its sixth cell, which is no frame.
        add(f"hiss-{side}", "Hiss", 60 + i, 2, fps=5, rounds=4, pose="stand", side=side, roles=["dizzy"])
        add(f"jump-{side}", "Jump", 63 + i, 5, fps=9, pose="stand", side=side, roles=["jump", "idle"], lively=True)
    add("jump-back", "Jump", 62, 3, fps=7, pose="stand", side="back", ground=51, roles=["idle"], lively=True)
    add("hind-legs", "On hind legs", 65, cells=[[0, 65], [1, 65], [2, 65], [2, 65], [2, 65], [3, 65]], fps=6, roles=["idle", "trick", "greet"], lively=True)
    add("held", "Carried", 65, cells=[[2, 65]], roles=["held"], ground=48)
    return dict(
        format=1, id="cats", name="Pixel Cats", author="Last tick",
        license="Free for personal and commercial projects. The pictures may not be passed on as files.",
        source="https://last-tick.itch.io/animated-pixel-cats-64x64",
        cell=[64, 64], body=[12, 14, 52, 48], center=32,
        pets=[dict(id="black", name="Black cat", sheet="black.png"), dict(id="ginger", name="Ginger cat", sheet="ginger.png"), dict(id="white", name="White cat", sheet="white.png")],
        animations=a)


def png(image):
    """Indexed, as the art has a handful of colours; what is transparent stays transparent."""
    from PIL import Image
    image = image.convert("RGBA")
    colours = sorted({p for _, p in image.getcolors(1 << 20) if p[3]})
    index = {c: i + 1 for i, c in enumerate(colours)}
    assert len(colours) < 256 and all(c[3] == 255 for c in colours)
    out = Image.new("P", image.size)
    data = image.tobytes()
    px = [tuple(data[i:i + 4]) for i in range(0, len(data), 4)]
    out.putdata([index[p] if p[3] else 0 for p in px])
    out.putpalette([0, 0, 0] + [v for c in colours for v in c[:3]])
    b = io.BytesIO()
    out.save(b, "PNG", optimize=True, transparency=0)
    assert Image.open(io.BytesIO(b.getvalue())).convert("RGBA").getchannel("A").tobytes() == image.getchannel("A").tobytes()
    return b.getvalue()


def make_cats(archive):
    from PIL import Image
    z = zipfile.ZipFile(archive)
    sheets = sorted(n for n in z.namelist() if n.endswith(".png") and "/cat " in n)
    assert len(sheets) == 3, sheets
    out = ROOT / "cats.gspet"
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as pack:
        pack.writestr("pet.json", json.dumps(cats(), separators=(",", ":")))
        for source, name in zip(sheets, ("black", "ginger", "white")):
            # 66 rows hold frames, the rest is empty.
            pack.writestr(f"{name}.png", png(Image.open(io.BytesIO(z.read(source))).crop((0, 0, 896, 66 * 64))))
    print(out, out.stat().st_size)


def make_poring(folder):
    """Every frame is a full canvas of enlarged pixels: back to one pixel each, onto one sheet."""
    from PIL import Image
    top, height, columns = 40, 72, 10
    frames, rows = {}, 0
    sheet = Image.new("RGBA", (124 * columns, height * 9))
    for name in ("poring idle", "poring walk", "poring death", "poring"):
        z = zipfile.ZipFile(Path(folder) / f"{name}.zip")
        cells, seen = [], {}
        for n in sorted(z.namelist()):
            big = Image.open(io.BytesIO(z.read(n))).convert("RGBA")
            small = big.resize((124, 124), Image.NEAREST)
            assert small.resize(big.size, Image.NEAREST).tobytes() == big.tobytes(), n
            box = small.getbbox()
            assert box[1] >= top and box[3] <= top + height, (n, box)
            key = small.tobytes()
            if key not in seen:
                i = len(seen)
                seen[key] = [i % columns, rows + i // columns]
                sheet.paste(small.crop((0, top, 124, top + height)), (seen[key][0] * 124, seen[key][1] * height))
            cells.append(seen[key])
        rows += (len(seen) + columns - 1) // columns
        frames[name] = cells
    sheet = sheet.crop((0, 0, sheet.width, rows * height))
    (ROOT / "poring").mkdir(parents=True, exist_ok=True)
    (ROOT / "poring" / "poring.png").write_bytes(png(sheet))
    idle, walk, death, hop = (frames[n] for n in ("poring idle", "poring walk", "poring death", "poring"))
    feet = lambda y: y - top
    common = dict(side="right")
    a = [
        anim("sit", "Sit", 0, cells=[idle[0]], ground=feet(97), roles=["rest", "sleep"], **common),
        anim("jelly", "Wobble", 0, cells=idle, fps=7.7, ground=feet(98), rounds=3, repeat=True, roles=["idle", "happy", "dance", "groom", "talk", "eat"], **common),
        anim("hop", "Hop", 0, cells=walk, fps=12.5, ground=feet(100), repeat=True, stride=5, roles=["walk", "run", "jump", "play", "idle"], lively=True, **common),
        anim("blink", "Blink and flatten", 0, cells=hop[:10], fps=12.5, ground=feet(99), center=22, roles=["idle", "yawn", "wave", "greet"], **common),
        anim("settle", "Come to rest", 0, cells=hop[30:], fps=12.5, ground=feet(99), center=22, roles=["settle"], **common),
        anim("flat", "Carried", 0, cells=[walk[3]], ground=feet(100), roles=["held"], **common),
        anim("burst", "Burst and come back", 0, cells=death + death[7:3:-1] + death[2:0:-1], fps=12.5, ground=feet(100), roles=["dizzy"], **common),
        # Leaves the picture on the right and returns on the left, so it needs a frame around it.
        anim("round", "Once around", 0, cells=hop, fps=12.5, ground=feet(99), center=62, wide=True, repeat=True, roles=["stage"], **common),
    ]
    m = dict(
        format=1, id="poring", name="Poring", author="Gbzoid", license="CC BY 4.0",
        source="https://gbzoid.itch.io/poring", about="Fan art. Arranged on one sheet for GStream.",
        cell=[124, height], body=[41, 26, 75, 58], center=57,
        pets=[dict(id="poring", name="Poring", sheet="poring.png")], animations=a)
    (ROOT / "poring" / "pet.json").write_text(json.dumps(m, indent=1) + "\n", encoding="utf-8", newline="\n")
    print("poring", rows, "rows", (ROOT / "poring" / "poring.png").stat().st_size, {k: v[:3] for k, v in frames.items()})


def secrets():
    text = base64.b64encode((ROOT / "cats.gspet").read_bytes()).decode()
    parts = [text[i:i + SECRET] for i in range(0, len(text), SECRET)]
    assert len(parts) <= 5, "ci.yml and release.yml read five"
    for n, part in enumerate(parts, 1):
        subprocess.run(["gh", "secret", "set", f"PET_CATS_{n}"], input=part.encode(), check=True)
    print(len(parts), "secrets")


if __name__ == "__main__":
    {"cats": make_cats, "poring": make_poring, "secrets": secrets}[sys.argv[1]](*sys.argv[2:])
