### Task A1: accounts compile on Windows (feature arrives in W3)

**Files:** `crates/accounts/src/{lib,home,store,mcp,model}.rs`, `crates/accounts/tests/*.rs` (Unix-only files get `#![cfg(unix)]`; `model.rs`/`status.rs` stay platform-free if they compile)

**Interfaces (produces):**
```rust
// lib.rs
#[cfg(unix)] pub mod link; #[cfg(unix)] pub mod runner; #[cfg(unix)] pub mod shim; #[cfg(unix)] pub mod zsh;
// model.rs: AccountError gains (appended)
Unsupported(&'static str),   // Display: "accounts on Windows arrive in W3"
// home.rs
impl AccountsHome {
    pub fn install(&self) -> Result<(), AccountError>;   // Windows: Err(Unsupported(..)), creates nothing
    pub fn tool_present(&self, tool: Tool) -> bool;       // Windows: PATH lookup of claude/codex (PATHEXT)
}
// store.rs, mcp.rs, home.rs: every mode()/from_mode() via twenty2nd_os::perms (same Unix modes).
```

- [ ] **Step 1: Failing tests:** `unsupported_error_text`, `store_files_still_0600` and `account_dir_still_0700` (Unix, through the new helpers), Windows-only `install_is_unsupported_and_writes_nothing`.
- [ ] **Step 2: Run** `cargo test -p twenty2nd-accounts` → FAIL. **Step 3: Implement.** **Step 4: Run** GM; GW `-p twenty2nd-accounts`.
- [ ] **Step 5: Commit** `feat(accounts): compile on Windows; env-var accounts are W3 (W1 A1)`.

---

# Track U

