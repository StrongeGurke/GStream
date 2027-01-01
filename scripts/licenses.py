"""Collects the license texts of all Rust dependencies of a build, Windows if none is named.

    python scripts/licenses.py OUTPUT [TARGET]
"""
import json
import pathlib
import subprocess
import sys

target = sys.argv[2] if len(sys.argv) > 2 else "x86_64-pc-windows-msvc"
meta = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target]))
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
todo, seen = list(meta["workspace_members"]), set()
while todo:
    if (i := todo.pop()) not in seen:
        seen.add(i)
        todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]

head, texts = [], {}
for p in sorted((p for p in meta["packages"] if p["id"] in seen and p["source"]), key=lambda p: p["name"]):
    name = f"{p['name']} {p['version']}"
    head.append(f"{name} - {p['license'] or 'see license file'} - {p['repository'] or ''}")
    for f in sorted(pathlib.Path(p["manifest_path"]).parent.iterdir()):
        if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE")):
            texts.setdefault(f.read_text("utf-8", "replace").strip(), []).append(name)

out = ["GStream contains these Rust libraries:", "", *head]
for text, names in texts.items():
    out += ["", "=" * 80, ", ".join(dict.fromkeys(names)), "=" * 80, "", text]
pathlib.Path(sys.argv[1]).write_text("\n".join(out) + "\n", "utf-8")
print(f"{len(head)} crates, {len(texts)} license texts")
