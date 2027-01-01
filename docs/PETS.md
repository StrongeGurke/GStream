# Pet packs

A pack is a ZIP file with the extension `.gspet`: one `pet.json` and up to 16 pictures, all at the top level.
**Settings → Pet Studio → Add a pack** checks it completely and keeps a copy in `%APPDATA%\GStream\pets`.

## Pictures

PNG sheets made of cells of one size, transparent around the drawing. Every pet of a pack has its own sheet with the
same layout, for example one per coat. GStream draws hard pixels at a whole number of screen pixels each, so draw at
the original size and don't enlarge.

## pet.json

```json
{
  "format": 1,
  "id": "my-pack",
  "name": "My pack",
  "author": "Who drew it", "license": "CC BY 4.0", "source": "https://…", "about": "",
  "cell": [64, 64],
  "body": [12, 14, 52, 48],
  "center": 32,
  "pets": [{ "id": "red", "name": "Red one", "sheet": "red.png" }],
  "animations": [
    { "id": "sit", "name": "Sit", "cells": [[0, 0]], "pose": "sit", "ground": 48, "roles": ["rest"] },
    { "id": "walk-right", "name": "Walk", "cells": [[0, 1], [1, 1], [2, 1]], "fps": 9, "repeat": true,
      "pose": "stand", "side": "right", "ground": 48, "stride": 4, "roles": ["walk"] }
  ]
}
```

| Field | Meaning |
| --- | --- |
| `format` | 1. A higher number is refused with "needs a newer version" |
| `id` of pack, pet, animation | `a-z`, `0-9` and `-`, up to 40 characters |
| `cell` | Width and height of a cell, up to 512 |
| `body` | Left, top, right, bottom of the body in a cell: where the pointer can grab it |
| `center` | The middle of the body. An animation can have its own |
| `cells` | Column and row of every frame, in order. A frame can appear more than once |
| `fps` | 0.2 to 30 |
| `repeat`, `rounds` | Goes on for ever, or that many times |
| `pose` | Free text. Between `lie` and anything else the `settle` animation is played |
| `side` | `front`, `back`, `left` or `right`. If one of left and right is missing, the other is mirrored |
| `ground` | Where the feet are, from the top of the cell. Keeps the pet from jumping between animations |
| `stride` | Pixels forward per frame. Keeps the feet from sliding |
| `lively` | More for playful characters than for calm ones |
| `roles` | What it is for, see below. Animations of the same `name` are one entry in the studio |

Roles: `rest` (needed once), `idle`, `walk`, `run`, `sleep`, `settle`, `happy`, `eat`, `dance`, `yawn`, `talk`, `play`,
`wave`, `greet`, `trick`, `held`, `dizzy`, and `stage` for what needs a frame around it. A missing role falls back to a
related one, in the end to `rest`. Unknown roles and fields are ignored.

## Limits

8 MB packed, 24 MB unpacked, 24 files, 200 animations, 4000 frames, sheets up to 8192 pixels a side and 12 million in all,
24 packs. A pack with any other file, a folder, a link or a name with a path in it is refused as a whole. Nothing in a
pack can run, and its names never become a path.

## The built-in packs

| | Pixel Cats | Poring |
| --- | --- | --- |
| By | [Last tick](https://last-tick.itch.io/animated-pixel-cats-64x64) | [Gbzoid](https://gbzoid.itch.io/poring) |
| License | May be used in programs, commercial ones too. **May not be passed on as files**, changed or not | CC BY 4.0 |
| Where | `assets/pets/cats.gspet`, not in Git, built into `GStream.exe` | `assets/pets/poring/`, built into `GStream.exe` |
| Android | not built in | not built in |

Android has no built-in pet. Its APK is passed on as it is, which the cats' licence doesn't allow, and F-Droid
doesn't take fan art of someone else's character ([F-DROID.md](F-DROID.md)). The pet is there once a pack was
added; loading pages show a spinner.

`scripts/make_pets.py` makes both from the downloads:

```powershell
python scripts/make_pets.py cats PACK.zip
python scripts/make_pets.py poring FOLDER
python scripts/make_pets.py secrets          # the cats for GitHub's builds, as PET_CATS_1 to 5
```

A desktop build without the cats works, has Poring alone and says so in the studio. That is what forks get. The release workflow
stops if they are missing.

What was found in the downloads: 66 rows with 387 frames per cat, 327 of them different, all in use. The rows "Walk right" and
"Walk left" are named the wrong way round on the sheet with text, and row 60 has a stray pixel in its sixth cell. The `.aseprite`
files hold the same single picture without animation data, so times are GStream's choice. Poring's frames are full canvases of
pixels enlarged 3 and 16 times; they were brought back to one pixel each and put on one sheet.
