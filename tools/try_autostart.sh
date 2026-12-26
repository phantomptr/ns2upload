#!/usr/bin/env bash
# Tries "Start with this computer" for real: switches it on in the page, quits, starts what this system has noted the way
# it would at the next login, and switches it off again. For a machine that is nobody's own, as GitHub's are; on another
# one it takes the place of an entry that is there already.
#
#   tools/try_autostart.sh <ns2upload program>
set -euo pipefail
program=$1
port=19417
page=http://localhost:$port
state=$(mktemp -d)
command -v cygpath > /dev/null && state=$(cygpath -m "$state")
ask() { curl -fsS --max-time 10 "$page/api/$1" "${@:2}"; }
post() { ask "$1" -H 'content-type: application/json' -d "$2" > /dev/null; }
until_it() { # is there, or gone
	for _ in $(seq 40); do
		if ask state > /dev/null 2>&1; then [ "$1" = gone ] || return 0; else [ "$1" = there ] || return 0; fi
		sleep 0.5
	done
	echo "it is not $1" >&2
	if command -v tasklist > /dev/null; then tasklist //FI "IMAGENAME eq ns2upload.exe" >&2; fi
	return 1
}
says() { [[ $(ask state) == *"\"autostart\":$1"* ]] || { echo "the page does not say $1: $(ask state)" >&2; exit 1; }; }
trap 'post quit "{}" 2> /dev/null || true; sleep 1; rm -rf "$state"' EXIT

# People have spaces in their folders.
mkdir "$state/My Programs"
cp "$program" "$state/My Programs/"
program="$state/My Programs/$(basename "$program")"
"$program" --state "$state" --port $port --no-open &
until_it there
says false
post autostart '{"on":true}'
says true
post quit '{}'
until_it gone

case $(uname -s) in
Darwin)
	entry=$HOME/Library/LaunchAgents/com.phantomptr.ns2upload.plist
	plutil -lint "$entry"
	launchctl bootstrap "gui/$(id -u)" "$entry"
	there() { [ -e "$entry" ]; }
	;;
Linux)
	entry=${XDG_CONFIG_HOME:-$HOME/.config}/autostart/ns2upload.desktop
	gio launch "$entry"
	there() { [ -e "$entry" ]; }
	;;
*)
	run='HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
	powershell -NoProfile -Command "\$c = (Get-ItemProperty '$run').NS2Upload; Write-Output \$c; (New-Object -ComObject WScript.Shell).Run(\$c) | Out-Null"
	there() { powershell -NoProfile -Command "if (-not (Get-ItemProperty '$run').NS2Upload) { exit 1 }"; }
	;;
esac
until_it there
says true
there
post autostart '{"on":false}'
says false
! there || { echo "the entry is still there" >&2; exit 1; }
post quit '{}'
until_it gone
echo "it starts with the computer, and no longer when that is switched off"
