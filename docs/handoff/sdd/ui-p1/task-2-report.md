# Task 2 report: runtime theme and scheme

Status: DONE. Commit `3d51e9b app: colours come from the runtime theme (Auto/Light/Dark)` (base f13aedd). It is one commit so that every commit builds: the ui API change, `style::apply(ctx, &Theme)`, breaks the app until the migration lands.

## What was implemented
- `crates/ui/src/theme.rs`:
  - `Scheme { Auto (default), Light, Dark }`.
  - `t()`: a lock-free `AtomicPtr<Theme>` load (null means `dark()`).
  - Pure `resolve(ctx, scheme)`: Auto uses `ctx.system_theme()`, else `fallback_theme`. That is dark unless changed.
  - `apply(ctx, scheme)`: sets the global theme and calls `style::apply` only when the theme recorded in ctx temp data differs, so a per-frame call is cheap.
  - `set_for_test`, behind `cfg(any(test, feature = "test-util"))`.
  - `Theme::ink_on(fill)`: returns whichever of bg and fg reads better on `fill`.
  - New Theme fields: `hatch`, `hatch_base`, `primary_/secondary_/running_/waiting_{hover,pressed}`. Dark values equal the old tokens. Light values are new.
- `style.rs`: `visuals(&Theme)`, `style(base, &Theme)` and `apply(ctx, &Theme)`. A light theme gets `Visuals::light()` as its base.
- ui widgets, badge, plate, paint (hatch) and audit (rule, hatch) now read `t()`. Plates use `plate_look_in(theme, …)`, with `plate_look` reading `t()`. `flat_button` hover text now uses `ink_on(hover_fill)`.
- `crates/ui/Cargo.toml` has a `test-util` feature, and the app enables it in dev-dependencies.
- App:
  - The aliases, `PANEL` and `ROW_HOVER` are deleted. About 330 sites were moved to `t().<field>` using the brief's mapping.
  - `theme.rs` re-exports `t`, `apply` and `Scheme`, and adds `scheme_from` and `scheme_from_env` (`TWENTY2ND_SCHEME`, case-insensitive, otherwise `Auto`).
  - `WorkspaceView.scheme` is read once in `new`. `theme::apply(&ctx, self.scheme)` runs at the top of `ui`.
  - `clear_color` uses `t().bg`.
  - `install_style` uses `t()`.
- Terminal (`terminal_view.rs`): everything drawn on the grid uses `term()`, which is `dark()`. That covers the fill, cursor, selection, find marks, IME text and the placeholder/exit text. It uses the `term_fg`/`term_bg` fields, which match the daemon's DEFAULT_FG/BG. Task 3 replaces this with the remap.
- Other items:
  - `group_view::drop_tint()` is fg at 8 %.
  - Diff file hover uses `surface`. The hunk header uses `hatch_base`.
  - Stale doc comments were updated.

## Tests / TDD evidence
- RED: `cargo test -p twenty2nd-ui --test theme` failed to compile. Errors were E0425 for `apply`/`resolve`/`t` and E0432 for `Scheme`.
- GREEN: the same command passed 6/6. It later passed 7/7 with `derived_backgrounds_keep_text_readable`.
  - The first run of that added test failed: Light faint on hatch_base was 4.47. I lightened Light `hatch_base` to `#f1f1f4`.
- Per R1, the theme tests assert `resolve()`. The one test that changes the global value holds `static TEST_LOCK: Mutex<()>`; nothing else in that binary reads `t()`.
- Plates RED/GREEN: `labels_stay_readable_in_both_themes` and `plate_look_reads_the_current_theme` failed with E0425 (`plate_look_in` missing). Both pass after the palette rework, and the existing dark-value tests are unchanged.
- App: `theme::tests::scheme_from_env_value` and `default_theme_is_dark` were written together with the code, so there is no separate RED run for them.
- Updated tests:
  - ui tests for style, badges, plates and widgets now use theme values: dark hex values plus a light case in style.
  - The terminal dim/inverse/hidden tests use fixture constants `TERM_FG #fafafa` / `TERM_BG #09090b`, which do not depend on the scheme.
  - The sidebar totals test was renamed because the local `t` shadowed `t()`.
- Final runs:
  - `cargo test --workspace --no-fail-fast`: 1168 passed, 0 failed.
  - Earlier full runs had load-only flakes that passed when rerun alone. One was 3 app `until_text` tests; another was `twenty2nd-term session::one_column_is_clamped`; a third was the git crate tests, which panicked inside a `git` subprocess. None of these crates or tests were touched.
  - `cargo clippy --workspace --all-targets -D warnings`, the same for `--target x86_64-pc-windows-msvc`, and `cargo fmt --check`: all clean.

## Controller review points (mid-task)
1. Terminal cursor/selection on UI colours in Light: **fixed**. The grid and everything painted on it use `dark()`'s terminal palette through `term()`.
2. Cell tests coupled to `t()`: **fixed**. They assert fixture constants.
3. Secondary plate hover/pressed fixed dark tokens: **fixed**. All filled-plate hover/pressed shades are Theme fields, the ink is `ink_on`, and the new test checks every enabled variant×state in both themes at ≥ 4.5:1. Destructive and danger keep their fixed pairs (dark red with light text), which read in both themes.
4. Diff file hover: **fixed**, now `surface`. Following the general rule, I also moved these to the theme:
   - badge and disabled-plate hatch base → `hatch_base`
   - hatch lines → `hatch`
   - danger_button hover text → `ink_on(COLOR_DESTRUCTIVE)`, which stays fg in dark
   - drop tint

## Intended visible value changes (22nd Dark)
- bg #09090b→#0b0b0e
- fg #fafafa→#f4f4f5
- dim #a1a1aa→#c4c4cc
- faint #71717a→#8b8b96
- surface #27272a→#24242b
- HAIRLINE #27272a→rule #2a2a31
- RULE2 #18181b→#1f1f25
- SEL and the ghost plate hover #141416→selection #1b2b47
- PANEL #0c0c0e→card #18181e (bands, pickers, find bar)
- ROW_HOVER and the diff file hover #0f0f11→surface #24242b
- drop tint follows fg

Unchanged: running, waiting, error, hatch, hatch base, plate shades, destructive colours and the whole terminal grid.

## Files changed
- ui: `crates/ui/{Cargo.toml, src/{theme,style,widgets,badge,plate,paint,audit}.rs, tests/{theme,style,badges,plates,widgets,gallery}.rs, examples/gallery/main.rs}`
- app: `crates/app/Cargo.toml`, plus 22 files in `crates/app/src`: theme, workspace_view, main, sidebar, accounts_screen, accounts_view, accounts_panel, diff_view, launcher, launcher_tests, terminal_view, status_line, band, find_bar, tabs, chrome, daemon_gate, daemon_link, wiring, group_view, group_tests, visual_check.

## Self-review findings / concerns
- Tokens still fixed in both schemes:
  - COLOR_G3/G5: disabled text, the status-line separator and sidebar Δ0. They read on light but look less muted there.
  - COLOR_KEY_RULE and COLOR_BUSY_STRIPE: translucent dark.
  - COLOR_SCRIM.
  - widgets' SCRIM const.
  - The destructive family.
  - The gallery example sheet, which still documents the tokens.

  Light mode works but is not polished for these.
- The daemon-gate screen (before WorkspaceView exists) never calls `apply`, so it is always dark.
- A scheme change takes effect one frame later. `apply` runs inside `ui`, after the frame's style snapshot, and is followed by a repaint.
- The `find_bar` tests compare highlight fills to `t().waiting`. They pass only because the tests run dark and `term()` is `dark()`. Task 3 should revisit this.
- `t()` uses one `unsafe` dereference. It is sound because only `&'static Theme` is ever stored.

---

# Fix round 1 (commit edc0422)

## Important 1: text on semantic fills
These sites now pick their text colour with `Theme::ink_on(fill)`:
- `badge.rs`: the RUN and WAIT agent badges and the Reconnecting badge. Badge looks are now `badge_look_in(theme, kind)`; `badge_look` reads `t()`.
- `diff_view.rs` `paint_plate`: the status letter, including "A".
- `accounts_screen.rs`: the "ON" switch.

New test `badges::badge_text_reads_in_both_themes` checks every badge kind in both themes. `Dirty(0)` is exempt because it is the deliberately muted G5 mark. The test also has an explicit Light RUN case: fill `light().running`, text `light().bg`.

I audited every other `t().bg` text use (tabs, find_bar toggle, widgets chip/cursor). Each sits on an fg fill, which passes. Sidebar 685 is a dot with no text.

I have no RED run for this test. It was written after the fix, and with the new Light palette `bg` would also pass on these fills. The test is a guard, not a reproduction.

## Important 2: R6 palette
New test `theme::every_text_colour_reads_on_every_background` covers texts {fg, dim, faint, running, waiting, error, accent_text} on backgrounds {bg, pane, card, surface, selection}, in both themes.

RED: `22nd Dark faint on selection: 4.20`. My calculation also had these failing: Light faint 4.23, running 2.65, waiting 4.03, error 3.88, accent_text 4.15, all worst on surface. These match the reviewer's direction.

Changed values (old → new, worst ratio after):

| Theme | Colour | Old | New | Worst ratio after |
|---|---|---|---|---|
| Dark | faint | #8b8b96 | #91919d | 4.55 on selection |
| Light | faint | #6b6b75 | #5f5f69 | 5.07 on surface |
| Light | running | #16a34a | #166534 | 5.73 |
| Light | waiting | #b45309 | #92400e | 5.70 |
| Light | error | #dc2626 | #b91c1c | 5.20 |
| Light | accent_text | #2563eb | #1d4ed8 | 5.38 |

No other Dark value changed.

The Light plate shades had to move with these, because the old hover shade now equals the new rest colour:

| Shade | Old | New |
|---|---|---|
| running_hover | #22c55e | #15803d |
| running_pressed | #4ade80 | #14532d |
| waiting_hover | #92400e | #78350f |
| waiting_pressed | #78350f | #451a03 |

The plate test still passes: every label is ≥ 4.5:1 in both themes.

The plan's Global Constraints still list the old Light values. Someone should update the spec and plan text.

Confirmed sites (my calculation):
- **AWAKE** (status_line:160) and **diff +N/−N** (diff_view:684/692): running and error text on bg. These now pass by the table above.
- **`+` / `−` gutter** (diff_view:880): drawn on a 14 % row tint.

  | Mark | Light | Dark |
  |---|---|---|
  | `+` on add tint | 5.52 | 8.82 |
  | `−` on del tint | 4.90 | 6.01 |

- **launcher hint** (launcher:832) and **"bin"** (diff_view:675): faint, worst 4.55 in Dark on selection and 5.07 in Light on surface.

## Important 3: hermetic tests
- The workspace Harness sets `view.scheme = Scheme::Dark` next to the platform pin.
- The `find_bar` mark asserts compare against `twenty2nd_ui::theme::dark().waiting`.
- `visual_check` compares against `t()` rule/rule2/hatch, the same theme the view draws with. It is consistent under any scheme.
- The sidebar totals test compares `totals_rows` against `t()`, which is the same source, so it is also consistent.

`TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 458 passed. The run also passes with the pin temporarily removed: the tests compare against `t()`, which follows the applied scheme. So the pin is belt-and-braces, not a fix for a failing test.

## Minor fixes
- **Minor 2:** `apply` calls `ctx.request_repaint()` when the theme changes.
- **Minor 3:** `t()` loads with Acquire and `set` stores with Release.
- **Minor 4 (correction):** the first report said the terminal grid was unchanged. That is wrong. The grid fill, default cells, block cursor and IME colours are unchanged (`term_bg` #09090b, `term_fg` #fafafa). These items drawn on the terminal did change in Dark, because `term()` is `dark()`:

  | Item | Old | New |
  |---|---|---|
  | Selection and unfocused cursor (surface) | #27272a | #24242b |
  | Placeholder text (faint) | #71717a | #91919d |
  | Exit message (dim) | #a1a1aa | #c4c4cc |
  | Current find-match glyph ink (bg) | #09090b | #0b0b0e |

- **Minor 1 (follow-up only, no change):** in Light, disabled ghost text (G3 #3f3f46) equals the enabled `dim`, so disabled ghost plates look enabled.

## Verification
- `cargo test --workspace --no-fail-fast`: 1170 passed, 0 failed.
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 458 passed.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo clippy --workspace --target x86_64-pc-windows-msvc -- -D warnings`: clean.
- `cargo fmt --all -- --check`: clean.
