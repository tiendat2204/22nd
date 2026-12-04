# 22nd UI refresh: color, usage bars, Rex-style tabs and panes, Settings window

Status: approved by the owner on 2026-12-04 (mockups 1–5).
Approved mockup: `docs/design/ui-refresh/mockup-v5.html` (open it in a browser; the
Settings window's left list switches pages, the top-right buttons switch dark/light).
The ⚙ quota popover is drawn in the earlier `docs/design/ui-refresh/mockup-v2-popover.html`
(open by default, bottom-left); v5 left it out, but it is part of the design (section 7).

## Why

The owner finds 22nd hard to read: the sidebar, the status line and the terminal text all
blur into one grey. The palette is zinc greys plus one green and one yellow, labels are
10 px `#71717a` on `#09090b`, sidebar text is 12 px and terminal text 12.5 px. The ACCOUNTS
block takes sidebar space for something the owner rarely touches, and quota shows as one
text segment (`CLAUDE week 84%`) with no sense of how close each limit is.

The owner wants the look and settings model of two apps they use daily:

- **Orca** for the usage bars in the bottom bar (provider icon, thin bar, percent, time to
  reset) and the settings gear in the sidebar footer.
- **Rex** (Superlogical, the Ghostty team) for colour that carries meaning (per-program
  icons, working/waiting/done status on tabs), the title-bar tab capsules, pane headers
  with buttons, rounded gapped panes, and a separate Settings window in the style of
  macOS System Settings.

Success: the owner can tell at a glance which agent needs them, how much quota is left
on each account, and which pane has the keyboard, without reading small grey text.

## Goals

1. Colour with meaning everywhere state exists (agent status, quota level, active pane,
   providers, repos).
2. Readable text: brighter labels, larger default text, a text-size setting.
3. Usage bars for every Claude and Codex account.
4. Accounts moved out of the sidebar into a ⚙ popover and a Settings page.
5. Rex-style tab bar and panes.
6. A Settings window with General, Accounts, Interface, Themes, Terminal, Shortcuts,
   Notifications pages.
7. A theme system: several built-in dark and light themes, Auto/Light/Dark, import of
   Ghostty and iTerm theme files.

## Non-goals

- Remote hosts, a server/client split, mobile apps, Lua scripting (Rex has them; not 22nd).
- An agent-control CLI (`rex run/send/wait`-like).
- Automatic restart of agents after a reboot (Rex's Program Resume). Worth doing later,
  separate design.
- Auto-installing updates. The update check only tells the owner a new version exists and
  links to the download page.
- Rex's "Remote Control" and "Client label" settings (no remote clients in 22nd).

## Anti-goals (fail even if it works)

- Never write to Claude Code or Codex config (`~/.claude`, `~/.codex`, `~/.claude.json`).
  Rex's `rex skill setup` installs hooks there; 22nd must not.
- Never log, print or store credentials or tokens. Quota tokens stay in RAM only, as today.
- Decoration colour that carries no meaning. Every hue maps to a state, a provider, a repo
  or the accent.
- Idle RAM above the existing target (≤ 150 MB app + daemon, `scripts/measure-rss.sh`).
- macOS-only features that break the Windows build. Everything must compile and work on
  both; where a platform lacks a feature (see Glass) the setting is hidden there.

## Constraints

- Rust, egui/eframe 0.38, same crates. New dependencies allowed where named below.
- Fonts stay IBM Plex Mono (terminal, mono UI) and Doto (titles). The Settings window uses
  the platform UI font look of the mockup (Inter in the mockup); the builder may use Plex
  Sans or the bundled Plex Mono if adding a font costs too much RAM. Builder's call.
- Design tokens stay in `crates/ui/assets/design.tokens`; themes become token sets.
- Real logos only: the Claude mark and the OpenAI mark for Codex, from the SVGs in
  `docs/design/ui-refresh/`. They identify which tool runs; no other brand use.
- The owner approved replacing 22nd's square-corner style with Rex's rounded corners
  (capsule tabs, 10–12 px window and pane radius, 6–8 px rows). Doto titles and the dark
  default stay.

## Approaches considered

- **A. Colour only where it means something.** Status dots, provider icons, quota bars,
  active-pane border, ⚙ replaces ACCOUNTS. Fast, but small dim text stays.
- **B. A plus a readability pass.** Brighter labels, +1–1.5 px text, one blue accent,
  dimmed inactive panes, Settings with groups.
- **C. B plus a theme system.** Several themes, light/dark/auto, text-size control.

The owner chose **B + C**, with the Rex tab/pane/Settings model on top.

## The design

### 1. Palette and themes

- A `Theme` is a full token set: window bg, pane bg, inactive pane bg, card, surface,
  rules, fg/dim/faint, selection, accent, running/waiting/error, provider colours, and the
  16 ANSI colours plus terminal fg/bg/cursor.
- Built-in dark themes: **22nd Dark** (default), **High contrast**, and three more
  (mockup names: Đêm Sài Gòn, Rêu, Hổ phách). Built-in light: **22nd Light** (default
  light) and three more (Giấy, Bạc hà, Sương). Values in the mockup's `card(...)` calls
  are the starting point; the builder tunes them for contrast.
- 22nd Dark values, from the mockup: bg `#0b0b0e`, window `#0e0f13`, pane `#16181d`,
  inactive pane `#13151a`, fg `#f4f4f5`, dim `#c4c4cc`, faint `#8b8b96`, accent `#3b82f6`
  (`#60a5fa` for text on dark), running `#4ade80`, waiting `#facc15`, error `#f87171`.
- Contrast rule: all body text ≥ 7:1 on its background, labels and faint text ≥ 4.5:1.
  A unit test checks every built-in theme. The rule applies to text at full strength; inactive-pane
  dimming (section 5) deliberately lowers contrast, is adjustable from 30 % to 100 % (100 %
  = off), and is exempt.
- Scheme: Auto (follow the OS), Light, Dark. Each of Light and Dark has its own chosen
  theme (Rex model).
- Import: Ghostty theme files (`key = value`: `background`, `foreground`, `palette = N=#hex`,
  `cursor-color`, `selection-background`) and iTerm `.itermcolors` (plist). Imported
  themes go to the Light or Dark list by background luminance, are stored in the data
  root, and derive UI colours (panels, rules, dim text) from bg/fg; accent = ANSI blue.
- "Tint with theme": UI surfaces take a slight hue from the theme bg.
- "Improve text contrast" (Terminal page): when a cell's fg/bg contrast is below 3:1,
  shift fg lightness until it reaches 3:1. Default on.

### 2. Status colour (agent state)

Uses the states 22nd already tracks (running, waiting on you, idle, done).

- Running: green spinner. Waiting: yellow dot with a soft halo. Done: green dot.
  Idle: faint grey dot.
- Shown on: every tab capsule, every pane header, every worktree row in the sidebar, the
  sidebar counts block (spinner/dot + label + count), the status bar pills.
- Setting: "Status on tabs" on/off.

### 3. Icons

- Line icons (Lucide shapes, drawn as egui paths or rasterised SVG; builder's call) for
  shell, folder, git branch, gear, help, split right/down, maximize, close, plus, search,
  sidebar toggle, chevrons.
- Claude and OpenAI logos from the SVGs, rasterised once per size (new dependency allowed:
  `resvg`/`usvg`, or egui_extras' svg loader).
- Each repo gets a rounded square in one of 8 fixed hues, chosen by a stable hash of the
  repo path; the owner can't pick it in this version.
- Tab capsules show the program icon in a small tinted rounded square.
- Setting: "Coloured tab icons": Always / Active tab only / Never.

### 4. Tab bar (Rex)

- Tabs live in the title bar: traffic lights (macOS) / the existing custom frame
  (Windows), then a sidebar-toggle icon, then the tab capsules, then ＋, then right-side
  icons (status pill and ⌘ palette in the mockup; the builder may put the launcher there).
- Capsule: 30 px tall, fully rounded, program icon square, **title**, status mark,
  close on hover. Active capsule lighter with a soft shadow.
- Title: the terminal title the program sets (OSC 0/2, already captured), trimmed; for
  agents this is their task summary. Fallback: the existing session name logic in
  `tabs.rs`.
- Interface setting "Tab bar position": Above (default, title bar) / Left / Right /
  Below. Left/Right render tabs as a vertical list beside the panes. "Tab bar behaviour":
  Always show / Show on hover / Hidden (shortcuts still work).
- Existing tab behaviour stays (groups, drag to reorder, merge on group close).

### 5. Panes (Rex)

- Rounded (11 px), no border, 8 px gap, pane bg lighter than window bg.
- Pane header: program icon, title (same source as the tab), status text and mark, then
  buttons: split right, split down, maximize/restore, close. Buttons run the existing
  commands.
- Active pane: 1.5 px accent outline (setting: Accent / White / Off).
- Inactive panes: content drawn at reduced opacity (setting, default 55 %).
- "Pane style": Comfortable (padding 16 px, header 36 px) / Compact (padding 8 px, header
  26 px). "Pane header": Always show / Show on hover / Hidden.
- Terminal text default 14 px / 22 px line; "Terminal font size" setting; ⌘+/⌘− (Ctrl+
  on Windows) change it live.

### 6. Sidebar

- No dividing border; it sits on the window bg.
- WORKTREES title, repo rows with coloured folder squares, worktree rows with branch
  icon, Δ (yellow when dirty) and status mark; the selected row is an accent-tinted
  rounded row.
- Counts block: Running / Waiting / Done with their marks.
- Footer: ⚙ (opens the quota popover; badge dot when a quota is over the warning level or
  an account needs attention), ? (help), and the active account per provider (logo +
  name).
- The ACCOUNTS block is removed from the sidebar.
- "UI text size": Small / Medium (default, 13 px) / Large.

### 7. Usage bars

- Status bar: one group per provider that has a selected account: logo, 5 h bar + %,
  time to reset, weekly bar + %, time to reset. Bars 46×6 px, rounded.
- Colour by level: < 60 % green, 60–85 % yellow, > 85 % red (also the percent text).
- ⚙ popover ("Accounts & quota"): per provider, the active account with every window
  (5 h, week, per-model week) as full-width bars with time to reset; account picker;
  "Manage accounts" and "Open Settings" buttons; last refresh time and a refresh button.
- Accounts page in Settings: every account of every provider, each with its bars, Use /
  In use, plus options: show quota in status bar (on), warning level (80 %), log in,
  refresh.
- Data: existing `twenty2nd_usage` reports (`5h`, `week`, per-model weekly, `resets_at`).
  No new data sources.

### 8. Settings window

- A separate native window (egui viewport), opened by ⚙ → "Open Settings", ⌘, (Ctrl+, on
  Windows), or the launcher. One instance; reopening focuses it.
- Left column: search box (filters rows by label across pages and jumps to the first
  hit), a Daemon status row (Running / not running, terminal count), then the pages with
  coloured rounded-square icons: Accounts, General, | Interface, Themes, | Terminal,
  Shortcuts, Notifications.
- Right: back/forward pill, page title, content as cards of rows (toggle, segmented
  control, dropdown, button), Rex/macOS style.
- Pages and rows (labels in Vietnamese in the mockup; the app's UI language stays English
  unless the owner asks; builder translates labels to English):
  - **General:** update card (up to date / update available, last checked, Check now,
    link to the download page), update channel Stable / Preview (Preview = GitHub
    pre-releases), app icon (Auto, Night, Paper, Blue-violet, Terminal), show icon in
    Dock (macOS) / taskbar (Windows), reopen tabs and panes on launch, keep the machine
    awake while agents run, data folder (read-only path, click reveals it).
  - **Accounts:** section 7.
  - **Interface:** colour scheme Auto/Light/Dark; interface style Classic/Glass; tint
    with theme; UI text size; tab bar position and behaviour; status on tabs; coloured
    tab icons; pane style; pane header; active-pane outline; inactive-pane dimming.
  - **Themes:** Dark mode row and Light mode row of theme cards (Aa, `~/`, accent pill,
    8 palette dots), "in use" marker, Import Ghostty/iTerm theme.
  - **Terminal:** font size, improve text contrast, font (Plex Mono only for now; the
    row shows it), cursor style Block/Bar/Underline, cursor blink.
  - **Shortcuts:** read-only list of the platform shortcut table for now.
  - **Notifications:** notify when an agent waits, when it finishes, Dock badge, sound.
    These map to what `twenty2nd_notify` already does; rows for anything it can't do yet
    are left out, not shown disabled.
- Settings persist in `settings.json` in the data root, versioned, written atomically,
  read at start; unknown keys kept. Changes apply live.

### 9. Interface style: Glass

- Glass = translucent sidebar and title bar over a blurred desktop (macOS vibrancy,
  Windows 11 Mica/Acrylic). New dependency allowed: `window-vibrancy`.
- Needs a spike first: eframe transparent window + vibrancy + egui drawing the panes
  opaque on top, and its RAM/GPU cost. If the spike fails on a platform, the Classic/Glass
  row is hidden there. Classic is the default.

### 10. Update check

- On launch (at most once a day) and on Check now: GitHub Releases API
  `repos/tiendat2204/22nd/releases/latest` (or the newest pre-release for Preview). No
  auth, no data sent beyond the request itself. Compare with the running version.
- Update available: the General card says so with Download (opens
  https://tiendat.work/22nd) and the ⚙ badge shows.
- Off switch: "Check for updates automatically" row.

### 11. App icon

- Variants drawn as PNG sets at build time. Auto follows the scheme. Applied at runtime
  (macOS `NSApplication.applicationIconImage`; Windows window/taskbar icon). The bundle's
  Finder/Explorer icon stays the default.

## Phasing (for the plan)

1. Tokens → `Theme`, built-in 22nd Dark/Light, contrast test, Auto/Light/Dark, text sizes;
   icons + logos; status colour everywhere; sidebar restyle; ACCOUNTS → ⚙ popover; usage
   bars.
2. Rex tab bar (title bar capsules, titles) and panes (header, buttons, gaps, outline,
   dimming, comfortable/compact).
3. Settings window and `settings.json`, with the General (launch rows, data folder),
   Accounts, Interface (without Glass), Terminal, Shortcuts and Notifications pages.
4. Themes page with all built-ins and Ghostty/iTerm import; update check; app icon
   variants; Glass spike and, if it passes, Glass.

Each phase ships on its own and keeps both platforms building and tests green.

## Left to the builder

- How icons are drawn (paths vs rasterised SVG), as long as they are crisp at 1× and 2×.
- Exact colour values of the extra built-in themes, within the contrast rule.
- Which font the Settings window uses (see Constraints).
- Module layout (e.g. `settings_window.rs`, `theme.rs` growth, `icons.rs` in `crates/ui`).
- Animation details (spinner speed, hover fades), kept cheap on idle CPU.

## Calls made after the builder check (owner to confirm while reading)

1. **Settings window:** a real second native window (eframe deferred viewport). The
   settings state is shared through an `Arc<Mutex<Settings>>`, and changes reach the main
   window on its next frame. If the spike in phase 3 finds a blocker on either platform
   (focus, the Windows custom frame, or more than +10 MB RAM), fall back to an in-window
   sheet with the same layout (a full-height overlay with the same left list and cards).
   The owner sees the same pages either way.
2. **Accounts code:** keep the existing login, picker and manage flows and their tests
   (`accounts_panel.rs`, `accounts_screen.rs`, their tests, `fix_tests.rs`). Move them:
   - the sidebar block becomes the ⚙ popover;
   - `accounts_screen` becomes the Settings Accounts page.

   Restyle only. Remove the sidebar region math for the ACCOUNTS block (`accounts_h` in
   `sidebar.rs`).
3. **Windows title bar:** the custom frame already exists (`chrome.rs` `frame_layout`).
   The tab capsules go into its title row, and drag regions stay where nothing is
   clickable.
   - Tab bar position Left/Right/Below and the Hidden behaviour come in phase 3, not
     phase 2.
   - In Left/Right, the title row keeps the traffic lights / window buttons, the sidebar
     toggle and the drag area. Only the tabs move.
   - Hidden keeps a 12 px drag strip.
4. **Settings files:**
   - `settings.json` (new) holds only the new UI settings.
   - `notify.json` stays the source of the Notifications rows and keep-awake. It is not
     migrated, because the daemon and notify code read it.
   - `layout.json` already restores tabs; "Reopen tabs and panes on launch" only toggles
     whether it is read at start.
5. **Notifications page:** only the rows `NotifyConfig` supports. These are notifications
   on/off, notify for Claude, notify for Codex, and keep awake (keep awake is shown on
   General, not here). Per-event (waits/finishes), Dock badge and sound are left out until
   `twenty2nd_notify` supports them.
6. **Bars:**
   - **Which windows:** windows are picked by the `label` strings already defined in
     `twenty2nd_usage` (`LABEL_5H`, `LABEL_WEEK`). Per-model windows (Claude) only appear
     in the popover and the Accounts page.
   - **Missing or failed reports:** an `Unknown` report or a failed fetch shows a grey
     empty bar with "—". If no `resets_at` is given, the reset time is left off.
   - **Refresh:** keeps today's interval. "Last refresh" is the time of the last
     successful report.
7. **Dimming and contrast in the terminal:**
   - **Dimming:** colours are pre-mixed toward the pane background at paint time, with a
     small cache keyed by (colour, level). It applies to the pane body only, not the
     header, the selection or the cursor.
   - **Improve contrast:** computed per (fg, bg) pair and cached for each theme. Idle CPU
     must not rise measurably (`measure-rss.sh` idle CPU).
8. **Titles:** `title` is already part of the session info in the protocol
   (`proto/src/msg.rs`) and is used in `tabs.rs`, so it survives reconnects and needs no
   protocol change.
   - Trimming strips leading spinner or status glyphs (`✢ ✳ ✶ ✻ ✽ ⠋…` and similar) and
     whitespace.
   - Shell titles keep today's last-path-component rule.
9. **Glass:** the row is hidden until the phase-4 spike passes, and stays hidden on any
   platform where it fails.
10. **Themes:**
    - A runtime `Theme` replaces the colour consts. Today's tokens become the 22nd Dark
      values, and the consts are removed as call sites move to `theme()`.
    - Each theme has `accent` and `accent_text` tokens.
    - The contrast test covers the built-ins. Imported themes are auto-corrected instead
      (dim/faint UI text is adjusted until it passes) and are never rejected.
11. **Update check:**
    - Uses the system `curl` the way `twenty2nd_usage` already does (curl.exe ships with
      Windows 10 1803+), so no new HTTP dependency.
    - Compares the release tag `vX.Y.Z` with `CARGO_PKG_VERSION`. Preview means the newest
      release, pre-releases included.
    - The repo is public with tagged releases (`v0.1.0`).
12. **Small ones:**
    - Keep-awake is `NotifyConfig.keep_awake`.
    - The "Show icon in Dock/taskbar" row is dropped: hiding the Dock icon conflicts with
      the app menu, and the owner didn't ask for it.
    - The app icon variants are drawn by the builder from the existing "22" Doto mark
      (`scripts/icon/`), with the colourways shown in the mockup.
