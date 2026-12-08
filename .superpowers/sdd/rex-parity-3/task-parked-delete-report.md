# Task report: worktree delete stops sessions parked by an earlier app run

Worktree `/Users/admin/WebstormProjects/22nd-mac-parked`, branch `mac-parked`, base `gpui-port` 73878de (f010537). Not pushed.

## The gap

The delete flow (`dialogs_flow.rs::delete_verified`) gathered the sessions to stop from the layout, the daemon's `List`, and this run's undo stack (`undo.forget_worktree`). `List` hides parked sessions. So a session parked by an app run that has since quit (TTL up to 600 s) was missed, and it kept running in the deleted directory until its TTL ran out.

## What changed

- **proto** (`msg.rs`), append-only. `PROTOCOL_VERSION` stays 7 and `HANDOFF_VERSION` stays 4.
  - `ClientMsg::ListParked { req, tag }` is variant 18. Its `Debug` shows the tag.
  - `DaemonMsg::ParkedList { req, sessions }` is variant 17.
  - The doc comment for version 7 is updated.
- **daemon**
  - `Registry::parked_with_tag(tag)` returns the ids in ascending order. It matches the exact tag only, so `/r/x-2` is not `/r/x`. Sessions carry their tag through `SpawnSpec.tag` → `Entry.tag` → `SessionInfo.tag`.
    - It includes sessions that are still waiting in `parked`.
    - It also includes parked sessions in `terminating` whose kill is under way (expiry, eviction, or another client's kill). A `KillReq` from the deleting client joins that kill and waits for its result.
  - `conn.rs` answers `ListParked` inline.
- **client**
  - `Backend::parked_sessions(tag)` defaults to `Err` (unsupported).
  - `DaemonClient` / `EpochScoped::parked_sessions`:
    - The epoch is checked under the writer lock (new `Shared::send_in_epoch`).
    - It uses the 5 s request timeout. `ParkedList` is routed to the pending request.
    - **Old daemon:** see the Finding below. On a lost connection it records the daemon's pid in `no_list_parked` and does not ask that daemon again, so the pid costs one reconnect rather than one per delete.
  - `InProcessBackend::parked_sessions` lists its in-memory parked sessions by tag.
- **core**
  - `dialogs::stop_worktree_sessions` first kills the sessions from the layout and from `List`, as before. Only then does it call `backend.parked_sessions(tag)` and kill the parked ones it did not already have.
    - It returns every id it stopped. Any failed kill means `Err`, and git does not run.
    - If `parked_sessions` returns `Err`, it logs one line and goes on as before.
    - It runs on the existing `kill_jobs` thread and is unchanged for callers. egui uses the same path, so it also stops parked sessions left by a gpui run.
  - `ScopedLink` and `DaemonLink` forward the call. `ScopedLink` refuses the result if the client or epoch changed meanwhile.
  - `FakeBackend` gains `parked_sessions`, `fail_list_parked` and `parked_asked`, and `kill` now also unparks. `ScopedFake` forwards with its epoch check.

## Finding: an older daemon closes the connection; it does not answer with an error

A protocol-7 daemon built before this change cannot decode `ListParked`. Its `read_frame` returns a `Decode` error, so `serve` breaks and **closes the connection**. It does not answer `Error`. The client skips unknown variants only in the daemon→client direction (F6).

How the client handles it:
- The pending request fails at once (`reconnect` clears the pending requests), which gives `Err`. The reader reconnects into the same epoch and keeps its mirrors.
- `parked_sessions` is asked only after the other kills have been confirmed. A dropped connection therefore cannot fail those kills, and the delete goes ahead with today's behaviour.
- A daemon that does answer `Error` also gives an immediate `Err` and the same fallback.

The case is rare: `connect_upgrading` takes over any daemon of another build. It only happens when that upgrade fails and the old daemon is kept.

I did not make the daemon skip undecodable client frames. That would be the general fix for the next appended `ClientMsg`, but it is out of scope here.

## Handoff

- `HandoffMsg` is unchanged. Takeover still kills parked sessions first (`freeze_all` → `kill_all_parked`). `takeover_kills_parked_first` passes, and so does the full `handoff` suite (28).

## Tests

All of these were added in this task. The core ones were verified red with the lookup disabled: 4 failed.

- proto:
  - `wire_layout_is_pinned` gained golden bytes for `ListParked` (`[18, 7, 2, '/', 'w']`) and `ParkedList` (`[17, 7, 2, 1, 0xac, 0x02]`).
  - `new_variants_are_appended` checks the indices 18 and 17.
  - The round-trip lists include both new variants.
- daemon unit:
  - `park::tests::parked_with_tag_lists_only_that_tag` checks tag filtering, the prefix case, that `List` still hides parked sessions, and that a killed session leaves the answer.
  - `registry::tests::parked_being_killed_is_still_listed_by_tag` holds the kill with a gated terminate hook. It checks that the session is listed while terminating, that a second kill joins and both waiters get `true`, and that the session is gone afterwards.
- daemon e2e (real binary):
  - `tests/daemon.rs` `parked_sessions_listed_by_tag_for_another_client`: a raw client parks two sessions with different tags and disconnects. A second client's `List` is empty. `ListParked` returns only the session with that tag. After the `KillReq`, the pid is dead.
  - `tests/client.rs` `parked_session_of_a_quit_app_is_listed_by_tag_and_killed`: the same flow through two `DaemonClient`s. The first parks and is dropped (the app quits), and the second lists and kills.
- client unit:
  - `daemon::tests::list_parked_answers_or_falls_back_without_waiting` covers these cases:
    - a normal answer returns the list;
    - an `Error` gives `Err` in under 2 s, and the next call asks again;
    - a lost connection gives `Err`, and that pid is not asked again (nothing is written);
    - another epoch is refused before anything is sent.
  - `in_process::tests::in_process_lists_parked_by_tag`.
- core:
  - `dialogs::tests::delete_stops_parked_sessions_before_removal` checks that every kill, the parked one included, is logged before `delete_worktree`, and that another worktree's parked session is not killed.
  - `delete_aborts_when_a_parked_kill_fails` checks that git never runs.
  - `delete_goes_on_when_parked_cannot_be_listed` covers an old daemon.
  - `tests/undo_close.rs` `worktree_delete_stops_sessions_an_earlier_run_parked` runs through `WorkspaceCore` with gpui features (`ON`) and with `Features::NONE` (egui):
    - a failing kill of the parked session keeps the worktree, with the error "nothing was deleted";
    - after that, a delete stops it, and the worktree is gone;
    - only the `/r/app-x` tag is asked for, and nothing is parked.
  - `worktree_delete_goes_on_when_parked_cannot_be_listed`.

## Gates (shared target)

- `cargo fmt --all -- --check`: ok.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean. The first run failed with "can't find crate" because of churn in the shared target; the rerun was clean.
- The same clippy run with `--target x86_64-pc-windows-msvc`: clean.
- `cargo test -p twenty2nd-proto -p twenty2nd-daemon -p twenty2nd-client -p twenty2nd-core`: all ok, 0 failed. Core lib: 1127. Daemon e2e: 41. Handoff: 28. Client lib: 34.
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 423 passed.
- `scripts/check-standalone.sh`: ok.

## Owner hand checks

- In gpui, close a pane running `sleep 1000` in worktree X. Quit 22nd, relaunch it within 10 minutes, and delete X. `pgrep -f 'sleep 1000'` should find nothing, and the delete should finish.
- Do the same, but delete X from egui after closing the pane in gpui.

## Follow-up (review items 1–3)

I merged `gpui-port` first; it was a fast-forward.

1. **Gap between `List` and `ListParked`.**
   - After the parked sessions are killed, `stop_worktree_sessions` reads `sessions()` once more and kills any newcomers that carry the tag.
   - It does this only when `ListParked` answered. If it did not answer, we are on the old fallback path, and the connection may just have dropped.
   - If that second list fails, the delete stops, as the first list already does.
   - Test: `dialogs::tests::delete_stops_a_session_unparked_between_the_lists`. It uses `FakeBackend::unpark_on_list_parked`, which unparks the session at the moment `ListParked` is asked. It was verified red with the second list disabled.
2. **Switching off `ListParked` only for a daemon that really rejects it.**
   - When the connection drops on `ListParked`, `EpochScoped::parked_sessions` now waits up to 3 s for the reconnect (`LIST_PARKED_RECONNECT`) and asks once more.
   - The pid is recorded in `no_list_parked` only when the same pid and epoch drop that retry too.
   - So a brief drop on a current daemon gets its answer on the retry. A drop across a takeover (new pid) never switches the lookup off.
   - An old daemon now costs two reconnects in total, and is not asked after that.
   - Tests:
     - `daemon::tests::list_parked_is_switched_off_only_for_a_daemon_that_drops_it_twice` covers four cases: a brief drop, which gets its answer and stays on; a takeover where the new daemon drops the retry, which stays on; the same daemon dropping twice, which switches off and writes nothing afterwards; and a later daemon with a new pid, which is asked again.
     - `list_parked_answers_or_falls_back_without_waiting` covers an `Error` reply (no timeout wait, asked again next time) and the epoch refusal.
3. **The daemon skips client frames it cannot decode.**
   - `conn::serve_stamped` now reads with `read_payload` + `decode_payload`. On a `Decode` error, the new `skip_unknown` logs the variant index and length only, the first time and then at every power of two. The connection stays open.
   - It answers `Error { req: Some(req), message: UNKNOWN_REQUEST }` when the req can be recovered.
   - Rule in proto, documented in the module doc: every `ClientMsg` appended after `ListParked` (index `CLIENT_MSG_VARIANTS` = 19 and up) starts with `req: u32`.
   - `twenty2nd_proto::unknown_request_id(payload)` returns that req only for an unknown index. A known variant with broken fields gets no reply, because its bytes do not reliably hold a req.
   - The handshake (first frame) is still strict.
   - Tests:
     - proto: `unknown_request_id_only_for_appended_variants`. Also, `new_variants_are_appended` pins `CLIENT_MSG_VARIANTS` = 19.
     - daemon e2e: `undecodable_client_frame_is_skipped_and_answered`. A raw frame with variant 200 and req 4242 gets `Error{4242, UNKNOWN_REQUEST}`. A truncated `List` gets no answer. `List` and `Spawn` still work on the same connection afterwards.
   - The wire is unchanged: protocol 7, handoff 4.

### Gates (follow-up)
- fmt: ok.
- Clippy native and Windows, both `--all-targets -D warnings`: clean.
- `cargo test -p twenty2nd-proto -p twenty2nd-daemon -p twenty2nd-client -p twenty2nd-core`: all ok, 0 failed. Core lib 1128, daemon e2e 42, handoff 28, client lib 35.
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 423 passed.
- `check-standalone`: ok.

## Follow-up 2

I merged `gpui-port` first; it was a fast-forward.

1. **Req-first rule enforced in a test.** `proto` gained `appended_client_msgs_carry_req_first`.
   - It matches every `ClientMsg` variant exhaustively, giving each one's index and its req, if any. A new variant does not compile until it is added there.
   - For every variant with index 18 or higher, it asserts that a req exists and that it is the second varint.
   - It asserts that the highest index + 1 equals `CLIENT_MSG_VARIANTS`, and that each index from 0 to 18 has a sample message.
2. **The switch-off is keyed by pid and epoch.** `no_list_parked` now holds `(pid, epoch)`, not just the pid. A test checks that the same pid in another epoch is asked again.
3. **The reconnect loop's error path now clears pending requests.** It does this under the writer lock, right after taking the writer from the failed attempt.
   - Why: `resync` publishes the writer before it lists, so the `ListParked` retry can go out on an attempt that a really old daemon then closes. That retry now ends as a connection loss instead of waiting out its 5 s timeout.
   - Risk is low. Only requests written on that dead connection are in flight at that point. Holding the writer lock means no request on a later connection can be failed. The lock order (writer, then pending) matches the start of `reconnect`.
   - There is no dedicated test: it would need a real handshake to fail mid-resync. The existing reconnect tests in the client e2e suite pass.

Gates: fmt ok; clippy (native and Windows) clean; proto, daemon, client and core tests all ok (proto 19, core 1128, daemon e2e 42, handoff 28, client 35); light 423; check-standalone ok.

## Follow-up 3 (Codex)

Worktree `/Users/admin/WebstormProjects/22nd-mac-delete2`, branch `mac-delete2`, base `gpui-port` efe65cd. Not pushed.

1. **Only a confirmed old daemon falls back.** Before this, any `Err` from the parked lookup (a timeout, or a dropped connection on a current daemon) was logged and the delete went on, so git could remove a worktree while a terminal parked for Undo Close still ran in it.
   - `Backend::tagged_sessions` returns `Result<Vec<SessionId>, TaggedError>`. `TaggedError::Unsupported` means the query is confirmed missing. `TaggedError::Other(anyhow::Error)` covers everything else. The trait default is `Unsupported`.
   - `DaemonClient` gives `Unsupported` only in two cases: the same daemon (pid and epoch) dropped the request twice, which records `no_list_tagged`; or the daemon answered `UNKNOWN_REQUEST`. A timeout, any other `Error`, a single drop with no reconnect, a drop across a takeover, or another epoch are all `Other`. `ScopedLink` turns an epoch change into `Other`.
   - `stop_worktree_sessions`: `Unsupported` falls back to the live `List` only, as before. `Other` aborts with "Could not check the terminals kept for Undo Close; nothing was deleted. Try again. (…)".
2. **One answer instead of three snapshots.** `ListParked` / `ParkedList` (never released) are now `ListTagged { req, tag }` / `TaggedList { req, ids }`. The variant indices are the same (ClientMsg 18, DaemonMsg 17) and so are the golden bytes. Protocol stays 7. The req-first test is updated.
   - `Registry::tagged(tag)` reads everything under one registry lock: live sessions, parked ones, every `terminating` one (from live or from parked), and any `frozen_list` entry with the tag. It replaces `parked_with_tag`.
   - `InProcessBackend::tagged_sessions` reads live and parked sessions under one lock.
   - The flow kills layout ids and the live `List` first, as before, so an old daemon that drops the connection cannot fail those kills. It then kills the rest of the `TaggedList` and asks once more. If any session with the tag remains, it aborts ("A terminal was opened in this worktree while it was being deleted; nothing was deleted."). `Ok`, and so git, comes only after the daemon has confirmed that none is left.
   - The old second `List` pass is gone.
3. **Tests**, written first. The core ones were red against the old flow (4 failed).
   - daemon unit: `registry::tests::tagged_lists_live_parked_and_exiting_in_one_answer` holds kills with the gated hook. In one answer it checks live, parked, exiting-from-live and exiting-from-parked; another tag is never included; a joined kill waits. `park::tests::tagged_lists_live_and_parked_of_that_tag_only` covers the prefix case.
   - client: `list_tagged_answers_or_falls_back_without_waiting` checks that `UNKNOWN_REQUEST` gives `Unsupported`, another `Error` gives `Other`, and another epoch gives `Other`. `list_tagged_is_switched_off_only_for_a_daemon_that_drops_it_twice` checks that a takeover drop gives `Other` and that the same daemon dropping twice gives `Unsupported`, then `Unsupported` again with nothing sent. `in_process_lists_live_and_parked_by_tag`.
   - core: `delete_aborts_when_the_tagged_list_times_out` (git never runs), `delete_aborts_when_a_session_appears_after_the_kills` (`FakeBackend::appear_after_tagged`), `delete_goes_on_when_the_tagged_list_is_unsupported`, and `undo_close::worktree_delete_stops_when_the_sessions_cannot_be_checked` (the dialog error, then a retry succeeds). The fake gains `tagged_unsupported`, `tagged_timeout`, `tagged_asked` and `appear_after_tagged`. `unpark_on_list_parked` is removed.
   - end-to-end (real daemon): `tests/client.rs` `worktree_delete_stops_live_parked_and_exiting_sessions_of_a_quit_app` runs `twenty2nd_core::workspace::dialogs::stop_worktree_sessions` against a real daemon. It covers a session parked by a quit app, a live one, and a HUP-ignoring one that another client is killing. All three are in one answer and all three pids are dead. Another tag's parked session survives. The test replaces `parked_session_of_a_quit_app_is_listed_by_tag_and_killed`. For this, the daemon crate gains a `twenty2nd-core` dev-dependency. `tests/daemon.rs` has only the rename.
   - bl-port's files (`daemon/tests/detail.rs`, term, egui) are untouched.

Gates: fmt ok. Clippy native and Windows (`--all-targets -D warnings`) clean. proto, daemon, client and core tests all ok (core lib 1139, daemon e2e 42, client e2e 14, handoff 28, client lib 35, proto 19). Light 423. check-standalone ok.

## Follow-up 4 (fix-tagged)

Worktree `/Users/admin/WebstormProjects/22nd-fix-tagged`, branch `fix-tagged`, base `main` 406c8a0. Not pushed.

1. **New wire codes for the full tagged query.** `ListParked`/`ParkedList` were pushed in dev builds (230733b..efe65cd) and answered with parked sessions only, at the indices Follow-up 3 reused for `ListTagged`/`TaggedList`. A new client talking to such a daemon would have taken that partial list as complete.
   - `ClientMsg::ListTagged { req, tag }` is now index 19 and `DaemonMsg::TaggedList { req, ids }` index 18, both with `req` first. `CLIENT_MSG_VARIANTS` = 20. Protocol stays 7, handoff 4.
   - Index 18/17 are back under their old names `ListParked`/`ParkedList`, as legacy. They still decode. The daemon answers `ListParked` with parked-only (`Registry::parked_with_tag`, restored: waiting parked ones plus parked ones being killed), as those builds did.
   - The client routes a `ParkedList` to its pending request but never takes it as the answer to `ListTagged`: it gives `TaggedError::Other`.
   - Such a dev daemon gets `ListTagged` at 19, which it does not know, so it answers `UNKNOWN_REQUEST` (it already skipped unknown frames). That aborts the delete.
2. **The "dropped twice means unsupported" heuristic is gone**, and so are `no_list_tagged` and `daemon_at`. A dropped request is still asked once more after the reconnect, so a brief drop of a current daemon gets its answer. A second drop is `Other`, even from the same pid and epoch. Nothing is remembered, and the next delete asks again. Support is confirmed only by a real `TaggedList`.
3. **No `List`-only fallback.** `stop_worktree_sessions` turns any `tagged_sessions` error (`Unsupported` from `UNKNOWN_REQUEST`, a drop, a timeout, a legacy answer, another epoch) into an abort that starts with `dialogs::CANNOT_CHECK`: "This daemon cannot list the worktree's terminals; nothing was deleted, but its open terminals may already have been stopped. Quit and reopen 22nd to update the daemon, then try again." The error detail follows in parentheses. The app takes over an older daemon at launch, so this happens only when that upgrade failed.
   - The order is unchanged. Layout ids and live `List` sessions are killed first, then the rest of the tagged set, then the daemon is asked again, and the delete aborts if anything remains.
   - `TaggedError::Unsupported` stays as a distinct error, but its docs no longer allow a fallback.
4. **Docs.** `msg.rs` module and variant docs, `Backend::tagged_sessions`, `DaemonClient::tagged_sessions`, `FakeBackend` flags, `KNOWN-GAPS.md` G135 (the old-daemon item now describes the abort), and the handoff's Codex #1 row (marked superseded).

### Tests (written first)

The client and core ones were verified red against the old behaviour: two drops gave `Unsupported`, `ParkedList` was accepted, and `Unsupported` fell back. 4 failed.

- client:
  - `list_tagged_dropped_twice_is_an_error_not_unsupported`: a brief drop gets its answer. The same daemon dropping twice gives `Other` (two rounds), and the next call asks again and takes a real answer. It replaces `list_tagged_is_switched_off_only_for_a_daemon_that_drops_it_twice`.
  - `a_legacy_parked_list_answer_is_never_the_full_list`: the raw bytes `[17, req, 1, 5]` give `Other` in under 2 s.
  - `list_tagged_answers_or_falls_back_without_waiting` is renamed `…_or_fails_without_waiting`.
- core:
  - `delete_aborts_when_the_tagged_list_is_unsupported`: the live session is killed, the parked one is not, git never runs, and the error starts with `CANNOT_CHECK`.
  - `undo_close::worktree_delete_stops_when_the_tagged_list_is_unsupported`.
  - Both replace the "goes on" tests. The timeout tests now check the new message, including "may already have been stopped".
- proto:
  - golden bytes: `ListParked` `[18, 7, 2, '/', 'w']`, `ParkedList` `[17, …]`, `ListTagged` `[19, 7, 2, '/', 'w']`, `TaggedList` `[18, 7, 2, 1, 0xac, 0x02]`;
  - indices 18/19 and 17/18, and `CLIENT_MSG_VARIANTS` = 20;
  - the req-first test covers 18 and 19;
  - `unknown_request_id` treats 20 as the first unknown index, and 19 as known.
- daemon:
  - `park::tests::tagged_lists_live_and_parked_of_that_tag_only` also checks `parked_with_tag`, which leaves out the live session.
  - e2e `parked_sessions_listed_by_tag_for_another_client`: a live session of the tag is in `TaggedList`, and a raw `ListParked` gets `ParkedList` with the parked one only.
  - The real-daemon end-to-end test `worktree_delete_stops_live_parked_and_exiting_sessions_of_a_quit_app` is unchanged and passes.

### Gates (shared target)

- fmt: ok.
- Clippy native and Windows (`--all-targets -D warnings`): clean.
- `cargo test -p twenty2nd-proto -p twenty2nd-daemon -p twenty2nd-client -p twenty2nd-core`: all ok. Counts: proto 25 + 19, core lib 1139, client lib 36, daemon lib 51, daemon e2e 42, client e2e 14, handoff 28.
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 424 passed.
- `check-standalone`: ok.
