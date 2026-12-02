### Task 3: Input encoding (`twenty2nd-term`)

**Files:**
- Create: `crates/term/src/input.rs`, tests inline in `#[cfg(test)] mod tests`
- Modify: `crates/term/src/lib.rs`

**Interfaces:**
- Produces: `pub enum Key { Char(char), Enter, Backspace, Tab, Escape, Up, Down, Left, Right, Home, End, PageUp, PageDown, Delete }`, `pub struct Mods { pub ctrl: bool, pub alt: bool, pub shift: bool }`, `pub fn encode_key(key: Key, mods: Mods, app_cursor: bool) -> Vec<u8>`, `pub fn encode_text(text: &str) -> Vec<u8>`, `pub fn encode_paste(text: &str, bracketed: bool) -> Vec<u8>`.
- egui-free: the app maps egui events to `Key`/`Mods`.

- [ ] **Step 1: Write failing tests:**
  - `enter_is_cr`: `encode_key(Enter, none, false) == b"\r"`.
  - `backspace_is_del`: `== b"\x7f"`.
  - `ctrl_c`: `encode_key(Char('c'), ctrl, false) == b"\x03"`.
  - `alt_is_esc_prefix`: `encode_key(Char('b'), alt, false) == b"\x1bb"`.
  - `arrows_respect_app_cursor_mode`: `Up` with `app_cursor=false` → `b"\x1b[A"`; with `true` → `b"\x1bOA"`.
  - `shift_tab`: `encode_key(Tab, shift, false) == b"\x1b[Z"`.
  - `ime_commit_emits_text_once`: `encode_text("ệ") == "ệ".as_bytes()`.
  - `bracketed_paste`: `encode_paste("a\nb", true) == b"\x1b[200~a\nb\x1b[201~"`; with `false` → `b"a\rb"`.
- [ ] **Step 2: Run, expect FAIL.** `cargo test -p twenty2nd-term input`
- [ ] **Step 3: Implement** `input.rs`. Also add `pub bracketed_paste: bool` to `Screen` (from the term mode) so the app can pick the paste encoding; update Task 2's snapshot code.
- [ ] **Step 4: Run, expect 8 new tests PASS** and Task 2's tests still pass.
- [ ] **Step 5: Commit** `feat(term): key, text and paste encoding`

