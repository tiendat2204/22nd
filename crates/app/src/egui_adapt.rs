//! egui glue for `twenty2nd_core`: geometry conversions and a [`Waker`] over an `egui::Context`.
//! Extension traits, not `From` impls: both sides are foreign types here (orphan rule).

use eframe::egui;
use twenty2nd_core::geom;
use twenty2nd_core::waker::Waker;

/// Core → egui.
#[allow(
    dead_code,
    reason = "geometry callers arrive as layout code moves into core"
)]
pub trait ToEgui {
    type Out;
    fn to_egui(self) -> Self::Out;
}

/// egui → core.
#[allow(
    dead_code,
    reason = "geometry callers arrive as layout code moves into core"
)]
pub trait ToCore {
    type Out;
    fn to_core(self) -> Self::Out;
}

impl ToEgui for geom::Pos2 {
    type Out = egui::Pos2;
    fn to_egui(self) -> egui::Pos2 {
        egui::pos2(self.x, self.y)
    }
}

impl ToEgui for geom::Vec2 {
    type Out = egui::Vec2;
    fn to_egui(self) -> egui::Vec2 {
        egui::vec2(self.x, self.y)
    }
}

impl ToEgui for geom::Rect {
    type Out = egui::Rect;
    fn to_egui(self) -> egui::Rect {
        egui::Rect::from_min_max(self.min.to_egui(), self.max.to_egui())
    }
}

impl ToCore for egui::Pos2 {
    type Out = geom::Pos2;
    fn to_core(self) -> geom::Pos2 {
        geom::pos2(self.x, self.y)
    }
}

impl ToCore for egui::Vec2 {
    type Out = geom::Vec2;
    fn to_core(self) -> geom::Vec2 {
        geom::vec2(self.x, self.y)
    }
}

impl ToCore for egui::Rect {
    type Out = geom::Rect;
    fn to_core(self) -> geom::Rect {
        geom::Rect::from_min_max(self.min.to_core(), self.max.to_core())
    }
}

/// A waker that requests a repaint of `ctx` (what `Jobs` did with its context before).
pub fn waker(ctx: &egui::Context) -> Waker {
    let ctx = ctx.clone();
    Waker::new(move || ctx.request_repaint())
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_core::geom::{self, pos2, vec2};

    fn rects() -> [geom::Rect; 5] {
        [
            geom::Rect::from_min_max(pos2(0.0, 0.0), pos2(10.0, 5.0)),
            geom::Rect::from_min_size(pos2(-3.5, 2.25), vec2(7.0, 0.5)),
            geom::Rect::from_min_max(pos2(4.0, 4.0), pos2(4.0, 4.0)),
            geom::Rect::from_min_max(pos2(100.0, -20.0), pos2(1280.5, 800.25)),
            // Inside-out (negative size).
            geom::Rect::from_min_max(pos2(6.0, 3.0), pos2(2.0, -1.0)),
        ]
    }

    fn points() -> [geom::Pos2; 5] {
        [
            pos2(0.0, 0.0),
            pos2(10.0, 5.0),
            pos2(10.01, 5.0),
            pos2(4.0, 4.0),
            pos2(-1.0, 2.5),
        ]
    }

    #[test]
    fn geom_round_trips_through_egui() {
        for r in rects() {
            assert_eq!(r.to_egui().to_core(), r);
        }
        assert_eq!(geom::Rect::NOTHING.to_egui().to_core(), geom::Rect::NOTHING);
        for p in points() {
            assert_eq!(p.to_egui().to_core(), p);
        }
        let v = vec2(-1.5, 3.25);
        assert_eq!(v.to_egui().to_core(), v);
        assert_eq!(geom::Vec2::ZERO.to_egui(), egui::Vec2::ZERO);
    }

    #[test]
    fn geom_semantics_match_egui() {
        let rs = rects();
        let ps = points();
        for (i, r) in rs.iter().enumerate() {
            let e = r.to_egui();
            assert_eq!(r.center().to_egui(), e.center(), "center {r:?}");
            assert_eq!(r.shrink(1.0).to_egui(), e.shrink(1.0), "shrink {r:?}");
            assert_eq!(r.expand(2.5).to_egui(), e.expand(2.5), "expand {r:?}");
            assert_eq!(r.size().to_egui(), e.size(), "size {r:?}");
            let other = rs[(i + 1) % rs.len()];
            assert_eq!(
                r.union(other).to_egui(),
                e.union(other.to_egui()),
                "union {r:?}"
            );
            assert_eq!(
                geom::Rect::NOTHING.union(*r).to_egui(),
                egui::Rect::NOTHING.union(e),
                "union with NOTHING {r:?}"
            );
            for p in ps {
                assert_eq!(r.contains(p), e.contains(p.to_egui()), "{r:?} {p:?}");
            }
        }
    }

    #[test]
    fn egui_waker_requests_repaint() {
        let ctx = egui::Context::default();
        // Settle the start-up frames, so the wake below is the only request outstanding.
        for _ in 0..5 {
            if !ctx.has_requested_repaint() {
                break;
            }
            ctx.run_ui(egui::RawInput::default(), |_| {})
                .textures_delta
                .clear();
        }
        assert!(!ctx.has_requested_repaint());
        waker(&ctx).wake();
        assert!(ctx.has_requested_repaint());
    }
}
