# Task 10 report: phase-3 check

Worktree /Users/admin/WebstormProjects/22nd-p3-t10, branch ui-p3-t10 (HEAD at start 8d06ca7, includes the phase-4 theme commits). One fix commit: 19080c4. Nothing pushed.

## Step 1: commands (all clean)
fmt --check; clippy --workspace --all-targets; clippy --workspace; clippy --workspace --target x86_64-pc-windows-msvc --all-targets; cargo test --workspace (app 723 passed, 3 ignored); TWENTY2ND_SCHEME=light cargo test -p twenty2nd (723 passed). Re-run clippy clean after the fix.
Environment note: the first workspace test run failed `twenty2nd-term state::tests::header_names_the_alacritty_version_in_cargo_lock`: the copied target/ held a test binary with the manifest path of worktree 22nd-p3-t7 baked in. `touch crates/term/src/lib.rs` fixed it; not a code defect (only affects worktrees that inherit a copied target dir).

## Step 2: RAM / CPU (release, 22nd-p3-t10 repo registered, 3 terminals, measure-rss.sh --no-build --idle 10)
Load: measured with `ps` total CPU 1.7-2.3 % (quiet; other agents were between cargo runs), load average ~10 from earlier work.
| run | 22nd RSS | daemon RSS | sum | idle CPU app / daemon |
|---|---|---|---|---|
| phase 2 baseline | 112.5 | 7.5 | 120.0 | 0.40 / 0.10 |
| Settings closed (10 s) | 112.5 | 7.6 | 120.1 | 0.20 / 0.10 |
| Settings open (10 s) | 114.4 | 7.6 | 122.0 | 0.20 / 0.00 |
| Settings open (30 s) | 114.5 | 7.5 | 122.0 | 0.26 / 0.06 |
RAM: +0 MB vs phase 2; Settings open +1.9 MB (limit +10). Idle CPU within 0.5 pp, not continuous.
Busy terminal (fake shell printing a line every 50 ms from .zshrc), Dark, 22nd frontmost (verified), 20 s, app CPU only; total machine CPU 85-225 % (other agents) during these runs, so indicative:
- cursor blink on, improve contrast off: 7.3 %
- blink off, improve contrast on (default): 5.65 %
- both off: 6.7 %
Phase 2 busy Dark focused: ~6.5-7.0 %. No regression visible beyond load noise (blink costs about +0.6 pp over contrast-only, within noise).

## Step 3: screenshots
Directory: /Users/admin/WebstormProjects/22nd-p3/.superpowers/sdd/2026-12-05-ui-refresh-p3/t10-screens/
- app-{dark,light}-{accounts,general,interface,terminal,shortcuts,notifications}.png (860x620 window) and ...-tall.png (window resized to 860x1040 to show the whole page).
- mockup-{dark,light}-{accounts,general,interface,terminal,keys,notify}.png (mockup v5 rendered headless, scrim and app chrome hidden).
- main-{tabs-left,tabs-below,panes-compact,header-hidden,text-large}-{dark,light}.png (main window, set through settings.json).

Differences vs mockup (owner decides; none changed):
1. Font: the app uses its monospace UI font everywhere; mockup uses a proportional font. Row structure, radii and card layout otherwise match.
2. Accounts: mockup shows quota rows with coloured bars, percentages and reset times, a second account, "Use" / "Log in" buttons, and one Options card with Add account / Refresh. App shows one row per provider with a thin empty bar (no credentials in the test home), an Add account row per card, and extra option rows (Usage quota, Read Claude token from Keychain, Quota refresh) not in the mockup; quota text "refreshes every 15 minutes" vs mockup "5 minutes".
3. Interface: mockup has colour-scheme preview cards (Auto/Light/Dark) plus Classic/Glass cards and "Tint with theme"; app has a segmented control (Phase 4 items absent by plan). No section title on the first card (same in mockup).
4. General: mockup has the update card, update channel and app-icon picker (phase 4); app page is Startup only (Reopen tabs, Keep awake, Data folder shows the temp path).
5. Terminal: font size 14 (mockup 13.5); cursor preview taller with the block cursor in text colour (mockup: accent blue) and is inside the card without a divider above "Cursor style".
6. Left list: nav icon squares are flat colours (mockup gradients); Themes entry absent (phase 4).
7. Search field: placeholder / typed text sits near the top of the field, not vertically centred with the magnifier icon (visible in every screenshot; typed text "abc" also shows an IME-style underline in one capture).
8. No hits ("abc"): list shows "No results", the page title stays, the page body is empty (rows are filtered out), as the plan intends but it reads as a blank page.
9. Large UI text: the sidebar header line "01 REPOS · 04 TREES · …PROJECTS" is clipped to "…JECTS" in Light (and tight in Dark).
10. Settings opened at launch by TWENTY2ND_OPEN_SETTINGS=1 sits behind the main window; the first screenshot of it was the main window. Pressing ⌘, brings it forward (screenshot script does this).

## Step 4: settings.json
- Changed Pane style and Tab bar position in the real app; settings.json appeared (version 1, sorted keys, no show_in_dock). Quit with ⌘Q, relaunched with the same data root, quit again: file SHA identical before and after (c3af9a5...), and the relaunched main window shows tab bar Left and Compact panes.
- Hand-broken file `{"font_size": "big", oops` -> app starts with defaults, `settings.json.bad` holds the original bytes, no settings.json until the next change.
- Wrong-typed / out-of-range / unknown keys (font_size "big", quota_warning_level 300, future_key {a:1}, tab_bar_position below, pane_style compact): after one UI change the saved file has font_size 14.0 (default), quota_warning_level 95 (clamped), future_key kept, tab_bar_position below kept.

## Hand checks (macOS, real app; Chrome kept stealing focus between commands, so every key/click step re-checked that 22nd was frontmost first)
- Typing while Settings is focused never reaches the terminal: pass. Typed text went into the search field when focused; with focus elsewhere in Settings ("echoLEAK123" + Return) the terminal showed nothing.
- ⌘W in Settings closes only Settings: pass (main window and process stay).
- ⌘, with Settings open: pass. From Settings: still one window. From the main window (main in front, Settings behind): Settings comes to front, still one window.
- ⌘Q from Settings: with the daemon (the normal case) the guard never asks (by design, `QuitGuard` is only enabled without a daemon): the app quits at once, Settings goes with it. In no-daemon mode (reached by a too-long TWENTY2ND_HOME so the daemon fails, then "Run without daemon") the "Quit 22nd?" prompt is an egui modal in the MAIN window, and it appeared hidden behind the Settings window (Settings overlaps the prompt's position). FIXED in 19080c4: ⌘Q in Settings also sends Focus to the main window; verified in the real app (prompt visible in front, Cancel keeps both windows, Quit exits). Not tested: that fix when the main window is minimized (winit's Focus may not un-minimize).
- Minimizing the main window while Settings is open: ⌘M does nothing in this app (no Window menu; app-wide, not Settings-specific). Using the yellow button (via accessibility): main minimizes, Settings stays open and visible. Daemon-mode ⌘Q with main minimized quits at once.

## Fix
19080c4 `settings: cmd-Q in Settings brings the main window forward so the quit prompt is not hidden` (host.rs, test extended in cmd_q_in_settings_asks_the_main_window_to_close).

## Cleanup
All apps and daemons I started were stopped (verified none left), temp data roots removed, target/release and the debug/windows targets deleted; nothing written to ~/.claude, ~/.codex or ~/.claude.json.
