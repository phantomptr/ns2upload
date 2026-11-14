# Working on ns2upload

Read README.md, docs/README.md, docs/STATUS.md, and docs/NETWORK.md before continuing setup or implementation. Use docs/OPERATIONS.md for access/recovery and docs/DEBUGGING.md for OBS, loader behavior, and keep-awake settings. Update docs/STATUS.md when verified progress or decisions change.

- Preserve the private network isolation. Do not enable public routing or internet sharing as a troubleshooting shortcut.
- Distinguish host checks, TCP reachability, and physical console execution. Report only what was verified.
- Inspect payload effects and obtain authorization before console mutations; an open loader port is not authorization to execute arbitrary code.
- Keep device identities, credentials, keys, captures, backups, and raw diagnostics in ignored local state. Do not stage `.local/`.
- Review third-party licenses before importing source. Prefer referencing upstream projects over copying them.
- Use focused checks appropriate to the changes. Do not add placeholder tests, unused frameworks, or speculative features.

- Do not continuously poll TCP 9026: empty connections increment the inspected loader's bad-connection counter.
- OBS scenes are documented; OBS API access and keep-awake helpers are not implemented. Do not claim otherwise.
