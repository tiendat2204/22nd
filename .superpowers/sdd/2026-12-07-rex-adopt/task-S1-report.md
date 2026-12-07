# Task S1 report: OSC 7501 parser and record store

**Status:** DONE. Worktree `/Users/admin/WebstormProjects/22nd-rx-s1`, branch `rx-s1`, commit `e36cee9` (`term: OSC 7501 program status parser and records`). Only `crates/term/src/program.rs` changed. No public signatures changed.

## What was done

- `parse_report`: `?` gives `Query`. Pairs are split on `:`, keys and values are trimmed, keys must match `[a-z]+` and values `[A-Za-z0-9_.,+/=-]*`, and a malformed pair is skipped. Unknown keys are ignored and the last repeat wins. Values are validated only after all repeats are collected, so a bad earlier `msg` is overridden by a later good one. Missing `state` gives `MissingState`, an unknown value gives `UnknownState`, and a body with no valid pair gives `Malformed`. `kind` is kept only with `blocked`. `progress` is kept only with `working` or `blocked`, as plain digits 0–100, and is otherwise absent. `app` must match `[A-Za-z0-9_.+-]`, and an empty or bad value is absent. The id grammar and limits are 32 bytes per segment, 8 levels and 128 bytes total. `msg` and `title` are standard base64 with optional padding. The encoded size is checked before decoding and the decoded size after. The decoded text must be UTF-8 and is then passed through `sanitize`. `state=clear` with an optional id gives `Clear`. All values, including `msg` and `title`, are checked even on a clear, so a clear with bad base64 is dropped whole, as the spec requires.
- `sanitize`: returns `None` on any C0, C1 or DEL character (`char::is_control`). Otherwise it removes U+061C, U+200B–200F, U+202A–202E, U+2060–2064, U+2066–2069 and U+FEFF.
- `Records`: holds a private `Vec<Entry{rec, seq, touched}>`, a `seen_7501` flag and an internal clock.
  - `apply` replaces a record whole. When the store is full, it evicts the least recently updated record, tracked by the internal clock rather than the caller's `seq`.
  - `Clear` removes the id and its subtree, with prefix plus `/`, so clearing `eu` does not remove `europe`. With no id it removes everything. Any `Set` or `Clear` stops the 9;4 mapping. `Query` is a no-op and does not stop it.
  - `on_prompt` and `on_exit` keep only `done` and `error`.
  - `reset` drops everything and re-arms 9;4.
  - `apply_progress94`: `Set`, `Paused` and `Indeterminate` make the root record working, with progress clamped to 100 or absent. `Error` makes the root record an error without progress. `Remove` drops the root record.
  - `view`: shows the root record if present. Otherwise it shows the most urgent record (Blocked > Error > Working > Done > Idle), and on a tie the one with the newest `seq`. `app` is resolved there from the record itself or its nearest ancestor, ending at the root.

## Tests (in `program.rs`)

- All 18 tests named in the brief.
- Two extra tests:
  - `reset_drops_everything`
  - `fuzz_parser_and_records_never_panic_and_stay_bounded`: 40k deterministic xorshift inputs, one-third random bytes and the rest mostly well-formed pairs, mixed with `on_prompt`, `reset` and 9;4 calls. It asserts no panic, `len() <= MAX_RECORDS`, no control or invisible character in accepted text, progress ≤ 100, and more than 1000 accepted reports.
- Red first: compile failure. Then green: `cargo test -p twenty2nd-term --lib program` gives 22 passed.
- Main Gate:
  - `fmt --check` passed.
  - The three clippy runs (all-targets, lib, windows-msvc all-targets) with `-D warnings` passed.
  - `cargo test --workspace --no-fail-fast`: 85 result lines, 1853 passed, 0 failed.
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 423 passed.
  - `check-standalone.sh` passed.
- The app-gpui gate was not run: app-gpui was not touched and the core API is unchanged.

## Deviations / interpretation choices

- The A1 stub test `parser_is_a_stub_until_implemented` was removed because it is superseded. `Reject::Unsupported` is kept for wire stability (it is no longer produced) and its doc was updated.
- `Records` gained private fields. It is still `Debug + Clone + PartialEq + Eq + Default + Serialize + Deserialize`, and `Debug` still prints only text lengths through `Record`'s `Debug`. Nothing serialises `Records` on the wire today.
- Limits versus grammar:
  - Keys over 16 bytes, `app` over 32 bytes, an over-limit `msg` or `title`, and a body over 4096 bytes return `TooLong`, so the whole report is dropped. The spec puts these in its limits table.
  - An `app` with a bad character, or an empty one, is treated as absent.
  - Every id problem returns `BadId`.
- A `msg` or `title` that is empty after decoding or stripping is stored as `None`.
- `on_prompt` and `on_exit` also drop `idle`. The spec allows this ("MAY") and the brief asks for it.

## Concerns

- S2's dispatch test (`osc7501_dispatches_to_parser`) can now be run.
- `Progress94::Remove` drops only the root record. That is the same as "clear root" here, because child records cannot exist before the first 7501 report.

## Owner hand checks

None required: this is pure logic with no UI.

## Fix round 1

Commit `dc56af4` on `rx-s1`.

- **Important (line breaks and invisibles):** `sanitize` now refuses U+2028 and U+2029 the same way it refuses control characters, through a new `is_refused` helper. That makes the report `BadValue` and the notice text `None`. `is_invisible` also strips the following characters:
  - tag characters U+E0000–E007F
  - U+206A–206F (the range U+2066–206F is now one span)
  - U+180E
  - U+00AD
  - U+034F
  - U+FFF9–FFFB
  - the Hangul fillers U+115F, U+1160, U+3164 and U+FFA0

  Tests: `rejects_control_chars_after_decode` gains U+2028 and U+2029. `strips_bidi_and_invisible` has one case per group, checking both ends of each range, plus a check that neighbouring code points pass through unchanged.
- **Minor 2:** an `id` value outside the value set now returns `BadId`, so it can never fall back to the root record or to clear-all. The test covers `state=clear:id=a b`, `id=a;b` and `id=é`.
- **Minor 3:** the key grammar `[a-z]+` is checked before the 16-byte limit, so a long malformed "key" is skipped instead of dropping the report. Test added in `msg_and_title_limits`.
- **Minor 4:** the fuzz test has a second phase with no resets, using about 400 distinct ids under 20 subtrees. 10% of bodies are about 3.9–4.2 KB: valid reports with a large `msg` and padding, and random bytes. It asserts `len() <= MAX_RECORDS` on every step and that the store actually reached `MAX_RECORDS`, so eviction ran.
- **Minor 5:** `Records` and the private `Entry` no longer derive `Deserialize`, because nothing used it. The plan's Shared names line 58 says all `term::program` types are "Serialize + Deserialize", so `Records` is now an exception the plan may want to note.
- **Gate:** `fmt` passed, and the three clippy runs passed with `-D warnings`. Workspace tests: 85 result lines, 1853 passed, 0 failed. Light scheme: 423 passed. `check-standalone` passed.
