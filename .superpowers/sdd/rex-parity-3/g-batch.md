# Rex parity batch G (UI/UX round 3): controller calls (2026-12-08, Windows)

Owner (going to sleep): "cứ dựa theo rex mà làm đi"; "research xem rex còn gì áp dụng được nữa không (uiux)";
"research xong thì tự phân tích làm nhé". Research: `research.md` in this folder (section 5 = the designs).
Common rules: `../rex-parity-2/common.md` (binding), plus:
- RAM: at most 3 agents at once; every agent `export CARGO_BUILD_JOBS=4`, cargo serially, never in the background.
- Each Command appended at the END of the enum / GPUI_ONLY / PALETTE / gpui `actions!`+`command_table!` / `IDS`
  + golden list in `crates/core/src/keybindings.rs`; palette-only ones also in `PALETTE_ONLY` and the `matches!`
  guard in `crates/app-gpui/tests/flows.rs` `no_keys_reach_ptys_from_new_chords`. New `Features` flag → the
  `gpui_only_commands_each_have_a_flag` count. New setting → not written at default, `diagnostics.rs` exhaustive
  destructure, settings tests. Chords must not clash with F4 reserved chords (⌘H, ⌥⌘H, ⌘M) or F7 menu.
- egui (`Features::NONE`) unchanged. SharedCore: only `with`/`with_mut`. Protocol 7 (append-only, avoid).
- Rex is a black box: only its public docs (cited in research.md). Mark inferences.
- Report: `task-G<n>-report.md` here, Design section first; Mac tests + hand check; "later".

## Controller calls
- **Do:** G1 text-editing keys, G2 paste files/images as paths, G3 clickable URLs (MVP, no OSC 8), G4 double/
  triple-click selection, G5 keyboard scrollback + standard chords, G6 Rename Tab/Pane, G7 Change Theme… rows,
  G8 Autobalance splits (default off).
- **Skip:** G9 right-click menus — Rex's docs do not describe them; owner decides (logged in KNOWN-GAPS
  "For the owner to decide").
- G1 bytes (^A ^E ^U, ESC b / ESC f) are the common macOS terminal convention (inference, Rex lists only chords).
  User bindings in keybindings.json win; copy mode (F3) owns keys while active.
- G2 images: `$TMPDIR/22nd-paste/` dir 0700, files 0600, older than 24 h removed at launch; never in the 22nd home
  sync paths; no logging of paths beyond what is pasted.
- G3: `links_open_apps` default Ask; only http/https/file/mailto auto-detected; ⌘-click opens; plain click selects.
- G6: label persisted in layout.json (optional field); display order user label > program title (E1) > OSC
  title > session name.
- Built-differently items (⇧⌘X copy mode, ⌘B sidebar, ⇧⌘W close tab, ⌥⌘ arrows, ⌘T launcher, resume flags) stay
  as they are tonight; listed for the owner.

## Waves (file-overlap aware)
1. G1 (core input.rs), G4 (selection + view mouse), G7 (prefs/actions + palette rows).
2. G5 (commands/chords/scroll), G6 (launcher prompt + layout + titles), G2 (paste path in view.rs).
3. G3 (links + view hover/click), G8 (panes autobalance).
Merge order for append points: G7 → G5 → G6 → G2 → G3 → G8 (G1/G4 may add a flag only).
