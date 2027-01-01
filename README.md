<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="branding/icon.svg" />
    <img src="branding/icon-dark.svg" alt="" width="128" />
  </picture>
</p>

<h1 align="center">NS2Upload</h1>

<p align="center"><b>A time machine for your Switch 2.</b><br />
It copies your saves and your whole homebrew setup to your computer and keeps older versions.<br />
When an update or a mod breaks something, you put back the version that worked.</p>

<p align="center">
  <a href="https://github.com/phantomptr/ns2upload/releases"><img alt="Download" src="https://img.shields.io/badge/Download-0873AD?style=for-the-badge" height="36" /></a>
  <a href="https://ns2upload.phantomptr.com/"><img alt="Website" src="https://img.shields.io/badge/Website-364152?style=for-the-badge" height="36" /></a>
  <a href="docs/GUIDE.md"><img alt="Read the guide" src="https://img.shields.io/badge/Read_the_guide-364152?style=for-the-badge" height="36" /></a>
  <a href="https://discord.gg/fzK3xddtrM"><img alt="Discord" src="https://img.shields.io/badge/Discord-5865F2?style=for-the-badge&logo=discord&logoColor=white" height="36" /></a>
  <a href="docs/TESTING.md"><img alt="What was tested" src="https://img.shields.io/badge/What_was_tested-364152?style=for-the-badge" height="36" /></a>
</p>

<p align="center">For Windows, macOS and Linux. Needs a Switch 2 with <a href="https://github.com/ouncebrew/kaihen">kaiHEN</a>.</p>

> **Young, and tested on one Switch 2** (system 23.0.1). [What was tried, and what not yet](docs/STATUS.md#not-tried).

![The page: moments on the left, what was on the console then on the right, each with a button to put it back](docs/page.png)

![On the TV: the games with saves on the console, and which of them saved something since the last backup](docs/tv.png)

- **Shows what is not backed up yet:** the TV has the covers of your games, with a dot on each that saved since the last backup.
- **Everything but your games:** all saves of all users, homebrew, settings, mods and kaiHEN itself.
- **By itself:** after you close a game, without opening anything on the console ("Background"), or each time you open NS2Upload there.
- **Finds the good one:** updates of the system and kaiHEN stand between the backups, so you see which one is from before.
- **The SD card on the page:** look at it, download from it, and send files and whole folders to it.
- **Nothing is lost by putting something back:** what is there now is backed up first, the TV asks before anything changes, and it is all or nothing.
- **Ordinary files:** a backup is a folder you can open with anything. Files that did not change take no extra room.
- **Private:** your saves stay between your computer and your console. NS2Upload only looks for its own new versions on the internet, and you can switch that off. Backups are not encrypted, so keep the folder to yourself.

![The SD card: every folder with a download button, and a tick for what is backed up](docs/card.png)

The games, names and files in the pictures are made up.

Found a security problem? [Report it privately](SECURITY.md).

## For developers

- `helper/`: the program for the console (C), with the kaiHEN plugin inside.
- `engine/`: `ns2upload`, the page with automatic backups and an MCP server for AI agents, and `ns2`, the command line (Rust).
- Both talk [AVA1](https://github.com/phantomptr/ava1).

[Design](docs/DESIGN.md), [building and releasing](docs/DEVELOPMENT.md), [status](docs/STATUS.md).

NS2Upload is the sibling of [PS5Upload](https://github.com/phantomptr/ps5upload) and [PS4Upload](https://github.com/phantomptr/ps4upload), an UndefinedLab project like them.

## Thank you

A gift supports every PhantomPtr project, not just one app. That's why each of them thanks the same people.

<!-- supporters: tools/supporters.py -->
aazzawe · AciDFliX · ALi · Andre · Angry&nbsp;Cj · Ayan&nbsp;Bhattacharya · b1ackcoffee · B3aver08 · Bakasur · Beetle · BigPapii420 · broski · Bud · Christian · clincher · cybercho · Dan · David&nbsp;Rabilero · Dennis · DM · Doobey · drsam · f0d · Ferko · Florian · gabuscus · GerardoPTC · giorgen71 · GorFMan · Gr33k420 · Griffdaddy · Heng · here · hernanr1993 · Ice · J.&nbsp;R.&nbsp;Acosta · Jakob&nbsp;Trammell · Jasx316 · JB · Joe&nbsp;Szymkowicz · Joey&nbsp;Lam · John&nbsp;Malpas · Jojo007 · K3n1ch1V · Khairul&nbsp;Hazziq&nbsp;Zufar&nbsp;Che&nbsp;Zulkifly · kheops · Kojo220 · Kornakkel · KreeD · LEO · LSSwart · Luc56 · Lucky · maephisto · MagneTo · mais · Man&nbsp;Nguyen · Marc · Marv530e · Matt · Mayankk! · Mehmet · Meylan · mikekay1 · Milan&nbsp;Jana · Moes · Mohd&nbsp;Rahimi&nbsp;Samsuddin · Moleculdoooo · Muucuusss · nebula · Niftyas · Niko · OLEKSII&nbsp;MARTYNOV · Pablo · Pedro&nbsp;Madureira · Peejay571 · peter · PS5FOREVA · Reinyaa · reo · Ronnie&nbsp;K. · Rubén · RunWhiteboyRun · Ry · SailorJill · Saketh · San · Slappula · Snowcone&nbsp;Wizard · Sponge&nbsp;Bob · StrijderNL · thanks · Thanks&nbsp;man · thdork · The&nbsp;One&nbsp;Piece&nbsp;Is&nbsp;Real · TheOnlyDRAGooN&nbsp;(z3rounit) · TheSpielor · Tom · TOPMUSICMAN8 · Turcan&nbsp;Vadim · USER · Waleed · washbear · WordsWorthLess · YouTube:&nbsp;Clawh · Zeiko · and 14 who gave without a name
<!-- /supporters -->

[PhantomPtr on Ko-fi](https://ko-fi.com/B0B81S0WUA). A gift is a gift: NS2Upload is free and stays the same for everybody.

## License

GPL-3.0-or-later, see [LICENSE](LICENSE). The downloads contain code under other licenses, listed in the `THIRD-PARTY-NOTICES.txt` that comes with them. Before importing code from another project, check its license: kaiHEN itself is GPL-2.0-only and must not be copied in; its `libkaihen` is ISC and is used.
