# Task 8 report: usage bars

Commit 886eb07 on ui-p1-t8 (worktree 22nd-ui-t8).

## Implemented
- quota.rs: WARN_PCT 60, DANGER_PCT 85, BADGE_PCT 80 (allow(dead_code) until Task 9), level_color (<60 running, 60-85 waiting, >85 error), Bar, ProviderUsage, provider_usage, draw_bar (surface track, level fill, radius 3), reset_compact (`3h35m`, `2d7h`; shares `span` with reset_text). Removed status_text/status_quota/StatusQuota.
- provider_usage: None for no report/Disabled; Unknown+last_ok uses last_ok windows; Unknown without it gives 5h/week bars with pct None. `all` has every window.
- accounts_panel.rs: `active_usage()` (one per installed provider, selected account) replaces status_quota; workspace_view feeds `m.quota: Vec<ProviderUsage>`.
- accounts_screen::bar_color now delegates to level_color (thresholds changed with the constants; Accounts screen bar below 60% is now running green instead of fg).
- status_line.rs: Part::Usage; one segment per provider (prio QUOTA, `│` before the second); old text segment removed. Drawn: 13pt logo (32px texture when ppp>=1.5, else 16px), 46x6 bar + % + faint reset text, then weekly likewise; hover tooltip. Unknown (pct None) bars are never drawn in the status line; a provider with nothing drawable gets no segment.

## Narrow dropping
status_line tries Detail::Full -> NoReset -> FiveHOnly, moving to the next level only while a usage segment would be dropped by keep_by_priority; if still dropped at FiveHOnly, normal priority dropping applies (rightmost provider first). Note: lower-priority segments (pid, uptime, sync, account, notify) go before usage loses detail.

## Tests
RED: `cargo test -p twenty2nd quota` failed to compile (missing level_color, provider_usage, UItem, etc). GREEN: new tests level_colors_at_59_60_85_86, picks_5h_and_week_by_label, disabled_or_no_report_gives_no_usage, unknown_without_last_ok_is_dash, compact_reset_spans, status_line_has_one_usage_part_per_provider, narrow_windows_drop_reset_texts_then_the_weekly_bar. Old an_adopted_agent test rewritten as active_usage_follows_the_pickers_selection. cargo test --workspace: 73 result lines, all ok, no failures, no flaky reruns. Clippy -D warnings clean on macOS all-targets and x86_64-pc-windows-msvc; fmt clean. No stray daemons.

## Files
crates/app/src/{quota,status_line,accounts_panel,accounts_screen,workspace_view,accounts_screen_tests}.rs

## Concerns
- Focus::account_ref and the focus-based quota selection are no longer used for the quota (spec: selected account per provider); field left in place.
- Drawing/painter path has no pixel test; only the item model is unit-tested.

## Fix round 1
1. Detail choice extracted to pure `choose_usage_detail(kept: FnMut(Detail)->bool) -> Option<Detail>` (caller falls back to FiveHOnly on None, same behaviour). Test `usage_detail_is_chosen_by_what_fits` runs it over keep_by_priority with widths: wide -> Full, narrower -> NoReset, narrower -> FiveHOnly, too narrow -> None.
2. `provider_usage`: Ok with zero windows now gives 5h/week bars with pct None; tested.
3. Docs: quota.rs header and status_line.rs header updated.
4. Skipped (usage_items still built in width and paint passes).
Verification: focused tests 27 ok, workspace all ok, both clippy clean, fmt clean.
