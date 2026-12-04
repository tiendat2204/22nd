### Task K2: terminal keys on Windows (clipboard events, find, quit)

**Files:** `crates/app/src/terminal_view.rs`, `crates/app/src/find_bar.rs` (find next/prev via `view_key_on`)

**Interfaces (produces):**
```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipAction { CopySelection, Send(Vec<u8>), Paste(String), None }
/// egui's clipboard events per platform. Mac: Copy -> CopySelection, Cut -> None, Paste -> Paste
/// (today's behaviour). Windows: Copy -> CopySelection if `has_selection` else Send([0x03]);
/// Cut -> Send([0x18]); Paste -> Paste.
pub fn clipboard_action(p: Platform, ev: &egui::Event, has_selection: bool) -> ClipAction;
// translate(): `if modifiers.mac_cmd` becomes `if is_app_chord(p, key, modifiers)` where
pub fn is_app_chord(p: Platform, key: Key, m: Modifiers) -> bool; // Mac: m.mac_cmd (unchanged); Windows: view_key_on(..).is_some()
```

- [ ] **Step 1: Failing tests:** `mac_clipboard_unchanged`, `windows_ctrl_c_without_selection_sends_etx`, `windows_ctrl_c_with_selection_copies`, `windows_cut_sends_ctrl_x`, `windows_paste_bracketed`, `windows_ctrl_shift_letter_not_typed_when_bound` (Ctrl+Shift+F dropped from terminal input), `windows_unbound_ctrl_shift_letter_reaches_terminal_as_ctrl` (Ctrl+Shift+E → `^E`, as Windows Terminal), `find_keys_per_platform` (Mac ⌘F/⌘G/⌘⇧G; Windows Ctrl+Shift+F/F3/Shift+F3).
- [ ] **Step 2: Run** → FAIL. **Step 3: Implement.** **Step 4: Run** GM.
- [ ] **Step 5: Commit** `feat(app): Windows terminal clipboard and find keys (W1 K2)`.

