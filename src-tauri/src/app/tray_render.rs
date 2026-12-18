//! Draws the tray icon: a quota ring (remaining share, clockwise from 12 o'clock) around the
//! logo's diamond core. Pure and allocation-light so it can run on every state change.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RingSpec {
    /// Remaining share 0..=1; `None` shows a dash instead of a quota.
    pub fraction: Option<f64>,
    pub arc: Rgba,
    pub track: Rgba,
    pub core: Rgba,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Normal,
    Low,
    Empty,
    Unknown,
}

/// Colours for a Windows taskbar (`dark_taskbar`) or a macOS template image (`template`).
pub fn palette(tone: Tone, dark_taskbar: bool, template: bool) -> (Rgba, Rgba, Rgba) {
    if template {
        let ink = Rgba(0, 0, 0, 255);
        let core = if tone == Tone::Unknown {
            Rgba(0, 0, 0, 128)
        } else {
            ink
        };
        return (ink, Rgba(0, 0, 0, 77), core);
    }
    let (fg, accent, warning) = if dark_taskbar {
        (
            Rgba(242, 242, 247, 255),
            Rgba(142, 152, 255, 255),
            Rgba(255, 179, 64, 255),
        )
    } else {
        (
            Rgba(58, 58, 60, 255),
            Rgba(79, 91, 213, 255),
            Rgba(194, 106, 0, 255),
        )
    };
    let arc = match tone {
        Tone::Low => warning,
        _ => accent,
    };
    let track = Rgba(fg.0, fg.1, fg.2, if dark_taskbar { 82 } else { 64 });
    let core = if tone == Tone::Unknown {
        Rgba(fg.0, fg.1, fg.2, 128)
    } else {
        fg
    };
    (arc, track, core)
}

fn blend(dst: &mut [f64; 4], src: Rgba, coverage: f64) {
    let alpha = f64::from(src.3) / 255.0 * coverage;
    if alpha <= 0.0 {
        return;
    }
    for (channel, value) in dst.iter_mut().take(3).zip([src.0, src.1, src.2]) {
        *channel = f64::from(value) * alpha + *channel * (1.0 - alpha);
    }
    dst[3] = alpha + dst[3] * (1.0 - alpha);
}

/// Returns `size * size * 4` straight-alpha RGBA bytes.
pub fn render(size: u32, spec: &RingSpec) -> Vec<u8> {
    const SAMPLES: u32 = 4;
    let s = f64::from(size);
    let center = s / 2.0;
    let outer = s * 0.455;
    let thickness = s * 0.115;
    let inner = outer - thickness;
    let mid = (outer + inner) / 2.0;
    let core = s * 0.17;
    let fraction = spec.fraction.filter(|f| (0.0..=1.0).contains(f));
    let tau = std::f64::consts::TAU;
    let cap = |angle: f64| (center + mid * angle.sin(), center - mid * angle.cos());
    let caps = fraction
        .filter(|f| *f > 0.0 && *f < 1.0)
        .map(|f| [cap(0.0), cap(f * tau)]);

    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let (mut arc_hits, mut track_hits, mut core_hits) = (0u32, 0u32, 0u32);
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let x = f64::from(px) + (f64::from(sx) + 0.5) / f64::from(SAMPLES);
                    let y = f64::from(py) + (f64::from(sy) + 0.5) / f64::from(SAMPLES);
                    let (dx, dy) = (x - center, y - center);
                    let distance = (dx * dx + dy * dy).sqrt();
                    let in_core = if fraction.is_none() {
                        dx.abs() <= s * 0.22 && dy.abs() <= (s * 0.052).max(1.0)
                    } else {
                        (dx.abs() + dy.abs()) <= core * std::f64::consts::SQRT_2
                    };
                    if in_core {
                        core_hits += 1;
                        continue;
                    }
                    let on_ring = distance >= inner && distance <= outer;
                    let angle = {
                        let a = dx.atan2(-dy);
                        if a < 0.0 {
                            a + tau
                        } else {
                            a
                        }
                    };
                    let on_arc = match fraction {
                        Some(f) if f >= 1.0 => on_ring,
                        Some(f) if f > 0.0 => {
                            (on_ring && angle <= f * tau)
                                || caps.is_some_and(|caps| {
                                    caps.iter().any(|(cx, cy)| {
                                        (x - cx).powi(2) + (y - cy).powi(2)
                                            <= (thickness / 2.0).powi(2)
                                    })
                                })
                        }
                        _ => false,
                    };
                    if on_arc {
                        arc_hits += 1;
                    } else if on_ring {
                        track_hits += 1;
                    }
                }
            }
            let total = f64::from(SAMPLES * SAMPLES);
            let mut pixel = [0.0f64; 4];
            blend(&mut pixel, spec.track, f64::from(track_hits) / total);
            blend(&mut pixel, spec.arc, f64::from(arc_hits) / total);
            blend(&mut pixel, spec.core, f64::from(core_hits) / total);
            let alpha = pixel[3];
            let channel = |value: f64| {
                if alpha > 0.0 {
                    (value / alpha).round().clamp(0.0, 255.0) as u8
                } else {
                    0
                }
            };
            out.extend_from_slice(&[
                channel(pixel[0]),
                channel(pixel[1]),
                channel(pixel[2]),
                (alpha * 255.0).round().clamp(0.0, 255.0) as u8,
            ]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(fraction: Option<f64>) -> RingSpec {
        let (arc, track, core) = palette(Tone::Normal, false, false);
        RingSpec {
            fraction,
            arc,
            track,
            core,
        }
    }

    /// Writes raw RGBA samples of every tone for a visual check:
    /// `AGENTCD_TRAY_DUMP=<folder> cargo test -p agentcd dump_samples -- --ignored`.
    #[test]
    #[ignore]
    fn dump_samples() {
        let Some(folder) = std::env::var_os("AGENTCD_TRAY_DUMP") else {
            return;
        };
        let folder = std::path::PathBuf::from(folder);
        for (name, tone, fraction) in [
            ("normal", Tone::Normal, Some(0.62)),
            ("low", Tone::Low, Some(0.12)),
            ("empty", Tone::Empty, Some(0.0)),
            ("unknown", Tone::Unknown, None),
        ] {
            for (theme, dark, template) in [
                ("light", false, false),
                ("dark", true, false),
                ("mac", false, true),
            ] {
                for size in [16, 24, 32] {
                    let (arc, track, core) = palette(tone, dark, template);
                    let bytes = render(
                        size,
                        &RingSpec {
                            fraction,
                            arc,
                            track,
                            core,
                        },
                    );
                    std::fs::write(folder.join(format!("{name}-{theme}-{size}.rgba")), bytes)
                        .unwrap();
                }
            }
        }
    }

    fn pixel(bytes: &[u8], size: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * size + x) * 4) as usize;
        [bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]
    }

    #[test]
    fn size_and_transparent_corners() {
        let bytes = render(32, &spec(Some(0.5)));
        assert_eq!(bytes.len(), 32 * 32 * 4);
        assert_eq!(pixel(&bytes, 32, 0, 0)[3], 0);
    }

    #[test]
    fn half_ring_colours_the_right_side_only() {
        let size = 64;
        let bytes = render(size, &spec(Some(0.5)));
        let ring_y = 32;
        let right = pixel(&bytes, size, 32 + 25, ring_y);
        let left = pixel(&bytes, size, 32 - 25, ring_y + 6);
        assert_eq!(right[3], 255, "arc is opaque on the right");
        assert!(right[2] > right[0], "arc uses the indigo accent");
        assert!(left[3] < 120, "track is faint on the left");
    }

    #[test]
    fn unknown_draws_no_arc() {
        let size = 64;
        let bytes = render(size, &spec(None));
        assert!(pixel(&bytes, size, 32 + 25, 32)[3] < 120);
        assert!(pixel(&bytes, size, 32, 32)[3] > 0);
        assert_eq!(pixel(&bytes, size, 32, 40)[3], 0, "dash, not a diamond");
        assert_eq!(bytes, render(size, &spec(Some(f64::NAN))));
    }

    #[test]
    fn full_ring_is_closed() {
        let size = 64;
        let bytes = render(size, &spec(Some(1.0)));
        for (x, y) in [(32, 5), (59, 32), (32, 59), (5, 32)] {
            assert_eq!(pixel(&bytes, size, x, y)[3], 255, "({x},{y})");
        }
    }
}
