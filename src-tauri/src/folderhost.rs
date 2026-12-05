//! Serves images straight from WebView2's own file loader.
//!
//! Tauri's asset protocol hands every file to the webview through Rust, which costs about
//! 100 ms for a 12 MB photo. WebView2 can instead map a host name to a folder and read files
//! itself, in a fraction of that. A mapping only applies to pages loaded after it is made, so the
//! window starts on an empty page of Gazou's own (public/blank.html; not about:blank, which would
//! give Tauri's asset protocol the wrong origin for CORS): `start` maps each local drive
//! (drive-c.gazou.example → C:\) and then loads the app. Files on network drives and shares keep using the asset protocol.
//!
//! WebView2 lets any page in this webview read the mapped drives, so the webview must only ever
//! show Gazou itself: `allowed_navigation` (a navigation guard in lib.rs) refuses everything else,
//! and the CSP forbids frames and objects.

use std::sync::Mutex;
use tauri::{Manager, Runtime, WebviewWindow};

/// The drive letters (lower case) mapped at startup.
#[derive(Default)]
pub struct Mapped(Mutex<Vec<char>>);

fn host(drive: char) -> String {
    format!("drive-{drive}.gazou.example")
}

/// Maps the local drives, then loads the app in `win` (which was created on blank.html).
pub fn start<R: Runtime>(win: &WebviewWindow<R>) {
    let url = if tauri::is_dev() {
        win.config().build.dev_url.as_ref().map(|u| u.to_string()).unwrap_or_else(|| "http://localhost:1420/".into())
    } else {
        "http://tauri.localhost/".to_string()
    };
    #[cfg(windows)]
    {
        use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2_3, COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW};
        use windows_core::{Interface, HSTRING};
        let drives = local_drives();
        let app = win.app_handle().clone();
        let target = url.clone();
        let sent = win.with_webview(move |w| unsafe {
            let Ok(core) = w.controller().CoreWebView2() else { return };
            if let Ok(c3) = core.cast::<ICoreWebView2_3>() {
                let mut ok = Vec::new();
                for d in drives {
                    let root = HSTRING::from(format!("{}:\\", d.to_ascii_uppercase()));
                    if c3.SetVirtualHostNameToFolderMapping(&HSTRING::from(host(d)), &root, COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW).is_ok() {
                        ok.push(d);
                    }
                }
                if let Some(m) = app.try_state::<Mapped>() {
                    if let Ok(mut m) = m.0.lock() {
                        *m = ok;
                    }
                }
            }
            let _ = core.Navigate(&HSTRING::from(target.as_str()));
        });
        if sent.is_ok() {
            return;
        }
    }
    if let Ok(u) = url.parse() {
        let _ = win.navigate(u);
    }
}

/// Local drives with a letter (fixed, removable, optical, RAM disk), lower case. Not network
/// drives.
#[cfg(windows)]
fn local_drives() -> Vec<char> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    const REMOVABLE: u32 = 2;
    const FIXED: u32 = 3;
    const CDROM: u32 = 5;
    const RAMDISK: u32 = 6;
    let bits = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| bits & (1 << i) != 0)
        .map(|i| (b'a' + i) as char)
        .filter(|d| {
            let root: Vec<u16> = format!("{}:\\", d.to_ascii_uppercase()).encode_utf16().chain(Some(0)).collect();
            matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, REMOVABLE | FIXED | CDROM | RAMDISK)
        })
        .collect()
}

/// The only pages the webview may show: Gazou itself.
pub fn allowed_navigation(url: &tauri::Url) -> bool {
    match url.scheme() {
        "about" => url.path() == "blank",
        "http" | "https" => {
            let host = url.host_str().unwrap_or("");
            host == "tauri.localhost" || (tauri::is_dev() && matches!(host, "localhost" | "127.0.0.1"))
        }
        "tauri" => true,
        _ => false,
    }
}

/// The URL `dir`'s files are served under (ending in /), if its drive is mapped.
pub fn base_for<R: Runtime>(app: &tauri::AppHandle<R>, dir: &str) -> Option<String> {
    let mut chars = dir.chars();
    let (d, colon) = (chars.next()?.to_ascii_lowercase(), chars.next()?);
    if colon != ':' || !app.try_state::<Mapped>()?.0.lock().ok()?.contains(&d) {
        return None;
    }
    let rest = dir[2..].trim_start_matches(['\\', '/']);
    let mut url = format!("https://{}/", host(d));
    for seg in rest.split(['\\', '/']).filter(|s| !s.is_empty()) {
        url.push_str(&encode(seg));
        url.push('/');
    }
    Some(url)
}

/// Percent-encodes a path segment the way JavaScript's encodeURIComponent does.
fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::encode;
    #[test]
    fn encodes_like_encode_uri_component() {
        assert_eq!(encode("My Photos #1 (été)"), "My%20Photos%20%231%20(%C3%A9t%C3%A9)");
        assert_eq!(encode("a+b&c=d%"), "a%2Bb%26c%3Dd%25");
    }
}
