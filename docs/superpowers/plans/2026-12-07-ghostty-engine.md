# Ghostty engine: libghostty-vt behind a `TermEngine` seam (macOS), alacritty kept as fallback and on Windows

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `crates/term` runs each session on one of two terminal engines behind a `TermEngine` trait: `alacritty_terminal` 0.26 (all platforms, always built) or libghostty-vt 1.0.2 (macOS only, cargo feature `ghostty`). New sessions on macOS default to Ghostty after the A/B. A session keeps the engine it was created or adopted with. Takeovers move to `HANDOFF_VERSION` 4 and still interoperate with v3 daemons.

**Architecture:** One trait (`engine::TermEngine`) holds everything sessions, search and state export ask of an emulator. `engine::alacritty` wraps today's code. `engine::ghostty` wraps our own FFI crate `twenty2nd-ghostty-vt-sys`, which has committed bindings and links a static `libghostty-vt.a`. Scripts build that archive once, offline and with checksums verified, into a cache directory outside the repo. `build.rs` never downloads anything. The OSC side scanner (S2/S6, `osc.rs` and `program.rs`) stays the only OSC reader on both engines. The rows-scrolled counter behind `ScreenUpdate.scrolled` moves into the engine.

**Tech Stack:** Rust stable. alacritty_terminal 0.26 (unchanged). libghostty-vt **1.0.2** (tag `vt-1.0.2`, commit `573c4a21`, MIT), built with Zig **0.17.1** from the official release tarball plus its deps tarball. bindgen 0.72 is used only by a developer script, and its output is committed. There is no libclang at build time and no `libghostty-rs`.

**Spec:** `docs/research/2026-12-07-ghostty-vt-spike.md`. Its API map (section 2) and gotchas (section 3, "Setup") are the reference for every ghostty task. Spike code: `spikes/ghostty-vt/` (not a workspace member; it may be read but not copied wholesale, and its `build.rs` is the starting point for GE1's link logic only).

## Owner decisions (binding)

1. This plan runs now, in parallel with Rex-adopt batch 3 (see "Batches" for the one merge dependency on Rex P3).
2. **Windows keeps alacritty.** Ghostty is macOS only. The Windows (egui) build must not need Zig or a DLL, so ghostty code is compiled only under `cfg(all(feature = "ghostty", target_os = "macos"))`. Both backends stay behind `TermEngine`, so Windows can switch later. The spike's Windows task (#10: DLL packaging, ConPTY `OPT_RESIZE_PULL_SCROLLBACK=false`) is **out of this plan**.
3. Order: the `TermEngine` trait, then the alacritty backend, then the ghostty backend behind the feature, then A/B per new session, then the macOS default flips. After the flip alacritty stays as the fallback. Nothing in this plan removes alacritty, `vte`, the v1 state format or v3 handoff support (spike task #14 is dropped). The spike's optional task #13 (mode 2027 by default, renderer support for clusters) is also out.

## Decisions this plan makes (argued once, binding on tasks)

**D1. Build design: a prebuilt prefix in a user cache, made by an explicit script. No vendored tarball, and no download in `build.rs`.**
- *Vendored tarballs* would add the source and deps tarballs (tens of MB, binary) to git history forever, and every clone pays for them. Disk is tight. Rejected.
- *A download cached by `build.rs`* puts network access inside `cargo build` and `cargo test`. That breaks the offline-tests rule, fails in sandboxed builds, and hides a 124 s Zig build plus about 1.4 GB of scratch space inside an innocent `cargo check`. Rejected.
- *Chosen:* `scripts/ghostty/build-libghostty-vt.sh` is run by hand once per machine (and by CI on a cache miss). It downloads the pinned Zig and libghostty-vt tarballs, verifies each SHA-256 against constants **committed** in `scripts/ghostty/versions.env` (it never trusts a downloaded `SHA256SUMS` at run time), builds offline with `--system <deps>`, and installs into `${GHOSTTY_VT_PREFIX:-$HOME/.cache/22nd-ghostty/vt-1.0.2}`.
  - The prefix keeps only `lib/libghostty-vt.a`, `include/` and `share/licenses/`. The dylib is deleted, which also removes the macOS "ld picks the dylib" trap.
  - The script then deletes the Zig toolchain, the Zig caches, the source tree and the tarballs (`--keep-toolchain` keeps Zig). The steady state is about 15 MB. The script refuses to start with less than 2 GiB free and builds in a scratch directory under the cache dir, never under `/tmp` on a full disk.
  - `build.rs` in the sys crate only links from that prefix. If the prefix is missing it panics with one line naming the script. `cargo test` with default features never compiles the sys crate's link path, so it stays offline and Zig-free on every platform.
- CI caches the prefix (key = hash of `versions.env`), so CI builds Zig only when the pin changes.

**D2. OSC: keep our scanner on both engines. Do not wire Ghostty's OSC callbacks.**
- Windows stays on alacritty indefinitely, so `OscScanner`, `program::parse_report`, `Tracked` and `Records` must be maintained anyway. Wiring Ghostty's callbacks would create a second OSC path, and agent status would then depend on the engine.
- The one advantage the spike gives the callbacks ("the event sees the screen as the program left it") is already delivered by S6's offset splitting: `Scan::apply` runs under the terminal lock after exactly the bytes before the event.
- On Ghostty, `OPT_PROGRAM_STATUS`, `OPT_SEMANTIC_PROMPT`, `OPT_PWD_CHANGED`, `OPT_DESKTOP_NOTIFICATION` and `OPT_PROGRESS_REPORT` stay **unset**, so `OSC 7501;?` gets exactly one reply, ours (`program::QUERY_REPLY`). GE10 pins that.
- The cost is a second pass over OSC bytes by a scanner that is already cheap and already shipping.

**D3. `ScreenUpdate.scrolled`: keep the wire field, move its source into the engine.**
- The field stays `u32` (mod 2^32) with the same meaning, now stated as an invariant: *a line seen at live-relative line `L` when the count was `c` is at `L - (c' - c)` when the count is `c'`, for as long as it is still in history.* Rows pushed while the alternate screen is active are not counted. `PROTOCOL_VERSION` stays 7.
- What changes is who produces the count. Today the parse loop cuts output into pieces no larger than the scrollback and diffs ring addresses (`search::advance_counted`). That trick fails on Ghostty, which trims history by whole pages.
- The count becomes `TermEngine::rows_scrolled() -> u64`, monotonic and kept by each engine inside `write`/`end_sync`/`resize`:
  - alacritty keeps the ring-address method privately (it moves into `engine/alacritty.rs`, piece size unchanged);
  - Ghostty pins a tracked grid ref (`ghostty_terminal_grid_ref_track`) to active row 0 before each write piece and reads its new screen-relative row afterwards (`point_from_grid_ref`). Pieces are capped at `max(1, history_capacity_rows - rows_per_page)` bytes. A pin that did not survive (pruned, or scrollback 0) counts the piece as `history_rows + screen_rows`, the same fallback alacritty uses.
- The session's `scrolled: Arc<AtomicU64>` goes away. Readers take the engine lock (they already take it to snapshot). On creation the count starts at 0, and on import at the restored history size (today's rule).

**D4. "The macOS default flips" means a runtime default, not a cargo default.**
- The `ghostty` feature is **never** in any crate's `default` features, so the main gate, `cargo test` on Windows or Linux, and `check-standalone.sh` never need Zig.
- After GE11, a binary built with the feature picks Ghostty for new sessions unless `TWENTY2ND_ENGINE=alacritty`, and `scripts/bundle.sh` builds `22nd-daemon` with `--features ghostty`.

**D5. Handoff v4 negotiation.**
- State bytes carry their own version as their first postcard `u32`: `1` is today's alacritty payload, and `2` is the new envelope `{version: 2, engine: String, bytes: Vec<u8>}`. For alacritty, `bytes` is exactly the v1 payload.
- `import` accepts both on any handoff version.
- The old side (`serve_takeover`) accepts `handoff_version` 3 or 4. For 3, it unwraps alacritty envelopes to v1 bytes and sends ghostty sessions with empty state (blank screen, PTY and child kept).
- The new side (`take_over`) sends 4. If the reply is `Refused` with a reason starting `"handoff version "` (the v3 daemon's fixed text), it reconnects once and sends 3.
- `HandoffMsg` layout is unchanged between 3 and 4. Only the state bytes differ, which is why the version is bumped (`msg.rs` rule).

## Global Constraints

- Pins: libghostty-vt `1.0.2` (`vt-1.0.2`, `573c4a21`). Zig `0.17.1` (the major and minor must be exactly 0.17). Snapshot format `v1`. Engine tags are `"alacritty_terminal 0.26.0"` (the existing `state::ALACRITTY`) and `"libghostty-vt 1.0.2 snapshot v1"`.
- Build from the **release tarballs only** (`libghostty-vt-1.0.2.tar.gz` plus `libghostty-vt-1.0.2-deps.tar.gz`, from `release.files.ghostty.org/libghostty-vt/1.0.2/`), never from a git checkout (its build runner segfaults: spike section 3). Command: `zig build -Doptimize=ReleaseFast --system <deps> --prefix <prefix>`.
- Checksums: SHA-256 for Zig (from `ziglang.org/download/index.json`, aarch64-macos and x86_64-macos), the source tarball and the deps tarball. They are committed in `scripts/ghostty/versions.env`, and GE1 records them after checking the minisign signature of `SHA256SUMS` once by hand. Any mismatch aborts.
- Ghostty code compiles only under `#[cfg(all(feature = "ghostty", target_os = "macos"))]`. The sys crate's link directives come only with its `link` feature. Default features are unchanged everywhere.
- Our own bindings: `crates/ghostty-vt-sys/src/bindings.rs` is generated by `scripts/ghostty/bindgen.sh` and committed with bindgen layout tests on. Cast macros and `static inline` helpers are hand-declared in `src/extra.rs`. Do not depend on `libghostty-vt` or `libghostty-vt-sys` from crates.io.
- Ghostty options set on every terminal: `OPT_SCROLLBACK_MAX_LINES = scrollback_lines()`, `OPT_SCROLLBACK_MAX_BYTES = usize::MAX` (its 10 KB default otherwise wins), and `OPT_COLOR_PALETTE` plus default fg/bg from `screen::palette`. Grapheme clustering (mode 2027) is left off by default.
- FFI rules: one `unsafe impl Send for GhosttyEngine` (never `Sync`, always behind the session `Mutex`). Callbacks only queue: they never call `vt_write` or any other `ghostty_terminal_*` that mutates (the library does not check this). Callback userdata is a `Box` owned by the engine and freed after `ghostty_terminal_free`.
- Rules file: `.superpowers/sdd/2026-12-07-rex-adopt/dispatch-rules.md` applies to every GE task (build env, shared targets, gate, TDD, commit trailer, no subagents, no GPL Zed code, no Rex code or binaries; Ghostty (MIT) headers and docs are the reference). Reports go to `.superpowers/sdd/2026-12-07-ghostty-engine/task-GE<n>-report.md`.
- Disk: the shared main target (`CARGO_TARGET_DIR=/Users/admin/WebstormProjects/22nd/target`) holds the `ghostty` feature variants as extra artefacts. Ghostty gate runs are limited to `-p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon`. No release builds except GE11's bundle check. The libghostty build runs only in GE1 (and later only on a pin change).
- **Main Gate:** unchanged (dispatch rules) and run with default features.
- **Ghostty Gate** (macOS, every task from GE3 on; `P=${GHOSTTY_VT_PREFIX:-$HOME/.cache/22nd-ghostty/vt-1.0.2}`):
  1. `GHOSTTY_VT_PREFIX=$P cargo clippy -p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-term/ghostty --all-targets -- -D warnings`
  2. `GHOSTTY_VT_PREFIX=$P cargo test -p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-term/ghostty --no-fail-fast`
  3. From GE11 on: the same test line with `TWENTY2ND_ENGINE=alacritty` in front. After the flip, line 2
     already runs the Ghostty default, so line 3 covers the alacritty fallback in a build with the feature. For
     GE9 and GE10 it was `TWENTY2ND_ENGINE=ghostty`, while alacritty was still the default.

## Review Focus

1. **Takeover from the previous release's daemon (v3).** Expected: every session survives with its screen (alacritty), and no child is hung up. Test: GE8 `takeover_from_v3_daemon_keeps_screens`.
2. **A ghostty state reaching a build that cannot read it** (rollback to a build without the feature, or a different libghostty-vt). Expected: the child and PTY are kept, the screen starts blank on alacritty, and `state_restore_error` names the engine tag. Test: GE7 `ghostty_state_without_ghostty_starts_blank` (runs with default features, using a forged envelope).
3. **History at its limit or empty on Ghostty** (`TWENTY2ND_SCROLLBACK_LINES=0`, and full history with page trimming). Expected: `rows_scrolled` keeps rising by the true row count. `scroll_to` with a search base still lands on the matched text after more output. Tests: GE6 `rows_scrolled_counts_past_full_history`, `rows_scrolled_with_zero_scrollback`, run through the shared engine conformance suite.
4. **Alt-screen program (vim, htop) across a Ghostty takeover.** Expected: alt screen, primary screen with history, both cursors, bracketed paste and mouse modes, and the title come back. Test: GE7 `ghostty_alt_screen_round_trip`.
5. **Grapheme clusters and wide cells from a program that turns mode 2027 on.** Expected: the snapshot puts the cluster in one wide cell (first code point in `c`, the rest in `zerowidth`) followed by a spacer. Search finds the text. Nothing panics. Test: GE5 `mode_2027_cluster_is_one_wide_cell`, GE6 `search_finds_text_after_cluster`.

---

## File structure

| Path | Owner | Responsibility |
|---|---|---|
| `scripts/ghostty/versions.env` | GE1 | Pins: versions, URLs, SHA-256s |
| `scripts/ghostty/build-libghostty-vt.sh` | GE1 | Fetch, verify, offline Zig build, install a minimal prefix, clean up |
| `scripts/ghostty/bindgen.sh` | GE1 | Regenerate `bindings.rs` from the prefix headers (developer only) |
| `crates/ghostty-vt-sys/{Cargo.toml, build.rs, src/lib.rs, src/bindings.rs, src/extra.rs, licenses/*}` | GE1 | FFI: committed bindings, links the archive with feature `link`, license texts |
| `.github/workflows/ci.yml` (`ghostty` job) | GE1 | macOS feature job; extended by GE9 |
| `crates/term/src/engine/mod.rs` | GE2 | `TermEngine`, `EngineKind`, `Raw` row copy type, factories |
| `crates/term/src/engine/alacritty.rs` | GE2 | `AlacrittyEngine` (Term + Processor + scrolled counter) |
| `crates/term/src/engine/conformance.rs` | GE2 | `engine_conformance!` macro: the same tests per engine |
| `crates/term/src/engine/ghostty/mod.rs` | GE3 | `GhosttyEngine` handle, options, callbacks → `EventProxy`, write, resize, sync hold, modes, cursor |
| `crates/term/src/engine/ghostty/render.rs` | GE5 | `snapshot()` through render state |
| `crates/term/src/engine/ghostty/history.rs` | GE6 | Viewport scroll, history size, `rows_scrolled` pin, `row()`/`wraps()` |
| `crates/term/src/engine/ghostty/state.rs` | GE7 | Snapshot encode and decode with budget |
| `crates/term/src/{session/mod.rs, session/unix.rs, port.rs, search.rs, screen.rs, lib.rs}` | GE4 | Sessions over `Box<dyn TermEngine>` |
| `crates/term/src/state.rs` | GE7 | Envelope v2, legacy v1, engine dispatch |
| `crates/proto/src/msg.rs`, `crates/daemon/src/handoff.rs`, tests | GE8 | Handoff 4 with the v3 path |
| `crates/term/src/lib.rs` (`engine_for_new_sessions`), daemon spawn log | GE9 | A/B selection |
| `scripts/bundle.sh`, `scripts/tests/bundle-test.sh`, `crates/daemon/Cargo.toml` | GE11 | Flip, feature build, notices |

## Shared names (every task uses exactly these)

```rust
// crates/term/src/engine/mod.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EngineKind { Alacritty, Ghostty }
impl EngineKind {
    pub fn tag(self) -> &'static str;          // "alacritty_terminal 0.26.0" | "libghostty-vt 1.0.2 snapshot v1"
    pub fn available(self) -> bool;            // Ghostty: cfg(all(feature="ghostty", target_os="macos"))
}

/// One cell's characters for search (moved from search.rs, now pub(crate)).
pub(crate) struct Raw { pub c: char, pub line: i32, pub col: u16, pub width: u16, pub first: bool }

pub(crate) trait TermEngine: Send {
    fn kind(&self) -> EngineKind;
    fn write(&mut self, bytes: &[u8]);                 // parse; keeps rows_scrolled current
    fn sync_deadline(&self) -> Option<Instant>;        // DEC 2026 hold active → its deadline
    fn end_sync(&mut self);                            // deadline passed: release the hold
    fn resize(&mut self, size: Size);                  // size is already normalized
    fn size(&self) -> Size;
    fn snapshot(&self) -> Screen;
    fn alt_screen(&self) -> bool;                      // cheap alt-screen check (P3 search::viewport); Ghostty: DATA_ACTIVE_SCREEN
    fn cursor_line(&self) -> i32;                      // live-relative row of the cursor (P3 prompt marks)
    fn history_size(&self) -> usize;
    fn display_offset(&self) -> usize;
    fn scroll_display(&mut self, delta: i32);          // + = up into history
    fn scroll_to(&mut self, line: i32);                // was search::scroll_term_to
    fn rows_scrolled(&self) -> u64;                    // D3
    fn scroll_epoch(&self) -> u64;                     // bumped when rows moved by an uncounted amount (P3 Viewport::lost); alacritty: ScrollCount::lost, Ghostty: GE6 bumps on pin loss
    fn wraps(&self, line: i32) -> bool;                // row `line` continues on the next row
    fn row(&self, line: i32, out: &mut Vec<Raw>);      // append the row's cells, spacers skipped
    fn export_within(&mut self, title: Option<&str>, budget: Option<usize>) -> anyhow::Result<(Vec<u8>, bool)>; // inner bytes, not the envelope
    fn export_whole(&mut self, title: Option<&str>, cap: usize) -> anyhow::Result<Option<Vec<u8>>>;
}

pub(crate) fn new_engine(kind: EngineKind, size: Size, sink: EventProxy) -> anyhow::Result<Box<dyn TermEngine>>;
// crates/term/src/state.rs (GE7)
pub(crate) fn import(bytes: &[u8], sink: EventProxy) -> anyhow::Result<(Box<dyn TermEngine>, Option<String>)>;
pub fn legacy_v1(envelope: &[u8]) -> Vec<u8>;     // alacritty → inner v1 bytes; ghostty / unknown → empty
pub fn engine_of(state: &[u8]) -> Option<EngineKind>;
// crates/term/src/lib.rs (GE9)
pub fn engine_for_new_sessions() -> EngineKind;   // TWENTY2ND_ENGINE, read once per process
// Session (unix.rs) and PortSession (port.rs)
pub fn engine(&self) -> EngineKind;
```

`EventProxy` keeps its name and gains `pub(crate) fn bell(&self)`, `fn set_title(&self, Option<String>)` (`None` = reset) and `fn pty_write(&self, Vec<u8>)`. Its alacritty `EventListener` impl and the Ghostty callbacks both call them.

---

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

### Task GE2: `TermEngine` trait and `AlacrittyEngine` (M)

**Files:**
- Create: `crates/term/src/engine/{mod.rs, alacritty.rs, conformance.rs}`
- Modify: `crates/term/src/lib.rs` (`mod engine;` only), `crates/term/src/session/mod.rs` (**only** the `EventProxy` methods `bell`/`set_title`/`pty_write`, with the `EventListener` impl calling them; nothing else, to stay clear of Rex P3)

**Interfaces:**
- Produces: everything in "Shared names" except `state::*` and `engine_for_new_sessions`. `AlacrittyEngine::new(size: Size, sink: EventProxy) -> AlacrittyEngine` and `AlacrittyEngine::from_term(term: Term<EventProxy>, history_rows: u64) -> AlacrittyEngine` (used by GE7's import). It owns `Term<EventProxy>`, `Processor<StdSyncHandler>` and the scrolled counter (D3). `write` feeds pieces of `scrollback_lines().clamp(64, 4096)` through the moved `advance_counted` logic.
- The moved helpers (`advance_counted`, `count_scrolled`, `top_row`, `rows_scrolled`, `scroll_term_to`, `screen::snapshot`, `copy_chunk`'s per-row loop) are **called from** `engine/alacritty.rs` here. They are moved out of `search.rs` and `screen.rs` in GE4, so this task does not edit files P3 touches. Mark the engine with `#[allow(dead_code)]` until GE4 wires it.
- `engine_conformance!($name:ident, $make:expr)`, where `$make: fn(Size) -> Box<dyn TermEngine>`, expands to a `mod $name` of tests. Every engine runs all of them:
  - `write_then_snapshot_text_and_cursor`
  - `wide_cjk_has_spacer`
  - `sgr_colours_resolve` (indexed 1, 208, rgb `#0ac81e`)
  - `alt_screen_toggles_and_restores_primary`
  - `bracketed_paste_and_app_cursor_modes`
  - `rows_scrolled_counts_lines` (write `"line {i}\r\n"` for i in 0..100 on 10 rows → `rows_scrolled() == 91`)
  - `alt_screen_rows_not_counted`
  - `scroll_display_and_offset`
  - `scroll_to_centres_off_screen_line`
  - `wraps_and_row_skip_spacers`
  - `resize_reflows_and_keeps_cursor_on_text`
  - `title_bell_and_replies_reach_sink` (OSC 2, BEL, `CSI 6n` → `"\x1b[1;1R"`-style reply in the `ReplyQueue`)
  - `sync_hold_sets_deadline_and_end_sync_releases`

- [ ] **Step 1:** Write `conformance.rs` and instantiate `engine_conformance!(alacritty, |s| Box::new(AlacrittyEngine::new(s, test_sink())))`.
- [ ] **Step 2:** `cargo test -p twenty2nd-term engine::` → FAIL (no engine).
- [ ] **Step 3:** Implement `engine/mod.rs` and `engine/alacritty.rs` against "Shared names".
- [ ] **Step 4:** `cargo test -p twenty2nd-term engine::` → PASS. All other term tests stay green.
- [ ] **Step 5:** Main Gate, then commit `term: TermEngine trait and alacritty backend (not yet wired)`.

### Task GE3: `GhosttyEngine` core (M)

**Files:**
- Create: `crates/term/src/engine/ghostty/mod.rs` (with stub `render.rs`, `history.rs` and `state.rs` that `todo!()` behind `#[cfg(...)]`, so GE5, GE6 and GE7 fill bodies only)
- Modify: `crates/term/Cargo.toml`: `[features] ghostty = ["dep:twenty2nd-ghostty-vt-sys", "twenty2nd-ghostty-vt-sys/link"]` and `[target.'cfg(target_os = "macos")'.dependencies] twenty2nd-ghostty-vt-sys = { path = "../ghostty-vt-sys", optional = true }`. Also `engine/mod.rs` (the `Ghostty` arm of `new_engine`; `available()`), `.github/workflows/ci.yml` (the `ghostty` job runs Ghostty Gate lines 1–2), `crates/ghostty-vt-sys/src/extra.rs` (appends).

**Interfaces:**
- Consumes: GE1 sys crate; GE2 trait, `EventProxy` methods, `engine_conformance!`.
- Produces: `GhosttyEngine::new(size: Size, sink: EventProxy) -> anyhow::Result<GhosttyEngine>`, `GhosttyEngine::raw(&self) -> GhosttyTerminal` (for the submodules), and `impl TermEngine` with `write`, `sync_deadline`, `end_sync`, `resize`, `size`, `cursor_line`, `kind` implemented here. The rest delegate to the submodule stubs.
- Options at creation: those in Global Constraints. Callbacks: `OPT_BELL` → `sink.bell()`, `OPT_TITLE_CHANGED` + `DATA_TITLE` → `sink.set_title`, `OPT_WRITE_PTY` → `sink.pty_write`, `OPT_RENDER_HOLD` → records the hold start. Deadline = start + 150 ms (alacritty's `SYNC_UPDATE_TIMEOUT`), and `end_sync` turns DEC mode 2026 off through the mode-set API. The OSC callbacks in D2 stay unset.
- Resize: `ghostty_terminal_resize(cols, rows, 0, 0)`; the cell pixel size is unknown to the daemon, and 0 is documented as unknown. If the header says otherwise, use 1 and note it in the report.

- [ ] **Step 1:** Instantiate `engine_conformance!(ghostty, …)` under the cfg. Add `#[ignore = "GE5"]` / `"GE6"` to the conformance tests that need snapshot or history (listed in the report), and add `callbacks_never_reenter` (a bell inside a long write queues and does not deadlock) and `drop_frees_after_callbacks` (create and drop 1000 terminals with callbacks; no leak per `ghostty_terminal_*` alloc counters if exposed, otherwise none of the 1000 drops crashes).
- [ ] **Step 2:** Ghostty Gate line 2 → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Ghostty Gate lines 1–2 → PASS. Main Gate → PASS, which shows the feature-off build is unchanged.
- [ ] **Step 5:** Commit `term: libghostty-vt engine core behind the ghostty feature (macOS)`.

### Task GE4: Sessions, search and port over `Box<dyn TermEngine>` (L)

**Starts after Rex-adopt P3 is merged into gpui-port** (both edit `session/{mod.rs,unix.rs}` and `search.rs`).

**Files:**
- Modify: `crates/term/src/session/mod.rs` (`Parts.term: Arc<Mutex<Box<dyn TermEngine>>>`; the `Parts::new` closure returns `(Box<dyn TermEngine>, Option<String>)`; `parse_loop_with(chunks, term, wakeup, scan)` without `scrolled`; `Scan::apply(&mut self, event, engine: &dyn TermEngine)`; while `sync_deadline().is_some()` after a chunk, the wakeup is skipped and runs after `end_sync`)
- Modify: `crates/term/src/session/unix.rs`, `crates/term/src/port.rs` (drop `scrolled: Arc<AtomicU64>`; `scrolled_rows()`, `screen_counted()`, `scroll_to(line, base)` and `history_size()` read the engine under the lock; `engine()` accessor; spawn uses `new_engine(EngineKind::Alacritty, …)`, which GE9 changes)
- Modify: `crates/term/src/search.rs` (`copy_chunk` over `wraps`/`row`; `search_term_until(&Mutex<Box<dyn TermEngine>>, query, opts, cancelled)` with the base from `rows_scrolled()`; the alacritty-only helpers move to `engine/alacritty.rs`)
- Modify: `crates/term/src/screen.rs` (`snapshot` moves to `engine/alacritty.rs`; `palette`, `default_color` and the types stay)
- Modify: `crates/term/src/state.rs` (`export_*` and `import` keep their v1 bodies but take or return the alacritty engine; GE7 adds the envelope)
- Modify: the P3 code that reads the cursor line or the scrolled count now uses `engine.cursor_line()` / `engine.rows_scrolled()`.

**Interfaces:**
- Consumes: GE2.
- Produces: the session-level API is unchanged, plus `Session::engine()` and `PortSession::engine()`. Internally there are no `alacritty_terminal` imports outside `engine/alacritty.rs` and `state.rs` (grep check in Step 4).

- [ ] **Step 1: Write the failing test** `parse_loop_counts_scrolled_through_engine` (session/mod.rs tests: `run_loop` with `"l{i}\r\n"` for i in 0..200 on 24 rows; `rows_scrolled()` on the parts' engine == 177). Keep all existing tests and change only their construction lines.
- [ ] **Step 2:** `cargo test -p twenty2nd-term` → FAIL (does not compile until the refactor is done; that is the red).
- [ ] **Step 3:** Refactor.
- [ ] **Step 4:** `cargo test -p twenty2nd-term` → PASS with the same test count as before plus 1. `grep -rn alacritty_terminal crates/term/src | grep -v 'engine/alacritty.rs\|state.rs'` → empty, except comments.
- [ ] **Step 5:** Main Gate (including the Windows clippy line, because `port.rs` changed), app-gpui gate (term's public API grew), then commit `term: sessions, search and port run on TermEngine; rows-scrolled count owned by the engine`.

### Task GE5: Ghostty `snapshot()` via render state (M)

**Files:** Fill `crates/term/src/engine/ghostty/render.rs`. Modify `crates/ghostty-vt-sys/src/extra.rs` if needed.

**Interfaces:**
- Consumes: GE3 `GhosttyEngine::raw()`.
- Produces: `pub(super) fn snapshot(t: &GhosttyEngine) -> Screen`. It uses one render-state update plus the row and cell iterators, never one FFI call per cell through grid refs. The mapping (spike section 2):
  - blank cell → `' '`
  - grapheme tail → `zerowidth`
  - `CELL_DATA_WIDE` `WIDE`/`SPACER_TAIL`/`SPACER_HEAD` → `wide`/`wide_spacer`/`wide_spacer`
  - `ROW_DATA_WRAP` → `wrapped`
  - style colour tag `NONE`/`PALETTE`/`RGB` → resolved through `DATA_COLOR_*` so OSC 4/10/11 overrides apply
  - `FAINT` → `dim`, `INVISIBLE` → `hidden`, any underline style → `underline`
  - cursor from `DATA_CURSOR_*`, hidden when scrolled out (as alacritty)
  - `app_cursor`, `alt_screen`, `bracketed_paste` from `DATA_MODE`/`DATA_ACTIVE_SCREEN`
  - `display_offset` from `DATA_SCROLLBAR`
- [ ] **Step 1:** Un-ignore GE5's conformance tests. Add `snapshot_matches_alacritty_on_corpus`: the spike demo inputs (CJK, ZWJ with 2027 off, SGR, alt screen on and off, OSC 8 link, combining marks, 120x40 log lines) fed to both engines, with `Screen` equal field by field. Add `mode_2027_cluster_is_one_wide_cell` (Review Focus 5) and `snapshot_120x80_is_fast` (debug build: under 20 ms per snapshot; record the release number in the report).
- [ ] **Step 2:** Ghostty Gate → FAIL. **Step 3:** Implement. **Step 4:** Ghostty Gate → PASS.
- [ ] **Step 5:** Commit `term: ghostty snapshot through render state, matching alacritty on the corpus`.

### Task GE6: Ghostty history, rows-scrolled pin, search rows (M)

**Files:** Fill `crates/term/src/engine/ghostty/history.rs`.

**Interfaces:**
- Consumes: GE3, GE4 (`row`/`wraps` contract as search uses it).
- Produces: `history_size` (`DATA_SCROLLBACK_ROWS`), `display_offset`, `scroll_display` (`ghostty_terminal_scroll_viewport` delta), `scroll_to` (same centring rule as alacritty's), `rows_scrolled` (D3: tracked pin per write piece, plus the fallback), `wraps`, `row`. `GhosttyEngine::write` from GE3 is changed here to go through `history::write_counted(&mut self, bytes)`.
- [ ] **Step 1:** Un-ignore GE6's conformance tests. Add:
  - `rows_scrolled_counts_past_full_history` (scrollback 64, 10,000 lines: count == the exact line arithmetic even though history holds about 64 rows rounded to pages)
  - `rows_scrolled_with_zero_scrollback` (Review Focus 3; `TWENTY2ND_SCROLLBACK_LINES=0` in a child-process test, as P3 does)
  - `rows_scrolled_ignores_reverse_index_and_csi_3j`
  - `search_finds_text_after_cluster` (Review Focus 5)
  - Run `search.rs`'s existing tests on Ghostty too: give them an engine parameter, or wrap them in a second conformance-style macro `search_conformance!`. `caps_results_and_is_fast_on_big_history` must pass on both.
- [ ] **Step 2:** Ghostty Gate → FAIL. **Step 3:** Implement. **Step 4:** Ghostty Gate → PASS, Main Gate → PASS.
- [ ] **Step 5:** Commit `term: ghostty history and rows-scrolled count via a tracked grid ref`.

### Task GE7: State v2: engine-tagged envelope, Ghostty snapshot export and import (M)

**Files:** Modify `crates/term/src/state.rs`, `crates/term/src/session/unix.rs` (`adopt_with`: blank fallback on the tagged engine when available, else alacritty), `crates/term/tests/handoff.rs`. Fill `crates/term/src/engine/ghostty/state.rs`.

**Interfaces:**
- Consumes: GE3–GE6.
- Produces: `STATE_VERSION = 2`. `export_*` wrap the engine's inner bytes as `Envelope { version: 2, engine: kind.tag().to_owned(), bytes }`. Budgets apply to the envelope size: MAX_STATE_BYTES and MAX_ROLLBACK_STATE_BYTES are unchanged. Also `import`, `legacy_v1` and `engine_of` (Shared names).
- `import` reads the first `u32`. `1` means a v1 alacritty payload (today's checks). `2` means the envelope: a tag equal to an *available* engine's `tag()` dispatches to it, and any other tag fails with `"terminal state from {tag}, this build runs {available tags}"`.
- Ghostty inner bytes: `ghostty_snapshot_encode*` plus title. The budget trims history oldest first: re-encode with fewer history rows if the API allows it, otherwise restore into a scratch terminal with a smaller `SCROLLBACK_MAX_LINES` and encode that (choose by reading `snapshot.h`, and say which in the report). The import path validates sizes against `MAX_COLS`/`MAX_CELLS` before allocating.
- [ ] **Step 1: Failing tests.**
  - `envelope_round_trip_alacritty` (bytes inside == v1 payload)
  - `v1_bytes_still_import`
  - `legacy_v1_unwraps_alacritty_and_blanks_ghostty`
  - `ghostty_state_without_ghostty_starts_blank` (Review Focus 2; default features, forged ghostty envelope → `Err` naming the tag; and in `tests/handoff.rs` `Session::adopt` keeps the child with `state_restore_error()` set)
  - ghostty-cfg only: `ghostty_alt_screen_round_trip` (Review Focus 4), `ghostty_state_fits_budget`, `ghostty_version_mismatch_rejected` (tag `"libghostty-vt 1.0.1 snapshot v1"`), `adopted_session_keeps_engine`
  - Update `header_names_the_alacritty_version_in_cargo_lock` to the new layout offset.
- [ ] **Step 2:** Main Gate and Ghostty Gate → FAIL. **Step 3:** Implement. **Step 4:** both → PASS.
- [ ] **Step 5:** Commit `term: state v2 envelope tagged by engine; ghostty snapshot handoff`.

### Task GE8: Handoff 4 with the v3 path (M)

**Files:** Modify `crates/proto/src/msg.rs` (`HANDOFF_VERSION = 4`, history line `4: frozen state is the engine-tagged envelope (state v2); a v4 daemon also serves and takes v3`), `crates/proto/tests/proto.rs` (the asserts at 580 and 734 go from 3 to 4), `crates/daemon/src/handoff.rs`, `crates/daemon/tests/handoff.rs`, and the `HANDOFF_VERSION` comment in `crates/daemon/src/hook.rs:19`.

**Interfaces:**
- Consumes: GE7 `legacy_v1`.
- Produces: `pub const ACCEPTED_HANDOFF: [u32; 2] = [3, 4];` in `handoff.rs`.
- `serve_takeover`: refuse unless the version is in `ACCEPTED_HANDOFF`. `Begin.handoff_version` echoes the peer's version. For 3, each `Session.state = legacy_v1(&f.state)`. For 4, the too-large fallback sends an empty envelope with the session's engine tag (not empty bytes), so the engine is kept.
- `take_over`: send 4, and retry once with 3 per D5.
- Test-only env `TWENTY2ND_ADVERTISE_HANDOFF=3` makes a daemon behave as v3 on both sides (refuse 4 with the v3 text, emit v1 state), like the existing `TWENTY2ND_ADVERTISE_PROTOCOL`.
- [ ] **Step 1: Failing tests** (`crates/daemon/tests/handoff.rs`):
  - `takeover_from_v3_daemon_keeps_screens` (Review Focus 1: old daemon with `TWENTY2ND_ADVERTISE_HANDOFF=3`, a session that printed a marker, takeover by the normal daemon, the marker on screen, child pid unchanged)
  - `v3_new_daemon_takes_over_from_v4` (the reverse: alacritty screen kept)
  - `takeover_refused_on_unknown_version` updated to version 5
  - ghostty-cfg: `mixed_engine_sessions_survive_takeover` (one alacritty and one ghostty session, each keeps its engine and screen) and `ghostty_session_to_v3_daemon_comes_back_blank_and_alive`
- [ ] **Step 2:** `cargo test -p twenty2nd-daemon --test handoff` and `-p twenty2nd-proto` → FAIL. **Step 3:** Implement.
- [ ] **Step 4:** Main Gate, Ghostty Gate, and `upgrade_across_protocol_versions_keeps_sessions` still green.
- [ ] **Step 5:** Commit `daemon: handoff 4 (engine-tagged state); still serves and takes v3`.

### Task GE9: A/B engine selection per new session (S)

**Files:** Modify `crates/term/src/lib.rs`, `crates/term/src/session/unix.rs` (spawn), `crates/term/src/port.rs` (always alacritty), the daemon spawn site in `crates/daemon/src/registry.rs` (one log line only), `.github/workflows/ci.yml` (Ghostty Gate line 3).

**Interfaces:**
- Produces: `engine_for_new_sessions()`. It reads `TWENTY2ND_ENGINE` once per process: `alacritty` or `ghostty`, case-insensitive and trimmed. An unknown value or an unavailable engine falls back to the platform default and logs once to stderr `"22nd: engine {v} unavailable, using {default}"`. The platform default is `Alacritty` until GE11. Spawn logs `"spawn id={id} program={program} engine={kind.tag()}"` (GE9 kept the existing `spawn id=` prefix that `scripts/measure-rss.sh` and `probe-lib.sh` grep for). Adopted sessions never consult it.
- [ ] **Step 1: Failing tests:** `engine_env_parsing` (pure fn `parse_engine(Option<&str>, available: impl Fn(EngineKind)->bool, default) -> EngineKind` with cases `None`, `"ghostty"`, `" Alacritty "`, `"foo"`, and `"ghostty"` when unavailable) and `spawned_session_reports_engine`.
- [ ] **Step 2–4:** red, implement, green. Then Ghostty Gate line 3: the whole `tests/session.rs`, `tests/contract.rs`, `tests/api_parity.rs` and the daemon tests pass with `TWENTY2ND_ENGINE=ghostty`. Fix only test construction that assumed alacritty. Engine bugs found here go to the owning GE task's files, and the report says so.
- [ ] **Step 5:** Commit `term: TWENTY2ND_ENGINE picks the engine of new sessions`.

### Task GE10: Replies and OSC conformance on Ghostty (S)

**Files:** Create `crates/term/src/engine/replies_tests.rs` (cfg ghostty, test-only). Modify `engine/ghostty/mod.rs` only to set reply options.

**Interfaces:**
- Consumes: GE4 `parse_loop_with` with `OscTracking`, GE9.
- Produces: none (tests, plus option values). Replies to DA1, DA2, DSR 5/6, DECRQM `?2026`/`?2004`, XTVERSION, and OSC 10/11/4 colour queries on Ghostty equal alacritty's for the same input. Where alacritty sends nothing (e.g. XTVERSION), Ghostty must send nothing too or `"\x1bP>|22nd\x1b\\"`: decide by what alacritty does, set `OPT_XTVERSION`/`OPT_DEVICE_ATTRIBUTES` to match, and list each remaining difference with a reason in the test.
- [ ] **Step 1: Failing tests:**
  - `osc7501_query_gets_one_reply_on_ghostty` (exactly one `QUERY_REPLY` in the writer queue)
  - `osc_events_identical_across_engines` (`program.rs` and `osc.rs` corpus through both engines' parse loops: the same `Tracked` state and the same records)
  - `query_replies_match_alacritty`
- [ ] **Step 2–4:** red, implement, green (Ghostty Gate).
- [ ] **Step 5:** Commit `term: ghostty replies and OSC handling match alacritty; our scanner stays the only OSC reader`.

### Task GE11: Flip the macOS default; bundle and notices (S)

**Files:** Modify `crates/term/src/lib.rs` (platform default: `Ghostty` when `EngineKind::Ghostty.available()`, else `Alacritty`), `crates/daemon/Cargo.toml` (`[features] ghostty = ["twenty2nd-term/ghostty"]`), `scripts/bundle.sh` (build `22nd-daemon` with `--features ghostty`; require the prefix and point to the script; copy `$P/share/licenses/*` and `crates/ghostty-vt-sys/licenses/*` to `Resources/licenses/` as `LICENSE-libghostty-vt.txt` plus one file per bundled dependency), `scripts/tests/bundle-test.sh` (licence files present; `otool -L 22nd-daemon` shows no `libghostty`, because it is static), `.github/workflows/ci.yml` (the `check` job's `bundle-test.sh` needs the prefix: restore the same cache there, or move the bundle test into the `ghostty` job; choose the cheaper and say which), and `docs/research/2026-12-07-ghostty-vt-spike.md` (a one-paragraph "Shipped as" note naming D1–D5).

**Interfaces:** Consumes everything above. Produces the release behaviour: new macOS sessions run Ghostty, `TWENTY2ND_ENGINE=alacritty` gets the fallback, and Windows is unchanged.
- [ ] **Step 1: Failing tests:** `default_engine_is_ghostty_when_built_with_it` (cfg ghostty) and `default_engine_is_alacritty_without_feature` (default features). The bundle-test additions.
- [ ] **Step 2–4:** red, implement, green: Main Gate, Ghostty Gate (all three lines), `scripts/tests/bundle-test.sh` with the prefix present, and `cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D warnings` (Windows never sees the sys crate).
- [ ] **Step 5:** Commit `macOS: new sessions default to libghostty-vt; alacritty stays the fallback; notices bundled`.
- Owner hand checks (in the report): run the bundle and open vim, htop, `claude`, a CJK and emoji file and `ls --color`; take over the daemon from the previous release; check RSS per terminal against `scripts/measure-rss.sh`.

---

## Batches (for the controller)

| Batch | Tasks (one worktree each, off gpui-port) | Needs merged | Merge order |
|---|---|---|---|
| 1 | GE1, GE2 | — (does not touch Rex batch 3 files) | GE1 → GE2 |
| 2 | GE3, GE4 | GE3: GE1, GE2. GE4: GE2 **and Rex-adopt P3** | GE3 → GE4 |
| 3 | GE5, GE6, GE7 | GE3. GE6 and GE7 also GE4 | GE5 → GE6 → GE7 |
| 4 | GE8, GE9, GE10 | GE8: GE7. GE9: GE4–GE7. GE10: GE4, GE5 (GE9 for its last test) | GE9 → GE10 → GE8 |
| 5 | GE11 (after the owner's A/B with `TWENTY2ND_ENGINE=ghostty`) | all | — |

- **Max parallelism:** 2, 2, 3, 3, 1. Only GE1 runs the Zig build. Later worktrees reuse the one prefix at `~/.cache/22nd-ghostty/vt-1.0.2` (read only) and the shared main target.
- **Rex-adopt overlap:** GE2 edits only `EventProxy` in `session/mod.rs`. Every other session, search or port edit waits for GE4, which waits for P3. If P3 slips, GE3 still proceeds (it touches only `engine/ghostty/` and `Cargo.toml`). GE8 touches `msg.rs` (`HANDOFF_VERSION` only, which is not a Rex A1 append point) and `handoff.rs`, which no Rex task edits. GE9's single log line in `registry.rs` keeps the union on merge with S7, R4 and P4.
- **Within-batch dependencies are on signatures:** GE5, GE6 and GE7 fill GE3's stubs and own disjoint files. GE10 codes against GE9's `engine_for_new_sessions` signature and runs its last test after GE9 merges.

## Self-review

- **Spec coverage.**
  - Spike tasks: #1 → GE1; #2 → GE1, GE3, GE9; #3 → GE2, GE4; #4 → GE3; #5 → GE5; #6 → GE6; #7 → GE6; #8 → GE7; #9 → GE8; #11 → GE9; #12 → replaced by D2 + GE10; #14 (flip) → GE11.
  - #10 and #13 are out per the owner decisions, and alacritty's removal is dropped.
  - Requirements: HANDOFF 4 + v3 → D5 + GE8; Zig pin and checksums → D1 + GE1; offline tests and disk → D1 + Global Constraints; our own bindings → GE1; OSC → D2 + GE10; `scrolled` → D3 + GE2/GE6; MIT notice → GE1 + GE11; CI → GE1/GE3/GE9; gate lines → Global Constraints.
- **Type consistency.** `TermEngine`, `EngineKind::tag`, `Raw`, `new_engine`, `state::import`/`legacy_v1`/`engine_of`, `engine_for_new_sessions` and `Session::engine` are defined once in Shared names and used with those names in GE2–GE11. `Scan::apply(&mut self, event, &dyn TermEngine)` replaces the `(&Term, &AtomicU64)` form everywhere in GE4.
- **Proportion.** 11 tasks, with signatures and test names only. Bodies are left to the implementers, except where the spike pins a value (options, tags, paths, versions).
