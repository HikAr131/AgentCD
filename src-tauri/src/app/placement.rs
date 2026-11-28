//! Where the panel opens next to the tray icon, and whether a saved position is still on screen.
//! Physical pixels throughout.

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
}

/// Opens above an icon in the lower half of the work area (Windows taskbar), below one in the
/// upper half (macOS menu bar, top taskbar); centred on the icon and kept inside the work area.
pub fn panel_origin(panel: (f64, f64), anchor: Rect, work: Rect, gap: f64) -> (f64, f64) {
    let (width, height) = panel;
    let anchor_center_x = anchor.x + anchor.width / 2.0;
    let anchor_center_y = anchor.y + anchor.height / 2.0;
    let mut x = anchor_center_x - width / 2.0;
    let below_middle = anchor_center_y > work.y + work.height / 2.0;
    let mut y = if below_middle {
        anchor.y.min(work.bottom()) - gap - height
    } else {
        anchor.bottom().max(work.y) + gap
    };
    // Icons inside a vertical taskbar sit beside the work area: open next to the bar instead.
    if anchor.x >= work.right() {
        x = work.right() - gap - width;
        y = anchor_center_y - height / 2.0;
    } else if anchor.right() <= work.x {
        x = work.x + gap;
        y = anchor_center_y - height / 2.0;
    }
    let x = x.clamp(work.x + gap, (work.right() - gap - width).max(work.x + gap));
    let y = y.clamp(
        work.y + gap,
        (work.bottom() - gap - height).max(work.y + gap),
    );
    (x.round(), y.round())
}

/// Bottom-right corner of the work area, used when no tray position is known.
pub fn corner_origin(size: (f64, f64), work: Rect, gap: f64) -> (f64, f64) {
    (
        (work.right() - gap - size.0).round(),
        (work.bottom() - gap - size.1).round(),
    )
}

/// Moves a window up or left just enough to keep it inside `work` (never past its top-left).
pub fn keep_inside(position: (f64, f64), size: (f64, f64), work: Rect) -> (f64, f64) {
    let x = position.0.min(work.right() - size.0).max(work.x);
    let y = position.1.min(work.bottom() - size.1).max(work.y);
    (x, y)
}

/// A saved window is usable when at least its top-left quarter is inside one of the work areas.
pub fn visible_on(position: (f64, f64), size: (f64, f64), works: &[Rect]) -> bool {
    let probe_x = position.0 + size.0.min(48.0) / 2.0;
    let probe_y = position.1 + size.1.min(48.0) / 2.0;
    works.iter().any(|work| work.contains(probe_x, probe_y))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: Rect = Rect {
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1032.0,
    };

    #[test]
    fn windows_taskbar_opens_above_the_icon() {
        let icon = Rect {
            x: 1700.0,
            y: 1040.0,
            width: 24.0,
            height: 32.0,
        };
        let (x, y) = panel_origin((360.0, 400.0), icon, WORK, 12.0);
        assert_eq!(y, 1032.0 - 12.0 - 400.0);
        assert_eq!(x, 1712.0 - 180.0);
    }

    #[test]
    fn icon_near_the_edge_keeps_the_panel_on_screen() {
        let icon = Rect {
            x: 1890.0,
            y: 1040.0,
            width: 24.0,
            height: 32.0,
        };
        let (x, _) = panel_origin((360.0, 400.0), icon, WORK, 12.0);
        assert_eq!(x, 1920.0 - 12.0 - 360.0);
    }

    #[test]
    fn menu_bar_opens_below_the_icon() {
        let work = Rect {
            x: 0.0,
            y: 50.0,
            width: 3024.0,
            height: 1914.0,
        };
        let icon = Rect {
            x: 2600.0,
            y: 0.0,
            width: 44.0,
            height: 48.0,
        };
        let (_, y) = panel_origin((720.0, 800.0), icon, work, 12.0);
        assert_eq!(y, 62.0);
    }

    #[test]
    fn right_vertical_taskbar_opens_to_the_left() {
        let work = Rect {
            x: 0.0,
            y: 0.0,
            width: 1860.0,
            height: 1080.0,
        };
        let icon = Rect {
            x: 1880.0,
            y: 500.0,
            width: 32.0,
            height: 32.0,
        };
        let (x, y) = panel_origin((360.0, 400.0), icon, work, 12.0);
        assert_eq!(x, 1860.0 - 12.0 - 360.0);
        assert_eq!(y, 516.0 - 200.0);
        let low_icon = Rect {
            x: 1880.0,
            y: 1000.0,
            width: 32.0,
            height: 32.0,
        };
        let (_, y) = panel_origin((360.0, 400.0), low_icon, work, 12.0);
        assert_eq!(y, 1080.0 - 12.0 - 400.0, "kept inside the work area");
    }

    #[test]
    fn growing_window_is_pulled_back_inside() {
        assert_eq!(
            keep_inside((1700.0, 940.0), (240.0, 110.0), WORK),
            (1680.0, 922.0)
        );
        assert_eq!(
            keep_inside((100.0, 100.0), (240.0, 110.0), WORK),
            (100.0, 100.0)
        );
        assert_eq!(
            keep_inside((100.0, 100.0), (4000.0, 110.0), WORK),
            (0.0, 100.0)
        );
    }

    #[test]
    fn saved_position_must_land_on_a_screen() {
        assert!(visible_on((100.0, 100.0), (200.0, 90.0), &[WORK]));
        assert!(!visible_on((4000.0, 100.0), (200.0, 90.0), &[WORK]));
        assert!(!visible_on((-300.0, 100.0), (200.0, 90.0), &[WORK]));
    }
}
