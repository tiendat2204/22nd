### Task G3: terminal input: keys through `core::input`, IME, clipboard, mouse selection, focus (L)

**Files:**
- Create: `crates/app-gpui/src/terminal/{input.rs, ime.rs}`
- Modify: `crates/app-gpui/src/terminal/{view.rs, element.rs}`
- Test: in-file; `crates/app-gpui/tests/terminal_input.rs`

**Interfaces:**
- Consumes:
  - C5: `input::{InputEvent, ImeEvent, Key, Modifiers, WheelUnit}`, `terminal::input::{translate, TermInput, clipboard_action, ClipAction}`, `commands::Platform`.
  - C6: `TerminalState` (selection, `held`), `cell_at`.
  - G2: `TerminalView`, `TerminalElement`.
- Produces:
  - `terminal::input::key_events(ev: &KeyDownEvent) -> Vec<InputEvent>`: the `Key` press only. Printable text arrives through the input handler, not here.
  - `terminal::input::modifiers(m: &gpui::Modifiers) -> input::Modifiers` and `key(name: &str) -> Option<input::Key>` (gpui key names → `core::input::Key`).
  - `terminal::ime::{ImeModel, ImeEffect}`: spike 1's `ime.rs` as is, with its 13 tests.
  - `terminal::ime::TermInputHandler`, implementing `InputHandler` directly with press-and-hold off:
    - `replace_text_in_range` → `InputEvent::Ime(ImeEvent::Commit(text))` when marked text existed, else `InputEvent::Text(text)`;
    - `replace_and_mark_text_in_range` → `Ime(Preedit)`;
    - `bounds_for_range` → the cursor cell, for the candidate window.
  - `terminal::ime::strip_c0(s: &str) -> Cow<'_, str>`: drops C0 controls except `\r`, `\n` and `\t` from IME commits (spike 1, caveat 2).
  - Every gathered `InputEvent` batch goes through `translate(Platform::Mac, &events, held, &screen, has_selection, hovered, cell_h)`. The bytes go to `backend.write`.
  - The actions `Copy` / `Paste` (context `Terminal`) become `InputEvent::Copy` / `Paste(clipboard_text)` through `clipboard_action`.
  - The composition ends on blur and on window deactivation (`unmark_text` and preedit cleared).

- [ ] **Step 1: Write the failing tests** (Harness, `FakeBackend` write log). These are twins of `terminal_view.rs`'s input tests, with the same names where they exist:
  - `plain_letter_is_sent_once_via_text`, `ctrl_letter_is_control_byte` (`ctrl-c` → `\x03`), `shift_enter_is_esc_cr` (`\x1b\r`), `arrow_up_is_ss3` (`\x1bOA`);
  - `mac_option_text_is_plain` (`alt-b` with an input-handler text `∫` → `"∫"`), `cmd_keys_are_not_typed_and_cmd_q_quits`;
  - `mac_copy_keeps_the_selection`, `mac_copy_without_selection_sends_nothing`, `paste_uses_bracketed_mode` (`\x1b[200~x\x1b[201~`), `mac_bracketed_paste_keeps_crlf_as_m4`;
  - `ime_commit_is_sent_once_even_with_matching_text`, `preedit_is_not_sent`, `telex_tieengs_vieetj_sends_exact_bytes` (bytes `74 69 e1babf 6e 67 20 76 69 e1bb87 74`);
  - `ime_commit_with_c0_is_filtered` (`"´\x1c"` → `"´"`; Review Focus 5), `blur_ends_composition_in_terminal` (compose `"việ"`, click another pane → nothing more written to either session; Review Focus 5);
  - `wheel_points_become_lines_only_when_hovered`, `drag_selects_and_copy_takes_text`, `copy_after_scrolling_takes_the_selected_text`, `unfocused_view_sends_nothing`.
- [ ] **Step 2: Run** `scripts/cargo.sh test terminal_input`. Expected: FAIL.
- [ ] **Step 3: Implement.** Under a real IME, gpui routes Option keys to the IME first while composing (spike 1, caveat 1). Today's macOS behaviour (Option = text) does not need the gpui patch. Write the patch recipe (file `gpui_macos/src/window.rs`, skip the IME-first path when Alt is held and the handler opts in) into `crates/app-gpui/KNOWN-GAPS.md` and do not apply it.
- [ ] **Step 4: Run** the tests (PASS) and the GPUI Gate. Owner hand check, recorded for G12: live Simple Telex `echo tieengs vieetj` → `tiếng việt`.
- [ ] **Step 5: Commit** `app-gpui: terminal keys, IME and clipboard through core input`.

