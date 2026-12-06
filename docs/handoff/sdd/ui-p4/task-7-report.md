# Task 7 report: App icon variants (branch ui-p4-t7)

Status: DONE.

## TDD
- RED: app_icon.rs with tests only (mod registered) -> `cargo test -p twenty2nd -- app_icon::` failed to compile (55 errors: AppIcon, Variant, effective, png, IconSync ... not found).
- Assets first: `make-icon.sh` generated 8 PNGs (560K), `--check` rc=0; night-256 byte-identical to 22nd-256.png; existing 22nd.icns/.ico unchanged (check showed no DIFF before generation).
- GREEN: 7 app_icon tests + general_icon_tile_selects_variant pass.

## Verification
- clippy x3 (incl. windows-msvc all-targets) clean, fmt clean.
- `cargo test --workspace`: all ok; `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 731 passed, 3 ignored. No flakes hit; touched daemon/term tests before run.
- Cargo.lock: only 3 dependency edges added to twenty2nd (objc2, objc2-app-kit, objc2-foundation); no new [[package]]. Needed `default-features = false` on the objc2 crates (defaults pulled in objc2-cloud-kit, core-data, etc.).

## Notes / deviations
- IconSync in WorkspaceView starts with applied=None, so the first frame applies once (redundant but cheap, once). `IconSync::started_with` exists for main to use; main passes the startup variant only to with_icon (Auto assumes dark).
- Tile textures cached in egui temp data, loaded on first General draw, released by `IconSync::sync` (release_stale) 1.5 s after the page stops drawing.
- Auto tile previews Night left half + Paper right half. "App icon" is first in general.rs LABELS (draw order) and the section sits at the top of the page body in its own `icon_section` fn (one call line in `show`), for a mechanical merge with Task 6.
- Swift script: `--variant v` writes `<v>-256.png`/`<v>-512.png`; `>` and `_` glyphs added. Terminal `>_` glyph is the plain 5x7 ">" and "_".
- Mac NSApplication path is not unit-tested (needs main thread/AppKit); Windows path compiles under clippy only.
