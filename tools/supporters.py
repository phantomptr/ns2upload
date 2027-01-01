#!/usr/bin/env python3
"""The names of the people who support PhantomPtr's projects, for the Thank you pages (computer, console) and README.md.

usage: tools/supporters.py            takes them from the one list there is: PS5Upload's, on its main branch
       tools/supporters.py --check    changes nothing; fails when that list is another one by now

Names only, as people gave them, all alike. Whoever wants to be changed or left out is changed there.
"""
import html
import json
import re
import sys
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = "https://raw.githubusercontent.com/phantomptr/ps5upload/main/client/src/data/supporters.json"
LIST = ROOT / "engine/crates/ns2-engine/src/page/thanks/supporters.json"
README = ROOT / "README.md"
CONSOLE = ROOT / "helper/source/supporters.h"
START, END = "<!-- supporters: tools/supporters.py -->", "<!-- /supporters -->"


def text(name):
    """A name in README.md is only a name: no link, no picture, nobody on GitHub is called."""
    name = html.escape(name).replace("@", "@&#8203;")
    return re.sub(r"([\\`*_\[\]~|#])", r"\\\1", name).replace(" ", "&nbsp;")


def main():
    with urllib.request.urlopen(SOURCE, timeout=30) as r:
        got = json.load(r)
    names, more = got["names"], got["anonymous"]
    # Nothing else comes along, whatever else may be in there one day.
    assert names and all(isinstance(n, str) and n.strip() for n in names) and isinstance(more, int) and more >= 0
    new = json.dumps({"names": names, "anonymous": more}, ensure_ascii=False, indent=2) + "\n"
    old = README.read_text("utf-8")
    before, rest = old.split(START)
    after = rest.split(END)[1]
    people = " · ".join(map(text, names)) + (f" · and {more} who gave without a name" if more else "")
    readme = f"{before}{START}\n{people}\n{END}{after}"
    c = lambda n: n.replace("\\", "\\\\").replace('"', '\\"').replace("?", "\\?")
    console = (f"/* Made by tools/supporters.py. */\nstatic const char *const SUPPORTERS[] = {{\n" +
               "".join(f'    "{c(n)}",\n' for n in names) + f"}};\n#define SUPPORTERS_MORE {more}\n")
    if "--check" in sys.argv:
        if (not LIST.exists() or LIST.read_text("utf-8") != new or old != readme
                or not CONSOLE.exists() or CONSOLE.read_text("utf-8") != console):
            sys.exit("the list of supporters is an old one: run tools/supporters.py")
    else:
        LIST.write_text(new, "utf-8")
        README.write_text(readme, "utf-8")
        CONSOLE.write_text(console, "utf-8")
    print(f"{len(names)} names and {more} without one")


main()
