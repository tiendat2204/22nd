# Task 3 report: theme choice, imported-theme store, live apply (app)

**Status:** DONE_WITH_CONCERNS (minor; see Concerns)
**Worktree / branch:** /Users/admin/WebstormProjects/22nd-p4-t3, `ui-p4-t3` (base cf7959a)
**Commit:** 881d61b `themes: imported-theme store, dark/light choice in settings, live apply` (not pushed, not merged)

## What changed
- `crates/app/src/theme_store.rs` (new): `seed_from`, `slug`, `ThemeStore { dir }` with `new`, `load_all`, `import`, `Imported { id, name, dark }`, `choose`. Names match the brief's Interfaces exactly (Task 4 consumes them).
  - `import`: `fs::metadata` first (not a regular file → `NotATheme`; `len > MAX_BYTES` → `TooLarge`, before any read), then a capped read (`MAX_BYTES + 1`, so a file that grows after the check still fails in `parse`), `parse`, name = file stem with control chars dropped, trimmed, ≤ 40 chars (`Imported` if empty), id `imported-<slug>`, atomic write of `<root>/themes/<slug>.theme` (`to_ghostty`) via a dot-prefixed temp file + rename (creates `themes/`), then `register_imported(derive(seed_from(..)))`.
  - `load_all`: only `*.theme`, only regular files (`symlink_metadata`: no symlinks, FIFOs or devices are opened), size checked before reading; bad files skipped with `22nd: skipping theme file <file name>: not a readable theme` (name only, never content). Name from `stored_name`, else the stem; id `imported-<slug(stem)>`. No folder → 0, nothing created.
  - `slug` output is `[a-z0-9-]` only, so no path traversal (`../../etc/passwd` → `etc-passwd`).
- `settings.rs`: own phase-4 block after phase 3's fields, before `extra`: `dark_theme: String` (`"22nd-dark"`), `light_theme: String` (`"22nd-light"`), `tint_with_theme: bool` (`true`), loaded per key (`take_as`, wrong type → default, others kept). `Prefs.themes: ThemePair` = `pair(dark_theme, light_theme, tint_with_theme)`. `Prefs::dim_level` `None` → `theme.inactive_dim` (hard-coded 0.55/0.62 removed).
- `theme.rs`: re-export `apply_with` (replaces `apply`, now unused in the app).
- `main.rs`: `ThemeStore::new(&paths.root).load_all()` before `Settings::load`/the first frame; the daemon-gate stage applies `theme::apply_with(&ctx, prefs.scheme, prefs.themes)` from `prefs(theme::scheme_override())`.
- `workspace_view.rs`: one line, `theme::apply_with(&ctx, self.prefs.scheme, self.prefs.themes)` at the top of `ui`.
- `terminal_view.rs`: `ContrastCache` keyed by the theme's address instead of `name`, so an untinted copy or a re-imported theme with the same name never reuses stale colours (new test `contrast_cache_keys_by_theme_not_name`).

## Decisions
- **Unknown theme id (Review Focus 2):** the stored string is kept verbatim (load never validates ids; save writes it back). `pair` resolves an unknown id, or an id from the other list, to 22nd Dark/Light at runtime. The id changes only when the owner picks a theme (`choose`). So a removed imported theme that comes back (file restored, or a newer build's id) is picked up again with no data loss. A non-string value is a wrong type and falls back to the default, like every other field.
- **Write failure on import:** `ImportError` has no I/O variant (the Task 2 enum is fixed by the brief), so an unreadable source maps to `NotATheme`. When the stored copy cannot be written, the theme is still registered for this run and the failure goes to stderr (`22nd: storing imported theme <slug>.theme failed: …`). A choice of it then falls back next launch, per the rule above.
- Name strings are leaked once per registration (the registry holds `&'static`), the same as `register_imported`. This happens only at startup and on owner imports.
- `import`, `choose`, `Imported` and `write` carry `#[allow(dead_code, reason = "the Themes page (phase 4, task 4) …")]` until Task 4 calls them. `allow`, not `expect`, so Task 4's merge does not break the build.

## TDD evidence
- RED 1 (`cargo test -p twenty2nd theme_store::`, tests + stubs only): compile errors `struct settings::Settings has no field named dark_theme / light_theme / tint_with_theme`, `no field themes on type settings::Prefs`.
- RED 2 (settings fields added, store still `todo!()`): `test result: FAILED. 4 passed; 9 failed` (failed: missing_palette_slots, choose, slug_rules, import_ghostty, reimport, low_contrast, oversized, import_itermcolors, load_all).
- GREEN: `test result: ok. 13 passed; 0 failed`.
- Contrast cache RED: `contrast_cache_keys_by_theme_not_name … FAILED (left: 2, "a different theme starts over")`. GREEN after keying by address.
- `oversized_file_rejected_before_read` makes the file mode 0o000 on Unix, so it can only return `TooLarge` if the size check runs before any read.

## Global-constraint runs
- `cargo clippy --workspace --all-targets -- -D warnings`: clean
- `cargo clippy --workspace -- -D warnings`: clean
- `cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D warnings`: clean
- `cargo fmt --all -- --check`: clean
- `cargo test --workspace --no-fail-fast`: app 700 passed / 16 ignored, ui and other suites green. Failures:
  - daemon suites `tests/client.rs`, `daemon.rs`, `detail.rs`, `handoff.rs`, `search.rs`: all `spawn daemon: NotFound`, the known worktree quirk, not chased.
  - `twenty2nd-term state::tests::header_names_the_alacritty_version_in_cargo_lock` failed once with `Cargo.lock: NotFound` in the full run and passed when rerun alone. Unrelated to this task (term crate untouched); load or worktree flake.
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 700 passed, 0 failed, 16 ignored.
- `Cargo.lock`: no changes.

## Concerns
1. An import whose store write fails returns `Ok` (registered for this run only, logged). Task 4 may want to tell the owner. That would need an `ImportError` I/O variant in the ui crate, which this task did not touch.
2. `Prefs: PartialEq` now compares `ThemePair` structurally (`&Theme` derefs). This is harmless (nothing per frame depends on it), but two imported themes with identical colours compare equal. Restyling uses addresses (`apply_with`, contrast cache), so live apply is unaffected.
3. Every `Settings::prefs` call (once per frame) runs `pair()`: two registry lookups under the imported-list mutex, plus the `untinted` cache mutex when tint is off. Cheap and uncontended, with no allocation on the hot path.
