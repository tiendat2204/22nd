# 22nd: component directions (buttons, icons, badges)

Pick **A** or **B**. Each one has a component sheet (`sheet-*.png`, 1440x1100: every variant × state, the icon set, badges, colour roles, anatomy) and an in-context screen (`context-*.png`, 1440x900). The in-context screen uses the chosen layout: the ui-1 spec-sheet sidebar and the ui-2 terminal-native everything else. It shows the sidebar table with badges, the tab bar with icon buttons, the account picker band, a delete-worktree band and status-line chips. Sources are `sheet-*.html` and `context-*.html`. They are rendered with headless Chrome. Repo names are fake.

The rules below are shared by both directions.
- **Colour means one thing only.** fg = the one step forward. Red = loses data or kills work. Green = something live/running. Yellow = waiting on you, diverged or degraded. Grey = neutral. Hatch or g3 = unknown or unavailable. Each surface gets one primary.
- **Focus** is shown only by `+` corner marks: 7 px crosses, 4 px outside each corner, in fg. There is no outline ring. In a destructive dialog, focus starts on cancel.
- **The dialog becomes a docked band** that spans the full main column, with a 2 px top rule in the variant colour. It is no longer a floating box.
- Square corners everywhere. Rendering uses only flat fills, 1 px lines, alpha tints, the hatch and text. There are no shadows, gradients or blur. Each piece maps to `painter.rect_filled`, `painter.line_segment` and galleys.

## Direction A: filled spec plates

**Idea.** A control is a solid flat block, and the block's colour is its meaning. This is the same language as the inverted selected row and the active tmux tab. Labels are CAPS 11/600. The shortcut sits in a keyed sub-plate, split off by a 1 px rule. Hover lightens the block and pressed darkens it. Disabled is hatched. Busy keeps its colour under dark stripes and shows a spinner with "stopping…". Badges are the same plates at 18 px: a solid plate is a live fact, and a hatched plate means unknown or absent.

| Function | Variant | Colour (fill / text) | Icon |
|---|---|---|---|
| create worktree, add repo, add account, log in | primary | `#fafafa` / bg | git-branch-plus, folder-plus, user-plus, log-in |
| cancel, close dialog, refresh | secondary | `#27272a` / fg | x, x, refresh-cw |
| delete worktree + branch, remove account, kill terminal with a running agent | destructive | `#7f1d1d` / `#fef2f2` (hover `#991b1b`) | trash-2, user-x, circle-stop |
| run agent, resume | success | `#4ade80` / bg | play |
| re-share diverged config, retry daemon upgrade | warning | `#facc15` / bg | link-2, refresh-cw |
| inline table actions, tab-bar hints, log out, "add repo" row | ghost | none / dim, hover `#141416` | log-out, folder-plus |
| inline remove, row-hover delete | ghost·danger | none / `#f87171` | user-x, trash-2 |
| split right / split down / new tab / close tab | icon-only 26 px (22 px sm) | none / dim, hover surface, pressed inverted; close with a running agent hovers red | columns-2, rows-2, plus, x |
| agent RUN / WAIT / IDLE / unknown | badge | green / yellow / surface / hatch | activity, bell-dot, circle-dashed, circle-help |
| dirty Δn, ahead / behind | badge | surface / fg (Δ0 has no plate, g5) | (Δ glyph), arrow-up, arrow-down |
| account selected / signed in / signed out / unknown / system | badge | fg / surface + green dot / hatch / hatch / surface | check, circle-check, log-out, circle-help, monitor |
| branch | badge | `#18181b` / fg | git-branch |
| upgrading… / reconnecting… / error | badge | hatch / yellow / `#7f1d1d` | loader-circle, unplug, octagon-x |

**Risks.** Coloured plates are loud. With 12 worktrees, 12 green or yellow plates compete with the terminal for attention. To soften this, the sidebar could use plates only for RUN/WAIT and plain text for IDLE. CAPS 10–11 px gets soft on non-retina screens. Yellow and green plates need bg-coloured text, and a theme change must keep that. The busy-stripe overlay needs a clip rect in egui.

## Direction B: ruled tags

**Idea.** Brackets mean you can press it, and bars mean it reports a state. A pressable control is `[ label ]`, drawn as two 1 px bracket ticks with 4 px serifs, plus an icon and a lowercase label, all in the variant colour. It uses a command-line voice, and the shortcut is shown as faint text. Hover tints the control 8–12 % with its own colour. Pressed fills it solid and inverts the text, like the active tab. Busy adds a 2 px bar under the label. Disabled turns the brackets and text to g3. Ghost and icon-only controls have no brackets until hover. A state is never bracketed: it is a 2 px left bar plus a CAPS word in its colour. So a button can never be mistaken for a badge.

| Function | Variant | Colour (bracket+text; pressed fill) | Icon |
|---|---|---|---|
| create worktree, add repo, add account, log in | primary | `#fafafa`; fill fg | git-branch-plus, folder-plus, user-plus, log-in |
| cancel, close dialog, refresh | secondary | brackets `#52525b`, text dim; fill dim | x, x, refresh-cw |
| delete worktree + branch, remove account, kill terminal with a running agent | destructive | `#f87171`; fill `#f87171` | trash-2, user-x, circle-stop |
| run agent, resume | success | `#4ade80` | play |
| re-share diverged config, retry daemon upgrade | warning | `#facc15` | link-2, refresh-cw |
| inline actions, tab-bar hints, log out | ghost | dim; hover fg + underline | log-out, folder-plus |
| inline remove, row-hover delete | ghost·danger | `#f87171`, underline on hover | user-x, trash-2 |
| split right / split down / new tab / close tab | icon-only | dim; brackets appear on hover (red for close with a running agent); pressed inverted | columns-2, rows-2, plus, x |
| agent RUN / WAIT / IDLE / unknown | bar tag | green / yellow / g5 bar, faint text / g3 bar | activity, bell-dot, circle-dashed, circle-help |
| dirty Δn, ahead / behind, branch | plain text, no bar | dim (Δ0 in g5); branch in fg | arrow-up, arrow-down, git-branch |
| account selected / signed in / signed out / unknown / system | bar tag | fg / green bar, dim text / g5 / g3 / dim | check, circle-check, log-out, circle-help, monitor |
| upgrading… / reconnecting… / error | bar tag | dim / yellow / `#f87171` | loader-circle, unplug, octagon-x |

**Risks.** It is quieter. At a glance, RUN and WAIT are thinner signals than plates, so the sidebar relies on the bar colour. Brackets plus `+` focus marks get busy when they are close together, so keep at least 8 px between controls. The 1 px serifs must be pixel-snapped in egui (`painter.round_to_pixel`) or they blur at 1x. A new token is needed: `danger #f87171`. `#7f1d1d` is too dark to use as text on `#09090b`.

## Icon font

- **Lucide** comes from the npm package `lucide-static@1.73.0` (pinned; released 2026-11-14). The file is `font/lucide.ttf` at 976 KB with about 2,380 glyphs. The licence is **ISC**, with the Feather-derived parts under MIT. Both are permissive and only require keeping the notice. Ship `LICENSE` next to the font.
- **Subset.** The sheet uses 41 glyphs. Subsetting the font to those 41 icons gives `lucide-22nd.ttf` at **about 14 KB**, which keeps it far below the 300 KB RAM target. Build command: `pyftsubset lucide.ttf --unicodes=<list from font/codepoints.json> --no-hinting --desubroutinize --output-file=crates/ui/assets/fonts/lucide-22nd.ttf` (shipped: 13.5 KB, `crates/ui/assets/fonts/`, mapped in `crates/ui/src/icons.rs`). The code points are in Lucide's private-use area, for example `trash-2` U+E18E and `git-branch` U+E0E2. Map them as `const` chars in a small `icons.rs`.
- **Loading in egui.** Load the font with `include_bytes!` and `FontData::from_static`. Insert it into `fonts.font_data["lucide"]`, then append `"lucide"` as a fallback at the end of `FontFamily::Monospace` (and Proportional). After that, a glyph such as `"\u{e18e} delete"` renders inline in the same galley as Plex Mono. There is no image or texture pipeline. Lucide's glyphs are fully on the em box, so they line up with Plex at the same pt size. Use 13–14 px in buttons and 11–12 px in badges, where they read cleanly. For a pixel-perfect baseline, set `FontTweak { y_offset_factor }` to about +0.08.
- Lucide is 2 px-stroke outline only, so states never depend on a filled-vs-outline icon pair. Colour carries the state.

## Not done

There is no product code and nothing has been committed. The subset TTF is not checked in; it is described above.
