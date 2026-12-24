#!/bin/sh
# AVA1's sender for the plugin: AVA1 reads 32 MiB ahead of the network and lets 64 MiB be under way, and has no
# setting for it, while the plugin has 64 MiB for everything. Three numbers are made smaller, nothing else.
# Fails when a later AVA1 has other lines there.
#     small_send.sh <ava1_send.c> > <smaller one>
set -e
lines=$(grep -cxE '#define READ_AHEAD \(32u << 20\)|#define WINDOW_MAX \(64ull << 20\)|    r\.chunk = 4u << 20;' "$1")
if [ "$lines" != 3 ]; then
    echo "small_send.sh: $1 is not the one this was written for: found $lines of 3 lines" >&2
    exit 1
fi
sed -e '/^#define READ_AHEAD /s/32u/4u/' -e '/^#define WINDOW_MAX /s/64ull/8ull/' -e '/^    r\.chunk = /s/4u/1u/' "$1"
