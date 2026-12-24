//! The language chosen in Settings: `language.json` in Gazou's config folder. Without one, or with one that can't be
//! read or that Gazou doesn't speak, it is the language of Windows.

use crate::words::{self, Lang};
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

fn file(app: &AppHandle) -> Option<PathBuf> {
    // Tests point this somewhere of their own.
    let dir = std::env::var_os("GAZOU_DATA_DIR").map(PathBuf::from).filter(|d| d.is_absolute()).or_else(|| app.path().app_config_dir().ok());
    dir.map(|d| d.join("language.json"))
}

fn chosen(file: &Path) -> Option<Lang> {
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    Lang::from_tag(saved.get("language")?.as_str()?)
}

/// `None` is "Same as Windows", which is kept as an empty name.
fn choose(file: &Path, l: Option<Lang>) -> std::io::Result<()> {
    if l.is_none() && !file.try_exists()? {
        return Ok(());
    }
    crate::winstate::write(file, &serde_json::to_vec(&serde_json::json!({ "language": l.map_or("", Lang::tag) }))?)
}

pub fn start(app: &AppHandle) {
    words::set(file(app).and_then(|f| chosen(&f)).unwrap_or_else(words::system));
}

/// Tells the page before anything of it runs.
pub fn script() -> String {
    format!("window.__gazouLang = \"{}\";", words::lang().tag())
}

#[derive(Serialize)]
pub struct Language {
    /// What is chosen in Settings, or "" for the language of Windows.
    choice: &'static str,
    lang: &'static str,
}

#[tauri::command(async)]
pub fn language(app: AppHandle) -> Language {
    Language { choice: file(&app).and_then(|f| chosen(&f)).map_or("", Lang::tag), lang: words::lang().tag() }
}

#[tauri::command(async)]
pub fn set_language(app: AppHandle, choice: String) -> Result<Language, String> {
    let l = Lang::from_tag(&choice);
    file(&app).ok_or_else(String::new).and_then(|f| choose(&f, l).map_err(|e| e.to_string())).map_err(|e| {
        words::fill("Couldn't save the language. {e}", &[("e", &e)])
    })?;
    words::set(l.unwrap_or_else(words::system));
    Ok(Language { choice: l.map_or("", Lang::tag), lang: words::lang().tag() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choice_is_kept_and_a_damaged_one_is_none() {
        let dir = std::env::temp_dir().join(format!("gazou-language-{}", std::process::id()));
        let f = dir.join("language.json");
        assert_eq!(chosen(&f), None);
        choose(&f, None).unwrap();
        assert!(!f.exists(), "nothing chosen, nothing written");
        for l in Lang::ALL {
            choose(&f, Some(l)).unwrap();
            assert_eq!(chosen(&f), Some(l));
        }
        choose(&f, None).unwrap();
        assert_eq!(chosen(&f), None);
        for broken in ["", "{\"language\":\"d", "[]", "{\"language\":7}", "{\"language\":\"pt\"}", "\0\0\0"] {
            std::fs::write(&f, broken).unwrap();
            assert_eq!(chosen(&f), None, "{broken:?}");
        }
        choose(&f, Some(Lang::Ja)).unwrap();
        assert!(chosen(&f) == Some(Lang::Ja) && std::fs::read_dir(&dir).unwrap().count() == 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
