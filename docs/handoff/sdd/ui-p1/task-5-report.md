# Task 5 report: icons and logos

Status: DONE. Branch ui-p1-t5, worktree /Users/admin/WebstormProjects/22nd-ui-t5.

## Implemented
- 8 new Icon variants (code points from lucide-static@1.73.0 codepoints.json; tarball sha256 and lucide.ttf sha256 verified equal to icons.rs header): settings e154, panel-left e12a, maximize-2 e113, minimize-2 e11b, chevrons-up-down e211, terminal e181, eye e0ba, command e09a. Font re-subset with pyftsubset (49 code points), replaces lucide-22nd.ttf (13.5K -> 16.3K).
- Gallery example sheet.rs `icon_use` match extended for the new variants (needed to compile).
- build.rs rasterises the 3 SVGs at 16/32/48 with resvg (build-dependency only, pinned `=0.50.0`) into $OUT_DIR/logos.rs as static RGBA arrays (straight alpha, uniformly scaled and centred, since claude.svg is 256x257); rerun-if-changed per SVG.
- src/logos.rs: `Logo {Claude, OpenAi}`, `raster(logo, px, dark) -> &'static [u8]`, `texture(ctx, logo, px, dark) -> TextureHandle` (R4: `dark` param, cached in ctx data; no theme::t()).
- SVGs copied to crates/ui/assets/logos/.

## Tests / TDD
- RED: icons tests after adding variants before re-subsetting: 3 failed (subset_font_holds_exactly_the_icons, icons_resolve_to_lucide_in_every_family, icon_glyphs_are_one_em_wide: "Settings is 0 wide"). Updated counts 41 -> 49 and spot checks. tests/logos.rs written before logos.rs existed (RED = compile failure; not run separately).
- GREEN: icons 7 passed; logos 3 passed (square/RGBA size/transparent corner, OpenAI white vs black ink, texture cache + resolution).
- `cargo test --workspace` all pass (457 in app crate); clippy --all-targets and Windows clippy clean; fmt clean.

## Concerns
- Cargo.lock gains resvg's dependency tree (build-only).
- Header comment in icons.rs left as is (generic procedure still accurate).

## Fix round
- resvg now `default-features = false`: builds and logos tests pass (no features needed; paths-only SVGs).
- logos.rs: `snap(px)` picks the nearest of 16/32/48 (ties larger), `debug_assert!` on other sizes; `raster` and `texture` use it. Documented.
- tests/logos.rs: OpenAi dark vs light texture ids differ; Claude dark vs light ids equal. Texture name for Claude no longer contains `dark`.
- Verification: logos 4 passed; `cargo test --workspace` no failures; both clippy runs and fmt clean.
- Daemons: the workspace tests print "22nd-daemon ... tick panicked ... probe bug (test)" (app-crate tests spawn in-process daemons deliberately); no 22nd-daemon processes remained after the run (pgrep empty).

## Fix round 2
- `snap` is now `pub`, ranges 0..=23 -> 16, 24..=39 -> 32, else 48 (40 ties to 48); `debug_assert!` removed, no panic in any profile; doc comments on snap/raster/texture updated.
- New test `unsupported_sizes_snap_to_the_nearest` (0,23,24,39,40,41,100 and `raster(Claude, 40, true).len() == 48*48*4`). Logos: 5 passed.
- `cargo test --workspace` no failures; both clippy runs and fmt clean; no 22nd-daemon processes left.
