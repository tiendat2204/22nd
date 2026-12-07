//! The Interface page: scheme and text size, the tab bar, and the panes (egui's
//! `settings_window/interface.rs`).

use gpui::Context;
use twenty2nd_core::commands::{hint, Command};
use twenty2nd_core::prefs::settings::{
    InterfaceStyle, Outline, PaneStyle, Scheme, TabBarPosition, TabIcons, UiTextSize, Visibility,
};
use twenty2nd_core::settings_nav::{
    dimming_options, undo_close_options, AUTOBALANCE_SPLITS, RESUME_AGENTS, UNDO_CLOSE,
};

use super::{dropdown, owned, set, PageCx};
use crate::settings_window::rows::{card, dropdown_row, section, segmented_row, toggle_row};
use crate::settings_window::SettingsView;

/// Whether "Interface style" (Glass) is offered: where the Glass spike passed and applying it
/// has not failed this run.
pub fn glass_supported() -> bool {
    twenty2nd_core::glass::supported()
}

pub fn show(p: &mut PageCx, cx: &mut Context<SettingsView>) {
    let s = p.settings.clone();
    let store = p.store.clone();
    card(p.rows, |rows, c| {
        if glass_supported() {
            c.push(segmented_row(
                rows,
                "Interface style",
                Some("Glass: translucent sidebar and title bar"),
                s.interface_style,
                &[
                    (InterfaceStyle::Classic, "Classic"),
                    (InterfaceStyle::Glass, "Glass"),
                ],
                set(&store, |st, v| st.interface_style = v),
            ));
        }
        c.push(segmented_row(
            rows,
            "Colour scheme",
            None,
            s.scheme,
            &[
                (Scheme::Auto, "Auto"),
                (Scheme::Light, "Light"),
                (Scheme::Dark, "Dark"),
            ],
            set(&store, |st, v| st.scheme = v),
        ));
        c.push(toggle_row(
            rows,
            "Tint with theme",
            Some("Sidebar and tab bar take the theme's colour"),
            s.tint_with_theme,
            set(&store, |st, v| st.tint_with_theme = v),
        ));
        c.push(segmented_row(
            rows,
            "UI text size",
            Some("Sidebar, tabs and status bar"),
            s.ui_text_size,
            &[
                (UiTextSize::Small, "Small"),
                (UiTextSize::Medium, "Medium"),
                (UiTextSize::Large, "Large"),
            ],
            set(&store, |st, v| st.ui_text_size = v),
        ));
    });
    let shown = owned(&[
        (Visibility::Always, "Always show"),
        (Visibility::OnHover, "Show on hover"),
        (Visibility::Hidden, "Hidden"),
    ]);
    let dropdowns = &mut *p.dropdowns;
    section(p.rows, "Tab bar");
    card(p.rows, |rows, c| {
        c.push(segmented_row(
            rows,
            "Tab bar position",
            None,
            s.tab_bar_position,
            &[
                (TabBarPosition::Above, "Above"),
                (TabBarPosition::Left, "Left"),
                (TabBarPosition::Right, "Right"),
                (TabBarPosition::Below, "Below"),
            ],
            set(&store, |st, v| st.tab_bar_position = v),
        ));
        c.push(dropdown_row(rows, "Tab bar behaviour", None, || {
            dropdown(
                dropdowns,
                &store,
                "Tab bar behaviour",
                shown.clone(),
                &s.tab_bar_behaviour,
                |st, v| st.tab_bar_behaviour = v,
                cx,
            )
        }));
        c.push(toggle_row(
            rows,
            "Status on tabs",
            Some("Spinner while working, dot when waiting or done"),
            s.status_on_tabs,
            set(&store, |st, v| st.status_on_tabs = v),
        ));
        c.push(dropdown_row(rows, "Coloured tab icons", None, || {
            dropdown(
                dropdowns,
                &store,
                "Coloured tab icons",
                owned(&[
                    (TabIcons::Always, "Always"),
                    (TabIcons::ActiveOnly, "Active tab only"),
                    (TabIcons::Never, "Never"),
                ]),
                &s.coloured_tab_icons,
                |st, v| st.coloured_tab_icons = v,
                cx,
            )
        }));
    });
    section(p.rows, "Panes");
    card(p.rows, |rows, c| {
        c.push(segmented_row(
            rows,
            "Pane style",
            None,
            s.pane_style,
            &[
                (PaneStyle::Comfortable, "Comfortable"),
                (PaneStyle::Compact, "Compact"),
            ],
            set(&store, |st, v| st.pane_style = v),
        ));
        c.push(dropdown_row(rows, "Pane header", None, || {
            dropdown(
                dropdowns,
                &store,
                "Pane header",
                shown.clone(),
                &s.pane_header,
                |st, v| st.pane_header = v,
                cx,
            )
        }));
        // The "White" outline is the theme's text colour (dark in Light): named for what it is.
        c.push(segmented_row(
            rows,
            "Active pane outline",
            None,
            s.active_outline,
            &[
                (Outline::Accent, "Accent"),
                (Outline::White, "Text colour"),
                (Outline::Off, "Off"),
            ],
            set(&store, |st, v| st.active_outline = v),
        ));
        c.push(dropdown_row(
            rows,
            "Inactive pane dimming",
            Some("How strongly other panes' text shows"),
            || {
                dropdown(
                    dropdowns,
                    &store,
                    "Inactive pane dimming",
                    dimming_options(s.inactive_dimming, twenty2nd_design::theme::t()),
                    &s.inactive_dimming,
                    |st, v| st.inactive_dimming = v,
                    cx,
                )
            },
        ));
    });
    rex_rows(p, cx);
}

/// Rex adopt (G4): the "Undo close" dropdown (`undo_close_secs`; the shell's core saves it
/// after its debounce, as every row here), F1's "Resume agents" toggle and G8's
/// "Autobalance splits" toggle (Rex's Interface > Splits & Focus).
fn rex_rows(p: &mut PageCx, cx: &mut Context<SettingsView>) {
    let secs = p.settings.undo_close_secs;
    let resume = p.settings.resume_agents;
    let autobalance = p.settings.autobalance_splits;
    let store = p.store.clone();
    let sub = match hint(p.platform, Command::UndoClose) {
        "" => "How long a closed tab or pane can be reopened".to_owned(),
        keys => format!("How long {keys} can reopen a closed tab or pane"),
    };
    let dropdowns = &mut *p.dropdowns;
    card(p.rows, |rows, c| {
        c.push(dropdown_row(rows, UNDO_CLOSE, Some(&sub), || {
            dropdown(
                dropdowns,
                &store,
                UNDO_CLOSE,
                undo_close_options(secs),
                &secs,
                |st, v| st.undo_close_secs = v,
                cx,
            )
        }));
        c.push(toggle_row(
            rows,
            RESUME_AGENTS,
            Some("After a restart, Claude Code and Codex panes continue their conversation"),
            resume,
            set(&store, |st, v| st.resume_agents = v),
        ));
        c.push(toggle_row(
            rows,
            AUTOBALANCE_SPLITS,
            Some("Evenly resize a tab's panes when one opens or closes, keeping dividers you drag"),
            autobalance,
            set(&store, |st, v| st.autobalance_splits = v),
        ));
    });
}
