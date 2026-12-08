# Rex UI/UX parity, round 3: what is still left (gpui-port @ ca58f5f, 2026-12-08)

Research only. No code was changed and no cargo was run.

**Rex sources.** Rex's public docs only: all of `https://www.superlogical.com/rex/docs/llms-full.txt`
(13,558 lines, read in full for the UI pages: what-is-rex, session-restore, config, keyboard-shortcuts,
key-sequences, key-modes, custom-ui, agent-skill, program-status, reference/mac-actions, reference/mac-settings,
reference/events, reference/api § server, and the iOS reference pages for patterns) and the public homepage
text. No Rex binary or resource was inspected.

**Citations.**
- `docs/<path> § <section>` is shorthand for `https://www.superlogical.com/rex/docs/<path>`, at that heading.
- Items in mac-actions are rows of its tables (Window, App, Session, Tab, Pane, Keys, Find, View, Settings).
- Anything not stated in the docs is marked **inference**.

**22nd sources.**
- Paths are relative to the repo, and line numbers are at ca58f5f.
- F3 (copy mode, branch `rx-f3`) and F5 (Quick Terminal, branch `rx-f5`) are not merged yet. They are judged
  from their branches and reports.
- The pinned gpui source is the cargo checkout of rev `ce8287d`, called `gpui@ce8287d` below.

**Not re-proposed.** These are already decided or tracked elsewhere:
- everything in `docs/research/2026-12-07-rex-adopt.md` D1–D10;
- survey batch (b) and batches E1–E7 and F1–F7;
- kitty keyboard (owner: not now);
- Lua, remote hosts, the agent CLI, floating panes and cursor shaders (all skipped before);
- the gaps G01–G85 that already have an owner or a fix recipe. They are referenced, not repeated.

## 1. Summary

The agent-status core matches Rex. What is left is mostly what happens under the user's hands in a pane: typing,
pasting, clicking and selecting.

- **Text-editing keys.** Rex's default bindings send keys for ⌘⌫, ⌘←, ⌘→, ⌥← and ⌥→. In 22nd every ⌘ chord
  is dropped, and ⌥← loses its Alt, so editing a long Claude prompt is clumsy.
- **Paste.** Pasting a copied file types only its name. Pasting a screenshot does nothing.
- **Links.** No URL in the terminal can be clicked.
- **Selection.** A double-click or triple-click selects nothing (G55).
- **Small gaps.** Each of these is about 1 day:
  - keyboard scrollback (⌘PgUp, ⌘Home, ⌘End);
  - ⌘0 to reset the font size, ⌃Tab to change tabs, ⌃⌘F for full screen;
  - Rename Tab, using the palette as a text prompt (Rex's custom-UI pattern);
  - Change Theme… in the palette;
  - Autobalance Splits.

The next batch (§5) takes 8 of these. All but links and paste-image are S.

Bigger items wait for the Mac or for an owner call:
- copy mode v2;
- directional pane keys (the chords clash with 22nd's group and worktree chords);
- OSC 52;
- font choice;
- Option-as-Alt (needs a gpui patch);
- Quick Look;
- multi-window.

## 2. Table (sorted by value / effort)

Value is for an agent workflow: several Claude Code or Codex panes per worktree. Effort: S ≤ 2 days,
M ≈ 1 week, L > 1 week.

| # | Rex feature (doc page § section) | 22nd today (file:line or "missing") | User value for an agent workflow | Effort | Risk | Recommendation |
|---|---|---|---|---|---|---|
| 1 | **Text-editing keys in the terminal.** The default shortcuts of Send Key are `cmd+backspace`, `cmd+left`, `cmd+right`, `alt+left` and `alt+right` (`reference/mac-actions` § Pane, "Send Key"). The bytes each one sends are not documented: **inference**, ⌘← = ^A, ⌘→ = ^E, ⌘⌫ = ^U, ⌥← = ESC b, ⌥→ = ESC f, as in iTerm's and Ghostty's macOS defaults | **missing.** On Mac every ⌘ chord belongs to the app and is never typed (`crates/core/src/terminal/input.rs:64-67` `is_app_chord`). So ⌘←, ⌘→ and ⌘⌫ do nothing. Alt is dropped on keys that encode as escape sequences (`crates/term/src/input.rs:62-64`), so ⌥← sends a plain `ESC[D`. ⌥⌫ already sends ESC DEL. Text fields have these keys (`crates/app-gpui/src/kit/text_field.rs:69-87`) but terminals do not | **High.** Editing a multi-line Claude or Codex prompt, or the shell line, is the most frequent thing a user does | S | Low–medium. A full-screen program that wants CSI 1;3D gets ESC b. That is the same trade-off iTerm makes. Leave keys alone in copy mode | **Now** (G1) |
| 2 | **Pasting files and images types their paths.** Rex makes "files … dropped on or pasted into a terminal" readable by the server (`reference/api` § server, `server.apple.grant_file_access`). Insert File… and Insert Photo… "type their paths" (`reference/mac-actions` § Pane). Turning a pasted *image* into a temp file is **inference** | **partial.** Dropped files are done (E4, `crates/app-gpui/src/terminal/view.rs:873`). Paste reads only `ClipboardItem::text()` (`view.rs:817`). `text()` prefers the pasteboard string over the file paths (`gpui@ce8287d` `crates/gpui/src/platform.rs:3368-3382`). For a Finder copy that string is the file name (**inference**). An image-only clipboard yields `None`, so nothing happens | **High.** "Look at this screenshot" or "read this file" to Claude without a drag | S (paths) + S (image) | Low. Reuses E4's quoting and refusals. Temp images need 0600 files and cleanup | **Now** (G2) |
| 3 | **Clickable links.** Settings > Terminal > Links: "Links that open apps" (ask / always / never) and "Trusted links". The search keywords include "osc 8, command click, cmd click, open link" (`reference/mac-settings` § Terminal › Links). The event `terminal.url_clicked` fires when "You click a link a program printed" (`reference/events` § Terminal Events) | **missing.** No URL code exists in `crates/app-gpui/src/terminal/`. OSC 8 targets never reach `Screen`: the engines parse them (`crates/term/src/engine/ghostty/render/tests.rs:159`), and the handoff drops them (`crates/term/src/state.rs:388`) | **High.** Agents print PR links, CI links, docs links and localhost URLs all day | M | Medium. Detection must trim punctuation and join wrapped rows. A plain click must still select | **Now** (G3; MVP regex, OSC 8 later) |
| 4 | **Double-click selects a word, triple-click a line.** Not stated in the Rex docs (**inference**: standard in libghostty apps). Rex's copy-on-select is documented (`reference/mac-settings` § Terminal › Selection) | **missing.** This is gap G55. `on_mouse_down` ignores `click_count` (`crates/app-gpui/src/terminal/view.rs:838-845`) | **High.** Copying a path, hash or id out of agent output | S | Low | **Now** (G4) |
| 5 | **Rename Tab and Rename Pane** (`reference/mac-actions` § Tab, "Rename Tab"; § Pane, "Rename Pane"). The palette can ask for text (`customize/custom-ui`, `rex.ui.input`) | **missing.** `display_title` has no user label (`crates/core/src/models/tabs.rs:66-77`). The launcher has no text-input mode (`crates/core/src/launcher.rs:40-51` `Target`). E1 covers agents that report a 7501 `title`. 22nd's Claude hook sends none (survey item 21) | **Medium–high.** With 5 or more agents, "auth", "tests" and "migration" beat five "✳ Claude Code" tabs | S–M | Low | **Now** (G6) |
| 6 | **Keyboard scrollback.** Scroll Page Up/Down ⌘PgUp/⌘PgDn, Scroll to Top/Bottom ⌘Home/⌘End, Scroll by Lines/Pages (`reference/mac-actions` § Pane) | **missing.** Only the wheel scrolls (`crates/app-gpui/src/terminal/view.rs:624` `scroll_with`). There is no Command (`crates/core/src/commands.rs:8-74`). The backend already has `scroll` / `scroll_to` (`crates/client/src/backend.rs:64,96`) | Medium. Reading long agent output without the trackpad | S | Low | **Now** (G5) |
| 7 | **Standard chords:** Reset Font Size ⌘0 (§ View), Show Next/Previous Tab ⌃Tab / ⌃⇧Tab (§ Tab), Toggle Full Screen ⌃⌘F (§ Window), Select All in Pane (§ Pane). All in `reference/mac-actions` | **missing.** `digit()` starts at Num1 (`crates/core/src/commands.rs:291-296`), so ⌘0 does nothing. `mac_command` returns None for any chord with Ctrl (`:306-308`), so ⌃Tab types a Tab. The Window menu has no Full Screen item (`crates/app-gpui/src/menu.rs:141-144`; G84 "no zoom reset"). gpui has `Window::toggle_fullscreen` (`gpui@ce8287d` `window.rs:7614`). ⌘A does nothing in a pane | Medium. Muscle memory from every other Mac terminal | S | Low. Chords are free in 22nd (checked against `mac_command`) | **Now** (G5) |
| 8 | **Change Theme…** with a name to fuzzy-match, or a picker (`reference/mac-actions` § View, `client.theme.change`) | **missing.** `SettingAction` has only `Toggle` / `Set` (`crates/core/src/prefs/actions.rs:287-292`). Survey item 37 is still open | Medium. Quick dark/light theme swap for screen sharing and readability | S | Low | **Now** (G7) |
| 9 | **Autobalance splits:** "Evenly resize a tab's panes when one opens or closes, keeping dividers you drag" (`reference/mac-settings` § Interface › Splits & Focus) | **missing.** E3 built only the manual Balance Splits (`crates/core/src/workspace/panes.rs:318` `balance`) | Medium. Opening a third agent pane makes no sliver panes | S | Low. The "keeping dividers you drag" rule needs a per-split flag | **Now** (G8) |
| 10 | **Context menus** on tab capsules, pane headers and the terminal. Not in the Rex docs (**inference**). The homepage hero shows a "…" overflow on the selected sidebar row (observed in the earlier research, B2) | **partial.** Right-click works on sidebar rows only (`crates/app-gpui/src/sidebar.rs:823,1010`). G70 lists "right-click menu" for sidebar tabs as later | Medium. Makes the palette-only commands (Mute, Mark unread, Balance, Best fit, Rename) reachable with the mouse | S–M | Low | **Now as a stretch** (G9). Owner may prefer later |
| 11 | **Tab filter in the sidebar:** Focus Tab Filter ⌥⌘F, "filter search … sidebar activity tabs sessions hosts" (`reference/mac-actions` § View) | **missing.** `crates/core/src/models/sidebar.rs` has collapse (`:114`) but no filter | Medium with many worktrees and repos | S–M | Low | Later |
| 12 | **Copy mode, the rest of Rex's set:** counts; W B E ^; ⌃b ⌃f ⌃y ⌃e; { }; f t ; ,; `o` to swap ends; `D`; ⌃v block selection; `/` and `?` with `n` / `N` inside the mode; "Exit Copy Mode … scrolls the terminal back to where it was" (`reference/mac-actions` § Pane, the `pane.copy_mode.*` rows) | **partial** (rx-f3, unmerged): h j k l w b e 0 $ g G H M L ⌃u ⌃d, v V, y and Enter. `/` and `?` leave the mode for the find bar. Exit does not restore the scroll position (`task-F3-report.md` § Design) | Medium | M | Medium (key handling) | **Later**: after F3 merges and passes the Mac check. Restoring the scroll position on exit is the cheapest part |
| 13 | **Pane keyboard ops** (all in `reference/mac-actions` § Pane and § Tab): directional Focus Pane with wrap (⌥⌘←→↑↓); Move Pane (swap, ⌥⇧⌘arrows); Resize Pane (`amount` %, default 5); Split Left/Up (⇧⌘←/↑); Close Other Panes; Close Other Tabs; Move Pane to New Tab; Move Pane to Tab… | **missing.** The Command enum has only next/previous pane and right/down splits (`crates/core/src/commands.rs:8-74`). `set_ratio` exists (`crates/core/src/workspace/panes.rs:365`). Only tabs can be dragged (`crates/app-gpui/src/shell/dnd.rs:46` `DraggedTab`) | Medium (3–4 panes: agent, tests, server) | M | Medium. Rex's ⌥⌘arrows are 22nd's group and worktree chords (§3) | **Later**: palette-only first, chords by owner call |
| 14 | **Quick Look** ⌘Y: "Previews the files and web links on screen in Quick Look" (`reference/mac-actions` § Pane, `client.quick_look`) | **missing.** gpui already has `Window::preview_file` (`gpui@ce8287d` `window.rs:3718`, `gpui_macos/src/quick_look.rs`) | Medium. Preview an image, markdown or PDF an agent wrote without leaving the terminal | M (needs path detection from G3) | Medium (panel focus with gpui) | Later, after G3 |
| 15 | **OSC 52 clipboard writes**: event `terminal.clipboard_written`, "The program writes to the clipboard" (`reference/events` § Terminal Events). Rex's policy (ask, size limit) is not documented: **inference** | **missing.** term and core have no OSC 52 handling (only a comment at `crates/term/src/engine/ghostty/state.rs:38`) | Medium. Copy from nvim, tmux, or an agent over ssh lands on the Mac clipboard | M (daemon → client: append a proto variant) | Medium. Write-only, and never read the clipboard back to programs | Later |
| 16 | **Terminal font choice:** font, style, weight, line height, character spacing, ligatures, bold/italic faces, fallback fonts, smoothing (`reference/mac-settings` § Terminal › Typography, Advanced Font Settings) | **missing.** The terminal font is fixed to IBM Plex Mono (`crates/app-gpui/src/fonts.rs:11` `MONO`). Settings has only `font_size` (`crates/core/src/prefs/settings.rs:204`) | Medium. Nerd Font prompts (p10k) and personal taste | M | Medium–high. Cell metrics and fallback must be judged on the Mac | Later (Mac) |
| 17 | **Option key:** "Option key sends Alt or types special characters", with Automatic / Composes / Sends Alt / Left sends Alt / Right sends Alt (`reference/mac-settings` § Terminal › Keyboard) | **missing.** Option types text by design (`docs/handoff/gpui-parity.md` P13). An IME blocker is documented with a gpui patch recipe (`crates/app-gpui/KNOWN-GAPS.md:19-45`) | Medium for readline, vim and emacs users. Item 1 covers ⌥←/⌥→ without it | L (vendor `gpui_macos`) | High for Telex | Later |
| 18 | **Activity options:** "Include idle processes in activity" (`reference/mac-settings` § Notifications › Program Activity); Show Activity by Session / by Priority (`reference/mac-actions` § View); View Activity… popup (§ Pane) | **partial.** Activity is by priority only, and Idle and None are excluded (`crates/core/src/models/activity.rs:52-56`) | Low–medium | S | Low | Later |
| 19 | **Resizable sidebar.** Not documented by Rex (**inference**). "Preserve width when resizing sidebar" is about showing and hiding it (`reference/mac-settings` § Interface › Window) | **missing.** The width is fixed `LAYOUT_SIDEBAR_WIDTH` (`crates/app-gpui/src/sidebar.rs:67-68`, `crates/core/src/models/frame.rs:126`) | Medium now that F2 puts tab rows and messages in the sidebar | S–M | Medium (frame model, Glass) | Later (Mac) |
| 20 | **Go to Anything** ⌘P: panes, tabs, sessions, agents. **Go to Directory** ⇧⌘G. **Insert Path** ⌃⌘I with recent paths (`reference/mac-actions` § Pane; `reference/mac-settings` § Terminal › Integrated Path Browser) | **partial.** ⌘K lists tabs by their first pane only, plus worktrees (`crates/core/src/launcher.rs:43-47`). No file mode | Low–medium. Claude and Codex have their own `@` file completion | M | Low | Later |
| 21 | **Toggle Visibility:** a global hotkey that shows or hides the app (`reference/mac-actions` § App, `client.visibility.toggle`) | **missing.** F5 (rx-f5) adds a Carbon global hotkey for the Quick Terminal only | Low–medium | S once F5 merges | Low | Later |
| 22 | **Reveal Toolbar** ⌥⌘T and **Reveal Pane Header** ⌥⇧⌘T while they are hidden; **Toggle Toolbar Layout** ⇧⌘S (`reference/mac-actions` § View) | **missing.** The Hidden tab bar leaves only a 12 px drag strip (`docs/handoff/gpui-parity.md` P22). The layout can be changed from the palette's SETTINGS rows (P55) | Low | S | Low | Later |
| 23 | **Copy feedback:** "Play animation on copy" (a shine across the selection); selection foreground and background; rounded corners (`reference/mac-settings` § Terminal › Selection) | **missing.** There is no visual confirmation of a copy | Low–medium (copy-on-select users) | S | Look is a Mac call | Later (Mac) |
| 24 | **Animate blocked tabs:** "Bounce the icon and scroll the message" (`reference/mac-settings` § Notifications › Program Activity) | **missing** (survey item 4 exception) | Low–medium | S | Idle-CPU budget (P46) | Later (Mac) |
| 25 | **Onboarding session:** "onboarding welcome setup … migrate import keybindings theme appearance ghostty tmux zellij agent" (`reference/mac-actions` § App, `client.onboarding`, keywords only, so the flow itself is **inference**) | **missing.** First start opens one shell (`docs/handoff/gpui-parity.md` P7). The empty card shows "⌘O add a repo" (`crates/app-gpui/src/shell/empty.rs:1-3`) | Low–medium (the owner is the main user today) | M | Low | Later |
| 26 | **Sounds per state, with a sound name and a volume** (`reference/mac-actions` § Settings, `status_*` `sound_name` and `sound_volume`) | **partial.** Three fixed system sounds (`crates/app-gpui/src/sound.rs:34` `sound_name`) | Low | S | Low | Later |
| 27 | **Restart Server…** (`reference/mac-actions` § App, `client.server.restart`) | **missing.** There is no "restart daemon" action. With F1 and the rebuild, a restart is now safe | Low | S | Low (confirm first) | Later |
| 28 | **Startup Command:** "Set the executable and arguments, or leave empty for the default login shell" (`reference/mac-settings` § Terminal › Shell) | **missing.** No setting (`crates/core/src/prefs/settings.rs:189-260`) | Low | S | Medium (rebuild, resume and shims assume a login shell) | Later |
| 29 | **Multi-window:** New Window ⇧⌘N, Close Window ⇧⌘W, Move Tab to New Window (`reference/mac-actions` § Window, § Tab) | **missing.** Single window (G84) | Low–medium | L | High | Skip for now |
| 30 | **Pane and tab look:** Padding X/Y; Fill padding with program colours; Include pane header; highlight colour (8 swatches), opacity and fade/move animation; Tabs fill available space; tab icon count; shell icon theme; Animation style with Reduce Motion (`reference/mac-settings` § Interface) | **partial.** `active_outline` and `inactive_dimming` exist (`crates/core/src/prefs/settings.rs:200-202`) | Low | S each | Look only | Skip / Mac call |
| 31 | **Smooth (pixel) scrolling, smooth resizing** (`reference/mac-settings` § Terminal › Scrolling, Resizing) | **missing.** Scrolling is by whole lines (P12) | Low–medium | M | Medium | Later (Mac) |
| 32 | **In-app notification position** (`reference/mac-settings` § Notifications › In-App) | **missing** (survey item 40). 22nd's notices live in the status line | Low | S | Low | Skip |
| 33 | **Theme editor:** new, duplicate, edit and live preview (`reference/mac-settings` § Themes, keywords) | **missing.** Import only (P39) | Low | M | Low | Skip |
| 34 | **Open at login, Show a window when Rex opens, menu bar icon** (`reference/mac-settings` § General › Startup, App Icon) | **missing** | Low (the daemon keeps sessions anyway) | S–M | Low | Skip |
| 35 | **Collapse Other Sessions; Refresh Sessions ⌘R** (`reference/mac-actions` § Session) | **partial.** Collapse per repo (`crates/core/src/models/sidebar.rs:114,189`) and a refresh button | Low | S | Low | Skip |

Not gaps (22nd is level or ahead):
- **Session picker status:** done (`crates/core/src/launcher.rs` `status_first`).
- **Waiting cover:** Rex's iOS debug page forces a connecting / reconnecting / failed cover
  (`reference/ios-settings` § Debug, "Waiting Cover"). 22nd has the daemon gate band (P2) and the
  "reconnecting…" empty state (`crates/app-gpui/src/shell/empty.rs:3`).
- **Git and worktree UX:** the Rex docs have none, beyond a custom-UI example "Git: New Branch…"
  (`customize/custom-ui`). 22nd's CHANGES view and worktree sidebar are ahead.
- **VoiceOver:** Rex documents nothing. gpui exposes no AX tree (`crates/app-gpui/KNOWN-GAPS.md:12-17`).

## 3. Built differently from Rex

Chords. Rex's default shortcuts are rows of `reference/mac-actions`; 22nd's are in `crates/core/src/commands.rs:176-216`.

| Action | Rex | 22nd | Note |
|---|---|---|---|
| Copy mode | ⇧⌘C | ⇧⌘X | ⇧⌘C is Show Changes in 22nd (F3). The owner can rebind it in `keybindings.json` |
| Toggle Sidebar | ⌘/ | ⌘B | |
| Close Tab | ⌥⌘W | ⇧⌘W | In Rex, ⇧⌘W is Close Window |
| ⌥⌘ arrows | Focus Pane, directional | ⌘⌥←/→ focus a group, ⌘⌥↑/↓ change worktree | A Rex user's pane-focus habit lands on a group or worktree switch |
| ⌘T | New Tab, at once | Opens the launcher; Enter makes a terminal | |
| ⌘K | Change Session… | Same launcher | |
| ⇧⌘P | Command Palette… | Free | Could be a third alias of the launcher, for muscle memory |
| Split Pane Best Fit | ⌘↩ | Palette only | Owner question from E3 |
| Mark as Unread | ⌥⌘U | Palette only (E2) | |
| Dismiss Notice | ⇧⌘. | None | |
| Close Pane, Close Tab, Activity in the menu bar | ⌘W, ⇧⌘W, ⌘. | Shown without chords | G83 |

Behaviour:
- **Copy mode.** In Rex, exit "scrolls the terminal back to where it was", and `/`, `?`, `n` and `N` search inside
  the mode. In 22nd, exit leaves the view where the mode moved it, and `/` and `?` hand off to the find bar.
- **Activity.** Rex offers grouping by session or by priority and can include idle programs. 22nd's is priority
  only, with idle left out.
- **Tabs in the sidebar.** Rex shows the full tree of sessions and their tabs (B2). 22nd shows tabs for the
  selected worktree only (G70).
- **Program resume.** Rex's built-in Claude rule keeps 44 allowlisted flags and drops 12
  (`customize/resume-rules` § Built-in Rules). 22nd's F1 keeps only the conversation id.
  - Effect: `--model opus` is lost on resume.
- **Agent setup.** Rex writes its hook into `~/.claude/settings.json` (`automate/agent-skill` § Supported Agents).
  22nd passes a 22nd-owned settings file through the shim. That is a deliberate anti-goal: keep it.
- **Let agents name sessions.** In Rex the agent names the session after its task (a skill / hook option,
  `--session-naming`). 22nd uses a 7501 `title` only while its record is live (E1), and the Claude hook sends none.
- **Quick Terminal.** Rex has no default shortcut ("Record keys"). It offers Pin to top / left / right / bottom,
  width, height, the display to open on, and hiding during screen sharing (`reference/mac-settings` § Quick Terminal
  Window). F5 defaults to ⌃` (off until set) and offers top edge only.
- **Ports.** Rex exposes the whole list, with a `status` and the processes (`reference/events`, `ports_changed`).
  22nd's chip opens the lowest port (G82).
- **Doc quirk, don't copy.** Rex lists ⇧⌘G for both Find Previous and Go to Directory
  (`reference/mac-actions` § Find, § Pane). 22nd's ⇧⌘G is Find Previous only.

## 4. Needs the Mac to judge

- **Text-editing keys (G1)** in zsh, fish, bash and the Claude Code and Codex prompts. Check whether ESC b/f or
  CSI 1;3D/1;3C is the better choice for ⌥←/→ in each.
- **Pasting a screenshot (G2).** ⇧⌃⌘4 then ⌘V in a Claude pane: does Claude read the typed temp path as an
  image? Check also that its own ⌃V image paste still works.
- **Link hover (G3).** The underline only while ⌘ is held, the pointer cursor, and the colour on Glass.
- **Double-click timing and word rules (G4)** on paths with `~`, `:`, `@`, `#`, and on URLs.
- **Full screen with the transparent title bar (G5).** Traffic lights, the title-row drag region and the Glass
  sidebar in full screen.
- **Rename prompt (G6).** Does the launcher, anchored under the focused group, read well as a one-line input?
- Font family, line height and Nerd-Font fallback (row 16); smooth scrolling (row 31).
- Animate blocked tabs, copy shine, highlight fade/move: look and idle CPU (rows 23, 24, 30).
- Resizable sidebar feel with sidebar tabs (row 19); context-menu placement (row 10).
- Option key with Telex (row 17); the Quick Look panel's key focus (row 14).

## 5. Proposed next batch (G1–G9)

The batch rules of `.superpowers/sdd/rex-parity-2/common.md` apply:
- logic and tests in core / term;
- gpui written and cross-clippy'd;
- `GPUI_ONLY` commands appended at the end;
- new settings not written at their default;
- `diagnostics.rs` destructures Settings, so a new field must be added there;
- extend `no_keys_reach_ptys_from_new_chords` for every new chord or chord-less command.

Chords in G1 and G5 are Rex's defaults and are free in 22nd. Binding them is part of the item. Merge order for the
append points: G5 → G6 → G7 → G8 → G9.

### G1. Text-editing keys (row 1, S)

- **Core.** `crates/core/src/terminal/input.rs` gains `mac_text_edit(key, mods) -> Option<&'static [u8]>`:
  - ⌘← → `\x01`, ⌘→ → `\x05`, ⌘⌫ → `\x15`;
  - ⌥← → `\x1bb`, ⌥→ → `\x1bf` (**inference**: Rex documents only the chords).
- **Where it runs.** `translate` checks it before the `is_app_chord` drop, on Mac, behind a new
  `Features::text_edit_keys`. egui stays unchanged.
- **Precedence.** A chord the user bound in `keybindings.json` wins: check F4's effective table first. In copy
  mode the keys belong to the mode.
- **Tests.** Core tests for each chord: app-cursor mode makes no difference; ⌥⌫ is unchanged (ESC DEL).
- **Mac check.** In zsh, fish and the Claude prompt.

### G2. Paste files and images as paths (row 2, S)

- **Core.** `crates/core/src/terminal/input.rs` gains a pure `paste_plan(entries) -> PastePlan { Text(String) |
  Paths(Vec<PathBuf>) | Image { bytes, ext } }`. Paths take precedence over the pasteboard string.
- **gpui.** `crates/app-gpui/src/terminal/view.rs:812` `on_paste` maps gpui `ClipboardEntry` to the plan:
  - Paths reuse E4's `dropped_paths_text` and its refusal notice.
  - An image is written to `$TMPDIR/22nd-paste/paste-<ms>.<png|jpg|…>` (dir 0700, file 0600), then its quoted
    path is pasted. Files older than 24 h are removed at launch.
- **Tests.** Core tests for the plan and for the temp-file writer (temp dir).

### G3. Clickable URLs, MVP (row 3, M)

- **Core.** New `crates/core/src/terminal/links.rs`, `links_in(rows: &[Row]) -> Vec<Link { start: Point, end:
  Point, url }>`:
  - schemes `http`, `https`, `file`, `mailto`;
  - soft-wrapped rows are joined;
  - trailing `.,;:!?'"` and unbalanced `)` `]` are trimmed.
- **gpui.** While ⌘ is held over a link: underline it and show a pointer cursor. ⌘-click opens it with
  `cx.open_url`. A plain click still selects.
- **Other schemes.** Setting `links_open_apps: Ask | Always | Never` (default Ask), after Rex's Links page. Ask
  uses the existing dialog band.
- **Later.** OSC 8 targets, which need a `Screen` field and an appended proto change.

### G4. Double-click and triple-click selection (row 4, G55, S)

- **Core.** `crates/core/src/terminal/selection.rs` gains:
  - `word_at(screen, p)`: word characters are alphanumerics plus `-_./~:@%+=#?&` (**inference**, so paths and
    URLs select whole);
  - `line_at(screen, p)`: the logical line, wrapped rows joined.
- **gpui.** `on_mouse_down` reads `ev.click_count`: 2 selects a word, 3 a line. It sets `press`, so a drag extends
  by word or line, and E5's copy-on-select fires on mouse-up (G55's recipe).
- **Tests.** Core tests, including wide characters and wrapped lines.

### G5. Keyboard scrollback and standard chords (rows 6, 7, S)

- **New commands** (`GPUI_ONLY`): `ScrollPageUp`, `ScrollPageDown`, `ScrollToTop`, `ScrollToBottom`,
  `ResetFontSize`, `ToggleFullScreen`, `SelectAllInPane`.
- **Chords:** ⌘PgUp, ⌘PgDn, ⌘Home, ⌘End, ⌘0, ⌃⌘F. Select All has no chord, as in Rex.
- **Tabs.** Add ⌃Tab and ⌃⇧Tab as keymap twins of NextTab and PrevTab on Mac. Use the ⌘T/⌘K twin mechanism,
  `crates/core/src/commands.rs:744`.
- **Behaviour:**
  - scrolling uses the backend's `scroll` / `scroll_to`;
  - Reset sets `font_size` to its default (14.0, `crates/core/src/prefs/settings.rs:278`);
  - Full Screen calls `window.toggle_fullscreen()`.
- **Menu.** View gains Reset Font Size and Enter Full Screen (closes part of G84).
- **Tests.** Core dispatch tests, and the chord guard.

### G6. Rename Tab and Rename Pane through a palette prompt (row 5, S–M)

- **Launcher.** `crates/core/src/launcher.rs` gains a prompt mode `Prompt { title, value, confirm }`. Enter
  returns the text. Esc cancels. This is Rex's `rex.ui.input` pattern.
- **Model.** Tabs and panes get `label: Option<String>`. It is persisted in `layout.json` (optional, skipped when
  `None`, so old files load). An empty answer clears it.
- **Titles.** `display_title` order becomes: user label > live program title (E1) > OSC title > session name.
- **Commands.** `RenameTab` and `RenamePane`, palette-only.
- **Tests.** Core tests for the model, a layout round-trip, and the prompt flow.

### G7. Change Theme… in the palette (row 8, S)

- **Actions.** Append `SettingAction::Theme { dark: bool, id: String }`.
- **Rows.** `setting_entries_for` lists "Dark theme: <name>" and "Light theme: <name>" for every theme in the
  store, with "current" on the theme in use.
- **Apply.** Through the same path as the Themes page.
- **Guards.**
  - Keep theme ids out of `settings_fields_are_covered`, as now.
  - Keep imported file names out of Copy Debug Info (E6 M1).
- **Tests.** In `crates/core/src/prefs/actions.rs`.

### G8. Autobalance splits (row 9, S)

- **Setting.** `autobalance_splits: bool`, default off: Rex's default is not documented. Add a `BoolKey`, an
  Interface page row, and the field in `diagnostics.rs`.
- **Behaviour.** After a split or a close in a tab, call `Tab::balance()`. Each split node gets
  `user_sized: bool`: a divider drag sets it, and balance skips those nodes (Rex: "keeping dividers you drag").
- **Tests.** Core tests in `crates/core/src/workspace/panes.rs`.

### G9 (stretch). Right-click menus on tab capsules and pane headers (row 10, S–M)

- **Menu.** Reuse the sidebar's `menu_on_right_click` (`crates/app-gpui/src/sidebar.rs:401`) and the popover menu
  kit. Items:
  - Rename (G6);
  - Mute or Unmute;
  - Mark as Unread;
  - Split Right, Split Down, Split Best Fit;
  - Balance Splits;
  - Zoom;
  - Close.
  Each item runs the existing command, and its hint comes from F4's effective chords.
- **Model.** In core, as a list of `(Command, label)` per target, with tests.
- **Owner call.** The Rex docs do not describe context menus.
