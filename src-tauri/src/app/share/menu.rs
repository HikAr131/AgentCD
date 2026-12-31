use crate::app::i18n::Lang;
use tauri::{
    image::Image,
    menu::{IconMenuItem, PredefinedMenuItem, Submenu},
    AppHandle, Wry,
};

pub const IDS: [&str; 5] = [
    "share-day",
    "share-week",
    "share-month",
    "share-year",
    "share-career",
];

pub fn build(app: &AppHandle, lang: Lang) -> tauri::Result<Submenu<Wry>> {
    let (title, labels) = match lang {
        Lang::ZhCn => ("分享战绩…", ["日报", "周报", "月报", "年报", "生涯纪录"]),
        Lang::En => (
            "Share Your Stats…",
            ["Daily", "Weekly", "Monthly", "Yearly", "Career"],
        ),
    };
    let strip = Image::from_bytes(include_bytes!("menu.png"))?;
    #[cfg(windows)]
    let [r, g, b, _] = unsafe {
        use windows::Win32::Graphics::Gdi::{GetSysColor, COLOR_MENUTEXT};
        GetSysColor(COLOR_MENUTEXT).to_le_bytes()
    };
    #[cfg(not(windows))]
    let [r, g, b] = [122; 3];
    let glyph = |index: usize| {
        let mut rgba = Vec::with_capacity(16 * 16 * 4);
        for row in strip.rgba().as_chunks::<384>().0 {
            for pixel in row[index * 64..][..64].as_chunks::<4>().0 {
                rgba.extend([r, g, b, pixel[3]]);
            }
        }
        Some(Image::new_owned(rgba, 16, 16))
    };
    let menu = Submenu::new_with_icon(app, title, true, glyph(0))?;
    for (index, id) in IDS.iter().enumerate() {
        if index == 4 {
            menu.append(&PredefinedMenuItem::separator(app)?)?;
        }
        menu.append(&IconMenuItem::with_id(
            app,
            *id,
            labels[index],
            true,
            glyph(index + 1),
            None::<&str>,
        )?)?;
    }
    Ok(menu)
}
