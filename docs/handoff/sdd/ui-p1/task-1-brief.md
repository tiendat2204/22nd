### Task 1: `Theme` type with 22nd Dark and 22nd Light

**Files:**
- Create: `crates/ui/src/theme.rs`
- Modify: `crates/ui/src/lib.rs` (add `pub mod theme;`)
- Test: `crates/ui/tests/theme.rs`

**Interfaces:**
- Produces:
  - `pub struct Theme { pub name: &'static str, pub dark: bool, pub bg, window, pane, pane_inactive, card, surface, rule, rule2, fg, dim, faint, selection, accent, accent_text, running, waiting, error, claude, codex_ink: Color32, pub term_fg: Color32, pub term_bg: Color32, pub ansi: [Color32; 16], pub repo_hues: [Color32; 8] }`
  - `pub fn dark() -> &'static Theme`, `pub fn light() -> &'static Theme`
  - `pub fn contrast(a: Color32, b: Color32) -> f32` (WCAG 2.x relative-luminance ratio)

- [ ] **Step 1: Write the failing tests** `every_builtin_meets_contrast`, `dark_matches_spec_values`, `contrast_of_black_on_white_is_21`.

```rust
#[test]
fn every_builtin_meets_contrast() {
    for t in [theme::dark(), theme::light()] {
        for bg in [t.bg, t.pane, t.card] {
            assert!(theme::contrast(t.fg, bg) >= 7.0, "{} fg", t.name);
            assert!(theme::contrast(t.dim, bg) >= 7.0, "{} dim", t.name);
            assert!(theme::contrast(t.faint, bg) >= 4.5, "{} faint", t.name);
        }
    }
}
#[test]
fn dark_matches_spec_values() {
    let t = theme::dark();
    assert_eq!(t.bg, Color32::from_rgb(0x0b, 0x0b, 0x0e));
    assert_eq!(t.accent, Color32::from_rgb(0x3b, 0x82, 0xf6));
    assert_eq!(t.waiting, Color32::from_rgb(0xfa, 0xcc, 0x15));
}
#[test]
fn contrast_of_black_on_white_is_21() {
    assert!((theme::contrast(Color32::BLACK, Color32::WHITE) - 21.0).abs() < 0.01);
}
```

- [ ] **Step 2: Run** `cargo test -p twenty2nd-ui --test theme` — FAIL (module missing).
- [ ] **Step 3: Implement** `theme.rs` with the Global Constraints values. Dark `ansi` = today's `twenty2nd_term::screen::palette::ANSI` (copy the values; `ui` must not depend on `term`); dark `term_fg`/`term_bg` = `#fafafa`/`#09090b`. Light `ansi`: `#18181b #dc2626 #16a34a #a16207 #2563eb #7c3aed #0e7490 #52525b #3f3f46 #b91c1c #15803d #854d0e #1d4ed8 #6d28d9 #155e75 #18181b`, `term_fg #18181b`, `term_bg #ffffff`. `repo_hues` (both): `#3b82f6 #db2777 #059669 #d97706 #7c3aed #0891b2 #dc2626 #65a30d`. `codex_ink`: white on dark, `#111111` on light. If a light value misses the contrast test, darken it until it passes and note it in the commit.
- [ ] **Step 4: Run** the same command — PASS.
- [ ] **Step 5: Commit** `ui: Theme type with 22nd Dark and 22nd Light`.

