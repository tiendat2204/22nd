### Task 2: Runtime theme and scheme; app reads colours from the theme

**Files:**
- Modify: `crates/ui/src/theme.rs`, `crates/ui/src/style.rs`, `crates/app/src/theme.rs`, every app file using the colour consts (≈ 20 files: `rg -l '\b(BG|FG|DIM|FAINT|HAIRLINE|GREEN|YELLOW|SEL|SURFACE|RULE2|PANEL|ROW_HOVER)\b|tokens::COLOR_' crates/app/src crates/ui/src`)
- Test: `crates/ui/tests/theme.rs`, `crates/app/src/theme.rs` (unit tests)

**Interfaces:**
- Consumes: Task 1 `Theme`, `dark()`, `light()`.
- Produces:
  - `pub enum Scheme { Auto, Light, Dark }` (`Default` = `Auto`)
  - `pub fn t() -> &'static Theme` (the current theme; `dark()` before any `apply`)
  - `pub fn apply(ctx: &egui::Context, scheme: Scheme)` — resolves Auto from `ctx.system_theme()` (dark when unknown), sets the current theme, and sets `ctx` visuals via `style::apply(ctx, t())`; call once per frame from the app's `update` (cheap when unchanged).
  - `pub fn set_for_test(theme: &'static Theme)` behind `#[cfg(any(test, feature = "test-util"))]`.
  - Storage: a `static CURRENT: AtomicPtr<Theme>` (or `AtomicU8` index into the built-ins); no locks on the paint path.

- [ ] **Step 1: Write the failing tests** `apply_dark_and_light_switch_t`, `auto_follows_system_theme`.

```rust
#[test]
fn apply_dark_and_light_switch_t() {
    let ctx = egui::Context::default();
    theme::apply(&ctx, Scheme::Light);
    assert_eq!(theme::t().name, "22nd Light");
    theme::apply(&ctx, Scheme::Dark);
    assert_eq!(theme::t().name, "22nd Dark");
}
#[test]
fn auto_follows_system_theme() {
    let ctx = egui::Context::default();
    ctx.options_mut(|o| o.fallback_theme = egui::Theme::Light);
    theme::apply(&ctx, Scheme::Auto);
    assert!(!theme::t().dark);
}
```
(If `system_theme()` is `None` in a headless context, the test sets `fallback_theme` as above and `apply` uses `ctx.theme()`, which falls back to it.)

- [ ] **Step 2: Run** `cargo test -p twenty2nd-ui --test theme` — FAIL.
- [ ] **Step 3: Implement** `Scheme`, `t`, `apply`; make `style::apply` take `&Theme`.
- [ ] **Step 4: Migrate the app.** In `crates/app/src/theme.rs` delete the `pub use … COLOR_* as BG …` aliases and `PANEL`/`ROW_HOVER` consts; replace every use with `t().<field>` (mapping: `BG→bg`, `FG→fg`, `DIM→dim`, `FAINT→faint`, `HAIRLINE→rule`, `RULE2→rule2`, `SEL→selection`, `SURFACE→surface`, `GREEN→running`, `YELLOW→waiting`, `PANEL→card`, `ROW_HOVER→surface`, `tokens::COLOR_DANGER→error`). `const` items that held colours become `fn`s or read `t()` at use. Call `theme::apply(ctx, Scheme::Auto)` at the top of `WorkspaceView::ui`; the scheme is a field on `WorkspaceView` defaulting to `Auto` (Settings will set it in phase 3).
- [ ] **Step 5: Run** `cargo test --workspace` — PASS. Pixel/visual tests that assert old colours pin `theme::set_for_test(theme::dark())` and are updated only where a value changed on purpose (list each in the commit body).
- [ ] **Step 6: Commit** `app: colours come from the runtime theme (Auto/Light/Dark)`.

