//! What Gazou itself kept in its data folders, and how the uninstaller takes it away.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::words::{count, fill, sentences, tr};

/// The folder Gazou keeps its list of problems in, and the one several open Gazous share it through
/// (`src-tauri/src/problem_share.rs`).
const LIST: &str = "Problems";
const NOTES: &str = "Problem notes";

/// Every folder on the way to `file` is a real one, not a link to somewhere else.
pub fn no_links(file: &Path) -> bool {
    file.is_absolute() && file.ancestors().skip(1).all(|d| match fs::symlink_metadata(d) {
        Ok(m) => real_folder(&m),
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    })
}

/// A folder that isn't a link. Only symbolic links and junctions lead somewhere else: Windows counts
/// those as links, and no longer as folders. Other marks a folder can carry, such as OneDrive's
/// Files On-Demand on a Desktop, leave it a real folder.
pub fn real_folder(m: &fs::Metadata) -> bool {
    m.is_dir() && !m.file_type().is_symlink()
}

#[test]
fn never_fall_back_to_a_relative_folder() {
    assert!(!no_links(Path::new("Gazou.exe")));
}

/// "note-1234-20-0.txt", as Gazou names such a note, or the file that says which Gazou keeps the list.
fn is_note(name: &str) -> bool {
    let stem = name.strip_suffix(".txt").or_else(|| name.strip_suffix(".tmp")).and_then(|s| s.strip_prefix("note-"));
    let numbers = |s: &str| s.split('-').count() == 3 && s.split('-').all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    name == "leader" || stem.is_some_and(numbers)
}

/// Removes the list of problems from Gazou's data folder: its own files and then the empty folders, never
/// whatever else is there, and nothing in a folder that is only a link. As administrator also nothing
/// behind a link higher up, which anyone could have put there to lead this to a folder that isn't theirs.
/// Says whether the list is gone.
fn forget_problems(data: &Path, _admin: bool) -> bool {
    const FILES: [&str; 3] = ["problems.txt", "problems.tmp", "open.txt"];
    let (list, notes) = (data.join(LIST), data.join(NOTES));
    let real = |d: &Path| fs::symlink_metadata(d).is_ok_and(|m| m.is_dir());
    let gone = || !real(&list) || FILES.iter().all(|f| fs::symlink_metadata(list.join(f)).is_err());
    if !no_links(&data.join("x")) {
        return matches!(fs::symlink_metadata(data), Err(e) if e.kind() == std::io::ErrorKind::NotFound);
    }
    // Another program may be reading one of them, so this is tried for a moment.
    for wait in [0, 250, 250, 500] {
        std::thread::sleep(Duration::from_millis(wait));
        if real(&list) {
            for f in FILES {
                let _ = fs::remove_file(list.join(f));
            }
            let _ = fs::remove_dir(&list);
        }
        if real(&notes) {
            for e in fs::read_dir(&notes).into_iter().flatten().flatten() {
                if e.file_name().to_str().is_some_and(is_note) {
                    let _ = fs::remove_file(e.path());
                }
            }
            let _ = fs::remove_dir(&notes);
        }
        if !list.exists() && !notes.exists() {
            break;
        }
    }
    gone()
}

/// Removes all it can of `dir`, never through a link: a link inside is removed itself, and what it
/// leads to stays. The answer is everything that had to stay, or nothing if `dir` is gone. A folder is
/// only in it if it's what won't go, not because something in it stayed.
fn clear(dir: &Path) -> Vec<PathBuf> {
    let mut stuck = vec![];
    match fs::read_dir(dir) {
        Ok(entries) => {
            for p in entries.map(|e| e.map(|e| e.path())) {
                let Ok(p) = p else { stuck.push(dir.to_path_buf()); continue };
                match fs::symlink_metadata(&p) {
                    Ok(m) if m.file_type().is_symlink() => if fs::remove_dir(&p).or_else(|_| fs::remove_file(&p)).is_err() { stuck.push(p) },
                    Ok(m) if m.is_dir() => stuck.extend(clear(&p)),
                    Ok(_) => if fs::remove_file(&p).is_err() { stuck.push(p) },
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(_) => stuck.push(p),
                }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return stuck,
        Err(_) => stuck.push(dir.to_path_buf()),
    }
    if fs::remove_dir(dir).is_ok() {
        return vec![];
    }
    if stuck.is_empty() {
        stuck.push(dir.to_path_buf());
    }
    stuck
}

/// Removes the copies of pictures Gazou made for itself: the small ones, those it shows instead of a HEIC, RAW or
/// TIFF, and pasted ones. Without Gazou nothing would clear them any more.
fn forget_copies(data: &Path) -> bool {
    const COPIES: [&str; 4] = ["thumbs", "converted", "pasted", "dates"];
    let there = |d: &PathBuf| fs::symlink_metadata(d).is_ok_and(|m| real_folder(&m));
    let left = || COPIES.iter().map(|c| data.join(c)).filter(there).collect::<Vec<_>>();
    for wait in [0, 250, 500] {
        if left().is_empty() || !no_links(&data.join("x")) {
            break;
        }
        std::thread::sleep(Duration::from_millis(wait));
        for d in left() {
            clear(&d);
        }
    }
    left().is_empty()
}

/// Takes the list of problems and the copies of pictures away, and with `all` the settings, picks and stars too.
/// `data`: Gazou's folders, the one with the list first. Says what had to stay, or nothing.
pub fn forget(data: &[PathBuf], all: bool, admin: bool) -> String {
    let mut left = Vec::new();
    if data.first().is_some_and(|d| !forget_problems(d, admin)) {
        left.push(tr("The list of problems Gazou kept (the file problems.txt) couldn't be deleted. It holds no names, only what went wrong and when.").into());
    }
    if let Some(d) = data.first().filter(|d| !all && !forget_copies(d)) {
        left.push(fill("Some copies of pictures that Gazou made for itself couldn't be deleted. They are in {folder}.", &[("folder", &d.display())]));
    }
    for dir in data.iter().filter(|d| all && fs::symlink_metadata(d).is_ok()) {
        if !no_links(&dir.join("x")) {
            left.push(fill("{folder} could not be checked or leads through a link. Its contents were left alone.", &[("folder", &dir.display())]));
            continue;
        }
        let link = fs::symlink_metadata(dir).is_ok_and(|m| !m.is_dir());
        // A browser process may hold its cache a moment longer.
        for wait in [0, 200, 300, 500, 1000] {
            std::thread::sleep(Duration::from_millis(wait));
            if fs::remove_dir_all(dir).is_ok() {
                break;
            }
        }
        // Something in it won't go (folders WebView2 made while Gazou ran as administrator can't be
        // deleted by a normal user): the rest still goes, and what stayed is named, the first by name
        // and the others by how many they are.
        let stuck = if fs::symlink_metadata(dir).is_ok() { clear(dir) } else { vec![] };
        if let Some(first) = stuck.first() {
            let names: [(&str, &dyn std::fmt::Display); 2] = [("first", &first.display()), ("folder", &dir.display())];
            left.push(match stuck.len() - 1 {
                0 => fill("Everything else was removed, but {first} couldn't be deleted. You can delete the folder {folder} yourself, as administrator if Windows refuses.", &names),
                more => count("Everything else was removed, but {first} and {n} more couldn't be deleted. You can delete the folder {folder} yourself, as administrator if Windows refuses.", more, &names),
            });
        } else if link {
            left.push(fill("{folder} only led to another folder through a link. The link is gone, and what it led to is still there.", &[("folder", &dir.display())]));
        }
    }
    sentences(&left)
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

/// Runs `start`, which starts a program. If that program's file is damaged, Windows would show a box of its own
/// and hold the setup up until someone closes it. This way the start just fails.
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    const OURS: [&str; 5] = ["Problems/problems.txt", "Problems/problems.tmp", "Problems/open.txt", "Problem notes/leader", "Problem notes/note-12-20-0.txt"];

    fn fill(data: &Path) {
        for f in OURS.iter().chain(&["thumbs/a.jpg", "settings.json"]) {
            fs::create_dir_all(data.join(f).parent().unwrap()).unwrap();
            fs::write(data.join(f), "x").unwrap();
        }
    }
    fn link(at: &Path, to: &Path) {
        assert!(Command::new("cmd").args(["/c", "mklink", "/J"]).arg(at).arg(to).output().unwrap().status.success());
    }

    #[test]
    fn only_its_own_files_go_and_nothing_behind_a_link() {
        let root = std::env::temp_dir().join(format!("gazou-forget-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (data, other) = (root.join("data"), root.join("other"));
        let there = |d: &Path| OURS.iter().filter(|f| d.join(f).exists()).count();

        // Keeping the settings: only the list and the copies of pictures go, also as administrator. What isn't Gazou's stays.
        for admin in [false, true] {
            fill(&data);
            for copy in ["converted/b.png", "pasted/c.png", "dates/d.txt", "wallpaper/e.jpg"] {
                fs::create_dir_all(data.join(copy).parent().unwrap()).unwrap();
                fs::write(data.join(copy), "x").unwrap();
            }
            assert_eq!(forget(&[data.clone()], false, admin), "");
            assert!(!data.join(LIST).exists() && !data.join(NOTES).exists() && data.join("settings.json").exists());
            // Windows may still show the one on the desktop.
            assert!(["thumbs", "converted", "pasted", "dates"].iter().all(|c| !data.join(c).exists()) && data.join("wallpaper/e.jpg").exists());
        }
        fill(&data);
        for theirs in ["Problems/diary.txt", "Problem notes/diary.txt", "Problem notes/2026-12-13.txt"] {
            fs::write(data.join(theirs), "x").unwrap();
        }
        assert_eq!(forget(&[data.clone()], false, false), "");
        assert!(there(&data) == 0 && data.join("Problems/diary.txt").exists() && data.join("Problem notes/diary.txt").exists() && data.join("Problem notes/2026-12-13.txt").exists());

        // All of it.
        fill(&data);
        assert_eq!(forget(&[data.clone(), root.join("never there")], true, true), "");
        assert!(!data.exists());

        // The data folder is a link: an administrator's rights aren't used behind it, and that is said.
        fill(&other);
        link(&data, &other);
        for all in [false, true] {
            let left = forget(&[data.clone()], all, true);
            assert!(left.contains("problems.txt") && left.contains("through a link") == all, "{left}");
            assert!(there(&other) == OURS.len() && other.join("settings.json").exists());
        }
        // The same if the link is higher up.
        link(&root.join("up"), &root);
        assert!(forget(&[root.join("up/other")], true, true).contains("through a link") && there(&other) == OURS.len());
        assert!(!no_links(&root.join("up/other/x")) && no_links(&other.join("x")));
        fs::remove_dir(root.join("up")).unwrap();
        // A linked data folder is just as private without administrator rights.
        assert!(forget(&[data.clone()], true, false).contains("through a link"));
        assert!(there(&other) == OURS.len() && other.join("settings.json").exists());
        fs::rename(&data, root.join("kept-link")).unwrap();

        // The list's own folders are links: what they lead to isn't Gazou's.
        fill(&other);
        fs::create_dir_all(&data).unwrap();
        for f in [LIST, NOTES] {
            link(&data.join(f), &other.join(f));
        }
        for (all, admin) in [(false, false), (false, true), (true, false)] {
            assert_eq!(forget(&[data.clone()], all, admin), "");
            assert_eq!(there(&other), OURS.len());
        }

        // So are the folders of the copies.
        fs::create_dir_all(&data).unwrap();
        link(&data.join("thumbs"), &other.join("thumbs"));
        assert_eq!(forget(&[data.clone()], false, false), "");
        assert!(other.join("thumbs/a.jpg").exists());
        fs::remove_dir(data.join("thumbs")).unwrap();

        // In use by another program, so it can't go. That is said, and all the rest goes.
        fill(&data);
        let held = { use std::os::windows::fs::OpenOptionsExt; fs::File::options().read(true).share_mode(1).open(data.join("thumbs/a.jpg")).unwrap() };
        let left = forget(&[data.clone()], true, false);
        assert!(left.contains("a.jpg couldn't be deleted. You can"), "{left}");
        assert!(data.join("thumbs/a.jpg").exists() && !data.join("settings.json").exists() && there(&data) == 0);
        drop(held);

        // A folder its user may not even look into (as WebView2 leaves one made while Gazou ran as
        // administrator): the rest goes, a link next to it is removed and what it leads to stays.
        fill(&data);
        fill(&other);
        let locked = data.join("EBWebView").join("Component").join("1.0");
        fs::create_dir_all(&locked).unwrap();
        fs::write(locked.join("x.dll"), "x").unwrap();
        link(&data.join("EBWebView").join("elsewhere"), &other);
        let icacls = |a: &[&str]| assert!(Command::new("icacls").arg(&locked).args(a).output().unwrap().status.success());
        icacls(&["/deny", "*S-1-1-0:(RD,DE,DC)"]);
        let left = forget(&[data.clone()], true, false);
        icacls(&["/remove:d", "*S-1-1-0"]);
        assert!(left.contains("1.0 couldn't be deleted") && left.contains("as administrator"), "{left}");
        assert!(locked.join("x.dll").exists() && !data.join("settings.json").exists() && !data.join("thumbs").exists() && there(&data) == 0);
        assert!(!left.contains("more"), "only one stayed: {left}");
        assert!(!data.join("EBWebView").join("elsewhere").exists() && there(&other) == OURS.len() && other.join("settings.json").exists());

        // Two such folders (WebView2 makes several): one is named, and the other is counted.
        let second = data.join("EBWebView").join("Other").join("2.0");
        fs::create_dir_all(&second).unwrap();
        fs::write(second.join("y.dll"), "y").unwrap();
        for d in [&locked, &second] {
            assert!(Command::new("icacls").arg(d).args(["/deny", "*S-1-1-0:(RD,DE,DC)"]).output().unwrap().status.success());
        }
        let left = forget(&[data.clone()], true, false);
        for d in [&locked, &second] {
            assert!(Command::new("icacls").arg(d).args(["/remove:d", "*S-1-1-0"]).output().unwrap().status.success());
        }
        assert!(left.contains("1.0 and 1 more couldn't be deleted"), "{left}");
        fs::remove_dir_all(&root).unwrap();
    }
}
