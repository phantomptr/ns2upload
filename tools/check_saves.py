#!/usr/bin/env python3
"""Compares the newest version in a backup folder with what ns2saves (helper/probe) reads on the console.

    make send-probe PROBE=ns2saves CONSOLE=<address>; tools/check_saves.py <address> <backup folder>
"""
import hashlib
import json
import pathlib
import socket
import sys


def main() -> int:
    console, root = sys.argv[1], pathlib.Path(sys.argv[2])
    text = b""
    with socket.create_connection((console, 9141), 5) as s:
        while part := s.recv(65536):
            text += part
    lines = text.decode().splitlines()
    if not lines or not lines[-1].startswith("end "):
        sys.exit("the console's list is cut off")
    there = {}
    for line in lines[:-1]:
        save, digest, path = line.split(" ", 2)
        there[save, path] = digest
    version = max((d for d in root.iterdir() if (d / "backup.json").exists() and d.name != ".unfinished"), key=lambda d: d.name)
    here = {}
    for item in json.loads((version / "backup.json").read_text())["items"]:
        if item["id"].startswith("save:"):
            folder = version / item["folder"]
            for f in folder.rglob("*"):
                if f.is_file():
                    here[item["id"], f.relative_to(folder).as_posix()] = hashlib.sha256(f.read_bytes()).hexdigest()
    wrong = [k for k in there.keys() | here.keys() if there.get(k) != here.get(k)]
    print(f"console: {lines[-1][4:]}; {version.name}: {len(here)} files; {len(wrong)} differ")
    for save, path in sorted(wrong)[:20]:
        print(f"  {save} {path}")
    return bool(wrong)


if __name__ == "__main__":
    sys.exit(main())
