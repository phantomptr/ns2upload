# Changes

## 0.0.1

The first version: a time machine for your Switch 2.

- Copies all saves and your whole homebrew setup to your computer and keeps older versions. After the first time it only copies what changed.
- Puts back a file, a folder, a save or everything. It backs up what is there now first, and asks on the TV before it changes anything.
- Backs up by itself: each time you open NS2Upload on the console or, with "Background" switched on, after you close a game.
- Shows when the system or kaiHEN was updated, so you find the last backup from before. That one is never removed by itself.
- Shows what is on the SD card. Download files and folders from there, or send some to it, also by dropping them on the page. Transfers are encrypted and checked, and go on where they stopped if the connection breaks.
- Leaves out of the backups what you don't want in them: untick it under "SD card".
- Starts with your computer, if you like, and then runs without a window.
- Works in your browser on Windows, macOS and Linux, also from your phone, from the command line, and with AI agents.

Good to know:

- Tested on one Switch 2 with system 23.0.1. You need kaiHEN.
- The Windows and macOS programs passed the automatic tests, but nobody has used them with a console yet.
- Background is not tried on a real console for two things: starting together with the console, and going on after sleep. If the console does not start properly with it, delete the folder `kaihen/plugins/ns2upload` from the SD card on a computer.
- Also not tried yet: playing during a backup, a power cut while something is put back, a full SD card, handheld mode, a wired connection, a real phone, and Background over many days.
- Backups are not encrypted. They can contain console keys and passwords, so keep the folder private.
