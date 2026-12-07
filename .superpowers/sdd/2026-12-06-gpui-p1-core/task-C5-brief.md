### Task C5: `core::commands` and `core::input`: commands, key chords, terminal key translation (M)

**Files:**
- Create: `crates/core/src/{commands.rs, input.rs, terminal/mod.rs, terminal/input.rs}`
- Modify: `crates/core/Cargo.toml` (`twenty2nd-term`); `crates/app/src/shortcuts.rs` (re-export plus egui wrappers); `crates/app/src/terminal_view.rs:575-816` (moved out; `handle_input` calls core `translate` on `events_to_core(&events)`); `crates/app/src/egui_adapt.rs` (key/modifier/event adapters)
- Test: `crates/core/src/commands.rs` (the 22 shortcut tests), `crates/core/src/terminal/input.rs` (the input-translation tests from `terminal_view.rs`: every test exercising `translate`, `map_key`, `clipboard_action`, `is_app_chord` or `ime_duplicate_texts` through pure calls or through `egui::Event` lists, about 30), `crates/app/src/egui_adapt.rs`

**Interfaces:**
- Produces `twenty2nd_core::input`:
  - `#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)] pub enum Key`: every `egui::Key` variant in 0.38, same names. `Key::name(self) -> &'static str` returns egui's `Key::name` strings (single upper-case letter for `A`…`Z`).
  - `#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)] pub struct Modifiers { pub alt, ctrl, shift, mac_cmd, command: bool }`, with consts `NONE`, `ALT`, `CTRL`, `SHIFT`, `MAC_CMD`, `COMMAND` and `BitOr`.
  - `pub enum ImeEvent { Preedit(String), Commit(String), Other }`; `pub enum WheelUnit { Point, Line, Page }`.
  - `pub enum InputEvent { Text(String), Key { key: Key, pressed: bool, modifiers: Modifiers }, ModifiersChanged(Modifiers), Copy, Cut, Paste(String), Ime(ImeEvent), MouseWheel { unit: WheelUnit, delta_y: f32 }, Other }`.
- Produces `twenty2nd_core::commands`: `Command`, `ViewKey`, `pub use twenty2nd_os::Platform`, `LISTED`, `hint`, `view_hint`, `command_for_on(p, Key, Modifiers)`, `view_key_on(p, Key, Modifiers)`, `pub type Chord = (Key, Modifiers)`, `chord_for(p, Command) -> Option<Chord>` (made a plain `pub fn`; the test-only `allow` goes).
- Produces `twenty2nd_core::terminal::input`:
  - `pub struct TermInput { pub bytes: Vec<u8>, pub preedit: Option<String>, pub wheel_lines: f32, pub quit: bool, pub copy: bool }` (today's `Input`).
  - `ClipAction`; `clipboard_action(p, ev: &InputEvent, has_selection, held: Modifiers) -> ClipAction`; `is_app_chord(p, Key, Modifiers) -> bool`.
  - `pub fn ime_duplicate_texts(events: &[InputEvent]) -> Vec<bool>`; `pub fn mods(m: Modifiers) -> TermMods`; `pub fn map_key(key: Key, m: Modifiers) -> Option<TermKey>`.
  - `pub fn translate(p: Platform, events: &[InputEvent], held: Modifiers, screen: &Screen, has_selection: bool, hovered: bool, cell_h: f32) -> TermInput`. The body moves verbatim with egui's names swapped.
- Produces in `app`:
  - `egui_adapt`: `ToCore`/`ToEgui` for `Key` and `Modifiers` (exhaustive matches).
  - `pub fn events_to_core(events: &[egui::Event]) -> Vec<InputEvent>`: one output per input, so the indices match. Every event the terminal ignores becomes `InputEvent::Other`, and an IME `Enabled`/`Disabled` becomes `Ime(ImeEvent::Other)`. `MouseWheel` keeps only `delta.y`.
  - `shortcuts.rs`: `pub use twenty2nd_core::commands::*;` plus egui wrappers with today's names and signatures: `command_for_on(p, egui::Key, egui::Modifiers)`, `view_key_on(…)`, `chord_for(p, c) -> Option<(egui::Key, egui::Modifiers)>`, and the egui-only `consume_view_key(input: &mut InputState, p, vk)`. Callers in `workspace_view.rs`, `find_bar.rs` and `terminal_view.rs` do not change.

- [ ] **Step 1: Write the failing tests:**
  - Move the 22 shortcut tests and the input-translation tests. They build `InputEvent`s where they built `egui::Event`s, with the same expected bytes and flags.
  - `adapter_keeps_ignored_events_as_other` (`[Ime(Commit("a")), PointerMoved, Text("a")]` → 3 events, the middle one `Other`; `translate` yields the bytes `"aa"`; Review Focus 4).
  - `key_round_trips_for_every_variant` (each `egui::Key` in `egui::Key::ALL` → core → egui is the identity; `name()` is equal).
  - `modifiers_round_trip`.
- [ ] **Step 2: Run** `cargo test -p twenty2nd-core commands:: terminal::input::` and `cargo test -p twenty2nd egui_adapt`. Expected: FAIL.
- [ ] **Step 3: Implement.** `TerminalView::handle_input` builds `events_to_core(&ui.input(|i| i.events.clone()))` and keeps the rest of its flow.
- [ ] **Step 4: Run** the tests (PASS), then the Gate. The Windows clippy line matters here (AltGr/Alt-meta paths).
- [ ] **Step 5: Commit** `core: commands, key chords and terminal key translation`.

