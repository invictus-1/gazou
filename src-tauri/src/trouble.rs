//! The problem log's place in Gazou: where it is, which crashes it hears of, and what the page shows of
//! it. What may be noted is in `problem_list.rs`, how several Gazous share it in `problem_share.rs`.

use crate::problem_list::Problem;
use crate::problem_share::{self as log, Keeper};
use crate::problems::{self, Detail};
use crate::words::tr;
use serde::Serialize;
use std::cell::Cell;
use std::panic::{AssertUnwindSafe, PanicHookInfo};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

pub use log::{finish, note};

/// The last run ended without closing, and nobody was told yet.
static CRASHED: AtomicBool = AtomicBool::new(false);

/// Call in Gazou's setup. Never in Gazou Setup. Keeps no list if Gazou runs as administrator: someone
/// else could lead it to a folder only administrators may write to.
pub fn start(app: &AppHandle) {
    // Tests point this somewhere of their own.
    let dir = std::env::var_os("GAZOU_DATA_DIR").map(PathBuf::from).or_else(|| app.path().app_local_data_dir().ok());
    if let Some(dir) = dir.filter(|d| d.is_absolute() && !raised()) {
        CRASHED.store(log::start(&dir, is_caught), SeqCst);
    }
}

// ---- crashes that are caught ---------------------------------------------------------

thread_local! {
    /// This thread works on pictures, and a crash is caught.
    static WORKING: Cell<bool> = const { Cell::new(false) };
    /// It crashed in Gazou's own code.
    static OURS: Cell<bool> = const { Cell::new(false) };
}

/// Runs work on pictures. None if it crashed. A damaged picture can crash the decoder of someone else,
/// which is no news. In Gazou's own code it's always a mistake of ours, and that is noted. But never where:
/// the place would tell what kind of picture it was.
pub fn inside<T>(work: impl FnOnce() -> T) -> Option<T> {
    let outer = WORKING.replace(true);
    OURS.set(false);
    let done = std::panic::catch_unwind(AssertUnwindSafe(work));
    WORKING.set(outer);
    if done.is_err() && OURS.replace(false) {
        is_told();
        note(Problem::Inside, Detail::None);
    }
    done.ok()
}

/// For the log, at a crash: whether `inside` deals with it.
pub fn is_caught(info: &PanicHookInfo) -> bool {
    let caught = WORKING.get();
    if caught && info.location().is_some_and(|at| log::is_ours(at.file())) {
        OURS.set(true);
    }
    caught
}

/// When something was noted that a picture may then fail from.
static TOLD: Mutex<Option<Instant>> = Mutex::new(None);

/// Call with a problem that can keep a picture from being shown or copied: only kinds that Gazou turns into
/// another first need room on the disk for that, so both entries together would tell what kind it was.
pub fn is_told() {
    *TOLD.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
}

/// For a picture that couldn't be shown or used: whether the reason was noted a moment ago.
pub fn was_told() -> bool {
    TOLD.lock().unwrap_or_else(PoisonError::into_inner).is_some_and(|t| t.elapsed() < Duration::from_secs(60))
}

// ---- for the page --------------------------------------------------------------------

#[derive(Serialize)]
pub struct ProblemDto {
    when: String,
    version: String,
    place: &'static str,
    what: &'static str,
    fix: &'static str,
    code: u16,
    detail: String,
    spot: String,
    times: u32,
}

#[derive(Serialize)]
pub struct ProblemsDto {
    on: bool,
    /// "here", "another" (another open Gazou keeps the list) or "nobody" (no list in this one).
    keeper: &'static str,
    list: Vec<ProblemDto>,
    /// Exactly what "Copy report" copies.
    report: String,
}

#[tauri::command(async)]
pub fn problem_log() -> ProblemsDto {
    let keeper = match log::keeper() {
        Keeper::Here => "here",
        Keeper::Another => "another",
        Keeper::Nobody => "nobody",
    };
    // The list first: it reads the file again if that failed before, and so decides what is on.
    let list = log::list()
        .into_iter()
        .map(|p| ProblemDto { when: p.when, version: p.version, place: tr(p.place), what: tr(p.what), fix: tr(p.fix), code: p.code, detail: p.detail, spot: p.spot, times: p.times })
        .collect();
    ProblemsDto { on: problems::is_on(), keeper, list, report: problems::report() }
}

#[tauri::command(async)]
pub fn clear_problems() -> bool {
    log::clear()
}

#[tauri::command(async)]
pub fn record_problems(on: bool) -> bool {
    log::set_on(on)
}

/// "last" if the last run ended without closing, "other" if another window did while this one was open.
/// Says it once.
#[tauri::command]
pub fn ended_badly() -> Option<&'static str> {
    let (last, other) = (CRASHED.swap(false, SeqCst), log::another_crashed());
    if last { Some("last") } else { other.then_some("other") }
}

/// Something failed in the page itself. It can only say where: a line and a column.
#[tauri::command(async)]
pub fn page_problem(line: u32, column: u32) {
    note(Problem::Page, Detail::Page(line, column));
}

/// The picture on screen couldn't be shown, whatever the reason. From here for every kind of picture: some
/// are drawn by the page and some by Gazou, and the entry mustn't tell which.
#[tauri::command(async)]
pub fn not_shown() {
    if !was_told() {
        note(Problem::Show, Detail::None);
    }
}

// ---- Windows -------------------------------------------------------------------------

/// Starts one of Windows' own programs, for opening something. From here alone, or the entry would tell
/// what: only some kinds of pictures need something from Microsoft's store.
pub fn open(program: &mut Command) -> Result<(), String> {
    quietly(|| program.spawn()).map(drop).map_err(|e| {
        note(Problem::Shell, &e);
        e.to_string()
    })
}

/// Runs `start`, which starts a program. If that program's file is damaged, Windows would show a box of its own and
/// hold Gazou up until someone closes it. This way the start just fails.
pub fn quietly<T>(start: impl FnOnce() -> T) -> T {
    #[link(name = "kernel32")]
    extern "system" {
        fn SetThreadErrorMode(mode: u32, before: *mut u32) -> i32;
    }
    const FAIL_CRITICAL_ERRORS: u32 = 0x0001;
    const NO_OPEN_FILE_ERROR_BOX: u32 = 0x8000;
    let mut before = 0;
    let set = unsafe { SetThreadErrorMode(FAIL_CRITICAL_ERRORS | NO_OPEN_FILE_ERROR_BOX, &mut before) } != 0;
    let result = start();
    if set {
        unsafe { SetThreadErrorMode(before, std::ptr::null_mut()) };
    }
    result
}

/// Whether someone chose "Run as administrator". Not where Windows gives every program those rights.
pub fn raised() -> bool {
    use std::ffi::c_void;
    #[link(name = "advapi32")]
    extern "system" {
        fn OpenProcessToken(process: *mut c_void, access: u32, token: *mut *mut c_void) -> i32;
        fn GetTokenInformation(token: *mut c_void, what: i32, into: *mut c_void, room: u32, size: *mut u32) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn CloseHandle(h: *mut c_void) -> i32;
    }
    const TOKEN_QUERY: u32 = 8;
    const TOKEN_ELEVATION_TYPE: i32 = 18;
    const FULL: i32 = 2;
    let (mut token, mut kind, mut size) = (std::ptr::null_mut(), 0i32, 0);
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return true;
        }
        let asked = GetTokenInformation(token, TOKEN_ELEVATION_TYPE, (&raw mut kind).cast(), 4, &mut size);
        CloseHandle(token);
        asked == 0 || kind == FULL
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_told_isnt_told_twice() {
        assert!(!was_told());
        is_told();
        assert!(was_told());
    }

    #[test]
    fn a_damaged_program_only_fails_to_start() {
        let file = std::env::temp_dir().join(format!("gazou-damaged-{}.exe", std::process::id()));
        std::fs::write(&file, b"MZ, and then nothing that could run").unwrap();
        let started = open(&mut Command::new(&file));
        std::fs::remove_file(&file).unwrap();
        assert!(started.is_err());
    }
}
