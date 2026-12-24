//! Remembers Gazou's window between runs: its size and place, and whether it was maximized or
//! fullscreen. The first time, Gazou opens maximized. Settings can also make it always open
//! maximized or always fullscreen.
//!
//! The state lives in `window.json` in Gazou's config folder. It is tracked as the window moves
//! and written when Gazou closes, and each time its window is left: at a shutdown Windows ends an
//! open Gazou without asking.

use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, Runtime, WebviewWindow, Window};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum StartMode {
    /// As it was left: same size and place, maximized or fullscreen.
    Last,
    Maximized,
    Fullscreen,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
struct WindowState {
    mode: StartMode,
    /// The normal (not maximized) window: outer position and inner size, in physical pixels.
    bounds: Option<(i32, i32, u32, u32)>,
    maximized: bool,
    fullscreen: bool,
    minimized: bool,
    screen: Option<String>,
    /// The file is there but couldn't be read: this isn't what was remembered, and it's never written over that.
    #[serde(skip)]
    unread: bool,
}

impl Default for WindowState {
    fn default() -> Self {
        // An image viewer wants the room: maximized until the user says otherwise.
        Self { mode: StartMode::Last, bounds: None, maximized: true, fullscreen: false, minimized: false, screen: None, unread: false }
    }
}

struct Saved(Mutex<WindowState>);

fn file<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    app.path().app_config_dir().ok().map(|d| d.join("window.json"))
}

/// What was remembered. A file that can't be read (a scanner or a backup holds it) is an error, not a first start.
fn load(path: &std::path::Path) -> std::io::Result<WindowState> {
    let mut tries = 0;
    loop {
        match std::fs::read(path) {
            Ok(b) => return Ok(serde_json::from_slice(&b).unwrap_or_default()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(WindowState::default()),
            Err(e) if tries == 10 => return Err(e),
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(50)),
        }
        tries += 1;
    }
}

/// Writes the remembered state, if it is another one than the file has. Called when Gazou closes, when its window is
/// left, and when the setting changes.
pub fn save<R: Runtime>(app: &AppHandle<R>) {
    let (Some(path), Some(saved)) = (file(app), app.try_state::<Saved>()) else { return };
    let Ok(state) = saved.0.lock().map(|s| s.clone()) else { return };
    if let Err(e) = keep(&path, &state) {
        crate::trouble::note(crate::problem_list::Problem::WindowSave, &e);
    }
}

/// Beside it first, and onto the disk: Windows may end Gazou in the middle, or the power may go.
fn keep(path: &std::path::Path, state: &WindowState) -> std::io::Result<()> {
    if state.unread { return Ok(()); }
    write(path, &serde_json::to_vec_pretty(state)?)
}

pub fn write(path: &std::path::Path, json: &[u8]) -> std::io::Result<()> {
    if std::fs::read(path).is_ok_and(|was| was == json) { return Ok(()); }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let new = path.with_extension(format!("{}.new", std::process::id()));
    let put = || { let mut f = std::fs::File::create(&new)?; f.write_all(json)?; f.sync_all() };
    put().and_then(|()| std::fs::rename(&new, path)).inspect_err(|_| {
        let _ = std::fs::remove_file(&new);
    })
}

#[test]
fn the_window_is_written_only_when_it_changed_and_leaves_nothing_behind() {
    let dir = std::env::temp_dir().join(format!("gazou-window-{}", std::process::id()));
    let path = dir.join("window.json");
    let mut state = WindowState { bounds: Some((10, 20, 900, 600)), maximized: false, ..Default::default() };
    keep(&path, &state).unwrap();
    let back = |p: &std::path::Path| serde_json::from_slice::<WindowState>(&std::fs::read(p).unwrap()).unwrap();
    assert!(back(&path).bounds == state.bounds && !back(&path).maximized);
    // Write-protected: the same state isn't written again, another one fails and leaves no file of its own.
    let protect = |on: bool| { let mut m = std::fs::metadata(&path).unwrap().permissions(); m.set_readonly(on); std::fs::set_permissions(&path, m).unwrap(); };
    protect(true);
    keep(&path, &state).unwrap();
    state.bounds = Some((30, 20, 900, 600));
    #[cfg(windows)]
    assert!(keep(&path, &state).is_err());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    protect(false);
    keep(&path, &state).unwrap();
    assert_eq!(back(&path).bounds, state.bounds);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(windows)]
#[test]
fn a_file_that_can_not_be_read_is_not_written_over() {
    let dir = std::env::temp_dir().join(format!("gazou-window-held-{}", std::process::id()));
    let path = dir.join("window.json");
    assert!(!load(&path).unwrap().unread, "a first start");
    keep(&path, &WindowState { mode: StartMode::Fullscreen, bounds: Some((10, 20, 900, 600)), ..Default::default() }).unwrap();
    let was = std::fs::read(&path).unwrap();
    let held = std::fs::File::open(&path).unwrap();
    held.lock().unwrap();
    let mut state = start(&path);
    assert!(state.unread);
    assert!(choose(&path, &mut state, StartMode::Maximized).is_err() && state.unread);
    drop(held);
    // Readable again: the window's place of this start still isn't what was remembered.
    keep(&path, &state).unwrap();
    assert!(std::fs::read(&path).unwrap() == was);
    // A choice in Settings changes only itself.
    choose(&path, &mut state, StartMode::Last).unwrap();
    keep(&path, &state).unwrap();
    let now = load(&path).unwrap();
    assert!(now.mode == StartMode::Last && now.bounds == Some((10, 20, 900, 600)));
    std::fs::remove_dir_all(&dir).unwrap();
}

type Bounds = (i32, i32, u32, u32);

fn area(m: &tauri::Monitor) -> Bounds {
    let work = m.work_area();
    (work.position.x, work.position.y, work.size.width, work.size.height)
}

fn fits((x, y, w, h): Bounds, (a, b, width, height): Bounds) -> bool {
    w > 0 && h > 0 && x >= a && y >= b && i64::from(x) + i64::from(w) <= i64::from(a) + i64::from(width)
        && i64::from(y) + i64::from(h) <= i64::from(b) + i64::from(height)
}

/// The part of a window that shows. Windows 10 and 11 count an invisible resize border on the left,
/// right and bottom, so a window snapped to the edge of the screen starts a few pixels off it.
fn visible((x, y, w, h): Bounds, frame: (u32, u32)) -> Bounds {
    let side = frame.0 / 2;
    (x.saturating_add(side as i32), y, w, h.saturating_add(frame.1.saturating_sub(side)))
}

fn fit(old: Bounds, work: Bounds, scale: f64, frame: (u32, u32), keep: bool) -> Bounds {
    let (x, y, w, h) = old;
    let (a, b, width, height) = work;
    let size = |v: u32, min: f64, limit: u32, border| v.max((min * scale).ceil() as u32).min(limit.saturating_sub(border).max(1));
    let (w, h) = (size(w, 480., width, frame.0), size(h, 360., height, frame.1.saturating_sub(frame.0 / 2)));
    let outer = (w.saturating_add(frame.0), h.saturating_add(frame.1));
    if keep && fits(visible((x, y, w, h), frame), work) { return (x, y, w, h); }
    (a.saturating_add((width.saturating_sub(outer.0) / 2) as i32),
     b.saturating_add((height.saturating_sub(outer.1) / 2) as i32), w, h)
}

#[test]
fn old_windows_and_missing_screens() {
    let old: WindowState = serde_json::from_str(r#"{"maximized":false}"#).unwrap();
    assert!(!old.minimized && old.screen.is_none());
    let main = (0, 40, 1920, 1040);
    assert_eq!(fit((-1900, 40, 900, 600), main, 2., (16, 40), false), (472, 180, 960, 720));
    assert_eq!(fit((40, 60, 800, 600), main, 1., (16, 40), true), (40, 60, 800, 600));
    // Snapped to the left half: the invisible border starts 8 px left of the screen.
    assert_eq!(fit((-8, 40, 960, 1009), main, 1., (16, 39), true), (-8, 40, 960, 1009));
    assert!(fits(visible((-8, 40, 960, 1009), (16, 39)), main) && !fits((-8, 40, 976, 1048), main));
    assert!(!fits((i32::MAX, 100, u32::MAX, 600), main));
    assert_eq!(fit((0, -200, u32::MAX, 1), main, 1., (16, 40), false), (0, 360, 1904, 360));
}

/// The state to begin with. What couldn't be read is left alone.
fn start(path: &std::path::Path) -> WindowState {
    load(path).unwrap_or_else(|_| WindowState { unread: true, ..Default::default() })
}

/// The setting. If the file couldn't be read at the start, it's asked again, so only the setting changes in it.
fn choose(path: &std::path::Path, s: &mut WindowState, mode: StartMode) -> std::io::Result<()> {
    let again = if s.unread { load(path).map(|was| *s = was) } else { Ok(()) };
    s.mode = mode;
    again
}

/// Loads the remembered state and puts the hidden window back where it was.
/// Call once at startup, before the window is shown.
pub fn restore<R: Runtime>(win: &WebviewWindow<R>) {
    let state = file(win.app_handle()).map(|f| start(&f)).unwrap_or_default();
    if let Some(old) = state.bounds {
        let frame = win.outer_size().ok().zip(win.inner_size().ok()).map_or((0, 0), |(o, i)|
            (o.width.saturating_sub(i.width), o.height.saturating_sub(i.height)));
        let outer = visible(old, frame);
        let screen = win.available_monitors().unwrap_or_default().into_iter().find(|m|
            state.screen.as_ref().is_none_or(|s| m.name() == Some(s)) && fits(outer, area(m)));
        let keep = screen.is_some();
        if let Some(m) = screen.or_else(|| win.primary_monitor().ok().flatten()) {
            let b = fit(old, area(&m), m.scale_factor(), frame, keep);
            let _ = win.set_position(PhysicalPosition::new(b.0, b.1));
            let _ = win.set_size(PhysicalSize::new(b.2, b.3));
        }
    }
    win.app_handle().manage(Saved(Mutex::new(state)));
}

/// Asks Windows itself: during the resize that maximizes a window, Tauri can still report it as
/// not maximized, and the maximized size would be saved as the normal one.
#[cfg(windows)]
fn is_zoomed<R: Runtime>(win: &Window<R>) -> bool {
    match win.hwnd() {
        Ok(h) => unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsZoomed(h.0 as _) != 0 },
        Err(_) => win.is_maximized().unwrap_or(false),
    }
}
#[cfg(not(windows))]
fn is_zoomed<R: Runtime>(win: &Window<R>) -> bool {
    win.is_maximized().unwrap_or(false)
}

/// Follows the window as the user moves, resizes, maximizes or goes fullscreen.
pub fn track<R: Runtime>(win: &Window<R>) {
    let Some(saved) = win.try_state::<Saved>() else { return };
    if !win.is_visible().unwrap_or(false) { return; }
    let Ok(mut s) = saved.0.lock() else { return };
    s.minimized = win.is_minimized().unwrap_or(false);
    if s.minimized { return; }
    s.fullscreen = win.is_fullscreen().unwrap_or(false);
    if s.fullscreen {
        // Keep what the window was before fullscreen, so leaving it goes back there.
        return;
    }
    s.maximized = is_zoomed(win);
    if !s.maximized {
        if let (Ok(p), Ok(z)) = (win.outer_position(), win.inner_size()) {
            if z.width > 0 && z.height > 0 {
                s.bounds = Some((p.x, p.y, z.width, z.height));
                s.screen = win.current_monitor().ok().flatten().and_then(|m| m.name().cloned());
            }
        }
    }
}

/// Maximized and fullscreen, as Gazou opens. Gazou is only ever started by hand (Start menu, desktop,
/// taskbar or a photo opened from Explorer), so it never opens minimized, even if it was closed that way
/// (Chris's suite rule). It then opens as it was before it was minimized: `track` keeps that while minimized.
fn opening(mode: StartMode, maximized: bool, fullscreen: bool) -> (bool, bool) {
    match mode {
        StartMode::Last => (maximized, fullscreen),
        StartMode::Maximized => (true, false),
        // Leaving fullscreen then goes to the remembered window, as F11 would.
        StartMode::Fullscreen => (maximized, true),
    }
}

#[test]
fn closed_minimized_opens_as_before() {
    // Maximized, then minimized, then closed: it opens maximized.
    let left: WindowState = serde_json::from_str(r#"{"mode":"last","maximized":true,"minimized":true}"#).unwrap();
    assert_eq!(opening(left.mode, left.maximized, left.fullscreen), (true, false));
    // A normal window, minimized and closed: it opens as the normal window.
    let left: WindowState = serde_json::from_str(r#"{"mode":"last","maximized":false,"minimized":true}"#).unwrap();
    assert_eq!(opening(left.mode, left.maximized, left.fullscreen), (false, false));
}

/// Shows the main window the way it should open. Returns true if it opened fullscreen.
#[tauri::command]
pub fn show_main<R: Runtime>(window: WebviewWindow<R>) -> bool {
    let (mode, maximized, fullscreen) = window
        .try_state::<Saved>()
        .and_then(|s| s.0.lock().ok().map(|s| (s.mode, s.maximized, s.fullscreen)))
        .unwrap_or((StartMode::Maximized, true, false));
    let (max, full) = opening(mode, maximized, fullscreen);
    if max {
        let _ = window.maximize();
    }
    if full {
        let _ = window.set_fullscreen(true);
    }
    let _ = window.show();
    let _ = window.set_focus();
    full
}

#[tauri::command]
pub fn window_mode<R: Runtime>(app: AppHandle<R>) -> StartMode {
    app.try_state::<Saved>().and_then(|s| s.0.lock().ok().map(|s| s.mode)).unwrap_or(StartMode::Last)
}

#[tauri::command]
pub fn set_window_mode<R: Runtime>(app: AppHandle<R>, mode: StartMode) {
    if let (Some(path), Some(s)) = (file(&app), app.try_state::<Saved>()) {
        if let Ok(mut s) = s.0.lock() {
            if let Err(e) = choose(&path, &mut s, mode) {
                crate::trouble::note(crate::problem_list::Problem::WindowSave, &e);
            }
        }
    }
    save(&app);
}
