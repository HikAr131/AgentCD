//! Where the widget sits on a horizontal taskbar (physical pixels), after agent-speed's
//! "Position on the taskbar": its trailing edge one gap before the notification area, as tall as
//! the notification area, clear of other programs' windows on the taskbar, and never past a
//! quarter of the taskbar's length from its start.
use crate::app::placement::Rect;

/// `None` when there is no room, or the taskbar is vertical (not supported yet).
pub fn widget_rect(
    bar: Rect,
    tray: Option<Rect>,
    length: f64,
    gap: f64,
    scale: f64,
    occupied: &[Rect],
) -> Option<Rect> {
    if bar.height > bar.width || length <= 0.0 {
        return None;
    }
    let tray = tray
        .filter(|tray| {
            tray.width > 0.0 && tray.x >= bar.x - 1.0 && tray.right() <= bar.right() + 1.0
        })
        .unwrap_or_else(|| {
            let width = (220.0 * scale).round();
            Rect {
                x: bar.right() - width,
                y: bar.y,
                width,
                height: bar.height,
            }
        });
    let (top, height) = if tray.height > 0.0 && tray.height < bar.height {
        (tray.y, tray.height)
    } else {
        (bar.y, bar.height)
    };
    let limit = bar.x + bar.width / 4.0;
    // Neighbours: visible windows of other programs that cross the taskbar and are not overlays.
    let neighbours: Vec<&Rect> = occupied
        .iter()
        .filter(|rect| {
            rect.bottom() > bar.y
                && rect.y < bar.bottom()
                && rect.width <= bar.width / 2.0
                && rect.width > 0.0
        })
        .collect();
    let mut end = tray.x - gap;
    for _ in 0..=neighbours.len() {
        let start = end - length;
        let blocker = neighbours
            .iter()
            .filter(|rect| rect.x < end + gap && rect.right() > start - gap)
            .map(|rect| rect.x)
            .reduce(f64::min);
        match blocker {
            Some(x) => end = x - gap,
            None => break,
        }
    }
    let start = (end - length).round();
    if start < limit {
        return None;
    }
    Some(Rect {
        x: start,
        y: top.round(),
        width: length.round(),
        height: height.round(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BAR: Rect = Rect {
        x: 0.0,
        y: 1032.0,
        width: 1920.0,
        height: 48.0,
    };
    const TRAY: Rect = Rect {
        x: 1700.0,
        y: 1032.0,
        width: 220.0,
        height: 48.0,
    };

    #[test]
    fn sits_one_gap_before_the_notification_area() {
        let rect = widget_rect(BAR, Some(TRAY), 200.0, 4.0, 1.0, &[]).unwrap();
        assert_eq!(
            (rect.x, rect.right(), rect.y, rect.height),
            (1496.0, 1696.0, 1032.0, 48.0)
        );
    }

    #[test]
    fn steps_past_other_programs_windows() {
        let traffic = Rect {
            x: 1600.0,
            y: 1036.0,
            width: 90.0,
            height: 40.0,
        };
        let rect = widget_rect(BAR, Some(TRAY), 200.0, 4.0, 1.0, &[traffic]).unwrap();
        assert_eq!(rect.right(), 1596.0);
        let overlay = Rect {
            x: 0.0,
            y: 1032.0,
            width: 1500.0,
            height: 48.0,
        };
        assert_eq!(
            widget_rect(BAR, Some(TRAY), 200.0, 4.0, 1.0, &[overlay])
                .unwrap()
                .right(),
            1696.0
        );
    }

    #[test]
    fn no_room_or_vertical_taskbar_means_hidden() {
        assert!(widget_rect(BAR, Some(TRAY), 1300.0, 4.0, 1.0, &[]).is_none());
        let vertical = Rect {
            x: 0.0,
            y: 0.0,
            width: 60.0,
            height: 1080.0,
        };
        assert!(widget_rect(vertical, None, 100.0, 4.0, 1.0, &[]).is_none());
    }

    #[test]
    fn without_a_notification_area_it_estimates_one() {
        let rect = widget_rect(BAR, None, 100.0, 6.0, 1.5, &[]).unwrap();
        assert_eq!(rect.right(), 1920.0 - 330.0 - 6.0);
    }
}
