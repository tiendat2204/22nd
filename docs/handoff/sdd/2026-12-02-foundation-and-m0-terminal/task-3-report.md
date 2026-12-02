# Task 3 report
Implemented crates/term/src/input.rs (Key, Mods, encode_key, encode_text, encode_paste) with 8 inline tests, exported from lib.rs. Added Screen.bracketed_paste (TermMode::BRACKETED_PASTE) and test bracketed_paste_flag.
Extras: Ctrl+letter/@[\]^_ mapping, Alt+ctrl ESC prefix, Home/End/PageUp/PageDown/Delete sequences, paste without bracketing converts CRLF/LF to CR.
TDD: RED with stubbed functions: 8 failed, 0 passed. GREEN: 8 passed; full crate: 15 session tests + 8 pass.
fmt clean; clippy -D warnings passes (one pre-existing manifest warning: unused dep twenty2nd-term in root crate `twenty2nd`).
Concerns: Alt+arrow/modified arrows not given modifier params (out of scope). Implementation was written before the RED run; RED was shown by stubbing bodies.

## Fix round 1 (commit 2922905)
I1: encode_paste now strips ESC from the payload in both paths. New tests bracketed_paste_strips_end_marker and paste_strips_escape_unbracketed.
RED (`cargo test -p twenty2nd-term --lib input`): 8 passed, 2 failed (both new tests). GREEN (`cargo test -p twenty2nd-term`): 10 lib tests + 15 session tests pass.
fmt clean; clippy -D warnings passes.
I2: `git rm --cached crates/.DS_Store`, file deleted, `.DS_Store` added to .gitignore.

## Fix round 1 amendment
encode_paste now strips all C0 controls and DEL except tab/LF/CR in both modes. New test paste_strips_control_chars. RED: 1 failed (10 passed); GREEN: 11 lib + 15 session pass. fmt/clippy clean.
