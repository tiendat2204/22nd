## Global Constraints

- **Budgets (decision 9).** Measured as today: `scripts/measure-rss.sh` (extended in G11 with `--app gpui`), release build, 22nd repo, 3 terminals, quiet machine.
  - Idle RSS ≤ 150 MB app + daemon.
  - Idle CPU within 0.5 pp of egui.
  - Nothing repaints continuously while idle. The spinner animates only while the window is active and a Running mark is visible, at 50 ms frames. The cursor blinks only while focused and only with `cursor_blink` on.
  - If a budget is exceeded, the task stops and reports to the controller, who reports to the owner before continuing.
- **Contrast ≥ 4.5:1** for every text/background pair the gpui views draw, in 22nd Dark and 22nd Light, and over the Glass backdrop alpha. Each view task adds its pairs to `palette::contrast_pairs` (G1), and `contrast_pairs_meet_4_5` checks them.
- **Colour only where it carries meaning (decision 11).** Colour is kept for status (running / waiting / done), the selected row, the active tab or pane accent, errors, usage bars and terminal ANSI text.
  - Repo squares and program plates are neutral: a `Palette::plate` fill (fg at alpha 20 in Dark, 18 in Light) with a monochrome glyph.
  - Δ counts use `dim` (`faint` when 0).
  - The `coloured_tab_icons` setting maps to emphasis, not colour: `Always` gives an `fg` glyph on every tab; `ActiveOnly` gives `fg` on the active tab and `dim` on the others; `Never` gives `dim` everywhere.
- **No GPL or unlicensed code.** Do not read or copy Zed's `terminal`, `terminal_view`, `workspace` or `editor` crates, or anything from Rex. Only Apache-2.0 gpui crates. gpui's `examples/input.rs` is Apache and may be followed.
- **Never write `~/.claude`, `~/.codex` or `~/.claude.json`.** Never log credentials. Tests use `twenty2nd_core::test_env` (feature `test-util`) and never the real data root. `scripts/run.sh` and the shot/measure scripts use a temp `TWENTY2ND_HOME`.
- **One frontend at a time (decision 7).** Both binaries take `twenty2nd_core::instance` (G1) before opening a window and refuse to start while the other holds it.
- **Persisted formats are backward compatible (decision 7).** `layout.json`, `settings.json`, imported themes and `notify.json` are written only through core. app-gpui adds no persisted keys. If one is ever needed, it is additive with `#[serde(default)]` and an older build ignores it (core's `extra` map).
- **Move, never copy.** If a G-task needs a pure helper that is still in `crates/app` or `crates/ui`, it moves the helper into `core` / `design` in the same task, with an egui re-export. Then it runs the Main Gate. The known cases are named in their tasks: `blink_visible` (G2), `controls` tables (G5a), quota popover helpers (G6), Settings window sizes (G9a), app-icon PNGs (G10).
- **No new egui features (decision 2).** The only egui change in this phase is taking the instance lock (G1).
- **gpui pin (decision 5).** Every gpui crate comes from the one rev. `[patch.crates-io] async-task = { git = "https://github.com/smol-rs/async-task", rev = "41fd3359c75e221bd8b187a8ee361aa309c1714c" }` is repeated in app-gpui's root manifest, because git dependents do not inherit Zed's patches. A local gpui patch is allowed only through `vendor/` + `[patch]` for a documented gap. None is planned (see G3).
- **Shared target directory.** Every app-gpui cargo command runs with `CARGO_TARGET_DIR="${GPUI_TARGET_DIR:-$HOME/.cache/22nd-gpui-target}"`. All worktrees share one gpui build: a cold build is about 4 min 17 s and the Zed git db is about 0.5 GB. `crates/app-gpui/scripts/cargo.sh` (G1) sets it and forwards its arguments.
- **GPUI Gate.** Every task ends with all of these, run from `crates/app-gpui` through `scripts/cargo.sh`, each clean:
  1. `fmt --all -- --check`
  2. `clippy --all-targets -- -D warnings`
  3. `test`
  4. `build --release`
  5. `tree -e normal | grep -E 'egui|eframe|winit|epaint'` prints nothing.
  6. `tree -d -e normal | grep -E '^gpui'` prints nothing (one gpui).
- **Main Gate.** This is the phase-1 plan's Gate, items 1–8: the three clippy lines including Windows, fmt, `cargo test --workspace --no-fail-fast`, the light-scheme test, the core/design `cargo tree` check and `scripts/check-standalone.sh`. When it runs:
  - Every task runs `scripts/check-standalone.sh` and `git diff --stat origin/gpui-port -- . ':!crates/app-gpui'`.
  - If that diff is not empty (G1, G2, G5a, G6, G9a, G10, G11, G12 touch the main workspace), the full Main Gate runs. The workspace test count never goes down.
- **Known gaps, accepted.** Record these; do not fix them in this phase:
  - VoiceOver / AX: gpui exposes no controls to accessibility.
  - Option-as-Meta: egui on macOS has none either (`mac_option_text_is_plain`). Spike 1's gpui patch is needed only if a future setting adds it.
  - Windows stays on egui until Phase 3.

## Review Focus
