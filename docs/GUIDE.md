# NS2Upload: guide

NS2Upload keeps copies of your Switch 2's saves and homebrew setup on your computer, with older versions. When an update or a mod breaks something, you put back the version that worked.

## What you need

- A Switch 2 running [kaiHEN](https://github.com/ouncebrew/kaihen). Tested with system 23.0.1.
- A computer with Windows, macOS or Linux in the same network as the console.
- Room for the backups. Your homebrew counts, games do not.

## Install

**On the console:** copy `ns2upload.nro` into the folder `switch` on the SD card. Open it from the homebrew menu. It shows the console's address.

**On the computer:** unpack the download for your system and start `ns2upload`. The page opens in your browser. Leave the window that comes with it open: closing it ends NS2Upload.

The programs are not signed, so your system may warn you:

- **Windows:** "More info", then "Run anyway". If the firewall asks, allow private networks.
- **macOS:** try to open it once, then System Settings, Privacy & Security, "Open Anyway". If macOS asks, allow it to find devices in your local network.
- **Linux:** start it in a terminal: `./ns2upload`

You can check a download against `SHA256SUMS.txt` on the release page.

## The first backup

1. Open NS2Upload on the console. A few seconds later the page offers it: press **Use the one at …**, with the address the TV shows. If it does not come up, press **Type its address**.
2. A code comes up on the TV. Type it on the page. You do this once for each computer. For a second computer, press **Y, Pair a computer** on the console first.
3. The first backup starts by itself, or press **Back up now**. It copies everything and takes some minutes. Later ones take seconds.

The TV shows the covers of the games that have saves. A blue dot means: this game saved something that is not in a backup yet. Left and right show each game's name and when it last saved.

Backups go to the folder "NS2Upload backups" in your home folder; you can change that in the settings. They are ordinary files in ordinary folders.

## Back up without thinking about it

While `ns2upload` runs on your computer, it backs up each time you open NS2Upload on the console.

Tick **Start with this computer** in the settings, and it also runs after a restart, without a window. The page is still at `http://localhost:19410`. To end it, press **Quit NS2Upload** in the settings.

Press **−** on the console to switch on **Background**. Then you don't have to open anything there: a backup is made after you close a game, and at least once a day. It is a kaiHEN plugin and needs a kaiHEN from December 2026 or newer. Press − again to remove it.

Of the automatic backups, all are kept for a week, then one a day, and after two months one a month. Backups you start yourself are always kept, and so is the last one before each update of the system or kaiHEN. The page shows these updates between the backups.

## Put something back

1. Close the game and open NS2Upload on the console.
2. On the page, choose the moment, then **Put back** next to a save, a folder or everything.
3. What is on the console now is backed up first. Then the TV shows what will change. Press **X** to do it, or **B** to leave everything as it is.

Do not switch the console off while it puts files back. If it happens anyway, open NS2Upload again before you play: it undoes the half-finished part. If the game has saved in the meantime, that save stays as it is, and the one from before is in the backup.

A save can only go back to a console where that game has a save already. Start the game once if it has none.

## Send files, and get some back

Press **Send**, or drop files and folders on the page. Homebrew programs (`.nro`) belong in `/switch`. A file of the same name is replaced, everything else stays.

**SD card** shows what is on the card now. **Download** copies a file or folder to the device you are looking at the page on; a folder comes as one `.zip` file. Deleting and renaming is not possible from here.

The same works in a terminal: run `ns2` to see everything it can do.

## From your phone

Start `ns2upload --lan` on the computer. It prints a link, and the settings show it as a code to scan. Whoever has the link can use your NS2Upload, so don't share it.

## What is not in a backup

- What you left out: press **SD card** and untick it. Saves are always in.
- Games, updates and everything else in the `Nintendo` folder.
- Copies of games: installers and disc images over 16 MB, and any file over 256 MB. The page lists what was left out.
- A file that a homebrew program has open. It is named, its copy from before stays, and the next backup after you close the program has the new one.
- The save of a game that is open. The copy from before stays, and the next backup after you close the game has the new one.

## Keep it private

Backups are not encrypted. They hold your saves, and can hold your console's keys and passwords of other homebrew. Don't share the folder.

Nothing about you, your console or your saves goes to the internet. The only thing NS2Upload asks for there is its own newest version (see below), and like every website, the one it asks sees your internet address. You can switch that off.

## Update NS2Upload

Once a day NS2Upload looks for a new version. When there is one, the page says so: press **Update**. It downloads it, checks it, waits until nothing is being copied, and starts again. Your backups and settings stay.

Then the page offers to update the console too: open NS2Upload there and press **Update it on the console**. Afterwards close it there with **+** and open it again.

In the settings you can switch off **Look for new versions**, press **Look now**, and choose where updates come from. **Automatic** asks GitHub first, and SourceForge when GitHub does not answer. Every update is checked against our signature, wherever it comes from.

Versions before 0.0.5 cannot do this yet. Download the new one yourself once: from [GitHub](https://github.com/phantomptr/ns2upload/releases/latest) or [SourceForge](https://sourceforge.net/projects/phantomptr/files/NS2Upload/). In Docker, build the image again.

## If something is wrong

| | |
|---|---|
| "The console is not there" | Open NS2Upload on the console. If it stays away, press **Look for it** in the settings, or compare the address there with the one on the TV. Both must be in the same network. |
| "The folder with your backups is not there" | Connect the drive it is on, or choose another folder in the settings. |
| "NS2Upload cannot change its own folder" | It is in a folder you may not write to. Move it to one of your own, or download the new version yourself. |
| The code is refused | The TV shows a new one after each try. Type that one. |
| "in use: close the game first" | Close the game, not just HOME. |
| "Background" is off again | It ended badly twice in a row right after its start, so it switched itself off. Switch it on again; if that repeats, leave it off. |
| The console does not start properly with Background on | Take out the SD card and delete the folder `kaihen/plugins/ns2upload` on a computer. |

The console's log is `/config/ns2upload/log.txt` on the SD card.

## I found a security problem. Where do I report it?

Not in a public issue: use the [private report form](https://github.com/phantomptr/ns2upload/security/advisories/new). [How it works, and what to do without a GitHub account](https://github.com/phantomptr/ns2upload/blob/main/SECURITY.md).

## Remove it

Untick **Start with this computer** in the settings and press **Quit NS2Upload**. Switch Background off on the console, then delete `switch/ns2upload.nro` and `config/ns2upload` from the SD card. On the computer delete the programs and the folder `.ns2upload` in your home folder. Your backups stay until you delete them.
