# Task G3: clickable URLs, MVP (Rex parity row 3)

Branch `rx-g3` (worktree `D:/bai tap/22nd-rx-g3`), base gpui-port c61bb9e, then gpui-port 533d9f1 merged in
(no rebase). Not pushed.

## Design

Follows research.md section 5 G3 and the controller calls in g-batch.md.

Rex (public docs only): Settings > Terminal > Links has "Links that open apps" (ask / always / never) and
"Trusted links". The search keywords mention "command click, cmd click, open link" (`reference/mac-settings`
§ Terminal › Links). These things are **inferences**, because Rex does not document them:
- web links open without asking;
- the underline appears only while ⌘ is held;
- a plain click selects.

### Built

**Core, `crates/core/src/terminal/links.rs` (new).** It works on the shared `Screen` snapshot, so it needs no
engine-specific code.
- `links_in(&Screen) -> Vec<Link { start: Point, end: Point, url }>` uses the selection module's `Point =
  (col, row)`. Start and end are inclusive, in reading order. `link_at(&Screen, p)` reads only `p`'s logical line.
  `Link::contains(p)`.
- **Schemes:** `http://`, `https://`, `file://` and `mailto:`. They are case-insensitive, and they must start a
  word: not right after an ASCII letter or digit.
- **URL characters:** RFC 3986's ASCII set: letters, digits and `-._~:/?#[]@!$&'()*+,;=%`. Anything else ends the
  URL: a space, `"`, `<>`, a backtick, `|{}\` or any non-ASCII character.
  - This is my choice. A URL pasted straight into CJK text (`…/a中文`) stops at the CJK text.
  - IRIs with non-ASCII paths are therefore cut short. See "Later".
- **Trimming:** trailing `.,;:!?'"` is trimmed, and so is an unbalanced `)` or `]`.
  - The trimming repeats, so `(…Rust_(programming_language)).` keeps the balanced paren.
  - In Markdown, `[t](url)` drops the closing paren.
- **Soft wraps** are joined. A URL across a wrap is one link whose span covers both rows. A hard line end stops it.
- **Wide characters:** a wide character takes its two cells. Ghostty's spacer head (a wide character pushed to the
  next row) is stepped over, as in G4's word rules.
- **Concealed (SGR 8) cells** read as spaces, so hidden text never becomes a link.
- `open_decision(url, LinksOpenApps) -> LinkOpen { Open | Ask | Refuse }`:
  - `http` and `https` always open.
  - `file` and `mailto` follow the setting.
  - Anything else is refused. The detector never produces another scheme anyway.
- `ask_message(url)` gives the band's line, and `REFUSED_NOTICE` the Never warning.

**Setting:** `links_open_apps: Ask | Always | Never` (`LinksOpenApps`, serde snake_case), default Ask.
- It is **not written at Ask** (`skip_serializing_if`), so the settings-v1 fixture is unchanged.
- It is read per key: a wrong value or type gives Ask.
- It is in `Prefs`, and the shell and the Quick Terminal copy it into `TerminalState::links_open_apps`, as
  `copy_on_select` is.
- It is in the `diagnostics.rs` exhaustive destructure: the report line is `links_open_apps: Ask`.
- **Palette rows:** "Links that open apps: Ask / Always / Never" (`EnumValue::LinksOpenApps`, appended at the end).
  This keeps `settings_fields_are_covered` honest.
- **Settings window:** the Terminal page has a new "Links" section with a dropdown row, "Links that open apps"
  (`settings_nav::LINKS_OPEN_APPS`, added to `TERMINAL_EXTRA_LABELS`, so it is gpui-only and searchable).

**Ask dialog: the existing dialog band.** I reused the band; nothing new was invented.
- **Core:** it gains `Dialog::OpenLink { url }` and `DialogOutcome::OpenLinkConfirmed`.
  - `WorkspaceCore::ask_open_link(url)` opens the band. It never replaces another open dialog, because that
    dialog's scrim takes the clicks anyway.
  - The outcome moves the URL to `link_to_open`. `take_link_to_open()` hands it over once.
- **gpui:** `band/open_link.rs` draws it:
  - kind "open", title "open link", caption "in another app", tone Primary, icon `Link2`;
  - the line "Open file:///… in its app?" or "Open mailto:… in your mail app?";
  - the hint "esc cancels · enter opens", and the action `Action::OpenLink` ("open", Primary, appended at the end).
- **Keys:** the keyboard starts on the band root, as on the close band: Enter opens and Esc cancels.
- **Opening:** the shell's `band_act` drains `take_link_to_open()` after applying the outcome and calls
  `cx.open_url`.

**gpui view** (`crates/app-gpui/src/terminal/view.rs`, `element.rs`):
- `hovered` tracks the pane's gpui hover (`on_hover`), so a band or popover over the pane counts as off it.
- `link` is the link under the pointer while ⌘ is held. It is recomputed:
  - on pointer moves (`on_mouse_move`);
  - on ⌘ press or release (`on_modifiers_changed`, from `window.mouse_position()`);
  - on hover changes;
  - every frame in `prepare` (from `window.mouse_position()` and `window.modifiers()`), so output that scrolls
    under a still pointer is followed.
- No link is found during a drag, or outside the grid (a new `cell_exact` that does not clamp into the padding).
- **Underline:** the frame adds an underline in `theme.term_fg` to the link's cells, row by row (`row_span`).
- **Pointer cursor:** `GridScene.link` passes the rows to the element. Its prepaint inserts one `Hitbox` per row
  (`HitboxBehavior::Normal`), and its paint calls `set_cursor_style(PointingHand)` on each. The cursor is therefore
  right in the same frame, and it reverts as soon as the pointer leaves the cells.
- **⌘-click on a link** (`ev.modifiers.platform`, checked on the press):
  - the pane takes the keys, as on any press (focus, composition ended, copy mode left, the selection cleared);
  - `press` stays `None`, so no selection or drag starts;
  - nothing is written to the session;
  - on the first click only (`click_count <= 1`): web → `cx.open_url`; App+Always → `cx.open_url`; App+Ask →
    `TerminalEvent::AskOpenLink(url)` (the shell calls `core.ask_open_link`); App+Never →
    `TerminalEvent::LinkRefused` (the shell warns with `REFUSED_NOTICE`).
- **A plain click, or a ⌘-click off a link,** behaves exactly as before: G4's single, double and triple click and
  drag.
- **Mouse reporting modes.** 22nd never reports the mouse to the program: `Screen` has no mouse-mode field, and no
  mouse bytes are ever written. So whatever mode a program sets, plain clicks keep today's behaviour (they select),
  and ⌘-click still opens the link.
- **`TerminalEvent` lost `Copy`** (it is `Clone` now) because `AskOpenLink` carries a String. The only site that
  relied on `Copy` was a test's `push(*e)`, now `push(e.clone())`.

**Features flag: none.** All new behaviour is in app-gpui code:
- the core additions are pure functions;
- the setting is not written at its default;
- egui never constructs the new dialog variant.

So `gpui_only_commands_each_have_a_flag` and `PALETTE_ONLY` are untouched. No commands, chords or `actions!` were
added. Protocol stays 7.

**Why `crates/app/src/workspace_view.rs` (egui) changed, and why egui behaviour is unchanged.**
- `Dialog` is core's shared enum, and egui's `dialog_ui` matches on it exhaustively in three places: caption, band
  spec and body. Adding `Dialog::OpenLink` therefore needs arms there, or egui does not compile.
- I added three arms:
  - the caption "link";
  - a Primary/`Link2` spec;
  - a body that returns `DialogOutcome::Cancel`.
- They are unreachable in egui. Only `WorkspaceCore::ask_open_link` creates the variant, and only the gpui shell
  calls it, from a gpui `TerminalEvent`. egui has no link detection and never calls it.
- If the variant ever did show in egui, it would be dismissed at once, with nothing opened.
- No other egui line changed. Everything else egui shares is untouched or not reached:
  - `Anchored` and the selection;
  - the settings load and save: the new key is not written at its default, and egui ignores it;
  - the palette's setting rows, which egui does not list (`Features::NONE`, no `full_palette`).
- The egui crates compile under the workspace clippy gate, and `cargo test -p twenty2nd-ui` shows only the
  pre-existing font failure (see Gate).

### Left out, and why

- OSC 8 hyperlink targets: they need a `Screen` field and an appended proto change (protocol stays 7).
- Quick Look, and the trusted links list: controller call, "later".
- **The Quick Terminal with Ask:** the Quick Terminal window has no dialog band and does not subscribe to its view's
  events.
  - There, ⌘-click on a web link opens (it goes through `cx.open_url` in the view).
  - Always opens too.
  - With Ask or Never, a `file` or `mailto` link does nothing, and no warning is shown.
  - Wiring the Quick Terminal to the main window's band is a follow-up.
- **The hover underline colour** is `theme.term_fg` for every link, whatever the cell's own colour. It is not
  dimmed in an inactive pane. Research §4 lists "the colour on Glass" as a Mac judgement.

## Commits

- `ffa2d55`: gpui: ⌘-click opens links; ⌘-hover underlines them (Rex parity G3)
- `88bd98d`: Merge branch 'gpui-port' into rx-g3 (533d9f1, which brings G5, G6 and the docs).
  - There were no textual conflicts.
  - G3 appended to no list that G5 or G6 also touched (no commands, chords, Features or `PALETTE_ONLY`).
  - The Features count needed no change.

## Files

- New:
  - `crates/core/src/terminal/links.rs`
  - `crates/app-gpui/src/band/open_link.rs`
- Core:
  - `terminal/mod.rs`
  - `terminal/state.rs` (`links_open_apps`)
  - `prefs/settings.rs` (enum, field, load, `Prefs`, test)
  - `prefs/actions.rs` (`EnumValue::LinksOpenApps`)
  - `settings_nav.rs` (label)
  - `diagnostics.rs`
  - `models/controls.rs` (`Action::OpenLink`)
  - `workspace/dialogs_flow.rs`
  - `workspace/core.rs` (`link_to_open`)
  - `workspace/tests/dialogs.rs`
- gpui:
  - `terminal/view.rs`
  - `terminal/element.rs`
  - `band/mod.rs`
  - `shell/mod.rs`
  - `quick.rs`
  - `settings_window/pages/terminal.rs`
  - tests: `terminal_input.rs`, `band.rs`, `settings_window.rs`, `support/mod.rs` (harness: `hover_with`,
    `modifiers_change`, `click_with`, `opened_url`)
- egui: `crates/app/src/workspace_view.rs` (3 unreachable arms, explained above).

## Tests

**Red, then green (core, TDD).** I wrote `links.rs` with stub bodies and its tests first.
- `cargo test -p twenty2nd-core --lib terminal::links` then gave 1 passed and 12 failed: only "finds nothing"
  passed, because the stubs return nothing.
- After the implementation, all 13 passed. 14 pass now, with `refused_notice_names_the_setting` added.

Core link tests (`terminal::links::tests`):

| Test | What it checks |
|---|---|
| `finds_each_scheme_with_its_cells` | each scheme with its exact cells; a case-insensitive scheme, with the text kept as printed |
| `finds_nothing_without_a_known_scheme` | empty input; plain text; ftp/ssh; bare domains; a scheme with nothing after it; not at a word start; blank rows |
| `finds_several_on_a_line_and_on_several_lines` | 4 links over 3 rows, with their cells |
| `trims_trailing_punctuation` | each of `.,;:!?'"` trimmed; the same characters kept inside the URL; a port number |
| `keeps_balanced_parens_and_brackets_only` | Wikipedia `Rust_(programming_language)` bare, inside parens, and inside parens with a full stop; Markdown; `a[0]` |
| `stops_at_spaces_quotes_angles_and_non_ascii` | `<>`, an href, a backtick, `\|{}\` and `é` |
| `joins_soft_wrapped_rows` | a 3-row URL found from any of its cells; a hard end; trimming across a wrap |
| `counts_wide_characters_as_two_cells` | CJK before and after; an emoji before; a CJK character right after |
| `steps_over_a_spacer_head_at_a_wrap` | ghostty's SPACER_HEAD |
| `hidden_cells_never_link` | SGR 8 cells |
| `link_at_and_contains` | `link_at` and `contains`; points outside the grid |
| `web_links_always_open_and_app_links_follow_the_setting` | every scheme × policy; unknown schemes refused |
| `ask_message_names_the_url_and_the_app_kind` | the band's line for a file link and a mailto link |
| `refused_notice_names_the_setting` | the Never warning names the setting and the page |

Other core tests:
- `settings::links_open_apps_defaults_to_ask_and_is_not_written_at_ask`: the default; older files; each value;
  wrong values; Always and Never written and read back; Ask not written.
- `actions::every_bool_and_enum_setting_has_entries`: "Links that open apps" has 3 rows, Ask is current, and Never
  maps to the action. `settings_fields_are_covered` and `apply_toggles_and_sets` cover it too.
- `settings_nav::extra_labels_are_the_gpui_rows` and `nav_search_finds_the_gpui_rows` ("links that open" finds
  Terminal).
- `diagnostics` report test: `links_open_apps: Ask`.
- `controls` tests: `OpenLink` is Primary/`Link2` and not red.
- `workspace::tests::dialogs::open_link_band_hands_the_url_over_once_when_confirmed`
- `workspace::tests::dialogs::open_link_band_never_replaces_another_dialog`

gpui tests (written and cross-clippy'd, not run here):
- `tests/terminal_input.rs`:
  - `cmd_hover_marks_a_link_only_while_cmd_is_held`: no underline without ⌘; ⌘ pressed with the pointer still shows
    it; off the link hides it; ⌘ released hides it; ⇧⌘ counts; no bytes are written.
  - `cmd_click_opens_a_web_link_and_a_plain_click_still_selects`:
    - ⌘-click opens the link (trimmed of `).`) with no selection and no drag;
    - a ⌘ double-click opens nothing more;
    - a plain double-click selects the URL (copy on select) and opens nothing;
    - ⌘-click off a link clears the selection like a plain click;
    - no bytes are written.
  - `cmd_click_on_a_wrapped_link_opens_the_whole_url`: an 80-column row wraps the URL. ⌘ on row 2 marks the whole
    URL, and ⌘-click on row 1 opens it whole.
  - `cmd_click_on_an_app_link_follows_links_open_apps`:
    - Ask emits `AskOpenLink(url)` for file and mailto, and opens nothing;
    - Never emits `LinkRefused`;
    - Always opens;
    - no selection, no bytes.
- `tests/band.rs`, `open_link_band_opens_on_enter_and_not_on_esc`: the shell's band shows; Esc opens nothing; Enter
  opens the file URL once and closes the band.
- `tests/settings_window.rs`, `links_open_apps_dropdown_writes_settings`: the Terminal page dropdown
  (`links-that-open-apps-dd-*`) sets Never and Always, saves, and Ask is not written.
- `band/mod.rs` unit test, `an_open_link_band_asks_with_the_url_and_enter_opens`: the body, Enter, Esc, the focus
  ring, the tone and the identity.

## Gate (Windows, `CARGO_BUILD_JOBS=4`, `CARGO_TARGET_DIR=D:/bai tap/22nd-targets/g3`)

I ran the gate before the merge, then again after merging gpui-port 533d9f1. The results below are the post-merge
run; the pre-merge run gave the same results.
- `cargo fmt --all --check` passes at the root and in `crates/app-gpui`.
- `cargo clippy --workspace --all-targets -- -D warnings`: Finished, no warnings. I forced a re-check by touching
  core: Checking twenty2nd-core, twenty2nd-ui, twenty2nd.
- `cargo test -p twenty2nd-core --no-fail-fast`, with a temp `HOME`/`USERPROFILE`/`TWENTY2ND_HOME`, and
  `RUSTUP_HOME`/`CARGO_HOME` set to the real ones: **1045 passed, 8 failed**.
  - The 8 are exactly the known G30 failures: `shell_spec_adds_shim_env`, `daemon_exe_is_sibling`,
    `lock_refuses_second_holder`, `a_tool_on_the_login_path…`, `settings_fixture_round_trips_bytes` (the CRLF
    checkout of the fixture), `layout_pane_cwd_is_optional`, `layout_fixture_round_trips_bytes`,
    `plan_covers_every_leaf_in_order`.
- `cargo test -p twenty2nd-ui --no-fail-fast`: everything passes except `fonts::fallback_covers_vietnamese`.
  - It is **pre-existing**: I stashed G3 and ran it on the base commit, and it failed the same way. It also fails
    with the real HOME. `crates/ui` is untouched.
  - The two known failures the brief names (`typing_filters_…`, `whole_app_audit_at_scales`) did not occur in this
    crate's run.
- gpui cross-clippy (`crates/app-gpui`, `--all-targets --target aarch64-apple-darwin -D warnings`, shared
  `gpui-mac-check`): Finished, no warnings.
- Ghostty cross-clippy: not needed, because the term crate is untouched.

## Run on the Mac

```
cd crates/app-gpui
cargo test --test terminal_input cmd_
cargo test --test band open_link_band_opens_on_enter_and_not_on_esc
cargo test --test settings_window links_open_apps_dropdown_writes_settings
cargo test --lib band::tests::an_open_link_band_asks_with_the_url_and_enter_opens
cargo test --test terminal_input        # the whole file: G4 and drop tests, with TerminalEvent now Clone
```

Then run the usual GPUI gate and Ghostty gate from the handoff. Status: written and cross-checked, **not verified**
until the Mac run.

If `links_open_apps_dropdown_writes_settings` fails because the Links section lies below the Settings window's
visible area, scroll first, or move the test's window size up.

### Hand check (alacritty build, then `--features ghostty`)

1. **Underline only with ⌘.** Run `echo "see https://example.com/a?b=1 and (https://en.wikipedia.org/wiki/Rust_(programming_language))."`.
   Move the pointer over a URL: nothing changes. Hold ⌘: the URL underlines and the cursor becomes a pointing hand.
   Release ⌘ with the pointer still: the underline goes. Check that the Wikipedia link underlines up to `language)`,
   without the final `).`.
2. **Pointer cursor.** With ⌘ held, move the pointer off the URL onto plain text: the arrow (or I-beam) comes back
   at once.
3. **⌘-click opens.** ⌘-click each URL: the browser opens the exact URL. The pane gets focus. Nothing is typed into
   the shell, and no highlight is left.
4. **A plain click selects.** A plain click, double-click and drag on a URL behave as before G3: G4's word select
   takes the whole URL, and copy on select works. Nothing opens.
5. **Wrapped URL.** Make the pane narrow, or print a URL longer than the width. Hold ⌘ over either row: both rows
   underline. ⌘-click opens the whole URL.
6. **file:// ask dialog.** Run `echo file:///tmp/` and `echo mailto:me@example.com`, then ⌘-click each:
   - the band appears: "OPEN LINK", "Open file:///tmp/ in its app?";
   - Esc closes it and opens nothing;
   - ⌘-click again and press Enter: Finder opens /tmp, or the mail app opens.
7. **The other settings.** Set Settings → Terminal → Links → "Links that open apps" to Never: a ⌘-click on the file
   link shows the warning notice. Set it to Always: it opens with no band. Web links open in every case.
8. **Mouse-mode programs.** In `vim` with `:set mouse=a`, or in `htop`: a plain click selects as before (22nd sends
   no mouse events), and ⌘-click on a URL shown there still opens it.
9. **Look on Glass.** Check the underline colour (`term_fg`) on Glass and in an inactive, dimmed pane (research §4).

## Later

- OSC 8 targets: a `Screen` field and an appended proto change.
- Quick Look (⌘Y), using this detector.
- Rex's "Trusted links" list.
- **The Quick Terminal with Ask or Never:** route `AskOpenLink` and `LinkRefused` to the main window's band and
  notice. Today it does nothing silently there; web links and Always work.
- Non-ASCII (IRI) URLs: detection stops at the first non-ASCII character today.
- Links that begin above the viewport (a wrapped line whose start is in scrollback) are read from row 0, so the
  start of such a URL is missing. Like G4, this needs history rows.
- `https://a.io,https://b.io` (no space between) is found as one link.
- The hover underline colour could follow the cell's own colour or the accent.

## Fix round 1 (review `task-G3-review.md`, verdict Ready; Minors 1 to 6 folded in, 7 and 8 under Later)

Commit: `e97f48c`, "G3 fix round 1: hover survives typing, opens what is underlined, decoded file path". It is on
top of the gpui-port merge `88bd98d`.

### What changed

- **M1: the underline after typing, and in an unfocused pane.**
  - The pane div uses `.hover_listener_mode(HoverListenerMode::InputModalityIndependent)`, which the pinned gpui
    `ce8287d` has (`div.rs:1791`, `:1718`). A key press therefore no longer ends the hover.
  - `ModifiersChanged` follows only the focus path (`window.rs:7271`). So the shell's root div now has
    `.on_modifiers_changed(Shell::modifiers_changed)`, which calls `TerminalView::refresh_link(mouse_position, cmd)`
    on every pane view.
    - The shell's root is on the focus path whenever anything in the main window has the keyboard: a pane, the
      sidebar, the band or the launcher.
    - A pane that is not hovered returns at once.
  - The view's own handler still runs for standalone views.
  - Hover state reads ⌘ from the mouse-move event (`ev.modifiers`), and from `window.modifiers()` on hover changes
    and in each frame.
  - Gap that remains: when nothing in the window has focus, only the stage root hears the event. I have not seen
    this in the running app.
- **M2: open what was underlined.** `link_to_click`:
  - if `self.link` (what the last frame underlined) covers the clicked cell, that link opens;
  - if a different link is underlined, nothing opens and the click is a plain click;
  - only when nothing is underlined is `link_at` run on the fresh screen.
- **M3: the decoded file path.** In core, `links::file_target(url) -> Option<(host, decoded path)>` percent-decodes
  the path. Control characters become U+FFFD, so the band can never get a line break. `ask_message` builds the band
  line from it:
  - for a file link, `Open <decoded path> in its app?`;
  - then ` Link: <exact url>`, when the raw path differs from the decoded one or the host is neither empty nor
    `localhost`;
  - then ` It may run code.` for `.app`, `.command`, `.terminal`, `.tool` and `.sh`.
  - So `file:///Users/me/repo/setup%2Ecommand` reads "Open /Users/me/repo/setup.command in its app? Link:
    file:///Users/me/repo/setup%2Ecommand It may run code."
  - `mailto:` lines are unchanged.
- **M4: ⌘-click counted as a double-click.** The view keeps `link_opened` (the last press was a ⌘-link open).
  - A ⌘-click on a link opens unless `click_count > 1` and the previous press already opened a link.
  - So a ⌘ double-click still opens once, and a plain click followed quickly by a ⌘-click opens.
- **M5: no screen fetch without need.** `refresh_link` returns before `backend.screen()` when ⌘ is not held, the
  pane is not hovered, or a drag is under way (and clears a stale `link`).
- **M6: linear trimming.** `find_urls` counts the `(` `)` `[` `]` in the URL once and decrements the counts as it
  trims, instead of recounting for each trimmed character.

### Tests

**Core** (it ran here): `terminal::links` now has 16 tests, all passing.
- `ask_message_shows_the_decoded_file_path` (new) covers:
  - `%2E` and `%20`/UTF-8 escapes, with the exact link shown;
  - `.app/` and `.command` with the run-code warning;
  - a remote host;
  - `%0A` shown as U+FFFD;
  - bad escapes kept as written;
  - non-file schemes giving `None`.
- `ask_message_names_the_url_and_the_app_kind` is updated: a plain file link reads "Open /Users/me/a.txt in its
  app?", and `FILE://localhost/…` works.
- `trimming_a_long_run_of_parens_is_linear` (new): 50 000 `)` after a URL trims in well under 2 s, and a balanced
  run of 50 `(` and 60 `)` keeps 50 pairs.
  - I did not run it against the old code. The old trim is about 1.25e9 comparisons here, which would blow the
    bound in a debug build.

**gpui** (written and cross-clippy'd):
- `terminal_input.rs`:
  - `cmd_hover_marks_a_link_only_while_cmd_is_held` now types `x` before pressing ⌘ (M1), and expects only `x`
    written.
  - `cmd_click_opens_a_web_link_and_a_plain_click_still_selects` now checks that the second click of a ⌘
    double-click opens nothing, and then that a plain click followed by a ⌘-click counted as `click_count 2` opens
    the second URL (M4).
  - New: `cmd_click_opens_the_underlined_link_not_a_newer_screens` (M2). The screen changes under the pointer with
    no frame and no move, and the ⌘ press and release (new harness helper `press_release_here`) open the link that
    was underlined.
- `band/mod.rs` unit test: the expected line is now "Open /tmp/a.txt in its app?".
- Not covered by an automated test: an unfocused hovered pane in the full shell (M1's second half). That is a hand
  check.

### Gate (Windows, after the fix)

- `cargo fmt --all --check` passes at the root and in `crates/app-gpui`.
- `cargo clippy --workspace --all-targets -- -D warnings`: Finished, no warnings (Checking core, ui, app).
- `cargo test -p twenty2nd-core --no-fail-fast` (temp HOME): **1047 passed, 8 failed**. The 8 are the known G30
  failures.
- `cargo test -p twenty2nd-ui --no-fail-fast`: only `fallback_covers_vietnamese` fails. It is pre-existing: it also
  fails on the base commit.
- gpui cross-clippy (`aarch64-apple-darwin`, `-D warnings`): Finished, no warnings.

### Run on the Mac (in addition to the list above)

```
cd crates/app-gpui
cargo test --test terminal_input cmd_
cargo test --lib band::tests::an_open_link_band_asks_with_the_url_and_enter_opens
```

Hand check:
1. Run `echo https://example.com`, with the pointer resting where the URL will print. Press Enter, then hold ⌘
   without moving the mouse: the URL underlines.
2. Split the pane right and keep the keyboard in the left pane. Rest the pointer on a URL in the right pane and press
   ⌘: the URL underlines. Release ⌘: the underline and the hand go.
3. Run `echo file:///tmp/a%20b.command` (create the file first), then ⌘-click it: the band reads "Open
   /tmp/a b.command in its app? Link: file:///tmp/a%20b.command It may run code."
4. Click the pane, then quickly ⌘-click a URL in it: the URL opens.

### Later (from the review)

- **M7, the Quick Terminal with Ask or Never.** `QuickView` does not subscribe to its view's events, so a `file`
  or `mailto` ⌘-click does nothing there, silently. It fails safe, and it matches Quick dropping `PasteRefused` and
  `CopyCancelled`.
  - Follow-up: subscribe in `QuickView`, and route `AskOpenLink` and `LinkRefused` to the main shell's band and
    notice, or show a one-line notice in Quick.
- **M8, a URL cut off at the bottom of a scrolled-back view opens truncated.** A wrapped line that continues below
  the viewport is read only up to the last row, the same as the top-edge case.
  - It matches what is visible, so it is not a spoof.
  - Both edges need history rows. This is for the controller's KNOWN-GAPS.
