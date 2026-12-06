//! Framework-free 2D geometry with egui 0.38's semantics (`emath`), so layout code can move into
//! core unchanged. Methods are added only when moved code needs them, always matching egui.

use std::ops::{Add, Mul, Sub};

/// A position on screen, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pos2 {
    pub x: f32,
    pub y: f32,
}

/// A size or offset, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

/// An axis-aligned rectangle; `min` is the top-left corner, `max` the bottom-right.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub min: Pos2,
    pub max: Pos2,
}

pub const fn pos2(x: f32, y: f32) -> Pos2 {
    Pos2 { x, y }
}

pub const fn vec2(x: f32, y: f32) -> Vec2 {
    Vec2 { x, y }
}

impl Pos2 {
    pub const ZERO: Pos2 = pos2(0.0, 0.0);

    pub const fn new(x: f32, y: f32) -> Pos2 {
        pos2(x, y)
    }
}

impl Vec2 {
    pub const ZERO: Vec2 = vec2(0.0, 0.0);
}

impl Add<Vec2> for Pos2 {
    type Output = Pos2;
    fn add(self, v: Vec2) -> Pos2 {
        pos2(self.x + v.x, self.y + v.y)
    }
}

impl Sub<Vec2> for Pos2 {
    type Output = Pos2;
    fn sub(self, v: Vec2) -> Pos2 {
        pos2(self.x - v.x, self.y - v.y)
    }
}

impl Sub for Pos2 {
    type Output = Vec2;
    fn sub(self, other: Pos2) -> Vec2 {
        vec2(self.x - other.x, self.y - other.y)
    }
}

impl Mul<f32> for Vec2 {
    type Output = Vec2;
    fn mul(self, f: f32) -> Vec2 {
        vec2(self.x * f, self.y * f)
    }
}

impl Pos2 {
    fn min(self, other: Pos2) -> Pos2 {
        pos2(self.x.min(other.x), self.y.min(other.y))
    }

    fn max(self, other: Pos2) -> Pos2 {
        pos2(self.x.max(other.x), self.y.max(other.y))
    }

    fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

impl Rect {
    /// Inside-out (`min` at +∞, `max` at −∞): the identity for [`Rect::union`].
    pub const NOTHING: Rect = Rect {
        min: pos2(f32::INFINITY, f32::INFINITY),
        max: pos2(-f32::INFINITY, -f32::INFINITY),
    };

    pub const fn from_min_max(min: Pos2, max: Pos2) -> Rect {
        Rect { min, max }
    }

    pub fn from_min_size(min: Pos2, size: Vec2) -> Rect {
        Rect {
            min,
            max: min + size,
        }
    }

    /// Note: this can be negative.
    pub fn width(&self) -> f32 {
        self.max.x - self.min.x
    }

    /// Note: this can be negative.
    pub fn height(&self) -> f32 {
        self.max.y - self.min.y
    }

    pub fn size(&self) -> Vec2 {
        self.max - self.min
    }

    pub fn center(&self) -> Pos2 {
        pos2(
            (self.min.x + self.max.x) / 2.0,
            (self.min.y + self.max.y) / 2.0,
        )
    }

    pub fn left(&self) -> f32 {
        self.min.x
    }

    pub fn right(&self) -> f32 {
        self.max.x
    }

    pub fn top(&self) -> f32 {
        self.min.y
    }

    pub fn bottom(&self) -> f32 {
        self.max.y
    }

    /// Inclusive on all four edges.
    pub fn contains(&self, p: Pos2) -> bool {
        self.min.x <= p.x && p.x <= self.max.x && self.min.y <= p.y && p.y <= self.max.y
    }

    /// Shrink by this much in each direction, keeping the center.
    #[must_use]
    pub fn shrink(self, amnt: f32) -> Rect {
        let a = vec2(amnt, amnt);
        Rect::from_min_max(self.min + a, self.max - a)
    }

    /// Shrink by `amnt.x` on the left and right and `amnt.y` at the top and bottom.
    #[must_use]
    pub fn shrink2(self, amnt: Vec2) -> Rect {
        Rect::from_min_max(self.min + amnt, self.max - amnt)
    }

    /// Expand by this much in each direction, keeping the center.
    #[must_use]
    pub fn expand(self, amnt: f32) -> Rect {
        let a = vec2(amnt, amnt);
        Rect::from_min_max(self.min - a, self.max + a)
    }

    /// The smallest rectangle containing both.
    #[must_use]
    pub fn union(self, other: Rect) -> Rect {
        Rect {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }

    pub fn is_finite(&self) -> bool {
        self.min.is_finite() && self.max.is_finite()
    }

    /// `(min.x, max.x)`.
    pub fn x_range(&self) -> (f32, f32) {
        (self.min.x, self.max.x)
    }

    /// `(min.y, max.y)`.
    pub fn y_range(&self) -> (f32, f32) {
        (self.min.y, self.max.y)
    }

    /// Move by `amnt`, keeping the size (computed as egui does: `min + amnt`, then the size).
    #[must_use]
    pub fn translate(self, amnt: Vec2) -> Rect {
        Rect::from_min_size(self.min + amnt, self.size())
    }

    /// The overlap of both (inside-out when they do not overlap).
    #[must_use]
    pub fn intersect(self, other: Rect) -> Rect {
        Rect {
            min: self.min.max(other.min),
            max: self.max.min(other.max),
        }
    }

    /// Whether they overlap or touch.
    pub fn intersects(self, other: Rect) -> bool {
        self.min.x <= other.max.x
            && other.min.x <= self.max.x
            && self.min.y <= other.max.y
            && other.min.y <= self.max.y
    }

    /// Both corners of `other` inside (inclusive).
    pub fn contains_rect(&self, other: Rect) -> bool {
        self.contains(other.min) && self.contains(other.max)
    }

    /// Positive width and height.
    pub fn is_positive(&self) -> bool {
        self.min.x < self.max.x && self.min.y < self.max.y
    }

    /// `max` left of or above `min`.
    pub fn is_negative(&self) -> bool {
        self.max.x < self.min.x || self.max.y < self.min.y
    }

    /// Distance from the rect to `pos`: zero inside, infinite for a negative rect.
    pub fn distance_to_pos(&self, pos: Pos2) -> f32 {
        self.distance_sq_to_pos(pos).sqrt()
    }

    /// [`Rect::distance_to_pos`], squared.
    pub fn distance_sq_to_pos(&self, pos: Pos2) -> f32 {
        if self.is_negative() {
            return f32::INFINITY;
        }
        let dx = if self.min.x > pos.x {
            self.min.x - pos.x
        } else if pos.x > self.max.x {
            pos.x - self.max.x
        } else {
            0.0
        };
        let dy = if self.min.y > pos.y {
            self.min.y - pos.y
        } else if pos.y > self.max.y {
            pos.y - self.max.y
        } else {
            0.0
        };
        dx * dx + dy * dy
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_contains_is_inclusive() {
        let r = Rect::from_min_max(pos2(0.0, 0.0), pos2(10.0, 5.0));
        for p in [
            pos2(0.0, 0.0),
            pos2(10.0, 0.0),
            pos2(0.0, 5.0),
            pos2(10.0, 5.0),
            pos2(5.0, 0.0),
            pos2(5.0, 5.0),
            pos2(0.0, 2.5),
            pos2(10.0, 2.5),
        ] {
            assert!(r.contains(p), "{p:?}");
        }
        assert!(!r.contains(pos2(10.01, 5.0)));
    }

    #[test]
    fn nothing_is_empty_and_unions_to_other() {
        let r = Rect::from_min_max(pos2(1.0, 2.0), pos2(3.0, 4.0));
        assert_eq!(Rect::NOTHING.union(r), r);
        assert!(!Rect::NOTHING.is_finite());
    }

    #[test]
    fn shrink_and_size() {
        let r = Rect::from_min_size(pos2(1.0, 2.0), vec2(10.0, 6.0)).shrink(1.0);
        assert_eq!(r.min, pos2(2.0, 3.0));
        assert_eq!(r.size(), vec2(8.0, 4.0));
    }
}
