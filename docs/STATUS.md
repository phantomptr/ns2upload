# Status

2026-12-24. Everything planned works on one Switch 2 (system 23.0.1, kaiHEN 20261219.1): transfers, backups with older versions, putting them back, the page with automatic backups, MCP, and the plugin. Results: [TESTING.md](TESTING.md). Known gaps: [DESIGN.md](DESIGN.md#known-gaps).

## Before the first release

- [x] The plugin starting together with the console, and sleep: tried only on the pretend Switch. The first release goes out without having tried them on a console; its notes say so.

## Not tried

The plugin's start with the console and sleep on a real console, playing while a backup runs, days of running, a real power cut, a full SD card, handheld, the wired network, putting `/kaihen` itself back, a real phone. On Windows and macOS only the automatic tests run.

## Ideas for later

1. A version made when the system or kaiHEN has changed, marked as such.
2. Put back only what changed since a chosen version.
3. Encrypted backups.
4. Restores that go on after `ns2upload` was closed in the middle of an upload. (A lost connection is no problem already.)
5. Screenshots and videos in the backup.
