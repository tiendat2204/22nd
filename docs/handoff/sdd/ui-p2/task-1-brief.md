### Task 1: Display titles

**Files:**
- Modify: `crates/app/src/tabs.rs` (next to `session_name`)
- Test: `crates/app/src/tabs.rs` tests

**Interfaces:**
- Produces: `pub fn display_title(info: Option<&SessionInfo>, shell: &str) -> String` and `pub fn strip_status_glyphs(title: &str) -> &str`.
  - Agent sessions (`info.status.agent.is_some()`) with a non-empty OSC title: the title with leading spinner/status glyphs stripped (Braille `U+2800..=U+28FF`, `✢ ✳ ✶ ✻ ✽ ✱ * · ● ○`, followed by whitespace) and outer whitespace trimmed.
  - Everything else: today's `session_name(info, shell)` (shell titles keep the last-path-component rule).
  - Empty after stripping → `session_name(info, shell)`.

- [ ] **Step 1: Write the failing tests** `strips_spinner_and_status_glyphs` (table: `"⠋ Fix quota bars"`→`"Fix quota bars"`, `"✳ Claude Code"`→`"Claude Code"`, `"✻  Editing  "`→`"Editing"`, `"plain"`→`"plain"`, `"⠋"`→`""`), `agent_uses_trimmed_osc_title`, `shell_keeps_last_path_component` (`"user@host:~/src/22nd"`→`"22nd"`), `empty_agent_title_falls_back_to_session_name`.
- [ ] **Step 2: Run** `cargo test -p twenty2nd tabs::` — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — PASS.
- [ ] **Step 5: Commit** `tabs: display titles from the program's title, status glyphs stripped`.

