# Task GE1 report: libghostty-vt build pipeline, sys crate, CI job

Status: DONE (worktree /Users/admin/WebstormProjects/22nd-ge1, branch ge1, commit 529e087). Not pushed.

## What was done

- `scripts/ghostty/versions.env`: the pins (Zig 0.17.1 for aarch64 and x86_64 macOS, libghostty-vt 1.0.2 source and
  deps tarballs, base URL). The URLs and the provenance of each checksum are recorded in comments there and in the
  script header.
  - Zig checksums: from `https://ziglang.org/download/index.json` (`0.17.1` → `{aarch64,x86_64}-macos` → `shasum`).
    The aarch64 value matches the spike's `75f1bc7a…dd8d`.
  - libghostty-vt checksums: from `SHA256SUMS` at `release.files.ghostty.org/libghostty-vt/1.0.2/`.
    - I checked its minisign signature by hand. minisign is not installed, so I used a small openssl script in the
      scratchpad: Ed25519 over the BLAKE2b-512 prehash, plus the global signature over the trusted comment.
    - Key: `RWQlAjJC23149WL2sEpT/l0QKy7hMIFhYdQOFy0Z7z7PbneUgvlsnYcV`. This is the key printed in the tarball's
      `PACKAGING-LIBGHOSTTY.md`, and its key ID matches the signature.
    - Both signatures verified. A tampered copy of `SHA256SUMS` failed verification.
- `scripts/ghostty/build-libghostty-vt.sh`, with the flags `--prefix`, `--keep-toolchain` and `--offline DIR`:
  - Script settings: `set -euo pipefail`, `shasum -a 256`, `curl -fL --retry 3`.
  - Disk: it refuses to start unless 2 GiB are free in the cache dir ("need 2 GiB free in …").
  - Checksums: every tarball is verified before any is extracted, and a mismatch names the file.
  - Build: from the release tarballs, with `zig build -Doptimize=ReleaseFast --system <deps> --prefix`. The Zig
    caches are kept inside a scratch dir under `~/.cache/22nd-ghostty`, never `/tmp`.
  - Install: the prefix is staged and then swapped in. It keeps only `lib/libghostty-vt.a`, `include/ghostty/**` and
    `share/licenses/**`. The script asserts that no dylib is left.
  - Cleanup: an EXIT trap removes the scratch dir, which holds the toolchain, caches, sources and tarballs.
  - Test hooks: `GHOSTTY_CACHE_DIR` and `GHOSTTY_VT_VERSIONS` are environment overrides, so the test never touches
    the real cache or pins.
- `scripts/tests/ghostty-build-test.sh`: three offline cases.
  - Fixtures: fake Zig, source and deps tarballs. The stub `zig` writes a dylib, pkg-config files and cache blobs. A
    stub `df` reports 1 GiB free.
  - `checksum_mismatch_aborts_before_extract`, `low_disk_refuses` and
    `prefix_holds_only_archive_headers_licenses`. The last one also checks that the scratch dir, the Zig caches and
    the toolchain are gone, and that the last stdout line is the prefix.
- `scripts/ghostty/bindgen.sh`: regenerates `bindings.rs`.
  - Generation: it uses the Command Line Tools' libclang, `-DGHOSTTY_STATIC`, the spike's allowlists and
    `layout_tests(true)`. The first line is `// vt.h sha256: <hash>`, and the output goes through `rustfmt`.
  - Generator: a 20-line `main` over the bindgen 0.72 library, built once into
    `~/.cache/22nd-ghostty/bin/22nd-bindgen` (4.9 MB). See Deviations.
- `crates/ghostty-vt-sys` (`twenty2nd-ghostty-vt-sys`, lib `twenty2nd_ghostty_vt_sys`).
  - Crate layout:
    - The crate root is `#![cfg(target_os = "macos")]`, so the crate is empty on Windows.
    - It exports `pub use bindings::*; pub use extra::*;` and `PINNED_VERSION = "1.0.2"`.
    - Feature `link` is off by default. `links = "ghostty-vt"`.
  - `build.rs` does nothing unless the target is macOS and the `link` feature is on. With both:
    - Prefix: `GHOSTTY_VT_PREFIX`, with `~/.cache/22nd-ghostty/vt-1.0.2` as the default.
      `rerun-if-env-changed=GHOSTTY_VT_PREFIX`.
    - Missing prefix: panics with "libghostty-vt not found at $P: run scripts/ghostty/build-libghostty-vt.sh".
    - Header check: compares the SHA-256 of `vt.h` with the first line of `bindings.rs`. A mismatch panics with
      "bindings are for another libghostty-vt; run scripts/ghostty/bindgen.sh".
    - It hashes with its own SHA-256 implementation (FIPS 180-4), so it needs no dependency and the lockfile gains
      only the crate itself.
    - Linking: it copies the archive to `OUT_DIR/ghostty-vt-static/` and emits `rustc-link-lib=static=ghostty-vt`.
      It defines nothing else.
    - I checked both panics by hand: a missing prefix, and a prefix whose `vt.h` was altered.
  - `src/bindings.rs`: 5342 lines of bindgen 0.72.1 output, with 68 layout-assert blocks. vt.h sha256 is
    `46d95f98…910b`.
  - `src/extra.rs` covers what bindgen skips:
    - the style flags, `GHOSTTY_STYLE_UNDERLINE_MASK` and `ghostty_style_underline`;
    - `ghostty_mode_new`, `ghostty_mode_value` and `ghostty_mode_ansi` (the only `static inline` functions in the
      headers), as `const fn`, plus all 43 `GHOSTTY_MODE_*` constants;
    - the palette-mask macros as functions;
    - a `ghostty_init_sized!` macro.
  - `licenses/`: 12 files, from the install's `share/licenses`. They are ghostty, highway (+BSD3), wuffs (+APACHE,
    MIT), simdutf (APACHE, MIT; vendored in `pkg/simdutf`), uucode, aro (+UNICODE) and translate_c.
- Root `Cargo.toml`: added `crates/ghostty-vt-sys` to `members`. I did not touch `crates/term/Cargo.toml`, which
  GE2 owns with `ghostty = []`, so the two branches merge cleanly.
- `.github/workflows/ci.yml`: new `ghostty` job, exactly as Step 7 describes. The cache key is
  `ghostty-vt-${{ runner.arch }}-${{ hashFiles('scripts/ghostty/versions.env') }}`, and the build runs only on a
  cache miss. The `check` job is untouched.

## Tests

- TDD order:
  - `ghostty-build-test.sh` failed with the script missing, then passed (3/3).
  - The sys link tests failed to link with an empty `build.rs`, then passed.
- `GHOSTTY_VT_PREFIX=$P cargo test -p twenty2nd-ghostty-vt-sys --features link`: 5 passed (`version_matches_pin`,
  `terminal_new_write_free`, plus three non-link tests).
- `cargo test -p twenty2nd-ghostty-vt-sys` without the feature: 3 passed and 0 link tests, with no prefix needed.
  The three tests are `headers_and_versions_env_match_the_pin`, `mode_packing_matches_modes_h` and
  `palette_mask_helpers`.
- `cargo clippy -p twenty2nd-ghostty-vt-sys --features link --all-targets -- -D warnings`: clean.
- Main Gate: all green (default features, shared main target).
  - fmt passed. All three clippy runs (`--workspace --all-targets`, `--workspace`, `--target x86_64-pc-windows-msvc --all-targets`) passed with `-D warnings`.
  - `cargo test --workspace --no-fail-fast`: 87 suites ok and 1 suite with 2 failures, both in the egui `twenty2nd` crate (`exited_zoomed_session_clears_zoom`, `run_to_wait_notifies_once_unread_dot_clears_on_select`). This task does not touch that crate. Both passed on the one rerun the rules allow, so they were load flakes.
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 423 passed.
  - `check-standalone.sh` passed.
  - `ghostty-build-test.sh` passed 3/3.

## Disk

- Before: 13.77 GB free at the first start, with other agents building. After the owner's pause: 25.43 GB free.
- After: 9.89 GB (machine-wide; other agents were building at the same time, and this task kept 18 MB) free.
- Kept in `~/.cache/22nd-ghostty`: 18 MB in total (prefix `vt-1.0.2` 13 MB, `bin/22nd-bindgen` 4.9 MB).
- The Zig toolchain, the Zig caches, the sources and the tarballs were deleted by the script. No `~/.cache/zig` or
  `~/Library/Caches/zig` was created.
- Real build: 3:02 wall, including the downloads.

## Deviations

1. **bindgen generator.** The brief says to `cargo install bindgen-cli 0.72.*`.
   - That fetches `bindgen-cli` from crates.io, and this task allowed downloads only for the pinned tarballs.
   - Instead, `bindgen.sh` builds a tiny generator over the bindgen 0.72 library, which cargo already had cached from
     the spike. It tries `--offline` first and falls back to an online build on a fresh machine.
   - The output is the same: bindgen 0.72.1, same options, layout tests on.
   - The cached binary is `~/.cache/22nd-ghostty/bin/22nd-bindgen` instead of `bindgen`.
2. **Non-link tests.** I added 3 tests that need no link (version pins, mode packing, palette mask), so the default
   gate covers `extra.rs`.
3. **Extra build check.** The script checks the Zig version (major.minor must equal the pin) and that each tarball
   unpacks to exactly the directory its name promises.

## Concerns

- **Zig tarball signature.** Its signature (`.minisig`, ziglang key) was not checked by hand. Its checksum comes from
  ziglang.org's `index.json` over HTTPS, as the plan specifies.
- **License texts and notices.** `licenses/` includes aro and translate_c, which are probably build-time only
  (C-translation tooling), and wuffs, which may not be linked. I kept every license found in the tarball, per the
  brief. GE11 can trim the shipped notices.
- **Layout asserts.** The bindings were generated on arm64. Their layout asserts should hold on x86_64 macOS too
  (both are LP64), but no one has compiled them on an x86_64 Mac. The CI `macos-latest` runner is arm64.
- **First CI run.** The first CI run will build Zig, about 2–3 minutes.

## Owner hand checks

- Optional: run `minisign -V -P RWQlAjJC23149WL2sEpT/l0QKy7hMIFhYdQOFy0Z7z7PbneUgvlsnYcV -m SHA256SUMS` yourself
  against the values in `versions.env`.
- After the push, confirm that the first `ghostty` CI job builds, and that the second one hits the cache and skips
  Zig.

## Fix round 1

1. **Prefix guard (MEDIUM).**
   - `build-libghostty-vt.sh` replaces the prefix only when it is missing, empty, holds our marker
     `.22nd-ghostty-vt` (written into every install), or holds `lib/libghostty-vt.a`. Anything else gets "refusing
     to replace …".
   - The check runs before any fetch or build, and again just before the `rm -rf`.
   - Tests:
     - `prefix_refuses_unrelated_dir`: a non-empty unrelated dir is left byte-for-byte as it was, and nothing is
       extracted.
     - `prefix_replaces_previous_install`: an archive-only old prefix and a marked prefix are both replaced.
2. **Stale-bindings check (MEDIUM).**
   - The check now covers the whole header tree. The hash is the SHA-256 of the `shasum -a 256` manifest of every
     file under `include/ghostty`, sorted bytewise by path. `bindgen.sh` (`headers_hash`) and `build.rs`
     (`headers_hash`) compute the same value.
   - The first line of `bindings.rs` is now `// include/ghostty sha256: d9095620…74006e3`. The bindings body is
     byte-identical.
   - I checked by hand that appending to `vt/terminal.h` (not `vt.h`) now triggers the panic.
3. **Lows.**
   - CI:
     - The cache key now also hashes `build-libghostty-vt.sh`.
     - The cache path comes from a `pins` step that reads `versions.env`.
   - Single version source:
     - `build.rs` reads `GHOSTTY_VT_VERSION` from `versions.env` for the default prefix and for
       `PINNED_VERSION = env!(…)`.
     - The test `ci_reads_the_version_from_versions_env` asserts that ci.yml has no copy of the version and uses
       the new key.
     - The existing test still checks headers == pin == `versions.env`.
   - Downloads: curl runs with `--proto '=https' --proto-redir '=https'`.
   - Kept Zig: it is reused only if its recorded tarball checksum (`.22nd-sha256`) matches the pin and
     `zig version` equals `ZIG_VERSION` exactly. Otherwise it is discarded and fetched again. Test:
     `kept_toolchain_reused_only_when_it_matches_the_pin`.
   - `bindgen.sh`:
     - The generator is now `22nd-bindgen-<script sha256[:12]>`, and older ones are removed.
     - `--prefix` with no value gives a clear error.
     - The temp files are cleaned up by an EXIT trap.
     - It runs `mkdir -p` on the cache bin dir.
   - Test `tarball_with_wrong_folder_rejected`: a deps tarball that unpacks to another folder is rejected, with no
     prefix and no scratch dir left.
4. **Notes.**
   - **Circular trust:** the minisign key `RWQlAjJC23149WL2sEpT/l0QKy7hMIFhYdQOFy0Z7z7PbneUgvlsnYcV` was taken from
     the tarball's own `PACKAGING-LIBGHOSTTY.md`, which it also signs. The owner must confirm it once against
     Ghostty's site (ghostty.org).
   - **Build-only dependencies:** aro and translate_c are build-time only (C translation), so their license texts
     are trimmed from the shipped notices in GE11.

**Tests and gate.**
- Results:
  - `ghostty-build-test.sh`: 7/7 passed.
  - Sys crate with `link`: 6 passed. Without it: 4 passed.
  - Clippy with `link` and `-D warnings`: clean.
- Main Gate:
  - fmt, the three clippy runs, light-scheme `twenty2nd` (423) and `check-standalone.sh` all passed.
  - The first `cargo test --workspace` failed: `daemon tests/detail.rs::detail_follows_foreground_change`, plus
    doctest "can't find crate" errors. That points to the auto-pruner removing artefacts mid-run.
  - After the rules' touch and one rerun: 88/88 suites ok.
- libghostty was not rebuilt. `~/.cache/22nd-ghostty` is 18 MB: the prefix plus `bin/22nd-bindgen-f1571bc1f911`.

**Disk.** After this round the machine had **1.69 GB** free, because other agents were building. This round added
nothing persistent.
