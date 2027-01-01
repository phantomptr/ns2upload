# Development

You need Docker and Rust. Clone with `--recurse-submodules`.

```sh
make toolchain                       # once: the image for the console's program, from public downloads (3 GB)
make helper                          # helper/build/ns2upload.nro
make test                            # the parts that run on the PC
make send CONSOLE=<console address>  # hbmenu: press Y first, wait for "Waiting for nxlink to connect"
cargo build --release --manifest-path engine/Cargo.toml
engine/target/release/ns2 find       # consoles in the home network
engine/target/release/ns2 <console address> info
engine/target/release/ns2 <console address> send <file or folder> /switch
engine/target/release/ns2 <console address> get /config/ns2upload/log.txt .
engine/target/release/ns2 <console address> backup <folder>    # keep real ones out of Git: .local/backups
engine/target/release/ns2 history <folder>
engine/target/release/ns2 <console address> restore <folder>/<version>/setup/switch/<app>    # then X on the console
engine/target/release/ns2upload      # the page: http://localhost:19410, and MCP at /mcp
engine/target/release/ns2upload --lan    # also for a phone: prints a link with a key
make gen                             # after a change to schema/ns2.toml, the helper's own calls
```

- Take the `switch-2` agent lock before using the console, and look at the screen first. A dimmed screen swallows the first button press.
- Never test NetLoader's port with an empty connection.
- nxlink's progress stops at about 44%; the program arrives whole all the same.
- After a crash: hold R while starting a game and choose Start Software, never the update.
- After a crash of the helper: `/config/ns2upload/crash.txt` has addresses; take 0x8000000 off each and give them to `make where AT="0x1af00 ..."` with the same build. When closing is stuck for 20 s it logs where every thread stands, in the same form, and ends the program.
- `tools/cut_off.py` cuts the client off again and again; do it, then close with +, after every change to threads or saves.
- Emutron (a repository that is not public yet) runs the helper's source on a pretend Switch 2: power cuts before every change of the card, a full or missing card, sleep, a lost network, threads put aside at the wrong moment. Run it after every change to files, restoring or threads (needs `cargo build --release` in `engine/`; about 25 s; no console):
  `./emutron test --switch-card --ns2-source ../ns2upload --ns2 ../ns2upload/engine/target/release/ns2 --ns2upload ../ns2upload/engine/target/release/ns2upload`
  It tests the logic, not the console's own program, and says which of its rules are guesses.
- `tools/try_update.sh` builds the program with an old and a new number and lets it update itself, also with a silent GitHub. Run it after every change to `update.rs`, `main.rs` or the packaging. The real places: `cargo test -p ns2-engine -- --ignored real_places`.
- The TV: `make -C helper/tests` draws every page into `helper/tests/build/*.ppm` with made-up games. The pictures in `docs/` and on the website come from there, never from a real console: a real one shows its owner's games.
- Helper: TCP 9140. The probes answer on 9141.
- The plugin (`helper/plugin`) is built into the program. To try a change: `make send`, − until Background is on, then +. Its log is the program's. `ns2 <address> info` says which of the two answers, and which game is open. After a change to either, run `tools/cut_off.py` against both.
- `make send-probe PROBE=ns2plug` shows what a plugin gets on a console, and takes its test plugin away again.

### In Docker

```sh
docker build -t ns2upload .        # add --network host where containers have no internet
docker run -d --name ns2upload -p 19410:19410 -e NS2UPLOAD_HOST=<this computer's address> \
  -v ns2upload-state:/state -v /path/to/backups:/backups ns2upload
docker logs ns2upload              # the link with the key
```

It runs as user 1000, who must be able to write to the backup folder. The console must be reachable from the container. Type its address: from in there NS2Upload cannot see your home network to look for it.

### For an agent

`claude mcp add --transport http ns2upload http://localhost:19410/mcp`, with `--header "Authorization: Bearer <key>"` when the engine runs with `--lan`.

## A release

The version is in `engine/Cargo.toml` and `helper/source/node.h`, its notes in `CHANGELOG.md`; `tools/package.sh version` checks that they agree.

1. Take the newest list of supporters: `tools/supporters.py`. It comes from PS5Upload; names only.
1. Try it: `gh workflow run release.yml --ref <branch>` builds, tests and packs everything for every system. The files are with the run, under "release".
2. Try the console's program from there on a console, and the pretend Switch (above).
3. Only when that whole run was good: push the tag `v<version>`. A tag cannot be moved or deleted, so a build that fails costs the number (0.0.7). The same run then signs `latest.json` and makes a **draft** release. Nobody else sees it until somebody publishes it on GitHub.
4. Look at the draft, then publish it: `gh release edit v<version> --draft=false --latest`. It must be the "Latest" release, not a pre-release: the download links use that.

`tools/notices.py` writes the licenses of everything inside into the downloads, and fails when a new Rust package has a license nobody has looked at. The console's program comes out the same to the last byte wherever it is built.
