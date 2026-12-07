### Task S3: zsh shell marks (OSC 133 + OSC 7) in the 22nd zsh wrapper (S)

**Files:** Modify `crates/accounts/src/zsh.rs`; `crates/core/src/workspace/core.rs` `feature_env` body (adds `TWENTY2ND_SHELL_MARKS=1` when `shell_marks`).

**Interfaces:**
- Consumes: A0 `feature_env`.
- Produces: `.zshenv` v2: when `TWENTY2ND_SHELL_MARKS=1`, `precmd` emits `133;D;$?` (after a command), OSC 7 `file://$HOST$PWD` (percent-encoded), `133;A`; `PS1` gets a `%{\e]133;B\a%}` suffix re-applied each `precmd`; `preexec` emits `133;C`. The hooks stay last like `_twenty2nd_path`. Without the variable the script behaves exactly as v1.

- [ ] **Step 1: Write the failing tests:** `zshenv_v1_behaviour_without_env` (run `zsh -f -c` with `ZDOTDIR` = the dir and no variable: captured output has no OSC bytes and `PATH` handling as before), `zshenv_emits_marks_with_env` (scripted `zsh -i` under a PTY via `twenty2nd_term::Session` with `TWENTY2ND_SHELL_MARKS=1`: `ShellState` reaches `Prompt`, `cwd` equals the temp dir, `true; false` gives `last_exit == Some(1)`), `osc7_percent_encodes_spaces`. Skip with a message when `/bin/zsh` is missing.
- [ ] **Step 2: Run** `cargo test -p twenty2nd-accounts zsh`. Expected: FAIL.
- [ ] **Step 3: Implement.** Ghostty's MIT zsh integration may be read for the 133 placement; write our own script.
- [ ] **Step 4: Run** the tests (PASS) and the Main Gate.
- [ ] **Step 5: Commit** `accounts: zsh wrapper emits OSC 133 and OSC 7 when asked`.

