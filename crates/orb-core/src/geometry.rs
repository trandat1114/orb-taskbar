//! Physical pixels in virtual-desktop coordinates (may be negative).

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Point {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(&self) -> i32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }

    pub fn center(&self) -> Point {
        Point::new(self.x + self.w / 2, self.y + self.h / 2)
    }

    pub fn distance_squared(&self, p: Point) -> i64 {
        let dx = (self.x - p.x).max(0).max(p.x - (self.right() - 1)) as i64;
        let dy = (self.y - p.y).max(0).max(p.y - (self.bottom() - 1)) as i64;
        dx * dx + dy * dy
    }

    /// Moves (never resizes) the rectangle inside `area`.
    pub fn clamp_into(self, area: Rect) -> Rect {
        Rect {
            x: self.x.clamp(area.x, area.x.max(area.right() - self.w)),
            y: self.y.clamp(area.y, area.y.max(area.bottom() - self.h)),
            ..self
        }
    }

    pub fn covers(&self, other: Rect) -> bool {
        self.x <= other.x
            && self.y <= other.y
            && self.right() >= other.right()
            && self.bottom() >= other.bottom()
    }
}
