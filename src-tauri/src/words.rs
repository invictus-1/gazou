//! What Gazou's Rust half says, in the language of whoever reads it. The English text is the key; a missing
//! translation stays English. `lang/*.json` hold the rest, `words_list.rs` finds every key and checks them. The page
//! has its own (`src/words.ts`, `src/lang`), and the setup uses this same file with the texts of its own folder.
//!
//! In a key, `{name}` is a place to fill, and what follows `||` is a hint for translators that nobody sees.

// Gazou and its setup each use their own part of it.
#![allow(dead_code)]

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    De,
    Es,
    Ru,
    Zh,
    Ja,
    Ko,
}

impl Lang {
    pub const ALL: [Self; 7] = [Self::En, Self::De, Self::Es, Self::Ru, Self::Zh, Self::Ja, Self::Ko];

    pub fn tag(self) -> &'static str {
        ["en", "de", "es", "ru", "zh", "ja", "ko"][self as usize]
    }

    /// `de`, `de-AT` or `zh_Hans_CN`. None if Gazou doesn't speak it.
    pub fn from_tag(tag: &str) -> Option<Self> {
        let first = tag.split(['-', '_', '.']).next().unwrap_or("");
        Self::ALL.into_iter().find(|l| l.tag().eq_ignore_ascii_case(first))
    }

    /// The language Windows itself is shown in.
    #[cfg(windows)]
    fn of_system() -> Self {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        Self::from_id(unsafe { GetUserDefaultUILanguage() })
    }
    #[cfg(not(windows))]
    fn of_system() -> Self {
        let set = ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().filter_map(|v| std::env::var(v).ok()).find(|v| !v.is_empty());
        set.and_then(|v| Self::from_tag(&v)).unwrap_or(Self::En)
    }

    /// The lower ten bits of Windows' number are the language, the others where it's spoken.
    fn from_id(id: u16) -> Self {
        match id & 0x3ff {
            0x07 => Self::De,
            0x0a => Self::Es,
            0x19 => Self::Ru,
            0x04 => Self::Zh,
            0x11 => Self::Ja,
            0x12 => Self::Ko,
            _ => Self::En,
        }
    }

    /// Its texts, as they stand in the file.
    fn file(self) -> &'static str {
        match self {
            Self::En => "{}",
            Self::De => include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/lang/de.json")),
            Self::Es => include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/lang/es.json")),
            Self::Ru => include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/lang/ru.json")),
            Self::Zh => include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/lang/zh.json")),
            Self::Ja => include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/lang/ja.json")),
            Self::Ko => include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/lang/ko.json")),
        }
    }

    /// How many forms a counted thing has, and which one belongs to `n`. The page has the same (`src/words.ts`).
    pub fn forms(self) -> usize {
        match self {
            Self::Ru => 3,
            Self::Zh | Self::Ja | Self::Ko => 1,
            _ => 2,
        }
    }
    fn form(self, n: usize) -> usize {
        match self {
            Self::Ru if n % 10 == 1 && n % 100 != 11 => 0,
            Self::Ru if (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100)) => 1,
            Self::Ru => 2,
            Self::Zh | Self::Ja | Self::Ko => 0,
            _ => (n != 1) as usize,
        }
    }
}

/// The system's language. A test that drives the real app says which one (`GAZOU_E2E_LANG`, else English), so what it
/// reads never depends on the PC it runs on.
pub fn system() -> Lang {
    match std::env::var_os("GAZOU_E2E_DEBUG_PORT") {
        Some(_) => std::env::var("GAZOU_E2E_LANG").ok().and_then(|t| Lang::from_tag(&t)).unwrap_or(Lang::En),
        None => Lang::of_system(),
    }
}

#[cfg(not(test))]
mod now {
    use super::Lang;
    use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

    static NOW: AtomicU8 = AtomicU8::new(0);

    pub fn set(l: Lang) {
        NOW.store(l as u8, Relaxed);
    }
    pub fn lang() -> Lang {
        Lang::ALL[NOW.load(Relaxed) as usize]
    }
}
/// Tests run side by side, so each has its own, English to begin with.
#[cfg(test)]
mod now {
    use super::Lang;
    use std::cell::Cell;

    thread_local!(static NOW: Cell<Lang> = const { Cell::new(Lang::En) });

    pub fn set(l: Lang) {
        NOW.set(l);
    }
    pub fn lang() -> Lang {
        NOW.get()
    }
}
pub use now::{lang, set};

enum Said {
    One(&'static str),
    Counted(Vec<&'static str>),
}
type Table = HashMap<String, Said>;

/// Each is read once, when its language is first used, and then kept.
fn table(l: Lang) -> &'static Table {
    static TABLES: [OnceLock<Table>; Lang::ALL.len()] = [const { OnceLock::new() }; Lang::ALL.len()];
    TABLES[l as usize].get_or_init(|| {
        let keep = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let all: serde_json::Map<String, serde_json::Value> = serde_json::from_str(l.file()).unwrap_or_default();
        let said = |v| match v {
            serde_json::Value::String(s) => Some(Said::One(keep(s))),
            serde_json::Value::Array(a) => Some(Said::Counted(a.into_iter().filter_map(|f| f.as_str().map(|f| keep(f.into()))).collect())),
            _ => None,
        };
        all.into_iter().filter_map(|(k, v)| Some((k, said(v)?))).collect()
    })
}

/// What is shown of a key in English.
fn plain(key: &str) -> &str {
    key.split_once("||").map_or(key, |(text, _)| text)
}

/// Marks a text that is translated later, where it's shown.
pub const fn key(text: &'static str) -> &'static str {
    text
}

pub fn tr(key: &'static str) -> &'static str {
    match table(lang()).get(key) {
        Some(Said::One(text)) => text,
        _ => plain(key),
    }
}

/// `fill("Can't open {name}. {why}", &[("name", &name), ("why", &e)])`
pub fn fill(key: &'static str, with: &[(&str, &dyn Display)]) -> String {
    put(tr(key), with)
}

/// The same with a number `{n}`, in the form that fits it. English has one form for all numbers here.
pub fn count(key: &'static str, n: usize, with: &[(&str, &dyn Display)]) -> String {
    let l = lang();
    let text = match table(l).get(key) {
        Some(Said::Counted(forms)) => forms.get(l.form(n)).or(forms.last()).copied(),
        _ => None,
    };
    let mut all = with.to_vec();
    all.push(("n", &n));
    put(text.unwrap_or(plain(key)), &all)
}

/// Fills the places of a text. What is put in is never looked at again: a file may be called `{n}`.
fn put(text: &str, with: &[(&str, &dyn Display)]) -> String {
    let mut out = String::with_capacity(text.len() + 32);
    let mut rest = text;
    while let Some(at) = rest.find('{') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        match rest.find('}').and_then(|end| Some((end, with.iter().find(|w| w.0 == &rest[1..end])?))) {
            Some((end, w)) => {
                out += &w.1.to_string();
                rest = &rest[end + 1..];
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

/// Whole sentences, one after the other.
pub fn sentences(all: &[String]) -> String {
    all.join(if matches!(lang(), Lang::Zh | Lang::Ja) { "" } else { " " })
}

/// The language and all of its texts for a page, as JSON that can stand in a script.
pub fn json(l: Lang) -> String {
    format!(r#"{{"lang":"{}","table":{}}}"#, l.tag(), l.file().trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_are_found() {
        for (tag, l) in [("de-AT", Some(Lang::De)), ("zh-TW", Some(Lang::Zh)), ("zh_Hans_CN", Some(Lang::Zh)), ("KO", Some(Lang::Ko)), ("en-GB", Some(Lang::En)), ("pt-BR", None), ("", None), ("deu", None)] {
            assert_eq!(Lang::from_tag(tag), l, "{tag}");
        }
        // de-AT, es-MX, ru-RU, zh-TW, ja-JP, ko-KR, pt-BR and en-US, as Windows numbers them.
        for (id, l) in [(0x0c07, Lang::De), (0x080a, Lang::Es), (0x0419, Lang::Ru), (0x0404, Lang::Zh), (0x0411, Lang::Ja), (0x0412, Lang::Ko), (0x0416, Lang::En), (0x0409, Lang::En)] {
            assert_eq!(Lang::from_id(id), l);
        }
    }

    #[test]
    fn russian_counts_by_the_last_digits() {
        assert_eq!([1, 21, 101, 2, 4, 22, 0, 5, 11, 12, 14, 111].map(|n| Lang::Ru.form(n)), [0, 0, 0, 1, 1, 1, 2, 2, 2, 2, 2, 2]);
        assert_eq!([0, 1, 2].map(|n| Lang::De.form(n)), [1, 0, 1]);
        assert_eq!([0, 1, 2].map(|n| Lang::Ja.form(n)), [0, 0, 0]);
    }

    #[test]
    fn places_are_filled_once() {
        assert_eq!(put("{a} of {b}, {c}", &[("a", &"{b}"), ("b", &2)]), "{b} of 2, {c}");
        assert_eq!(put("100 { {}", &[]), "100 { {}");
        assert_eq!(fill("Open||made up", &[]), "Open");
        assert_eq!(count("{n} made-up things", 3, &[]), "3 made-up things");
    }

    #[test]
    fn a_page_can_read_every_table() {
        for l in Lang::ALL {
            let v: serde_json::Value = serde_json::from_str(&json(l)).unwrap();
            assert!(v["lang"] == l.tag() && v["table"].is_object());
        }
    }
}
