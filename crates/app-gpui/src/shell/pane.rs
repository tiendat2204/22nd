//! A group's body: its active tab's panes, each a rounded card (`RADIUS_PANE`, Rex UI G14) on
//! the window background in the pane gap, the focused one outlined (Accent / White / Off) and the others dimmed (the
//! terminal draws its text at the pane's level, on the card's fill); a pane's header row; the
//! terminal view in the card's body; "starting…" while its shell starts; the dividers last, so
//! their strips sit over the terminals. The gap around the panes swallows presses: a click
//! there focuses no pane.

use std::collections::HashMap;

use gpui::{
    canvas, px, AnyElement, BorderStyle, Bounds, Corners, Edges, Entity, InteractiveElement as _,
    IntoElement, MouseButton, PaintQuad, ParentElement as _, StatefulInteractiveElement as _,
    Styled as _, Window,
};
use twenty2nd_core::geom::Rect;
use twenty2nd_core::models::group_geom::gap_strips;
use twenty2nd_core::prefs::settings::Outline;
use twenty2nd_design::theme::t;
use twenty2nd_design::Rgba;
use twenty2nd_proto::SessionId;

use super::dividers::divider;
use super::empty::empty_card;
use super::groups::{Body, GroupPlan};
use super::header::header_element;
use super::{place, Act, Intent, PaneFrame, Recorder};
use crate::color::hsla;
use crate::fonts::MONO;
use crate::kit::radius::RADIUS_PANE;
use crate::terminal::view::TerminalView;
use crate::title_drag::drag_area;

/// The focus outline's colour for the setting (`None`: Off).
pub fn outline_color(outline: Outline) -> Option<Rgba> {
    match outline {
        Outline::Accent => Some(t().accent),
        Outline::White => Some(t().fg),
        Outline::Off => None,
    }
}

/// A 1.5 pt line just inside the pane's rounded edge.
fn outline(rect: Rect, color: Rgba) -> AnyElement {
    let c = hsla(color);
    place(rect)
        .child(
            canvas(
                |_, _, _| (),
                move |bounds: Bounds<gpui::Pixels>, (), window: &mut Window, _| {
                    window.paint_quad(PaintQuad {
                        bounds,
                        corner_radii: Corners::all(px(RADIUS_PANE)),
                        background: gpui::transparent_black().into(),
                        border_widths: Edges::all(px(1.5)),
                        border_color: c,
                        border_style: BorderStyle::Solid,
                    });
                },
            )
            .size_full(),
        )
        .into_any_element()
}

/// Everything group `g` draws in its body (window coordinates).
pub fn group_body(
    g: &GroupPlan,
    views: &HashMap<SessionId, Entity<TerminalView>>,
    outline_setting: Outline,
    act: &Act,
    window: &Window,
    rec: &mut Recorder,
) -> Vec<AnyElement> {
    let theme = t();
    let mut out = Vec::new();
    // Rex layout (G2): the margin at the window's top drags the window.
    if let Some(top) = g.drag_top {
        rec.drag(top);
        out.push(drag_area(place(top)).into_any_element());
    }
    let (panes, dividers) = match &g.content {
        Body::Empty(hint) => {
            out.push(empty_card(g.area, hint, rec));
            return out;
        }
        Body::Panes(p, d) => (p, d),
    };
    // The rest of the outer gap swallows presses.
    for (i, strip) in gap_strips(g.body, g.area).into_iter().enumerate() {
        if strip.is_positive() && !(i == 0 && g.drag_top.is_some()) {
            out.push(
                place(strip)
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        cx.stop_propagation();
                        window.prevent_default();
                    })
                    .into_any_element(),
            );
        }
    }
    for p in panes {
        let pane_name = format!("pane-{}", p.pane.0);
        let act_hover = act.clone();
        let pane = p.pane;
        out.push(
            place(p.rect)
                .id(gpui::SharedString::from(pane_name.clone()))
                .debug_selector(|| pane_name.clone())
                .rounded(px(RADIUS_PANE))
                .bg(hsla(p.fill))
                .on_hover(move |hovered, window, cx| {
                    act_hover(Intent::HoverPane(pane, *hovered), window, cx)
                })
                .into_any_element(),
        );
        if let Some(h) = &p.header {
            out.push(header_element(h, (g.id, p.pane), act, window, rec));
        }
        if p.provisional {
            out.push(
                place(p.body)
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_family(MONO)
                    .text_size(px(13.))
                    .text_color(hsla(theme.dim))
                    .child("starting…")
                    .into_any_element(),
            );
        } else if let Some(view) = views.get(&p.session) {
            out.push(
                place(p.body)
                    .rounded_b(px(RADIUS_PANE))
                    .overflow_hidden()
                    .child(view.clone())
                    .into_any_element(),
            );
        }
        let line = p.focused.then(|| outline_color(outline_setting)).flatten();
        if let Some(c) = line {
            out.push(outline(p.rect, c));
        }
        rec.frame.panes.push(PaneFrame {
            group: g.id,
            pane: p.pane,
            session: p.session,
            rect: p.rect,
            body: p.body,
            focused: p.focused,
            fill: p.fill,
            level: p.level,
            outline: line,
            header: p.header.clone(),
        });
    }
    for (i, d) in dividers.iter().enumerate() {
        out.push(divider(d, format!("pane-divider-{}-{i}", g.id.0), act, rec));
    }
    out
}
