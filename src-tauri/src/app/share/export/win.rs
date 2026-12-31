use super::Action;
use std::{cell::RefCell, ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use windows::{
    core::{factory, w, Error, Interface, Result, HSTRING, PWSTR},
    ApplicationModel::DataTransfer::{
        Clipboard, DataPackage, DataRequestedEventArgs, DataTransferManager,
    },
    Foundation::TypedEventHandler,
    Storage::{
        IStorageItem, StorageFile, StreamedFileDataRequestedHandler,
        Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference},
    },
    Win32::{
        Foundation::HWND,
        UI::{Controls::Dialogs::*, Shell::IDataTransferManagerInterop},
    },
};

thread_local! {
    static LISTENER: RefCell<Option<(DataTransferManager, i64)>> = const { RefCell::new(None) };
}

fn save(hwnd: HWND, name: &str, png: &[u8]) -> Result<bool> {
    let mut path = vec![0u16; 32768];
    for (slot, c) in path.iter_mut().zip(name.encode_utf16()) {
        *slot = c;
    }
    let mut picker = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: w!("PNG (*.png)\0*.png\0"),
        lpstrDefExt: w!("png"),
        lpstrFile: PWSTR(path.as_mut_ptr()),
        nMaxFile: path.len() as u32,
        Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_DONTADDTORECENT,
        ..Default::default()
    };
    // The selected path is provided only by the native dialog.
    if !unsafe { GetSaveFileNameW(&mut picker) }.as_bool() {
        return if unsafe { CommDlgExtendedError() }.0 == 0 {
            Ok(false)
        } else {
            Err(Error::empty())
        };
    }
    let end = path.iter().position(|&c| c == 0).ok_or_else(Error::empty)?;
    let path = PathBuf::from(OsString::from_wide(&path[..end]));
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
    {
        return Err(Error::empty());
    }
    std::fs::write(path, png).map_err(|_| Error::empty())?;
    Ok(true)
}

fn bitmap(png: &[u8]) -> Result<RandomAccessStreamReference> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::new()?;
    writer.WriteBytes(png)?;
    stream.WriteAsync(&writer.DetachBuffer()?)?.get()?;
    stream.Seek(0)?;
    RandomAccessStreamReference::CreateFromStream(&stream)
}

pub(super) fn run(
    window: &tauri::WebviewWindow,
    action: Action,
    name: &str,
    png: Vec<u8>,
) -> Result<bool> {
    let hwnd = HWND(window.hwnd().map_err(|_| Error::empty())?.0);
    if matches!(action, Action::Save) {
        return save(hwnd, name, &png);
    }
    let image = bitmap(&png)?;
    if matches!(action, Action::Copy) {
        let data = DataPackage::new()?;
        data.SetBitmap(&image)?;
        data.SetData(&HSTRING::from("PNG"), &image)?;
        Clipboard::SetContent(&data)?;
        Clipboard::Flush()?;
        return Ok(true);
    }

    let interop = factory::<DataTransferManager, IDataTransferManagerInterop>()?;
    let manager: DataTransferManager = unsafe { interop.GetForWindow(hwnd) }?;
    LISTENER.with(|slot| {
        if let Some((old, token)) = slot.take() {
            let _ = old.RemoveDataRequested(token);
        }
    });
    let handler = StreamedFileDataRequestedHandler::new(move |request| {
        let stream = request.ok()?;
        let writer = DataWriter::new()?;
        writer.WriteBytes(&png)?;
        stream.WriteAsync(&writer.DetachBuffer()?)?.get()?;
        stream.Close()
    });
    let file =
        StorageFile::CreateStreamedFileAsync(&HSTRING::from(name), &handler, &image)?.get()?;
    let file = windows::core::AgileReference::new(&file)?;
    let token = manager.DataRequested(&TypedEventHandler::<
        DataTransferManager,
        DataRequestedEventArgs,
    >::new(move |_, args| {
        let data = args.ok()?.Request()?.Data()?;
        data.Properties()?.SetTitle(&HSTRING::from("AgentCD"))?;
        data.Properties()?.SetThumbnail(&image)?;
        data.SetBitmap(&image)?;
        let items: windows_collections::IIterable<IStorageItem> =
            vec![Some(file.resolve()?.cast()?)].into();
        data.SetStorageItemsReadOnly(&items)
    }))?;
    LISTENER.with(|slot| slot.replace(Some((manager, token))));
    unsafe { interop.ShowShareUIForWindow(hwnd) }?;
    Ok(true)
}
