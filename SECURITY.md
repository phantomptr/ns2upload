# Security

Only the latest [release](https://github.com/phantomptr/ns2upload/releases) gets fixes.

## Report a security problem

**Please do not open a public issue.** Until it is fixed, others could use what you found.

1. Open the [private report form](https://github.com/phantomptr/ns2upload/security/advisories/new). You need to be signed in to GitHub. Only you and the maintainer can read it.
2. Say what the problem is and what somebody could do with it.
3. Say how to repeat it, and which version of NS2Upload and which system you use.
4. Send it. **Never add a backup, a key or a code from the TV.**

**No GitHub account?** Say on the [UndefinedLab Discord](https://discord.gg/fzK3xddtrM) that you found a security problem in NS2Upload, and nothing else about it. You will be asked for the rest in private.

**What happens next:** you get an answer in the report. When the problem is confirmed, it is fixed in a new release, and then the report is made public, with your name if you like. This is a free project in spare time, so there is no fixed time for it, but these reports come first.

| Private report | Normal [issue](https://github.com/phantomptr/ns2upload/issues/new/choose) |
|---|---|
| Somebody gets at a console, a computer or a backup without being allowed to | Something does not work, or stops with an error |
| Something is changed on the console without the button there | A backup or a restore fails |
| A file or a message makes NS2Upload run or overwrite something it should not | An idea or a question |

Not sure? Take the private one.

## What should hold

- **The console** (TCP 9140) serves only devices that were paired with the code on the TV. Everything after that is encrypted and authenticated by AVA1.
- **Putting something back** needs a button pressed on the console.
- **`ns2upload`** answers only the computer it runs on, and only its own page. With `--lan`, everybody needs the key from its link.
- **Nothing about you** is sent to the internet. NS2Upload asks GitHub, or SourceForge when GitHub does not answer, for its own newest version, and downloads it when you say so. That can be switched off.
- **An update** is installed only with our signature on its list of files and the right SHA-256 for each file, wherever it comes from.

A way around any of these is in scope, and so are the parsers for what comes over the network, and how releases are built.

Not in scope: backups are not encrypted, so whoever can read the folder can read them; somebody with the link from `--lan`; somebody at your unlocked computer or console; kaiHEN itself.
