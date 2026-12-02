# Task 1 report

Status: DONE_WITH_CONCERNS (local only; not published)

Implemented: rustup stable (cargo 1.100.1), workspace (resolver 2), crates twenty2nd-term (lib twenty2nd_term; deps alacritty_terminal 0.26, portable-pty 0.9, anyhow 1) and twenty2nd (bin "22nd"; eframe 0.38), rust-toolchain.toml, LICENSE (MIT 2026 tiendat2204), README, CI (macos-14: fmt, clippy -D warnings, test). Existing .gitignore kept.

Naming check: `cargo new 22nd` fails: "invalid character `2` in package name ... cannot start with a digit". Package twenty2nd with [[bin]] name "22nd" builds target/debug/22nd.

Verification: cargo build ok; cargo test 0 tests ok; cargo fmt --check ok; cargo clippy -- -D warnings ok. `cargo run -p twenty2nd` ran 4s, no panic in log, killed.

Notes/concerns: eframe 0.38 App trait uses `ui(&mut Ui, &mut Frame)` instead of `update(ctx, frame)` (plan snippets may assume the old API). Cargo 1.100 emits "unused dependency" manifest warnings for the placeholder deps (not clippy failures; vanish once later tasks use them). Window visual colour not inspected by screenshot; background set via clear_color and painter fill (#09090b). Nothing pushed.

## CI fix
Changed `runs-on: macos-14` to `runs-on: macos-latest` in .github/workflows/ci.yml (runner config 'macos-14-arm64-us-default' unsupported). Local check: YAML parses (ruby YAML.load_file). Committed locally, not pushed.
