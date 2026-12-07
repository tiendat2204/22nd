# Task S3 report: zsh shell marks

Status: DONE. Branch rx-s3 (base 6063dcc). Commit: "accounts: zsh wrapper emits OSC 133 and OSC 7 when asked".

## What
- crates/accounts/src/zsh.rs: `.zshenv` now "v2". Unchanged v1 part; new block gated on `TWENTY2ND_SHELL_MARKS=1`:
  - `_twenty2nd_marks_first` (kept first in precmd_functions) captures `$?`, so user hooks can't clobber it.
  - `_twenty2nd_marks_precmd` (kept last): emits `133;D;<status>` only if a command ran since the last prompt, OSC 7, `133;A`; strips and re-appends the `%{ESC]133;B BEL%}` suffix on PS1 every prompt (so themes that rebuild PS1 in their own precmd, e.g. p10k, still get B).
  - `_twenty2nd_marks_preexec` (kept last): `133;C`.
  - OSC 7 percent-encoding via zsh `[##16] #MATCH` under `LC_ALL=C` (byte-wise; spaces, `%`, UTF-8 verified).
  - Anti double-emit: on the first prompt (before our suffix exists) if PS1 already contains `133;` or a known emitter hook (`__vsc_*`, `_ghostty_*`, `iterm2_*`, `__wezterm_*`, `_kitty_*`) is in precmd_functions, our hooks remove themselves and emit nothing.
- crates/core/src/workspace/core.rs `feature_env`: adds `TWENTY2ND_SHELL_MARKS=1` when `features.shell_marks`.

## Tests (all pass)
accounts tests/zsh.rs: zshenv_v1_behaviour_without_env, zshenv_emits_marks_with_env, osc7_percent_encodes_spaces, owners_own_133_emitter_is_not_doubled, owners_precmd_and_theme_prompt_survive (+ existing 6; header assertion bumped to v2). core: feature_env_sets_shell_marks_only_when_on. Full Main Gate green (fmt, 3 clippy runs, workspace tests, light scheme, check-standalone).

## Deviations
1. OSC 7 host is `localhost`, not `$HOST`: `twenty2nd_term::osc::is_local_osc7` accepts only empty/localhost/`$HOSTNAME` env of the app process; on macOS GUI apps HOSTNAME is normally unset and zsh's `$HOST` (e.g. `Mac.local`) would be dropped as remote. Needs no change in term.
2. Tests do not use `twenty2nd_term::Session`: the unix `Session::shell_state()` is currently a stub (returns default, "not tracked yet"). Tests run zsh -i under `/usr/bin/script` and fold the raw bytes with `OscScanner` + `ShellState::apply`. Once the unix session tracks marks, a Session-based test can be added.
3. Added the second hook `_twenty2nd_marks_first` (not in the brief) for robust `$?`.

## Concerns / owner hand checks
- Hand check in a real gpui terminal with the owner's own zsh config (oh-my-zsh + p10k): prompt looks normal, no stray text, `last_exit` / cwd update. p10k with instant prompt not exercised.
- Heuristic emitter detection runs once per shell at the first prompt; an emitter loaded later is not detected.
- Tests use sleeps (0.8s + 0.4s/line) with `script`; macOS-only invocation (`script -q /dev/null cmd`).

## Fix round 1
Done in one new commit on rx-s3. All 10 items applied in `.zshenv` v2 (zsh.rs) and tests/zsh.rs.
- 1: globals declared once with `typeset -g` (no warncreateglobal output; tested).
- 2/3: the emitter check runs on every precmd; the OSC introducer `$'\e]133;'` is matched (colour code `38;5;133` test); hook list gains `_ksi_*`; on stand-down our hooks remove themselves and PS1 is already stripped.
  - Refinement: our A/B wrapper is stripped only when PS1 equals exactly what we left (`_twenty2nd_last`). Otherwise stripping would eat an owner's identical `133;A..B` and hide it from detection (the first fix attempt failed that test).
- 4: A is a PS1 prefix, B a suffix, re-applied each prompt; precmd prints only D and OSC 7. With `noprompt_percent` A is printed from precmd and B is skipped (6).
- 5: `_twenty2nd_marks_first` removed; `builtin local st=$?` first line (zsh keeps `$?` per hook; the earlier "hooks clobber $?" reasoning was wrong).
- 7: `builtin print/setopt/local`. 8: `[[ -t 1 ]] || return` before printing (D flag stays pending; preexec C also guarded). 9: variable read and `unset` (tested).
- 10: tests are macOS-only, with a 20 s kill deadline; new tests for a hook-built theme (A+B on first prompt), a 133 emitter set in a hook, colour-code false positive, warncreateglobal, variable unset, and OSC 7 with `LANG=en_US.UTF-8` and an en dash (`%E2%80%93`).
- Known limit: a hook added after ours (add-zsh-hook in .zshrc) is not visible on the very first prompt before our hook runs (ours runs first then), so the first prompt can carry one OSC 7 and one C before the stand-down; every later prompt is clean. Tests assert at most one.
- Gate: fmt, 3 clippy runs, accounts tests, check-standalone green (core untouched this round; full workspace test run from round 0 stands).
- Owner hand check unchanged: p10k / oh-my-zsh with instant prompt.

## Fix round 2
- Important (venv/conda `PS1="(venv) $PS1"`): our marks are now `133;A;aid=22nd` / `133;B;aid=22nd` (term's `parse_shell_mark` reads only the first field after 133, so no term change). Every precmd removes our exact A/B strings wherever they sit in PS1 (`${PS1//"$a"/}`), then runs the owner-emitter check on what is left (the `_twenty2nd_last` comparison is gone), then re-wraps, so `(venv) ` ends up inside our A/B. The owner's own `133;A`/`133;B` can never be mistaken for ours. A `deactivate` restore that brings back an old PS1 containing our marks is cleaned the next prompt.
- Test `venv_style_ps1_prefix_keeps_the_marks_and_restores_cleanly`: marks stay on, `D;1`/`D;0` and OSC 7 continue, one A/B per prompt, clean after restore.
- Minor: test renamed `hook_theme_gets_a_and_b_on_later_prompts` and asserts per prompt. The first prompt with a hook-set PS1 has no A/B (our hook runs before the owner's hook sets PS1); the next prompts do.
- Minor: allexport in the owner's `.zshenv` no longer exports our variables (`noallexport` around declarations, and `localoptions noallexport` in both hooks; allexport restored after). Test `allexport_in_zshenv_does_not_export_our_variables`.
- Gate: fmt, 3 clippy runs, accounts tests, check-standalone green.
