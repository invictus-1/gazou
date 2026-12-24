//! Picks, rejects and star ratings, for sorting through photos.
//!
//! They're kept in Gazou's own data folder (ratings.json), by folder and file name, and never
//! written into the photos themselves.
//!
//! Every open Gazou window is its own program, and they all use this one file. So a change is made by
//! one window at a time (`locked`), to what the file holds at that moment, and it only touches what
//! was really changed: a star given here never undoes a pick given there.

use crate::problem_list::Problem;
use crate::problems::Detail;
use crate::trouble::note;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

/// flag: 0 none, 1 pick, 2 reject; stars: 0..=5.
#[derive(Serialize, Deserialize, Clone, Copy, Default, PartialEq, Debug)]
pub struct Rating {
    #[serde(default)]
    pub flag: u8,
    #[serde(default)]
    pub stars: u8,
}

#[derive(Serialize, Deserialize, Default)]
struct Store {
    /// lower-cased folder → lower-cased file name → rating
    folders: HashMap<String, HashMap<String, Rating>>,
}

impl Store {
    fn get(&self, (dir, name): &(String, String)) -> Rating {
        self.folders.get(dir).and_then(|f| f.get(name)).copied().unwrap_or_default()
    }

    fn set(&mut self, (dir, name): &(String, String), r: Rating) {
        let f = self.folders.entry(dir.clone()).or_default();
        if r == Rating::default() {
            f.remove(name);
        } else {
            f.insert(name.clone(), Rating { flag: r.flag.min(2), stars: r.stars.min(5) });
        }
        if f.is_empty() {
            self.folders.remove(dir);
        }
    }
}

// ---- the file --------------------------------------------------------------------------

/// How long a change waits for a program that has the file open, and how long for other Gazou windows, which are
/// done in a moment but may be many. Right after that was too long, the next changes are tried too, but wait less:
/// a row of stars mustn't take a minute to fail.
const FOR_A_PROGRAM: [Duration; 2] = [Duration::from_secs(3), Duration::from_millis(250)];
const FOR_A_WINDOW: [Duration; 2] = [Duration::from_secs(10), Duration::from_secs(2)];
/// When it was too long.
fn in_the_way() -> MutexGuard<'static, Option<Instant>> {
    #[cfg(not(test))]
    static IN_THE_WAY: Mutex<Option<Instant>> = Mutex::new(None);
    #[cfg(not(test))]
    let all = &IN_THE_WAY;
    // Tests run side by side, so each has its own.
    #[cfg(test)]
    thread_local!(static MINE: &'static Mutex<Option<Instant>> = Box::leak(Box::default()));
    #[cfg(test)]
    let all = MINE.with(|m| *m);
    all.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How long to wait, if the last time it was too long is `ago`.
fn patience([long, less]: [Duration; 2], ago: Option<Duration>) -> Duration {
    if ago.is_some_and(|t| t < Duration::from_secs(10)) { less } else { long }
}

/// Tries again for a moment if another program is using the file, a backup or an antivirus for example.
fn patiently<T>(work: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    waiting(FOR_A_PROGRAM, work)
}

fn waiting<T>(limits: [Duration; 2], mut work: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    const ACCESS_DENIED: i32 = 5;
    const SHARING_VIOLATION: i32 = 32;
    const LOCK_VIOLATION: i32 = 33;
    const DELETE_PENDING: i32 = 303;
    const USER_MAPPED_FILE: i32 = 1224; // what a scanner looking at the file can cause
    let ago = in_the_way().map(|t| t.elapsed());
    let (start, most) = (Instant::now(), patience(limits, ago));
    loop {
        match work() {
            Err(e) if matches!(e.raw_os_error(), Some(ACCESS_DENIED | SHARING_VIOLATION | LOCK_VIOLATION | DELETE_PENDING | USER_MAPPED_FILE)) => {
                if start.elapsed() >= most {
                    *in_the_way() = Some(Instant::now());
                    return Err(e);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            done => return done,
        }
    }
}

/// Within this Gazou: first come, first served, so that only one of its changes at a time competes with
/// those of other windows.
static OURS: Mutex<()> = Mutex::new(());

/// Only one Gazou at a time has this: the file can't be opened twice. Windows lets go of it by itself when
/// a Gazou ends, however it ends.
fn locked(file: &Path) -> io::Result<(File, MutexGuard<'static, ()>)> {
    let ours = OURS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(d) = file.parent() {
        fs::create_dir_all(d)?;
    }
    Ok((turn(file)?, ours))
}

/// Whoever wants the lock first takes the place at the front, waits there, and then gives that place up. Without it, a
/// window that saves one change after the other always found the lock free again at once, and another one could
/// miss it for the whole ten seconds, so its star was lost.
fn turn(file: &Path) -> io::Result<File> {
    let mut how = File::options();
    how.write(true).create(true).truncate(false);
    #[cfg(windows)]
    let _front = {
        use std::os::windows::fs::OpenOptionsExt;
        how.share_mode(0);
        // Gone again as soon as it's let go of: it may write (GENERIC_WRITE) and delete (DELETE), and goes with its handle.
        let mut front = how.clone();
        front.access_mode(0x4001_0000).custom_flags(0x0400_0000);
        waiting(FOR_A_WINDOW, || front.open(file.with_extension("next")))?
    };
    waiting(FOR_A_WINDOW, || how.open(file.with_extension("lock")))
}

fn unread(e: io::Error) -> String {
    note(Problem::RatingsRead, &e);
    crate::words::fill("Couldn't read your picks and stars. {e}", &[("e", &e)])
}

fn unsaved(e: io::Error) -> String {
    note(Problem::RatingsSave, &e);
    crate::words::fill("Couldn't save your picks and stars. {e}", &[("e", &e)])
}

/// What the file holds. None if it's damaged.
fn read(file: &Path) -> io::Result<Option<Store>> {
    match patiently(|| fs::read(file)) {
        Ok(b) => Ok(serde_json::from_slice(&b).ok()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Some(Store::default())),
        Err(e) => Err(e),
    }
}

/// The same, with a damaged file kept aside rather than written over. If that can't be done now, it's left
/// alone. Call it with the lock, so that nobody else is changing the file.
fn read_or_begin(file: &Path) -> io::Result<Store> {
    if let Some(store) = read(file)? {
        return Ok(store);
    }
    patiently(|| keep_aside(file, file))?;
    note(Problem::RatingsDamaged, Detail::None);
    Ok(Store::default())
}

/// Gives a damaged file the first free name: ratings.damaged-1.json, ratings.damaged-2.json and so on.
/// Never one that is taken. `file`: what the names are made from.
fn keep_aside(damaged: &Path, file: &Path) -> io::Result<()> {
    for n in 1..10_000 {
        match rename_new(damaged, &file.with_extension(format!("damaged-{n}.json"))) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            done => return done,
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

/// Renames a file, and fails if the new name is taken. (`fs::rename` would replace the other file.)
#[cfg(windows)]
fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    let (a, b) = (wide(from), wide(to));
    match unsafe { windows_sys::Win32::Storage::FileSystem::MoveFileExW(a.as_ptr(), b.as_ptr(), 0) } {
        0 => Err(io::Error::last_os_error()),
        _ => Ok(()),
    }
}
#[cfg(not(windows))]
fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    fs::hard_link(from, to)?;
    fs::remove_file(from)
}

/// Writes the whole file beside the old one and only then puts it in its place. If Gazou or the PC stops on
/// the way, or the disk is full, the old one is still there. Call it with the lock.
fn save(file: &Path, store: &Store) -> io::Result<()> {
    clear_unfinished(file);
    publish(file, store, |part, bytes| {
        let mut f = patiently(|| File::create_new(part))?;
        // From here the file is this write's own: a failed one leaves no folder names behind.
        let done = f.write_all(bytes).and_then(|()| f.sync_all());
        if done.is_err() {
            drop(f);
            let _ = fs::remove_file(part);
        }
        done
    })
}

/// Removes what writes that never finished left behind, a day later. They hold names of folders.
fn clear_unfinished(file: &Path) {
    let ours = |n: &str| {
        let middle = n.strip_prefix("ratings.").and_then(|n| n.strip_suffix("tmp"));
        middle == Some("") || middle.and_then(|m| m.strip_suffix('.')?.split_once('-')).is_some_and(|(a, b)| [a, b].iter().all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())))
    };
    for e in file.parent().and_then(|d| fs::read_dir(d).ok()).into_iter().flatten().flatten() {
        let old = || e.metadata().ok().filter(|m| m.is_file()).and_then(|m| m.modified().ok()?.elapsed().ok()).is_some_and(|a| a > Duration::from_secs(86_400));
        if e.file_name().to_str().is_some_and(ours) && old() {
            let _ = fs::remove_file(e.path());
        }
    }
}

// Never truncate a previous, interrupted write or a link at the temporary name.
// A failed write stays separate. No other window can publish that partial file.
fn publish(file: &Path, store: &Store, write: impl FnOnce(&Path, &[u8]) -> io::Result<()>) -> io::Result<()> {
    let bytes = serde_json::to_vec(store)?;
    let mut new = file.with_extension("tmp");
    if fs::symlink_metadata(&new).is_ok_and(|m| m.is_file()) {
        let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        new = file.with_extension(format!("{}-{}.tmp", std::process::id(), time.as_nanos()));
    }
    write(&new, &bytes)?;
    patiently(|| fs::rename(&new, file)).inspect_err(|_| drop(fs::remove_file(&new)))
}

/// Makes a change to what the file holds now. Nothing is written if nothing changed.
fn change<T>(file: &Path, f: impl FnOnce(&mut Store) -> T) -> Result<T, String> {
    let _lock = locked(file).map_err(unsaved)?;
    let mut store = read_or_begin(file).map_err(|e| {
        note(Problem::RatingsRead, &e);
        crate::words::fill("Couldn't save your picks and stars, because their file couldn't be read. {e}", &[("e", &e)])
    })?;
    let before = store.folders.clone();
    let out = f(&mut store);
    if store.folders != before {
        save(file, &store).map_err(unsaved)?;
    }
    *in_the_way() = None;
    Ok(out)
}

/// Every damaged file that was kept aside, with the time it was last written.
fn kept_aside(file: &Path) -> Vec<Damaged> {
    // Up to 0.7.0 there was only this name, and the next damaged file replaced it. An older Gazou may still be
    // open, so it gets a name of its own too.
    let old = file.with_extension("damaged.json");
    if old.symlink_metadata().is_ok() {
        let _ = keep_aside(&old, file);
    }
    let names = file.parent().and_then(|d| fs::read_dir(d).ok()).into_iter().flatten().flatten();
    let mut all: Vec<_> = names
        .filter(|e| e.file_name().to_str().is_some_and(|n| n.starts_with("ratings.damaged") && n.ends_with(".json")))
        .map(|e| Damaged {
            written: e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64),
            path: e.path().to_string_lossy().into_owned(),
        })
        .collect();
    all.sort_by(|a, b| (a.written, &a.path).cmp(&(b.written, &b.path)));
    all
}

// ---- for the page ----------------------------------------------------------------------

#[derive(Serialize, PartialEq, Debug)]
pub struct Damaged {
    path: String,
    written: u64,
}

#[derive(Serialize)]
pub struct Marks {
    /// In the folder asked for, by lower-cased file name.
    marks: HashMap<String, Rating>,
    /// Files with picks and stars that were damaged and kept aside. The page says so once for each.
    damaged: Vec<Damaged>,
}

fn file_path(app: &AppHandle) -> Result<PathBuf, String> {
    // Tests point this somewhere of their own.
    if let Some(d) = std::env::var_os("GAZOU_DATA_DIR") {
        return Ok(PathBuf::from(d).join("ratings.json"));
    }
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join("ratings.json"))
}

fn key(p: &str) -> String {
    p.trim_end_matches(['\\', '/']).replace('/', "\\").to_lowercase()
}

fn split(path: &str) -> Result<(String, String), String> {
    let p = Path::new(path);
    let parts = p.parent().zip(p.file_name()).ok_or("Not a file")?;
    Ok((key(&parts.0.to_string_lossy()), parts.1.to_string_lossy().to_lowercase()))
}

fn marks(file: &Path, folder: &str) -> Result<Marks, String> {
    // Reading needs no lock: a new file takes the old one's place in one go.
    let store = match read(file).map_err(unread)? {
        Some(store) => store,
        None => {
            let _lock = locked(file).map_err(unread)?;
            read_or_begin(file).map_err(unread)?
        }
    };
    Ok(Marks { marks: store.folders.get(&key(folder)).cloned().unwrap_or_default(), damaged: kept_aside(file) })
}

// The page asks for changes one after the other (`marksQueue` in App.tsx), so they land in order.

#[tauri::command(async)]
pub fn ratings(app: AppHandle, folder: String) -> Result<Marks, String> {
    marks(&file_path(&app)?, &folder)
}

/// Sets the pick, the stars or both, and leaves the other as it is. Returns what it has now.
#[tauri::command(async)]
pub fn change_rating(app: AppHandle, path: String, flag: Option<u8>, stars: Option<u8>) -> Result<Rating, String> {
    let at = split(&path)?;
    change(&file_path(&app)?, |s| {
        let was = s.get(&at);
        s.set(&at, Rating { flag: flag.unwrap_or(was.flag), stars: stars.unwrap_or(was.stars) });
        s.get(&at)
    })
}

/// Forgets a file's pick and stars, and returns them.
#[tauri::command(async)]
pub fn take_rating(app: AppHandle, path: String) -> Result<Rating, String> {
    let at = split(&path)?;
    change(&file_path(&app)?, |s| {
        let was = s.get(&at);
        s.set(&at, Rating::default());
        was
    })
}

/// A file was moved: its stars go along, and it gets this flag. Returns what it had.
#[tauri::command(async)]
pub fn move_rating(app: AppHandle, from: String, to: String, flag: u8) -> Result<Rating, String> {
    let (from, to) = (split(&from)?, split(&to)?);
    change(&file_path(&app)?, |s| {
        let was = s.get(&from);
        s.set(&from, Rating::default());
        s.set(&to, Rating { flag, ..was });
        was
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Child, Command};

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("gazou-ratings-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }
    fn at(n: &str) -> (String, String) {
        ("c:\\made up".into(), n.into())
    }
    fn star(file: &Path, n: &str, stars: u8) -> Result<(), String> {
        change(file, |s| {
            let was = s.get(&at(n));
            s.set(&at(n), Rating { stars, ..was })
        })
    }
    fn names(d: &Path) -> Vec<String> {
        let mut v: Vec<_> = fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        v.sort();
        v
    }

    #[test]
    fn reads_what_0_7_0_wrote_and_writes_the_same_kind_of_file() {
        let d = folder("old");
        let f = d.join("ratings.json");
        fs::write(&f, r#"{"folders":{"c:\\made up":{"a.jpg":{"flag":1,"stars":4},"b.jpg":{"stars":2}}}}"#).unwrap();
        star(&f, "b.jpg", 3).unwrap();
        let m = marks(&f, "C:/Made up/").unwrap();
        assert_eq!((m.marks["a.jpg"], m.marks["b.jpg"]), (Rating { flag: 1, stars: 4 }, Rating { flag: 0, stars: 3 }));
        let raw: serde_json::Value = serde_json::from_slice(&fs::read(&f).unwrap()).unwrap();
        assert_eq!(raw, serde_json::json!({"folders": {"c:\\made up": {"a.jpg": {"flag": 1, "stars": 4}, "b.jpg": {"flag": 0, "stars": 3}}}}));
        // Nothing left of a picture without marks.
        change(&f, |s| { s.set(&at("a.jpg"), Rating::default()); s.set(&at("b.jpg"), Rating::default()) }).unwrap();
        assert_eq!(fs::read(&f).unwrap(), br#"{"folders":{}}"#);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn every_damaged_file_is_kept() {
        let d = folder("damaged");
        let f = d.join("ratings.json");
        fs::write(d.join("ratings.damaged.json"), "from 0.7.0").unwrap();
        for (n, broken) in ["", "{\"folders\":{\"c:", "\0\0\0\0"].into_iter().enumerate() {
            fs::write(&f, broken).unwrap();
            // Found while reading or while changing.
            if n == 1 { star(&f, "a.jpg", 1).unwrap() } else { assert!(marks(&f, "x").unwrap().marks.is_empty()) }
            assert_eq!(fs::read_to_string(d.join(format!("ratings.damaged-{}.json", [1, 3, 4][n]))).unwrap(), broken);
        }
        // The one 0.7.0 kept was given a name of its own, where a 0.7.0 that is still open can't replace it.
        assert_eq!(marks(&f, "x").unwrap().damaged.len(), 4);
        assert!(!d.join("ratings.damaged.json").exists());
        assert_eq!(fs::read_to_string(d.join("ratings.damaged-2.json")).unwrap(), "from 0.7.0");
        // A healthy one is never moved.
        star(&f, "a.jpg", 2).unwrap();
        assert_eq!(marks(&f, "c:\\made up").unwrap().damaged.len(), 4);
        // Held by another program that doesn't let go: left alone, and nothing new is begun.
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            fs::write(&f, "broken").unwrap();
            let held = File::options().read(true).share_mode(1).open(&f).unwrap();
            assert!(star(&f, "a.jpg", 3).unwrap_err().ends_with("(os error 32)"));
            // The next ones behind it are tried too, but don't take as long.
            assert!(in_the_way().is_some() && star(&f, "a.jpg", 3).is_err());
            // Seen by the number of tries and not by a clock, which a busy PC makes late: no wait at all is one try.
            let tries = |ago: Option<Instant>| {
                let mut n = 0;
                *in_the_way() = ago;
                let _ = waiting([Duration::from_millis(500), Duration::ZERO], || { n += 1; io::Result::<()>::Err(io::Error::from_raw_os_error(32)) });
                n
            };
            // A moment still to come counts as just now, however long this takes.
            assert!(tries(Some(Instant::now() + Duration::from_secs(3600))) == 1 && in_the_way().is_some());
            assert!(tries(None) > 1);
            assert_eq!([None, Some(9), Some(10)].map(|s| patience(FOR_A_PROGRAM, s.map(Duration::from_secs))), [FOR_A_PROGRAM[0], FOR_A_PROGRAM[1], FOR_A_PROGRAM[0]]);
            assert!(FOR_A_PROGRAM[1] <= Duration::from_millis(250));
            drop(held);
            assert_eq!(fs::read_to_string(&f).unwrap(), "broken");
            star(&f, "a.jpg", 3).unwrap();
            // Let go of in time: nobody notices.
            fs::write(&f, "broken").unwrap();
            let held = File::options().read(true).share_mode(1).open(&f).unwrap();
            std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(400)); drop(held) });
            star(&f, "a.jpg", 4).unwrap();
        }
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn what_never_finished_goes_after_a_day() {
        let d = folder("unfinished");
        let f = d.join("ratings.json");
        let (ours, others) = (["ratings.tmp", "ratings.12-345.tmp"], ["ratings.damaged-1.json", "ratings.x-1.tmp", "notes.tmp"]);
        for (n, days) in ours.iter().chain(&others).map(|n| (*n, 2)).chain([("ratings.7-8.tmp", 0)]) {
            fs::write(d.join(n), "{\"fold").unwrap();
            File::options().write(true).open(d.join(n)).unwrap().set_modified(std::time::SystemTime::now() - Duration::from_secs(86_400 * days)).unwrap();
        }
        star(&f, "a.jpg", 1).unwrap();
        assert!(ours.iter().all(|n| !d.join(n).exists()) && others.iter().chain(&["ratings.7-8.tmp"]).all(|n| d.join(n).exists()));
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn if_saving_fails_the_old_file_stays() {
        let d = folder("fails");
        let f = d.join("ratings.json");
        star(&f, "a.jpg", 4).unwrap();
        let before = fs::read(&f).unwrap();
        fs::create_dir(d.join("ratings.tmp")).unwrap();
        assert!(star(&f, "b.jpg", 1).is_err());
        assert_eq!(fs::read(&f).unwrap(), before);
        fs::remove_dir(d.join("ratings.tmp")).unwrap();
        // What a Gazou that ended in the middle left behind isn't in the way.
        fs::write(d.join("ratings.tmp"), "{\"fold").unwrap();
        star(&f, "b.jpg", 1).unwrap();
        assert_eq!(names(&d), ["ratings.json", "ratings.lock", "ratings.tmp"]);
        assert_eq!(fs::read(&f.with_extension("tmp")).unwrap(), b"{\"fold");
        assert_eq!(marks(&f, "c:\\made up").unwrap().marks.len(), 2);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn two_windows_after_a_failed_write() {
        for (case, code) in [("readonly", 5), ("full", 112), ("interrupted", 995)] {
            let dir = std::env::temp_dir().join(format!("gazou-{case}-{}", std::process::id()));
            fs::create_dir(&dir).unwrap();
            let file = dir.join("ratings.json");
            let key = at("shared.jpg");
            star(&file, "shared.jpg", 4).unwrap();
            let good = fs::read(&file).unwrap();
            fs::copy(&file, dir.join("original.json")).unwrap();
            {
                let _first = locked(&file).unwrap();
                let mut store = read_or_begin(&file).unwrap();
                store.set(&key, Rating { flag: 1, stars: 4 });
                let err = publish(&file, &store, |path, bytes| {
                    if code != 5 {
                        File::create_new(path)?.write_all(&bytes[..bytes.len() / 2])?;
                    }
                    Err(io::Error::from_raw_os_error(code))
                }).unwrap_err();
                assert_eq!(err.raw_os_error(), Some(code));
                assert_eq!(fs::read(&file).unwrap(), good);
            }
            // Two contenders, both sharing the real lock and the same photo.
            std::thread::scope(|scope| {
                for (who, stars) in [("first", true), ("second", false)] {
                    let (file, key) = (&file, &key);
                    scope.spawn(move || {
                        change(file, |s| {
                            fs::copy(file, file.with_extension(who)).unwrap();
                            let was = s.get(key);
                            s.set(key, if stars { Rating { stars: 5, ..was } } else { Rating { flag: 1, ..was } });
                        }).unwrap();
                    });
                }
            });
            assert_eq!(read_or_begin(&file).unwrap().get(&key), Rating { flag: 1, stars: 5 });
            if code != 5 { assert!(read(&file.with_extension("tmp")).unwrap().is_none()); }
            let _ = fs::remove_dir_all(&dir); // kept only when the test fails, to look at
        }
    }

    /// Counts turns, not time, so it says the same on a busy PC.
    #[test]
    fn a_window_that_saves_and_saves_lets_others_in() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
        let d = folder("turns");
        let f = d.join("ratings.json");
        let (turns, done) = (AtomicUsize::new(0), AtomicBool::new(false));
        let mut waited = Vec::new();
        std::thread::scope(|s| {
            s.spawn(|| while !done.load(SeqCst) {
                let _lock = turn(&f).unwrap();
                turns.fetch_add(1, SeqCst);
                std::thread::sleep(Duration::from_millis(5));
            });
            for _ in 0..20 {
                // The other window has it, or had it just now.
                let before = turns.load(SeqCst);
                while turns.load(SeqCst) == before { std::thread::yield_now(); }
                let got = turn(&f);
                waited.push(if got.is_ok() { turns.load(SeqCst) - before } else { usize::MAX });
                if got.is_err() { break; }
            }
            done.store(true, SeqCst);
        });
        // The one that was waited for, one that was at the front already, and one between counting and asking.
        // On a busy PC this one may be held up in between, before it has asked: so what most of them took counts.
        waited.sort_unstable();
        assert!(waited[waited.len() / 2] <= 4 && *waited.last().unwrap() < usize::MAX, "turns of the other window while this one waited: {waited:?}");
        assert_eq!(names(&d), ["ratings.lock"], "the place at the front leaves nothing behind");
        fs::remove_dir_all(&d).unwrap();
    }

    /// Not a test of its own: the other programs of the next test.
    #[test]
    #[ignore = "started by many_programs_at_once"]
    fn one_of_many_programs() {
        let (Ok(f), Ok(who)) = (std::env::var("GAZOU_TEST_RATINGS"), std::env::var("GAZOU_TEST_WHO")) else { return };
        let f = Path::new(&f);
        for n in 0..60u8 {
            star(f, &format!("{who}-{n}.jpg"), n % 5 + 1).unwrap();
            // One picture that all of them change: this one its stars, that one its flag.
            change(f, |s| {
                let was = s.get(&at("shared.jpg"));
                s.set(&at("shared.jpg"), if who == "0" { Rating { flag: 1, ..was } } else { Rating { stars: 5, ..was } });
            })
            .unwrap();
        }
    }

    #[test]
    fn many_programs_at_once() {
        let d = folder("many");
        let f = d.join("ratings.json");
        let start = |who: &str| -> Child {
            Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", "--nocapture", "ratings::tests::one_of_many_programs"])
                .env("GAZOU_TEST_RATINGS", &f)
                .env("GAZOU_TEST_WHO", who)
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap()
        };
        let mut all: Vec<_> = (0..4).map(|n| start(&n.to_string())).collect();
        // Others are ended in the middle of it, as Task Manager would.
        for n in 0..12 {
            let mut c = start(&format!("ended{n}"));
            std::thread::sleep(Duration::from_millis(40 + n * 9));
            let _ = c.kill();
            c.wait().unwrap();
            // The file is whole at every moment.
            assert!(read(&f).unwrap().is_some());
        }
        for c in &mut all {
            assert!(c.wait().unwrap().success());
        }
        let m = marks(&f, "c:\\made up").unwrap();
        for who in 0..4 {
            for n in 0..60 {
                assert_eq!(m.marks.get(&format!("{who}-{n}.jpg")).map(|r| r.stars), Some(n % 5 + 1), "{who}-{n}");
            }
        }
        assert_eq!(m.marks["shared.jpg"], Rating { flag: 1, stars: 5 });
        assert!(m.damaged.is_empty());
        fs::remove_dir_all(&d).unwrap();
    }
}
