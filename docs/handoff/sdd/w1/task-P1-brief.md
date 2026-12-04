### Task P1: data root `%APPDATA%\22nd`

**Files:** `crates/proto/src/paths.rs`, `crates/proto/tests/proto.rs` (gate its Unix-mode assertion)

**Interfaces (produces):**
```rust
/// The data root: `$TWENTY2ND_HOME` when set and non-empty; else Mac `$HOME/Library/Application
/// Support/22nd`, Windows `%APPDATA%\22nd` (joined with `\`). Errors (never guesses) when the
/// platform's variable is missing. Pure: `env` is the only input.
pub fn data_root_for(p: Platform, env: &dyn Fn(&str) -> Option<OsString>) -> io::Result<PathBuf>;
impl Paths { pub fn from_env() -> io::Result<Paths>; /* = data_root_for(Platform::CURRENT, std::env::var_os) */ }
```
`ensure()` uses `perms::create_private_dir_all`. `socket()`/`MAX_SOCKET_PATH` unchanged (W2 adds `pipe_name()`).

- [ ] **Step 1: Failing tests:** `override_wins_on_both_platforms`, `empty_override_ignored`, `mac_root_unchanged` (exact string as today), `windows_root_under_appdata` (`APPDATA=C:\Users\u\AppData\Roaming` → `C:\Users\u\AppData\Roaming\22nd`, compared as a string), `windows_without_appdata_errors` (does not fall back to `HOME`/`USERPROFILE`).
- [ ] **Step 2: Run** `cargo test -p twenty2nd-proto` → FAIL. **Step 3: Implement.** **Step 4: Run** GM; GW `-p twenty2nd-proto` (needs T5 for term; until then `--keep-going`, note in commit).
- [ ] **Step 5: Commit** `feat(proto): %APPDATA%\22nd data root on Windows (W1 P1)`.

---

# Track T: `crates/term`

