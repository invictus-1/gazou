//! Is Gazou the default viewer? Reads Windows' per-user file type choices.
//!
//! Windows doesn't let apps make themselves the default; the user confirms it in Settings →
//! Default apps. Gazou Setup registers Gazou there (RegisteredApplications); this module only
//! reports the current state and opens that Settings page.

use serde::Serialize;
use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

const TYPES: &[(&str, &[&str])] = &[
    ("JPEG", &["jpg", "jpeg", "jfif", "jpe"]),
    ("PNG", &["png"]),
    ("GIF", &["gif"]),
    ("WebP", &["webp"]),
    ("AVIF", &["avif"]),
    ("BMP", &["bmp", "dib"]),
    ("TIFF", &["tif", "tiff"]),
    ("ICO", &["ico"]),
    ("SVG", &["svg"]),
];

#[derive(Serialize)]
pub struct TypeStatus {
    label: &'static str,
    exts: Vec<&'static str>,
    /// Gazou opens this type by default (judged by its main extension).
    gazou: bool,
}

#[derive(Serialize)]
pub struct DefaultStatus {
    /// Gazou Setup has registered Gazou with Windows, so it can be chosen in Default apps.
    registered: bool,
    types: Vec<TypeStatus>,
}

fn is_gazou(prog_id: &str) -> bool {
    prog_id.eq_ignore_ascii_case("Gazou.Image") || prog_id.eq_ignore_ascii_case(r"Applications\Gazou.exe")
}

/// The ProgId Windows uses for `.ext` for this user, if the user has chosen one.
fn user_choice(hkcu: &RegKey, ext: &str) -> Option<String> {
    let base = format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.{ext}");
    // Newer Windows 11 builds keep the choice in UserChoiceLatest; older ones in UserChoice.
    for key in ["UserChoiceLatest", "UserChoice"] {
        if let Ok(k) = hkcu.open_subkey(format!(r"{base}\{key}")) {
            if let Ok(v) = k.get_value::<String, _>("ProgId") {
                return Some(v);
            }
            if let Ok(v) = k.open_subkey("ProgId").and_then(|p| p.get_value::<String, _>("ProgId")) {
                return Some(v);
            }
        }
    }
    None
}

#[tauri::command]
pub fn default_status() -> DefaultStatus {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let registered = hkcu
        .open_subkey(r"Software\RegisteredApplications")
        .and_then(|k| k.get_value::<String, _>("Gazou"))
        .is_ok();
    let types = TYPES
        .iter()
        .map(|(label, exts)| TypeStatus { label, exts: exts.to_vec(), gazou: user_choice(&hkcu, exts[0]).map(|p| is_gazou(&p)).unwrap_or(false) })
        .collect();
    DefaultStatus { registered, types }
}

#[link(name = "shell32")]
extern "system" {
    fn ShellExecuteW(hwnd: *mut core::ffi::c_void, op: *const u16, file: *const u16, params: *const u16, dir: *const u16, show: i32) -> isize;
}

/// Opens a URI (like ms-settings:) the way Windows does when you click a link.
/// (Passing it to explorer.exe opens a File Explorer window on some Windows builds.)
fn shell_open(uri: &str) -> bool {
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (op, file) = (wide("open"), wide(uri));
    // SW_SHOWNORMAL = 1; values above 32 mean success.
    unsafe { ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), 1) > 32 }
}

/// Opens Settings → Default apps, on Gazou's own page when it is registered.
#[tauri::command]
pub fn open_default_apps() -> Result<(), String> {
    let page = default_status().registered && shell_open("ms-settings:defaultapps?registeredAppUser=Gazou");
    if page || shell_open("ms-settings:defaultapps") {
        Ok(())
    } else {
        crate::trouble::note(crate::problem_list::Problem::Shell, crate::problems::Detail::None);
        Err(crate::words::tr("Couldn't open Windows Settings. Open Settings → Apps → Default apps yourself.").into())
    }
}
