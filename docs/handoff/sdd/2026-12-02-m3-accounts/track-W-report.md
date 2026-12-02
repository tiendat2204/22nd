# Track W report: shims (W1) and zsh `ZDOTDIR` wrapper (W2)

Status: DONE
Branch: `m3/w` (worktree `/Users/admin/WebstormProjects/22nd-m3w`), from `m3/s` at `7b3d498`. Not pushed.

Commits:
- `1c45253 feat(accounts): claude/codex shims that read the selection at each run`
- `0c2d1aa feat(accounts): zsh ZDOTDIR wrapper keeps the shim dir first`

## Process
- W1: RED (unresolved imports) → GREEN 12/12 in `--test shim`.
- W2: RED (unresolved imports) → GREEN 6/6 in `--test zsh` (5 planned + 1 extra).
- Before each commit: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` clean, `cargo test --workspace` all pass (111 passed, 23 suites after W2).
- Final: `--test shim --test zsh` run 3 times, 12 + 6 passed each time (about 0.8 s and 0.5 s).

## Contract delivered
- `shim.rs`: `pub const SHIM_MARKER = "22nd-shim v1"`; `pub fn shim_script(root: &Path, tool: Tool) -> String`; `pub fn install_shims(layout: &Layout) -> Result<(), AccountError>` (bin/ 0755; each shim written only when content or mode differs; temp file `.<tool>.tmp-<pid>` + rename; mode 0755). Also `pub(crate) fn write_if_changed(path, content, mode)`, which `zsh.rs` reuses.
- `zsh.rs`: `pub const SHIM_DIR_ENV = "TWENTY2ND_SHIM_DIR"`, `pub const USER_ZDOTDIR_ENV = "TWENTY2ND_USER_ZDOTDIR"`, `pub fn zshenv_script() -> String` (exactly the text in the plan), `pub fn install_zsh(layout) -> Result<(), AccountError>` (creates `shell/zsh` 0755, writes `.zshenv` 0644 when it changed).
- `tests/common/mod.rs`: `fake_tool(dir, name) -> PathBuf`, `run(Command) -> (i32, String, String)`, `shell(home, env) -> Session` (`/bin/zsh -l`, 250x40, `cwd = home`), `wait_for(&Session, needle, timeout) -> bool` (polls every 50 ms), plus `screen_text(&Session) -> String`. `#![allow(dead_code)]`, because each test binary uses only some helpers.

## Shim behaviour (POSIX sh; external tools are only `/usr/bin/head` and `/usr/bin/grep`)
- The root is single-quoted with `'` → `'\''`. The id comes from the override variable, otherwise from the first line of `selected-<tool>` (read with the `read` builtin).
- `PATH` is split on `:` with globbing off (`set -f`). Empty entries and `<root>/bin` are skipped, as is any entry whose `<tool>` is a directory, is not executable, or has `22nd-shim` in its first 256 bytes.
- The script prints only the fixed messages and the id. It unsets `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN` and `CLAUDE_CODE_OAUTH_TOKEN` by name (Claude only), then the override variable. It never reads or prints their values.
- Exit codes: 127 when no real binary is found; 1 for an invalid id or a missing account dir. In both exit-1 cases the real binary does not run (the tests check this).

## Deviations (small, all additive or stricter)
1. The shim also rejects ids that start with `-`, matching the `AccountId` rule. The character class is spelled out letter by letter instead of `a-z`, so the locale's collation cannot change which characters pass.
2. `common::shell` also removes `TWENTY2ND_SHIM_DIR` from the inherited env, so `no_shim_env_means_no_hook` still holds when the tests run inside a 22nd terminal. A test that sets the variable through `env` still gets it.
3. Extra test `install_zsh_writes_wrapper_once`: content matches `zshenv_script()`, mode is 0644, and a second install leaves the mtime unchanged.
4. The W2 tests print values between marker characters (for example `print -r -- Z=${+ZDOTDIR}=` → `Z=0=`), so the echoed command line can never match the expected text. Tests that need no rc files write an empty `~/.zshrc`.

## Notes for F/I
- `two_shim_dirs_on_path_do_not_recurse` finishes well under 2 s. The other root's shim is skipped by its marker, not just by the `<root>/bin` check.
- The wrapper's `${path:#$TWENTY2ND_SHIM_DIR}` treats the shim dir literally only while `GLOB_SUBST` is off (the zsh default). The text is kept verbatim from the plan.

## Fix round 1 (shim: `system` selection, symlinked account dir)

Commit: `1487a66 fix(accounts): shim treats system as the owner's login, refuses symlinked account dirs` on `m3/w` (not pushed). Files: `crates/accounts/src/shim.rs`, `crates/accounts/tests/shim.rs` only.

- A selected or override id of `system` is now treated exactly like an empty id: `if [ -z "$id" ] || [ "$id" = system ]; then exec "$real" "$@"; fi`, so the binary runs unchanged (no config env set, auth variables not unset). This matches Track P, which stores the System selection as `system`. Previously the shim looked for `accounts/<tool>/system`, did not find it and exited 1.
- Before the existing `-d` check, the shim now runs `if [ -L "$dir" ]`, which prints `22nd: <tool> account dir for '<id>' is a symlink; refusing to use it` to stderr and exits 1. The two checks together mean the dir must be a real directory, not a symlink.
- TDD: new tests `system_selection_runs_real_binary` and `symlinked_account_dir_is_refused`. Both failed first (RED: 2 FAILED) and passed after the change (GREEN).
  - `system_selection_runs_real_binary` covers: a selection file holding `system` for claude (with `ANTHROPIC_API_KEY`, which stays set) and for codex; and override `TWENTY2ND_CLAUDE_ACCOUNT=system` winning over a selected existing account.
  - `symlinked_account_dir_is_refused` covers: exit 1, stderr names `'work'` and the symlink, and the real binary does not run.
- Commands, all in `/Users/admin/WebstormProjects/22nd-m3w`:
  - `cargo fmt --check`: clean
  - `cargo clippy --workspace --all-targets -- -D warnings`: clean
  - `cargo test -p twenty2nd-accounts --test shim`: 14 passed
  - `cargo test -p twenty2nd-accounts` ×3: 25 passed, 0 failed each time
  - `cargo test --workspace`: 113 passed, 0 failed
