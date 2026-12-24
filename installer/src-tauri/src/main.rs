//! Gazou Setup: an animated per-user installer and uninstaller.
//!
//! The release build of Gazou is embedded in this exe. Installing copies it to
//! %LOCALAPPDATA%\Programs\Gazou, registers it for image files (so it shows in
//! "Open with" and in Settings → Default apps), adds shortcuts and an entry in
//! Settings → Apps. No administrator rights are needed. The same exe, copied
//! next to Gazou as "Uninstall Gazou.exe", removes everything again.
//!
//! `--silent` installs (or, with `--uninstall`, removes) without showing anything, for package
//! managers such as winget. The exit code is 0 on success.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod alt;
mod forget;
mod webview2;
/// Gazou's own, here with the texts in this folder's `lang`.
#[path = "../../../src-tauri/src/words.rs"]
mod words;
#[cfg(test)]
#[path = "../../../src-tauri/src/words_list.rs"]
mod words_list;

use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindowBuilder};
use winreg::enums::*;
use words::{fill, key, tr};
use winreg::{RegKey, RegValue};

static PAYLOAD: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../src-tauri/target/release/gazou.exe"));

const VERSION: &str = env!("CARGO_PKG_VERSION");
const APP: &str = "Gazou";
const EXE: &str = "Gazou.exe";
const UNINSTALLER: &str = "Uninstall Gazou.exe";
const PROGID: &str = "Gazou.Image";
const CAPABILITIES: &str = r"Software\Gazou\Capabilities";
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Gazou";
const IDENTIFIER: &str = "app.gazou.viewer";
const EXTS: &[&str] = &[
    "jpg", "jpeg", "jfif", "jpe", "png", "gif", "webp", "avif", "bmp", "dib", "ico", "tif", "tiff", "svg", "heic", "heif", "cr2", "cr3", "nef", "arw",
    "dng", "orf", "rw2", "raf",
];

const DETACHED_PROCESS: u32 = 0x0000_0008;

#[link(name = "shell32")]
extern "system" {
    fn SHChangeNotify(event: i32, flags: u32, a: *const core::ffi::c_void, b: *const core::ffi::c_void);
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
/// Tells Explorer that file associations changed, so icons and "Open with" refresh.
fn notify_shell() {
    const SHCNE_ASSOCCHANGED: i32 = 0x0800_0000;
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, 0, std::ptr::null(), std::ptr::null()) };
}

fn install_dir() -> PathBuf {
    dirs::data_local_dir().unwrap_or_default().join("Programs").join(APP)
}
fn start_menu_link() -> PathBuf {
    dirs::data_dir().unwrap_or_default().join(r"Microsoft\Windows\Start Menu\Programs").join("Gazou.lnk")
}
fn desktop_link() -> Option<PathBuf> {
    dirs::desktop_dir().map(|d| d.join("Gazou.lnk"))
}

/// Gazou's own licence and those of everything built into it.
const LICENCES: &str = concat!(include_str!("../../../ADDITIONAL-TERMS.md"), "\n\n", include_str!("../../../LICENSE"), "\n\n", include_str!("../../../licenses/libraries.txt"));

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Install,
    /// Started by Gazou's "Install update": waits for Gazou to close, installs, reopens it.
    Update,
    Uninstall,
}

struct AppState {
    mode: Mode,
    /// Set after a successful uninstall: the folder to remove once this exe has exited.
    cleanup: Mutex<Option<PathBuf>>,
}

#[derive(Serialize)]
struct Info {
    mode: &'static str,
    version: &'static str,
    dir: String,
    /// Version already installed, if any (an upgrade or reinstall).
    installed: Option<String>,
    size_mb: f32,
    /// Whether a desktop shortcut exists now (an update keeps it as it is).
    desktop_link: bool,
}

#[derive(Deserialize)]
struct InstallOpts {
    desktop: bool,
    /// Wait (up to ~15 s) for a running Gazou to close instead of failing at once.
    #[serde(default)]
    wait: bool,
}

#[derive(Deserialize)]
struct UninstallOpts {
    purge: bool,
}

#[derive(Serialize, Clone)]
struct Progress {
    step: u8,
    /// 0..1 within the step.
    pct: f32,
}

fn installed_version() -> Option<String> {
    let k = RegKey::predef(HKEY_CURRENT_USER).open_subkey(UNINSTALL_KEY).ok()?;
    k.get_value::<String, _>("DisplayVersion").ok()
}

#[tauri::command]
fn info(state: State<AppState>) -> Info {
    Info {
        mode: match state.mode {
            Mode::Install => "install",
            Mode::Update => "update",
            Mode::Uninstall => "uninstall",
        },
        version: VERSION,
        dir: install_dir().display().to_string(),
        installed: installed_version(),
        size_mb: PAYLOAD.len() as f32 / 1_048_576.0,
        desktop_link: desktop_link().map(|p| p.exists()).unwrap_or(false),
    }
}

/// True when Gazou is running from `exe` (Windows will not let a running exe be opened for writing).
fn in_use(exe: &Path) -> bool {
    exe.exists()
        && matches!(OpenOptions::new().write(true).open(exe), Err(e) if e.raw_os_error() == Some(32) || e.kind() == ErrorKind::PermissionDenied)
}

/// `what` has a place `{e}` for what Windows says.
fn err<E: std::fmt::Display>(what: &'static str) -> impl FnOnce(E) -> String {
    move |e| fill(what, &[("e", &e)])
}

#[tauri::command]
async fn install(app: AppHandle, opts: InstallOpts) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || do_install(&app, opts)).await.map_err(|e| e.to_string())?
}

fn do_install(app: &AppHandle, opts: InstallOpts) -> Result<(), String> {
    let emit = |step: u8, pct: f32| {
        let _ = app.emit("progress", Progress { step, pct });
    };
    let dir = install_dir();
    let exe = dir.join(EXE);

    if !forget::no_links(&exe) || !forget::no_links(&start_menu_link()) {
        return Err(tr("The program or shortcut folder is missing or leads through a link.").into());
    }
    // 0: prepare
    emit(0, 0.0);
    let mut tries = if opts.wait { 30 } else { 0 };
    while in_use(&exe) {
        if tries == 0 {
            return Err("in_use".into());
        }
        tries -= 1;
        std::thread::sleep(Duration::from_millis(500));
    }
    fs::create_dir_all(&dir).map_err(err(key("Couldn't create the install folder: {e}")))?;
    emit(0, 1.0);

    // 1: copy Gazou (to a temp name first, so a failed copy never leaves a broken exe)
    let tmp = dir.join(format!("Gazou-{}.exe.partial", std::process::id()));
    write_whole(&tmp, |f| {
        let chunk = 512 * 1024;
        let total = PAYLOAD.len();
        for (i, part) in PAYLOAD.chunks(chunk).enumerate() {
            f.write_all(part)?;
            emit(1, (((i + 1) * chunk).min(total)) as f32 / total as f32);
        }
        Ok(())
    })
    .map_err(err(key("Couldn't write Gazou: {e}")))?;
    if let Err(e) = fs::rename(&tmp, &exe) {
        let _ = fs::remove_file(&tmp);
        return Err(if e.raw_os_error() == Some(32) || e.kind() == ErrorKind::PermissionDenied { "in_use".into() } else { fill("Couldn't replace Gazou: {e}", &[("e", &e)]) });
    }
    // The uninstaller is this very exe, run with --uninstall.
    if let Ok(me) = std::env::current_exe() {
        let target = dir.join(UNINSTALLER);
        if me != target {
            write_sibling(&target, &fs::read(me).map_err(err(key("Couldn't read the uninstaller: {e}")))?)
                .map_err(err(key("Couldn't add the uninstaller: {e}")))?;
        }
    }

    let _ = write_sibling(&dir.join("Licences.txt"), LICENCES.as_bytes());

    // 2: register for image files and in Settings → Apps
    emit(2, 0.0);
    register(&dir, &exe).map_err(err(key("Couldn't register image types: {e}")))?;
    emit(2, 1.0);

    // 3: shortcuts
    emit(3, 0.0);
    make_link(&exe, &start_menu_link())?;
    if let Some(d) = desktop_link().filter(|d| forget::no_links(d)) {
        if opts.desktop {
            make_link(&exe, &d)?;
        } else {
            let _ = fs::remove_file(d); // an earlier install may have added one
        }
    }
    emit(3, 1.0);

    // 4: tell Explorer
    notify_shell();
    emit(4, 1.0);
    Ok(())
}

/// Makes a new file, which goes again if it can't be written whole (the drive is full, for example).
fn write_whole(path: &Path, write: impl FnOnce(&mut fs::File) -> std::io::Result<()>) -> std::io::Result<()> {
    let mut file = fs::File::create_new(path)?;
    let done = write(&mut file).and_then(|()| file.sync_all());
    drop(file);
    done.inspect_err(|_| drop(fs::remove_file(path)))
}

// Never truncate an existing link or hard link to write the new contents.
fn write_sibling(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let part = path.with_extension(format!("{}.partial", std::process::id()));
    write_whole(&part, |f| f.write_all(bytes))?;
    fs::rename(&part, path).inspect_err(|_| drop(fs::remove_file(&part)))
}

#[test]
fn a_failed_copy_leaves_no_partial_file() {
    let dir = std::env::temp_dir().join(format!("gazou-setup-copy-test-{}", std::process::id()));
    fs::create_dir_all(dir.join("Licences.txt")).unwrap(); // a folder in the file's place: the last step fails
    let full = write_whole(&dir.join("Gazou-1.exe.partial"), |f| f.write_all(b"half").and(Err(ErrorKind::StorageFull.into())));
    let failed = write_sibling(&dir.join("Licences.txt"), b"x").is_err();
    // Someone else's file of that name is left alone.
    fs::write(dir.join("theirs"), "x").unwrap();
    let theirs = write_whole(&dir.join("theirs"), |_| Ok(())).is_err() && dir.join("theirs").exists();
    let mut left: Vec<_> = fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
    left.sort();
    let _ = fs::remove_dir_all(&dir);
    assert!(full.is_err() && failed && theirs);
    assert_eq!(left, ["Licences.txt", "theirs"]);
}

fn make_link(exe: &Path, at: &Path) -> Result<(), String> {
    if let Some(p) = at.parent() {
        let _ = fs::create_dir_all(p);
    }
    let mut link = mslnk::ShellLink::new(exe).map_err(|e| fill("Couldn't create a shortcut: {e}", &[("e", &format!("{e:?}"))]))?;
    link.set_working_dir(exe.parent().map(|p| p.display().to_string()));
    link.set_name(Some(tr("A fast, quiet image viewer").into()));
    let staging = at.with_extension(format!("{}.partial", std::process::id()));
    fs::create_dir(&staging).map_err(err(key("Couldn't prepare a shortcut: {e}")))?;
    let part = staging.join("Gazou.lnk");
    let made = link.create_lnk(&part).map_err(|e| fill("Couldn't create a shortcut: {e}", &[("e", &format!("{e:?}"))]))
        .and_then(|()| fs::rename(&part, at).map_err(err(key("Couldn't replace a shortcut: {e}"))));
    // Done or not, the staging folder goes (on the Desktop it would show).
    if made.is_err() { let _ = fs::remove_file(&part); }
    let _ = fs::remove_dir(&staging);
    made
}

#[test]
fn a_failed_shortcut_leaves_no_partial_folder() {
    let dir = std::env::temp_dir().join(format!("gazou-setup-link-test-{}", std::process::id()));
    let at = dir.join("Gazou.lnk");
    fs::create_dir_all(&at).unwrap(); // a folder in the shortcut's place: the last step fails
    let failed = make_link(&std::env::current_exe().unwrap(), &at).is_err();
    let left: Vec<_> = fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
    let _ = fs::remove_dir_all(&dir);
    assert!(failed);
    assert_eq!(left, ["Gazou.lnk"], "only what was there before");
}

fn register(dir: &Path, exe: &Path) -> std::io::Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let exe_s = exe.display().to_string();
    let open = format!("\"{exe_s}\" \"%1\"");
    let icon = format!("\"{exe_s}\",0");

    // A ProgID that image types can point at.
    let (p, _) = hkcu.create_subkey(format!(r"Software\Classes\{PROGID}"))?;
    p.set_value("", &tr("Image||the kind of file, as File Explorer shows it"))?;
    p.create_subkey("DefaultIcon")?.0.set_value("", &icon)?;
    p.create_subkey(r"shell\open")?.0.set_value("FriendlyAppName", &APP)?;
    p.create_subkey(r"shell\open\command")?.0.set_value("", &open)?;

    // The application itself, for "Open with".
    let (a, _) = hkcu.create_subkey(r"Software\Classes\Applications\Gazou.exe")?;
    a.set_value("FriendlyAppName", &APP)?;
    a.create_subkey("DefaultIcon")?.0.set_value("", &icon)?;
    a.create_subkey(r"shell\open\command")?.0.set_value("", &open)?;
    let (types, _) = a.create_subkey("SupportedTypes")?;

    // Capabilities, so Gazou is listed in Settings → Default apps.
    let (cap, _) = hkcu.create_subkey(CAPABILITIES)?;
    cap.set_value("ApplicationName", &APP)?;
    cap.set_value("ApplicationDescription", &tr("A fast, quiet image viewer"))?;
    cap.set_value("ApplicationIcon", &icon)?;
    let (assoc, _) = cap.create_subkey("FileAssociations")?;
    hkcu.create_subkey(r"Software\RegisteredApplications")?.0.set_value(APP, &CAPABILITIES)?;

    let none = RegValue { vtype: REG_NONE, bytes: vec![] };
    for ext in EXTS {
        let dot = format!(".{ext}");
        types.set_value(&dot, &"")?;
        assoc.set_value(&dot, &PROGID)?;
        hkcu.create_subkey(format!(r"Software\Classes\{dot}\OpenWithProgids"))?.0.set_raw_value(PROGID, &none)?;
    }

    // Settings → Apps → Installed apps.
    let (u, _) = hkcu.create_subkey(UNINSTALL_KEY)?;
    u.set_value("DisplayName", &APP)?;
    u.set_value("DisplayVersion", &VERSION)?;
    u.set_value("Publisher", &APP)?;
    u.set_value("DisplayIcon", &exe_s)?;
    u.set_value("InstallLocation", &dir.display().to_string())?;
    u.set_value("UninstallString", &format!("\"{}\" --uninstall", dir.join(UNINSTALLER).display()))?;
    u.set_value("QuietUninstallString", &format!("\"{}\" --uninstall --silent", dir.join(UNINSTALLER).display()))?;
    u.set_value("EstimatedSize", &((PAYLOAD.len() * 2 / 1024) as u32))?;
    u.set_value("NoModify", &1u32)?;
    u.set_value("NoRepair", &1u32)?;
    Ok(())
}

#[tauri::command]
async fn uninstall(app: AppHandle, opts: UninstallOpts) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || do_uninstall(&app, opts)).await.map_err(|e| e.to_string())?
}

/// The answer is what had to stay, to say at the end, or nothing.
fn do_uninstall(app: &AppHandle, opts: UninstallOpts) -> Result<String, String> {
    let data: Vec<PathBuf> = [dirs::data_local_dir(), dirs::data_dir()].into_iter().flatten().map(|base| base.join(IDENTIFIER)).collect();
    if data.len() != 2 || !removal_root(&install_dir()) || data.iter().any(|d| !removal_root(&d.join("Problems")) || !removal_root(&d.join("Problem notes"))) {
        return Err(tr("The program or data folder is linked or unreadable. Nothing was removed.").into());
    }
    let emit = |step: u8, pct: f32| {
        let _ = app.emit("progress", Progress { step, pct });
    };
    let dir = install_dir();
    let exe = dir.join(EXE);

    emit(0, 0.0);
    // Before anything is gone: what stays behind a link would have no uninstaller any more.
    let admin = forget::raised();
    if !forget::no_links(&exe) || !forget::no_links(&start_menu_link()) {
        return Err(tr("The program or shortcut folder could not be checked or leads through a link. Nothing was removed.").into());
    }
    if in_use(&exe) {
        return Err("in_use".into());
    }
    emit(0, 1.0);

    // 1: shortcuts
    let _ = fs::remove_file(start_menu_link());
    if let Some(d) = desktop_link().filter(|d| forget::no_links(d)) {
        let _ = fs::remove_file(d);
    }
    emit(1, 1.0);

    // 2: registry
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let _ = hkcu.delete_subkey_all(format!(r"Software\Classes\{PROGID}"));
    let _ = hkcu.delete_subkey_all(r"Software\Classes\Applications\Gazou.exe");
    let _ = hkcu.delete_subkey_all(r"Software\Gazou");
    if let Ok(k) = hkcu.open_subkey_with_flags(r"Software\RegisteredApplications", KEY_SET_VALUE) {
        let _ = k.delete_value(APP);
    }
    for ext in EXTS {
        if let Ok(k) = hkcu.open_subkey_with_flags(format!(r"Software\Classes\.{ext}\OpenWithProgids"), KEY_SET_VALUE) {
            let _ = k.delete_value(PROGID);
        }
    }
    let _ = hkcu.delete_subkey_all(UNINSTALL_KEY);
    notify_shell();
    emit(2, 1.0);

    // 3: files
    fs::remove_file(&exe).or_else(|e| if e.kind() == ErrorKind::NotFound { Ok(()) } else { Err(e) }).map_err(err(key("Couldn't remove Gazou: {e}")))?;
    emit(3, 0.5);
    // The list of problems always goes. Settings, thumbnail cache and WebView data only if asked to.
    let left = forget::forget(&data, opts.purge, admin);
    // This exe may be running from the install folder: remove the folder after we exit.
    if let Some(state) = app.try_state::<AppState>() {
        *state.cleanup.lock().unwrap() = Some(dir);
    }
    emit(3, 1.0);
    emit(4, 1.0);
    Ok(left)
}

#[tauri::command]
fn launch() -> Result<(), String> {
    forget::quietly(|| Command::new(install_dir().join(EXE)).current_dir(install_dir()).creation_flags(DETACHED_PROCESS).spawn())
        .map(|_| ())
        .map_err(|e| fill("Couldn't start Gazou: {e}", &[("e", &e)]))
}

/// Opens Gazou's page in Settings → Default apps, where it can be made the default viewer.
#[tauri::command]
fn open_default_apps() -> Result<(), String> {
    if shell_open("ms-settings:defaultapps?registeredAppUser=Gazou") || shell_open("ms-settings:defaultapps") {
        Ok(())
    } else {
        Err(tr("Couldn't open Windows Settings.").into())
    }
}

#[tauri::command]
fn quit(app: AppHandle, state: State<AppState>) {
    step_aside(&state);
    app.exit(0);
}

fn step_aside(state: &AppState) {
    if let Some(dir) = state.cleanup.lock().unwrap().take() {
        // The second one for a Temp on another drive.
        let local = dirs::data_local_dir().map(|d| d.join("Temp"));
        leave(&dir, &[Some(std::env::temp_dir()), local].into_iter().flatten().collect::<Vec<_>>());
    }
}

/// A running exe can't be deleted, but it can be moved, on the same drive. Then the install folder goes.
fn leave(dir: &Path, temps: &[PathBuf]) {
    if !forget::no_links(&dir.join(UNINSTALLER)) { return; }
    // Seikatsu's cleaning knows files with this name.
    let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let name = format!("gazou-uninstalled-{}{time}.tmp", std::process::id());
    let _ = temps.iter().any(|t| fs::rename(dir.join(UNINSTALLER), t.join(&name)).is_ok());
    let _ = fs::remove_file(dir.join("Licences.txt"));
    // Only an empty folder can go. A photo or a third-party file stays put.
    let _ = fs::remove_dir(dir);
}

#[test]
fn the_uninstaller_leaves_one_file_in_temp() {
    let root = std::env::temp_dir().join(format!("gazou-setup-leave-test-{}", std::process::id()));
    let (dir, temp) = (root.join("Gazou"), root.join("Temp"));
    let fill = || {
        for d in [&dir, &temp] { fs::create_dir_all(d).unwrap(); }
        for f in [UNINSTALLER, "Licences.txt"] { fs::write(dir.join(f), "x").unwrap(); }
    };
    fill();
    // The first one can't be reached, as if it were on another drive.
    leave(&dir, &[root.join("not there"), temp.clone()]);
    let names: Vec<_> = fs::read_dir(&temp).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
    let gone = !dir.exists();
    fill();
    fs::write(dir.join("photo.jpg"), "x").unwrap();
    leave(&dir, &[temp]);
    let photo = dir.join("photo.jpg").exists();
    let _ = fs::remove_dir_all(&root);
    assert!(gone && photo && names.len() == 1);
    let number = names[0].strip_prefix("gazou-uninstalled-").and_then(|n| n.strip_suffix(".tmp"));
    assert!(number.is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit())), "{names:?}");
}

#[link(name = "kernel32")]
extern "system" {
    fn SetDefaultDllDirectories(flags: u32) -> i32;
}

fn is_silent(mut args: impl Iterator<Item = String>) -> bool {
    args.any(|a| matches!(a.as_str(), "--silent" | "/S" | "/silent"))
}

/// Chosen "Run as administrator": whether to say so, and the exit code. A silent call only gets the code.
fn refusal(raised: bool, silent: bool) -> Option<(bool, i32)> {
    raised.then_some((!silent, i32::from(silent)))
}

#[test]
fn run_as_administrator_is_refused() {
    let args = |a: &[&str]| is_silent(a.iter().map(|s| s.to_string()));
    assert!(args(&["Gazou-Setup.exe", "--silent"]) && args(&["x", "--uninstall", "/S"]) && !args(&["x", "--update"]));
    assert_eq!((refusal(true, false), refusal(true, true)), (Some((true, 0)), Some((false, 1))));
    assert_eq!((refusal(false, false), refusal(false, true)), (None, None));
}

fn main() {
    // A setup runs from Downloads, where anything can lie next to it. Windows parts only come from Windows.
    const SYSTEM32: u32 = 0x800;
    unsafe { SetDefaultDllDirectories(SYSTEM32) };
    words::set(words::system());
    let silent = is_silent(std::env::args());
    // Everything here is this user's own: files, registrations and shortcuts, all where any of their programs can
    // write. An administrator's rights would let such a program reach further.
    if let Some((told, code)) = refusal(forget::raised(), silent) {
        if told {
            webview2::normal_start();
        }
        std::process::exit(code);
    }
    let me = std::env::current_exe().ok();
    let named_uninstaller = me.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().eq_ignore_ascii_case(UNINSTALLER)).unwrap_or(false);
    let has = |flag: &str| std::env::args().any(|a| a == flag);
    let mode = if named_uninstaller || has("--uninstall") {
        Mode::Uninstall
    } else if has("--update") {
        Mode::Update
    } else {
        Mode::Install
    };

    // Removing the app silently needs no window, so it doesn't need WebView2 either.
    if !(silent && matches!(mode, Mode::Uninstall)) && !webview2::ensure(tr("Gazou Setup"), silent) && !silent {
        std::process::exit(1);
    }

    tauri::Builder::default()
        .manage(AppState { mode, cleanup: Mutex::new(None) })
        .invoke_handler(tauri::generate_handler![info, install, uninstall, launch, open_default_apps, quit])
        .setup(move |app| {
            if silent {
                // No window: do the work on a thread, then exit with its result.
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    let result = match mode {
                        Mode::Uninstall => do_uninstall(&handle, UninstallOpts { purge: false }).map(drop),
                        _ => {
                            let keep_desktop = desktop_link().map(|p| p.exists()).unwrap_or(false);
                            do_install(&handle, InstallOpts { desktop: keep_desktop, wait: true })
                        }
                    };
                    if let Some(state) = handle.try_state::<AppState>() {
                        step_aside(&state);
                    }
                    // Exit straight away: there is no window to close, and the folder clean-up
                    // above can only remove this exe once the process has gone.
                    std::process::exit(if result.is_ok() { 0 } else { 1 });
                });
                return Ok(());
            }
            let config = app.config().app.windows.first().cloned().expect("window config");
            // Keep the setup's WebView data out of the user's profile and out of the install folder.
            let data = std::env::temp_dir().join("gazou-setup-webview");
            let window = WebviewWindowBuilder::from_config(app.handle(), &config)?
                .title(match mode {
                    Mode::Install => tr("Gazou Setup"),
                    Mode::Update => tr("Updating Gazou"),
                    Mode::Uninstall => tr("Uninstall Gazou"),
                })
                .data_directory(data)
                .initialization_script(format!("window.__words = {};", words::json(words::lang())))
                .build()?;
            alt::opens_no_menu(&window);
            // Safety net: show the window even if the page never asks to be shown.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(1500));
                if let Some(w) = handle.get_webview_window("main") {
                    let _ = w.show();
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while running Gazou Setup")
        .run(|app, event| {
            // Closed with Alt+F4 or from the taskbar: the clean-up still has to run.
            if let tauri::RunEvent::Exit = event {
                step_aside(&app.state::<AppState>());
            }
        });
}

/// Check before closing the app, changing registration or removing any shortcuts.
/// A missing leaf is normal. An unreadable or redirected ancestor is not.
fn removal_root(root: &std::path::Path) -> bool {
    removal_chain(root, |p| match std::fs::symlink_metadata(p) {
        Ok(m) => forget::real_folder(&m),
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    })
}
fn removal_chain(root: &std::path::Path, check: impl FnMut(&std::path::Path) -> bool) -> bool {
    use std::path::{Component, Prefix};
    root.is_absolute() && matches!(root.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        && root.file_name().is_some()
        && !root.to_string_lossy().split(['/', '\\']).skip(1).any(|s| s.contains(':') || s.ends_with([' ', '.']))
        && root.ancestors().collect::<Vec<_>>().into_iter().rev().all(check)
}

#[test]
fn both_modes_stop_before_a_linked_root() {
    use std::path::Path;
    let root = Path::new(r"Q:\Sample\Books\Local");
    assert!(removal_chain(root, |_| true));
    for denied in root.ancestors() {
        let mut reached = false;
        assert!(!removal_chain(root, |p| {
            assert!(!reached);
            reached = p == denied;
            !reached
        }));
        assert!(reached);
    }
    for bad in [r"relative", r"Q:\Sample\..\Local", r"Q:\Sample. \Local", r"Q:\", r"\\server\share\App"] {
        assert!(!removal_chain(Path::new(bad), |_| true));
    }
}
