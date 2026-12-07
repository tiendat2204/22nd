# Task GE10 report: replies and OSC conformance on Ghostty

**Status:** WRITTEN, CROSS-CHECKED, NOT VERIFIED. This was written on the Windows machine, per the owner's decision in `.superpowers/sdd/mac-from-windows.md`. None of the new tests can run here: all three are `cfg(all(test, feature = "ghostty", target_os = "macos"))`. GE10 stays unverified until the Mac run listed below passes.

**Branch:** `rx-ge10`, in worktree `D:/bai tap/22nd-rx-ge10`, based on `2f529ac` (gpui-port, with GE5 to GE7 merged).
**Commit:** `0d9bbf6` `term: ghostty replies and OSC handling match alacritty; our scanner stays the only OSC reader`. Not pushed or merged.

## What I did
- **`crates/term/src/engine/ghostty/mod.rs`**: I changed reply options only, in `configure()`. It runs for both new and restored terminals.
  - **`OPT_DEVICE_ATTRIBUTES` → `on_device_attributes`**:
    - DA1 is now `CSI ? 6 c` (conformance `GHOSTTY_DA_CONFORMANCE_VT102`, no features).
    - DA2 is now `CSI > 0 ; 2600 ; 1 c` (`GHOSTTY_DA_DEVICE_TYPE_VT100`, firmware `DA2_FIRMWARE = 2600`, cartridge 1).
    - DA3 gets unit ID 0.
    - The callback only fills the library's out-struct: it reads no userdata and cannot panic. Its type is checked against `GhosttyTerminalDeviceAttributesFn` at compile time (`bindings.rs:3076-3082`).
  - **`OPT_XTVERSION` → `on_xtversion`**: it returns a static `b"22nd"`. Its type is checked against `GhosttyTerminalXtversionFn` (`bindings.rs:3124-3129`).
  - **`OPT_COLOR_CURSOR` = `DEFAULT_FG`**: the brief did not ask for this. With it, OSC 12 answers what alacritty answers. Our listener answers alacritty's cursor-colour request with `default_color(Cursor)` = `DEFAULT_FG` (`engine/alacritty.rs:72`). `Screen` carries no cursor colour, and render.rs does not read it.
  - The D2 OSC callbacks stay unset: `PROGRAM_STATUS`, `SEMANTIC_PROMPT`, `PWD_CHANGED`, `DESKTOP_NOTIFICATION`, `PROGRESS_REPORT`. `ENQUIRY`, `SIZE`, `COLOR_SCHEME`, `CLIPBOARD_READ` and `TITLE_REPORT` also stay unset or off.
- **`crates/term/src/engine/replies_tests.rs`** (new, test-only, ghostty cfg). The helper `run(kind, size, chunks)` builds `Parts` with `new_engine(kind, ..)`. It wires `OscTracking { scanner, tracked, replies: parts.replies.clone() }` exactly as `session/unix.rs:609-613` does, and runs `parse_loop_with`. It returns three things:
  - the writer queue;
  - the `Tracked` state;
  - the engine's final `search::viewport`.
- **`crates/term/src/engine/mod.rs`**: one `#[cfg(all(test, feature = "ghostty", target_os = "macos"))] mod replies_tests;` line. See Deviations.

## Tests (written, none run here)
1. **`osc7501_query_gets_one_reply_on_ghostty`**:
   - One query gives a writer queue of exactly `[QUERY_REPLY]`, and `7501` occurs once in the reply bytes.
   - A second case has a query split across chunks and ended with ST, plus a report and a DSR 6. It gives `QUERY_REPLY`, `ESC[1;1R`, `QUERY_REPLY`, equal to alacritty.
   - Ghostty's own reply would be byte-identical to `QUERY_REPLY` (`terminal.h:2632-2634`), so a second answer would show up as a doubled count.
2. **`osc_events_identical_across_engines`**: the corpus comes from the inputs of the `osc.rs` and `program.rs` tests:
   - OSC 7, OSC 133 A/B/C/D and OSC 9;9;
   - 7501 reports: spec examples, base64 `msg`, rejects, a control-char `msg`, `clear`, done/error;
   - the feature query, ended with BEL and with ST;
   - OSC 9;4 states;
   - OSC 9 and 777 notices, including rejected ones;
   - an oversized payload, a CAN cancel and an ESC-restart;
   - other OSCs (title, OSC 8);
   - an alternate-screen prompt, RIS, about 85 lines of output, a DSR 6 and a DSR 5.

   It runs four cuts: whole, byte-by-byte, 7-byte and 61-byte. For each cut it compares Ghostty with alacritty on:
   - the reply bytes, pinned as `QUERY_REPLY, ESC[24;1R, ESC[0n, QUERY_REPLY`;
   - the prompt marks as **live-relative** lines, at least 4 of them with one in history. Absolute rows depend on each engine's count, which may jump differently on RIS;
   - `shell`, `view()` (which must be `Some`), `gen()`, and the notices (4);
   - the `Debug` of the rest of `Tracked` (records, seq, flags), with the marks taken out.
3. **`query_replies_match_alacritty`**: each case runs on fresh engines. For every case it asserts that alacritty's reply equals the cited bytes and that Ghostty's equals alacritty's. It also covers XTVERSION (the reply the brief allows) and the seven differences that remain, with both sides pinned (table below).

**Red phase:** it could not be observed. Nothing ghostty links here, so the tests were written and type-checked first, then the options were added. Without the options, the DA1, DA2 and OSC 12 cases would fail on the Mac: the library defaults are `CSI ? 62 ; 22 c` and `CSI > 1 ; 0 ; 0 c` (terminal.h:2109-2111), and the cursor colour would be unset.

**What I could verify here.** In a throwaway host test, not committed and deleted afterwards, I ran **every alacritty-side expectation** on the real alacritty engine (`new_engine(Alacritty)` + `test_sink`). All 42 cases matched the bytes asserted in `query_replies_match_alacritty`. That includes:
- the difference rows;
- the fact that held replies come out only at `end_sync`.

The same throwaway test fed the corpus through alacritty and `OscScanner` in all four cuts. Each cut gave:
- engine replies `ESC[24;1R ESC[0n`;
- 4 notices, 2 queries, 1 RIS and 7 prompt starts;
- history 38 at the end, which puts the first post-RIS mark at line -38 as computed.

## Query → reply table
"a/" = alacritty_terminal-0.26.0/src, "vte/" = vte-0.15.0/src, "h/" = libghostty-vt 1.0.2 `include/ghostty/vt`. On the Ghostty side, the headers document the option or callback that answers each query. For DSR, DECRQM and colour queries they do **not** spell out the reply bytes. Those are asserted equal to alacritty's (xterm format) and are confirmed only by the Mac run.

| Query | alacritty reply (cite) | Ghostty reply (cite) | Same? / reason |
|---|---|---|---|
| DA1 `CSI c`, `CSI 0 c` | `CSI ? 6 c` (a/term/mod.rs:1257-1262; vte/ansi.rs:1572-1574) | `CSI ? 6 c` via `on_device_attributes` (h/terminal.h:1766-1802, 2105-2116; h/device.h:82-100) | Same (option set) |
| DA2 `CSI > c`, `CSI > 0 c` | `CSI > 0 ; 2600 ; 1 c` (a/term/mod.rs:1264-1268; `version_number` 2297-2311) | same via callback (h/device.h:102-119: `CSI > Pp ; Pv ; Pc c`) | Same (option set) |
| DSR 5 `CSI 5 n` | `CSI 0 n` (a/term/mod.rs:1335-1338; vte/ansi.rs:1701) | `CSI 0 n` via WRITE_PTY (h/terminal.h:1957-1974, 2043-2051) | Same |
| DSR 6 `CSI 6 n` (home, after text, addressed, pending wrap) | `CSI row;col R`, absolute (a/term/mod.rs:1339-1342; pending wrap 1133-1137) | same | Same |
| DECRQM `?2026` (no hold) | `CSI ? 2026 ; 2 $ y`, always 2 (a/term/mod.rs:2084, 2089-2093; vte/ansi.rs:1707-1710) | `CSI ? 2026 ; 2 $ y` | Same |
| DECRQM `?2004` off/on/off | `;2` / `;1` / `;2` (a/term/mod.rs:2081-2083) | same | Same |
| DECRQM `?1` on, `?7`, `?25`, `?1049` off/on | 1, 1, 1, 2/1 (TermMode default a/term/mod.rs:113-120) | same | Same |
| DECRQM `?9999` (unknown) | `;0` (a/term/mod.rs:2086) | `;0` | Same |
| DECRQM ANSI `4` | `CSI 4 ; 2 $ y` (a/term/mod.rs:2135-2151; vte/ansi.rs:1703-1706) | same | Same |
| OSC 10/11 `?` (BEL and ST) | `OSC 10/11;rgb:RRRR/GGGG/BBBB` + the request's terminator, DEFAULT_FG/BG (a/term/mod.rs:1675-1689; vte/ansi.rs:1330, 1422-1450; our listener engine/alacritty.rs:87-94) | same, from OPT_COLOR_FOREGROUND/BACKGROUND (h/terminal.h:2139-2154, effective 2818-2830; terminator h/osc.h:357-360) | Same |
| OSC 12 `?` | DEFAULT_FG (`default_color(Cursor)`, engine/alacritty.rs:72) | same via the new OPT_COLOR_CURSOR (h/terminal.h:2156-2163, 2836-2838) | Same (option set) |
| OSC 4;1 / 4;200 `?`, and 4;1 after RIS | `palette::indexed(n)` (vte/ansi.rs:1366-1388) | same from OPT_COLOR_PALETTE (h/terminal.h:2165-2173) | Same |
| ENQ 0x05 | none (vte/ansi.rs:1306) | none, ENQUIRY unset (h/terminal.h:2061-2067) | Same |
| `CSI ? 996 n` | none (vte/ansi.rs:1768) | none, COLOR_SCHEME unset (h/terminal.h:2094-2102) | Same |
| `CSI 14 t` | none: the listener drops TextAreaSizeRequest (a/term/mod.rs:2259-2265; engine/alacritty.rs:95) | none, SIZE unset (h/terminal.h:2086-2092) | Same |
| `CSI 21 t` | none (vte/ansi.rs:1739-1745) | none, TITLE_REPORT off (h/terminal.h:2412-2422) | Same |
| OSC 52 read | none, `Osc52::OnlyCopy` default (a/term/mod.rs:369-380, 1726-1730) | none, CLIPBOARD_READ unset (h/terminal.h:2499-2507) | Same |
| OSC 7501 `?` | QUERY_REPLY, from our scanner only | QUERY_REPLY, from our scanner only; PROGRAM_STATUS unset → no library reply (h/terminal.h:2626-2644) | Same (D2) |
| XTVERSION `CSI > q`, `CSI > 0 q` | **none** (vte/ansi.rs:1711, 1768: only `CSI SP q`) | **`DCS > \| 22nd ST`** (h/terminal.h:1977-1991, 2068-2075: NULL or empty → "libghostty", so it cannot be silent) | Brief's allowed reply |
| DA3 `CSI = c` | **none** (a/term/mod.rs:1270) | **`DCS ! \| 00000000 ST`** (h/terminal.h:1766-1772, 2105-2116; h/device.h:124-132) | Difference: DA3 cannot be suppressed (false → default reply; true → reply from the struct) |
| `CSI 18 t` | **`CSI 8 ; 24 ; 80 t`** (a/term/mod.rs:2268-2271; vte/ansi.rs:1739-1745) | **none** | Difference: OPT_SIZE would also answer 14/16/19t and mode 2048 with pixel figures we do not have (h/terminal.h:1829-1869, 2086-2092; GE5's `CELL_PX` decision) |
| Kitty keyboard `CSI ? u` (alone, after `CSI > 1 u`, between DA1 and DSR 5) | none: `kitty_keyboard` is false by default (a/term/mod.rs:1275-1285, 356-367) | none: the library answers `CSI ? <flags> u` (it has no off switch, only a getter for the flags, h/terminal.h:2719-2723), and `on_write_pty` drops that answer (fix round 1) | Same (filtered) |
| XTGETTCAP `DCS + q 544E ST` (`TN`) | none (vte/ansi.rs:1311-1326) | none: `TN` is not reported while TERMINFO_NAME is unset (h/terminal.h:2483-2496) | Same (fix round 1) |
| OSC 12 `?` after RIS | DEFAULT_FG | DEFAULT_FG (the OPT_COLOR_CURSOR default survives RIS) | Same (fix round 1) |
| DECRQSS `DCS $ q m ST` | none (vte/ansi.rs:1311-1326) | **not in the headers: CAPTURE ON THE MAC** (xterm's form would be `DCS 1 $ r 0 m ST`) | The test fails loudly with the actual bytes, to be pinned (fix round 1) |
| DECRQM `?2027` | **`;0`** (unknown, a/term/mod.rs:2086) | **`;2`** | Difference: Ghostty implements grapheme clustering (h/modes.h:90; GE5) |
| `?2027h` + ZWJ family + DSR 6 | **`CSI 1 ; 7 R`**: the mode is ignored, so there are three wide characters with the ZWJs attached to them (a/term/mod.rs:1069-1086) | **`CSI 1 ; 3 R`**: one wide cluster cell (GE5) | Difference, pinned on purpose: grapheme widths differ between the engines once a program turns 2027 on |
| DSR 6 under DECOM with region 5..20 | **`CSI 6 ; 3 R`**, absolute (a/term/mod.rs:1339-1341; `goto` 1161-1168) | **`CSI 2 ; 3 R`**, region-relative (xterm) | Difference: engine semantics, no option |
| OSC 11 `?` after `OSC 11;rgb:12/34/56` | **DEFAULT_BG**: the Term's override never reaches our listener (engine/alacritty.rs:87-94) | **`rgb:1212/3434/5656`**, the effective colour (h/terminal.h:2818-2830) | Difference: Ghostty is right. Fixing alacritty is out of GE10's files |
| Queries inside a 2026 hold (`?2026` + DSR 6) | **`;2` and `1;1R`, sent only when the hold ends** (vte/ansi.rs:298-311, 327-357, 370-385; a/term/mod.rs:2084) | **`;1` and `1;1R` at once** (the hold is only a hint, h/terminal.h:1893-1924) | Difference: engine semantics. A 7501 query inside a hold is therefore answered before the held engine replies on alacritty, but in order on Ghostty |

**Not pinned, and not documented in the 1.0.2 headers:**
- **XTGETTCAP for capabilities other than `TN`.** alacritty answers none; the headers do not say what Ghostty does.
- **Several colour queries in one OSC (`OSC 4;1;?;2;?`).** Ghostty may batch the answers into one OSC, while alacritty sends one OSC per colour.
- **`DA1` with a non-zero parameter.** alacritty ignores it (vte/ansi.rs:1572).

## Commands run here (Windows) and results
All commands used `export PATH="/c/Users/Admin/.cargo/bin:$PATH"` and `CARGO_INCREMENTAL=0`.
- `GHOSTTY_VT_PREFIX="D:/bai tap/22nd-targets/ghostty-prefix" CARGO_TARGET_DIR="D:/bai tap/22nd-targets/mac-check" cargo clippy -p twenty2nd-term --all-targets --features ghostty --target aarch64-apple-darwin -- -D warnings`: **clean**. The first run flagged `type_complexity` in the test; a `type Difference` alias fixed it.
- The same command with `-p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-term/ghostty` (Ghostty Gate line 1, cross): **clean**.
- `cargo fmt --all -- --check`: **OK**.
- `CARGO_TARGET_DIR="D:/bai tap/22nd-targets/ge10" cargo clippy --workspace --all-targets -- -D warnings` (host): **clean**.
- `CARGO_TARGET_DIR="D:/bai tap/22nd-targets/ge10" cargo test -p twenty2nd-term` (host): every `test result: ok`. The lib has 187 passed, 0 failed and 1 ignored; the other binaries have 1 + 6 passed.
- The throwaway host checks of alacritty's side (above) passed, and the file was deleted before the commit.
- Not run: the workspace-wide Main Gate. Only the term crate changed.

## Run on the Mac (owed)
Tests added that could not run here:
- `engine::replies_tests::osc7501_query_gets_one_reply_on_ghostty`
- `engine::replies_tests::osc_events_identical_across_engines`
- `engine::replies_tests::query_replies_match_alacritty`
- Every existing Ghostty test also needs a rerun, because `configure()` now sets three more options: `engine::ghostty::tests::*`, `engine::ghostty::render::tests::*`, `engine::conformance::ghostty::*`, and the GE6/GE7 tests (restored terminals run `configure(false)`).

Gate commands owed (`P=${GHOSTTY_VT_PREFIX:-$HOME/.cache/22nd-ghostty/vt-1.0.2}`):
1. `GHOSTTY_VT_PREFIX=$P cargo clippy -p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-term/ghostty --all-targets -- -D warnings`
2. `GHOSTTY_VT_PREFIX=$P cargo test -p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-term/ghostty --no-fail-fast`
3. Once GE9 is merged: line 2 with `TWENTY2ND_ENGINE=ghostty` in front. GE10's tests do not read the variable, because they build both engines directly.
4. The Main Gate per dispatch-rules, on merge.

If a "difference" row fails on the Mac, the failure message shows Ghostty's actual bytes. Update the pinned Ghostty value and this table; it is not an engine bug. The rows I am least sure of are "DSR 6 under DECOM" and "?2027". The DECRQSS row fails on purpose until its bytes are captured (see Fix round 1). Next in line are the exact XTVERSION framing `DCS > | … ST` and DA1 with zero features being `CSI ? 6 c` (no trailing `;`), both of which the headers leave unstated. A failure in a "Same" row is a real mismatch to fix or to move to the differences, with a reason.

## Deviations
1. **`engine/mod.rs` gained one `mod replies_tests;` line.** The brief lists only the new file and `ghostty/mod.rs`, but the new file has to be declared somewhere. The alternative, a `#[path]` module inside `ghostty/mod.rs`, seemed worse.
2. **`OPT_COLOR_CURSOR` is set**, so that OSC 12 matches too. It is a reply-only effect.
3. **No GE9 dependency.** The engines are built directly with `new_engine(EngineKind::…)`, so nothing needs `engine_for_new_sessions`/`parse_engine`, and the tests compile on today's base.
4. **The corpus test compares prompt marks as live-relative lines,** not as absolute rows. `PromptMarks` keeps absolute rows plus the engine's epoch, and the two engines may legitimately differ there after a RIS (D3 only promises consistency within one engine). The rest of `Tracked` is compared through `Debug` with the marks removed. `Tracked` has no `PartialEq`, and `session/mod.rs` is not in GE10's files.

## Risks and concerns
- **Kitty keyboard: resolved in fix round 1.** Ghostty's `CSI ? <flags> u` answer is now dropped, so the protocol stays unannounced and unsupported on both engines. Two limits remain:
  - A program that pushes flags without asking first (`CSI > n u`) still changes Ghostty's internal flags, though nothing reads them. Its keys still arrive in legacy form, as on alacritty.
  - The filter works on one write-back at a time. A report that the library split across two `write_pty` calls would pass through. Libraries write a reply in one call, and the Mac rows `CSI ? u`, `… after a push` and `… among others` check that.
- **The exact reply bytes for DSR, DECRQM and colour queries on Ghostty are not in the headers.** I expect the xterm formats, which match alacritty's. The colour format is assumed to double each 8-bit channel (`rgb:abab/…`) and to reuse the request's terminator (osc.h:357-360 states the terminator rule).
- **OSC 133;A fresh-line (unverified).** If libghostty-vt moves the cursor to a new line on `133;A` mid-row (the newer semantic-prompt spec does), the screen and the cursor would differ from alacritty when a shell emits `133;A` mid-line. The corpus keeps every `133;A` at column 0 on purpose. This belongs to GE5's snapshot parity, not to the replies, and I flag it here for a check.
- **Replies during a hold now come earlier and in program order on Ghostty.** alacritty's lag was an artefact of vte's buffering; Ghostty's behaviour is more correct.
- **DA2's 2600 is hard-coded.** If alacritty_terminal is upgraded, `query_replies_match_alacritty` fails (it compares with a live alacritty reply) until `DA2_FIRMWARE` is updated.

## Owner hand checks
- With the Ghostty engine (GE9's `TWENTY2ND_ENGINE=ghostty`), run fish 4, nvim or Claude Code and check that Esc, Enter, Ctrl-C and Alt-keys behave as they do on alacritty (legacy keys).
- Optional: run `printf '\e[c'; read -rs -t1 -d c r; echo "$r"` and `printf '\e[>q'` in a Ghostty session. Expect `?6` and `DCS >|22nd ST` respectively.

## Fix round 1
**Commit:** `1620623` `term: ghostty drops the kitty keyboard report; more GE10 reply rows (fix round 1)`, on top of `0d9bbf6`. Not amended, pushed or merged. The status is still **written, cross-checked, NOT verified** until the Mac run.

1. **Important: kitty keyboard report (option a).**
   - New `crates/term/src/engine/kitty_reply.rs` holds a pure function, `drop_kitty_keyboard_reports(&[u8]) -> Cow<[u8]>`. It is compiled under `cfg(any(test, all(feature = "ghostty", target_os = "macos")))`, so it builds and is tested on the host too.
   - It removes every complete `ESC [ ? <digits> u` from one write-back and passes everything else through unchanged and in order. It returns `Borrowed` when nothing matched.
   - `on_write_pty` now runs each write through it and sends nothing when nothing is left.
   - **Kitty keyboard stays unsupported on both engines.** Programs that probe with `CSI ? u` get no answer and fall back to legacy keys. Real kitty key encoding (`input.rs` honouring `DATA_KITTY_KEYBOARD_FLAGS`) would be a separate feature, for the owner to decide.
   - Host unit tests, which **ran here and pass**:
     - `drops_whole_reports`: flags 0, 1, 31, 0001, and two reports back to back;
     - `keeps_what_surrounds_a_report`: a report between DA1 and DSR 5, text around reports, and stray ESCs around one;
     - `lookalikes_pass_through_untouched`: `ESC[?6c`, `ESC[5u`, `ESC[?u`, `ESC[?2026;2$y`, `ESC[?1;2u`, a report cut short, `ESC[?0U`, XTVERSION, an OSC colour reply, `[?0u` without ESC, and empty input. All stay `Borrowed`.
   - In `replies_tests.rs`, the pinned `CSI ? u` difference is gone. It is now a "same" row ("no reply, same as alacritty"), together with "CSI ? u after a push" (`CSI > 1 u CSI ? u`) and "CSI ? u among others" (`CSI c CSI ? u CSI 5 n` → `CSI ? 6 c CSI 0 n`).
2. **"OSC 12 after RIS"** was added next to "OSC 4;1 after RIS" (expected DEFAULT_FG on both engines).
3. **The 2027 difference is pinned on purpose** with the new row "?2027h cluster width": `CSI ? 2027 h`, then 👨‍👩‍👧, then DSR 6. alacritty answers `CSI 1;7R` and Ghostty `CSI 1;3R`. The comment explains that grapheme widths differ once a program sets 2027.
4. **DCS rows:**
   - **XTGETTCAP `DCS + q 544E ST`** is a "same" row (no reply). Ghostty's side comes from the header: `TN` gets no report while TERMINFO_NAME is unset (h/terminal.h:2483-2496).
   - **DECRQSS `DCS $ q m ST`**: the test asserts that alacritty sends nothing. Ghostty's bytes cannot be predicted from the headers, so `DECRQSS_ON_GHOSTTY: Option<&[u8]> = None`.
   - While it is `None`, the test **panics with Ghostty's actual bytes** ("capture on the Mac and pin in DECRQSS_ON_GHOSTTY: …"). The check sits at the very end of `query_replies_match_alacritty`, so every other row has already run.
   - **On the Mac, expect this one failure.** Pin the printed bytes, or add a filter if they must match alacritty, and update the table. My guess at xterm's form is `DCS 1 $ r 0 m ST`.

**Checked on the host** with a throwaway test, deleted before the commit, on the real alacritty engine. Every new alacritty expectation holds:
- OSC 12 after RIS gives DEFAULT_FG;
- the three `CSI ? u` rows give nothing / nothing / `ESC[?6c ESC[0n`;
- XTGETTCAP and DECRQSS give nothing;
- `?2027h` + the cluster + DSR 6 gives `ESC[1;7R`.

**Commands run (Windows), all passing:**
- `cargo fmt --all -- --check`: OK.
- Ghostty cross-clippy (`-p twenty2nd-term --all-targets --features ghostty --target aarch64-apple-darwin -D warnings`): clean.
- Ghostty Gate line 1 packages, cross (`-p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-term/ghostty`): clean.
- Host `cargo clippy --workspace --all-targets -- -D warnings` (`CARGO_TARGET_DIR=D:/bai tap/22nd-targets/ge10`): clean.
- Host `cargo test -p twenty2nd-term`: lib **190 passed** (187 + the 3 filter tests), 0 failed, 1 ignored; the other binaries 1 + 6 passed.

**Run on the Mac, in addition to the list above:**
- `engine::kitty_reply::tests::*` (they also run there);
- the reworked `engine::replies_tests::query_replies_match_alacritty`. It fails on DECRQSS until that row is pinned, as intended.
- I did not merge gpui-port (GE9 `f1625e6`, GE8 `a30025a`), as the coordinator said.
