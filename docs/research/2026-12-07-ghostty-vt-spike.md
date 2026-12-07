# Spike: moving crates/term from alacritty_terminal to libghostty-vt

Date: 2026-12-07 · Branch: `rx-ghostty-spike` · Spike crate: `spikes/ghostty-vt/` (not a workspace member)

## Verdict: GO, behind a feature flag, with two conditions

libghostty-vt is ready to carry 22nd's terminal core. It has a stable C ABI since 1.0.0. It covers everything
`crates/term` takes from alacritty_terminal. It also implements our own OSC protocols natively (OSC 7501 follows
the same Rex spec that `program.rs` follows). In this spike it parsed mixed output 2.4x faster, and its
scrollback used about 3.4x less memory.

It is not a drop-in swap. Two things must be settled before the default flips:

1. **Windows links the DLL, not the static library.** The static archive failed to link with MinGW in this
   spike. Ghostty's docs say MSVC `link.exe` rejects it, and Zig cannot build the MSVC-ABI archive without the
   Windows SDK headers. The `.exe` that links `ghostty-vt.dll` built fine, so the Windows zip must ship
   `ghostty-vt.dll` next to `22nd.exe`.
2. **The handoff needs a versioned, per-engine state payload** (`STATE_VERSION` 2, `HANDOFF_VERSION` 4).
   Ghostty's snapshot bytes are explicitly **outside** the ABI promise. The rule is the same one `state.rs`
   already applies to alacritty: pin the version and reject a mismatch. A session keeps the engine it was
   adopted with.

The recommended path is a `TermEngine` trait with an alacritty backend and a ghostty backend behind the
`ghostty` cargo feature. Then run an A/B per new session, then flip the default. That is about 14 tasks
(see "Task breakdown").

### Top facts

- **Version:** libghostty-vt **1.0.2** (tag `vt-1.0.2`, 2026-11-24). The C ABI has been stable since **1.0.0**
  (2026-11-06).
- **Toolchain:** It needs **Zig 0.17.x exactly**, because the minor version must match.
- **OSC support:** OSC 7, 133, 9, 777, 9;4 and **7501** each arrive through their own callback. Unknown OSCs
  (any other number) are passed through.
- **Measured** (M4, release build):
  - Parse: **446 MiB/s vs 186 MiB/s** for alacritty 0.26 on 50 MiB of mixed output.
  - Scrollback: **10.3 MiB vs 35.3 MiB per 10k lines** at 120 columns.
  - `ghostty_terminal_compress` brings the library's resident scrollback down to **0.6 MiB**. The process RSS
    did not shrink, though.
- **Build cost:**
  - `libghostty-vt.a` is 12.5 MB (arm64 archive). The dylib is 2.2 MB.
  - A clean `zig build` takes **124 s** (about 47 s once Zig's build runner is cached).
  - The release spike binary, holding both engines, is 2.0 MB.

### Shipped as (plan `docs/superpowers/plans/2026-12-07-ghostty-engine.md`, GE1–GE11)

Since GE11, libghostty-vt 1.0.2 is the default engine for new sessions on macOS, behind the `TermEngine` seam. This
is pending the Mac gate run: GE5–GE11 were written on Windows and cross-checked only. Only a daemon built with the
`ghostty` feature runs Ghostty. That is the bundled `22nd-daemon`, plus the dev scripts that build it the same way.
In-process sessions (the no-daemon fallback), Windows and default builds stay on alacritty, and
`TWENTY2ND_ENGINE=alacritty` picks the alacritty fallback in the bundle too. Windows keeps alacritty, so its DLL
question (condition 1) is out of scope. The plan's decisions shipped as follows. **D1:**
`scripts/ghostty/build-libghostty-vt.sh`, run once per machine, downloads the pinned Zig and libghostty-vt
tarballs. It checks each against the SHA-256s in `versions.env`, then builds offline (`--system <deps>`) into a
minimal prefix. `build.rs` only links the static archive from that prefix and never downloads anything. **D2:**
our OSC scanner stays the only OSC reader on both engines, and Ghostty's OSC callbacks stay unset. **D3:**
`ScreenUpdate.scrolled` keeps its wire meaning, and each engine now produces the count (`rows_scrolled`). **D4:**
the flip is a runtime default, not a cargo default. `ghostty` is in no crate's default features. A build with it
(`scripts/bundle.sh` builds `22nd-daemon` with `--features ghostty`) picks Ghostty for new sessions. The bundle
carries Ghostty's MIT notice as `LICENSE-libghostty-vt.txt`, with one licence file per bundled dependency.
**D5:** state bytes are an engine-tagged envelope (state v2). Takeovers speak `HANDOFF_VERSION` 4 and fall back to
3 for the previous release, where a Ghostty session arrives blank with its child alive. A session keeps the engine
it was created or adopted with. Not shipped: the Windows DLL (spike task #10), mode 2027 on by default (#13), and
the removal of alacritty (#14's removal half).

## 1. State of libghostty-vt today

| Item | Finding |
|---|---|
| Repo / path | `github.com/ghostty-org/ghostty`. Zig core is in `src/terminal/`. The C API is implemented in `src/terminal/c/`. |
| Headers | `include/ghostty/vt.h` is the umbrella header. The sub-headers are under `include/ghostty/vt/`: `terminal.h` (126 KB), `screen.h`, `grid_ref.h`, `grid_ref_tracked.h`, `render.h`, `style.h`, `color.h`, `modes.h`, `osc.h`, `sgr.h`, `selection.h`, `search.h`, `snapshot.h`, `formatter.h`, `key/{event,encoder}.h`, `mouse/{event,encoder}.h`, `paste.h`, `focus.h`, `kitty_graphics.h` and others. In all: 36 headers and 215 exported `ghostty_*` symbols. |
| Version / tags | libghostty-vt has its own tags: `vt-1.0.0` (2026-11-06), `vt-1.0.1` (11-11) and `vt-1.0.2` (11-24, signed by Mitchell Hashimoto, commit `573c4a21`). The Ghostty app is separate (`v1.4.0`; main is `1.4.1-dev`). |
| Stability statement | `dist/doxygen/pages/stability.md`: "The C ABI is stable. A program built against one 1.x release keeps working with every later 1.x release. CI checks every change against these rules." Minor releases only add things. **Exception:** "The snapshot byte format is versioned separately from the library and isn't covered by the ABI promise." `guides/snapshots.md` adds: "Snapshot format version 1 is a work in progress and doesn't carry a binary-compatibility guarantee." |
| Distribution | Releases live at `release.files.ghostty.org/libghostty-vt/1.0.2/`: a source tarball, a **deps tarball for offline builds**, docs, Windows x86_64/aarch64 **gnu** zips (DLL + static), a macOS/iOS xcframework, wasm, and `SHA256SUMS` with minisign signatures. There are no Linux prebuilds. |
| Build steps | Release tarball: `zig build -Doptimize=ReleaseFast --system <deps dir> --prefix <out>`. Git checkout: add `-Demit-lib-vt`. The build installs `lib/libghostty-vt.a`, `lib/libghostty-vt.1.0.2.dylib`, headers, pkg-config and CMake files. The static archive needs only libSystem on macOS, and `-DGHOSTTY_STATIC` must be defined. |
| Zig | **0.17** (`minimum_zig_version = "0.17.0"`). The maintainers say: "major and minor versions must match exactly, and any patch version at least as new is accepted". The Zig version is **not** part of their ABI promise, so a future libghostty-vt may require Zig 0.18. |
| Optional features | `-Dvt-features` can leave out search, selection, snapshot, kitty graphics, render state and other parts. A function whose feature is off returns `GHOSTTY_UNSUPPORTED`. |
| Threads | "calls on one handle are never thread-safe … calls across multiple handles are". The library creates no threads, and callbacks run on the calling thread. This matches our `Arc<Mutex<Term>>` design. |
| License | MIT, "Copyright (c) 2024 Mitchell Hashimoto, Ghostty contributors". Its bundled dependencies (simdutf, highway, wuffs, uucode) have their own permissive licenses. Shipping it means adding the notice to our third-party notices. |
| Rex | Public page (superlogical.com/rex): "We're the team behind Ghostty, and Rex is built directly on libghostty." The OSC 7501 spec that `program.rs` implements is Rex's (`superlogical.com/rex/docs/build/program-status`), and libghostty-vt implements the same spec. No Rex binaries were inspected. |

**Rust bindings.** The crates `libghostty-vt` and `libghostty-vt-sys` on crates.io come from `uzaaft/libghostty-rs`.

| Aspect | Finding |
|---|---|
| License | MIT OR Apache-2.0 |
| Latest release | 0.2.2 (2026-09-28): about 229k downloads for the safe crate and 114k for the sys crate |
| Repo activity | 427 stars, last push 2026-12-04. `main` is pinned to vt-1.0.2 (commit `573c4a21`) |
| Maturity | 0.2.2 **predates the 1.0 ABI** and is described as pre-1.0. Handles are `!Send + !Sync` |
| Build behaviour | The sys crate's `build.rs` **git-clones Ghostty and runs Zig at build time**. `GHOSTTY_SOURCE_DIR` and `GHOSTTY_ZIG_SYSTEM_DIR` overrides exist, plus a `pkg-config` feature |

Verdict: it is useful as a reference, and its pre-generated bindings could be used. Don't depend on the safe
crate's API yet. Prefer a small in-tree `-sys` module (committed bindgen output) over a git-cloning
`build.rs`.

## 2. API map: what crates/term uses vs libghostty-vt

The grep is clean: alacritty_terminal appears only in `crates/term/src` (`lib.rs`, `screen.rs`, `state.rs`,
`search.rs`, `port.rs`, `session/mod.rs`, `session/unix.rs`). `crates/daemon`, `crates/proto` and
`crates/client` never touch it, because they see only `twenty2nd_term::{Screen, Cell, Size, ...}`. The two
other hits are comments: `crates/term/tests/session.rs:284` and `crates/core/src/terminal/selection.rs:110`.

| crates/term today (alacritty 0.26) | Where | libghostty-vt 1.0.2 | Status |
|---|---|---|---|
| `Term::new(Config{scrolling_history}, Dims, listener)` | `lib.rs::term_config`, session | `ghostty_terminal_new(alloc, &t, cols, rows)` + `OPT_SCROLLBACK_MAX_LINES` | OK. **Gotcha:** `OPT_SCROLLBACK_MAX_BYTES` defaults to 10,000 bytes (one ~400 KB page) and wins over the line limit, so set it to `SIZE_MAX`. History is trimmed in whole pages: a 5000-line limit kept 4813 lines. |
| `vte::ansi::Processor::advance(&mut term, bytes)` | `parse_loop_with`, `search::advance_counted` | `ghostty_terminal_vt_write` (parser is internal); `ghostty_terminal_vt_write_until` stops at OSC, DCS or APC boundaries | OK |
| `Processor::sync_timeout` / `stop_sync` (DEC 2026) | `parse_loop_with` | `OPT_RENDER_HOLD` callback says when a hold starts and ends. Resize ends it | PARTIAL. The deadline stays ours, as it is today. |
| `EventListener::send_event`: Bell, Title, ResetTitle, PtyWrite, ColorRequest | `session/mod.rs::EventProxy` | `OPT_BELL`, `OPT_TITLE_CHANGED` + `DATA_TITLE`, `OPT_WRITE_PTY`. Colour queries are answered internally from `OPT_COLOR_*` | OK |
| `grid[Line][Column]`: `.c`, `.zerowidth()`, `.fg`, `.bg`, `.flags` | `screen.rs::snapshot`, `search.rs` | Per cell: `ghostty_terminal_grid_ref` → `ghostty_grid_ref_graphemes` / `_cell` / `_style` / `_hyperlink_uri`. In bulk: `ghostty_render_state_*` row and cell iterators | OK. Graphemes are first-class. Use render state for snapshots, because one FFI call per cell costs too much. |
| `Flags::{BOLD, ITALIC, ALL_UNDERLINES, INVERSE, DIM, HIDDEN}` | `screen.rs` | `GhosttyStyle.flags`: BOLD, ITALIC, FAINT, INVERSE, INVISIBLE, plus a 3-bit underline style, strikethrough, overline and blink | OK, and a superset |
| `WIDE_CHAR` / `WIDE_CHAR_SPACER` / `LEADING_WIDE_CHAR_SPACER` | `screen.rs`, `search.rs` | `CELL_DATA_WIDE`: `WIDE` / `SPACER_TAIL` / `SPACER_HEAD` | OK, 1:1 |
| `Flags::WRAPLINE` | `screen.rs`, `search.rs` | `ROW_DATA_WRAP` / `ROW_DATA_WRAP_CONTINUATION` | OK |
| `term.colors()` (OSC 4/10/11 overrides), `NamedColor`, `Color::{Spec, Indexed, Named}` | `screen::resolve` | Style colour tag `NONE` / `PALETTE` / `RGB`. `DATA_COLOR_{PALETTE, FOREGROUND, BACKGROUND}` return effective values; `*_DEFAULT` return ours. `OPT_COLOR_PALETTE` sets our palette | OK. The library resolves overrides itself. |
| `grid.cursor.point`, `TermMode::SHOW_CURSOR` | `screen.rs` | `DATA_CURSOR_X` / `_Y` / `_VISIBLE` / `_PENDING_WRAP`. `DATA_CURSOR_SGR_STYLE` gives the pen | OK |
| `TermMode::{APP_CURSOR, ALT_SCREEN, BRACKETED_PASTE, *MOUSE*, FOCUS_IN_OUT, ALTERNATE_SCROLL, APP_KEYPAD, ORIGIN, INSERT, LINE_WRAP}` | `screen.rs`, `state.rs` `mode_bits` | `DATA_MODE` reads any DEC or ANSI mode; `DATA_ACTIVE_SCREEN`, `DATA_MOUSE_TRACKING`, `DATA_KITTY_KEYBOARD_FLAGS` | OK. Kitty flags are newly reachable. |
| `grid.display_offset()`, `scroll_display(Scroll::Delta)`, `history_size()`, `screen_lines()`, `columns()` | `port.rs`, `session/unix.rs`, `search.rs` | `ghostty_terminal_scroll_viewport`, `DATA_SCROLLBAR` (poll), `DATA_SCROLLBACK_ROWS`, `DATA_TOTAL_ROWS`, `DATA_COLS` / `_ROWS`. Point tags are `ACTIVE`, `VIEWPORT`, `SCREEN` and `HISTORY` | OK |
| **Rows scrolled into history** (`advance_counted` feeds pieces no larger than the scrollback and counts `history_size` deltas; this is `ScreenUpdate.scrolled`, proto 6) | `search.rs`, sessions | There is no counter, and history is trimmed by **page**, so the delta trick stops working once history is full | **GAP**. Redesign it with a tracked grid ref (`ghostty_terminal_grid_ref_track`) pinned to a row and read with `point_from_grid_ref`, or count linefeed scrolls in the scan. |
| `term.resize(Dims)` (reflow) | `session/unix.rs`, `port.rs` | `ghostty_terminal_resize(cols, rows, cell_w_px, cell_h_px)` reflows the primary screen. `OPT_RESIZE_PULL_SCROLLBACK=false` is documented for **ConPTY** | OK, and better on Windows |
| `swap_alt` + `grid().clone()` + `grid_mut()` + serde `Grid<Cell>` (export and import) | `state.rs` (handoff) | `ghostty_snapshot_encode*` plus a decoder. It restores in one shot or page by page, and covers parser continuation, scroll region, palette and kitty state. Today's payload drops the last three. | OK functionally. **The format is outside the ABI promise**, so pin the version as `state.rs` already does for alacritty. |
| OSC 8 hyperlinks (trimmed in `state.rs`) | `state.rs` | `ghostty_grid_ref_hyperlink_uri`, `ROW_DATA_HYPERLINK` | OK |
| Search (our own NFD-folded matcher over copied cells) | `search.rs` | Keep ours and read cells through render state or grid refs. `ghostty_search_*` exists too | OK. Keep ours first. |
| Selection | `crates/core/src/terminal/selection.rs` works on the client's `Screen` | Not affected. `ghostty_terminal_select_*` and gestures are available | n/a |
| Damage tracking | `proto/src/diff.rs` diffs `Screen` rows | Render state `DIRTY_{FALSE, PARTIAL, FULL}` and `ROW_DATA_DIRTY` | BONUS. Skip clean rows before diffing. |
| Key, paste and mouse encoding | Our own `input.rs` (legacy xterm only) | `ghostty_key_encoder_*` (legacy + **kitty**), `ghostty_mouse_encoder_*`, `ghostty_terminal_paste` (bracketed + unsafe-paste check), `ghostty_focus_encode` | BONUS. Encoding happens client-side, so the client would need kitty flags and mouse modes in `Screen`, which is a protocol bump. |
| OSC 7 cwd | `osc.rs::OscScanner` (raw-byte pre-scan) | `OPT_PWD_CHANGED` + `DATA_PWD` (OSC 7, 9 and 1337 CurrentDir) | NATIVE |
| OSC 133 A/B/C/D (+ exit code) | `osc.rs` | `OPT_SEMANTIC_PROMPT` gives kind, exit code, command and error. Also `DATA_CURSOR_AT_PROMPT` and `ROW_DATA_SEMANTIC_PROMPT` | NATIVE. Prompt marks live in the grid, which helps `jump_prompt`. |
| OSC 9 / 777 notifications | `osc.rs` | `OPT_DESKTOP_NOTIFICATION` | NATIVE |
| OSC 9;4 progress | `osc.rs` | `OPT_PROGRESS_REPORT` | NATIVE |
| OSC 7501 program status + `?` reply | `program.rs` (`parse_report`, `QUERY_REPLY`) | `OPT_PROGRAM_STATUS` receives a validated, base64-decoded struct (state, kind, progress, id, app, title, message). The `?` query is answered through `WRITE_PTY` with **byte-identical** `QUERY_REPLY` | NATIVE. The terminal keeps no records, so `program::Records` stays ours. Validation must be cross-checked against the `program.rs` tests. |
| Other custom OSCs | — | `OPT_UNKNOWN_SEQUENCE` + `OPT_UNKNOWN_MAX_BYTES` (off by default) for numbers Ghostty doesn't implement | OK (e.g. OSC 7400 below) |
| `Term` behind `Arc<Mutex<_>>`, used across threads | sessions | A handle is a raw pointer, and one handle at a time is fine | OK. Needs `unsafe impl Send` on the wrapper. |

## 3. Hands-on proof

### Setup

- **Zig:** official tarball `zig-aarch64-macos-0.17.1.tar.xz`, SHA-256 checked against `ziglang.org/download/index.json`,
  extracted to a scratch dir. Brew was not used.
- **libghostty-vt source:** release tarball `libghostty-vt-1.0.2.tar.gz` plus `-deps.tar.gz`, both checked
  against `SHA256SUMS`, built offline with `--system`.
- **Git checkout is a trap:** the build of a Ghostty **git checkout** (main, and vt-1.0.2 with
  `-Demit-lib-vt`) segfaulted in Zig's build runner (`Segmentation fault at address 0xaaaaaaaaaaaaaaaa`),
  even on `zig build --help`, with both Zig 0.17.0 and 0.17.1. The likely cause is resolving the full app's
  dependency set. Use the release tarballs, as Ghostty's `PACKAGING-LIBGHOSTTY.md` recommends.
- **Bindings:** generated by bindgen 0.72 from `vt.h`, using the Command Line Tools' libclang, and linked against
  the static archive. Cast macros such as `GHOSTTY_STYLE_FLAG_BOLD` and `static inline` helpers such as
  `ghostty_mode_new` are not emitted, so the spike re-declares them.
- **macOS link gotcha:** with both `.a` and `.dylib` in `lib/`, `ld` silently picks the dylib even under
  `static=`. `build.rs` therefore links from a directory that holds only the archive.

### Demo output (`ghostty-vt-spike demo`, 24x8, same bytes into both engines)

```
libghostty-vt 1.0.2 vs alacritty_terminal 0.26
row 1 (cjk)       both: "漢" 6F22 wide=1, spacer, "字" 5B57 wide=1, spacer        (identical)
row 2 (zwj)       both: 👨+200D | 👩+200D | 👧 as three wide cells               (identical, mode 2027 off)
row 3 (zwj+2027)  ghostty: [4] "👨‍👩‍👧" cps=1F468+200D+1F469+200D+1F467 wide=1, one spacer
                  alacritty: still three wide cells (it has no grapheme clustering)
row 4 (sgr)       both: red=idx1 bold, o=idx208, rgb=#0ac81e                    (identical)
cursor: ghostty=(0,6) alacritty=(0,6)
effects (ghostty callbacks):
  OSC 7501 report: state=1(working) kind=0 progress=40 id="" app="cargo" title="" msg="building"
  pty reply: "\e]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\e\\"
  OSC 133: kind=1, 2, 3, 4 exit=Some(0)
  title changes: 1, pwd changes: 1                       (OSC 2, OSC 7)
  unknown OSC passed through: "7400;custom=1"
alt screen on: ghostty screen=1 bracketed_paste=true mouse1000=true sgr1006=true kitty_flags=1
               | alacritty ALT_SCREEN=true BRACKETED_PASTE=true SGR_MOUSE=true
  ghostty |ALT SCREEN..............|
alt screen off: ghostty screen=0; row 0 is back: |plain text..............|
```

(Shortened. The full output is reproduced by the command. In the spike's printout, alacritty shows written
spaces as `.`, because its cells don't tell blank from space.)

Ghostty turns grapheme clustering on per program request, through mode 2027. To make it the default for every
session, use `OPT_MODE_DEFAULT`. The renderer then has to draw a multi-codepoint cluster in one wide cell.
`Screen.Cell.zerowidth` already holds the extra codepoints, so the proto does not change.

### Throughput (`ghostty-vt-spike bench 50`, release, same process, best of 3)

The input is 50 MiB of generated mixed output: log lines, `ls --color` and rustc-style SGR (256-colour and
truecolour), CJK, Vietnamese, ZWJ emoji, progress bars with `\r` + EL, OSC 133/7501 markers and DECSC/CUP
status lines. Both engines ran at 120x40 with a 5000-line scrollback, fed in 64 KiB chunks.

| Engine | Time | Throughput |
|---|---|---|
| libghostty-vt 1.0.2 (ReleaseFast) | 112 ms | **446 MiB/s** |
| alacritty_terminal 0.26 (`--release`) | 269 ms | 186 MiB/s |

Ghostty is **2.4x** faster (three runs gave 2.31x, 2.37x and 2.45x). As a sanity check, both end on the same
last prompt row.

### Memory per scrollback (`ghostty-vt-spike rss ENGINE N`, separate processes, 100-column lines, a third styled)

| Lines | libghostty-vt RSS growth | alacritty RSS growth | Ghostty after `compress(FULL)` (library accounting) |
|---|---|---|---|
| 10,000 | **10.3 MiB** (26 pages) | 35.3 MiB | 0.6 MiB resident + 0.19 MiB compressed |
| 100,000 | **99.2 MiB** | 321.3 MiB | 2.3 MiB resident + 1.9 MiB compressed |

Compression works well on paper. However, process RSS measured by `ps` did not drop right after the
compress call, so whether memory goes back to the OS needs a follow-up with the Ghostty allocator settings.
Even without compression, 22nd's default of 5000 lines drops from about 18 MiB to about 5 MiB per terminal.

## 4. Build impact

| | Measured |
|---|---|
| `libghostty-vt.a` (arm64, ReleaseFast) | 12.5 MB archive. The `.dylib` is 2.2 MB, which roughly bounds the linked code. The release spike binary with **both** engines is 2.0 MB. |
| Clean `zig build` (M4, 10 cores) | **124 s** wall / 117 s user, mostly serial. 47 s once the build runner is cached. Rebuilds are skipped while the inputs are unchanged. Disk use: caches peaked at about 0.5 GB, plus 0.42 GB for Zig itself. |
| Rust side | The spike's `build.rs` runs bindgen, which needs libclang. A production `-sys` module should commit the generated bindings, adding about 0 s and needing no libclang. |
| Windows **x86_64-windows-gnu** | Zig cross-builds it: `ghostty-vt.dll` (2.6 MB), `ghostty-vt.lib` (import library) and `ghostty-vt-static.lib` (12.9 MB) in 64 s. **The static archive does not link** with `x86_64-w64-mingw32-gcc`: there are undefined `___chkstk_ms` references from Zig's compiler_rt weak externals, "relocation truncated to fit". **Linking the DLL works**: the spike `.exe` built, and its imports include `ghostty-vt.dll`. It was not run, because Wine is not installed. |
| Windows **x86_64-windows-msvc** | `zig build -Dtarget=x86_64-windows-msvc` **fails on macOS**: `stdlib.h` and `cstring` are not found, because Zig does not ship MSVC or Windows SDK headers. Ghostty's docs say their gnu static library works with clang, MinGW and Zig, but "not with MSVC's `link.exe`, which rejects some of its symbols and sections. With MSVC, use the DLL." **Conclusion:** the egui Windows build (`x86_64-pc-windows-msvc`, `package-zip.ps1`) links `ghostty-vt.lib` (import library) from the official `ghostty-vt-1.0.2-x86_64-windows-gnu.zip` and ships `ghostty-vt.dll`. The DLL imports only ntdll, kernel32 and the UCRT, so no redistributable is needed. Not verified on a real Windows/MSVC host. |
| CI | **macOS `check` job:** keep the feature off by default, so `cargo check --target x86_64-pc-windows-msvc` never runs a Zig build. A feature-on job needs a step that downloads the pinned Zig 0.17.x tarball and checks its SHA-256, a cache keyed on the libghostty-vt version, and the release and deps tarballs fetched once and checked against `SHA256SUMS` (or minisign). **Windows workflow:** download the pinned Windows zip and verify it; no Zig is needed there. |

## 5. Migration shape

### Engine seam (crates/term only)

```rust
pub(crate) trait TermEngine: Send {
    fn write(&mut self, bytes: &[u8]);                      // parse
    fn resize(&mut self, size: Size);
    fn snapshot(&self) -> Screen;                           // screen.rs today
    fn scroll(&mut self, delta: i32); fn scroll_to(&mut self, line: i32);
    fn history_size(&self) -> usize; fn display_offset(&self) -> usize;
    fn rows_scrolled(&self) -> u64;                         // replaces advance_counted's deltas
    fn copy_rows(&self, range: Range<i32>, out: &mut Vec<Raw>); // search.rs input
    fn export_state(&mut self, title: Option<&str>) -> Vec<u8>;   // state.rs
    fn sync_deadline(&self) -> Option<Instant>; fn end_sync(&mut self);
}
```

`EventProxy` becomes the sink for both engines: the alacritty `EventListener` and the ghostty callbacks feed
the same `TermEvent` and `ReplyQueue`.

### Files that change

| File | Change |
|---|---|
| `crates/term/Cargo.toml` | `ghostty` feature + `twenty2nd-ghostty-vt-sys` (a new in-tree crate with committed bindings and a `build.rs` that links a prebuilt or Zig-built lib) |
| `crates/term/src/engine/{mod,alacritty,ghostty}.rs` | New |
| `crates/term/src/screen.rs` | `snapshot` moves into `engine/alacritty.rs`. The ghostty version uses render state. `palette` stays and is pushed into Ghostty with `OPT_COLOR_PALETTE` |
| `crates/term/src/session/mod.rs` | `EventProxy`, `parse_loop_with`, `Scan::apply(&Term)` → `&dyn TermEngine`. `Processor` sync handling moves behind the trait |
| `crates/term/src/session/unix.rs`, `crates/term/src/port.rs` (Windows) | Every `term.*` call goes through the trait |
| `crates/term/src/search.rs` | `copy_chunk`, `advance_counted`, `count_scrolled`, `scroll_term_to` go through the trait. The matcher stays |
| `crates/term/src/state.rs` | Engine-tagged payload, `STATE_VERSION` 2: `{engine: "alacritty_terminal 0.26.0" \| "libghostty-vt 1.0.2 snapshot v1", bytes}` |
| `crates/term/src/lib.rs` | `term_config` → engine factory. Read `TWENTY2ND_ENGINE` for the A/B |
| `crates/proto/src/msg.rs` | `HANDOFF_VERSION` 3 → **4**, because the frozen state bytes change and the rule in `msg.rs` requires a bump. The new daemon must still accept a v3 takeover (the "release that still reads the old format"), so the `!=` check in `crates/daemon/src/handoff.rs:197` becomes an accept-set. `PROTOCOL_VERSION` **stays 7** in the first phase, because `Screen`/`Cell` don't change. It goes to 8 only if kitty flags or mouse modes are added to `Screen` for client-side key encoding. |
| `crates/daemon/src/handoff.rs` | Accept v3 and v4. A session adopted with an alacritty payload **stays on alacritty** until it exits. Engines are chosen per session, which avoids converting state across engines. |
| CI and Windows packaging | Zig step, cache, `ghostty-vt.dll` in the zip, third-party notice |

### The S2/S6 OSC readers (`osc.rs` OscScanner, `program.rs`)

- **Phase 1 (A/B):** keep them unchanged. They scan raw bytes before the engine, so they don't depend on it.
  Leave Ghostty's `OPT_PROGRAM_STATUS` unset, so Ghostty does **not** also answer `OSC 7501;?` and our
  `QUERY_REPLY` stays the only reply.
- **Phase 2:** move to Ghostty's callbacks (`SEMANTIC_PROMPT`, `PWD_CHANGED`, `DESKTOP_NOTIFICATION`,
  `PROGRESS_REPORT`, `PROGRAM_STATUS`).
  - The callbacks fire synchronously at the exact byte, under the terminal lock. That gives the
    "event sees the screen as the program left it" guarantee that `Scan`'s offset splitting builds by hand
    today.
  - `program::Records` (the record store) and the sanitising of text for display stay ours.
  - About 50 parser tests in `osc.rs` and `program.rs` turn into conformance tests that compare our expected
    reports with Ghostty's callback output. The 22 tests in `shell.rs` and the 14 in `input.rs` are unaffected.

### Test fallout (counted `#[test]`s in crates/term)

| Tests | Effect |
|---|---|
| `state.rs` (9) and `tests/handoff.rs` (18) | Rewritten per engine. Alacritty-layout tests stay under the alacritty backend. |
| `search.rs` (17) and `session/unix.rs` (12) | Run per engine. Scrolled-row tests change because of page-granular trimming. |
| `tests/session.rs` (23), `tests/contract.rs` (5) and `tests/api_parity.rs` (1) | Should pass on both engines unchanged. Run them with `--features ghostty` as a matrix. |
| `port.rs` (20) and `tests/windows_session.rs` (6) | Need `OPT_RESIZE_PULL_SCROLLBACK=false` for ConPTY. |
| `crates/daemon/tests/handoff.rs` | Adds v3→v4 takeover and mixed-engine sessions. |
| `crates/proto/tests/proto.rs` | The asserts at lines 580 and 734 change from 3 to 4. |

### Task breakdown (about 14 tasks)

1. `crates/ghostty-vt-sys`: committed bindgen output, a `build.rs` that uses a prebuilt `GHOSTTY_VT_PREFIX` or
   runs Zig on the pinned, verified tarballs, and a fix for the macOS link-order issue. Feature off by default.
2. CI job: pinned Zig 0.17.x download and checksum, cached lib, `cargo test -p twenty2nd-term --features ghostty`.
3. `TermEngine` trait + alacritty backend. A pure refactor; all existing tests stay green.
4. Ghostty backend: create, write, resize, callbacks → `EventProxy` (bell, title, pty replies, colours).
5. Ghostty `snapshot()` through render state, with dirty rows. Golden tests compare both engines' `Screen` on
   the corpus, allowing known differences such as grapheme clusters.
6. Scrolling and history, plus the rows-scrolled counter redesign (tracked grid ref).
7. Search over the ghostty backend (copy rows, wrap joins).
8. State v2: engine-tagged payload, Ghostty snapshot encode and restore, version pin, size caps.
9. Handoff v4: accept v3 and v4, per-session engine, rollback path, daemon tests.
10. Windows: ConPTY `RESIZE_PULL_SCROLLBACK=false`, DLL packaging in `package-zip.ps1`, a real Windows smoke
    test. This is the riskiest task, because it was not run here.
11. A/B switch: `TWENTY2ND_ENGINE=ghostty` per new session, plus a diagnostics line with the engine and version.
12. OSC phase 2: Ghostty callbacks replace the OscScanner, with a conformance suite against `program.rs`.
13. Optional: mode 2027 default and renderer support for multi-codepoint clusters (gpui `paint.rs`, egui).
14. Flip the default to ghostty. After one release, remove the alacritty backend, `vte`, `ALACRITTY` and the v3
    import.

## Risks

- **Toolchain coupling:** Zig 0.17 is pinned per libghostty-vt release, and future upgrades may need a new Zig.
  The checkout build crashed in this spike, so use only release tarballs.
- **Snapshot format instability:** this matters only for handoff across 22nd versions that bundle different
  libghostty-vt versions. Pin the version, refuse a mismatch, and keep the PTY with a blank screen (today's
  `state_restore_error` path).
- **Windows:** static linking is out. DLL linking is proven only at link time, and MSVC is still unverified.
- **Behaviour deltas:** page-granular scrollback (4813 of 5000 lines kept), grapheme clustering, and
  Ghostty's own answers to DA, DECRQM, XTVERSION ("libghostty") and colour queries. The answers can be set with
  `OPT_XTVERSION`, `OPT_DEVICE_ATTRIBUTES` and related options.
- **unsafe FFI surface:** wrap it once in the sys crate. The callbacks must not re-enter `vt_write`, which the
  library documents and does not check.
- **Licensing:** MIT. Add the Ghostty notice (and its bundled dependencies' notices) to the shipped
  third-party notices. No GPL Zed code and no Rex code were consulted.

## Reproduce

```sh
S=/path/to/scratch   # one dir for Zig, sources and caches
curl -LO https://ziglang.org/download/0.17.1/zig-aarch64-macos-0.17.1.tar.xz   # sha256 75f1bc7a…dd8d
curl -LO https://release.files.ghostty.org/libghostty-vt/1.0.2/{libghostty-vt-1.0.2.tar.gz,libghostty-vt-1.0.2-deps.tar.gz,SHA256SUMS}
# verify, extract, then in libghostty-vt-1.0.2/:
ZIG_GLOBAL_CACHE_DIR=$S/zig-cache ZIG_LOCAL_CACHE_DIR=$S/zig-local-cache \
  $S/zig/zig build -Doptimize=ReleaseFast --system $S/deps/libghostty-vt-1.0.2-deps --prefix $S/out-macos
cd spikes/ghostty-vt
GHOSTTY_VT_PREFIX=$S/out-macos LIBCLANG_PATH=/Library/Developer/CommandLineTools/usr/lib \
  CARGO_TARGET_DIR=…/22nd/target cargo run --release -- demo | bench 50 | rss ghostty 10000
# Windows link check: build with -Dtarget=x86_64-windows-gnu, then
# GHOSTTY_VT_LINK=dylib GHOSTTY_VT_PREFIX=$S/out-x86_64-windows-gnu cargo build --target x86_64-pc-windows-gnu
```

The spike crate declares its own `[workspace]`, so `cargo check --workspace` at the repo root ignores it. It
was run after the spike and passed.
