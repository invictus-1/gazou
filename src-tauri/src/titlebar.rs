//! Windows' own title bar in the theme's colours. Windows 10 only knows light and dark.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use tauri::{Runtime, WebviewWindow};

/// 0xRRGGBB. The page sends its own before the window shows; until then, the window's
/// backgroundColor in tauri.conf.json.
static COLOR: AtomicU32 = AtomicU32::new(0x0c0d0f);

/// `color`: the theme's background, as #rrggbb or #rgb.
#[tauri::command]
pub fn set_title_bar<R: Runtime>(window: WebviewWindow<R>, color: String) {
    let Some(rgb) = parse(&color) else { return };
    COLOR.store(rgb, Relaxed);
    #[cfg(windows)]
    if let Ok(h) = window.hwnd() {
        unsafe { paint(h.0 as _) };
    }
    #[cfg(not(windows))]
    let _ = window;
}

fn parse(color: &str) -> Option<u32> {
    let hex = color.strip_prefix('#')?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(hex, 16).ok()?;
    match hex.len() {
        // The build shortens #000000 to #000.
        3 => Some((n >> 8) * 0x110000 + (n >> 4 & 15) * 0x1100 + (n & 15) * 0x11),
        6 => Some(n),
        _ => None,
    }
}

fn is_dark(rgb: u32) -> bool {
    let [_, r, g, b] = rgb.to_be_bytes().map(u32::from);
    r * 299 + g * 587 + b * 114 < 128_000
}

/// Call once at startup, before the window is shown.
#[cfg(windows)]
pub fn start<R: Runtime>(win: &WebviewWindow<R>) {
    if let Ok(h) = win.hwnd() {
        unsafe {
            paint(h.0 as _);
            windows_sys::Win32::UI::Shell::SetWindowSubclass(h.0 as _, Some(keep), 1, 0);
        }
    }
}
#[cfg(not(windows))]
pub fn start<R: Runtime>(_: &WebviewWindow<R>) {}

#[cfg(windows)]
unsafe fn paint(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE};
    let rgb = COLOR.load(Relaxed);
    let dark = is_dark(rgb) as u32;
    let bgr = rgb.swap_bytes() >> 8;
    DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, &dark as *const u32 as _, 4);
    DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR as u32, &bgr as *const u32 as _, 4);
}

/// Tauri goes back to Windows' light or dark bar on every settings change (a new wallpaper is
/// one), and only tells us when light or dark itself changed. So this paints it again each time.
/// Also keeps Alt from opening the window's hidden menu.
#[cfg(windows)]
unsafe extern "system" fn keep(hwnd: windows_sys::Win32::Foundation::HWND, msg: u32, w: usize, l: isize, _: usize, _: usize) -> isize {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SC_KEYMENU, WM_ENDSESSION, WM_SETTINGCHANGE, WM_SYSCOMMAND};
    // Windows signs out or shuts down, and ends Gazou without its usual way out.
    if msg == WM_ENDSESSION && w != 0 {
        crate::trouble::finish();
    }
    // Alt or F10 alone would open a menu nobody sees: the page then waits for it, and the next key is lost.
    // Alt+Space, which has the space with it, still opens the one to move the window with.
    if msg == WM_SYSCOMMAND && w & 0xFFF0 == SC_KEYMENU as usize && l == 0 {
        return 0;
    }
    let done = windows_sys::Win32::UI::Shell::DefSubclassProc(hwnd, msg, w, l);
    if msg == WM_SETTINGCHANGE {
        paint(hwnd);
    }
    done
}

#[cfg(test)]
mod tests {
    use super::{is_dark, parse};
    #[test]
    fn takes_only_a_colour() {
        assert_eq!(parse("#0c0d0f"), Some(0x0c0d0f));
        assert_eq!((parse("#000"), parse("#1af")), (Some(0), Some(0x11aaff)));
        for bad in ["", "#", "0c0d0f", "#ffff", "#+12345", "#123456789", "#0c0d0f0", "#ééé", "red"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        assert!(is_dark(0x0c0d0f) && is_dark(0x110c14) && !is_dark(0xececee) && !is_dark(0xefe9df));
    }
}
