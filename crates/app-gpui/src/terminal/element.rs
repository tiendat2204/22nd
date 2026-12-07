//! The terminal grid element (clean-room, from spike 1; nothing from Zed's GPL terminal code).
//!
//! prepaint: the view plans the frame ([`TerminalView::prepare`]); each row's text runs are
//! shaped with `shape_line`, every glyph forced onto the cell grid, wide cells on their own.
//! gpui caches shaped lines across frames by (text, runs), so unchanged rows cost a lookup.
//! paint, in order: backgrounds, find plates, selection, the current match's outline, text and
//! underlines, cursor (with a focused block's glyph redrawn over it), IME preedit (on the pane
//! surface when one is set), exit line. paint also registers the platform input handler, and
//! (G3) shows the pointing hand over the cells of the link under the pointer while ⌘ is held
//! (prepaint puts a hitbox on each of its rows).

use gpui::{
    fill, point, px, quad, size, App, BorderStyle, Bounds, CursorStyle, Element, ElementId, Entity,
    GlobalElementId, Hitbox, HitboxBehavior, Hsla, InspectorElementId, LayoutId, PaintQuad, Pixels,
    Point, ShapedLine, SharedString, Style, TextAlign, TextRun, UnderlineStyle, Window,
};
use twenty2nd_design::Rgba;

use gpui::{DispatchPhase, MouseMoveEvent};

use super::ime::TermInputHandler;
use super::metrics::term_font;
use super::paint::CursorShape;
use super::view::{Scene, TerminalView};
use crate::color::hsla;

/// The bar and underline cursors' thickness.
const CURSOR_THICKNESS: f32 = 2.0;
/// The current find match's outline.
const MATCH_OUTLINE: f32 = 1.5;

pub struct TerminalElement {
    view: Entity<TerminalView>,
}

impl TerminalElement {
    pub fn new(view: Entity<TerminalView>) -> Self {
        Self { view }
    }
}

/// A shaped line and where its row starts.
struct Line {
    origin: Point<Pixels>,
    shaped: ShapedLine,
}

/// An underline: origin, width, colour.
type Underline = (Point<Pixels>, Pixels, Hsla);

#[derive(Default)]
pub struct Prepaint {
    line_height: Pixels,
    /// Backgrounds, find plates, selection: in paint order.
    under: Vec<PaintQuad>,
    lines: Vec<Line>,
    /// Underlines no run carries: (origin, width, colour).
    underlines: Vec<Underline>,
    cursor: Vec<PaintQuad>,
    /// The current match's outline: over the selection and the cursor fill (egui's order).
    outline: Vec<PaintQuad>,
    cursor_glyph: Option<Line>,
    /// A focused block's underline, in the terminal background over the fill.
    cursor_underline: Option<Underline>,
    /// Preedit: its plate, text and underline.
    preedit: Option<(PaintQuad, Line, Underline)>,
    over: Vec<Line>,
    /// G3: the link's rows under the pointer while ⌘ is held (the pointing hand).
    link: Vec<Hitbox>,
}

fn run(len: usize, color: Rgba, bold: bool, underline: bool) -> TextRun {
    let color = hsla(color);
    TextRun {
        len,
        font: term_font(bold),
        color,
        background_color: None,
        underline: underline.then_some(UnderlineStyle {
            color: Some(color),
            thickness: px(1.0),
            wavy: false,
        }),
        strikethrough: None,
    }
}

impl Element for TerminalElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = gpui::relative(1.).into();
        style.size.height = gpui::relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepaint {
        let scene = self.view.update(cx, |v, cx| v.prepare(bounds, window, cx));
        let ts = window.text_system().clone();
        let mut p = Prepaint::default();
        let g = match scene {
            Scene::Placeholder {
                text,
                font_size,
                colors,
            } => {
                let shaped = ts.shape_line(
                    SharedString::new_static(text),
                    px(font_size),
                    &[run(text.len(), colors.faint, false, false)],
                    None,
                );
                let lh = px((font_size * 1.6).round());
                let c = bounds.center();
                p.line_height = lh;
                p.over.push(Line {
                    origin: point(c.x - shaped.width / 2.0, c.y - lh / 2.0),
                    shaped,
                });
                return p;
            }
            Scene::Grid(g) => g,
        };
        let (cw, lh) = (px(g.cell.w), px(g.cell.h));
        let font_size = px(g.font_size);
        p.line_height = lh;
        let at = |col: u16, row: usize| {
            point(g.origin.x + cw * col as f32, g.origin.y + lh * row as f32)
        };
        let cells = |from: u16, to: u16, row: usize| {
            Bounds::new(at(from, row), size(cw * (to - from) as f32, lh))
        };
        let font_id = ts.resolve_font(&term_font(false));
        let underline_dy = gpui::underline_y_offset(
            lh,
            ts.ascent(font_id, font_size),
            ts.descent(font_id, font_size),
        );

        let c = g.colors;
        for &(row, from, to) in &g.link {
            p.link
                .push(window.insert_hitbox(cells(from, to, row as usize), HitboxBehavior::Normal));
        }
        for (row, r) in g.rows.iter().enumerate() {
            for &(from, to, bg) in &r.bgs {
                p.under.push(fill(cells(from, to, row), hsla(bg)));
            }
        }
        for (row, r) in g.rows.iter().enumerate() {
            for &(from, to, current) in &r.matches {
                let color = if current {
                    c.current_match
                } else {
                    c.match_tint
                };
                p.under.push(fill(cells(from, to, row), hsla(color)));
            }
        }
        for (row, r) in g.rows.iter().enumerate() {
            if let Some((from, to)) = r.selected {
                p.under.push(fill(cells(from, to, row), hsla(c.selection)));
            }
        }
        for (row, r) in g.rows.iter().enumerate() {
            for &(from, to, current) in &r.matches {
                if current {
                    p.outline.push(quad(
                        cells(from, to, row),
                        px(0.),
                        gpui::transparent_black(),
                        px(MATCH_OUTLINE),
                        hsla(c.current_match),
                        BorderStyle::Solid,
                    ));
                }
            }
        }
        for (row, r) in g.rows.iter().enumerate() {
            for (col, text, fg, bold, underline) in &r.runs {
                let shaped = ts.shape_line(
                    SharedString::from(text.clone()),
                    font_size,
                    &[run(text.len(), *fg, *bold, *underline)],
                    Some(cw),
                );
                p.lines.push(Line {
                    origin: at(*col, row),
                    shaped,
                });
            }
            for (col, text, fg) in &r.wide {
                let shaped = ts.shape_line(
                    SharedString::from(text.clone()),
                    font_size,
                    &[run(text.len(), *fg, false, false)],
                    None,
                );
                // Centred over its two cells, so a fallback font's advance cannot shift it.
                let dx = ((cw * 2.0 - shaped.width) / 2.0).max(px(0.));
                let o = at(*col, row);
                p.lines.push(Line {
                    origin: point(o.x + dx, o.y),
                    shaped,
                });
            }
            for &(from, to, fg) in &r.underlines {
                let o = at(from, row);
                p.underlines.push((
                    point(o.x, o.y + underline_dy),
                    cw * (to - from) as f32,
                    hsla(fg),
                ));
            }
        }

        if let Some(cur) = &g.cursor {
            let b = cells(cur.col, cur.col + cur.cells, cur.row as usize);
            let color = hsla(cur.color);
            let t = px(CURSOR_THICKNESS);
            p.cursor.push(match cur.shape {
                CursorShape::Block => fill(b, color),
                CursorShape::Hollow => gpui::outline(b, color, BorderStyle::Solid),
                CursorShape::Bar => fill(Bounds::new(b.origin, size(t, b.size.height)), color),
                CursorShape::Underline => fill(
                    Bounds::new(
                        point(b.origin.x, b.origin.y + b.size.height - t),
                        size(b.size.width, t),
                    ),
                    color,
                ),
            });
            if cur.underline {
                p.cursor_underline = Some((
                    point(b.origin.x, b.origin.y + underline_dy),
                    b.size.width,
                    hsla(c.term_bg),
                ));
            }
            if let Some((text, fg, bold)) = &cur.glyph {
                let force = (cur.cells == 1).then_some(cw);
                let shaped = ts.shape_line(
                    SharedString::from(text.clone()),
                    font_size,
                    &[run(text.len(), *fg, *bold, false)],
                    force,
                );
                let dx = if cur.cells == 2 {
                    ((cw * 2.0 - shaped.width) / 2.0).max(px(0.))
                } else {
                    px(0.)
                };
                p.cursor_glyph = Some(Line {
                    origin: point(b.origin.x + dx, b.origin.y),
                    shaped,
                });
            }
        }

        if let Some((text, o)) = &g.preedit {
            let shaped = ts.shape_line(
                SharedString::from(text.clone()),
                font_size,
                &[run(text.len(), c.term_fg, false, false)],
                None,
            );
            let width = shaped.width.max(cw);
            let plate = fill(Bounds::new(*o, size(width, lh)), hsla(c.preedit_bg));
            let line = (point(o.x, o.y + underline_dy), width, hsla(c.term_fg));
            p.preedit = Some((plate, Line { origin: *o, shaped }, line));
        }

        if let Some((text, o)) = &g.exit {
            let shaped = ts.shape_line(
                SharedString::from(text.clone()),
                font_size,
                &[run(text.len(), c.dim, false, false)],
                None,
            );
            p.over.push(Line { origin: *o, shaped });
        }
        p
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _: &mut (),
        p: &mut Prepaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        // The platform input handler (text, IME) while this pane has the keyboard; none in
        // copy mode (F3), so no typed text or composition arrives then.
        let focus = gpui::Focusable::focus_handle(self.view.read(cx), cx);
        if !self.view.read(cx).in_copy_mode() {
            window.handle_input(
                &focus,
                TermInputHandler {
                    view: self.view.clone(),
                },
                cx,
            );
        }
        if focus.is_focused(window) {
            crate::ime_probe::register(&self.view, cx);
        }
        // A drag-select follows the pointer outside the pane (a div's move listener only
        // fires while its hitbox is hovered).
        if self.view.read(cx).dragging() {
            let view = self.view.clone();
            window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble {
                    view.update(cx, |v, cx| v.drag_move(ev, cx));
                }
            });
        }
        for hitbox in &p.link {
            window.set_cursor_style(CursorStyle::PointingHand, hitbox);
        }
        let lh = p.line_height;
        let underline = |window: &mut Window, (o, w, c): Underline| {
            window.paint_underline(
                o,
                w,
                &UnderlineStyle {
                    color: Some(c),
                    thickness: px(1.0),
                    wavy: false,
                },
            );
        };
        for q in p.under.drain(..) {
            window.paint_quad(q);
        }
        for l in &p.lines {
            let _ = l
                .shaped
                .paint(l.origin, lh, TextAlign::Left, None, window, cx);
        }
        for u in p.underlines.drain(..) {
            underline(window, u);
        }
        for q in p.cursor.drain(..) {
            window.paint_quad(q);
        }
        for q in p.outline.drain(..) {
            window.paint_quad(q);
        }
        if let Some(u) = p.cursor_underline.take() {
            underline(window, u);
        }
        if let Some(l) = &p.cursor_glyph {
            let _ = l
                .shaped
                .paint(l.origin, lh, TextAlign::Left, None, window, cx);
        }
        if let Some((plate, l, u)) = p.preedit.take() {
            window.paint_quad(plate);
            let _ = l
                .shaped
                .paint(l.origin, lh, TextAlign::Left, None, window, cx);
            underline(window, u);
        }
        for l in &p.over {
            let _ = l
                .shaped
                .paint(l.origin, lh, TextAlign::Left, None, window, cx);
        }
    }
}
