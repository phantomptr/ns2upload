#!/usr/bin/env bash
# Signs the list of a release's files, which NS2Upload believes only with this signature: latest.json.sig beside it.
#
#   tools/sign_update.sh <latest.json>            signs with the key in UPDATE_SIGNING_KEY (Ed25519, PEM), then checks
#   tools/sign_update.sh --check <latest.json>    only checks the signature that is there
#
# It checks against the public keys in engine/crates/ns2-engine/src/update.rs, or the one in UPDATE_PUBLIC_KEY.
set -euo pipefail
check=; [ "${1:-}" != --check ] || { check=1; shift; }
[ $# = 1 ] || { sed -n '2,7s/^# \{0,1\}//p' "$0" >&2; exit 2; }
list=$1
openssl=${OPENSSL:-openssl} # OpenSSL 3; a Mac has another one under that name
source=$(dirname "$0")/../engine/crates/ns2-engine/src/update.rs
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

if [ -z "$check" ]; then
	[ -n "${UPDATE_SIGNING_KEY:-}" ] || { echo "UPDATE_SIGNING_KEY is not set: nobody could update to this release" >&2; exit 1; }
	(umask 077; printf '%s\n' "$UPDATE_SIGNING_KEY" > "$work/key")
	"$openssl" pkeyutl -sign -rawin -inkey "$work/key" -in "$list" -out "$work/sig"
	base64 < "$work/sig" | tr -d '\n' > "$list.sig"
	echo >> "$list.sig"
fi

base64 -d < "$list.sig" > "$work/sig"
keys=${UPDATE_PUBLIC_KEY:-}
[ -n "$keys" ] || keys=$(sed -n 's/^const KEYS: .*= &\[\(.*\)\];/\1/p' "$source" | tr -d '",')
for key in $keys; do
	# What comes before the 32 bytes of an Ed25519 key in the form openssl reads.
	{ printf '\x30\x2a\x30\x05\x06\x03\x2b\x65\x70\x03\x21\x00'; base64 -d <<< "$key"; } > "$work/public"
	if "$openssl" pkeyutl -verify -rawin -pubin -keyform DER -inkey "$work/public" -in "$list" -sigfile "$work/sig" > /dev/null 2>&1; then
		echo "$(basename "$list"): the signature is good"
		exit 0
	fi
done
echo "$(basename "$list") is not signed with a key that NS2Upload knows" >&2
exit 1
