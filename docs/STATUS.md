# Status

2027-01-01. **0.0.8** is out; the first release was 0.0.1 on 2026-12-26. Everything planned works on one Switch 2 (system 23.0.1, kaiHEN 20261219.1): transfers, backups with older versions, putting them back, the page with automatic backups, MCP, and the plugin. Results: [TESTING.md](TESTING.md). Known gaps: [DESIGN.md](DESIGN.md#known-gaps).

## Done for the first release

- [x] 2026-12-26: starting with the computer passed on Linux, Windows and macOS, without a real login.
- [x] 2026-12-26: the SD card on the page (look, download, send whole folders), leaving folders out there, starting with the computer, updates marked between the backups. The console's program only got an icon.

- [x] The plugin starting together with the console, and sleep: tried only on the pretend Switch. The first release goes out without having tried them on a console; its notes say so.

## Done for 0.0.2

- [x] 2026-12-26: AVA1 1.0.29 on both ends, tried on the Switch 2. A backup started again right after Stop waits for the stopped one to finish writing (in 0.0.1 it could end with "Directory not empty"), and a big file that disappears while the console receives it is noticed.
- [x] 2026-12-27: a file that a program on the console has open no longer keeps its whole folder out of the backup. Tried on the Switch 2 with hbmenu.
- [x] 2026-12-27: AVA1 1.0.30 on both ends. A copy goes on after many broken connections instead of standing still. Copying, cutting off and going on tried on the Switch 2; breaking single connections only on the pretend Switch.

## Done for 0.0.3

- [x] 2026-12-27: AVA1 1.0.31 on both ends. A folder sent to a place where another upload was stopped no longer gets that one's unfinished files. Tried on the pretend Switch and on the Switch 2.
- [x] 2026-12-27: qrcode 0.15 for the phone's QR code. A QR reader on a computer reads the same link from it; not tried with a phone's camera.

## Done for 0.0.4

- [x] 2026-12-27: finding the console without typing its address, and again when its address changed. Tried with the Switch 2.
- [x] 2026-12-27: every controller works in the console's program, not only the first. Tried with a second one on the Switch 2.

## Done for 0.0.5

- [x] 2026-12-29: AVA1 1.0.32 on both ends. A stopped upload stays when another folder of the same name is sent at once. Tried on the pretend Switch and on the Switch 2.
- [x] 2026-12-29: updates itself on the computer and the console, from GitHub or SourceForge. Tried on Linux with a silent GitHub, and on the Switch 2.

## Done for 0.0.6

- [x] 2026-12-30: AVA1 1.0.35 on both ends, and downloads and saves that go on after a break. Tried on the Switch 2 with a connection that breaks every 4 seconds.

## Done for 0.0.8 (there is no 0.0.7)

- [x] 2026-12-31: a page that thanks the supporters, in the program and on the website, and the same names in the README.
- [x] 2027-01-01: AVA1 1.0.37 on both ends. Before a restore moves files that have just arrived, AVA1 puts all of them in their place.
- [x] 2027-01-01: a real screen on the TV: covers, what is not in a backup yet, what is being copied, pairing, putting back, thanks. Covers on the page too. Tried on the Switch 2.

## Not tried

The plugin's start with the console and sleep on a real console, playing while a backup runs, days of running, a real power cut, a full SD card, handheld, the wired network, putting `/kaihen` itself back, a real phone. On Windows and macOS only the automatic tests run.

## Ideas for later

1. More than one console.
2. Put back only what changed since a chosen version.
3. Encrypted backups.
4. Restores that go on after `ns2upload` was closed in the middle of an upload. (A lost connection is no problem already.)
5. Screenshots and videos in the backup.
6. Deleting and renaming on the card from the page, with a button on the console.
7. Another library for dates: `chrono` is no longer maintained (RUSTSEC-2026-0543, no known fault).
