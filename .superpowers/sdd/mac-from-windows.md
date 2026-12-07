# macOS work written on Windows (owner decision, 2026-12-07)

The owner chose to have macOS-only work (app-gpui, the `ghostty` feature) written on the Windows machine and tested on
the Mac the next day. Nothing macOS-only can run here: tests that need gpui or libghostty are written but NOT run.
The macOS side comes first, Windows after.

## What can be checked here (cross-target, no linking)

Git Bash: `export PATH="/c/Users/Admin/.cargo/bin:$PATH"`. Target `aarch64-apple-darwin` is installed.
Target dirs: see "gpui check" below (shared, warm).

- Ghostty (term crate). A prefix with the real 1.0.2 headers (hash-checked against `bindings.rs`) and an EMPTY
  `libghostty-vt.a` sits at `D:/bai tap/22nd-targets/ghostty-prefix`. `check`/`clippy` never link, so this type-checks
  every ghostty-cfg line, tests included:
  `GHOSTTY_VT_PREFIX="D:/bai tap/22nd-targets/ghostty-prefix" cargo clippy -p twenty2nd-term --all-targets --features ghostty --target aarch64-apple-darwin -- -D warnings`
- app-gpui (its own workspace, run inside `crates/app-gpui`):
  `cargo clippy --all-targets --target aarch64-apple-darwin -- -D warnings` (see "gpui check" below for status).
- The Windows host gate still runs as usual for shared crates: `cargo fmt --all -- --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p <crate>`.
- Never try `cargo test --target aarch64-apple-darwin` or `--features ghostty` tests on the host: they cannot link.

## What the report must say

- Exactly which commands ran here and their result.
- A "Run on the Mac" list: every test added or changed that could not run here, and the exact gate commands from the
  handoff (Ghostty gate / GPUI gate) still owed. The task is "written, cross-checked, NOT verified" until the Mac run.
- Reason carefully about FFI calls: check every signature, out-parameter and enum value against
  `crates/ghostty-vt-sys/src/bindings.rs` and the headers in the prefix's `include/ghostty`, since nothing runs here.

## gpui check

Works (2026-12-07). gpui_apple's build script only runs on a macOS host, so its `stitched_shaders.metal` is missing in
OUT_DIR; `check` only needs the file to exist. Use the SHARED warm dir, which already has the stub:
`cd crates/app-gpui && CARGO_TARGET_DIR="D:/bai tap/22nd-targets/gpui-mac-check" cargo clippy --all-targets --target aarch64-apple-darwin -- -D warnings`
If gpui_apple ever rebuilds and the error comes back, create an empty file at
`D:/bai tap/22nd-targets/gpui-mac-check/aarch64-apple-darwin/debug/build/gpui_apple/*/out/stitched_shaders.metal` and rerun.
For ghostty use the shared dir `D:/bai tap/22nd-targets/mac-check`. Shared dirs mean cargo may wait on a lock: that is fine.
