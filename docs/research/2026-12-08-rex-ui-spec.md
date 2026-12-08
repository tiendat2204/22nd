# Rex UI / UX / behaviour spec, and the 22nd gap list

Date: 2026-12-08. Rex 1.0.0 app, server 1.0.1 (API revision 31), macOS, Glass style, dark scheme.

**Sources (black box only):**
- The running app, read through its accessibility tree and window screenshots (`orca computer`). Screenshots are at scale 1, so **1 px = 1 pt** in every measurement below.
- The `rex` CLI: `__internal skill`, `--help`, `ls`, `whoami`, `session inspect`, `-C <client> actions`.
- Public docs: superlogical.com/rex/docs and `llms-full.txt`.

**Experiments:**
- Ran in a scratch session, `22nd-research`, created with `rex new`. ⌘N also created a second scratch session, `polished-isle`.
- Both are closed. The owner's `quiet-spire` and `drifting-canyon` were not typed into, renamed or closed.
- The main window was restored and minimized again, with `quiet-spire` selected as before. The Settings window was left on Interface. Toolbar layout was toggled and set back to Left.

**Screenshots** are in `docs/research/rex-shots/`.

**Confidence tags:**
- **[seen]**: measured or observed in the app.
- **[cli]**: from CLI or server output.
- **[docs]**: from the public docs only.
- **[unverified]**: tried, but no result could be confirmed.

---

## 0. The answer to the first complaint

Rex *does* have a horizontal tab bar, but only when **Settings › Interface › Toolbar › Toolbar layout** is **Above** or **Below**.
- With Above, the title row holds three things, left to right: the session name (stack icon plus label), an equal-width tab track, and eye / ⌘ / +. See `rex-shots/toolbar-above-horizontal-tabs.png`.
- The owner runs **Left**, the sidebar layout. In Left there is **no tab bar anywhere**:
  - The tabs are the sidebar rows under each session header.
  - The title row is only the sidebar's top strip: traffic lights, sidebar toggle, eye, ⌘, +.
  - The panes start 7 pt below the window top, beside the sidebar. There is no strip above them. [seen]
- ⇧⌘S (**Toggle Toolbar Layout**) switches between the two. [seen]

So "22nd must follow Rex" means: make 22nd's **Left layout behave like Rex's Left**, and make it the default.
- Today 22nd's `TabBarPosition::Left` draws a vertical capsule bar beside each tab group (`shell/groups.rs:186-204`). The sidebar's tab rows are a separate feature.
- The default is `Above` (`crates/core/src/prefs/settings.rs:302`). That default produces the complained-about capsule bar in the title row.

---

## 1. Model (Rex) [cli][docs][seen]

| Rex term (UI) | CLI/API term | What it is |
|---|---|---|
| **Session** (sidebar group header, e.g. `quiet-spire`) | session | "A group of related work, such as one project." It is server-side and keeps running with no app attached. It has an ordered list of tabs. |
| **Tab** (sidebar row, e.g. `zsh ~`) | window | One layout of panes. In the CLI a tab is called a "window". |
| **Pane** | block | One terminal (today always a terminal). It sits in a binary split tree (`split{direction, ratio, before, after}`) inside a tiled layer. Floating layers also exist. |
| **macOS window** | (client UI) | Rex can open several app windows (⇧⌘N). Each shows any session. A window is not a model object. |
| **Host** | server | Sessions live on a host. The sidebar can filter by host. |

**Session names:**
- A session gets an auto-generated **adjective-noun** label that no other session has: `quiet-spire`, `drifting-canyon`, and `polished-isle` from my ⌘N. [seen]
- Setting an empty label restores the server-chosen name. [docs]
- Agents can rename the session after their task: Settings › Integrations › "Let agents name sessions". [docs]

**Tab title:**
- Without a user label, the row title is `<program> <cwd>`, taken from the tab's **focused pane**.
  - Examples: `zsh ~`, `zsh ~/WebstormProjects/22nd`, `sleep ~/…`.
  - A known agent shows its own name, such as `Claude Code`.
- A tab named by the user (`rex window new Second`) shows only the label. [seen]
- The tab title follows focus. After a split, the row read `zsh ~/WebstormProjects/22nd` because the new pane had focus. [seen]

There is **no repo or worktree concept** in Rex. A "project" is only a session started in a directory. [docs]

---

## 2. Window chrome and title row (Left layout) [seen]

Window 1920×958, Glass style. Window and sidebar background `#2a2c2f`. The sidebar has no surface of its own: it is the window material. Window corner radius about 12.

**Title strip** (it lives only inside the sidebar column; there is no full-width title bar):

| Item | Position (centre x, y=25) | Size | Behaviour | AX name / tooltip |
|---|---|---|---|---|
| Traffic lights | x = 24 / 47 / 70 | 12 pt dots, 23 pt pitch, centred y 24.5 | system | – |
| Sidebar toggle | x = 106 | glyph 14×11, `#afb3b8` | hides/shows the sidebar (⌘/) | "Hide Sidebar" / "Show Sidebar" |
| 👁 Eye | x = 155 | glyph 17×10 | toggles **Activity** mode (⌘.) | "Activity", value On/Off |
| ⌘ | x = 185 | glyph 11×11 | opens the **Command Palette** (⇧⌘P) | "Command Palette" |
| + | x = 216 | glyph 10×10 | **New Tab** in the current session (⌘T) | "New Tab" |

**Details:**
- When Activity is on, the eye sits on a round plate about 28 pt wide.
- When any tab has unseen Blocked, Error or Done status, the eye gets a **blue badge dot** at its top-right.
- Glyph colour is `#aeb3b8`. There are no plates at rest.
- Tooltips: the orca driver could not hover, so the tooltip text was not captured. The AX names above are the reliable labels.

**Sidebar hidden** (`rex-shots/sidebar-hidden.png`):
- The title strip shrinks to traffic lights plus the toggle at x=106. The eye, ⌘ and + disappear.
- The panes move to a ~14 pt left gutter and keep the 7 pt top margin.
- The **top-left pane's header shares the title row**: its title starts after the toggle, at x≈140. There is no separate bar.
- A small grab nub shows at the left edge, mid-height.

**Any tab bar?** None in Left or Right. Above/Below: see §0.

---

## 3. Sidebar [seen]

**Width:** 232 pt of content, plus a 7 pt gap to the first pane, so panes start at x=239/240. It is resizable: "Preserve width when resizing sidebar" is on.

### 3.1 Structure

- **First group header** at y≈60.
- **Order:**
  - The sidebar lists **every session** (on the filtered hosts), in server order.
  - Under each header come that session's **tabs**, in tab order.
  - Nothing else: no repo or worktree level, no headings such as "Sessions", no counters, no column captions.
- **Group header** (= session label):
  - Font about 11 pt semibold, cap height 9 px, colour `#888d91`. x=20.
  - Row height about 32, with a 32 pt step from the previous group's last row to the header.
  - **On hover**, two right-aligned glyphs appear: ⊕ **New Tab in Session** at x≈191 and a chevron ⌄ **collapse** at x≈215.
  - When collapsed, the chevron turns to › and the session's rows are hidden.
- **Tab row:**
  - **Pitch 32 pt**; the selected capsule is 30 pt tall (y 268-297).
  - **Icon tile:**
    - About 22×22 at x 19-40, a rounded square (radius about 5) with a dark fill (`#2b2e32`) and a coloured program glyph: a green `>_` (`#6ec477`) for shells, a sleep glyph, and so on.
    - **A stack of tiles behind the icon shows the tab's pane count.** Settings › Tabs › "Show tab icons", up to 3 in vertical tabs.
    - An agent pane's tile is **orange** (Claude) in the stack.
  - **Title:** starts at x=47, 13 pt (the sidebar text size setting is 13). The program name uses the primary weight and the cwd is dimmer, e.g. `zsh` + ` ~/WebstormProjects/22nd`.
  - Long titles **fade out** with a gradient at the right edge. There is no ellipsis.
  - **Text colours:** unselected title `#adb3b9`, unselected cwd dimmer; selected title `#e6edf3`.
- **Selected row:**
  - A **full capsule** (radius = height/2 = 15), x 10…230, fill `#45484b`.
  - A 1 px lighter top edge (`#6a6e71`, glass highlight) and a 1 px dark outer line (`#0e1011`).
  - A collapsed or other-session row has no fill.
- **Hover row:** a **×** close button appears at the right end (x≈213). The hover fill colour could not be measured (no hover driver).
- **Footer** (y≈933):
  - **Bottom-left: filter.**
    - A circled-funnel glyph at x=25, AX name "Filter Hosts". Clicking it opens a popover with **All Hosts / Online Hosts / Show Only This Mac / Show This Mac** toggles.
    - Next to it, a **"Filter" capsule field** (AX "Filter hosts", placeholder "Filter") expands to about 160 pt. Focus Tab Filter is ⌥⌘F.
  - **Bottom-right:** two glyphs, at x 185 and 215.
    - **New Session**: a stacked-window-plus glyph, ⌘N.
    - **Add Remote Host**: a globe-plus glyph.
  - See `rex-shots/sidebar-footer-filter.png`.

### 3.2 Interactions [seen]

| Gesture | Result |
|---|---|
| Click a row | Shows that tab, switching session if needed. The row gets the capsule. The window title becomes `<tab title> - <session>`. Viewing a tab clears its unseen badge dot. |
| Double-click a row | Same as a click. **No inline rename.** |
| Right-click a tab row | Menu (`rex-shots/tab-row-context-menu.png`): **Rename Tab… / Mute Tab / Mark as Unread ⌥⌘U** ─ **Move Tab Up ⌃⇧↑ / Move Tab Down ⌃⇧↓ / Move into Current Tab / Move to Session ›** ─ **Close Tab ⌥⌘W** |
| Right-click a session header | Menu (`rex-shots/session-header-context-menu.png`): **New Tab in Session** ─ **Rename Session…** ─ **Move Session Up / Move Session Down** (disabled at the ends) ─ **Close Session** |
| Rename Session… / Rename Tab… | A **palette-style prompt** at the top centre of the content area: about 330×88, a search field prefilled with the current name, and the hint "Type a new session name". Return applies, Esc cancels (`rex-shots/rename-session-prompt.png`). |
| Drag a tab row | Reorders the tab within the session. The order is saved on the server (`rex window ls` confirmed it), and the dragged tab becomes selected. Dragging across sessions = "Move to Session" [not tried, so as not to touch the owner's sessions]. |
| Hover a session header | Shows ⊕ and the collapse chevron. |
| Click the chevron | Collapses or expands the session (actions `session.collapse` / `expand` / `collapse_others`). |

**Status in rows** (`rex-shots/sidebar-status-marks.png`, produced with OSC 7501):

| State | Row presentation |
|---|---|
| idle | Plain row. |
| working (no progress) | **Animated "•••"** right-aligned in the row (x≈210). |
| working + progress=40, app=claude-code | The icon tile becomes the **orange agent tile with a progress pie** in it. |
| blocked kind=permission msg=… | The **title is replaced by the message** ("Allow edit of main.rs?"). A **blue dot** sits on the icon's top-right corner. With "Animate blocked tabs", the icon bounces and the message scrolls. |
| done | A **blue dot** on the icon corner, until the tab is viewed. |
| error msg=… | A **red dot** on the icon corner. The AX value is the message. |

Viewing a tab clears its dot. The blocked tab showed its normal title again once it was selected.

### 3.3 Activity mode (eye / ⌘.) [seen]

The same sidebar column; the list content is swapped (`rex-shots/sidebar-activity-statuses.png`).
- **Sections by priority:** **Blocked** (with a small red dot after the label), **Failed**, **Working**, **Done**, then idle agents.
  - "Show Activity by Session" is an alternative grouping.
  - "Include idle processes" is on, so the idle Claude Code tab appears too.
- **Row** (about 46 pt):
  - Icon tile.
  - **Title** 13 pt.
  - **Session name** under it, dim.
  - **Age** right-aligned ("now", "7m").
- **Message card** under blocked and error rows: an inset rounded rect (radius about 8) with a lighter fill.
  - Blocked shows a **kind line in accent blue** ("Waiting for permission"), then the message.
  - Error shows the message.
- **Selected row:** a rounded rect (radius about 12), not a capsule, because the row is multi-line.
- Clicking a row jumps to that tab.

---

## 4. Panes [seen]

**Geometry:**
- **Outer margins:** 7 pt top, right and bottom; 7 pt from the sidebar; about 14 pt at the left when the sidebar is hidden.
- **Gap between panes:** 7 pt between their outlines.
- **Each pane is a card.** Radius about 12, continuous corner. A 1 px dark outline (`#0f1011`) and a 1 px inner top highlight (`#24272c`). A faint shadow (about 6 px gradient into the window colour).
- **Fill:**
  - Focused pane `#13161c`.
  - Unfocused pane `#1a1d22`: "Inactive pane surface opacity" 70%. Content is at "Inactive content opacity" 70%.
- **Focus indication** is fill and dimming only. "Highlight active pane edges" is **off** by default; it is an optional accent ring.
- **Padding:** 10 pt horizontal, 6 pt vertical (defaults under Customize panes).
- "Fill padding with program colours" is Automatic, and "Include pane header" is on: the header takes the program's background.

**Header** (`rex-shots/pane-header-hover.png`):
- **Height about 36 pt** from the pane top to the first text line. Content centred at y=25.
- The header is part of the card (same fill). No separator rule.
- **Left side:** program glyph (about 12 pt; `>_` shell, ✳ Claude Code, sleep glyph), then **program name semibold 13 pt** plus **cwd regular, dim**.
  - Focused pane text about `#e6edf3`; unfocused about `#a9afb5`.
  - The header shows the program, cwd and agent name, but no status text.
- **Right side, buttons:** 12 pt glyphs on a **24 pt pitch** (x 1797/1821/1845/1869/1893). The hover plate is about 22×22 and subtle (`#16191f` on `#13161c`).
  1. **Split Right** (⌘D)
  2. **Split Down** (⇧⌘D)
  3. **Float Pane** (⌥⌘↩)
  4. **Zoom Pane** (⇧⌘↩)
  5. **Close Pane** (⌘W)
- **When the buttons show:**
  - Faint on the focused pane; full when the pointer is over that pane's header.
  - Hidden on other panes.
  - Pane header behaviour is Always show, Show on hover, or Hidden.
- **Single pane in a tab:** Float, Zoom and Close are **disabled** (greyed). Split stays enabled.
- **Zoomed:** only **Restore Pane** (accent-tinted, selected state) and **Close** remain (`rex-shots/pane-header-zoomed-buttons.png`). The zoomed pane fills the content area with the same margins.
- **The header is a drag handle**: AX "Move <title> pane", for moving panes.
- **Right-click the header** (`rex-shots/pane-header-context-menu.png`): **Rename Pane… / Reset Terminal** ─ **Split Right / Split Down** ─ **Float Pane / Zoom Pane** ─ **Close Pane**.

**Behaviour:**
- **Split** (button or ⌘D/⇧⌘D): the new pane inherits the focused pane's cwd and **takes focus**. Ratio 0.5; autobalance is on.
- **⌘W (Close)** closes the focused pane, then the tab, then the window.
  - Focus goes to the sibling.
  - When the last pane of a tab closes, the tab goes.
  - **When the last tab of a session closes, the session goes** ("Closing last tab: Close session" is the default).
  - The app then selects the **previously viewed session's tab**.
  - No confirmation for an idle shell.
- **⇧⌘T (Undo Close)** brings back the **same** pane, with the same process and tty, in its old place. Settings: Undo Close › Time limit. [seen]

**Empty state:**
- A new tab or session shows a pane with a header and a blinking prompt. There is no splash.
- Before the shell reports its title, the header briefly shows only the glyph and the row reads `Window xxxxxxxx` / `shell`.
- A session with no tabs is only possible with "Keep session". [docs]

---

## 5. Keys and commands (tested [seen] or docs)

| Key | Rex action | Observed |
|---|---|---|
| ⌘T | New Tab | Appended at the **end of the current session**, inherits the focused pane's cwd, selected. [seen] |
| ⌘N | New Session | Auto-named (`polished-isle`), cwd `~`, appended at the **bottom** of the sidebar, selected. [seen] |
| ⌘D / ⇧⌘D | Split Pane Right / Down | Seen via the header buttons. [seen] |
| ⌘W | Close (pane → tab → session) | See §4. [seen] |
| ⌥⌘W / ⇧⌘W | Close Tab / Close Window | [docs] |
| ⇧⌘T | Undo Close | [seen] |
| ⌘K | **Change Session…**, a session picker, not the palette | [seen] |
| ⇧⌘P | Command Palette | [seen] |
| ⌘P | Go to Anything… | [docs] |
| ⇧⌘G | Go to Directory… | A picker prefilled with the cwd and a "Go to" folder list [seen]. What Return does was not confirmed: the picker closes when the driver re-focuses the window. [unverified] |
| ⌘/ | Toggle Sidebar | [docs] |
| ⌘. | Toggle Activity | [docs]; the eye button was tested [seen]. |
| ⇧⌘S | Toggle Toolbar Layout (sidebar ↔ horizontal tabs) | [seen] |
| ⌘1…9, ⌃Tab, ⇧⌘[ ] | Go to tab / next / previous | [docs] |
| ⌥⌘arrows, ⌘[ ⌘] | Focus pane by direction / next / previous | [docs] |
| ⌥⌘[ ⌥⌘] | Navigate back / forward (across tabs and sessions) | [docs] |
| ⇧⌘↩ | Zoom Pane | [docs]; the button was tested [seen]. |
| ⌥⌘↩ | Float Pane | [docs] |
| ⌥⌘U | Mark as Unread | [docs]; also in the menu [seen]. |
| ⌥⌘F | Focus Tab Filter | [docs] |

---

## 6. Palette and pickers [seen]

All three share one panel: about 330 pt wide, **top-centred over the content area** (x 796-1124 at 1920 wide), top at y≈76. Glass card, radius about 12.
- **Field:** a capsule with a magnifier glyph, 13 pt. Placeholders:
  - Palette: "Search commands, sessions, and tabs…"
  - ⌘K: "Filter or create…"
- **Rows:**
  - **28 pt**, 13 pt text, left padding 14.
  - The shortcut is right-aligned in dim, and **›** marks a submenu.
  - The highlighted row is a **full-width accent-blue fill** (`#1f63d0`-ish, radius about 6), with white text.
  - About 15 rows are visible; the list scrolls.
- **Palette footer:** "Change Keybinding ⌘↩ · Action ↩".
  - The palette starts with Change Session… ⌘K, Rename Session, Rename Tab, Add Remote Host…, New Session ⌘N, New Tab ⌘T, Go to Directory… ⇧⌘G, New Window ⇧⌘N, Show Previous/Next Tab, Move Tab Up/Down, Move Tab to New Window, Move Tab to Session…, …
  - Sections: Window / App / Session / Host / Tab / Pane / Keys / Find / View / Settings. [docs]
- **⌘K Change Session:** one row per session, the current one with a ✓. A separator, then **"New Session ⌘N"**. Typing a new name creates it ("or create").
- **Go to Directory:** the field is prefilled with `/Users/<me>/`. A "Go to" section lists folders with blue folder glyphs.
- **Rename prompt:** the same panel with a field and a centred hint line.
- ⌃J/⌃K move the highlight (vim motions, on by default).

---

## 7. Status, notifications, Dock [seen][docs]

- **Protocol:** OSC 7501 `state=idle|working|done|blocked|error|clear`, with `progress`, `kind` (permission|question|auth), `msg` (base64) and `app`.
  - `working` and `blocked` are dropped on exit or a new prompt; `done` and `error` persist.
  - Claude Code reports through Rex's installed hook.
- **Presentation:** see §3.2 and §3.3. The eye badge dot shows unseen activity.
- **Settings › Notifications** [seen, read-only]:

| Section | Options |
|---|---|
| In-App Notifications | Notification position: a 6-way grid, default **Bottom right**. |
| Program Activity | Show activity in tabs (on); Show system notifications (on); Badge Dock icon (on); Play sounds (on); Sound volume 6. |
| Per-state matrix | **Working = Tabs**. **Blocked, Error and Done = Tabs + Notifications + Dock Badge + Sound.** |
| Program Activity (cont.) | Include idle processes in activity (on); Animate blocked tabs (on: "Bounce the icon and scroll the message. The badge always shows."). |
| System Notifications | Terminal notifications (OSC 9 / OSC 777) on; Tailscale toggles. |

- **Dock badge** = the number of tabs with an unseen Blocked, Error or Done status. [docs] Not observed, because the Dock is not readable by the driver.

---

## 8. Settings (pages and main options)

**Sidebar categories** (in order, with separators): **Server** (shows "Running") ─ **General**, **Remote Hosts** ─ **Interface**, **Themes** ─ **Terminal**, **Shortcuts**, **Integrations**, **Notifications** ─ **Developer**.
- There is a search field ("Search Settings") above the list.
- The toolbar has Back / Forward and the page title. The window is 900×665 [seen].

**Interface** [seen]:

| Section | Options |
|---|---|
| Appearance | Color scheme Auto/Light/Dark; Interface style Classic/**Glass**; Tint with theme. |
| Toolbar | Toolbar layout **Above / Left / Right / Below**; Toolbar behavior **Always show** / Show on hover / Hidden. |
| Customize tabs › | Show tab icons (0-3, default 3); Use colour for tab icons (Always); Shell icon theme; Tabs fill available space (horizontal only, off). |
| Panes | Pane style **Comfortable** / Compact; Pane header behavior **Always show** / hover / hidden. |
| Customize panes › | Padding 10 / 6; Fill with program colours (Automatic); Include pane header (on); Highlight active pane edges (**off**); Inactive content opacity 70%; Inactive surface opacity 70%; Autobalance splits (on); Focus follows mouse (off); Minimized floating windows corner (bottom right). |
| Window | Sidebar text size 13; Preserve width when resizing sidebar; Sidebar gesture (Swipe). |
| Keyboard and Trackpad | Vim motions in list search fields; trackpad gestures (pinch to zoom pane, swipe for sidebar). |
| Animation | Snappy / Natural / Off. |
| Quick Terminal | Quick Terminal options. |

**Other pages** [docs]:
- **General:** update channel, Remote Control, app icon, startup.
- **Themes:** light and dark palettes, import from Ghostty or iTerm.
- **Terminal:** font, cursor, colours, selection, links, titles, startup command.
- **Integrations:** agents, and "Let agents name sessions".
- **Developer.**

---

## 9. How folders and projects come in

- **⌘N** gives a new auto-named session at `~`. **⌘T** inherits the cwd. There is no "add folder" dialog and no project list.
- **⇧⌘G Go to Directory…** is the folder picker; see §6.
- `rex new NAME --cwd DIR` gives a session started in DIR. `rex run -c DIR -- cmd` gives a tab.
- A project is therefore a session started in a directory. The directory shows only as the cwd in row and header titles.

---

## 10. 22nd today vs Rex: the gap table

22nd file references are under `crates/app-gpui/src/` unless a path says otherwise. Effort: S ≤ ½ day, M 1-3 days, L > 3 days.

| # | Rex behaviour | 22nd today | Change needed | Effort | Risk |
|---|---|---|---|---|---|
| G1 | Left layout: **no tab bar anywhere**; tabs are the sidebar rows. | The default is `TabBarPosition::Above`: a capsule bar per tab group, in the title row (`shell/groups.rs:167-270`, `shell/tab_bar.rs`). `Left` draws a **vertical capsule bar per group**, not sidebar rows. | Redefine `Left` (and `Right`) as "sidebar tabs, no bars". In `groups.rs`, when the position is Left/Right, set `bar = Rect::NOTHING` (as `hidden_bars`) and force `sidebar_tabs = true`. Make **Left the default** (`prefs/settings.rs:302`), with a one-time migration of the stored `above` → `left`. Keep Above/Below as Rex's horizontal mode (§0). | M | Medium. Tests in `tests/groups.rs`, `dnd.rs` and `shell.rs` assert the vertical bars. Tab DnD loses the bar as its drop target. |
| G2 | No full-width title strip: panes start 7 pt from the window top; the title strip exists only in the sidebar column. | A 36 pt title row across the window (`design.tokens:100`, `frame.rs:117-155`); the panes start below it. | In Left mode `frame_layout_room` gives `main` the full height (top 7). `title_strip_height` returns 0 for the content column. With the sidebar hidden, the top-left pane header starts after the lights and toggle (x≈140). | M | Medium: the window-drag region moves. Drag on the sidebar strip and on the pane headers' empty space. |
| G3 | Sidebar = sessions → tab rows. No headings, counters, captions or "Add repo" row. | "Worktrees" head with "N repos · N trees", "Branch / Δ" captions, repo rows, worktree rows, tab rows only under the selected worktree, Running/Waiting/Done counts, footer with ⚙ ? and account logos (`sidebar.rs:565-1271`). | Rebuild the sidebar list as **group header + tab rows for every worktree**; see §11 for the worktree mapping. Delete the head, captions, counts and Δ column. Move "Add repo" to the footer + glyph, the palette and ⌘N. | L | High. This is the core of the request; `sidebar.rs` is 1442 lines with many tests. Do it as a new `sidebar_rex.rs` behind the Left layout, then delete the old file. |
| G4 | Row: 32 pt pitch, 22 pt icon tile with a pane-count stack, 13 pt title `program cwd` (program in the primary colour, cwd dim), gradient fade, capsule selection 30 pt inset 10/10, fill about `#45484b` with a top highlight. | Worktree row 30 pt with a GitBranch glyph, Δn and status cell. Tab rows show glyph, title and mark. The pill is inset 8/1. | New row component: the tile reuses `app_icon`/program glyphs; the stack comes from the tab's leaf count (max 3); `title` = label or `program + " " + tilde(cwd)`; the fade mask replaces the ellipsis. | M | Low. |
| G5 | Group header: 11 pt semibold `#888d91`; on hover ⊕ New Tab in Session and a collapse chevron. Right-click: New Tab in Session / Rename… / Move Up / Move Down / Close. | Repo row: 22 pt plate, folder glyph or chevron, language tag, New worktree button. | Header component plus menu. Map Rename → worktree display label; Close → close all tabs of the worktree (not delete the worktree; see §11). | S | Low. |
| G6 | Tab row menu: Rename Tab… / Mute Tab / Mark as Unread ⌥⌘U ─ Move Up/Down / Move into Current Tab / Move to Session › ─ Close Tab ⌥⌘W. Hover × closes. | The tab bar has its own menu. Sidebar tab rows have no menu. | Port the tab-bar menu items to the sidebar rows. Add "Move into Current Tab" (merge as a split) and "Move to Worktree ›". | M | Low-medium: cross-worktree moves need the session to move cwd-agnostically. |
| G7 | Row drag reorders tabs; Move to Session across groups. | No sidebar drag (`sidebar.rs`). Tab DnD only in bars (`shell/dnd.rs`). | Port tab DnD onto the sidebar rows: an insertion line between rows; dropping on another group's header moves the tab. | M | Medium. |
| G8 | Double-click a row does nothing special; rename goes through the menu → top-centre prompt. | The launcher prompt mode exists (`launcher.rs`). | Reuse the launcher prompt and match the panel's place and size (§6). | S | Low. |
| G9 | Status in rows: "•••" for working; progress pie in the tile; blocked → title = message + dot; done → blue dot; error → red dot; dots clear on view. | A 12 pt mark cell at the right (`kit/status_mark.rs`). Blocked shows the message in `dim`. | Move the marks onto the **icon tile corner** (dot) and the **row's right edge** (•••). Put the progress pie in the tile. Blue for done/blocked, red for error. Clear on view (the unseen logic already exists in `core/notify.rs`). | M | Low. |
| G10 | Activity mode: sections Blocked / Failed / Working / Done (+ idle), 2-line rows (title, session name, age), message card with a blue kind line, rounded-rect selection. | `activity_view.rs`: one-line rows (`worktree / tab`, age, optional message), keeps head/counts/footer, empty text "Nothing needs you". | Restyle to Rex: section headers like group labels; subtitle = worktree label; message card; drop the head and counts. | M | Low. |
| G11 | Title strip buttons: eye = **Activity**, ⌘ = **Command Palette**, + = **New Tab**. The eye shows a blue dot for unseen activity. | Eye = **Changes ⌘⇧C** with a dirty dot; ⌘ = launcher "⌘T"; + = launcher (`title_tools.rs:39-75`, `controls.rs:134-213`). | Rebind the eye → ToggleActivity, its dot = unseen-activity count > 0. ⌘ → palette. + → NewTab directly. Move "Changes" to the palette and a pane-header or menu entry. | S | Medium: owners of the current eye-for-diff lose a click target. Keep ⌘⇧C. |
| G12 | Sidebar footer: bottom-left filter (hosts popover plus a "Filter" capsule field ⌥⌘F); bottom-right New Session and Add Remote Host. | Footer: ⚙ Accounts & quota with a badge, ? Commands, account logos. | Bottom-left = **tab filter** (capsule field filtering rows; hosts are not applicable). Bottom-right = **New worktree** and **Add repo/folder**. Move Accounts and Help into Settings and the palette, or keep one small ⚙ if the owner wants it. | S | Low. |
| G13 | Pane header 36 pt, glyph + **semibold program** + dim cwd; no status text; no ports chip. Buttons 12 pt on a 24 pt pitch: **Split Right, Split Down, Float, Zoom, Close**, faint on the focused pane, full on hover. Single pane disables Float/Zoom/Close. Zoomed shows only Restore (accent) + Close. Right-click menu. | Header 36/16 pt padding, title in **Plex Mono Strong 14**, status text, ports chip, COPY mark. Buttons 26 pt plates, 15 pt glyphs: Split R/D, Maximize (only when >1 pane), Close (`shell/header.rs`). | Use the UI font (system 13 semibold / regular dim), not mono. Title = `program` + ` cwd`. Drop the status text in Rex mode (status lives in the sidebar). Glyph 12 pt, pitch 24, hover plate 22. Add a Float placeholder (hidden until floats exist, or omit). Disable instead of hide. Add the zoomed state and the header context menu. | M | Low. Ports chip and COPY could stay as small trailing chips. |
| G14 | Pane cards: radius about 12, gaps 7, margins 7, 1 px dark outline + inner highlight, focused `#13161c` vs inactive 70% surface/content; no focus ring by default. | Gap 8, radius 10, 1.5 pt focus outline (Accent default) (`shell/pane.rs:33-62`). | Tokens: radius 12, gap 7, margin 7. Default outline = Off. Inactive surface and content 0.7. | S | Low. |
| G15 | ⌘T new tab at the end of the current session, inheriting cwd; ⌘K = Change Session; ⇧⌘P = palette; ⌘N = new session. | ⌘T and ⌘K both open the launcher; NewTab has no chord; ⌘N = new worktree band (`keymap.rs:489`, `core/commands.rs:231-269`). | ⌘T → NewTab (cwd = focused pane's). ⌘K → Change Worktree picker (the launcher in a "worktrees" scope, with "Filter or create…" + "New worktree ⌘N"). ⇧⌘P → full launcher. ⌘N stays new worktree (= Rex's new session). | S | Medium: muscle memory; announce it in the changelog. |
| G16 | ⌘/ toggles the sidebar. | ⌘B. | Add ⌘/ as the primary binding and keep ⌘B as an alias. | S | Low. |
| G17 | ⇧⌘S toggles sidebar layout ↔ horizontal tabs. | None. | Add the command `ToggleToolbarLayout` (Left ↔ Above). | S | Low. |
| G18 | ⌘W on the last pane of the last tab closes the session; selection goes to the previously viewed session. | The last tab of a group collapses the group. On a worktree's last tab the worktree remains (empty state "➜ ~ ⌘T new tab"). | Keep the worktree (it is a git object), but show Rex's behaviour: the group stays with **zero rows** and selection goes to the previous worktree; the empty pane state appears only if the user selects it. Optional setting "Closing last tab: Keep / Close group". | S | Low. |
| G19 | Panel style for pickers: 330 wide, top-centre of the content area, 28 pt rows, accent-blue highlight, footer hints. | Launcher 400 wide, hung under the focused group's `+`, 26 pt rows, `selection` fill with a 2 pt edge, sections QUICK OPEN / TABS / WORKTREES / COMMANDS / SETTINGS. | Re-anchor to the top centre, width 330, row 28, accent highlight, footer "Action ↩". Sections Title Case without caps, or drop the section heads for ⌘K. | M | Low. |
| G20 | Tab groups do not exist (one tab list per session; splits inside a tab). | Tab groups: a split tree of groups, each with its own tab list (`core/workspace/groups.rs`). | See §11.3. | M-L | High. |
| G21 | Settings page names: Interface › Toolbar layout / behaviour, Customize tabs/panes, Window. | Interface already has `tab_bar_position` / `tab_bar_behaviour`, pane style, header and outline. | Rename the labels to Rex's ("Toolbar layout", "Toolbar behavior") and add "Customize tabs" (icon count, colour). | S | Low. |

---

## 11. Model mapping: 22nd worktrees, tab groups and tabs vs Rex sessions, tabs and panes

### 11.1 The mapping

| 22nd | Rex | Mapping |
|---|---|---|
| Repo | – (no concept) | Not a sidebar level. It shows only as text when it is needed to disambiguate (§11.2). |
| Worktree | **Session** (group header) | One header per worktree, plus one per "other" folder context. |
| Tab group (split of tab bars) | – | Flattened: see §11.3. |
| Tab | **Tab** (= Rex "window") | One sidebar row. |
| Pane split tree inside a tab | Pane split tree inside a tab | Same. |
| Daemon session (pty) | Block | Same. |

**Differences to call out:**
1. **Lifetime.** A Rex session is ephemeral and disappears when its last tab closes. A 22nd worktree is a git checkout that outlives its tabs. In Rex style a worktree header stays even with zero tabs (header only), and closing a worktree's tabs must never delete the worktree. "Close Session" in the header menu becomes **"Close All Tabs"**. **"Delete Worktree…"** is a separate, destructive item at the bottom of the menu, with the existing confirmation.
2. **Naming.** Rex names sessions with an adjective-noun. 22nd should name the header after the **branch** (the worktree label), since a branch is meaningful. "Rename" sets a display label (stored in `LayoutFile`), not the git branch.
3. **Creation.**
   - Rex ⌘N makes an empty session at `~`. 22nd ⌘N opens the new-worktree band; keep it.
   - "New Session" in the footer = New worktree.
   - Plain folders (no git) become a header named after the folder (22nd's "other" group already models this).
4. **Order.** Rex orders sessions on the server; new ones go to the bottom. 22nd should order headers by repo, then worktree creation, with a manual Move Up/Down stored in `LayoutFile`.
5. **Tab rows for all groups.** Rex lists the tabs of **every** session. 22nd lists tab rows only under the *selected* worktree. Change this so every expanded worktree shows its rows (collapsible per header, like Rex's chevron).

### 11.2 Proposed Rex-style worktree sidebar

```
●●●   ▯        👁  ⌘  +         ← title strip (sidebar column only)

main                    ⊕ ⌄     ← header: branch label, 11 pt semibold grey; ⊕/⌄ on hover
 [>_] zsh ~/code/22nd           ← tab rows, 32 pt, icon tile + "program cwd"
 [✳ ] Claude Code               ← agent tile orange; dot on tile corner when blocked/done/error
feat/rex-sidebar
 [>_] cargo test        •••     ← working dots
fix-login · other-repo          ← only when 2+ repos are in the sidebar: " · repo" suffix, dim
 [>_] Allow edit of main.rs?    ← blocked: message replaces title, blue dot
~/notes                         ← a plain folder context, named by its path

(⊝ Filter            )   ⧉+ 🗀+   ← footer: tab filter | New worktree | Add repo/folder
```

- **No** "Worktrees" title, repo counts, Branch/Δ captions, Running/Waiting/Done counters or "ADD REPO" row.
- **Repo disambiguation:** when the sidebar holds worktrees of more than one repo, the header reads `branch · repo` (repo in a dimmer tone). With one repo, only the branch. Headers are grouped contiguously by repo, so the repo boundary is implicit.
- **Dirty state (Δ):** not in the sidebar. The eye no longer means Changes (G11). Changes become:
  - a pane-header button or menu item,
  - the palette command "Show Changes ⌘⇧C",
  - a small dot after the header label when the worktree has uncommitted changes. This is the only non-Rex mark; drop it if the owner wants strict parity.
- **Header menu:** New Tab in Worktree ─ Rename… ─ Move Up / Move Down ─ Show Changes ─ New Worktree from Here… ─ Close All Tabs ─ **Delete Worktree…** (destructive, last).
- **Selecting a header** does nothing. Selecting a row selects that worktree and tab, which drives today's `layout.selected` and the group's `active`.

### 11.3 Tab groups

Rex has no tab groups. Proposal:
- In the Left (Rex) layout, **a worktree has exactly one tab list**.
- `WorktreeTabs.groups` stays in the file format for back-compat, but the Rex layout renders and edits a single group.
- **Migration:** flatten existing multi-group worktrees by concatenating their tabs in tree order (left-to-right, top-to-bottom) into group 1, keeping each tab's pane tree.
- The ⌘\ / ⇧⌘\ "split group" commands become **disabled in Left** (or map to Split Pane Right/Down).
- Tab groups remain available only in the Above/Below layout, where bars exist.
- **Alternative**, if the owner wants to keep groups: render each group as a sub-list under the worktree header with a thin 8 pt gap. This is not Rex and is not recommended.

---

## 12. Ordered implementation plan

**Batch 1: visible chrome** (G1, G2, G3 skeleton, G4, G5, G13, G14, G11). The goal is that the window *looks* like Rex.
1. Make Left the Rex layout. Left and Right render **no tab bars**. Make Left the default and migrate `above` → `left` once (G1).
2. Remove the full-width title strip in Left. Panes get 7 pt margins and a radius-12 card. The sidebar-hidden header shares the title row. Move the drag regions (G2, G14).
3. Write a new sidebar list (G3/G4/G5):
   - headers per worktree, rows for every tab, 32 pt rows, icon tile with a pane stack, capsule selection;
   - remove the head, captions, Δ column, counts and Add-repo row;
   - add the footer (filter, New worktree, Add repo).
4. Restyle the pane header to Rex (G13): UI font, program + cwd, 12/24 buttons, Float/Zoom/Close disabled when single, zoomed state, faint-on-focus and full-on-hover.
5. Rebind the title strip buttons (G11): eye = Activity with an unseen dot, ⌘ = palette, + = New Tab.

**Batch 2: behaviour**
1. Keys (G15, G16, G17): ⌘T new tab with cwd, ⌘K worktree picker, ⇧⌘P palette, ⌘/ sidebar, ⇧⌘S layout toggle.
2. Row interactions (G6, G7, G8): row and header context menus, rename via the top-centre prompt, row drag reorder and move to a worktree, hover × close, header collapse chevron.
3. Last-tab behaviour and selection fallback (G18).
4. Flatten tab groups in Left (G20 / §11.3).

**Batch 3: status and pickers**
1. Status on the icon tile and row (G9). Activity mode restyle (G10).
2. Picker and palette panel restyle and re-anchor (G19). Settings labels (G21).

**Tests to update:**
- Bar geometry: `tests/groups.rs`, `tests/dnd.rs`, `tests/shell.rs` (Left now has no bars).
- `tests/tab_status.rs`.
- The sidebar snapshot tests.
- Add tests that Left has no `tab_rects`, and that a sidebar row click selects worktree and tab.

---

## 13. Open questions for the owner

1. Keep the eye as "Changes" (22nd's meaning) or make it Activity as in Rex? The spec assumes Activity.
2. Keep any account or quota footer item (⚙), or move it entirely to Settings?
3. Is a dirty-worktree dot after the header label acceptable, or strict Rex (no dot)?
4. Flatten tab groups in the Rex layout (recommended) or keep them as sub-lists?

## 14. Not captured, and why

- **Hover-only styling** (row hover fill, tooltip texts): the background driver has no pointer-move command.
- **Dock badge pixels:** the Dock is not readable.
- **What Go to Directory's Return does:** the picker closes on driver re-focus.
- **Dragging across sessions:** not tried, to avoid moving anything into the owner's sessions.
- **Float pane visuals:** not exercised.

## 15. Owner answers (2026-12-08)

1. Title-row Activity button: behave exactly like Rex (Activity, unseen dot). The icon must match Rex's look, not a generic "AI" eye: draw it from our MIT icon set (Lucide, `scripts/patch-lucide-m.py`) at Rex's size and weight; never copy Rex assets.
2. Tab groups: flatten in the Rex layout (worktree header, one row per tab).
3. Dirty worktree: a small faint dot after the header label.
4. Accounts and quota: move entirely to Settings (no status-line or footer item).
