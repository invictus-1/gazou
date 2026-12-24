//! Dragging an image out of Gazou into another app (a chat, an email, a folder), as if it had
//! been dragged from File Explorer. Only copying is offered, so the original never moves.

use std::path::Path;
use tauri::{AppHandle, WebviewWindow};

#[tauri::command]
pub async fn drag_out(app: AppHandle, window: WebviewWindow, path: String) -> Result<bool, String> {
    crate::require_image(Path::new(&path))?;
    if !Path::new(&path).is_file() {
        return Err(crate::words::tr("That file is no longer there.").into());
    }
    #[cfg(windows)]
    {
        let hwnd = window.hwnd().map_err(|e| e.to_string())?.0 as isize;
        let (tx, rx) = std::sync::mpsc::channel();
        // Drag and drop runs its own loop on the window's thread until the mouse is released.
        app.run_on_main_thread(move || {
            let _ = tx.send(unsafe { drag(hwnd, &path) });
        })
        .map_err(|e| e.to_string())?;
        tauri::async_runtime::spawn_blocking(move || rx.recv().unwrap_or(Ok(false)))
            .await
            .map_err(|e| e.to_string())?
    }
    #[cfg(not(windows))]
    {
        let _ = (app, window);
        Ok(false)
    }
}

#[cfg(windows)]
unsafe fn drag(hwnd: isize, path: &str) -> Result<bool, String> {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::IDataObject;
    use windows::Win32::System::Ole::{DROPEFFECT_COPY, DROPEFFECT_NONE};
    use windows::Win32::UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName, SHDoDragDrop};

    let failed = |e: windows::core::Error| {
        crate::trouble::note(crate::problem_list::Problem::Drag, crate::problems::Detail::System(e.code().0));
        e.message().to_string()
    };
    let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None).map_err(failed)?;
    let data: IDataObject = item.BindToHandler(None, &BHID_DataObject).map_err(failed)?;
    // With no drop source given, the shell supplies one, including the usual drag picture.
    let effect = SHDoDragDrop(Some(HWND(hwnd as *mut _)), &data, None, DROPEFFECT_COPY).map_err(failed)?;
    Ok(effect != DROPEFFECT_NONE)
}
