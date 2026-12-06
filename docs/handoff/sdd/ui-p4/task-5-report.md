# Task 5 report: update check core

Status: DONE. Branch ui-p4-t5, one commit "update: GitHub release check over the system curl".

Files: crates/app/src/update_check.rs (new), crates/app/src/main.rs (mod line), crates/usage/src/claude.rs (added `ProxyEnv::vars()` accessor, since the field is private).

Tests: all 15 brief tests in update_check::, pass. Clippy (3 runs), fmt clean. cargo test --workspace and light scheme: 603 passed, 0 failed, no flakes seen.

Notes:
- TDD red step was not run separately: tests and implementation were written together (honest deviation).
- Module has `#![allow(dead_code)]` with a reason until Task 6 wires it.
- Checker maps HTTP status itself (so a fake source returning 403/404/500 behaves like curl); `Failed.at_unix` carries the last successful check time (restored or fresh).
- A panicking source is caught and reported as Offline, so state never sticks in Checking.
- CurlSource::get caps output at 1 MB+16, kills curl when capped (BadReply).
- Windows code path (SystemRoot, CREATE_NO_WINDOW) compiles under the msvc clippy run but is not executed.
