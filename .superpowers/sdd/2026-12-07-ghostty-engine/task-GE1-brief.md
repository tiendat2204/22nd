### Task GE1: libghostty-vt build pipeline, sys crate, CI job (L)

**Files:**
- Create: `scripts/ghostty/{versions.env, build-libghostty-vt.sh, bindgen.sh}`, `scripts/tests/ghostty-build-test.sh`
- Create: `crates/ghostty-vt-sys/{Cargo.toml, build.rs, src/lib.rs, src/bindings.rs, src/extra.rs}`, `crates/ghostty-vt-sys/licenses/{LICENSE-ghostty.txt, …one file per bundled dependency license found in the tarball}`
- Modify: root `Cargo.toml` (`members += "crates/ghostty-vt-sys"`), `.github/workflows/ci.yml` (new `ghostty` job)

**Interfaces:**
- Produces: crate `twenty2nd-ghostty-vt-sys` (lib `twenty2nd_ghostty_vt_sys`), feature `link` (off by default). `pub use bindings::*; pub use extra::*;`. The whole crate body is `#![cfg(target_os = "macos")]`. `pub const PINNED_VERSION: &str = "1.0.2";`
- Produces: the prefix layout `$P/{lib/libghostty-vt.a, include/ghostty/**, share/licenses/**}`. `build.rs` (macOS and `link` only) copies the archive into `OUT_DIR/ghostty-vt-static/`, emits `rustc-link-lib=static=ghostty-vt`, defines nothing else, and has `rerun-if-env-changed=GHOSTTY_VT_PREFIX`. It checks that the SHA-256 of `$P/include/ghostty/vt.h` equals the `// vt.h sha256:` line at the top of `bindings.rs`, and panics on a mismatch with "bindings are for another libghostty-vt; run scripts/ghostty/bindgen.sh". A missing prefix panics with "libghostty-vt not found at $P: run scripts/ghostty/build-libghostty-vt.sh".
- `versions.env` keys: `ZIG_VERSION=0.17.1`, `ZIG_SHA256_AARCH64_MACOS`, `ZIG_SHA256_X86_64_MACOS`, `GHOSTTY_VT_VERSION=1.0.2`, `GHOSTTY_VT_SRC_SHA256`, `GHOSTTY_VT_DEPS_SHA256`, `GHOSTTY_VT_BASE_URL`.
- Script flags: `--prefix DIR` (default as D1), `--keep-toolchain`, `--offline DIR` (use already-downloaded files from DIR; used by the script test).

- [ ] **Step 1: Write `scripts/tests/ghostty-build-test.sh` (failing).** It builds fixtures from tiny fake tarballs in a temp dir and runs the script with `--offline`. Cases:
  - `checksum_mismatch_aborts_before_extract`: exit code ≠ 0, stderr names the file, nothing under the prefix.
  - `low_disk_refuses`: stub `df` reporting 1 GiB, so exit ≠ 0 with "need 2 GiB".
  - `prefix_holds_only_archive_headers_licenses`: with a stub `zig` that writes a fake install containing a `.dylib`, the prefix has no `*.dylib` and the scratch dir is gone.
- [ ] **Step 2: Run** `bash scripts/tests/ghostty-build-test.sh`. Expected: FAIL (script missing).
- [ ] **Step 3: Implement the scripts** (bash, `set -euo pipefail`, `shasum -a 256`, `curl -fL --retry 3`). Run the real build once: `bash scripts/ghostty/build-libghostty-vt.sh`. Record the checksums (minisign-checked by hand as in Global Constraints) in `versions.env` first.
- [ ] **Step 4: Generate bindings.** Run `bash scripts/ghostty/bindgen.sh`. It installs `bindgen-cli 0.72.*` into `$HOME/.cache/22nd-ghostty/bin` if missing, uses the Command Line Tools' libclang, runs with `-DGHOSTTY_STATIC` and the allowlists from the spike's `build.rs`, keeps layout tests on, writes the `vt.h` hash line, and runs `rustfmt`. Hand-write `extra.rs` for the macros and inline helpers the spike re-declared (style flags, `ghostty_mode_new`, and any other `static inline` the GE3–GE7 code needs; later tasks append here).
- [ ] **Step 5: Write the failing sys smoke tests** (`#[cfg(feature = "link")]` in `src/lib.rs`):
  - `version_matches_pin`: `ghostty_version`/build info reports `"1.0.2"` == `PINNED_VERSION`, and `scripts/ghostty/versions.env` (read via `include_str!`) has `GHOSTTY_VT_VERSION=1.0.2`.
  - `terminal_new_write_free`: create a 10x3 terminal, write `b"hi"`, read cursor x == 2, free.
- [ ] **Step 6: Run** `GHOSTTY_VT_PREFIX=$P cargo test -p twenty2nd-ghostty-vt-sys --features link` → PASS. Then run `cargo test -p twenty2nd-ghostty-vt-sys` (no feature) → PASS with 0 link tests, which proves that default builds need no prefix. Then run `cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D warnings` → PASS (the crate is empty on Windows).
- [ ] **Step 7: CI job `ghostty`** in `ci.yml`: `runs-on: macos-latest`; checkout; toolchain with clippy; `actions/cache@v4` on `~/.cache/22nd-ghostty/vt-1.0.2`, key `ghostty-vt-${{ runner.arch }}-${{ hashFiles('scripts/ghostty/versions.env') }}`; on a cache miss run `bash scripts/ghostty/build-libghostty-vt.sh`; then `bash scripts/tests/ghostty-build-test.sh`, then `cargo clippy -p twenty2nd-ghostty-vt-sys --features link --all-targets -- -D warnings` and `cargo test -p twenty2nd-ghostty-vt-sys --features link`. GE3 and GE9 widen these lines to the Ghostty Gate. The `check` job is untouched.
- [ ] **Step 8: Main Gate**, then commit `ghostty: pinned offline libghostty-vt build, sys crate with committed bindings, CI job`.

