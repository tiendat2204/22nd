# Task F4 review: rebindable shortcuts (`rx-f4`, 6069de8)

Reviewed `git diff 9e9c6dd...rx-f4` by reading only (no cargo run). The gpui source was read at
zed rev `ce8287d` (`window.rs` around line 7039, `app.rs` around lines 2995–3166, `keymap.rs`,
`platform/keystroke.rs`).

## Summary

The core design is sound. Parsing never panics, warnings never carry a path, the last claim
wins, and swaps work. The gpui rebind keeps the binding order. The interceptor reads the live
keymap correctly under the documented gpui invariants. egui is untouched.

There is one blocking defect: an existing gpui test panics on this branch, and it will still
panic after the E3 merge unless the controller extends E3's guard. The E3 merge also needs a
specific set of edits to `IDS`, the golden test and the test lists (see the end).

## Critical

None.

## Important

### I1. `flows::no_keys_reach_ptys_from_new_chords` panics on `rx-f4`, and after the E3 merge too

- **Where:** `crates/app-gpui/tests/flows.rs:850-851` (rx-f4).
- **Cause:** the test walks `GPUI_ONLY` and calls `chord_for(Platform::Mac, *c).expect("a Mac chord")`.
  F4 appended `Command::ReloadKeybindings` to `GPUI_ONLY` with no chord.
- **Scenario:** on the Mac, `cargo test` (the report's "full cargo test") panics with
  `a Mac chord`. Cross-clippy compiles tests but never runs them, so the gate missed it.
- **After the E3 merge:** gpui-port already replaced the `expect` with a `let … else` that asserts
  `matches!(c, Command::BalanceSplits | Command::SplitBestFit)`, `"{c:?} lost its Mac chord"`.
  `ReloadKeybindings` fails that assert.
- **Fix:** at merge, make the guard
  `matches!(c, Command::BalanceSplits | Command::SplitBestFit | Command::ReloadKeybindings)`, and
  update its comment ("The palette-only commands have no chord …"). If `rx-f4` is fixed before
  the merge, use the same `let … else` with `ReloadKeybindings` only.

## Minor

### M1. A command that loses its primary chord but keeps an alternative reports no chord

- **Where:** `crates/core/src/keybindings.rs:408-414` (loser cleanup), `:419-421` (`chord`) and
  `:433-439` (`hint`).
- **Scenario:** `[{"command":"new_tab","keys":"cmd-t"}]` is a likely first rebind. `OpenLauncher`
  loses ⌘T but keeps ⌘K. `chord(OpenLauncher)` and `effective_chord` then return `None`, and the
  hint is `""`, even though ⌘K still opens the launcher. F7's menu would show no key for it.
- **Fix:** in the `lost` loop, when `b.chord` is cleared and `b.alternatives` is not empty, set
  `b.chord = Some(b.alternatives.remove(0))`. Add one assertion to `the_later_claim_wins_a_chord`.

### M2. `set_features` lost its doc comment to `load_keymap`

- **Where:** `crates/core/src/workspace/core.rs:379-382`.
- **Problem:** `load_keymap` was inserted between `set_features`'s doc line ("Turn the Rex-adopt
  behaviours…") and that function. `load_keymap` now opens with the wrong sentence, and
  `set_features` has no doc.
- **Fix:** move the line back above `pub fn set_features`.

### M3. Untested warning branches

- **Where:** `keybindings.rs:321-324` (unreadable file), `:461-464` (missing or non-string
  `"command"`), and `models.rs:429` (the status line).
- **Gap:** no test covers `cannot read it (…)`. None asserts the rule that a warning carries no
  path. None covers `no "command"`.
- **Fix:** in `load_reads_the_home_file`, create a directory named `keybindings.json` in a temp
  dir and assert:
  - there is one warning;
  - the defaults apply;
  - `!km.warning().unwrap().contains(dir.path().to_str().unwrap())`.

  Add `{ "keys": "cmd-y" }` to `bad_entries_warn_and_the_rest_applies`.
- **Why it is fine today:** `io::Error` Display has no path (for example "Is a directory (os
  error 21)"), and serde_json errors give only the line and column. So nothing leaks now. The test
  would pin that.

### M4. `keymap::apply`'s rest-preserving rebind has no direct test

- **Where:** `crates/app-gpui/src/keymap.rs:264-284`.
- **Reading:** the logic looks correct.
  - gpui's `Keymap::bindings()` is insertion-ordered.
  - `clear` bumps `version`.
  - `bind_keys` and `set_menus` take borrows that are released at once.
- **Gap:** nothing checks that the non-command bindings survive a rebind in the same order. Those
  include terminal ⌘C `Copy`, which must stay after `CopySelection`, the launcher's ⌃J/⌃K, the kit
  and the band.
- **Fix:** in `rebound_close_pane_fires_once_held`, take two snapshots of the non-command
  bindings, before and after the reload: `(action name, keystroke, context)` from
  `cx.key_bindings().borrow().bindings().filter(|b| command_of(b.action()).is_none())`. Assert
  they are equal.
- **Also:** add one sentence to the KNOWN-GAPS gpui-internals list. `apply` relies on two things:
  bindings that are added later take precedence among equal contexts, and `bindings()` keeps the
  order they were added in.

### M5. `once_chords` does more work per keystroke than it needs to

- **Where:** `crates/app-gpui/src/shell/mod.rs:352-362`.
- **Cost:** on every key, it runs `command_of` on every binding (about 120 bindings × up to about
  45 `TypeId` checks each), then clones each fire-once `Keystroke` (with its `String`s). It runs
  again in `held_chord` when a chord was noted. That costs microseconds, so it is fine at
  key-repeat rate.
- **Correctness:** this is correct. The interceptor runs before `dispatch_key`
  (`window.rs:7039`), and no `RefCell` borrow is outstanding then.
- **Fix (optional):** match `ks.key`/`ks.modifiers` against the typed keystroke before calling
  `command_of`, and return one `Option<Command>` instead of building the vector. Alternatively,
  cache the result by `Keymap::version()`.

### M6. User chords may take keys the terminal needs

- **Where:** `keybindings.rs:183-186, 211-213`.
- **Scenario:** `ctrl-c`, `ctrl-d`, `ctrl-z` and `alt-b`/`alt-f` are accepted. As Workspace
  bindings, they win over the terminal's key handling, so ^C stops reaching the shell.
- **Fix:** this is the owner's call. Either refuse ctrl-only and alt-only letter chords, or warn
  ("… is a terminal key; the shell no longer sees it"). At least note it in the file-format docs.

### M7. Smaller items

- `warning()` (`keybindings.rs:446-449`) puts user strings into the status line verbatim and
  without a length limit. A 10 KB command id, or 100 bad entries, makes a huge Notice. Cap each
  item (about 40 characters) and the count ("… and N more").
- A UTF-8 BOM makes the whole file "not valid JSON (… line 1 column 1)". Use
  `text.trim_start_matches('\u{feff}')` in `from_json`.
- A broken file on Reload drops every custom binding until the file is fixed (spec-conformant).
  Keeping the last good keymap and adding the warning would be friendlier while someone edits the
  file. This is optional.
- A user chord that names a shifted symbol (`cmd-shift-]`) leaves the loser's twin
  (`cmd-shift-}`) bound. In gpui's `should_match` at this rev, a typed ⌘⇧] matches only the
  literal binding, so the US layout is fine. The report already lists twins for user chords as
  later work.

## Checklist results

- **Parsing and validation.**
  - No panic path. `split_once` and the `filter` handle `cmd--`, `--` and `cmd---`. Unknown keys
    and modifiers are errors.
  - serde_json's recursion limit turns deeply nested input into an error.
  - A non-array file, a non-object entry or a wrong-typed `keys` each give a warning.
  - Warnings contain no paths (see M3).
  - The reserved chords ⌘F, ⌘G, ⇧⌘G, ⌘C, ⌘Q (via `view_key_on`) and ⌘V are refused and tested.
  - The chord must include cmd, ctrl or alt, and this is enforced.
- **Conflicts.**
  - The rank-ordered claims give "later wins". Defaults are rank 0, and file entries rank by
    position.
  - The `X moved from A to B` warning is tested. A swap gives no warning. A duplicate entry gives
    "listed twice".
  - `default_keymap_is_the_table` asserts no warnings, which proves the defaults have no conflict.
  - `no_chord_runs_two_commands_after_a_merge` checks that no chord runs two commands.
- **Held-key interceptor.** It is correct and cheap enough (M5). The interceptor and
  `held_chord` read the same live keymap, so they cannot disagree. A held rebound
  `reload_keybindings` only re-reads the file.
- **Menu re-install.** Present at `keymap.rs:283`, and it is safe:
  - `set_menus` borrows the keymap after `bind_keys` has released it;
  - no entity is read;
  - it runs from `effects::apply` outside `core.with`.

  Today the menu holds only Settings… (⌘,) and Quit.
- **SharedCore.**
  - The diff has a single `with`: `effects.rs` reads `Arc::clone(&c.keymap)` inside it and calls
    `keymap::apply` after it.
  - `Shell::new` uses the plain `WorkspaceCore` before it is wrapped.
  - There is no `view.update` or `entity.read` inside a closure.
- **egui.**
  - `Features::NONE.keybindings` is false, so `load_keymap` returns early.
  - `ReloadKeybindings` is refused by `allows` (`egui_never_reads_the_file`).
  - `command_entries_of` is unchanged. `Keymap::hint` returns `hint(p, c)` whenever the chord is
    the default, so a default keymap reproduces both platforms' hints (tested).
  - No egui file was touched.
- **Stable ids.**
  - `IDS` covers every Command variant except `SelectTab(n>=9)`, which has no chord.
  - `every_bound_or_listed_command_has_an_id` checks PALETTE, GPUI_ONLY, the launcher, the agents
    and the tab digits.
  - `ids_are_pinned` is a literal golden list.
  - `ids_are_snake_case_of_the_variant` checks the derivation and that the ids are unique.
  - gpui `every_action_command_has_an_id` pins `IDS` order to the `command_table!` order.
- **Test-first.** It was not done red-first, but the tests do discriminate.
  - `rebound_close_pane_fires_once_held` would fail with the old static `once_chords`. A held
    ⇧⌘X would close a pane on each repeat.
  - `palette_hints_follow_the_keymap`, `the_later_claim_wins_a_chord`,
    `bad_entries_warn_and_the_rest_applies` and `reload_reads_the_file_again` all assert the new
    behaviour, not only that the code compiles.
  - The gaps are listed in M3 and M4.

## Verdict: Needs fixes

Blocking: **I1** (an existing gpui test panics). It is a one-line fix, and the merge needs it
anyway. Fix M2 in the same pass. M1 and M3 are cheap and recommended. The rest are optional.

## Merge instruction for E3's `BalanceSplits` / `SplitBestFit`

gpui-port (229f30a) appends `BalanceSplits` and `SplitBestFit` after `NavigateForward`. rx-f4
appends `ReloadKeybindings` at the same points. E3 merged first, so use this order everywhere:
**…, NavigateForward, BalanceSplits, SplitBestFit, ReloadKeybindings**. The ids have not shipped,
so the golden list may take that order. Edit these places:

1. **`crates/core/src/commands.rs`**
   - `Command` enum, `GPUI_ONLY` and `PALETTE`: use the order above. `palette_is_listed_plus_gpui_only`
     (around line 1311) requires PALETTE's tail to equal `GPUI_ONLY`.
   - `hint` / `chord_for`: keep both sides' arms (E3's `BalanceSplits | SplitBestFit => ""` /
     `return None`, and F4's `ReloadKeybindings` in the `NewTab` arm and the Windows arm). They do
     not overlap.
   - `gpui_only_tests::gpui_only_commands_have_mac_chords`:
     - make `PALETTE_ONLY: [Command; 3] = [BalanceSplits, SplitBestFit, ReloadKeybindings]`;
     - keep E3's `assert_eq!(want.len() + PALETTE_ONLY.len(), GPUI_ONLY.len())`;
     - drop F4's `want.len() + 1` and its three explicit `ReloadKeybindings` asserts, because
       the PALETTE_ONLY loop covers them.
2. **`crates/core/src/keybindings.rs`**
   - In `IDS`, after `(Command::NavigateForward, "navigate_forward")`, insert
     `(Command::BalanceSplits, "balance_splits")` and `(Command::SplitBestFit, "split_best_fit")`,
     then `(Command::ReloadKeybindings, "reload_keybindings")`.
   - In `ids_are_pinned`, insert `"balance_splits"` and `"split_best_fit"` before
     `"reload_keybindings"`.
   - Without them, `every_bound_or_listed_command_has_an_id` fails, because both commands are in
     PALETTE and GPUI_ONLY.
   - `ids_are_snake_case_of_the_variant` accepts both names as they are.
3. **`crates/app-gpui/src/keymap.rs`**
   - `actions!` and `command_table!`: `BalanceSplits`, `SplitBestFit`, then `ReloadKeybindings`
     (`every_action_command_has_an_id` asserts `all_commands() == IDS` order).
   - Merge the module doc lines. The palette-only actions (Balance Splits, Split Best Fit, Reload
     Keybindings) have no default binding, but `keybindings.json` can bind them.
4. **`crates/core/src/features.rs` `allows`:** keep both arms, `BalanceSplits | SplitBestFit =>
   self.full_palette` and `ReloadKeybindings => self.keybindings`. `gpui_only_commands_each_have_a_flag`
   stays `0..11` with `&mut f.keybindings` last.
5. **`crates/core/src/workspace/commands.rs`:** keep E3's run arms and F4's arms (the
   `close_changes` exemption, the run arm and `sessionless`). There is no semantic overlap.
6. **`crates/app-gpui/tests/flows.rs` `no_keys_reach_ptys_from_new_chords`:** in the guard, use
   `matches!(c, Command::BalanceSplits | Command::SplitBestFit | Command::ReloadKeybindings)` (I1).

On the Mac after the merge, run:

- `cargo test --lib keymap`
- `cargo test --test flows no_keys_reach_ptys_from_new_chords palette_only_pane_commands_type_nothing`
- `cargo test --test launcher rebound_close_pane_fires_once_held`
- in core: `cargo test -p twenty2nd-core keybindings gpui_only`

## Re-review round 1 (cd96e51 merge + a61ff17)

I reviewed `git diff 6069de8..a61ff17` by reading only (no cargo run). To isolate the merge
resolution, I diffed `229f30a..cd96e51` on the conflicted files.

### Merge resolution: matches the instructions exactly

| Instruction | Result |
|---|---|
| 1. `commands.rs` | All four lists follow the order above: the enum, `GPUI_ONLY`, `PALETTE` and the `PALETTE_ONLY` constant. `hint` and `chord_for` keep both sides' arms. `PALETTE_ONLY: [Command; 3]` includes `ReloadKeybindings`. E3's `want.len() + PALETTE_ONLY.len()` is kept. F4's `+ 1` and its explicit asserts are gone. |
| 2. `keybindings.rs` | `IDS` (lines 71-74) and `ids_are_pinned` (lines 534-537) read `navigate_forward, balance_splits, split_best_fit, reload_keybindings`. |
| 3. gpui `keymap.rs` | `actions!` and `command_table!` read `BalanceSplits, SplitBestFit, ReloadKeybindings`, the same order as `IDS`, so `every_action_command_has_an_id` holds. The module doc now says the palette-only actions can be bound from `keybindings.json`. |
| 4. `features.rs` | Both arms are kept in `allows`. The flag test runs `0..11` with `keybindings` last. |
| 5. `workspace/commands.rs` | E3's run arms are kept next to all of F4's arms: the `close_changes` exemption, the run arm, `sessionless` and `rows_options`. |
| 6. `flows.rs` guard | Covered below as the I1 fix. |

The order `…, NavigateForward, BalanceSplits, SplitBestFit, ReloadKeybindings` holds everywhere it
must: the enum, `GPUI_ONLY`, `PALETTE`, `IDS` and its golden list, `actions!` and
`command_table!`.

### I1: fixed

`flows.rs:908-918` (in cd96e51). The guard is now
`matches!(c, Command::BalanceSplits | Command::SplitBestFit | Command::ReloadKeybindings)`, and
the comment explains why Reload Keybindings has no chord. Every other gpui-only command must
still have its chord.

### M1: correct and tested

`keybindings.rs` `merge`, the `lost` loop. Each loss now first removes the lost chord from the
alternatives. Only then, if the lost chord was the main one, does it promote the first remaining
alternative (or `None`).

The result does not depend on the order of the `lost` entries:

| Losses | Order | Result |
|---|---|---|
| Main chord only | — | The first alternative is promoted. |
| Main chord, then the promoted twin | Main lost first | The twin is promoted, then that chord is lost: the next alternative is promoted, or `None`. |
| Main chord and the twin | Twin lost first | The twin is removed first. The main chord's loss then promotes whatever is left. |

Every lost chord is collected before any cleanup, so a lost chord is never promoted.

Tests in `the_later_claim_wins_a_chord`:

- **`new_tab` on ⌘T:** after the merge, the launcher's chord is ⌘K, `chords()` is `[⌘K]`, the
  hint is `⌘K`, and the warning is `cmd-t moved from open_launcher to new_tab`. Without the fix,
  `chord(OpenLauncher)` would be `None`, so this test fails on the old code.
- **⌘T and ⌘K both taken:** the launcher has no chord left and `chords()` is empty.
- **No regression:** `no_chord_runs_two_commands_after_a_merge` is unaffected, because ⌘= is not
  lost there.

### M2 and M3: fixed

- **M2:** the doc comment is back on `set_features`.
- **M3:**
  - `an_unreadable_file_warns_without_its_path` tests a directory named `keybindings.json`. It
    checks that the defaults apply, that there is one warning, and that the temp path is not in
    the warning.
  - `no_warning_carries_a_path` checks bad JSON, a value that is not an array, bad entries, a
    conflict and a duplicate.
  - `bad_entries_warn_and_the_rest_applies` has two new entries: one with no `"command"` and one
    with a non-string `"command"`.

### New minor notes (non-blocking)

- **N1:** the doc comment on the `PALETTE_ONLY` constant in `commands.rs`, "(E3: Balance Splits,
  Split Best Fit; …)", does not mention Reload Keybindings (F4). This is a one-line doc fix.
- **N2:** M1 promotes whichever alternative comes first, and that may be a shifted-symbol twin.
  If ⌘⇧] is taken, `next_tab`'s chord becomes ⌘⇧}, so its hint reads "⇧⌘}". The behaviour is the
  same as before, since that twin was already bound. Only the displayed chord changes, so this is
  acceptable.
- **N3:** `no_warning_carries_a_path` asserts that no warning contains `/` or `\`. That is safe
  for its fixed inputs. If a future input names a chord such as `cmd-/`, that check would fire
  even though no path leaked. The `contains(root)` check is the one that guards against leaks.
- M4–M7 stay open as optional, as before. M6 is the owner's call.

### Verdict: Ready

Nothing blocks the merge. Run the Mac commands listed in the report after the merge; the gpui
tests have only been compiled (cross-clippy), never run.
