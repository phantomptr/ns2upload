#!/usr/bin/env bash
# Tries an update for real: a program with an old version number finds a new one, installs it, and the new one goes on
# with the same options and settings. Once each: GitHub answers; it is silent at github.com; it is silent at both of its
# addresses, so that SourceForge has to do; and a download without our signature, which must change nothing.
# Everything is served by this computer and signed with a key made for this run.
#
#   tools/try_update.sh        about a minute when it is built already; needs cargo, openssl, curl and python3
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d)
command -v cygpath > /dev/null && work=$(cygpath -m "$work")
port=19418 web=19419
page=http://localhost:$port
server=
trap 'curl -fs -H "content-type: application/json" -d "{}" "$page/api/quit" > /dev/null 2>&1 || true; sleep 1; kill $server 2> /dev/null || true; rm -rf "$work"' EXIT
exe=
case $(uname -sm) in
"Linux x86_64") system=linux-x64 ;;
"Linux aarch64") system=linux-arm64 ;;
Darwin*) system=macos; OPENSSL=$(brew --prefix openssl@3)/bin/openssl; export OPENSSL ;; # its own lacks what this needs
*) system=windows-x64 exe=.exe ;;
esac

# The same source twice, with other numbers, in a copy that nobody works in.
mkdir "$work/src"
cp -R engine/Cargo.toml engine/Cargo.lock engine/crates "$work/src/"
for v in 0.0.1 99.0.0; do
	sed -i.old "s/^version = \".*\"/version = \"$v\"/" "$work/src/Cargo.toml"
	cargo build -q --manifest-path "$work/src/Cargo.toml" --target-dir "$PWD/engine/target/try-update" --features ns2-engine/try-update
	mkdir "$work/$v"
	cp "engine/target/try-update/debug/ns2$exe" "engine/target/try-update/debug/ns2upload$exe" "$work/$v/"
	! command -v strip > /dev/null || [ -n "$exe" ] || strip "$work/$v"/* 2> /dev/null || true
	[ $system != macos ] || codesign --force --sign - "$work/$v"/*
done

# A release as GitHub and SourceForge have it.
at=$work/web
mkdir -p "$at/github/releases/latest/download" "$at/github/releases/download/v99.0.0" "$at/api" "$at/sourceforge/99.0.0"
mv "$work/99.0.0" "$work/NS2Upload-99.0.0-$system"
case $system in
linux-*) file=NS2Upload-99.0.0-$system.tar.gz; tar -C "$work" -czf "$work/$file" "NS2Upload-99.0.0-$system" ;;
*) file=NS2Upload-99.0.0-$system.zip; (cd "$work" && python3 -m zipfile -c "$file" "NS2Upload-99.0.0-$system") ;;
esac
python3 - "$work/$file" "$system" > "$work/latest.json" <<'P'
import hashlib, json, pathlib, sys
f = pathlib.Path(sys.argv[1]); b = f.read_bytes()
print(json.dumps({"version": "99.0.0", "files": {sys.argv[2]: {"name": f.name, "sha256": hashlib.sha256(b).hexdigest(), "size": len(b)}}}))
P
"${OPENSSL:-openssl}" genpkey -algorithm ed25519 -out "$work/key" 2> /dev/null
NS2UPLOAD_TRY_KEY=$("${OPENSSL:-openssl}" pkey -in "$work/key" -pubout -outform DER | tail -c 32 | base64)
export NS2UPLOAD_TRY_KEY
UPDATE_SIGNING_KEY=$(cat "$work/key") UPDATE_PUBLIC_KEY=$NS2UPLOAD_TRY_KEY tools/sign_update.sh "$work/latest.json"
for f in "$file" latest.json latest.json.sig; do
	cp "$work/$f" "$at/github/releases/latest/download/"; cp "$work/$f" "$at/github/releases/download/v99.0.0/"
	cp "$work/$f" "$at/sourceforge/"; cp "$work/$f" "$at/sourceforge/99.0.0/"
done
# /silent/ takes the question and says nothing; /api/ answers as GitHub's other address does.
python3 - "$at" $web "$file" <<'P' &
import http.server, json, pathlib, sys, time
root, port, names = pathlib.Path(sys.argv[1]), int(sys.argv[2]), [sys.argv[3], "latest.json", "latest.json.sig"]
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        p = self.path
        if p.startswith("/silent/"):
            time.sleep(20); return
        if p.startswith("/api/releases/assets/"):
            b = (root / "sourceforge" / names[int(p.rsplit("/", 1)[1])]).read_bytes()
        elif p.startswith("/api/"):
            b = json.dumps({"assets": [{"id": i, "name": n} for i, n in enumerate(names)]}).encode()
        else:
            f = root / p.lstrip("/")
            if not f.is_file():
                self.send_error(404); return
            b = f.read_bytes()
        self.send_response(200); self.send_header("content-length", str(len(b))); self.end_headers(); self.wfile.write(b)
    def log_message(self, *a): pass
http.server.ThreadingHTTPServer(("127.0.0.1", port), H).serve_forever()
P
server=$!
for _ in $(seq 40); do ! curl -fs http://127.0.0.1:$web/github/releases/latest/download/latest.json > /dev/null || break; sleep 0.25; done

ask() { curl --fail-with-body -sS --max-time 60 "$page/api/$1" "${@:2}"; }
post() { ask "$1" -H "content-type: application/json" -d "$2"; }
says() { ask state 2> /dev/null | python3 -c "import json,sys; s=json.load(sys.stdin); print($1)" 2> /dev/null | tr -d '\r'; }
until_it() { # <what it says> <is this>
	for _ in $(seq 60); do [ "$(says "$1")" != "$2" ] || return 0; sleep 0.5; done
	echo "$1 is not $2: $(ask state)" >&2
	return 1
}
export NS2UPLOAD_TRY_SOURCEFORGE=http://127.0.0.1:$web/sourceforge
try() { # <name> <who has to tell of it> <github> <api>
	echo "== $1"
	local dir="$work/My $1" state="$work/state $1"
	cp -R "$work/0.0.1" "$dir"
	NS2UPLOAD_TRY_GITHUB=http://127.0.0.1:$web/$3 NS2UPLOAD_TRY_API=http://127.0.0.1:$web/$4 \
		"$dir/ns2upload$exe" --state "$state" --port $port --no-open > "$work/said" 2>&1 &
	until_it "s['engine']" 0.0.1
	post settings "{\"folder\":\"$work/backups\",\"no_updates\":true}" > /dev/null
	[ -n "$2" ] || return 0
	post update/look '{}' > /dev/null
	until_it "s['update']['newest'] + ' ' + s['update']['from']" "99.0.0 $2"
	post update '{}' > /dev/null
	until_it "s['engine']" 99.0.0
	until_it "s['settings']['folder']" "$work/backups"
	[ "$("$dir/ns2upload$exe" --version | tr -d '\r')" = "ns2upload 99.0.0" ]
	for _ in $(seq 40); do [ -e "$dir/ns2upload-update" ] || break; sleep 0.5; done
	[ "$(ls -A "$dir" | wc -l | tr -d ' ')" = 2 ] || { echo "something is left: $(ls -A "$dir")" >&2; exit 1; }
	stop
}
stop() {
	post quit '{}' > /dev/null
	for _ in $(seq 40); do ask state > /dev/null 2>&1 || return 0; sleep 0.5; done
	echo "it does not end" >&2; exit 1
}
try answering GitHub github api
try "GitHub under its other address" GitHub silent api
try "GitHub silent" SourceForge silent silent

try unsigned "" github api
for f in "$at/github/releases/latest/download" "$at/sourceforge"; do sed -i.old 's/99.0.0/99.0.1/' "$f/latest.json"; done
if post update/look '{}' > /dev/null 2>&1; then echo "it believed a list that was changed" >&2; exit 1; fi
until_it "s['engine'] + ' ' + str(s['update']['newest'])" "0.0.1 None"
stop
echo "it updates itself from each place, and not from a list that was changed"
