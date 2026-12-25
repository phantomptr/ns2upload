# Security

Only the latest [release](https://github.com/phantomptr/ns2upload/releases) gets fixes.

## Report a vulnerability

**Please do not open a public issue.** Use [Report a vulnerability](https://github.com/phantomptr/ns2upload/security/advisories/new) (Security tab): only you and the maintainer can see it. If you can't, ask for a private channel on the [UndefinedLab Discord](https://discord.gg/fzK3xddtrM), without details.

Say what the problem is and what it allows, how to repeat it, and which version and system you use. Never send a backup or a key. This is a free project in spare time: answers come as soon as practical.

## What should hold

- **The console** (TCP 9140) serves only devices that were paired with the code on the TV. Everything after that is encrypted and authenticated by AVA1.
- **Putting something back** needs a button pressed on the console.
- **`ns2upload`** answers only the computer it runs on, and only its own page. With `--lan`, everybody needs the key from its link.
- **Nothing** is sent to the internet.

A way around any of these is in scope, and so are the parsers for what comes over the network, and how releases are built.

Not in scope: backups are not encrypted, so whoever can read the folder can read them; somebody with the link from `--lan`; somebody at your unlocked computer or console; kaiHEN itself.
