### Task T2: Windows shell choice, PowerShell integration script, encoded command (pure)

**Files:** `crates/term/src/shell.rs` (tests inline), `crates/term/assets/pwsh-integration.ps1` (the script, `include_str!`), `crates/term/src/lib.rs` (`pub mod shell;`)

**Interfaces (produces):**
```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowsShell {
    Pwsh(String),               // absolute pwsh.exe from PATH (Store alias stubs skipped)
    WindowsPowerShell(String),  // %SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe
    Cmd(String),                // %ComSpec%, else %SystemRoot%\System32\cmd.exe
}
/// Order: pwsh on PATH -> System32 powershell.exe if it exists -> %ComSpec%. `env` is the
/// environment block (case-insensitive keys).
pub fn choose_windows_shell(env: &[(String, String)], probe: &dyn twenty2nd_os::which::FileProbe) -> WindowsShell;
/// The integration script (UTF-8 source of truth, `assets/pwsh-integration.ps1`).
pub fn pwsh_integration_script() -> &'static str;
/// Base64 of the UTF-16LE bytes, what `-EncodedCommand` expects.
pub fn encode_command(script: &str) -> String;
/// argv after the program: PowerShell -> ["-NoLogo","-NoExit","-EncodedCommand",<b64>]; Cmd -> [].
pub fn windows_shell_args(shell: &WindowsShell) -> Vec<String>;
/// Full spec: program, args, env TERM_PROGRAM=22nd, COLORTERM=truecolor, PYTHONUTF8=1 (if unset),
/// env_remove = FOREIGN_TERMINAL_VARS. `cwd` stays None (callers set it).
pub fn windows_shell_spec(shell: &WindowsShell) -> CommandSpec;
pub const MAX_ENCODED_LEN: usize = 24_000; // Orca's cap; CreateProcess allows 32 767 chars
```

Script contract (`pwsh-integration.ps1`, works on 5.1 and 7; uses `[char]27`/`[char]7`, not `` `e ``): saves the current `prompt` function (`$function:prompt`, which the profile may have replaced) into `$global:__22nd_prompt`; defines `global:prompt` that first captures `$?` and `$LASTEXITCODE`, then writes, as one string: `ESC]133;D;<code>BEL` (not before the first prompt), `ESC]7;file://<COMPUTERNAME>/<path with / and percent-encoding>BEL` only when the location's provider is `FileSystem`, `ESC]133;ABEL`, the saved prompt's output (or `PS <path>> ` if none), `ESC]133;BBEL`; restores `$LASTEXITCODE`. No file writes, no `Set-PSReadLineKeyHandler`, no `-NoProfile`.

- [ ] **Step 1: Failing tests:** `prefers_pwsh_on_path`, `skips_store_alias_pwsh`, `falls_back_to_system32_powershell`, `falls_back_to_comspec_then_cmd_exe`, `system32_path_is_absolute_not_path_lookup` (a `powershell.exe` earlier on PATH is ignored), `encode_known_vector` (`encode_command("dir") == "ZABpAHIA"`), `encode_non_ascii` (`"Việt"` round-trips through a test-only decoder), `script_fits_cap` (`encode_command(script).len() < MAX_ENCODED_LEN`), `script_has_no_profile_writes` (no `Out-File`, `Set-Content`, `Add-Content`, `>`, `-NoProfile`, `Set-PSReadLineKeyHandler`), `script_emits_osc_set` (contains `133;A`, `133;B`, `133;D`, `]7;file://`), `args_for_powershell_and_cmd`, `spec_env` (`TERM_PROGRAM=22nd`, `COLORTERM=truecolor`, `PYTHONUTF8=1` only when unset).
- [ ] **Step 2: Run** `cargo test -p twenty2nd-term shell` → FAIL. **Step 3: Implement** (std-only base64 encoder, as `usage/sha256.rs` is std-only). **Step 4: Run** GM.
- [ ] **Step 5: Commit** `feat(term): windows shell choice and PowerShell OSC integration (W1 T2)`.

