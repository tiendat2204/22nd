### Task K4: PowerShell-style pane header from `ShellState`

**Files:** `crates/ui/src/widgets.rs`, `crates/app/src/workspace_view.rs` (header only)

**Interfaces (produces):**
```rust
// ui/widgets.rs, beside prompt_segs:
/// `PS C:\…\repo [branch ✗]> name`: path shortened to `…\` + last two components when longer than
/// `max_chars`; branch/dirty as in prompt_segs; colours from the same tokens.
pub fn ps_prompt_segs<'a>(cwd: &'a str, branch: Option<&'a str>, dirty: bool, name: &'a str, max_chars: usize) -> Vec<Seg<'a>>;
// workspace_view: Windows header = ps_prompt_segs(shell_state.cwd or the worktree path, ..);
// Mac header unchanged (prompt_segs).
```

- [ ] **Step 1: Failing tests:** `ps_prompt_basic`, `ps_prompt_shortens_long_paths`, `ps_prompt_unc_path`, `ps_prompt_vietnamese_path_char_count` (counts chars, not bytes), `ps_prompt_shapes_pass_audit` (existing shape auditor), `mac_header_unchanged` (snapshot of today's segs).
- [ ] **Step 2: Run** → FAIL. **Step 3: Implement.** **Step 4: Run** GM; GW `--workspace`.
- [ ] **Step 5: Commit** `feat(app): PowerShell pane header on Windows (W1 K4)`.

---

# Track Z: packaging and CI

