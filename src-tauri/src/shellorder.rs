//! "Same as File Explorer" sorting.
//!
//! When a folder is open in a File Explorer window (as it is when you double-click a photo),
//! Gazou asks that window for its items in the order it shows them, so ← and → follow whatever
//! sort you picked there (name, date, size, rating…). Otherwise it sorts by name the way
//! Explorer does by default.

use std::cmp::Ordering;

/// File names in the order the first Explorer window showing `folder` lists them. Explorer
/// answers from its own window thread, so while it's busy (making thumbnails of a big folder just
/// opened) this can wait: after a second and a half, give up and let the caller sort by name.
#[cfg(windows)]
pub fn explorer_order(folder: &str) -> Option<Vec<String>> {
    let folder = folder.to_string();
    let (tx, rx) = std::sync::mpsc::channel();
    // Explorer's windows are reached through COM, which wants a single-threaded apartment.
    std::thread::spawn(move || {
        let _ = tx.send(unsafe { query(&folder) });
    });
    rx.recv_timeout(std::time::Duration::from_millis(1500)).ok().flatten()
}

#[cfg(windows)]
unsafe fn query(folder: &str) -> Option<Vec<String>> {
    use windows::core::Interface;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IServiceProvider, CLSCTX_ALL, COINIT_APARTMENTTHREADED};
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{
        IFolderView, IPersistFolder2, IShellBrowser, IShellFolder, IShellWindows, SHGetNameFromIDList, ShellWindows, StrRetToStrW, SHGDNF,
        SHGDN_FORPARSING, SHGDN_INFOLDER, SID_STopLevelBrowser, SIGDN_FILESYSPATH, SVGIO_ALLVIEW, SVGIO_FLAG_VIEWORDER, _SVGIO,
    };

    if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
        return None;
    }
    struct Uninit;
    impl Drop for Uninit {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }
    let _guard = Uninit;

    let want = norm(folder);
    let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
    let count = windows.Count().ok()?;
    for i in 0..count {
        let Ok(disp) = windows.Item(&VARIANT::from(i)) else { continue };
        let Ok(sp) = disp.cast::<IServiceProvider>() else { continue };
        let Ok(browser) = sp.QueryService::<IShellBrowser>(&SID_STopLevelBrowser) else { continue };
        let Ok(view) = browser.QueryActiveShellView() else { continue };
        let Ok(fv) = view.cast::<IFolderView>() else { continue };
        let Ok(pf) = fv.GetFolder::<IPersistFolder2>() else { continue };
        let Ok(pidl) = pf.GetCurFolder() else { continue };
        let here = SHGetNameFromIDList(pidl, SIGDN_FILESYSPATH).ok().and_then(|p| {
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as *const _));
            s
        });
        CoTaskMemFree(Some(pidl as *const _));
        if here.map(|h| norm(&h)) != Some(want.clone()) {
            continue;
        }
        // Names are read from the item IDs here, through this process's own view of the folder:
        // asking Explorer's folder would be one round trip to Explorer per file.
        let local = local_folder(folder);
        let remote;
        let sf = match &local {
            Some(f) => f,
            None => {
                let Ok(f) = fv.GetFolder::<IShellFolder>() else { continue };
                remote = f;
                &remote
            }
        };
        let Ok(items) = fv.Items::<windows::Win32::UI::Shell::IEnumIDList>(_SVGIO(SVGIO_ALLVIEW.0 | SVGIO_FLAG_VIEWORDER.0)) else { continue };
        let mut names = Vec::new();
        // In batches: each Next is a round trip to Explorer.
        let mut batch = [std::ptr::null_mut::<ITEMIDLIST>(); 256];
        loop {
            let mut fetched = 0u32;
            let hr = items.Next(&mut batch, Some(&mut fetched));
            for &child in &batch[..fetched as usize] {
                let mut sr = Default::default();
                if sf.GetDisplayNameOf(child, SHGDNF(SHGDN_INFOLDER.0 | SHGDN_FORPARSING.0), &mut sr).is_ok() {
                    let mut p = windows::core::PWSTR::null();
                    if StrRetToStrW(&mut sr, Some(child), &mut p).is_ok() && !p.is_null() {
                        if let Ok(s) = p.to_string() {
                            names.push(s);
                        }
                        CoTaskMemFree(Some(p.0 as *const _));
                    }
                }
                CoTaskMemFree(Some(child as *const _));
            }
            if hr.is_err() || hr != windows::core::HRESULT(0) || fetched == 0 {
                break;
            }
        }
        return Some(names);
    }
    None
}

/// The folder at `path`, bound in this process.
#[cfg(windows)]
unsafe fn local_folder(path: &str) -> Option<windows::Win32::UI::Shell::IShellFolder> {
    use windows::core::HSTRING;
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{SHBindToObject, SHParseDisplayName, IShellFolder};
    let mut pidl = std::ptr::null_mut();
    SHParseDisplayName(&HSTRING::from(path), None, &mut pidl, 0, None).ok()?;
    let folder: windows::core::Result<IShellFolder> = SHBindToObject(None, pidl, None);
    CoTaskMemFree(Some(pidl as *const _));
    folder.ok()
}

#[cfg(not(windows))]
pub fn explorer_order(_folder: &str) -> Option<Vec<String>> {
    None
}

fn norm(p: &str) -> String {
    p.trim_end_matches(['\\', '/']).replace('/', "\\").to_lowercase()
}

/// Compares names the way File Explorer does (numbers by value, case ignored).
#[cfg(windows)]
pub fn explorer_cmp(a: &str, b: &str) -> Ordering {
    use windows::core::HSTRING;
    use windows::Win32::UI::Shell::StrCmpLogicalW;
    let (a, b) = (HSTRING::from(a), HSTRING::from(b));
    unsafe { StrCmpLogicalW(&a, &b) }.cmp(&0)
}

#[cfg(not(windows))]
pub fn explorer_cmp(a: &str, b: &str) -> Ordering {
    natord::compare_ignore_case(a, b)
}
