# Task E1: agent-named tabs (survey (b) item 1, item 21)

Branch `rx-e1`, worktree `D:/bai tap/22nd-rx-e1`, base gpui-port 9e9c6dd. Not rebased on the newer gpui-port; the controller merges.

## Commit

- `0b9a5b6` core: a program's OSC 7501 title names its tab and pane header (Rex parity, item 21)

## What and why

- `models/tabs.rs`
  - `display_title(info, program: Option<&str>, shell)` takes the program's title first. Order: program title, then the agent's OSC title (spinner glyphs stripped), then `session_name`.
  - The program title applies to any session, agent or shell.
  - New `program_label(title)`: runs `twenty2nd_term::program::sanitize` again, because the daemon's text is not trusted. It then trims the text and cuts it with `ellipsize` to `MAX_PROGRAM_TITLE = 192` chars, the 7501 parser's own bound. It returns `None` when nothing is left or the sanitizer refuses the text, and the next source is used.
- `workspace/program.rs`: new `WorkspaceCore::program_title(id) -> Option<&str>`. It reads the stored `ProgramView.title` and returns `None` unless `Features::program_status` is on, so egui (`Features::NONE`) never sees it.
  - It reads the view directly, not through `attention()`, because `attention` is `None` while the pane status is `None`.
  - The flag check also matters because views from before the flag went off are not cleared.
- `workspace/models.rs`: new `WorkspaceCore::pane_title(id)`. `tab_info` uses it, so the focused session's label is the tab's label.
- Frontends: the gpui `shell/header.rs` and the egui `workspace_view.rs` pane headers both call `core.pane_title(session)`, so gpui has no logic.
  - The egui `tabs.rs` re-export of `display_title` was dropped, since nothing used it any more.
  - egui behaviour is unchanged because the flag is off there.
- **User rename**: there is no user tab rename in 22nd yet. I found none in core, app or app-gpui, so that rung of "user rename > program title > OSC > fallback" has nothing to plug into. When a rename is added it should go before `program` in `display_title` or `pane_title`.
- **While Waiting, the blocked message still takes the gpui capsule** (`tab_bar.rs:237` `status.msg.unwrap_or(&info.title)`). That is a temporary status (P47), and the program title comes back once the program is no longer blocked. I left it unchanged.

## When the title clears: following `Records::view`

The label shows exactly what the folded `ProgramView.title` carries, with no extra state in core:

- **Prompt back (OSC 133;A) or child exit:** `Records::on_prompt` / `on_exit` drop a *live* root (idle, working, blocked).
  - Its title goes with it. The view then becomes `None` or a leftover descendant, and the label falls back to OSC title or session name.
  - The test simulates this with a report whose `program` is `None`.
- **A Done or Error root survives a prompt or exit,** so its title stays with the Done or Error mark. The tab keeps saying what finished until a new report, a 7501 clear, or RIS.
  - This matches how the status itself latches. Done stays Done, or Idle once seen, and the label stays consistent with it.
- **A new daemon epoch or a reconnect** resets `ProgramTrack` and drops the title until the next report.
- **A blocked descendant with its own title** that outranks the root shows that descendant's title while it is shown, because `view()` gives a shown descendant its own title and otherwise the root's.
  - This can't be avoided without a proto change: the root's title alone does not cross the wire, and protocol 7 is frozen in this batch.
  - It is transient, and while Waiting the capsule shows the blocked message anyway.

## Tests (red → green)

Red: compile errors (new `display_title` arity, missing `program_label`, `MAX_PROGRAM_TITLE`, `pane_title`). Green after the change:

- `models::tabs::tests::program_title_beats_the_osc_title_and_the_fallback`
- `models::tabs::tests::unusable_program_title_falls_through`: blank, ESC, `\n`, U+2028.
- `models::tabs::tests::program_title_is_cleaned_and_bounded`: bidi and ZWSP stripped, 1000 chars cut to 192 with `…`.
- `workspace::tests::program::program_title_names_the_tab_and_header`: pane header and tab capsule use the title, the other pane is unaffected, a blank title falls back, the view going clears it, and with the flag off it is never used.
- The existing `display_title` tests were updated to the new arity and still pass.

## Gate (Windows, `CARGO_TARGET_DIR=22nd-targets/e1`)

- `cargo fmt --all -- --check` passes at the root and in `crates/app-gpui`.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean (Finished, no warnings).
- `cargo test -p twenty2nd-core`: 756 passed, 8 failed. These are the 8 known G30 Windows failures: wiring shim env, bundle_paths, instance lock, accounts panel login path, settings fixture, layout fixture ×2, rebuild plan. The other targets are ok.
- `cargo test -p twenty2nd` (egui; I touched one call site): 373 passed, 2 failed.
  - The two are `launcher_tests::typing_filters_tabs_worktrees_and_commands_across_worktrees` and `visual_check::whole_app_audit_at_scales`.
  - Both **also fail on base 9e9c6dd** with my changes stashed, so they are pre-existing.
- gpui cross-clippy (`aarch64-apple-darwin`, `gpui-mac-check`): clean, Finished.
- `twenty2nd-term` is not touched; only its existing public `sanitize` is used.

## Run on the Mac

- Tests: `cargo test -p twenty2nd-core program_title display_title` and the app-gpui suite, which has no new gpui tests because the header only calls `core.pane_title`.
- Hand check: in a pane run `printf '\e]7501;state=working:title=%s\e\\' "$(printf 'Fix login bug' | base64)"`.
  - The tab capsule and pane header should read "Fix login bug".
  - Press Enter at the prompt (OSC 133;A drops the live root) and they should go back to the shell or OSC title.
  - Check the key name and title encoding against `parses_spec_examples` if the printf form is off.

## Fix round 1

Commit `96d130c`. The two minors from `task-E1-review.md` are fixed.

- **M1 (controller call):** `WorkspaceCore::program_title` returns `None` when the view is Done or Error.
  - The title names the tab only while the record is live: idle, working or blocked, the states `Records::on_prompt` drops.
  - The Done or Error mark still shows; only the label falls back to the OSC title or session name.
  - So "Deploy staging" no longer sticks after exit, and an old Error title no longer beats Claude's title.
  - This replaces the "Done/Error root keeps it" choice in the section above.
- **M3:** the old flag-off block is now its own test, `program_title_unused_with_the_flag_off`.
  - It stores a titled Working view with the flag on and asserts the title is used. Then it turns the flag off, ticks, and asserts `program_title` is `None` and the header and tab show the OSC title.
- **New test:** `program_title_ends_with_done_or_error`. Idle, Working and Blocked keep the title. Done and Error show their mark, and the header and tab fall back.
- **Red, then green:**
  - The new test failed on the round-0 code (`Done`: left "Deploy staging", right "osc title").
  - With the flag check temporarily removed from `program_title`, `program_title_unused_with_the_flag_off` failed. The check was restored afterwards.
  - Both now pass.
- **Gate:**
  - fmt passes at the root and in app-gpui.
  - `cargo clippy --workspace --all-targets -- -D warnings` is clean.
  - `cargo test -p twenty2nd-core`: 758 passed, 8 failed. The 8 are the known G30 Windows failures, the same list as before.
  - app-gpui was not touched this round, so there was no cross-clippy.
- **Mac hand check (updated):** after the printf from "Run on the Mac", send `state=done` with the same title.
  - The Done mark should show, and the tab and header should go back to the shell or OSC title.
