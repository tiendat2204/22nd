### Task 3: Terminal colours follow the theme

**Files:**
- Modify: `crates/ui/src/theme.rs`, `crates/app/src/terminal_view.rs` (`cell_colors`, background fill)
- Test: `crates/ui/tests/theme.rs`, `crates/app/src/terminal_view.rs` tests

**Interfaces:**
- Produces: `impl Theme { pub fn term_color(&self, c: Rgb8) -> Color32 }` where `pub struct Rgb8(pub u8, pub u8, pub u8)` lives in `twenty2nd-ui::theme`; the app converts `twenty2nd_term::Rgb` to it. Remap rule: if `c` equals one of the 22nd Dark default colours (`term_fg`, `term_bg`, `ansi[0..16]`, and `palette::dim` of each, which the app computes with the same formula), return the current theme's colour at that slot; otherwise return `c` unchanged.

- [ ] **Step 1: Write the failing tests**
  - `dark_theme_maps_colours_to_themselves`: for every slot, `dark().term_color(slot) == slot`.
  - `light_theme_remaps_default_bg_and_ansi`: `light().term_color(dark term_bg) == light().term_bg`, and the same for `ansi[3]`.
  - `truecolor_passes_through`: `light().term_color(Rgb8(1,2,3)) == Color32::from_rgb(1,2,3)`.
  - `light_ansi_readable_on_light_pane`: `contrast(light().ansi[i], light().pane) >= 3.0` for i in 1..=6 and 9..=14.
- [ ] **Step 2: Run** `cargo test -p twenty2nd-ui --test theme` — FAIL.
- [ ] **Step 3: Implement** with a `HashMap<(u8,u8,u8), usize>` built once (`OnceLock`) from the dark slots, then look up the current theme's slot. Use it in `terminal_view.rs` for fg, bg and the pane fill.
- [ ] **Step 4: Run** `cargo test --workspace` — PASS.
- [ ] **Step 5: Commit** `terminal: default palette follows the theme`.

