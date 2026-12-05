# Task 8b report
Commit 0a53987 "quota: failed fetch shows dash, percent text coloured by level" (quota.rs, status_line.rs only).
## Changes
- quota.rs: provider_usage: Unknown -> None windows (dash bars) regardless of last_ok (R8). Removed last_ok assertion from unknown_without_last_ok_is_dash; added unknown_after_success_is_dash (all pct None, no UItem::Bar from usage_items).
- status_line.rs: usage percent text uses quota::level_color(pct); test usage_percent_text_has_the_bar_level_colour (59/60/85/86).
## RED
Both new tests FAILED with fixes reverted (quota.rs:369, status_line.rs:1004). GREEN after fix: 2 passed.
## Verification
cargo test --workspace: all ok (twenty2nd 480 passed). clippy all-targets -D warnings: clean. clippy windows-msvc: clean. fmt: one diff in quota.rs (mine), fixed with rustfmt; then check clean.
## Concerns
None. Note quota test references status_line::{usage_items,Detail,UItem} via crate path.
