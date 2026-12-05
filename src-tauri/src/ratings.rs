//! Picks, rejects and star ratings, for sorting through photos.
//!
//! They're kept in Gazou's own data folder (ratings.json), by folder and file name, and never
//! written into the photos themselves.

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

#[derive(Default)]
pub struct Ratings(Mutex<Option<(PathBuf, Store)>>);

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
    let mut guard = state.0.lock().map_err(|_| "busy")?;
    if guard.is_none() {
        let p = file_path(app)?;
        let store = std::fs::read(&p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        *guard = Some((p, store));
    }
    let (p, store) = guard.as_mut().unwrap();
    Ok(f(store, p))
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
        if let Some(d) = file.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let tmp = file.with_extension("json.tmp");
        std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, file).map_err(|e| e.to_string())
    })?
}
