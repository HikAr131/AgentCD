//! Work-area geometry. Positions and rectangles are physical, content dimensions are logical.
use serde::{Deserialize, Serialize};

pub type Pair = (f64, f64);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn right(&self) -> f64 {
        self.x + self.width
    }
    pub fn bottom(&self) -> f64 {
        self.y + self.height
    }
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    pub fn origin(self) -> Pair {
        (self.x, self.y)
    }
    pub fn size(self) -> Pair {
        (self.width, self.height)
    }
    pub fn near(self, (x, y): Pair, distance: f64) -> bool {
        x >= self.x - distance
            && x < self.right() + distance
            && y >= self.y - distance
            && y < self.bottom() + distance
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Display {
    pub bounds: Rect,
    pub work: Rect,
    pub scale: f64,
}

impl Display {
    pub fn pixels(self, logical: Pair) -> Pair {
        (
            (logical.0 * self.scale).round(),
            (logical.1 * self.scale).round(),
        )
    }

    pub fn fit(self, p: Pair, size: Pair) -> Rect {
        let work = self.work;
        Rect {
            x: p.0.round().min(work.right() - size.0).max(work.x),
            y: p.1.round().min(work.bottom() - size.1).max(work.y),
            width: size.0,
            height: size.1,
        }
    }

    /// A display seam belongs to the monitor under the pointer, not the one holding most pixels.
    pub fn nearest(displays: &[Display], point: Pair) -> Option<Self> {
        if let Some(display) = displays
            .iter()
            .find(|d| d.bounds.contains(point.0, point.1))
        {
            return Some(*display);
        }
        let distance = |area: Rect| {
            let dx = point.0 - point.0.clamp(area.x, area.right() - 1.);
            let dy = point.1 - point.1.clamp(area.y, area.bottom() - 1.);
            dx * dx + dy * dy
        };
        displays
            .iter()
            .copied()
            .min_by(|a, b| distance(a.bounds).total_cmp(&distance(b.bounds)))
    }

    /// Preserve at least the minimum size, and leave the title bar reachable on small screens.
    pub fn main_window(self, saved: Option<(Pair, Pair)>, default: Pair, min: Pair) -> Rect {
        let work = self.work;
        let gap = if saved.is_none() { 64.0 } else { 0.0 };
        let (w, h) = saved.map_or(default, |(_, s)| s);
        let size = self.pixels((
            w.min(work.width / self.scale - gap).max(min.0),
            h.min(work.height / self.scale - gap).max(min.1),
        ));
        let center = (
            work.x + (work.width - size.0) / 2.,
            work.y + (work.height - size.1) / 2.,
        );
        self.fit(saved.map_or(center, |(p, _)| p), size)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

impl Edge {
    fn vertical(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
    fn distance(self, rect: Rect, work: Rect) -> f64 {
        match self {
            Self::Left => rect.x - work.x,
            Self::Right => work.right() - rect.right(),
            Self::Top => rect.y - work.y,
            Self::Bottom => work.bottom() - rect.bottom(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Dock {
    pub edge: Edge,
    pub ratio: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Orb {
    pub x: f64,
    pub y: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dock: Option<Dock>,
}

impl Orb {
    pub fn free((x, y): Pair) -> Self {
        Self { x, y, dock: None }
    }
    pub fn origin(self) -> Pair {
        (self.x, self.y)
    }

    /// Only a completed drag can add an edge. Hysteresis applies to the previously held edge.
    pub fn release(screen: Display, logical: Pair, origin: Pair, old: Option<Edge>) -> Self {
        let work = screen.work;
        let rect = screen.fit(origin, screen.pixels(logical));
        let edge = old
            .filter(|e| e.distance(rect, work) <= 24. * screen.scale)
            .or_else(|| {
                [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom]
                    .into_iter()
                    .min_by(|a, b| a.distance(rect, work).total_cmp(&b.distance(rect, work)))
                    .filter(|e| e.distance(rect, work) <= 12. * screen.scale)
            });
        let dock = edge.map(|edge| {
            let (offset, span) = if edge.vertical() {
                (rect.y - work.y, work.height - rect.height)
            } else {
                (rect.x - work.x, work.width - rect.width)
            };
            Dock {
                edge,
                ratio: (offset / span.max(1.)).clamp(0., 1.),
            }
        });
        let mut orb = Self {
            dock,
            ..Self::free(rect.origin())
        };
        (orb.x, orb.y) = orb.rect(screen, logical, false).origin();
        orb
    }

    /// Both rectangles derive from the same logical measurements and the expanded anchor.
    pub fn rect(self, screen: Display, logical: Pair, collapsed: bool) -> Rect {
        let work = screen.work;
        let Some(Dock { edge, ratio }) = self.dock else {
            return screen.fit(self.origin(), screen.pixels(logical));
        };
        let size = if collapsed {
            if edge.vertical() {
                (16., 68.)
            } else {
                (68., 16.)
            }
        } else {
            logical
        };
        let (w, h) = screen.pixels(size);
        let (full_w, full_h) = screen.pixels(logical);
        let x = work.x + (work.width - full_w) * ratio + (full_w - w) / 2.;
        let y = work.y + (work.height - full_h) * ratio + (full_h - h) / 2.;
        let position = match edge {
            Edge::Left => (work.x, y),
            Edge::Right => (work.right() - w, y),
            Edge::Top => (x, work.y),
            Edge::Bottom => (x, work.bottom() - h),
        };
        screen.fit(position, (w, h))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SCREEN: Display = Display {
        bounds: Rect {
            x: -1920.,
            y: -1080.,
            width: 1920.,
            height: 1080.,
        },
        work: Rect {
            x: -1920.,
            y: -1080.,
            width: 1920.,
            height: 1040.,
        },
        scale: 1.25,
    };
    const SIZE: Pair = (233., 102.);

    #[test]
    fn all_edges_are_stable_after_one_hundred_cycles() {
        for (edge, origin) in [
            (Edge::Left, (-1910., -600.)),
            (Edge::Right, (-300., -600.)),
            (Edge::Top, (-1100., -1070.)),
            (Edge::Bottom, (-1100., -180.)),
        ] {
            let saved = Orb::release(SCREEN, SIZE, origin, None);
            assert_eq!(saved.dock.unwrap().edge, edge);
            for scale in [1., 1.25, 1.5, 2.] {
                let monitor = Display { scale, ..SCREEN };
                let full = saved.rect(monitor, SIZE, false);
                for _ in 0..100 {
                    let handle = saved.rect(monitor, SIZE, true);
                    assert_eq!(edge.distance(handle, monitor.work), 0.);
                    assert_eq!(edge.distance(full, monitor.work), 0.);
                    assert!(handle.width < full.width && handle.height < full.height);
                    assert!(
                        full.contains(handle.x + handle.width / 2., handle.y + handle.height / 2.)
                    );
                    assert_eq!(saved.rect(monitor, SIZE, false), full);
                }
            }
        }
    }

    #[test]
    fn snap_at_twelve_detach_beyond_twenty_four_logical_pixels() {
        let release = |px, edge| Orb::release(SCREEN, SIZE, (-1920. + px, -800.), edge).dock;
        assert!(release(15., None).is_some());
        assert!(release(16., None).is_none());
        assert!(release(30., Some(Edge::Left)).is_some());
        assert!(release(31., Some(Edge::Left)).is_none());
    }

    #[test]
    fn seams_work_areas_and_monitor_removal() {
        let lower = Display {
            bounds: Rect {
                x: -1920.,
                y: 0.,
                width: 1920.,
                height: 1080.,
            },
            work: Rect {
                x: -1920.,
                y: 0.,
                width: 1920.,
                height: 1050.,
            },
            scale: 1.5,
        };
        let right = Display {
            bounds: Rect {
                x: 0.,
                y: 0.,
                width: 1920.,
                height: 1080.,
            },
            work: Rect {
                x: 0.,
                y: 0.,
                width: 1920.,
                height: 1000.,
            },
            scale: 1.,
        };
        let screens = [SCREEN, lower, right];
        for (p, expected) in [
            ((-1., -1.), SCREEN),
            ((-1., 0.), lower),
            ((-0.2, 0.), lower),
            ((0., 0.), right),
        ] {
            let screen = Display::nearest(&screens, p).unwrap();
            assert_eq!(screen, expected);
            let rect = Orb::release(screen, SIZE, p, None).rect(screen, SIZE, false);
            assert!(rect.right() <= screen.work.right() && rect.bottom() <= screen.work.bottom());
        }
        let saved = Orb::free((-1600., -700.));
        let visible = Display::nearest(&[right], saved.origin()).unwrap();
        assert_eq!(saved.rect(visible, SIZE, false).origin(), (0., 0.));
    }

    #[test]
    fn first_window_shrinks_and_restores_in_logical_units() {
        let initial = (1200., 800.);
        let min = (960., 600.);
        let r = SCREEN.main_window(None, initial, min);
        assert_eq!(r.size(), (1500., 960.));
        assert_eq!(r.y, SCREEN.work.y + 40.);
        let restored = SCREEN.main_window(Some(((-2000., -2200.), (1000., 635.))), initial, min);
        assert_eq!(restored.origin(), SCREEN.work.origin());
        assert_eq!(restored.size(), (1250., 794.));
        let tiny = Display {
            scale: 2.0,
            ..SCREEN
        };
        let r = tiny.main_window(None, initial, min);
        assert_eq!(r.origin(), SCREEN.work.origin());
        assert_eq!(r.size(), (1920., 1200.));
    }
}
