# 22nd

A lightweight native workspace for coding agents, written in Rust with egui. No webview, no Chromium: small native binaries that host terminals and agent sessions on macOS (Apple Silicon).

Inspired by Orca (stablyai/orca, MIT).

## Status

- M0: terminal spike — awaiting owner check (see `docs/m0-report.md`).
- M1-M2: daemon and workspace — code complete, owner hand-check pending (see `docs/m1-m2-report.md`). Idle RSS of `22nd` + `22nd-daemon` with 9 repos and 3 terminals: about 133 MB (target ≤ 150 MB).
- M3: accounts — code complete, owner check with real accounts pending (see `docs/m3-report.md`).

## Build

Requires Rust stable (install via [rustup](https://rustup.rs)).

```sh
cargo build --release
./target/release/22nd
```

This builds two binaries side by side:

- `22nd`: the app (package `twenty2nd`; Cargo package names cannot start with a digit).
- `22nd-daemon`: owns every terminal, so terminals keep running when the app quits. The app looks for it next to its own binary and starts it on demand; nothing needs to be launched by hand.

Rebuilding and reopening the app upgrades a running daemon in place: the new daemon takes over every terminal without restarting it.

Options:

- `22nd --in-process` keeps terminals inside the app (they close with it). Useful for debugging.
- If the daemon cannot be reached, the app never falls back on its own: it shows an error band with Retry and "Run without daemon (terminals close when the app quits)". In that mode (and with `--in-process`), Cmd+Q and closing the window ask first while terminals are open. A daemon that is running but refuses this app (another version that could not be upgraded) only gets Retry.
- `TWENTY2ND_HOME=/tmp/some-dir` uses another data root instead of `~/Library/Application Support/22nd/` (repos, layout, accounts, daemon socket and log). Keep it short: the socket path must fit in 104 bytes.
- Scrollback: 5000 lines per terminal by default (`SCROLLBACK_LINES` in `crates/term/src/lib.rs`). `TWENTY2ND_SCROLLBACK_LINES=N` in the environment the daemon starts with overrides it (0 to 100000); a running daemon keeps its value until it is restarted or upgraded.

## Measuring

`scripts/measure-rss.sh` builds release, registers 9 temp git repos under a temp data root, opens 3 terminals and prints idle RSS, idle CPU and start time. `--owner-repos FILE` registers the paths listed in FILE instead (read only). Opening the extra terminals uses System Events, which needs the Accessibility permission for the terminal running the script.

## Tests

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

Tests never touch the real data root: they use temp directories under `/tmp`.

## License

MIT
