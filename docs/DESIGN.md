# NS2Upload: design

2026-12-23. **Measured** means tried on the Switch 2 (firmware 23.0.1, kaiHEN 20261208.1); anything else is marked as a plan or an inference.

## What it is for

> Open NS2Upload on the Switch 2. Your saves and captures are copied to your computer, and the homebrew and mods you changed there arrive on the console. Only what changed moves, and every byte is checked.

Copying files alone is already well served on this console: other homebrew does it over USB at far higher speed than Wi-Fi allows, and there are FTP servers. PS5Upload's reason to exist (getting big games onto the console) is not the gap here. The gap is **looking after the console**: homebrew has full access to the system, kaiHEN itself warns that a bad program can brick it, and the saves live in only one place.

| | Who does it today | NS2Upload |
|---|---|---|
| Save backup | By hand, one game at a time, onto the same SD card | All games and users, to the computer, with versions |
| Captures | By hand | New ones arrive by themselves |
| Homebrew and mods | Copy, overwrite, hope | A folder on the computer kept in step; mods switched on and off |
| Large copies | USB or FTP | Resumes after a cut, verified, encrypted; phone, computer or server |
| Homebrew development | NetLoader: open it by hand each time, no log | Send, start, read the log |

**Not in it:** installing or launching games (other homebrew does that well, and it brings keys and piracy with it), writing to the internal storage, cheats, and a USB mode.

## What homebrew can do here (measured)

`helper/probe` holds the two programs that found this out.

| Question | Answer |
|---|---|
| Memory for a homebrew program | 9 GB |
| SD card | write 119 MiB/s, read about 400 MiB/s; 5 GiB files work (exFAT) |
| Installed games | listed in 1 ms, all with sizes; some without name and icon, unexplained |
| Saves | all, of every user, listed; one opened read-only without its game |
| Captures | listed, on the SD card and internally |
| Battery, temperature, network kind | yes |
| A picture of the screen | refused (0x7FECE) |
| The game that is running | not answered (0x615) while homebrew is in front |

Where the SD card differs from POSIX. Each of these broke or would have broken AVA1's C code:

| | |
|---|---|
| Rename onto an existing file or an empty folder | refused |
| A file open for writing | cannot be opened again, moved or deleted, even by the program that has it open; `stat` fails on it too |
| Opening a folder (to sync it), `pread`, `pwrite` | do not exist |
| Names | ignore case; `:` is refused |
| Setting a file's date | no call for it |
| Threads waiting in socket calls | at most 16; the next call waits. 20 threads with 14 sessions: 1.3 s |

## Shape

The same three parts as PS5Upload and PS4Upload, so that one person can work on all three.

```text
 app (computer, phone)   ─┐
 AI agents (MCP)          ├─ HTTP ─ engine (Rust) ─ AVA1, TCP 9140 ─ helper (C, .nro) ─ SD card
 ns2 (command line) ──────┴──────────── AVA1 ───────────┘                             └ saves, captures, games
```

- **Helper** (`helper/`, built with ounce-devkit): AVA1's node plus a few calls of its own. State in `/config/ns2upload`.
- **AVA1** (`third_party/ava1`, pinned to a tag): encryption, pairing with a code on the TV, resume, verification. Unmodified. What the console lacks is supplied at link time by `helper/source/nx_posix.c`, tested on the PC against a model of the card's rules with the power cut at every step.
- **Engine** (`engine/`): starts as the `ns2` command. PS4Upload's `ps4upload-ava1` crate (sessions, uploads, archives unpacked on the way) is the next thing to port; the app follows.
- **The computer connects to the console**, never the other way: a network may not let the console reach the computer.

### A program first, a plugin later

| | Program (`.nro`) | Plugin (`/kaihen/plugins/*.nso`) |
|---|---|---|
| Runs | while it is open | from start-up, also during games |
| If it goes wrong | close it; at worst back to HOME | can hold up kaiHEN's start; needs the SD card taken out to undo |
| Fits | everything in phases 1 to 3 | backups that need no thought |

Start with the program: every feature works in it, and "open it and it catches up" is already useful. The plugin reuses the same `node.c` once the program has proved itself, and is installed only when the person turns it on. **Unknown:** how much memory and how many sockets a plugin may use, and what it costs a running game.

### Saves

Read-only first. The helper mounts one save read-only and shows it to AVA1 as a folder, so a backup is an ordinary download and a second one sends only what changed. The engine keeps versions: a new one only when something differs.

Restoring comes later and separately, because it is the one feature that can destroy what it protects: it always backs up the current save first, refuses while the game runs, and is confirmed with a button on the console.

### Mods

kaiHEN reads `/kaihen/contents/<id>/`, where a Switch 2 game's id starts with `04` although its mods are published under `01`. Getting that folder wrong is the usual mistake, and the helper knows every installed game's real id. A mod set is a folder on the computer; switching it on uploads it, switching it off moves it aside on the card. This needs one narrow exception to the rule below that nothing writes under `/kaihen`: `contents` and `exefs_patches` only.

## Safety rules

1. Paired devices only. The code is on the TV, never in the log.
2. No writes to `/Nintendo`, `/kaihen` (mods excepted, above) or the helper's own folder; no reads of the helper's own folder, except its log. AVA1 asks only about a job's **root**, so any root that *contains* one of these is refused too (`policy.c`; tried on the console).
3. Nothing writes to the internal storage. Saves are mounted read-only until restore exists.
4. A replaced file is either the old one or the new one after a power cut, never neither. **Not yet tried by pulling the power.**
5. The helper ends all its threads and connections before it closes: ones left behind crash the next homebrew.

## Phases

Each ends in something usable, tried on the console.

| | What | State |
|---|---|---|
| 0 | Helper with AVA1; `ns2 info`, `send`, `get` | **Works** ([results](TESTING.md#helper-on-the-switch-2--2026-12-23)) |
| 1 | **Saves**: list games and saves, back up all, keep versions. Captures. `ns2 backup` | next |
| 2 | **Keep in step**: a homebrew folder and mod sets; file list, delete, rename; send and start a program, follow its log | |
| 3 | Engine with HTTP and MCP, then the app (from PS4Upload's), then phone and Docker | |
| 4 | The plugin: backups with no one opening anything. Restoring saves | |

Saves come before the app because they are the reason to install it, and the command line proves them sooner.

## Known gaps

- Wi-Fi gives 8 to 12 MiB/s here, and the network is the limit, not the card. The dock's wired port has not been measured.
- 300 small files take about 6 s on first copy; over half of that is syncing them to the card.
- Files copied to the console get the time of copying, not their own date.
- Copying from one folder of the console to another through AVA1 (`job.copy`) must stay off: the card gives every file the same inode number, which its loop check relies on.
- AVA1 prints a line every 10 s about a finished job whose journal it still holds open. Harmless; for AVA1 to change.
- **Updating a folder can get stuck** (AVA1 bug, also in 1.0.23 on Linux; reproduced by the AVA1 session, no fix scheduled). If the power goes, or a journal write fails, at the moment a changed folder starts to be sent again, every later send of it ends with "the destination is not empty". The folder on the console keeps its old contents, undamaged. Needs a fix in AVA1 before phase 2 relies on updates; sending under a new job id may get around it (not tried).
- Sleep, handheld mode and the wired network are untested.

## Open decisions

1. **Is "looks after your console" the right product?** The alternative is a plain file sender.
2. **License.** Proposed: GPL-3.0-or-later, as PS4Upload and PS5Upload, whose code it will reuse. kaiHEN's own code (GPL-2.0 only) must then not be copied in; its plugin library is ISC and can be used.
3. **AVA1.** Its session advises moving the replace, folder-sync and file-limit hooks into AVA1 itself. That needs approval for Switch work in that repository. Until then the shim here does the job.
