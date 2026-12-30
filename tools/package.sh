#!/usr/bin/env bash
# Makes the files of a release out of the built programs. .github/workflows/release.yml runs it.
#
#   tools/package.sh version             prints the version, after checking that every part has the same one
#   tools/package.sh <programs> <out>    <programs> has ns2upload.nro, and a folder with ns2 and ns2upload for
#                                        each of linux-x64, linux-arm64, macos and windows-x64
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' engine/Cargo.toml)
console=$(sed -n 's/^#define NODE_VERSION "\(.*\)"/\1/p' helper/source/node.h)
[ "$version" = "$console" ] || { echo "engine/Cargo.toml says $version, helper/source/node.h says $console" >&2; exit 1; }
grep -q "^## $version\b" CHANGELOG.md || { echo "CHANGELOG.md has nothing about $version" >&2; exit 1; }
if [ "${GITHUB_REF_TYPE:-}" = tag ] && [ "$GITHUB_REF_NAME" != "v$version" ]; then
	echo "the tag is $GITHUB_REF_NAME, the version is $version" >&2; exit 1
fi
[ "${1:-}" != version ] || { echo "$version"; exit 0; }
[ $# = 2 ] || { sed -n '2,7s/^# \{0,1\}//p' "$0" >&2; exit 2; }

in=$(cd "$1" && pwd)
mkdir -p "$2"
out=$(cd "$2" && pwd)
[ -z "$(ls -A "$out")" ] || { echo "$out is not empty" >&2; exit 1; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

python3 tools/notices.py "$work/THIRD-PARTY-NOTICES.txt"
rust=$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html
for system in linux-x64 linux-arm64 macos windows-x64; do
	name=NS2Upload-$version-$system
	exe=; [ $system != windows-x64 ] || exe=.exe
	mkdir "$work/$name"
	install -m 755 "$in/$system/ns2$exe" "$in/$system/ns2upload$exe" "$work/$name/"
	install -m 644 LICENSE docs/GUIDE.md "$work/THIRD-PARTY-NOTICES.txt" "$work/$name/"
	install -m 644 "$rust" "$work/$name/RUST-STANDARD-LIBRARY.html"
	case $system in
	linux-*) tar -C "$work" --owner=0 --group=0 -czf "$out/$name.tar.gz" "$name" ;;
	*) (cd "$work" && zip -qr "$out/$name.zip" "$name") ;;
	esac
done
install -m 644 "$in/ns2upload.nro" "$work/THIRD-PARTY-NOTICES.txt" "$out/"

# The source of exactly this, with the parts of other repositories the console's program is built from:
# GitHub's own archives leave those out.
src=NS2Upload-$version-source
git archive --prefix="$src/" -o "$work/src.tar" HEAD
git -C third_party/ava1 archive --prefix="$src/third_party/ava1/" -o "$work/ava1.tar" HEAD
git -C third_party/kaihen archive --prefix="$src/third_party/kaihen/" -o "$work/kaihen.tar" HEAD libkaihen
tar -Af "$work/src.tar" "$work/ava1.tar"
tar -Af "$work/src.tar" "$work/kaihen.tar"
gzip -9nc "$work/src.tar" > "$out/$src.tar.gz"

# What NS2Upload reads to find a new version (engine/crates/ns2-engine/src/update.rs). It counts only with a signature
# beside it, tools/sign_update.sh: nothing may change it after that.
entry() { printf '"%s":{"name":"%s","sha256":"%s","size":%s}' "$1" "$2" "$(sha256sum "$out/$2" | cut -d' ' -f1)" "$(stat -c %s "$out/$2")"; }
{
	printf '{"version":"%s","files":{' "$version"
	for system in linux-x64 linux-arm64; do entry $system "NS2Upload-$version-$system.tar.gz"; printf ,; done
	for system in macos windows-x64; do entry $system "NS2Upload-$version-$system.zip"; printf ,; done
	entry console ns2upload.nro
	printf '}}\n'
} > "$out/latest.json"

(cd "$out" && sha256sum -- * > "$work/SHA256SUMS.txt")
mv "$work/SHA256SUMS.txt" "$out/"
ls -l "$out"
