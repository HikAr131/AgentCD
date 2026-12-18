//! Draws the taskbar readout with Direct2D and DirectWrite into a premultiplied 32-bit bitmap and
//! hands it to a layered window. Lengths are in DIPs unless named `_px`.
use super::{Item, Model};
use crate::app::tray_render::Tone;
use windows::{
    core::{w, Result, HSTRING, PCWSTR},
    Win32::{
        Foundation::{COLORREF, HWND, POINT, RECT, SIZE},
        Graphics::{
            Direct2D::{
                Common::{
                    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_HOLLOW,
                    D2D1_FIGURE_END_OPEN, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_F,
                },
                D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1RenderTarget,
                ID2D1StrokeStyle, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL,
                D2D1_CAP_STYLE_FLAT, D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_SOLID,
                D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
                D2D1_FEATURE_LEVEL_DEFAULT, D2D1_LINE_JOIN_ROUND, D2D1_RENDER_TARGET_PROPERTIES,
                D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
                D2D1_STROKE_STYLE_PROPERTIES, D2D1_SWEEP_DIRECTION_CLOCKWISE,
                D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
            },
            DirectWrite::{
                DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout,
                DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_METRICS,
                DWRITE_WORD_WRAPPING_NO_WRAP,
            },
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::{
                CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
                SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
                BLENDFUNCTION, DIB_RGB_COLORS,
            },
        },
        UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA},
    },
};
use windows_numerics::Vector2;

const PAD: f32 = 6.0;
const RING: f32 = 14.0;
const STROKE: f32 = 2.0;
const RING_GAP: f32 = 5.0;
const VALUE_SIZE: f32 = 15.0;
const VALUE_GAP: f32 = 6.0;
const SMALL_SIZE: f32 = 11.0;
const SMALL_PITCH: f32 = 13.0;
const ITEM_GAP: f32 = 14.0;

#[derive(Clone, Copy)]
struct Rgba(f32, f32, f32, f32);

impl Rgba {
    fn d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F {
            r: self.0,
            g: self.1,
            b: self.2,
            a: self.3,
        }
    }
}

struct Palette {
    label: Rgba,
    secondary: Rgba,
    track: Rgba,
    accent: Rgba,
    warning: Rgba,
    hover: Rgba,
}

fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            label: Rgba(1.0, 1.0, 1.0, 1.0),
            secondary: Rgba(1.0, 1.0, 1.0, 0.64),
            track: Rgba(1.0, 1.0, 1.0, 0.25),
            accent: Rgba(142.0 / 255.0, 152.0 / 255.0, 1.0, 1.0),
            warning: Rgba(1.0, 179.0 / 255.0, 64.0 / 255.0, 1.0),
            hover: Rgba(1.0, 1.0, 1.0, 0.08),
        }
    } else {
        Palette {
            label: Rgba(0.0, 0.0, 0.0, 0.9),
            secondary: Rgba(0.0, 0.0, 0.0, 0.6),
            track: Rgba(0.0, 0.0, 0.0, 0.18),
            accent: Rgba(79.0 / 255.0, 91.0 / 255.0, 213.0 / 255.0, 1.0),
            warning: Rgba(194.0 / 255.0, 106.0 / 255.0, 0.0, 1.0),
            hover: Rgba(0.0, 0.0, 0.0, 0.06),
        }
    }
}

/// Where a line of text goes: left edge, top and height of its box (text is centred in it).
#[derive(Clone, Copy)]
struct Slot {
    x: f32,
    top: f32,
    height: f32,
}

/// One presentation: DPI scale, size in physical pixels, hover state, and whether to hand the
/// pixels back.
#[derive(Clone, Copy)]
pub struct Frame {
    pub scale: f32,
    pub width_px: i32,
    pub height_px: i32,
    pub hover: bool,
    pub keep: bool,
}

/// Measured cells of one item.
struct Cells {
    value: f32,
    small: f32,
}

impl Cells {
    fn width(&self) -> f32 {
        RING + RING_GAP + self.value + VALUE_GAP + self.small
    }
}

pub struct Renderer {
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    value: IDWriteTextFormat,
    small: IDWriteTextFormat,
    round: ID2D1StrokeStyle,
}

fn family(dwrite: &IDWriteFactory) -> HSTRING {
    // Windows 11 draws its taskbar with Segoe UI Variable; Windows 10 has Segoe UI.
    unsafe {
        let mut collection = None;
        if dwrite
            .GetSystemFontCollection(&mut collection, false)
            .is_ok()
        {
            if let Some(collection) = collection {
                let (mut index, mut exists) = (0u32, windows::core::BOOL(0));
                if collection
                    .FindFamilyName(w!("Segoe UI Variable Text"), &mut index, &mut exists)
                    .is_ok()
                    && exists.as_bool()
                {
                    return HSTRING::from("Segoe UI Variable Text");
                }
            }
        }
    }
    HSTRING::from("Segoe UI")
}

fn text_format(
    dwrite: &IDWriteFactory,
    family: &HSTRING,
    weight: DWRITE_FONT_WEIGHT,
    size: f32,
) -> Result<IDWriteTextFormat> {
    unsafe {
        let format = dwrite.CreateTextFormat(
            PCWSTR(family.as_ptr()),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("zh-cn"),
        )?;
        format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        Ok(format)
    }
}

impl Renderer {
    pub fn new() -> Result<Renderer> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let name = family(&dwrite);
            let value = text_format(&dwrite, &name, DWRITE_FONT_WEIGHT_SEMI_BOLD, VALUE_SIZE)?;
            let small = text_format(&dwrite, &name, DWRITE_FONT_WEIGHT_NORMAL, SMALL_SIZE)?;
            let round = d2d.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_FLAT,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 10.0,
                    dashStyle: D2D1_DASH_STYLE_SOLID,
                    dashOffset: 0.0,
                },
                None,
            )?;
            Ok(Renderer {
                d2d,
                dwrite,
                value,
                small,
                round,
            })
        }
    }

    fn layout(
        &self,
        text: &str,
        format: &IDWriteTextFormat,
        height: f32,
    ) -> Result<IDWriteTextLayout> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe { self.dwrite.CreateTextLayout(&wide, format, 4096.0, height) }
    }

    fn text_width(&self, text: &str, format: &IDWriteTextFormat) -> f32 {
        let Ok(layout) = self.layout(text, format, 64.0) else {
            return 0.0;
        };
        let mut metrics = DWRITE_TEXT_METRICS::default();
        unsafe {
            if layout.GetMetrics(&mut metrics).is_err() {
                return 0.0;
            }
        }
        metrics.widthIncludingTrailingWhitespace.ceil()
    }

    fn cells(&self, item: &Item) -> Cells {
        // Two-digit values set the minimum, so 39% → 8% does not shift the items after it.
        let value = self
            .text_width(&item.value, &self.value)
            .max(self.text_width("88%", &self.value));
        let small = self
            .text_width(&item.name, &self.small)
            .max(self.text_width(&item.reset, &self.small))
            .max(self.text_width("88m", &self.small));
        Cells { value, small }
    }

    /// Content length in DIPs.
    pub fn measure(&self, model: &Model) -> f32 {
        if model.items.is_empty() {
            return PAD * 2.0 + RING;
        }
        let items: f32 = model
            .items
            .iter()
            .map(|item| self.cells(item).width())
            .sum();
        PAD * 2.0 + items + ITEM_GAP * (model.items.len() as f32 - 1.0)
    }

    fn ring(
        &self,
        target: &ID2D1RenderTarget,
        center: Vector2,
        fraction: Option<f64>,
        color: Rgba,
        track: Rgba,
    ) -> Result<()> {
        unsafe {
            let radius = (RING - STROKE) / 2.0;
            let track_brush = target.CreateSolidColorBrush(&track.d2d(), None)?;
            let ellipse = D2D1_ELLIPSE {
                point: center,
                radiusX: radius,
                radiusY: radius,
            };
            target.DrawEllipse(&ellipse, &track_brush, STROKE, None);
            let Some(fraction) = fraction.map(|value| value.clamp(0.0, 1.0) as f32) else {
                return Ok(());
            };
            if fraction <= 0.0 {
                return Ok(());
            }
            let brush = target.CreateSolidColorBrush(&color.d2d(), None)?;
            if fraction >= 0.999 {
                target.DrawEllipse(&ellipse, &brush, STROKE, None);
                return Ok(());
            }
            let angle = fraction * std::f32::consts::TAU;
            let start = Vector2 {
                X: center.X,
                Y: center.Y - radius,
            };
            let end = Vector2 {
                X: center.X + radius * angle.sin(),
                Y: center.Y - radius * angle.cos(),
            };
            let geometry = self.d2d.CreatePathGeometry()?;
            let sink = geometry.Open()?;
            sink.BeginFigure(start, D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: end,
                size: D2D_SIZE_F {
                    width: radius,
                    height: radius,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if fraction > 0.5 {
                    D2D1_ARC_SIZE_LARGE
                } else {
                    D2D1_ARC_SIZE_SMALL
                },
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            target.DrawGeometry(&geometry, &brush, STROKE, &self.round);
        }
        Ok(())
    }

    fn text(
        &self,
        target: &ID2D1RenderTarget,
        text: &str,
        format: &IDWriteTextFormat,
        slot: Slot,
        color: Rgba,
    ) -> Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        unsafe {
            let layout = self.layout(text, format, slot.height)?;
            let brush = target.CreateSolidColorBrush(&color.d2d(), None)?;
            target.DrawTextLayout(
                Vector2 {
                    X: slot.x,
                    Y: slot.top,
                },
                &layout,
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
        }
        Ok(())
    }

    fn draw(
        &self,
        target: &ID2D1RenderTarget,
        model: &Model,
        width: f32,
        height: f32,
        hover: bool,
    ) -> Result<()> {
        let colors = palette(model.dark);
        unsafe {
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            target.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));
            // A barely visible fill keeps every pixel clickable: a layered window lets clicks on
            // fully transparent pixels fall through to the taskbar.
            let surface = if hover {
                colors.hover
            } else {
                Rgba(colors.label.0, colors.label.1, colors.label.2, 1.0 / 255.0)
            };
            let brush = target.CreateSolidColorBrush(&surface.d2d(), None)?;
            let inset = 2.0;
            target.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: 0.0,
                        top: inset,
                        right: width,
                        bottom: height - inset,
                    },
                    radiusX: 4.0,
                    radiusY: 4.0,
                },
                &brush,
            );
        }
        let middle = height / 2.0;
        let mut x = PAD;
        if model.items.is_empty() {
            return self.text(
                target,
                "—",
                &self.value,
                Slot {
                    x: (width - self.text_width("—", &self.value)) / 2.0,
                    top: 0.0,
                    height,
                },
                colors.secondary,
            );
        }
        for item in &model.items {
            let cells = self.cells(item);
            let ring_color = match item.tone {
                Tone::Low => colors.warning,
                _ => colors.accent,
            };
            self.ring(
                target,
                Vector2 {
                    X: x + RING / 2.0,
                    Y: middle,
                },
                item.fraction,
                ring_color,
                colors.track,
            )?;
            let value_x = x + RING + RING_GAP;
            let value_color = if item.fraction.is_none() {
                colors.secondary
            } else {
                colors.label
            };
            let value_slot = Slot {
                x: value_x,
                top: 0.0,
                height,
            };
            self.text(target, &item.value, &self.value, value_slot, value_color)?;
            let small_x = value_x + cells.value + VALUE_GAP;
            let name_slot = Slot {
                x: small_x,
                top: middle - SMALL_PITCH,
                height: SMALL_PITCH,
            };
            self.text(target, &item.name, &self.small, name_slot, colors.secondary)?;
            let reset_slot = Slot {
                x: small_x,
                top: middle,
                height: SMALL_PITCH,
            };
            self.text(
                target,
                &item.reset,
                &self.small,
                reset_slot,
                colors.secondary,
            )?;
            x += cells.width() + ITEM_GAP;
        }
        Ok(())
    }

    /// Renders `model` into the frame and presents it to the layered `hwnd`. Returns the
    /// premultiplied BGRA pixels when `frame.keep` is set (debug dumps).
    pub fn present(&self, hwnd: HWND, model: &Model, frame: Frame) -> Result<Option<Vec<u8>>> {
        let Frame {
            scale,
            width_px,
            height_px,
            hover,
            keep,
        } = frame;
        let (width_px, height_px) = (width_px.max(1), height_px.max(1));
        unsafe {
            let screen = GetDC(None);
            let memory = CreateCompatibleDC(Some(screen));
            ReleaseDC(None, screen);
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width_px,
                    biHeight: -height_px,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bitmap =
                match CreateDIBSection(Some(memory), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                    Ok(bitmap) => bitmap,
                    Err(error) => {
                        let _ = DeleteDC(memory);
                        return Err(error);
                    }
                };
            let previous = SelectObject(memory, bitmap.into());
            let result = (|| -> Result<Option<Vec<u8>>> {
                let target: ID2D1DCRenderTarget =
                    self.d2d
                        .CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                            pixelFormat: D2D1_PIXEL_FORMAT {
                                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                            },
                            dpiX: 96.0 * scale,
                            dpiY: 96.0 * scale,
                            usage: D2D1_RENDER_TARGET_USAGE_NONE,
                            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
                        })?;
                target.BindDC(
                    memory,
                    &RECT {
                        left: 0,
                        top: 0,
                        right: width_px,
                        bottom: height_px,
                    },
                )?;
                target.BeginDraw();
                let drawn = self.draw(
                    &target,
                    model,
                    width_px as f32 / scale,
                    height_px as f32 / scale,
                    hover,
                );
                target.EndDraw(None, None)?;
                drawn?;
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                UpdateLayeredWindow(
                    hwnd,
                    None,
                    None,
                    Some(&SIZE {
                        cx: width_px,
                        cy: height_px,
                    }),
                    Some(memory),
                    Some(&POINT { x: 0, y: 0 }),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                )?;
                Ok(keep.then(|| {
                    std::slice::from_raw_parts(
                        bits as *const u8,
                        (width_px * height_px * 4) as usize,
                    )
                    .to_vec()
                }))
            })();
            SelectObject(memory, previous);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(memory);
            result
        }
    }
}
