# Working on ns2upload

Read README.md, docs/DESIGN.md, docs/DEVELOPMENT.md and docs/STATUS.md before continuing. Update docs/STATUS.md when verified progress or decisions change, and docs/TESTING.md with results.

- Preserve the private network isolation. Do not enable public routing or internet sharing as a troubleshooting shortcut.
- Distinguish host checks, TCP reachability, and physical console execution. Report only what was verified.
- Inspect payload effects and obtain authorization before console mutations; an open loader port is not authorization to execute arbitrary code.
- Keep device identities, credentials, keys, captures, backups, and raw diagnostics in ignored local state. Do not stage `.local/`.
- Review third-party licenses before importing source. Prefer referencing upstream projects over copying them.
- Use focused checks appropriate to the changes. Do not add placeholder tests, unused frameworks, or speculative features.
