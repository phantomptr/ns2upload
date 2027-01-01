# Changes

## 0.0.8

(There is no 0.0.7: its build failed on one of our own tests.)

A new screen on your TV.

- NS2Upload on the console now has a real screen instead of plain text. It shows the covers of your games, and a blue dot on each game that saved something since your last backup.
- While something is copied you see what it is and how fast it goes. Pairing shows a large code, and the question before something is put back is easy to read from the couch. It follows the console's light or dark theme.
- The first time, it shows what to do in three steps, with a code for your phone that leads to the download for your computer.
- The page on your computer shows the covers next to your saves.

Safer copies.

- Many rare faults are fixed that could happen when the connection broke, the SD card was full or the power went at a bad moment. Some of them could leave an old or wrong file and call it done.
- When NS2Upload was closed in the middle of a backup or download and started again within seconds, it could miss what had changed on the SD card in the meantime. The next backup had it.

And a page that thanks everyone who supports NS2Upload and its sister apps: on the TV with R, and at the bottom of the page on your computer.

The covers and blue dots come with the first backup after both the program on your computer and the one on the console are updated.

To update from 0.0.5 or 0.0.6, press **Update** on the page, then **Update it on the console**. From an older version, replace both: the program on your computer and `ns2upload.nro` on the SD card. Your backups and settings stay.

## 0.0.6

Backups and downloads get through a bad connection.

- When the connection to the console broke again and again, the backup of a large file or save could stand still for good. Now it gets further every time.
- A download from the SD card goes on by itself after the connection broke. Before, it stopped. `ns2 get` also goes on when you run it again.
- Downloads no longer leave small files behind in NS2Upload's own folder.

To update from 0.0.5, press **Update** on the page, then **Update it on the console**. From an older version, replace both: the program on your computer and `ns2upload.nro` on the SD card. Your backups and settings stay.

## 0.0.5

NS2Upload updates itself from now on.

- Once a day it looks for a new version. When there is one, the page says so, and one click installs it. Your backups and settings stay.
- The page also updates NS2Upload on your console: open it there and press "Update it on the console".
- When GitHub can't be reached, updates come from SourceForge. You can choose the place in the settings, or switch the looking off. It says nothing about you or your console.

An upload you stopped is safe when you send another folder of the same name right away.

- When you stopped an upload, deleted its empty folder on the SD card and at once sent another folder of the same name, the stopped upload could be thrown away without a word, or the new one ended with "clearing the unfinished copy failed". Now the first one always stays, and NS2Upload tells you what to do. This was rare, and we saw it only in our tests on a computer.

To get this version, replace both by hand one last time: the program on your computer and `ns2upload.nro` on the SD card. Your backups and settings stay.

## 0.0.4

NS2Upload finds your Switch 2 by itself.

- On the first start you no longer have to type the console's address. Open NS2Upload on the console, and the page offers it. Typing the address still works.
- When your router gives the console another address, NS2Upload finds it again. Before, automatic backups stopped until you corrected the address.
- On the console, every connected controller works now, not only the first one.

To update, replace both: the program on your computer and `ns2upload.nro` on the SD card. Your backups and settings stay.

## 0.0.3

A folder you send to the SD card no longer gets files from another upload.

- When an upload was stopped, its folder deleted on the SD card and another folder of the same name sent there, the new folder also got the first one's half-finished files. Now NS2Upload stops and tells you what to do: start the first upload again, or delete its unfinished files.

Backups and putting things back were not affected. To update, replace both: the program on your computer and `ns2upload.nro` on the SD card. Your backups and settings stay.

## 0.0.2

Backups are more complete, and a stopped one can be started again at once.

- When a program on the console has a file open, only that file is left out of the backup, and NS2Upload tells you which one. Before, its whole folder was missing or an older copy, with the homebrew menu open all of `config`.
- A backup started right after Stop no longer ends with "Directory not empty".
- A transfer goes on after the connection broke several times. It could stand still although the network was fine again.
- When a file disappears from the SD card while a folder is being sent there, you are told, and sending it again adds the missing file.

To update, replace both: the program on your computer and `ns2upload.nro` on the SD card. Your backups and settings stay.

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
