"""Reúne las licencias de las librerías que van dentro del ejecutable.

Uso: python scripts/licencias.py THIRD-PARTY-LICENSES.txt
"""
import json
import pathlib
import re
import subprocess
import sys

TARGET = "x86_64-pc-windows-msvc"
NAMES = re.compile(r"^(licen[sc]e|copying|copyright|notice|unlicense)", re.I)


def texts(folder):
    files = [f for f in folder.iterdir() if f.is_file() and NAMES.match(f.name)]
    for sub in folder.iterdir():
        if sub.is_dir() and sub.name.lower() in ("licenses", "license"):
            files += [f for f in sub.rglob("*") if f.is_file()]
    for f in sorted(files):
        text = f.read_text("utf-8", errors="replace").replace("\r\n", "\n").strip()
        if text:
            yield text


def main(out):
    raw = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET],
        check=True, capture_output=True,
    ).stdout
    meta = json.loads(raw)
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}

    # Solo dependencias normales: las de compilar y probar no se distribuyen.
    seen, queue = set(), [i for i in meta["workspace_members"]]
    while queue:
        i = queue.pop()
        if i in seen:
            continue
        seen.add(i)
        queue += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
    used = sorted((packages[i] for i in seen if packages[i]["source"]), key=lambda p: (p["name"], p["version"]))

    unknown = [p["name"] for p in used if not (p["license"] or p["license_file"])]
    if unknown:
        sys.exit(f"Sin licencia declarada: {', '.join(unknown)}")

    groups, missing = {}, []
    lines = ["Wakerd includes these libraries. Slint is used under its Royalty-free license.", ""]
    for p in used:
        name = f"{p['name']} {p['version']}"
        lines.append(f"{name} - {p['license'] or 'see text'} - {p['repository'] or 'https://crates.io/crates/' + p['name']}")
        found = list(texts(pathlib.Path(p["manifest_path"]).parent))
        for text in found:
            groups.setdefault(text, []).append(name)
        if not found:
            missing.append(name)
    if missing:
        lines += ["", "These packages ship no license file; the license named above applies:", ", ".join(missing)]
    for text, names in groups.items():
        lines += ["", "=" * 78, ", ".join(names), "=" * 78, "", text]
    pathlib.Path(out).write_text("\n".join(lines) + "\n", "utf-8")
    print(f"{len(used)} librerias, {len(groups)} textos, {len(missing)} sin archivo: {', '.join(missing)}")


if __name__ == "__main__":
    main(sys.argv[1])
