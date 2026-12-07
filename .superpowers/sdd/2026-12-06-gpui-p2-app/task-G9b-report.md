# Task G9b report: Settings Accounts screen and Themes page

**Status:** DONE_WITH_CONCERNS (see Concerns). Branch `gp-g9b` in `/Users/admin/WebstormProjects/22nd-gp-g9b`. Not pushed and not merged.

**Commits:**
- `gpui-port` 9475523 was merged in as a fast-forward, at the coordinator's request. It brings in G5a, the G5a fix round and FW2.
- `159f947` app-gpui: Settings accounts screen and themes page. It ends with the Co-Authored-By trailer.

## What was built

### Main workspace (core only; egui unchanged)
- **`core::accounts::view`**: new methods, per the C10 carry ("prefer methods"). gpui never writes the dialogs' pub fields.
  - `AddDialog::set_label(&str)` and `AddDialog::take_fresh()`.
  - `RemoveDialog::take_fresh()`.
- New test: `add_band_takes_its_label_and_is_fresh_once`.

### app-gpui
- **`settings_window/hooks.rs`**
  - New field `SettingsHooks.accounts: AccountsFn`, which is `Rc<dyn Fn(&mut dyn FnMut(&mut AccountsPanel), bool /*wake*/, &mut App)>`.
  - New helpers:
    - `with_accounts(cx, f) -> Option<R>`: a read, or a change the page draws itself. It does not wake the pump.
    - `act_accounts(cx, f)`: runs `f`, then wakes the shell's pump.
  - Default: a `Rc<RefCell<AccountsPanel::disabled()>>`, so Settings works without a shell.
- **`shell/mod.rs`**
  - `accounts_hook(core)` is installed in `install_hooks`.
  - It runs `f` inside `SharedCore::with_mut`, on the panel only; nothing gpui runs inside. After the closure ends it calls `waker.wake()` when asked.
  - The login path: Log in → `ScreenEvent::Action(LogIn)` → `panel.act` queues the login → the pump wakes.
    - `tick` → `poll_accounts` → `WorkspaceCore::login_tab` → `fx.focus_window`.
    - `effects::apply` then activates the main window. Settings stays open.
- **`shell/pump.rs`**: when `shown_page == Accounts`, each pump turn defers `settings_window::refresh`. That is how account jobs, quota reports and login failures reach the page.
  - Only the Settings window redraws; the main window's idle renders are unchanged.
  - A mutation check confirms it is needed: removing it makes 2 accounts tests fail.
- **`settings_window/pages/accounts.rs`** (new):
  - **Snapshot and plan:**
    - `Snapshot::of(panel)` copies out the installed `ToolState`s, the `UsageModel`, busy, banner, problem and the open band.
    - The pure `plan(&ScreenModel, band) -> AccountsDrawn` mirrors egui's `accounts_screen::page`.
    - Drawing uses the G9a row kit.
  - **Page content:**
    - The notices card: "In progress", "Login failed" with Dismiss, and "Accounts unavailable".
    - One section per installed tool. Claude's section has the refresh note when quota is on, and the "MCP servers" info row with `MCP_NOTE`.
    - One block per login: system first, then accounts. Each block has:
      - a monochrome `kit::logo` (`fg`);
      - the name, and a detail line (`waiting` only for signed out);
      - "In use", or a Use button;
      - bars: label, level-coloured %, reset; or two grey `—` bars and the reason;
      - each diverged entry with Re-share;
      - Log in / Log out (signed in only) / Remove….
    - The "Add account" row.
    - "No tools found" when there are no tools.
    - The Options card:
      - the show-quota toggle and the warning-level dropdown, written to `settings.json` through the store;
      - Usage quota and Keychain switches, written to the service;
      - the footer row "Quota · updated hh:mm" with Refresh.
  - **Bands** (add / remove / log out):
    - Docked at the bottom of the Settings page column, over a scrim that takes clicks.
    - Layout: label column (kind, Doto title, caption), body lines with egui's texts and colours, then a foot with the hint, confirm and CANCEL.
    - The add band has a G1b `TextField`:
      - It is focused on the band's first frame.
      - Enter submits through `set_label` + `submit_add`.
      - Its Esc cancels the band.
      - An empty label shows the refusal.
    - Remove and log-out take the keyboard on a band focus handle, so typing never reaches the search.
    - A closed band hands focus back to the search field.
- **`settings_window/pages/themes.rs`** (new): egui's page.
  - Sections: "Dark mode" and "Light mode" cards with `section_marked`. The " · in use" mark goes on the list of the theme the window resolved; `TWENTY2ND_SCHEME` and Auto are included.
  - Cards: a preview in the theme's own colours ("Aa", the `~/` pill, the accent pill, 8 ANSI dots), a 2 pt accent ring when chosen, and the name (`fg` semibold when chosen, `dim` otherwise). Built-ins come first, then imported themes by name. A click runs `choose` through the store.
  - Import:
    - "Import…" calls `cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None })`. While the prompt is open the button is Disabled.
    - Files dropped on the window (`on_drop::<ExternalPaths>` on the Settings root) are imported only while the Themes page shows.
    - The status line uses egui's texts: Done in `dim`, Unsaved in `waiting`, Failed in `error`.
- **`settings_window/{mod.rs, nav.rs, pages/mod.rs}`**:
  - `PageCx` gains `accounts`, `themes`, `window` and `theme`.
  - `right_side` takes the window and appends the band overlay, and the column is `relative`.
  - The `SettingsView` additions:

    | Addition | Role |
    |---|---|
    | `accounts_page` / `themes_page` state | page state kept between frames |
    | `accounts_drawn()` / `themes_drawn()` | what the tests read |
    | `import_theme(path)` | imports one theme file |
    | `pick_theme_file()` | asks for a theme file to import |
    | the drop handler | imports dropped theme files (Themes page only) |
    | `dismiss` | on the Accounts page, Esc closes an open band first |

  - G5a's `shown_changed` render hook is kept (merged).
- **`rows.rs`**: a section mark now has the debug selector `section-mark-{slug}`.
- **`palette.rs`**: 33 G9b pairs appended (accounts blocks and bars, band, themes). All are ≥ 4.5:1 in Dark and Light.
- **`Cargo.toml`**: the `twenty2nd-usage` path dependency. It is already in core's graph; the lock gains 1 line.
- **Harness** (a new append-only `impl` block):
  - `answer_path_prompt(Option<Vec<PathBuf>>) -> Option<PathPromptOptions>`.
  - `drop_files(x, y, paths)`: `FileDropEvent::Entered` then `Submit`.

## Tests
- **`tests/accounts_screen.rs`** (16 tests):
  - All 13 from the brief: `cmd_comma_opens_the_screen_and_esc_returns`, `manage_in_the_popover_opens_the_screen`, `the_screen_lists_installed_tools_and_their_accounts`, `quota_shows_bars_where_known_and_a_dash_where_not`, `remove_needs_the_confirm_band`, `esc_closes_the_band_before_the_screen`, `log_in_on_the_screen_opens_a_login_tab`, `login_tab_focuses_main_window`, `a_login_that_cannot_start_leaves_the_screen_up_with_the_reason` (also checks Dismiss), `use_button_selects_account`, `quota_options_write_the_settings`, `a_band_in_the_settings_window_leaves_the_main_keyboard_alone`, `the_claude_section_carries_the_mcp_note`.
  - 3 extra: `leaving_the_page_cancels_the_band`, `add_band_takes_a_label`, `the_switches_call_the_service`.
  - Setup: the real shell rig (`open_rig`), plus a real `AccountsPanel` on a temp `AccountsHome` and a fake `$HOME` (probe → `None`). It has a `UsageService` with a fake fetcher, waking the core's waker. There is no network and no Keychain.
- **`tests/themes_page.rs`** (8 tests):
  - All 7 from the brief: `themes_page_lists_all_builtins`, `clicking_a_card_selects_it_in_its_list`, `in_use_marker_follows_the_resolved_scheme`, `imported_themes_appear_after_builtins`, `import_error_is_shown_in_error_colour`, `dropped_file_is_imported`, `unsaved_import_is_flagged`.
  - 1 extra: `import_button_asks_for_one_file`. It checks the prompt options and that a cancelled prompt changes nothing.
- **Unit tests:**
  - `pages::accounts::tests` (3): unknown report → dash bars, level colour, actions, option rows; no usage service; a banner replaces the tools.
  - `pages::themes::tests` (2): `chosen` falls back like the pair; page text contrast in every built-in.
- **GPUI Gate:**
  - fmt and `clippy --all-targets -D warnings` are clean, and `clippy --lib --bins` is clean.
  - `cargo test`: **253 passed, 0 failed**. Per binary: lib 81, accounts_screen 16, groups 18, harness 1, header 5, kit 12, settings_window 22, shell 13, sidebar 18, smoke 10, status_line 17, terminal 8, terminal_input 23, themes_page 8.
  - Both `tree` greps print nothing.
  - `build --release` was skipped (the dispatch rules allow release builds only for a hand-check binary).
- **Main Gate** (core was touched):
  - fmt and clippy ×3 (including Windows msvc) are clean; `check-standalone` is ok.
  - `cargo test --workspace --no-fail-fast`: 1811 passed, 1 failed, 8 ignored. The failure was the known `term` path artefact `header_names_the_alacritty_version_in_cargo_lock`. After touching `daemon/tests`, `term/tests` and `term/src/state.rs`, `-p twenty2nd-term` passed 154/154.
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 424 passed, 3 ignored.
- **Flakes fixed in my own tests:** imported themes live in one registry per process. Other tests' imports can lengthen the Dark list and push rows below the 620 pt fold. The card and import clicks now narrow the page with the search first.

## Concerns / deviations
1. **TDD order.** Both test files were written before the implementation, but I never ran them red: they did not compile until the API existed. Instead I ran a mutation check: dropping the pump's Settings refresh makes 2 accounts tests fail. The first real run caught one bug: after a band closed, the keyboard sat on a focus handle that was no longer drawn, so a second Esc did nothing. It is fixed: focus goes back to the search field.
2. **"Footer" in P38.** I read it as the Options card's last row ("Quota · updated hh:mm" + Refresh). If the owner meant something else, it is not drawn.
3. **Bands are mouse- and Esc-driven.** Cancel is not a focusable button; the band itself takes focus, so neither Enter nor typing reaches the search. In egui, Tab can reach Remove; here there is no Tab between the band's buttons.
4. **The pump refreshes Settings on every turn while the Accounts page shows** (wakes and timers only, never a loop). This is cheap, but it is a redraw of the Settings window per pump turn.
5. **Band look.** It is my own gpui drawing of egui's band: the label column, the Doto title, a 2 pt top rule in destructive red or `fg`, a black 35 % scrim, and CAPS buttons. G8 will build the main band; the two may want one shared widget later.
6. **Theme preview "Aa" / `~/`** use each theme's own colours (decorative, as egui). They are not in `contrast_pairs`; egui's `page_text_contrast` twin covers the page's own text.

## Owner hand checks
- Settings → Accounts, with real accounts in a temp home or `--real-home`:
  - the look against Rex and egui;
  - logo crispness at 1x and 2x;
  - bar widths, and reset text truncation at 640 pt.
- Log in: the main window comes forward with the login tab; Settings stays open behind it.
- Remove: the band docks at the bottom of the Settings page over the scrim; Esc closes the band, then Settings.
- Add: type a label with Telex in the band's field (G1b IME); Enter adds.
- Themes:
  - Import… opens the native Open panel (files only).
  - Dragging a `.theme` file from Finder onto the Settings window imports it.
  - The in-use mark follows the system appearance while Auto is set.

## Fix round 1

**Commits on `gp-g9b`:**
- `5bf26df`: merge of `gpui-port` a64dd56 (G10, G5b). The only conflict was `palette.rs`. Both sides are kept: the G9b pairs, then G10's `glass::contrast_pairs` and G5b's "tab ghost title". `shell/mod.rs` merged cleanly.
- `227deab`: the fixes below.

**Important 1: theme helpers moved to core, not copied.**
- New in `core::prefs::theme_store`:
  - `ImportStatus { Done, Unsaved, Failed }`;
  - `list_name(dark)`;
  - `import_status(store, path) -> (String, ImportStatus)`, which holds egui's exact texts;
  - `list(dark)` and `chosen(stored, dark)`.
- egui `settings_window/themes.rs` now uses them (through its `crate::theme_store` re-export). Its `Status` enum and all four copies are deleted. The status line maps `ImportStatus` to dim, waiting or error, as before; behaviour is unchanged.
- gpui `pages/themes.rs` uses the core helpers; its `StatusKind` is replaced by core's `ImportStatus`.
- Tests:
  - `chosen_falls_back_like_pair` now exists once, in core.
  - New core test `page_helpers_name_and_order_the_lists`: list names, list order and split, and the Failed and Done texts.

**Minor 2: accounts strings live in `core::accounts::screen`.**
- Constants: `SYSTEM_LOGIN`, `ADD_PROMPT`, `QUOTA_UNAVAILABLE`, `NO_TOOLS_NOTE`, `WARNING_LEVEL_NOTE`, `USAGE_QUOTA_NOTE`.
- Functions: `tool_title(tool)` and `log_out_message(&Account)`.
- Users:
  - egui `accounts_screen.rs`: its `display_name` is deleted.
  - egui `accounts_view.rs`: the add prompt and the log-out line.
  - core `view::row_name` (`SYSTEM_LOGIN`).
  - gpui `pages/accounts.rs`.
- egui's test fixture text in `settings_window/rows.rs` ("Yellow dot on ⚙") is left as it is: it is a test of the row kit.

**Minor 5: ⌘F is held while a band is open.** `FocusSearch` does nothing while an accounts band is open on the Accounts page.
- Test: `esc_closes_the_band_before_the_screen` now presses ⌘F and types "x" with the band open, and the query stays empty.
- Mutation check: with the guard removed, this test fails.

**Minor 7: log-out band.** `add_band_takes_its_label_and_is_fresh_once` also asserts `logout_dialog().take_fresh()` once.

**Carried (accepted):**
- #3: the pump refreshes Settings on each turn while Accounts shows.
- #4: there is no Tab between band buttons. Parity note for P38: it folds into G8's shared band widget later.
- #6: the band's scrim covers the page column and its header (back / forward and the title) but not the nav column. This is cosmetic.
- #8: no release build.

**Gates:**
- **app-gpui:** fmt and `clippy --all-targets -D warnings` are clean. `cargo test`: 278 passed, 0 failed (including G10 and G5b).
- **Main workspace:**
  - fmt, clippy ×3 (including Windows msvc) and `check-standalone` are clean.
  - core/design `cargo tree` prints no egui.
  - `cargo test --workspace --no-fail-fast`: 1814 passed, 0 failed, 8 ignored.
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 423 passed, 3 ignored. That is one fewer than 424 because `chosen_falls_back_like_pair` moved to core.
  - No flakes this round.
