### Task G1b: widget kit, own text field, `Measure` over gpui text (M-L)

**Files:**
- Create: `crates/app-gpui/src/kit/{mod.rs, icon.rs, button.rs, status_mark.rs, spinner.rs, text_buffer.rs, text_field.rs, dropdown.rs, segmented.rs, toggle.rs, popover.rs, measure.rs}`
- Test: in-file unit tests; `crates/app-gpui/tests/kit.rs`

**Interfaces:**
- Consumes:
  - G1: `color`, `palette`, `fonts`, Harness.
  - C2: `icons::Icon`, `status::MarkKind`, `fonts::{chrome_size, ui_text_size}`.
  - C9a: `models::measure::{Measure, TextStyle}`.
- Produces:
  - `kit::icon(icon: Icon, size: f32, color: Hsla) -> Div`.
  - `kit::icon_button(id: impl Into<ElementId>, icon: Icon, tooltip: Option<SharedString>, on_click: impl Fn(&mut Window, &mut App) + 'static) -> Stateful<Div>`: hover, active and pressed states; stops propagation.
  - `kit::status_mark(kind: MarkKind, theme: &Theme, phase: f32) -> impl IntoElement`. The geometry is egui's `status_mark.rs` values: spinner 11 pt, 0.75 turn sweep, 2 pt stroke; dot radius 4; waiting halo 3 at `waiting` × 0.25.
  - `kit::spinner::Spinner`, a `Global` with:
    - `register_visible(&mut self, window_active: bool)`, called by each painted Running mark;
    - `phase(&self, now: Instant) -> f32`, at `TURN_SECS = 0.9`;
    - `wants_frame(&self) -> Option<Duration>`: `Some(50 ms)` only if a Running mark was painted in an active window in the last frame.
  - `kit::text_buffer::TextBuffer`: spike 5's model as is. Grapheme and word motion, selection, IME marked range, UTF-16 ↔ UTF-8, `replace`, `replace_and_mark`, `unmark`, `backspace`, `delete`.
  - `kit::text_field::TextField` (entity):
    - `new(cx, placeholder: &str)`, `text(&self) -> &str`, `set_text(&mut self, s, cx)`, `focus_handle(&self)`, `end_composition(&mut self, cx)`;
    - events `Changed(String)`, `Submitted { shift: bool }`, `Escaped` and `Nav(NavKey)`, with `pub enum NavKey { Up, Down, Left, Right, Tab }`. Left / Right are emitted only when the caret is at the start / end; G7 maps `NavKey` 1:1 onto C8's `LauncherKey`. Also `caret_at_end(&self) -> bool`;
    - an `EntityInputHandler` with all nine methods;
    - key context `TextField`.
  - `kit::dropdown::Dropdown<T: Clone + PartialEq + 'static>`: a popup through `deferred(anchored().snap_to_window_with_margin(px(8.)))`, its own focus and `Dropdown` context; Esc closes the popup only; ↑ ↓ Enter.
  - `kit::segmented(...)`, `kit::toggle(...)`.
  - `kit::popover::popover(anchor: Bounds<Pixels>, content: impl IntoElement) -> impl IntoElement`, which closes on outside mouse-down through an `on_dismiss` callback.
  - `kit::measure::GpuiMeasure<'a>(pub &'a Window)`, implementing `Measure`. Each `TextStyle` maps to the same family and size as egui's `PainterMeasure` (C9a): Body / Side / SideHead / Status / Cap use `design::fonts` chrome sizes; `Strong(sz)` is SemiBold at `sz`; `Mono(sz)` is Plex Mono at `sz`. Width is `window.text_system().shape_line(...).width`.

- [ ] **Step 1: Write the failing tests.**
  - Move spike 5's 25 `TextBuffer` tests, including `telex_composition_viet`, `telex_in_the_middle_and_utf16` and `replacement_range_after_multibyte`.
  - Harness tests:
    - `field_types_selects_copies_pastes` (⌘A, ⌘C, ⌘V; a newline in a paste becomes a space).
    - `blur_ends_composition_in_field`: compose `["v","vi","vie","viê"]`, then move the focus → the field holds `"viê"` committed, `marked_range` is `None`, and the next focused field gets nothing (Review Focus 5).
    - `escape_emits_escaped_not_window_close`.
    - `dropdown_esc_closes_popup_only`.
    - `popover_outside_click_dismisses`.
    - `spinner_wants_frames_only_while_active_and_visible` (an inactive window → `None`; no Running mark → `None`).
    - `gpui_measure_agrees_with_fit_width`: `fit_width(&GpuiMeasure, "abcdefghij", Mono(13.0), w)` ends with `…` when `w` is less than the full width, and returns the string whole when it fits.
- [ ] **Step 2: Run** `scripts/cargo.sh test kit`. Expected: FAIL.
- [ ] **Step 3: Implement**, starting from `spikes/gpui-settings/src/text_field.rs` and `spikes/gpui-chrome/src/widgets.rs`.
- [ ] **Step 4: Run** the tests (PASS) and the GPUI Gate.
- [ ] **Step 5: Commit** `app-gpui: widget kit, text field, gpui Measure`.

