### Task S9: hook install through the shim, status, spawn env (M)

**Files:** Modify `crates/accounts/src/{hooks.rs, shim.rs}`, `crates/core/src/workspace/core.rs` (`feature_env` adds the hook variables), `crates/core/src/accounts/session_accounts.rs` or the accounts start path (call `install_hooks` with the daemon exe from `core::daemon::bundle_paths`).

**Interfaces:**
- Consumes: S4 skip list, S5 subcommand, A0 `Features::agent_hooks`.
- Produces: `hooks::{claude_settings_json(hook_exe: &Path) -> String, install_hooks(layout: &Layout, hook_exe: &Path) -> Result<(), AccountError>, hook_status(layout: &Layout, hook_exe: &Path) -> HookStatus}` with `pub enum HookStatus { Current, Outdated, Missing, Foreign }`; files `<root>/agent-hooks/claude-settings.json` (0644, dir 0755, symlinks refused, `write_if_changed`); shim v2 (`SHIM_MARKER` stays `22nd-shim v1` so older shims are still skipped; the content gains the block): for `claude`, when `TWENTY2ND_AGENT_HOOKS` is a regular non-symlink file whose path starts with `$root/agent-hooks/` and the first argument is not in the skip list, `exec "$real" --settings "$TWENTY2ND_AGENT_HOOKS" "$@"`; for `codex`, only when `TWENTY2ND_CODEX_HOOK=1` (off in `Features::GPUI` until the owner opts in, because `-c notify=` replaces an owner `notify`), `exec "$real" -c "notify=[\"$hook_exe\",\"hook\",\"codex\"]" "$@"`. Both the system-account and account `exec` lines get the same treatment.
- [ ] **Step 1: Tests:** `install_writes_only_under_data_root` (Review Focus 1), `settings_json_names_the_hook_exe_and_events`, `hook_status_current_outdated_missing_foreign`, `shim_without_env_execs_unchanged`, `shim_adds_settings_for_claude_with_env`, `shim_ignores_hooks_path_outside_root`, `shim_skips_listed_subcommands`, `codex_hook_needs_opt_in`, `feature_env_names_hook_file_only_when_on`.
- [ ] **Step 2–5:** `cargo test -p twenty2nd-accounts -p twenty2nd-core hooks shim`, Main Gate, commit `accounts: agent status hooks through the shim`.

---

