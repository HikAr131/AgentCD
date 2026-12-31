use super::Action;
use objc2::{runtime::AnyObject, AnyThread};
use objc2_app_kit::{
    NSImage, NSPasteboard, NSPasteboardTypePNG, NSSavePanel, NSSharingServicePicker, NSWindow,
};
use objc2_foundation::{MainThreadMarker, NSArray, NSData, NSRectEdge, NSString};

pub(super) fn run(
    window: &tauri::WebviewWindow,
    action: Action,
    name: &str,
    png: Vec<u8>,
) -> Result<bool, ()> {
    let mtm = MainThreadMarker::new().ok_or(())?;
    match action {
        Action::Save => {
            let panel = NSSavePanel::savePanel(mtm);
            panel.setNameFieldStringValue(&NSString::from_str(name));
            #[allow(deprecated)]
            panel.setAllowedFileTypes(Some(&NSArray::from_retained_slice(&[NSString::from_str(
                "png",
            )])));
            if panel.runModal() != 1 {
                return Ok(false);
            }
            let path = panel.URL().and_then(|url| url.to_file_path()).ok_or(())?;
            std::fs::write(path, png).map_err(|_| ())?;
        }
        Action::Copy => {
            let board = NSPasteboard::generalPasteboard();
            board.clearContents();
            if !board.setData_forType(Some(&NSData::with_bytes(&png)), unsafe {
                NSPasteboardTypePNG
            }) {
                return Err(());
            }
        }
        Action::Share => {
            let image =
                NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(&png)).ok_or(())?;
            let items = NSArray::<AnyObject>::from_slice(&[&image]);
            // The image is a shareable item and the webview's window lives for this main-thread call.
            let picker = unsafe {
                NSSharingServicePicker::initWithItems(NSSharingServicePicker::alloc(), &items)
            };
            let ptr = window.ns_window().map_err(|_| ())?;
            let view = unsafe { &*ptr.cast::<NSWindow>() }
                .contentView()
                .ok_or(())?;
            picker.showRelativeToRect_ofView_preferredEdge(view.bounds(), &view, NSRectEdge::MaxY);
        }
    }
    Ok(true)
}
