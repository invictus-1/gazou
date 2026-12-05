//! "Same as File Explorer" sorting.
//!
//! When a folder is open in a File Explorer window (as it is when you double-click a photo),
//! Gazou asks that window for its items in the order it shows them, so ← and → follow whatever
//! sort you picked there (name, date, size, rating…). Otherwise it sorts by name the way
//! Explorer does by default.

use std::cmp::Ordering;

/// File names in the order the first Explorer window showing `folder` lists them.
#[cfg(windows)]
pub fn explorer_order(folder: &str) -> Option<Vec<String>> {
    let folder = folder.to_string();
    // Explorer's windows are reached through COM, which wants a single-threaded apartment.
    std::thread::spawn(move || unsafe { query(&folder) }).join().ok().flatten()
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
        let Ok(sf) = fv.GetFolder::<IShellFolder>() else { continue };
        let Ok(items) = fv.Items::<windows::Win32::UI::Shell::IEnumIDList>(_SVGIO(SVGIO_ALLVIEW.0 | SVGIO_FLAG_VIEWORDER.0)) else { continue };
        let mut names = Vec::new();
        loop {
            let mut child = [std::ptr::null_mut::<ITEMIDLIST>()];
            let mut fetched = 0u32;
            if items.Next(&mut child, Some(&mut fetched)).is_err() || fetched == 0 {
                break;
            }
            let mut sr = Default::default();
            if sf.GetDisplayNameOf(child[0], SHGDNF(SHGDN_INFOLDER.0 | SHGDN_FORPARSING.0), &mut sr).is_ok() {
                let mut p = windows::core::PWSTR::null();
                if StrRetToStrW(&mut sr, Some(child[0]), &mut p).is_ok() && !p.is_null() {
                    if let Ok(s) = p.to_string() {
                        names.push(s);
                    }
                    CoTaskMemFree(Some(p.0 as *const _));
                }
            }
            CoTaskMemFree(Some(child[0] as *const _));
        }
        return Some(names);
    }
    None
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
