### Task G1: app-gpui workspace, main window, theme, fonts, keymap, menu, instance lock, daemon gate, quit guard, test harness (L)

**Files:**
- Create:
  - `crates/app-gpui/{Cargo.toml, Cargo.lock}`
  - `crates/app-gpui/scripts/{cargo.sh, run.sh}`
  - `crates/app-gpui/src/{main.rs, app.rs, stage.rs, gate_view.rs, running.rs, color.rs, palette.rs, fonts.rs, waker.rs, keymap.rs, menu.rs, settings_store.rs, title_drag.rs}`
  - `crates/app-gpui/tests/support/mod.rs`, `crates/app-gpui/tests/smoke.rs`
  - `crates/core/src/instance.rs`
  - `scripts/patch-lucide-m.py`
- Modify:
  - `Cargo.toml` (`exclude`)
  - `crates/core/src/lib.rs` (`pub mod instance`)
  - `crates/app/src/main.rs`: take the lock after `paths.ensure()`. When it is busy: one `eprintln!` line, one `22nd.log` line, exit code 3.
  - `crates/design/assets/fonts/lucide-22nd.ttf` (U+006D mapped by the script; egui unaffected)

**Interfaces:**
- Consumes:
  - C1: `geom`, `waker::Waker`.
  - C2: `design::{Rgba, theme::{Theme, Scheme, t, set_current, resolve_with}, themes::ThemePair, fonts::{DOTO, DOTO_TTF, SEMIBOLD_TTF, LUCIDE, LUCIDE_TTF, PLEX_MONO_TTF, PLEX_MONO_BOLD_TTF}, theme::contrast}`.
  - C3: `prefs::settings::{Settings, SharedSettings, Prefs}`, `prefs::theme_store::ThemeStore`, `prefs::app_icon::startup_variant`.
  - C4: `daemon::{wiring::{parse_args, make, Startup, Wiring}, gate::{DaemonGate, GateAction, RUN_WITHOUT_DAEMON}, quit::{QuitGuard, quit_message}, stage::Stage}`.
  - C5: `commands::{Command, ViewKey, LISTED, chord_for, Chord, Platform}`, `input::{Key, Modifiers}`.
  - `twenty2nd_proto::paths::Paths`.
- Produces, in core: `twenty2nd_core::instance`:
  - `pub enum Frontend { Egui, Gpui }`.
  - `pub enum Acquired { Held(InstanceLock), Busy { holder: Option<String> } }`.
  - `pub fn acquire(root: &Path, me: Frontend) -> io::Result<Acquired>`. It locks `<root>/app.lock` with `std::fs::File::try_lock` and writes `"<pid> <egui|gpui>\n"`. The holder is the file's text when busy.
  - `pub fn legacy_running(list: &dyn Fn() -> Vec<String>) -> bool`: true when `list()` (process names of this user, `pgrep -x -u $UID 22nd` in production) contains `"22nd"`. Used by gpui only.
- Produces, in app-gpui:
  - `color::{hsla(c: Rgba) -> gpui::Hsla, rgba(c: Rgba) -> gpui::Rgba}`: demultiplies `design::Rgba`'s premultiplied bytes.
  - `palette::Palette::of(theme: &Theme) -> Palette` with `plate`, `glyph_on` (= fg), `glyph` (= dim), `delta` (= dim), `delta_zero` (= faint).
  - `palette::contrast_pairs(theme: &Theme) -> Vec<(&'static str, Rgba, Rgba)>`: grown by every view task.
  - `fonts::{register(cx: &mut App) -> anyhow::Result<()>, MONO: &str = "IBM Plex Mono", ICON: &str = design::fonts::LUCIDE}`. It registers Doto, Plex Mono Regular, Bold and SemiBold, and the patched Lucide.
  - `waker::waker_for<T: 'static>(cx: &mut Context<T>, on_wake: fn(&mut T, &mut Context<T>)) -> Waker`. Callable from any thread. Wakes are coalesced (AtomicBool plus an unbounded channel), and a burst produces one `on_wake` on the foreground.
  - `keymap`:
    - the actions;
    - `command_of(a: &dyn Action) -> Option<Command>`;
    - `view_key_of(a: &dyn Action) -> Option<ViewKey>`;
    - `keystroke(c: Chord) -> String` (gpui syntax, e.g. `"cmd-shift-]"`, `"cmd-alt-right"`);
    - `bindings() -> Vec<KeyBinding>`: every `LISTED` command in context `Workspace`, `OpenSettings` and `Quit` global, the `ViewKey`s in `Terminal` / `Find`;
    - `install(cx: &mut App)`.
  - `settings_store::SettingsStore` (a gpui `Global` holding `Entity<SettingsStore>`):
    - `new(shared: SharedSettings)`;
    - `prefs(&self) -> Prefs` (applies `TWENTY2ND_SCHEME`);
    - `shared(&self) -> SharedSettings`;
    - `update(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Settings))`, which mutates and calls `cx.notify()`. Saving stays in `WorkspaceCore` (C12b `settings_changed` / save debounce).
  - `title_drag::drag_area(d: Div) -> Div`: a mouse-down starts `window.start_window_move()`; `click_count == 2` calls `window.titlebar_double_click()`. Interactive children call `cx.stop_propagation()`.
  - `running::start(wiring: Wiring, paths: &Paths, window: &mut Window, cx: &mut App) -> Running` and `pub struct Running { pub view: AnyView, pub terminal_count: Box<dyn Fn(&App) -> usize> }`. In G1 it is a placeholder: a title row and an empty main area. G5a replaces the body.
  - `stage::Root` (a view): `Stage<Running>` from C4, `QuitGuard`, the theme from `SettingsStore` plus window appearance.
  - `menu::install(cx)`: app menu "About 22nd", "Settings…" (⌘,), "Quit 22nd" (⌘Q, routed through `QuitGuard`).
  - The Harness (`tests/support`):
    - `Harness::new() -> Harness` (temp data root, `FakeBackend`)
    - `open(&mut self)`: the whole app (`Root`)
    - `mount<V: Render + 'static>(&mut self, build: impl FnOnce(&mut Window, &mut App) -> Entity<V>) -> Entity<V>`: one view alone in a window, for the standalone view tests in G1b, G2, G3, G4, G6 and G9a
    - `keys(&mut self, keystrokes: &str)` (space separated, gpui syntax)
    - `type_text(&mut self, s: &str)`
    - `ime(&mut self, marked_steps: &[&str], commit: &str)`
    - `click(&mut self, x: f32, y: f32)`, `drag(&mut self, from: (f32, f32), to: (f32, f32))`
    - `release_outside(&mut self)`
    - `run_until_idle(&mut self)`
    - `advance(&mut self, d: Duration)`
    - `render_count(&self) -> u64`
    - `read<R>(&mut self, f: impl FnOnce(&Root, &App) -> R) -> R`
    - `backend(&self) -> Arc<FakeBackend>`
  - `scripts/cargo.sh` (the target dir rule).
  - `scripts/run.sh`: builds `22nd-daemon` in the main workspace (release), builds app-gpui release, copies the daemon next to `22nd-gpui` (`bundle_paths::daemon_exe` looks there), and runs it under a temp `TWENTY2ND_HOME` unless `--real-home` is given.

- [ ] **Step 1: Write the failing tests.**
  - Core:
    - `lock_refuses_second_holder`: two `acquire` calls on one root → `Held`, then `Busy { holder: Some("<pid> egui") }`; drop the first → `Held` again.
    - `legacy_running_matches_exact_name`: `["22nd-daemon", "zsh"]` → false; `["22nd"]` → true.
  - app-gpui unit:
    - `hsla_demultiplies`: `Rgba::from_rgba_premultiplied(18,18,18,18)` gives rgb ≈ 1.0 and alpha 18/255 ± 0.002.
    - `palette_plate_is_fg_at_20_and_18`.
    - `contrast_pairs_meet_4_5`: every pair in `contrast_pairs(dark())` and `(light())` is ≥ 4.5 by `design::theme::contrast`.
    - `every_listed_command_has_a_binding`: for each `LISTED` command, `chord_for(Platform::Mac, c)` is `Some(ch)` ⇒ `bindings()` holds `keystroke(ch)`, and `command_of` of its action is `c`.
    - `keystroke_names`: `(Key::OpenBracket, COMMAND|SHIFT)` → `"cmd-shift-["`; `(Key::ArrowRight, COMMAND|ALT)` → `"cmd-alt-right"`; `(Key::Comma, COMMAND)` → `"cmd-,"`.
    - `waker_coalesces_bursts`: 100 wakes from a thread give exactly one `on_wake` per foreground turn (Harness `run_until_idle`).
    - `bundled_fonts_load`: after `fonts::register`, the platform text system lists `"lucide"`, `"IBM Plex Mono"` and Doto. If the platform text system cannot be built in a unit test, this becomes `22nd-gpui --self-check`, run in the GPUI Gate.
  - Harness (`tests/smoke.rs`):
    - `main_window_options`: size 1280×800, min 800×500, title "22nd", `appears_transparent`, traffic lights at (14, 16).
    - `gate_retry_hands_over_wiring` and `gate_in_process_is_explicit`: twins of `daemon_gate.rs`'s successful-retry and opt-in tests, driven through the gate view's buttons.
    - `quit_in_process_asks_and_daemon_never_asks`.
    - `auto_scheme_follows_window_appearance` (the appearance flips → `design::theme::t()` follows).
    - `legacy_egui_process_blocks_start` (startup with an injected process list `["22nd"]` → no main window; the message names the other app; Review Focus 1).
- [ ] **Step 2: Run** `scripts/cargo.sh test` and `cargo test -p twenty2nd-core instance`. Expected: FAIL (crate and module missing).
- [ ] **Step 3: Implement.**
  - First prove the Harness backend: try `gpui` `test-support`; if it does not build at the pin with CLT, use the `dispatch_event` fallback. Record the choice in the report.
  - Then the crate, using `spikes/gpui-chrome` (window, actions, fonts) and `spikes/gpui-settings` (menu, `Global` store) as references.
  - Startup order:
    1. `Paths::from_env` and `ensure`;
    2. `instance::acquire(Frontend::Gpui)`. When busy, or when `legacy_running` is true: open one small window, show `window.prompt(Warning, "22nd is already running", Some(holder), &["Quit"])`, then quit;
    3. `ThemeStore::load_all`, `Settings::load`;
    4. `wiring::make`;
    5. open the window.
  - The patched Lucide comes from `scripts/patch-lucide-m.py`, spike 2's fontTools script, which maps U+006D to glyph 1 in place. Run it once and commit the font and the script.
- [ ] **Step 4: Run** the tests (PASS), then the GPUI Gate and the Main Gate. Also run `scripts/run.sh`: the window opens and the gate band shows when the daemon is missing.
- [ ] **Step 5: Commit** `app-gpui: workspace, window, theme, keymap, menu, instance lock, daemon gate`.

