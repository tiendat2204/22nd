# 22nd

A lightweight native workspace for coding agents, written in Rust with egui. No webview, no Chromium: one small binary that hosts terminals and agent sessions on macOS (Apple Silicon).

Inspired by Orca (stablyai/orca, MIT).

## Status

M0: terminal spike — awaiting owner check (see docs/m0-report.md).

## Build

Requires Rust stable (install via [rustup](https://rustup.rs)).

```sh
cargo build
cargo run -p twenty2nd
```

The package is named `twenty2nd` because Cargo package names cannot start with a digit; the binary is `22nd` (`target/debug/22nd`).

## License

MIT
