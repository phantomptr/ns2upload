#!/usr/bin/env python3
"""Writes THIRD-PARTY-NOTICES.txt: the licenses of everything inside the downloads. Standard library only.

usage: tools/notices.py <output file>

Fails when a Rust package has a license that is not in ALLOWED, or no license text: then somebody has to look.
The Rust standard library's own notices come with the toolchain; tools/package.sh puts them next to this file.
"""
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
# Each can be part of a GPL-3.0-or-later program. CDLA-Permissive-2.0 is for data: the list of the web's certificate
# authorities (webpki-roots), which only has to come with its license text.
ALLOWED = {"MIT", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-2-Clause", "BSD-3-Clause", "ISC", "0BSD",
           "Zlib", "BSL-1.0", "CC0-1.0", "Unicode-3.0", "Unlicense", "CDLA-Permissive-2.0"}
LICENSE_FILE = re.compile(r"^(un)?licen[cs]e|^copying|^notice|^copyright", re.I)
AVA1, KAIHEN = "third_party/ava1", "third_party/kaihen/libkaihen"
# What is in the console's program, and AVA1 in the computer's too.
C_PARTS = [
    ("AVA1 (MIT or Apache-2.0), https://github.com/phantomptr/ava1", [f"{AVA1}/LICENSE-MIT", f"{AVA1}/LICENSE-APACHE"]),
    ("BLAKE3 (CC0-1.0 or Apache-2.0), https://github.com/BLAKE3-team/BLAKE3", [f"{AVA1}/c/third_party/blake3/LICENSE_CC0"]),
    ("Monocypher (BSD-2-Clause or CC0-1.0), https://monocypher.org", [f"{AVA1}/c/third_party/monocypher/LICENCE.md"]),
    ("libkaihen (ISC), https://github.com/ouncebrew/kaihen", [f"{KAIHEN}/LICENSE"]),
    ("libounce (ISC), https://github.com/ouncebrew/libounce", ["licenses/libounce-ISC.txt"]),
    ("stb_truetype and stb_image (MIT or public domain), https://github.com/nothings/stb", ["helper/third_party/stb/LICENSE"]),
    ("libnx (ISC), https://github.com/switchbrew/libnx", ["licenses/libnx-ISC.txt"]),
    ("mimalloc (MIT), https://github.com/microsoft/mimalloc", ["licenses/mimalloc-MIT.txt"]),
    ("newlib (BSD and similar), https://sourceware.org/newlib", ["licenses/newlib.txt"]),
]
# The systems tools/package.sh makes downloads for.
TARGETS = ["x86_64-unknown-linux-musl", "aarch64-unknown-linux-musl", "x86_64-pc-windows-msvc",
           "x86_64-apple-darwin", "aarch64-apple-darwin"]
LINUX_PARTS = [("musl (MIT), https://musl.libc.org", ["licenses/musl-MIT.txt"])]


def allowed(expression):
    """An SPDX expression without nested brackets: one side of each OR is enough, all of an AND are needed."""
    e = expression.replace("/", " OR ")
    while m := re.search(r"\(([^()]*)\)", e):
        e = e[:m.start()] + ("MIT" if allowed(m[1]) else "NOT-ALLOWED") + e[m.end():]
    return any(all(p.strip() in ALLOWED for p in side.split(" AND ")) for side in e.split(" OR "))


def shipped_packages():
    """Every package that ends up in a program on some system: no tests, no build tools."""
    out = subprocess.run(["cargo", "metadata", "--format-version", "1", "--locked", "--manifest-path",
                          ROOT / "engine/Cargo.toml"] + [f"--filter-platform={t}" for t in TARGETS], check=True, stdout=subprocess.PIPE).stdout
    meta = json.loads(out)
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    todo, seen = list(meta["workspace_members"]), set()
    while todo:
        if (i := todo.pop()) not in seen:
            seen.add(i)
            todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
    return sorted((p for p in meta["packages"] if p["id"] in seen and p["source"]), key=lambda p: (p["name"], p["version"]))


def main():
    texts, wrong = {}, []  # text -> who uses it: the same MIT text is there many times
    def add(who, files):
        for f in files:
            text = "\n".join(l.rstrip() for l in Path(f).read_text("utf-8", "replace").strip().splitlines())
            texts.setdefault(text, []).append(who)

    for who, files in C_PARTS + LINUX_PARTS:
        add(who, [ROOT / f for f in files])
    packages = shipped_packages()
    for p in packages:
        who = f"{p['name']} {p['version']} ({p['license']})"
        files = sorted(f for f in Path(p["manifest_path"]).parent.iterdir() if f.is_file() and LICENSE_FILE.match(f.name))
        if not allowed(p["license"] or ""):
            wrong.append(f"{who}: this license is not in ALLOWED")
        if not files:
            wrong.append(f"{who}: no license text")
        add(who, files)
    if wrong:
        sys.exit("\n".join(wrong))

    line = "=" * 100
    with open(sys.argv[1], "w", encoding="utf-8", newline="\n") as o:
        o.write("NS2Upload is free software under the GNU General Public License, version 3 or later (LICENSE).\n"
                "It contains code by others, under the licenses below. The program for the console also contains parts of\n"
                "GCC's runtime library (GPL-3.0-or-later with the GCC Runtime Library Exception). The programs for the\n"
                "computer contain the Rust standard library (MIT or Apache-2.0), whose notices are in\n"
                "RUST-STANDARD-LIBRARY.html.\n")
        for text, who in texts.items():
            o.write(f"\n{line}\n" + "\n".join(who) + f"\n{line}\n\n{text}\n")
    print(f"{len(packages)} Rust packages and {len(C_PARTS + LINUX_PARTS)} other parts, {len(texts)} different texts")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    main()
