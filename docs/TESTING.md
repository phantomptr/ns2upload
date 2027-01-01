# What was tested, and how

Everything here ran on one Switch 2 unless it says "pretend Switch": that is Emutron (our pretend consoles, not public yet; called console-testbed until 2026-12-29), which runs the helper's own source on a computer.

## Helper on the Switch 2 — 2026-12-23

Switch 2, firmware 23.0.1, kaiHEN 20261208.1, hbmenu 3.6.1, Wi-Fi. Helper 0.0.1 with AVA1 1.0.23, sent with NetLoader and driven with NS2Bench.

| Test | Result |
| --- | --- |
| Pair with the code on the TV; still paired after the helper was closed and sent again | Pass |
| 300 small files (5.9 MiB) there and back | Identical; 6.8 s there, 0.9 s back |
| 200 MiB file, client killed after 64 MiB, same command again | Went on from there; identical when read back. About 11 MiB/s |
| Replace a 30 MiB file with different contents | Identical when read back |
| Same folder again with 60 of 301 files changed | Only 0.5 MiB sent, 2.1 s; identical |
| Same folder again, nothing changed | 0.2 s, nothing sent |
| Read `/config`, `/config/ns2upload/identity`; write `/config/NS2UPLOAD`, `/kaihen` | All refused |
| HOME menu opened during a 150 MiB transfer | It went on and finished; 9.4 MiB/s |
| Close with +, then start another program | hbmenu and the next program run normally |

Found and fixed on the way: `stat` fails on a file that is open for writing, so AVA1's journal looked missing and replacing it failed. No user file was damaged; the job was refused. `helper/tests` now models that rule.

Not tested: power cut, console sleep, handheld, wired network. (Files over 4 GiB: tried later the same day, see the engine below.)

PC tests: `make test`. The probes: `make send-probe CONSOLE=... [PROBE=ns2caps]`, results on screen and on TCP 9141. `ns2probe` writes only in `/switch/ns2upload/probe` and removes it; `ns2caps` writes nothing.

## Backup of the Switch 2 — 2026-12-23

Same console and network. `ns2 backup` into a folder on the PC, reading real saves and a real SD card; nothing was written to either but the helper itself and, for one check, a probe that was deleted again.

| Test | Result |
| --- | --- |
| All saves of all users | All copied; the empty ones are empty on the console too |
| The saves against `ns2saves`, a separate program that hashes them with the console's own calls | All files identical |
| `/config` and `/kaihen` against OunceShell's FTP | All files identical but one, which is a cache file OunceShell had open itself |
| Client killed after 187 of 975 MiB of `/switch`, same command again | Went on from there; the result is identical to a backup made in one go |
| The whole card, 2.7 GiB kept (1.6 GiB of it new since the version before) | 172 s, exit 0, nothing missing. Five versions take 2.8 GB |
| Nothing changed | 15 s; no new version |

Found on the way, all fixed:

- Big files, like copies of games, can lie inside `/switch` and `/kaihen` too. The first design would have copied them all.
- One save holds folders nested deeper than the console can open, which made the whole save unreadable. Now that one entry is left out and reported.
- Homebrew also keeps files at the top of the card, which a fixed list of folders missed.
- AVA1 takes a read error in the middle of a folder for its end. The helper now makes the whole download fail instead (`test_nx_posix.c`).

Not tested: a save changed by really playing, a save held by a running game (both only against the stand-in console in `backup_tests.rs`), a backup folder on a drive without hard links, Windows and macOS.

To repeat the check of the saves: `make send-probe PROBE=ns2saves CONSOLE=...`, then `tools/check_saves.py <address> <backup folder>`.

## Putting a version back — 2026-12-23

Same console. Files: a test folder made for this and the real setup around it. Saves: one that was empty, and is again.

| Test | Result |
| --- | --- |
| Test folder of 43 files; one file replaced by a smaller one, two changed, one added; put back | 3 written, 1 deleted, as the console had asked; read back identical to the original |
| B on the console | Nothing changed, and the computer says so |
| The whole setup from before the test folder existed | The test folder's 43 files deleted, nothing else touched |
| A save: 8 files (2 MB, journal 1.5 MB, so several commits) into an empty one | Read back identical to the save they came from |
| The same save back to empty | Empty |
| 100 connections, then close | None failed; hbmenu runs normally |

Found on the way, all fixed: the helper used up its threads after about 70 connections, which crashed hbmenu after it was closed (twice here; before backups nobody had made that many); empty folders were not removed, outermost first; kaiHEN's log would have been rolled back.

On the PC, `helper/tests/test_swap.c` cuts the power before every change of a restore (39 for files, 84 for a save), and again while that is undone: always all old files or all new ones.

Not tested: a real power cut, a full card, the console going to sleep in between, `/kaihen` itself.

## The engine and its page — 2026-12-23

| Test | Result |
| --- | --- |
| NS2Upload opened on the console with the engine running | Seen within seconds, backed up by itself in 16 s, once for that visit |
| A file sent from the page, read back with `ns2` while the engine runs | Identical; the two take turns on the console |
| The whole setup put back from the page, X on the console | That file deleted, nothing else changed |
| A 4.6 GB file with `ns2`, there and back | Identical; 9.1 MiB/s there, 11.0 back |
| `--lan` | Page and calls refused without the key (401), the link sets a cookie |
| Pairing from the page: Y on the console, a wrong code, then the right one | The page asks by itself; the wrong one is refused and a new code comes; paired |
| Phone size, dark and light | Nothing cut off, no sideways scrolling (in a browser of that size; not on a real phone) |
| Docker | Image builds in 23 s, answers, runs as an ordinary user; not used with the console yet |
| Client cut off 14 times in the middle of a backup, then close | Helper goes on, closes normally |

Found on the way: the helper crashed or hung after connections were cut, because the clean-up of finished threads (added the same day) joined ordinary threads twice: the Switch's C library calls a fresh thread attribute "detached". Also fixed: a save could be unmounted while it was being read, and the engine's own two connections kept ending each other.

`cargo test` runs the engine's calls and MCP against a stand-in console (`ns2-core/src/stand_in.rs`).

Not tested: a real phone, Windows and macOS.

AVA1 1.0.24, the same evening: the helper and the engine moved to it together. 14 cut-offs, a backup and a clean close pass without the workaround for its lost wake-up (`pthread_cond_wait` had been limited to a second). The stuck folder update it also fixes was not provoked on the console.

## Pieces of an upload in the wrong place — 2026-12-23

Found by Console-TestBed's pretend Switch, never seen on the console. AVA1 writes each piece of a file through a copy (`dup`) of its descriptor. On the Switch the copies share one position, but `nx_posix.c` picked its lock by descriptor number, so two pieces could be written at each other's place and the upload still said "done". It needs a thread to be put aside between its seek and its write: the pretend Switch does that on purpose, and then 12 of 12 uploads of 100 MB were wrong. Backups were not affected: they read each file through one descriptor. A restore compares everything afterwards.

The lock is now picked by the handle that the copies share.

| Test | Result |
| --- | --- |
| `helper/tests/test_nx_posix.c`: four threads, a copy of the descriptor for each piece, a pause after every seek | Failed 3 of 3 before, passes 10 of 10 now |
| On the console: two 300 MB files there and back | Identical; 9.7 MiB/s there, 11.1 back, as before |
| `tools/cut_off.py`, 14 rounds, then close with + | Pass |
| The pretend Switch's 12 disturbed uploads of 100 MB (run by its own session) | 12 wrong before, 12 right now |
| All 15 of its NS2Upload tests | 14 pass. The changed-folder one can fail by the test's own mistake (it takes `case64` for a leftover of `case6`); its seeds 0 to 5, which cut before every change, all pass |

## A backup started again right after one was stopped — 2026-12-23

Found by Emutron's pretend Switch: `ns2 backup` killed and started again within milliseconds sometimes left out its first item and gave no reason.

- Cause: a download of the same place has the same job id. While the console still walks that folder for the killed run, it cannot start a second job of that id, and AVA1 answers BUSY without a message. The client took that for a final no. Now it asks again for up to 60 s (5 s in the runs below; a big folder can take the console longer), and a refusal always has a reason.
- The helper closed all saves when it saw nobody connected, also one that a device had opened since it looked. Now it closes only those opened before it looked.
- Pretend Switch, 1200 files in the first folder: 9 of 150 restarts went wrong with the old version, 0 of 150 with the new one. Saves, with a pause added at the critical place in the helper: 7 of 370 backups missed the save with the old helper, 0 of 370 with the new one. All 16 NS2Upload tests pass.
- PC: a new test gave the same empty reason with the old client and passes with the new one.
- Switch 2, helper with the fix: `tools/cut_off.py` 14 rounds, 8 backups killed and started again (4 with the old client, 4 with the new), a full backup and closing with + all went well. The failure itself was not seen on the console, not even with the old client.
- Emutron's own loop, which first showed it (35 of 560), gave 0 of 475 with the fix.
- The page, on the pretend Switch: Stop followed at once by Backup, one to three times in a row. 360 stops hit a running backup; all 187 backups at the end were complete and the same as the console's files and save.

## The plugin — 2026-12-24

Switch 2, system 23.0.1, kaiHEN 20261219.1 on the card (protocol 14), AVA1 1.0.25.

| What | Result |
|---|---|
| What a plugin gets (`ns2plug`) | started in 0.2 s; all saves open, network, users, games, clock, random numbers; heap of 32 MiB. It may not ask for resource limits: the kernel ends it for that |
| Switched on, program closed | the plugin answers a moment later; program opened: it stops in under a second and starts again afterwards |
| Whole card (about 2.7 GiB) | every folder complete, at up to 12 MiB/s as with the program; unchanged card: 18 s |
| 57 MiB there and back, 6 times | identical |
| `tools/cut_off.py`, 20 rounds, then a backup | went well, at most 44 of 64 MiB |
| Engine running, game closed | backup began 2 s and 19 s later and took about 20 s, both times; the second with the save that the game had just changed |
| Whole card while a game was open | complete but for that game's save: "in use: close the game first" |
| That game's title screen and film meanwhile | 56.5 pictures a second over 40 s, one stutter; no difference seen to without. **Not measured while playing** |
| A plugin made to crash after 15 s | only the plugin was gone; hbmenu went on. Next start: it switched itself off, and the program said so |
| Restore while only the plugin answers | refused before anything happens; after opening the program: put back and checked |
| Emutron | 16 of 16 (the program's code, not the plugin) |

Mistakes found on the way: libnx starts threads on a set of cores that a plugin may not choose; AVA1 kept finished transfers for 10 s and cut-off ones for 10 minutes, with all their memory; a short time for the latter ended transfers of big folders before they began.

Not tried on the console: starting together with it, sleep (both only on the pretend Switch, see below), a game being played, days of running.

### Cut off again and again — 2026-12-24

Emutron now runs the plugin as well, and cut off 18 transfers of up to 150 MiB after 0.1 to 0.6 s each. That filled the plugin's memory (63 of 64 MiB), and it could stay full for two minutes.

- A transfer whose connection is gone is now released after a second. Pretend Switch: at most 45 MiB, nothing refused, everything works again after 1 to 3 s (3 runs); all 20 tests pass.
- `ns2 get` from a console that was busy or out of memory asked for the file a second time as a folder: "File exists", or a folder of that name with the file in it. Now it waits for a busy console, and asks for a folder only when the console says that it is one. A PC test had the wrong result before.
- Switch 2, 36 backups and downloads cut off like that: 4 were refused meanwhile ("Not enough space": 60 of 64 MiB), a download of 207 MiB right afterwards was complete, and so was a backup. Saves that a cut-off backup had left open were closed.

### A folder with one file, fetched — 2026-12-24

Found by Emutron: `ns2 get` of a folder that holds exactly one file made a file with the folder's name. The helper sends whatever is there, however it was asked for, and one file looks the same either way. Now `ns2` also asks for that file *inside* the path, which only a folder has. Backups and sending were never affected.

- The PC's stand-in console was stricter than the real helper and hid it; it behaves like the helper now. The new test has the reported result with the old code.
- Pretend Switch: 21 of 21. Not repeated on the real Switch 2; only the computer's side changed.

### AVA1 1.0.26 — 2026-12-24

It has settings for programs with little memory, so the plugin no longer changes AVA1's source while building, and nothing opens some 600 files at the start any more to count them.

- Pretend Switch: 21 of 21 (its builder adapted to the script that is gone); many transfers cut off: 43 to 50 of 64 MiB, nothing refused, all well after 2 s.
- Switch 2, program: `tools/cut_off.py` 14 rounds and a backup. Plugin: 16 rounds, 207 MiB at 11 MiB/s, and the whole card anew in 4 min 42 s with at most 30 of 64 MiB; all complete but `/config`, in which hbmenu had a file open. Folders that take long to read open well although a transfer that was cut off is now released after one second.

### Start and sleep, on the pretend Switch — 2026-12-24

Emutron's Switch now starts the plugin with the console, can bring its network up late, and puts the plugin to sleep. How a real Switch 2 behaves there is a guess until it has been tried.

- **Found and fixed:** a console restarted within the plugin's first minute looked like a crash, and Background was off from then on. Now that takes two bad starts in a row.
- **Found and fixed:** when the network was not ready at its start, the plugin waited forever without trying again. Now it tries every 5 seconds.
- Both tests fail with the version before and pass now.
- Sleep with nothing to do, and in the middle of an upload, a download and a backup, with a clock that goes on and one that stands still: it answers after every wake, the same command works, and no save stays open. No change was needed.
- 24 of 24 tests pass, the five about start and sleep three more times.
- Switch 2: switched on, program closed, the plugin answered; after a minute it had taken away kaiHEN's mark, so it would start with the console. `tools/cut_off.py` 14 rounds went well, the program took over, and Background was switched off again. **The console was not restarted and not put to sleep.**

### AVA1 1.0.27, and a save that stayed locked — 2026-12-24

AVA1 now names files that were written to while they were being copied. NS2Upload shows them after a copy in either direction, and the next backup copies such a file again. Two new PC tests write to a file all the time while it is copied.

- On the card this should hardly happen: a file that a program writes to cannot be opened by another one, and the console's library asks for an open file's date only once, when it opens it (seen in its code). It helps with files sent from the computer.
- **Found on the Switch 2 and fixed:** a backup cut off in the middle of a big save left that save "in use" for ten minutes, and the next backups went without it. The program (not the plugin) kept what was left of the transfer that long, with the file open, and the console opens no save twice. Now it lets go after a second, and opening the save waits for that. Older than this AVA1 version.
- The pretend Switch opened a save twice and hid it; now it refuses, and dates open files as the console's library does. Its new test fails with the version before. 28 of 28 pass.
- Switch 2, program: 9 backups cut off inside a save of 66 MB, each followed at once by another one: all complete. `tools/cut_off.py` 14 rounds, the whole card anew in 4 min 43 s, complete. A file sent and fetched is the same.
- Switch 2, plugin: 6 of the same cuts and 14 rounds, then all saves, complete. Background was switched off again.

### AVA1 1.0.29 — 2026-12-26

Not in 0.0.1. Its main fix (a file missing from a copy that said it was done) was never possible here: every attempt makes its own receiver. Two others do concern us: what a stopped copy still writes can no longer land in the next one, and the console notices when a big file disappears while it is being received.

**Found by GitHub's Linux test and fixed, also in 0.0.1:** a backup that was stopped inside a save and started again at once could end with "Directory not empty". We deleted what the stopped one had left while it was still writing its last file. Now a backup first waits until the stopped one is done. The new test for it fails with the same message without the fix. The console's program is not concerned.

- PC tests and pretend Switch: all pass, 31 of 31 there.
- Switch 2, program: a new folder with big files, cut off in the middle and sent on, nothing twice, comes back the same; `tools/cut_off.py` 14 rounds; the whole card, and at once again: nothing changed.
- Switch 2, plugin: the same folder test and 14 rounds, then a backup of everything but `/config`, in which hbmenu had a file open. Background was switched off again.
- Not tried on a console: deleting a big file while it arrives, and Stop with an immediate new start. The first rests on AVA1's own tests, the second on ours for the PC.

### 0.0.5, with AVA1 1.0.32 — 2026-12-29

Emutron found this in 0.0.4 on a very busy computer: an upload is stopped, its empty folder deleted, and at once another folder of the same name is sent. The console was still closing the first upload, took that for "nobody has files there", and threw it away or ended with "clearing the unfinished copy failed". The fix is AVA1's; no code of ours changed.

- PC tests: all pass. Pretend Switch: 36 of 36. Emutron's own runs under load: 18 of 24 failed with 0.0.4, none of 24 with the fix.
- Switch 2, plugin: that case four times, the folder deleted over FTP about 10 ms after the upload was cut off. The other folder is refused every time within 3 s, with what to do; the first upload then goes on where it was and comes back the same. The fault itself was never seen on a console, so this shows that the new build is right there, not that the old one was wrong.
- Switch 2, the program and the plugin, each: a new folder with big files, cut off in the middle and sent on, nothing twice, comes back the same; `tools/cut_off.py` 14 rounds. The program: a full backup, and at once again: nothing changed. Console program `c6b9dd6d…`; Background was switched off again.

### 0.0.6, a connection that keeps breaking, with AVA1 1.0.35 — 2026-12-30

Emutron found it: with a break every 4 s, a backup in 0.0.5 stayed at 36 MB of a file of 240 MB, and a download ended at the first break. Fixed in AVA1: it no longer reads everything again after each break (1.0.34); a folder's list and its small files get through too (1.0.35). Ours: a download has a fixed id and goes on, by itself or when it is started again; and a save goes on when its commit number, asked for again after opening it, is still the same. Before, each save began anew after a break, so one that takes longer than the connection lasts never ended.

Two faults that never got into a release:

- An early 1.0.35 kept a folder's list for a minute, and a file added right after a download was missing from the next one. Found on the Switch 2.
- When the connection broke just as everything had arrived, the finished copy was thrown away, and every later break began it from zero. Found by Emutron. Such a copy is kept now. A test loses the last word on purpose, for a save, a file and a folder. The same goes for a break between copying a save and closing it, which only cost time.

Results:

- PC tests: all pass, with new ones for a network that breaks all its connections every 16 MB, for a download that is started again, and for a save that stayed the same. The one for a save that changed in between is as before. Emutron: 46 of 46.
- Switch 2, through a relay that ends every connection every 4 s, the whole card: complete after 137 breaks in 9 minutes; at once again without breaks, nothing had changed.
- Switch 2, program and plugin, each: 3000 tiny files with a break every 4 s (about 10 s) and every 2 s (about 15 s); a file added, and one changed, right after a backup are in the next one; `tools/cut_off.py` 14 rounds.
- Switch 2, with 1.0.34 or a 1.0.35 before the last: files of 114 and 229 MiB with a break every 4 s, the same each time; a download closed in the middle and started again, only the rest came; closing the program while it lists a big folder.
- Console program `bfe44f7b…`; Background was switched off again.

### 0.0.8, a screen on the TV, with AVA1 1.0.37 — 2027-01-01

Results on the Switch 2, in this order, each with the build of that moment; the console program only got words and two small fixes after the first lines:

- AVA1 1.0.36 (1.0.37 came after it): 3000 tiny files sent; a file added right after a download is in the next one; the same for a backup; the 3000 files through 6 breaks; 150 of 300 files put back and read again, the same.
- The screen: every page but "first time", "no network" and "cannot start" was seen there: home with the covers, scrolling, sending with its bar, downloading, pairing and its code, Back from it, the question before putting something back, Thank you. About 28 pictures a second while the whole screen moves. Upload 10 MiB/s and download 11 MiB/s with the screen moving, as before.
- After a backup the console said that the saves of all games are in it. That a game which saves again gets its dot was tried only with made-up data on the PC.
- `tools/cut_off.py` 10 rounds against the program and the plugin; closing it; a backup through the plugin, with the covers.
- Once more with the final program and AVA1 1.0.37 (`bf9e643a…`; 0.0.8 differs from it only in its number): a download of 3308 files killed and started again has the files that came in between; the same through 64 breaks, one every 2 s, is equal; a backup, also through the plugin; `tools/cut_off.py` 10 rounds each. A backup with the HOME menu open was tried with the build before.
- All pages with made-up data on the PC (`helper/tests/test_view.c`), with the address sanitizer, in light and dark.

Found on the way, also in 0.0.6: `ns2 get` or a backup killed in the middle and started again within about 10 s got the console's list of the folder from before, and missed what had changed since. To the console it looked like a broken connection. Emutron showed it once in some 50 runs, then always with a slow card (`ns2 get` 14 of 14). Now a new run calls the old download off first: 14 of 14 right, and right on the Switch 2. The first version of that fix started the list anew after each break; Emutron caught it. AVA1 1.0.37 then fixed it on its side too, and was right in 24 of 24 without ours; ours stays for consoles with an older NS2Upload.

A restore moves files that have just arrived. AVA1 1.0.36 says that it may still make some of them again from its log for some seconds, so they are settled first. We never saw it go wrong: neither Emutron's power cuts at every step nor a test for it did, with or without that.

### The page of thanks — 2026-12-31

In Chromium, 1200 and 390 px wide, in the program and as on the website: all names are there as text, the one under the pointer lights up its star, "Pause" stops the names in the middle, nothing moves for those who asked their system for less motion, and the way back works in both places.

### Updates — 2026-12-29

- PC tests: the order of the places, a silent and a refused connection, lists with a wrong or no signature, files that are too short, too long or another one, a new program that does not start here, a second click, an update while a job runs.
- `tools/try_update.sh` with the real programs: 0.0.1 becomes 99.0.0 with the same settings and options, once with GitHub, once only with its other address, once only with SourceForge; a list that was changed is not believed. It runs on GitHub for every system.
- The real places, each asked for the file of 0.0.4: all three give the right one (GitHub 0.4 s, its other address 0.6 s, SourceForge 6 s).
- The page in Chromium, also 400 px wide: "Look now", the notice, "Update", and the page comes back with the new version.
- Switch 2, from the page: 0.0.4 over 0.0.5 while the program was open there, then 0.0.5 over 0.0.4 through the plugin. Each time the other version ran after opening it again, and it brought its plugin up to date. hbmenu may show the old number until it is opened again. Background was switched off again.
- After the release: a program that says it is 0.0.4 became the published 0.0.5 in 3 to 6 s: normally, without github.com, without GitHub at all (from SourceForge), and with SourceForge chosen. The published 0.0.5 became 0.0.6 in all the same ways.

### 0.0.3, with AVA1 1.0.31 — 2026-12-27

Not in 0.0.2, which has this fault: an upload of a folder is stopped, somebody deletes its empty folder on the SD card, and another folder of the same name is sent there. The new folder then also held the first one's unfinished files, and was reported as done. Now the console refuses it, and `ns2` says at once that the first upload can be started again or `<name>.ava-part` deleted. Without our change it would have asked again for two minutes and then said that the console did not come back.

- PC tests: all pass, with a new one for the message.
- Pretend Switch: 36 of 36. The new test `ns2_another_unfinished_upload` finds a half-finished file in the folder with 0.0.2, and tries both ways out with the new build.
- Putting back is not concerned: the console deletes what an earlier attempt left first.
- Switch 2, the program and the plugin, each: a new folder with big files, cut off in the middle and sent on, comes back the same; `tools/cut_off.py` 14 rounds. The program: a full backup, and at once again: nothing changed. The plugin: a backup with hbmenu open; only the file hbmenu has open is the copy from before, and is named.
- Switch 2, plugin: the case above, with the empty folder deleted over FTP. The other folder is refused in about a second. Starting the first upload again finishes it, and after deleting `data.ava-part` the other folder arrives, each with exactly its own files. Background was switched off again.
- The phone's QR code, now made by qrcode 0.15, was read back from the page's picture at three sizes: the same link.

### 0.0.2, with AVA1 1.0.30 — 2026-12-27

Two fixes that concern us. After enough broken connections a copy could stand still although the network was fine again; now it goes on. And before the console puts a received folder in its place, it looks whether every file is still there.

- PC tests: all pass. Pretend Switch, both ends built with it: 35 of 35, the lost network and the stopped backups among them.
- A file that another program has open still counts as there, so the new check and the one below go together (read in the source; the tests of both pass).
- Switch 2, program and plugin, each: a new folder with big files, cut off in the middle and sent on, comes back the same; `tools/cut_off.py` 14 rounds; the whole card, and at once again. In the program nothing had changed the second time. With the plugin and hbmenu open, only hbmenu's cache file is the copy from before, and it is named. Console program `22af4fb8…`; Background was switched off again.
- Not tried on a console: breaking single connections in the middle of a copy. That rests on AVA1's own tests and the pretend Switch.

### Only the file that is open — 2026-12-27

Until now one file that a program had open cost everything beside it: with hbmenu running, all of `/config` was missing from a backup or was the copy from before. Now only that file is, and it is named.

- One new PC test and one more part in the helper's own; both cover the way back too: a folder is not put back from a version that lacks one of its files, or over a file that cannot be backed up.
- Pretend Switch: 35 of 35, with a test of its own by Emutron that failed before. The computer's programs of 0.0.1 with the new console program behave as before.
- Switch 2, plugin, with hbmenu open: everything in `/config` but one file, a cache of hbmenu's, which is named. A download of the folder is refused and names it as well. With the program open instead: complete, and a download of `/config` is identical to the backup. With hbmenu open again: nothing changed, that file is the copy from before and named. Console program `e440ebfe…`; Background was switched off again.

Not tried on the console: putting something back while a file is open.

### AVA1 1.0.28 — 2026-12-24

A block of 1 MiB that arrives damaged (faulty memory, a network card) is now sent again alone, not the whole file. A file that never arrives right no longer goes round for ever: a copy ends and says why, and a backup keeps the copy from before and says so. Only the version changed, no code of ours.

- PC tests and pretend Switch: all pass, 28 of 28 there.
- Switch 2, program: the whole card twice, both complete and the same in every file; 9 backups cut off around the 66 MB save, each followed at once by a complete one; `tools/cut_off.py` 14 rounds; a file sent and fetched is the same.
- Switch 2, plugin: 6 of the same cuts, 14 rounds, a file, and the whole card with at most 37 of 64 MiB; the same files again, except `/config`, in which hbmenu had a file open. Background was switched off again.
- No block arrived damaged here, so sending one again was tried only by AVA1's own tests, not on a console.

### An audit of everything — 2026-12-24

Two reviewers who had not written the code read all of it, and the page was tried by hand. All of what they found is fixed. The worst:

- A backup that was stopped inside a save, and went on after the game had saved again, could mix old and new files in that save. (In the test 29 of 61 files were old.)
- A good save in an older version could not be put back after a backup had run while its game was open.
- "All of it" deleted folders that the chosen version had not been able to read. Now it says so and changes nothing.
- When a restore was cut off by a power loss and the game was played before NS2Upload was opened again, undoing it removed what was played. Now that save stays as it is.
- "Back up now" with nothing changed left the last version marked as automatic, so it could be removed later.
- A second computer could not pair while the first one was connected, and its backups were refused.
- A backup folder on a drive that is not connected looked like an empty one, and a new backup began there.
- Windows: `ns2` did not start without HOME; backups to FAT32 and exFAT drives would have got stuck (read in the code, not tried).

Checks:

- PC tests: 35, 12 of them new. Nine of the new ones fail with the code before, the others test new functions. The exchange of files on the console: 132 power cuts, 27 more with a change made after the cut, and saves with too little room for old and new files together.
- Pretend Switch: 30 of 30, two of them new (a second computer; a game played after a cut-off restore). Both fail with the code before.
- Switch 2: a whole backup; a folder put back; a save filled, changed (files replaced and one removed) and emptied again, each read back and compared; the code for a second computer while the first one is connected; `tools/cut_off.py` 14 rounds with the program and 14 with the plugin, which needed at most 27 of 64 MiB; Background switched off again.

Not tried on the Switch 2: a real power cut in the middle of a restore.

## The programs for other systems — 2026-12-24

`release.yml` runs the PC tests on Linux (x64 and arm64), Windows and macOS, builds each program, starts it and asks it for its page.

- **Found and fixed:** on Windows every backup ended with "Access is denied". The record of a version was flushed through a handle opened for reading, which only Windows refuses. Now the tests of backups, putting back and making room pass there as well.
- **Found and fixed:** starting `ns2upload` a second time removed the files the first one was just sending from the browser. Now it opens the page of the first one.
- The guide's steps on the pretend Switch, in a browser: address, code, first backup, a file sent, the version before it put back.
- The console's program built from public downloads, and from the source archive alone: identical to the last byte to the one tried on the Switch 2.

- **2026-12-25, the first build of 0.0.1 stopped on Windows**, before there was a draft; Linux, macOS and the console's program passed. The test `one_bad_name_costs_only_what_it_belongs_to` expected a name of 249 bytes to be too long, but Windows counts characters and can store it: the test was wrong, not the program. It had never run on Windows. `ci.yml` now runs the tests there for every pull request too.

Not tried: the Windows and macOS programs with a real console, or by a person.

## Finding the console — 2026-12-27

- PC tests: 54, 6 new: only neighbours are asked, a console is found among a silent and a talkative stranger while a computer stays connected to it, the engine follows its console to another address, and does not follow another one.
- Switch 2, with the released 0.0.3 on it: closed, nothing is found; open, it is found. That takes 3 s for each network the computer is in, 9 s here.
- An engine with a wrong old address had its console back after 19 s.
- A new engine's page offered the console; searching did not disturb the computer that was connected.
- With 0.0.4 on it: two searches while the TV waits for a new device show no code there, and Background alone is found too.
- The page in Chromium, on a narrow screen: "Use the one at …", "Type its address" and "Look for it".
- Pretend Switch: 36 of 36.
- **Found and fixed:** the console's program told the system that it is for one player, so a second controller was sent away and could not even close it. With 0.0.4 (`25549954…`) a second one opens pairing, switches Background on and off, goes to HOME and closes it.

Not tried: a router really giving another address, several consoles, Windows and macOS.

## The SD card on the page, folders, updates, starting with the computer — 2026-12-26

The console's program got an icon and is otherwise the same to the byte: `46cf533c…`, before `43343f57…`. The tests on the Switch 2 up to the last one below ran with an earlier drawing (`1c6e0ae4…`).

- PC tests: 45, 10 of them new: names that must not leave the folder they arrive in, a lot that is given up, a download that is fetched once, what is left out over three backups, an update without a changed file, the last backup before an update staying.
- The .zip read back with Python's `zipfile` and `unzip`; once by hand with a file over 4 GiB and 70,000 small ones (`NS2_ZIP_BIG=1`).
- Pretend Switch: 30 of 30. In a browser there (Chromium): a folder of 62 files sent, downloaded and compared: identical. A folder and a file dropped on the page together. A narrow screen, light and dark.
- Switch 2: the top of the card and every folder in it looked at; a folder of 122 files (20 MB) sent in 3.1 s and downloaded again in 2.4 s: identical; the program with its icon installed over the old one, and the icon in the homebrew menu.
- **Found and fixed:** a folder with 6000 files takes 7 s on the Switch 2, because the console lists all of it, and each folder inside took as long again. Now what is inside one that was just read opens at once (1 ms).
- `tools/try_autostart.sh` on Linux: switched on, quit, started by the desktop's own launcher from a folder with a space in its name, switched off.
- The same on Windows, on GitHub's machine. **Found and fixed:** without its window the program ended at its first message, so nothing ran after a login. The entry itself was right: only starting it showed this.
- The same on macOS, on GitHub's machine: the system takes the launch agent, it starts the program, and switched off it no longer does.
- **2026-12-26, found by the Mac on GitHub, fixed:** a file put back within the second in which the one before it was written, with the same size, was taken for that one. The file on the card was right, but the check said "it is not as it was" and the backup made then held the wrong one. The stand-in console now always gives a file that is put back the date of the one before, and with that the test fails everywhere without the fix. On a console a backup, an upload and a button lie between the two, so nobody is likely to have met it. With the fix: all systems on GitHub, and all of the pretend Switch's tests.
- Switch 2, with the console's program of the release (`46cf533c…`): a folder with two files of the same size as before but other contents, backed up twice, and the first version put back. All three files on the card, and those in the backup made right after, are identical to the first version. Everything else on the card was left out of these backups.

Not tried: the update mark with the Switch 2 (it does not concern the console), Safari and Firefox, a folder chosen on a phone, a real login on any system.
