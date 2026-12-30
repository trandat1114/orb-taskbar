use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::geometry::Rect;
use crate::system::Monitor;

/// Keeps the orb inside the work area nearest to its center.
pub fn clamp_to_desktop(orb: Rect, monitors: &[Monitor]) -> Rect {
    Monitor::nearest(monitors, orb.center()).map_or(orb, |m| orb.clamp_into(m.work))
}

/// `edges` snaps to any nearby edge; `corners` only when two edges are near.
pub fn snap(orb: Rect, area: Rect, edges: bool, corners: bool, distance: i32) -> Rect {
    let near = |a: i32, b: i32| (a - b).abs() <= distance;
    let x = if near(orb.x, area.x) {
        Some(area.x)
    } else {
        near(orb.right(), area.right()).then(|| area.right() - orb.w)
    };
    let y = if near(orb.y, area.y) {
        Some(area.y)
    } else {
        near(orb.bottom(), area.bottom()).then(|| area.bottom() - orb.h)
    };
    match (x, y) {
        _ if edges => Rect {
            x: x.unwrap_or(orb.x),
            y: y.unwrap_or(orb.y),
            ..orb
        },
        (Some(x), Some(y)) if corners => Rect { x, y, ..orb },
        _ => orb,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Right,
    Left,
    Below,
    Above,
}

/// Opens beside the orb where there is room, otherwise below or above, never off screen.
pub fn place_panel(orb: Rect, size: (i32, i32), work: Rect, gap: i32) -> (Rect, Direction) {
    let (w, h) = (size.0.min(work.w), size.1.min(work.h));
    let right = work.right() - orb.right() - gap;
    let left = orb.x - work.x - gap;
    let below = work.bottom() - orb.bottom() - gap;
    let above = orb.y - work.y - gap;

    let side_y = if orb.y + h <= work.bottom() {
        orb.y
    } else {
        orb.bottom() - h
    };
    let stack_x = if orb.x + w <= work.right() {
        orb.x
    } else {
        orb.right() - w
    };

    let (x, y, direction) = if right >= w {
        (orb.right() + gap, side_y, Direction::Right)
    } else if left >= w {
        (orb.x - gap - w, side_y, Direction::Left)
    } else if below >= h {
        (stack_x, orb.bottom() + gap, Direction::Below)
    } else if above >= h {
        (stack_x, orb.y - gap - h, Direction::Above)
    } else if right >= left {
        (orb.right() + gap, side_y, Direction::Right)
    } else {
        (orb.x - gap - w, side_y, Direction::Left)
    };
    (Rect::new(x, y, w, h).clamp_into(work), direction)
}

/// One orb position per monitor, relative to that monitor's work area.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PositionBook {
    pub last_monitor: Option<String>,
    pub monitors: BTreeMap<String, (f64, f64)>,
}

impl PositionBook {
    pub fn record(&mut self, monitor: &Monitor, orb: Rect) {
        let ratio = |offset: i32, span: i32| {
            if span <= 0 {
                0.0
            } else {
                (f64::from(offset) / f64::from(span)).clamp(0.0, 1.0)
            }
        };
        let w = monitor.work;
        self.monitors.insert(
            monitor.id.clone(),
            (
                ratio(orb.x - w.x, w.w - orb.w),
                ratio(orb.y - w.y, w.h - orb.h),
            ),
        );
        self.last_monitor = Some(monitor.id.clone());
    }

    /// Last used monitor if connected, else any with a saved position, else the primary.
    pub fn choose<'a>(&self, monitors: &'a [Monitor]) -> Option<&'a Monitor> {
        monitors
            .iter()
            .find(|m| Some(&m.id) == self.last_monitor.as_ref())
            .or_else(|| {
                monitors
                    .iter()
                    .filter(|m| self.monitors.contains_key(&m.id))
                    .max_by_key(|m| m.primary)
            })
            .or_else(|| monitors.iter().find(|m| m.primary))
            .or_else(|| monitors.first())
    }

    /// Defaults to the middle of the right edge.
    pub fn resolve(&self, monitor: &Monitor, diameter: i32) -> Rect {
        let size = (diameter as f32 * monitor.scale).round() as i32;
        let (rx, ry) = self
            .monitors
            .get(&monitor.id)
            .copied()
            .unwrap_or((0.99, 0.5));
        let w = monitor.work;
        let at =
            |ratio: f64, span: i32| (ratio.clamp(0.0, 1.0) * f64::from(span.max(0))).round() as i32;
        Rect::new(
            w.x + at(rx, w.w - size),
            w.y + at(ry, w.h - size),
            size,
            size,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(id: &str, work: Rect, primary: bool, scale: f32) -> Monitor {
        Monitor {
            id: id.into(),
            bounds: work,
            work,
            primary,
            scale,
        }
    }

    fn primary() -> Monitor {
        monitor("A", Rect::new(0, 0, 1920, 1040), true, 1.0)
    }

    fn left() -> Monitor {
        monitor("B", Rect::new(-2560, -200, 2560, 1400), false, 1.5)
    }

    #[test]
    fn negative_coordinates_are_valid_positions() {
        let orb = Rect::new(-2000, -100, 48, 48);
        assert_eq!(clamp_to_desktop(orb, &[primary(), left()]), orb);
    }

    #[test]
    fn cannot_leave_the_desktop() {
        let all = [primary(), left()];
        for (from, to) in [
            ((5000, 500), (1872, 500)),
            ((900, 2000), (900, 992)),
            ((-9000, 0), (-2560, 0)),
        ] {
            assert_eq!(
                clamp_to_desktop(Rect::new(from.0, from.1, 48, 48), &all),
                Rect::new(to.0, to.1, 48, 48)
            );
        }
    }

    #[test]
    fn snapping_is_opt_in_and_corner_mode_needs_both_edges() {
        let area = primary().work;
        let near_left = Rect::new(10, 500, 48, 48);
        let near_corner = Rect::new(10, 12, 48, 48);
        assert_eq!(snap(near_left, area, false, false, 24), near_left);
        assert_eq!(snap(near_left, area, true, false, 24).x, 0);
        assert_eq!(snap(near_left, area, false, true, 24), near_left);
        assert_eq!(
            snap(near_corner, area, false, true, 24),
            Rect::new(0, 0, 48, 48)
        );
    }

    #[test]
    fn panel_opens_towards_free_space_and_stays_visible() {
        let work = primary().work;
        for (x, y, expected) in [
            (0, 0, Direction::Right),
            (1872, 992, Direction::Left),
            (1872, 0, Direction::Left),
            (0, 992, Direction::Right),
        ] {
            let (rect, direction) = place_panel(Rect::new(x, y, 48, 48), (380, 540), work, 8);
            assert_eq!(direction, expected);
            assert_eq!(rect, rect.clamp_into(work));
        }
    }

    #[test]
    fn panel_shrinks_to_a_tiny_work_area() {
        let work = Rect::new(0, 0, 300, 400);
        assert_eq!(
            place_panel(Rect::new(100, 100, 48, 48), (380, 540), work, 8).0,
            work
        );
    }

    #[test]
    fn each_monitor_keeps_its_own_position() {
        let (a, b) = (primary(), left());
        let mut book = PositionBook::default();
        let on_a = Rect::new(300, 200, 48, 48);
        let on_b = Rect::new(-1500, 900, 72, 72);
        book.record(&a, on_a);
        book.record(&b, on_b);

        let both = [a.clone(), b];
        assert_eq!(book.resolve(book.choose(&both).unwrap(), 48), on_b);
        let only_a = [a];
        assert_eq!(book.resolve(book.choose(&only_a).unwrap(), 48), on_a);
    }

    #[test]
    fn default_position_is_not_at_the_bottom() {
        let rect = PositionBook::default().resolve(&primary(), 48);
        assert!((500..=540).contains(&rect.center().y));
    }
}
