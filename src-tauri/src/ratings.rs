//! Picks, rejects and star ratings, for sorting through photos.
//!
//! They're kept in Gazou's own data folder (ratings.json), by folder and file name, and never
//! written into the photos themselves.

use crate::problem_list::Problem;
use crate::problems::Detail;
use crate::trouble::note;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{AppHandle, Manager, State};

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

/// When ratings.json was last written, and its size. Every open Gazou window is its own program, so
/// another one may have changed the file.
type Stamp = Option<(std::time::SystemTime, u64)>;
fn stamp(p: &Path) -> Stamp {
    let m = std::fs::metadata(p).ok()?;
    Some((m.modified().ok()?, m.len()))
}

#[derive(Default)]
pub struct Ratings(Mutex<Option<(Stamp, Store)>>);

fn unread(e: std::io::Error) -> String {
    note(Problem::RatingsRead, &e);
    format!("Couldn't read your picks and stars. {e}")
}

fn read(p: &Path) -> Result<Store, String> {
    match std::fs::read(p) {
        Ok(b) => serde_json::from_slice(&b).or_else(|_| {
            // Damaged: kept aside rather than written over. If that can't be done now, it's left alone.
            match std::fs::rename(p, p.with_extension("damaged.json")) {
                Ok(()) => note(Problem::RatingsDamaged, Detail::None),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(unread(e)),
            }
            Ok(Store::default())
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Store::default()),
        Err(e) => Err(unread(e)),
    }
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

fn split(path: &str) -> Option<(String, String)> {
    let p = Path::new(path);
    Some((key(&p.parent()?.to_string_lossy()), p.file_name()?.to_string_lossy().to_lowercase()))
}

fn with<T>(app: &AppHandle, state: &Ratings, f: impl FnOnce(&mut Store, &Path) -> T) -> Result<T, String> {
    let mut guard = state.0.lock().unwrap_or_else(|e| e.into_inner());
    let p = file_path(app)?;
    let now = stamp(&p);
    let store = match guard.take() {
        Some((was, store)) if was == now => store,
        _ => read(&p)?,
    };
    let (was, store) = guard.insert((now, store));
    let out = f(store, &p);
    *was = stamp(&p);
    Ok(out)
}

/// Ratings in `folder`, by lower-cased file name.
#[tauri::command]
pub fn ratings(app: AppHandle, state: State<Ratings>, folder: String) -> Result<HashMap<String, Rating>, String> {
    with(&app, &state, |s, _| s.folders.get(&key(&folder)).cloned().unwrap_or_default())
}

#[tauri::command]
pub fn set_rating(app: AppHandle, state: State<Ratings>, path: String, rating: Rating) -> Result<(), String> {
    let (dir, name) = split(&path).ok_or("Not a file")?;
    with(&app, &state, |s, file| {
        let f = s.folders.entry(dir.clone()).or_default();
        if rating == Rating::default() {
            f.remove(&name);
            if f.is_empty() {
                s.folders.remove(&dir);
            }
        } else {
            f.insert(name, Rating { flag: rating.flag.min(2), stars: rating.stars.min(5) });
        }
        // Written while still holding the lock, so two quick changes can't land out of order.
        let bytes = serde_json::to_vec(s).map_err(|e| e.to_string())?;
        let failed = |e: std::io::Error| {
            note(Problem::RatingsSave, &e);
            e.to_string()
        };
        if let Some(d) = file.parent() {
            std::fs::create_dir_all(d).map_err(failed)?;
        }
        let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
        std::fs::write(&tmp, bytes).map_err(failed)?;
        std::fs::rename(&tmp, file).map_err(failed)
    })?
}
