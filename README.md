# ns2upload

A time machine for a Switch 2: versions of your saves and homebrew setup, kept on your computer to put back when an update or a mod breaks something, and verified file transfers. The sibling of [PS5Upload](https://github.com/phantomptr/ps5upload) and [PS4Upload](https://github.com/phantomptr/ps4upload), for consoles running [kaiHEN](https://github.com/ouncebrew/kaihen).

> Early development, tested on one Switch 2 (system 23.0.1).

- **helper/**: a homebrew program (`.nro`) that serves the [AVA1](https://github.com/phantomptr/ava1) protocol on port 9140. Press − in it to switch on "Background": then the same runs behind everything as a kaiHEN plugin, and backups need nothing opened.
- **engine/**: `ns2upload`, a page in your browser that backs up the console by itself (each time you open NS2Upload on it; with "Background", after each game), also for a phone and in Docker; and `ns2`, the same from the command line. Both send files and folders, encrypted and verified; an interrupted copy goes on where it stopped, and sending a folder again sends only what changed. `ns2 <address> backup <folder>` makes a version of everything, `ns2 history <folder>` lists them, `ns2 <address> restore <folder>/<version>/<what>` puts a part back after a button on the console.

Read the [design](docs/DESIGN.md), how to [build and use it](docs/DEVELOPMENT.md), the [test results](docs/TESTING.md) and the [status](docs/STATUS.md).

## Repository conventions

Keep source, reusable setup scripts, documentation, and meaningful tests in Git. Keep machine-specific configuration, backups, packet captures, diagnostics, credentials, console keys, and downloaded binaries outside Git; `.local/` is reserved for private local state.

Before importing code from another project, review its license and preserve required attribution.

## License

GPL-3.0-or-later, see [LICENSE](LICENSE). The programs are built with code under other licenses: AVA1 (MIT or Apache-2.0), BLAKE3 (CC0 or Apache-2.0), Monocypher (BSD-2-Clause or CC0) and libounce/libnx (ISC). kaiHEN's own code is GPL-2.0-only and must not be copied in; its `libkaihen` is ISC and can be used.

## References

- [kaiHEN](https://github.com/ouncebrew/kaihen) and [ounce-devkit](https://github.com/ouncebrew/ounce-devkit): the homebrew environment the helper runs in, and the toolchain it is built with.
