//! The Notifications page: only what `NotifyConfig` backs, written through the
//! [`SettingsHooks`](crate::settings_window::SettingsHooks) notify hook. gpui adds the
//! program activity grid and the terminal notifications dropdown (G4).

use std::rc::Rc;

use gpui::{
    div, px, AnyElement, ElementId, IntoElement, ParentElement as _, SharedString, Styled as _,
};
use gpui::{Context, InteractiveElement as _};
use twenty2nd_core::notify::StatusAction;
use twenty2nd_core::settings_nav::{
    ACTIVITY_CHANNELS, ACTIVITY_STATES, PROGRAM_ACTIVITY, TERMINAL_NOTIFICATIONS,
};
use twenty2nd_design::theme::t;
use twenty2nd_notify::config::{Channels, OscNotify, StateMatrix};

use super::PageCx;
use crate::color::hsla;
use crate::kit::toggle;
use crate::settings_window::rows::{
    card, dropdown_row, row, section, section_sub, slug, toggle_row, Apply, PAD_X, SUB_SIZE,
};
use crate::settings_window::{hooks, SettingsView};

pub fn show(p: &mut PageCx, cx: &mut Context<SettingsView>) {
    let chip = hooks::notify_chip(cx);
    section(p.rows, "Agents");
    card(p.rows, |rows, c| {
        c.push(toggle_row(
            rows,
            "Notifications",
            Some("When an agent waits for you or finishes"),
            chip.notifications,
            |on, _, cx| hooks::set_notify(StatusAction::Notifications, on, cx),
        ));
        c.push(toggle_row(
            rows,
            "Claude",
            None,
            chip.claude,
            |on, _, cx| hooks::set_notify(StatusAction::Claude, on, cx),
        ));
        c.push(toggle_row(rows, "Codex", None, chip.codex, |on, _, cx| {
            hooks::set_notify(StatusAction::Codex, on, cx)
        }));
    });
    rex_rows(p, cx);
}

/// A grid column's width (one switch, centred under its title).
const COLUMN_W: f32 = 52.0;
/// The header's space above and below its titles.
const HEADER_PAD_Y: f32 = 6.0;

/// The terminal notifications dropdown's entries, in order.
const OSC_OPTIONS: [(OscNotify, &str); 3] = [
    (OscNotify::Off, "Off"),
    (OscNotify::Agents, "Agent tabs"),
    (OscNotify::All, "All tabs"),
];

/// Rex adopt (G4): "Program activity" (the state × channel grid) and "Terminal
/// notifications" after the Agents card, both written to `notify.json` through the notify
/// hook (`NotifyGlue::update_config`).
fn rex_rows(p: &mut PageCx, cx: &mut Context<SettingsView>) {
    let config = hooks::notify_config(cx);
    section_sub(
        p.rows,
        PROGRAM_ACTIVITY,
        "How each state of a tab's agent is announced",
    );
    card(p.rows, |rows, c| {
        // The grid is one piece: a search for its title, a state or a channel shows all of
        // it. Every label is asked about, so the search records them all.
        let before = rows.hits;
        let mut shown = rows.shows(PROGRAM_ACTIVITY);
        for l in ACTIVITY_STATES.into_iter().chain(ACTIVITY_CHANNELS) {
            shown |= rows.shows(l);
        }
        // `hits` counts rows shown: the header and the state rows, once each, however many
        // labels matched.
        rows.hits = before;
        if !shown {
            return;
        }
        rows.hits += 1 + ACTIVITY_STATES.len();
        c.push(Some(header()));
        for (i, state) in ACTIVITY_STATES.into_iter().enumerate() {
            c.push(Some(state_row(i, state, &config.matrix)));
        }
    });
    let dropdowns = &mut *p.dropdowns;
    card(p.rows, |rows, c| {
        c.push(dropdown_row(
            rows,
            TERMINAL_NOTIFICATIONS,
            Some("Notifications programs send (OSC 9 and 777); their sound follows Blocked"),
            || {
                let labels: Vec<SharedString> = OSC_OPTIONS
                    .iter()
                    .map(|(_, s)| SharedString::from(*s))
                    .collect();
                let selected = OSC_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == config.osc_notify)
                    .unwrap_or(0);
                let apply: Apply = Rc::new(|i, cx| {
                    if let Some(&(v, _)) = OSC_OPTIONS.get(i) {
                        hooks::edit_notify(move |c| c.osc_notify = v, cx);
                    }
                });
                dropdowns.get(TERMINAL_NOTIFICATIONS, labels, selected, apply, cx)
            },
        ));
    });
}

/// The grid's column titles, over the switches.
fn header() -> AnyElement {
    let theme = t();
    let selector = format!("row-{}", slug(PROGRAM_ACTIVITY));
    div()
        .debug_selector(move || selector)
        .px(px(PAD_X))
        .py(px(HEADER_PAD_Y))
        .flex()
        .items_center()
        .child(div().flex_1())
        .children(ACTIVITY_CHANNELS.into_iter().map(|ch| {
            div()
                .w(px(COLUMN_W))
                .flex()
                .justify_center()
                .text_size(px(SUB_SIZE))
                .text_color(hsla(theme.faint))
                .child(ch)
        }))
        .into_any_element()
}

/// One state's row: a switch per channel. None is greyed out by another: a sound with the
/// banner off still plays (a sound-only row).
fn state_row(i: usize, state: &'static str, matrix: &StateMatrix) -> AnyElement {
    let mut m = *matrix;
    let now = *channels(&mut m, i);
    let cells =
        div()
            .flex()
            .items_center()
            .children(ACTIVITY_CHANNELS.into_iter().enumerate().map(|(j, ch)| {
                let mut c = now;
                let on = *switch(&mut c, j);
                let id = format!("{}-{}-toggle", slug(state), slug(ch));
                let selector = id.clone();
                div()
                    .debug_selector(move || selector)
                    .w(px(COLUMN_W))
                    .flex()
                    .justify_center()
                    .child(toggle(ElementId::Name(id.into()), on, move |on, _, cx| {
                        hooks::edit_notify(move |c| *switch(channels(&mut c.matrix, i), j) = on, cx)
                    }))
            }));
    row(state, state.into(), None, cells)
}

/// Row `i` of the grid (`ACTIVITY_STATES` order).
fn channels(m: &mut StateMatrix, i: usize) -> &mut Channels {
    match i {
        0 => &mut m.working,
        1 => &mut m.blocked,
        2 => &mut m.error,
        _ => &mut m.done,
    }
}

/// Column `j` of the grid (`ACTIVITY_CHANNELS` order; Dock is the badge).
fn switch(c: &mut Channels, j: usize) -> &mut bool {
    match j {
        0 => &mut c.tab,
        1 => &mut c.notify,
        2 => &mut c.badge,
        _ => &mut c.sound,
    }
}
