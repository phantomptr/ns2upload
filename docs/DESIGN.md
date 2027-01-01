# NS2Upload: design

2026-12-23. **Measured** means tried on the Switch 2 (firmware 23.0.1, kaiHEN 20261208.1); anything else is marked as a plan or an inference.

## What it is for

> A time machine for your Switch 2. Open NS2Upload and your saves and your whole homebrew setup are copied to your computer, with older versions kept. When an update or a mod breaks something, put back the version that worked.

It is a program of its own. Sharing one app with PS5Upload and PS4Upload was the first plan and was not built: see Shape.

### What other kaiHEN homebrew taught us (2026-12-23)

Read: 14 READMEs, some in part, plus the one-line descriptions of about 100 of the 157 GitHub projects that match "kaihen" and of the brewstore catalog. Nothing below was run by us, and the figures are the projects' own.

| Already done well by others | So NS2Upload |
|---|---|
| Two-way save sync with a computer: **Hozon** (`<title id>/` folders, asks when both sides changed) | does not sync saves. It keeps **history**, one way, in the same folder layout so both can be used |
| Save managers on the console: JKSV-NS2, Checkpoint | same |
| Fast copying: **SW2Transfer** (99 MB/s, web page, FTP, plugin), Kai-MTP (about 200 MiB/s over USB) | does not compete on speed. It offers resume, verification and encryption; most others have a password at best |
| Mods: **KaiMods** (GameBanana and Nexus, checks each mod against the game) | no mod store. Mods are part of the backup |
| Updating homebrew: KaiUpdater, brewstore, gh-updater | no store |
| Agents: Grok-NX-2 and NS2MCP serve MCP from the console | MCP stays in the engine on the computer, behind pairing |

**The gap:** updaters and HEN switchers each roll back their own files. None of those read keeps versions of the whole setup (`/kaihen`, `/config`, `/switch`, mods, saves) away from the SD card. AVA1 makes it cheap: an unchanged folder of 301 files took 0.2 s.

**Ideas to take** (ideas, not code; licenses differ):

| Idea | From |
|---|---|
| The plugin in two parts: a tiny loader that kaiHEN starts, and the real program, which can be replaced without a restart | SW2Transfer |
| A guard file: if the plugin took the console down last time, it is not loaded at the next start | SW2Transfer |
| The program becomes the plugin's screen when the plugin is running | SW2Transfer |
| Before a save is overwritten: copy it, leave a "pending" mark, write, read back, and finish or undo at the next start | Hozon |
| Never treat an empty or missing side as "delete the other"; stop when more than half the files vanish | Hozon |
| Block the HOME button while a save is being written | Hozon |
| "Close the game first" as a check, not advice | Hozon |
| Say on the first screen what the program writes, and what it never touches | KaiMods |
| A plugin that serves files needs little: 2 MiB of heap when idle | kaihen-ftpd-plugin |
| Pictures of the screen are possible from a plugin, though refused to our program | Grok-NX-2, OunceDVR |

**To avoid:** no password at all (Grok-NX-2, the FTP servers); replacing kaiHEN's own files (OunceDVR, Chlorine); anything that leaves traces in the system's error log (Chlorine warns of bans).

**Not in it:** installing, dumping or launching games, writing to the internal storage, cheats, a USB mode, a store.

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
| Detached threads | not possible: each keeps its place among a program's 296 after it has ended. Used up after some 70 connections; then the next homebrew crashes too (`nx_threads.c`) |
| Threads waiting in socket calls | at most 16; the next call waits. 20 threads with 14 sessions: 1.3 s |

## Shape

```text
 page (computer, phone)  ─┐
 AI agents (MCP)          ├─ HTTP, 19410 ─ engine ─┐
                                                   ├─ ns2-core ─ AVA1, TCP 9140 ─ helper (C, .nro) ─ SD card
 ns2 (command line) ───────────────────────────────┘                                              └ saves
```

- **Helper** (`helper/`, built with ounce-devkit): AVA1's node plus a few calls of its own. State in `/config/ns2upload`.
- **AVA1** (`third_party/ava1`, pinned to a tag): encryption, pairing with a code on the TV, resume, verification. Unmodified. What the console lacks is supplied at link time by `helper/source/nx_posix.c`, tested on the PC against a model of the card's rules with the power cut at every step.
- **ns2-core** (`engine/crates/ns2-core`): transfers, backups, putting them back. `ns2` (ns2-cli) and `ns2upload` (ns2-engine) are two faces of it.
- **Engine** (`ns2upload`): one program that serves its page, backs up by itself, and answers MCP at `/mcp`. PS4Upload's app was not ported: it is large and about a PS4, and one page serves computer, phone and Docker alike.
- **One connection for each computer**: the helper ends the older one when a computer connects again. So whoever works with the console holds a lock file in the state folder and the others wait (`Client::hold`); the engine's idle connection makes room.
- **The computer connects to the console**, never the other way: a network may not let the console reach the computer.

### Finding the console

`find.rs` in ns2-core asks every address of the computer's own networks (private ones only, at most the 254 with the same first three numbers) on TCP 9140. AVA1's server gives its key and name in its first answer, before the client says who it is. The search hangs up there, so the TV shows no code and nobody's connection ends. The console needs nothing new for it: 0.0.1 is found too. A question to all at once (broadcast) would need an answer from the console, also from the plugin with its little memory.

- **First start:** the page searches while somebody looks at it and offers what it found. A person chooses, because there can be several.
- **Another address:** the engine remembers the key of its console. When that is away it searches at the second look and then every 10 minutes, and follows only the same key. An address that is a name is left alone, and an address somebody typed forgets the key.

### A program, and a plugin behind it

| | Program (`.nro`) | Plugin (`/kaihen/plugins/ns2upload`) |
|---|---|---|
| Runs | while it is open | from the start of the console, also during games |
| Does | everything | backups and files; no pairing and no putting back, which need its screen and buttons |
| If it goes wrong | close it; at worst back to HOME | a crash ends only the plugin (tried) |

Both are the same node (`helper/source`), with the same port, key and state folder, so they take turns: the program ends the plugin when it opens and starts it when it closes. The program carries the plugin inside, keeps it up to date, and switches it on and off with − ("Background"). Off means that nothing of it stays on the card.

What keeps the plugin from being a nuisance (`helper/source/background.h`):

- Switching it on does not make it start with the console yet: it carries kaiHEN's own mark for that (`flags/manual.flag`) and removes it itself after it has run well for a minute.
- It leaves a guard file for its first minute. Found at its start, that means the last one ended badly soon after its own, perhaps with the whole console, or only that somebody restarted the console just then. So it tries once more; after two such starts in a row it switches itself off, and the program says so.
- When the network is not ready at its start, it tries again every 5 seconds. That is no bad start.
- 64 MiB of heap out of 193 for all of the system's programs. It needs 7 idle, about 30 in a backup, up to 60 when dozens are cut off within seconds. For that AVA1 gets smaller numbers (`node_start` in `node.c`), and finished transfers are released at once.
- AVA1 is told how many files may be open. Left to itself it opens files until the console refuses, and for that moment nobody else, like a game, could open any. The program does the same.
- It closes a save from which nobody has read for 15 s: a game may not start on a save that is held open.
- A transfer that was cut off is let go after a second, in the program too: the console opens no save twice, so the next backup would go without it.

kaiHEN's plugin guide is `third_party/kaihen/libkaihen/PLUGINS.md`. A plugin needs a kaiHEN that can start and stop plugins (6 December 2026); with an older one the program works as before and does not offer it.

### Starting with the computer

Automatic backups end with the engine, so it can start at the login (`autostart.rs`): an entry in the desktop's autostart folder on Linux, a launch agent on macOS, a `Run` value of the user in the Windows registry. It has the program with `--background` and the options it was started with; no window (`FreeConsole` on Windows), so the page has a button that quits. When the program was moved, its next start corrects the entry, but only for the state folder that made it. Where nobody logs in to a screen (a server, Docker) the page does not offer it. `tools/try_autostart.sh` starts the entry as each system would.

### Updates of NS2Upload itself

`update.rs`, after PS5Upload's. Once a day, unless it is switched off, the engine reads `latest.json`: the newest version and name, size and SHA-256 of its files.

- **Where from:** github.com, then api.github.com (which gets through in some networks where the other does not), then SourceForge, where every release is copied to within the hour. The next one is asked when one does not answer, has something that is not ours, or in a download stays under 20 KB a second for a minute. The setting only changes who is first. Who chose SourceForge still hears of a version that only GitHub has yet.
- **What is believed:** `latest.json` only with our Ed25519 signature beside it (`latest.json.sig`), from GitHub too. The files' addresses are not in the list; they are made from the version and the name. An old list, played back by somebody, only says that there is nothing new.
- **The computer:** the new programs are unpacked beside the old ones and must first say their version there. Then it waits for the running job, exchanges the files by renaming, and starts the new one with the same options; on Linux and macOS in the same process, so a service manager notices nothing. If any of it fails, the old ones stay.
- **The console:** its program is offered from the page when it is older than the engine, and sent over the ordinary way, to wherever `ns2upload.nro` is under `/switch`.
- **The key** is in the repository's environment `release`, which only tags can use, and with the owner. Without it a release fails instead of going out as one that nobody can update to. A new key goes into `KEYS` one version before it is used.

### When the engine backs up by itself

With the program: each time it is opened. With the plugin the console is always there, so (`due` in `app.rs`): when a game was closed, because it has saved then and nobody is playing; when the console comes back after more than 10 minutes without a backup; every 6 hours; and with a game left open, once a day. That game's own save is refused by the console until it is closed; the backup then keeps the copy before and says so.

Versions made this way make room (`versions::thin`): all of the last week stay, then the last one of each day, after two months the last one of each month. A version that somebody asked for is never removed, and neither is the last one before an update.

**Updates.** The console says its system's version; kaiHEN's is in `/kaihen/system.json`, so in every backup. The first backup after an update of the system is a new version even when no file changed.

### A connection that breaks

Sending, downloading and backing up go on by themselves over a new connection, for as long as something still arrives within two minutes. What is there already is known by the job's id, which is the same for the same files and place. For a save the id also has its commit number: its files have no dates, so only that tells an old piece from a new one.

### Saves

Read-only first. The helper mounts one save read-only and shows it to AVA1 as the folder `/.ns2-saves/<id>`, so a backup is an ordinary download. The console numbers each time a game saves (its commit number), so a save that did not change is not even opened. Dates inside a save do not exist.

A game's save can be unreadable while the game runs. Then the backup keeps the copy it had, says so, and tries again next time. Something that could not be read and has no copy is noted in the version as missing, or putting the version back would delete it. A save can also hold folders deeper than the console lets a program open (seen in one that an exploit had written to): those are left out, counted and reported.

Putting one back is described below. It never makes a save the console does not have: start the game once for that.

### The card on the page

The top of the card comes from the helper's own list, a folder from AVA1's list of what a download would have: no change of the helper was needed. That list has the whole folder, so opening one with 6000 files takes 7 s. The engine keeps it for five minutes, or until a job ends or the folder is opened again: what is inside opens at once. `/Nintendo` is not shown.

- **To the browser:** the engine copies it into its state folder first, makes one uncompressed .zip of a folder (`zip.rs`), and removes it when the browser has it.
- **From the browser:** all files of a lot arrive there first and go to the console as one job, each folder as a whole. So a page that was closed in the middle sends nothing.
- **Leaving out:** a tick is kept until the next backup, which then remembers it like `--without`: the backup folder stays the only place that knows.
- **No deleting or renaming:** what changes the card asks on the console, and that would need calls of its own.

### The screen on the TV

- **The same idea as the page:** a line of time; blue is what is on the console now, coral is what is from before. So a game whose save is newer than the last backup has a blue dot.
- **Whether a save is in a backup** the console cannot know: a download that ended says nothing about the version being finished. So the computer tells it (`backup.done`) after the version has its final name: the commit number of each save that was read. One that was in use is not named, and keeps its dot. Kept in `/config/ns2upload/last-backup.txt`.
- **Drawn by ourselves** (`paint.c`, `view.c`), into the system's frame buffer, with the console's own font. No graphics library: a screen that mostly stands still needs none, and it is painted only when something changed or moves. `view.c` knows nothing of the console, so `helper/tests/test_view.c` draws every page on the PC; the pictures in this repository come from there.
- **Without a picture** (no font, no frame buffer) the program writes the old text instead. Emutron tests that one.
- **A question must have been on the TV for 0.6 s** before a button answers it: X may have been meant for something else.
- **Covers** come from the console (`game.cover`) after a backup and stay in `.covers` in the backup folder, so a game that was deleted still has one.

### The setup

Everything on the SD card except `/Nintendo`, the helper's own folder and copies of games. A list of known folders was tried first and missed things: homebrew also keeps its files at the top of the card (like `/retroarch`). Copies of games have to stay out because people keep them inside the setup. The rule: any file over 256 MiB, and installers and disc images over 16 MiB. Each version records what was left out, and `--without <folder>` leaves out more.

Backing up only reads.

### Putting a version back

`ns2 <address> restore <folder>/<version>/<what>`: a file or folder of the setup, all of it, or one save as a whole. The order makes it safe:

1. Back up what is there now. If that cannot be done completely for this part, stop.
2. Send only what differs to `/config/ns2upload/restore/new`, where it changes nothing. AVA1 verifies it.
3. The console shows what, from when, how many files are written and deleted, and waits for X. Two minutes without an answer, or the computer gone, is a No.
4. The console exchanges the files: all of them or none (`swap.c`). A replaced file is moved aside, not deleted. A mark on the card says that it is going on; found at the next start, it means: undo. A file on the card that somebody wrote to since stays as it is, and so does a whole save that its game wrote to: what was played is worth more than what would come back. For a save, what is replaced is copied to the card first, writing stays within the save's journal, and all of it is read back. HOME is blocked meanwhile.
5. Back up again and compare with the version asked for. What was put back is read for this whatever its date and size say: the console dates it when it writes it, which can be the second the file before it was from.

`/kaihen` can be written this way and no other. Two files are put back only when named: the helper itself, and kaiHEN's log. Files that backups leave out are never touched; where one is in the way, the restore is refused.

If the power goes in the moment `/kaihen` is being exchanged, kaiHEN may not start, and then the helper cannot undo it either: the old files are on the card in `/config/ns2upload/restore/old`. The exchange only moves files, so that moment is short.

### Versions on the computer

One plain folder per version, `2026-12-23 17.05.11/`, with `saves/<user>/<title id>/`, `setup/` and `backup.json` (names, sizes, dates, BLAKE3 of every file). Any file manager opens it; nothing of ours is needed to get a file back.

- An unchanged file is one file on the disk with a name in each version (a hard link; a copy where the drive has none). Files are read-only, because changing one would change it in every version.
- A version appears under its name only when it is whole. An interrupted one stays in `.unfinished` and goes on from there, but a save it was in the middle of is read anew: its files have no dates, and the game may have saved since.
- No new version when no contents changed; a new date alone is no change.
- One folder holds one console's backups.
- **It is not encrypted**, and a setup can contain console keys and passwords of other homebrew. Whoever can read the folder can read those.
- Only automatic versions are ever removed, see above.
- What kaiHEN notes at each start or game (its log, three status files) is not part of a backup: with it no two would be the same.

## Safety rules

1. Paired devices only. The code is on the TV, never in the log.
2. No writes to `/Nintendo`, `/kaihen` (except putting a version back, above) or the helper's own folder; no reads of the helper's own folder, except its log. AVA1 asks only about a job's **root**, so any root that *contains* one of these is refused too (`policy.c`; tried on the console). The one exception is reading `/config`: the helper's own folder in it is hidden from the listing (`nx_posix.c`).
3. Nothing writes to the internal storage but putting a save back, after a button on the console.
4. A replaced file is either the old one or the new one after a power cut, never neither. **Not yet tried by pulling the power.**
5. The engine answers only this computer, and only its own page: other names (DNS rebinding) and other pages (`Origin`) are refused. With `--lan` everybody needs the key, this computer too. A restore still needs the button on the console (`guard.rs`).
6. The helper ends all its threads and connections before it closes: ones left behind crash the next homebrew.

## Phases

Each ends in something usable, tried on the console.

| | What | State |
|---|---|---|
| 0 | Helper with AVA1; `ns2 info`, `send`, `get` | **Works** ([results](TESTING.md#helper-on-the-switch-2--2026-12-23)) |
| 1 | **Time machine**: back up all saves and the homebrew setup, keep versions, show what changed. `ns2 backup`, `ns2 history` | **Works** ([results](TESTING.md#backup-of-the-switch-2--2026-12-23)) |
| 2 | **Put it back**: files of the setup and saves, with Hozon's safeguards | **Works** ([results](TESTING.md#putting-a-version-back--2026-12-23)) |
| 3 | Engine with a page for computer and phone, automatic backups while it runs, MCP, Docker | **Works** ([results](TESTING.md#the-engine-and-its-page--2026-12-23)) |
| 4 | The plugin: backups with no one opening anything | **Works** ([results](TESTING.md#the-plugin--2026-12-24)), except that starting with the console is not tried yet |
| Any time | For our own homebrew: send, start, read the log | |

The backup comes before the app because it is the reason to install it, and the command line proves it sooner.

## Known gaps

- 7 to 12 MiB/s here, and that is this network, not the helper: with 4 times the receive buffer and 2, 4 or 8 lanes it stays there, and OunceShell's FTP gives the same (9 up, 11 down, 11 with three at once). Others report 33 MB/s over Wi-Fi and 108 wired, so the helper's own ceiling is still unmeasured.
- 300 small files take about 6 s on first copy; over half of that is syncing them to the card.
- Files copied to the console get the time of copying, not their own date.
- A backup knows a changed file by its size and its date in seconds. One that is changed twice within a second, with a backup in between and the same size, is missed until it changes again.
- Copying from one folder of the console to another through AVA1 (`job.copy`) must stay off: the card gives every file the same inode number, which its loop check relies on.
- AVA1 prints a line every 10 s about a finished job whose journal it still holds open. Harmless; for AVA1 to change.
- Restores are uploaded to a new folder under a new job id each time, so an interrupted upload starts over. AVA1 would allow one id that resumes; not changed yet.
- Handheld mode and the wired network are untested. Sleep and the plugin's start together with the console are tried only on the pretend Switch.
- A file that a homebrew program has open for writing cannot be read (seen: hbmenu and a cache of its own in `/config`). The backup has everything else, keeps that file's copy from before and names it; the next one after it was closed has it. The console refuses even a look at such a file, so the helper lists it without permissions, size or date (`nx_posix.c`), and the page shows it as empty. A program that opens a file while its folder is being copied still costs that folder.

## Open decisions

1. **AVA1.** Its session advises moving the replace, folder-sync and file-limit hooks into AVA1 itself. That needs approval for Switch work in that repository. Until then the shim here does the job.
