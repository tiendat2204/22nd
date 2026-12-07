//! The General page: the update card, the App icon tiles, and Startup (reopen, keep awake,
//! the data folder) — egui's `settings_window/general.rs` — and, under them, the version (UX1:
//! it left the title bar).

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, px, AnyElement, Context, ElementId, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
};
use twenty2nd_core::notify::StatusAction;
use twenty2nd_core::prefs::app_icon::{AppIcon, Variant};
use twenty2nd_core::prefs::update_check::{
    now_unix, UpdateChannel, UpdateState, DOWNLOAD_URL, RUNNING,
};
use twenty2nd_core::settings_nav::{data_folder_text, reveal, update_card_text};
use twenty2nd_design::theme::t;

use super::{set, PageCx};
use crate::app_icon::tile_image;
use crate::color::hsla;
use crate::kit::radius::RADIUS_LG;
use crate::settings_store::SettingsStore;
use crate::settings_window::rows::{
    block, button_row, card, info_row, section, segmented_row, slug, toggle_row, ButtonKind,
    OnClick,
};
use crate::settings_window::{hooks, SettingsView};

/// Preview size of an icon tile, a tile's width and the gap between two.
const TILE_PREVIEW: f32 = 56.0;
const TILE_W: f32 = 84.0;
const TILE_GAP: f32 = 8.0;

/// The tiles: (choice, name, caption).
pub const TILES: [(AppIcon, &str, Option<&str>); 5] = [
    (AppIcon::Auto, "Auto", Some("Follows the colour scheme")),
    (AppIcon::Night, "Night", None),
    (AppIcon::Paper, "Paper", None),
    (AppIcon::BlueViolet, "Blue-violet", None),
    (AppIcon::Terminal, "Terminal", None),
];

/// The line under the page: this build's version.
pub fn version_text() -> String {
    format!("22nd v{RUNNING} (gpui)")
}

fn home() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME").map(Into::into)
}

fn update_card(p: &mut PageCx, cx: &mut Context<SettingsView>) {
    let state = hooks::update_state(cx);
    let (title, sub) = update_card_text(&state, now_unix());
    let buttons: &[(&'static str, ButtonKind)] = match state {
        UpdateState::Checking => &[("Checking…", ButtonKind::Disabled)],
        UpdateState::Available { .. } => &[
            ("Check now", ButtonKind::Plain),
            ("Download", ButtonKind::Primary),
        ],
        _ => &[("Check now", ButtonKind::Plain)],
    };
    let names: Vec<&'static str> = buttons.iter().map(|(b, _)| *b).collect();
    let channel = p.settings.update_channel;
    let auto = p.settings.auto_update_check;
    let store = p.store.clone();
    card(p.rows, |rows, c| {
        c.push(button_row(
            rows,
            "Updates",
            &title,
            sub.as_deref(),
            buttons,
            move |i, _, cx| match names.get(i).copied() {
                Some("Check now") => {
                    let ch = SettingsStore::global(cx).read(cx).shared();
                    let ch = ch.lock().map_or(channel, |s| s.update_channel);
                    hooks::check_updates_now(ch, cx);
                }
                Some("Download") => cx.open_url(DOWNLOAD_URL),
                _ => {}
            },
        ));
        let sub = match channel {
            UpdateChannel::Stable => "Stable: releases for everyone",
            UpdateChannel::Preview => "Preview: includes pre-releases",
        };
        let st = store.clone();
        c.push(segmented_row(
            rows,
            "Update channel",
            Some(sub),
            channel,
            &[
                (UpdateChannel::Stable, "Stable"),
                (UpdateChannel::Preview, "Preview"),
            ],
            move |v, _, cx| {
                st.update(cx, |s, cx| s.update(cx, |x| x.update_channel = v));
                hooks::check_updates_now(v, cx);
            },
        ));
        c.push(toggle_row(
            rows,
            "Check for updates automatically",
            None,
            auto,
            set(&store, |s, v| s.auto_update_check = v),
        ));
    });
}

/// A tile's picture: the icon's own PNG (core's, shared with egui and the Dock), or for Auto
/// the Night icon's left half beside Paper's right half (icon previews draw the icons' own
/// colours).
fn preview(icon_choice: AppIcon) -> AnyElement {
    let side = px(TILE_PREVIEW);
    let picture = |v: Variant| img(tile_image(v)).size(side).flex_none();
    let frame = div().size(side).flex_none().overflow_hidden();
    match variant_of(icon_choice) {
        Some(v) => frame.child(picture(v)).into_any_element(),
        None => {
            let half = |v: Variant, shift: f32| {
                div()
                    .w(px(TILE_PREVIEW / 2.0))
                    .h(side)
                    .overflow_hidden()
                    .relative()
                    .child(div().absolute().left(px(shift)).top_0().child(picture(v)))
            };
            frame
                .flex()
                .child(half(Variant::Night, 0.0))
                .child(half(Variant::Paper, -TILE_PREVIEW / 2.0))
                .into_any_element()
        }
    }
}

/// An explicit pick's icon; `None` for Auto (two halves).
fn variant_of(choice: AppIcon) -> Option<Variant> {
    match choice {
        AppIcon::Auto => None,
        AppIcon::Night => Some(Variant::Night),
        AppIcon::Paper => Some(Variant::Paper),
        AppIcon::BlueViolet => Some(Variant::BlueViolet),
        AppIcon::Terminal => Some(Variant::Terminal),
    }
}

/// The "App icon" tiles: Auto, a rule, then one per drawn icon; the chosen one has a 2 px
/// accent outline. Tile selectors are `icon-tile-{slug}`.
fn tiles(value: AppIcon, store: &gpui::Entity<SettingsStore>) -> AnyElement {
    let theme = t();
    let mut rowd = div().flex().items_start().gap(px(TILE_GAP));
    for (i, (choice, name, caption)) in TILES.into_iter().enumerate() {
        let on = value == choice;
        let id = format!("icon-tile-{}", slug(name));
        let selector = id.clone();
        let store = store.clone();
        let tile = div()
            .id(ElementId::Name(id.into()))
            .debug_selector(move || selector)
            .w(px(TILE_W))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_, _, cx| {
                store.update(cx, |s, cx| s.update(cx, |x| x.app_icon = choice));
            })
            .child(
                div()
                    .p(px(1.))
                    .rounded(px(RADIUS_LG))
                    .border_2()
                    .border_color(if on {
                        hsla(theme.accent)
                    } else {
                        gpui::transparent_black()
                    })
                    .child(preview(choice)),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(hsla(if on { theme.fg } else { theme.dim }))
                    .child(name),
            )
            .when_some(caption, |d, c| {
                d.child(
                    div()
                        .text_size(px(10.5))
                        .text_center()
                        .text_color(hsla(theme.faint))
                        .child(SharedString::from(c)),
                )
            });
        rowd = rowd.child(tile);
        if i == 0 {
            rowd = rowd.child(
                div()
                    .w(px(1.))
                    .h(px(TILE_PREVIEW))
                    .mt(px(4.))
                    .bg(hsla(theme.rule2)),
            );
        }
    }
    rowd.into_any_element()
}

pub fn show(p: &mut PageCx, cx: &mut Context<SettingsView>) {
    update_card(p, cx);
    let s = p.settings.clone();
    let store = p.store.clone();
    section(p.rows, "App icon");
    card(p.rows, |rows, c| {
        c.push(block(rows, "App icon", || tiles(s.app_icon, &store)));
    });
    let chip = hooks::notify_chip(cx);
    let root = p.data_root.to_owned();
    let shown = data_folder_text(&root, home().as_deref(), p.platform);
    section(p.rows, "Startup");
    card(p.rows, |rows, c| {
        c.push(toggle_row(
            rows,
            "Reopen tabs and panes on launch",
            Some("Takes effect next launch"),
            s.reopen_on_launch,
            set(&store, |st, v| st.reopen_on_launch = v),
        ));
        c.push(toggle_row(
            rows,
            "Keep the computer awake while agents run",
            None,
            chip.keep_awake,
            |on, _, cx| hooks::set_notify(StatusAction::KeepAwake, on, cx),
        ));
        let reveal: OnClick = Rc::new(move |_, _| reveal(&root));
        c.push(info_row(rows, "Data folder", None, &shown, Some(reveal)));
    });
    // Not a row (no label to search): a quiet line under the cards, gone while searching.
    if !p.rows.query.is_empty() {
        return;
    }
    p.rows.push(
        div()
            .debug_selector(|| "general-version".into())
            .pt(px(14.))
            .px(px(2.))
            .text_size(px(11.))
            .text_color(hsla(t().faint))
            .child(SharedString::from(version_text()))
            .into_any_element(),
    );
}
