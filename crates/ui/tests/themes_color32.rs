//! Every colour of every built-in theme, as the egui `Color32` the app paints, against a
//! snapshot taken before the themes moved to `twenty2nd_design` (Review Focus 3).

use std::fmt::Write as _;

use egui::Color32;
use twenty2nd_ui::theme::{self, Theme};
use twenty2nd_ui::themes;

const FIXTURE: &str = include_str!("fixtures/themes-color32.txt");

fn hex(c: Color32) -> String {
    let [r, g, b, a] = c.to_array();
    format!("{r:02x}{g:02x}{b:02x}{a:02x}")
}

/// One line per field, in declaration order; arrays one line per entry.
fn dump(out: &mut String, label: &str, t: &Theme) {
    macro_rules! fields {
        ($($f:ident),* $(,)?) => {
            $(writeln!(out, "{}.{} = {}", label, stringify!($f), hex(t.$f)).unwrap();)*
        };
    }
    writeln!(out, "{label}.name = {}", t.name).unwrap();
    writeln!(out, "{label}.dark = {}", t.dark).unwrap();
    fields!(
        bg,
        window,
        pane,
        pane_inactive,
        card,
        surface,
        rule,
        rule2,
        fg,
        dim,
        faint,
        selection,
        accent,
        accent_text,
        running,
        waiting,
        error,
        claude,
        codex_ink,
        hatch,
        hatch_base,
        disabled_text,
        key_rule,
        primary_hover,
        primary_pressed,
        secondary_hover,
        secondary_pressed,
        running_hover,
        running_pressed,
        waiting_hover,
        waiting_pressed,
        term_fg,
        term_bg,
    );
    for (i, c) in t.ansi.iter().enumerate() {
        writeln!(out, "{label}.ansi[{i}] = {}", hex(*c)).unwrap();
    }
    for (i, c) in t.repo_hues.iter().enumerate() {
        writeln!(out, "{label}.repo_hues[{i}] = {}", hex(*c)).unwrap();
    }
    writeln!(
        out,
        "{label}.inactive_dim = {:#010x}",
        t.inactive_dim.to_bits()
    )
    .unwrap();
}

fn snapshot() -> String {
    let mut out = String::new();
    dump(&mut out, "DARK", theme::dark());
    dump(&mut out, "LIGHT", theme::light());
    for def in themes::builtins() {
        dump(&mut out, def.id, theme::egui_of(def.theme));
    }
    out
}

#[test]
fn themes_convert_to_identical_color32() {
    let now = snapshot();
    for (i, (want, got)) in FIXTURE.lines().zip(now.lines()).enumerate() {
        assert_eq!(got, want, "line {}", i + 1);
    }
    assert_eq!(now.lines().count(), FIXTURE.lines().count());
}
