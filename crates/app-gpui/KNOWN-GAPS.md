# app-gpui known gaps

Accepted gaps of the gpui frontend at the pinned gpui rev
(`ce8287d2db6a529656c58b26161187b499652caf`). None is patched; each says what a fix would be.

## Option-as-Meta while an input method is composing (G3)

Today Option types text on macOS (`mac_option_text_is_plain`), as in the egui app, so nothing
is needed. Only a future "Option as Meta" setting would hit this.

**What happens.** With an IME input source active and marked text present, `gpui_macos`
sends the key to the input context *before* the key-down callback
(`crates/gpui_macos/src/window.rs`, `handle_key_event`, the `is_composing` branch). Telex then
commits the word and inserts the Option-composed character (`three` + Option+b → `three∫`);
the terminal's key handler never runs. After a committed word Option+b reaches the handler.

**Patch recipe (not applied).** Vendor `gpui_macos` under `vendor/` with a `[patch]` entry in
`crates/app-gpui/Cargo.toml`, then in `gpui_macos/src/window.rs`, `handle_key_event`:

1. Add an opt-in to gpui's `InputHandler` trait (`crates/gpui/src/platform.rs`), e.g.
   `fn alt_keys_skip_ime(&mut self) -> bool { false }`, and its `PlatformInputHandler`
   forwarder; `TermInputHandler` returns `true` when the setting is on.
2. Before the `if is_composing || is_ime_printable_key || …` branch, when
   `key_down_event.keystroke.modifiers.alt` is set and the handler opts in, skip that branch:
   run `run_callback(PlatformInput::KeyDown(…))` first, as for an uncomposed key, and only
   hand the event to the input context if the callback did not handle it.
3. The terminal then ends its composition (commit) before sending ESC + key, as it does for
   any key that types.

Re-run the live Telex hand check after applying it, and on every gpui bump.

## The input method's composition across a focus change (G3, G1b)

gpui has no public `discardMarkedText`. When a terminal (or text field) loses focus mid-word,
the view commits its own model's composition where it was typed, but AppKit's input context
may still hold the marked text and continue it in the newly focused input. Owner hand check:
Simple Telex, type `vie` in one pane, click another pane (and separately ⌘-Tab away), type `e`.
A fix would be the same kind of vendored `gpui_macos` patch calling
`[[self inputContext] discardMarkedText]` on focus change.

## Others (accepted for phase 2)

- A one-cell mouse selection: a drag that never leaves its press cell selects nothing (egui's
  click-clears rule, kept as is).

- VoiceOver / AX: gpui exposes no controls to accessibility.
- Windows stays on egui until phase 3.
