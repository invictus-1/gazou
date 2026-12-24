//! Finds every text that goes through `words` and holds the translations against them. In Gazou these are the texts
//! of `src-tauri/src`, in its setup those of its own source and its page. (Gazou's page: `tests/page/words.test.mjs`.)
//! The texts without a translation: `cargo test nothing_is_left_in_english`.

use crate::words::Lang;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::Path;

/// Every text, and whether it's a counted one.
type Used = BTreeMap<String, bool>;

/// A quoted text at the start of `s`, and where it ends.
fn quoted(s: &str) -> Option<(String, usize)> {
    let quote = s.chars().next().filter(|c| "\"'`".contains(*c))?;
    let mut out = String::new();
    let mut signs = s.char_indices().skip(1);
    while let Some((at, c)) = signs.next() {
        match c {
            _ if c == quote => return Some((out, at + 1)),
            '\\' => out.push(match signs.next()?.1 { 'n' => '\n', other => other }),
            _ => out.push(c),
        }
    }
    None
}

/// The texts in calls of these names: `name("text"`. What a call is given in another way has to be marked where it
/// stands, with `key`.
fn calls(code: &str, names: &[(&str, bool)], used: &mut Used) {
    for (name, counted) in names {
        let call = format!("{name}(");
        for (at, _) in code.match_indices(&call) {
            let line = &code[code[..at].rfind('\n').map_or(0, |n| n + 1)..at];
            let other = code[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || "_.$".contains(c));
            if other || line.trim_start().starts_with("//") || line.trim_end().ends_with("fn") {
                continue;
            }
            if let Some((text, _)) = quoted(code[at + call.len()..].trim_start()) {
                *used.entry(text).or_default() |= counted;
            }
        }
    }
}

fn used() -> Used {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut used = Used::new();
    for f in std::fs::read_dir(root.join("src")).unwrap().flatten().map(|f| f.path()).filter(|f| f.extension().is_some_and(|e| e == "rs") && !f.ends_with("words_list.rs")) {
        let code = std::fs::read_to_string(&f).unwrap().replace("\r\n", "\n");
        // The tests of a file stand at its end, with made-up texts.
        let code = code.split("#[cfg(test)]\nmod tests").next().unwrap();
        calls(code, &[("tr", false), ("fill", false), ("key", false), ("count", true)], &mut used);
        // The list of what can go wrong has the same form in all apps, so it doesn't know `words`.
        let mut list = code.split_once("crate::problems! {").map_or("", |(_, l)| l);
        while let Some(at) = list.find('"') {
            let (text, len) = quoted(&list[at..]).unwrap();
            used.entry(text).or_default();
            list = &list[at + len..];
        }
    }
    // The setup's page.
    let ui = root.join("../ui");
    if let (Ok(html), Ok(js)) = (std::fs::read_to_string(ui.join("index.html")), std::fs::read_to_string(ui.join("app.js"))) {
        calls(&js, &[("t", false)], &mut used);
        let body = html.split_once("<body>").unwrap().1;
        for part in body.split('>').skip(1).filter_map(|p| p.split_once('<')).map(|p| p.0).chain(body.split("aria-label=\"").skip(1).filter_map(|p| p.split_once('"')).map(|p| p.0)) {
            let text = part.split_whitespace().collect::<Vec<_>>().join(" ");
            if !["", "Gazou", "0%"].contains(&text.as_str()) {
                used.entry(text).or_default();
            }
        }
    }
    used
}

fn table(l: Lang) -> Map<String, Value> {
    serde_json::from_value(serde_json::from_str::<Value>(&crate::words::json(l)).unwrap()["table"].clone()).unwrap()
}

/// `{n}` and the like, in order.
fn places(text: &str) -> Vec<&str> {
    let mut all: Vec<_> = text.split("||").next().unwrap().split('{').skip(1).filter_map(|p| p.split_once('}')).map(|p| p.0).collect();
    all.sort_unstable();
    all
}

/// What is wrong in one language's file.
fn faults(l: Lang, table: &Map<String, Value>, used: &Used) -> Vec<String> {
    let mut wrong = Vec::new();
    for (key, value) in table {
        let mut say = |what: &str| wrong.push(format!("{}: {key:?} {what}", l.tag()));
        let forms: Vec<&str> = match (used.get(key), value) {
            (None, _) => { say("isn't used anywhere"); continue }
            (Some(false), Value::String(s)) => vec![s],
            (Some(true), Value::Array(a)) if a.len() == l.forms() => a.iter().filter_map(Value::as_str).collect(),
            (Some(counted), _) => { say(if *counted { "needs all its forms" } else { "needs one text" }); continue }
        };
        for f in forms {
            // "One more" may leave out the number.
            let without = |text| places(text).into_iter().filter(|p| used[key] == false || *p != "n").collect::<Vec<_>>();
            if f.trim().is_empty() { say("is empty") }
            if without(key) != without(f) { say(&format!("has other places in {f:?}")) }
            if f.contains("||") { say("still has the hint") }
            if key.matches("**").count() != f.matches("**").count() { say("has other bold parts") }
        }
    }
    wrong
}

#[test]
fn translations_fit_what_is_used() {
    let used = used();
    assert!(used.len() > 50, "only {} texts found", used.len());
    let wrong: Vec<String> = Lang::ALL.iter().flat_map(|l| faults(*l, &table(*l), &used)).collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn nothing_is_left_in_english() {
    let used = used();
    let left: Vec<_> = Lang::ALL[1..].iter().flat_map(|l| {
        let table = table(*l);
        used.keys().filter(|k| !table.contains_key(*k)).map(|k| format!("{}: {k:?}", l.tag())).collect::<Vec<_>>()
    }).collect();
    assert!(left.is_empty(), "{} left of {} texts\n{}", left.len(), used.len(), left.join("\n"));
}

#[test]
fn faults_are_seen() {
    let used: Used = [("Save {file}", false), ("{n} pages", true), ("Open", false)].map(|(k, c)| (k.to_string(), c)).into();
    let count = |l, v: Value| faults(l, v.as_object().unwrap(), &used).len();
    use serde_json::json;
    assert_eq!(count(Lang::De, json!({ "Open": "Öffnen", "Save {file}": "{file} speichern", "{n} pages": ["Eine Seite", "{n} Seiten"] })), 0);
    assert_eq!(count(Lang::De, json!({ "Open": "", "Save {file}": "{name} speichern", "{n} pages": ["{n} Seiten"], "Gone": "Weg" })), 4);
    assert_eq!(count(Lang::Ru, json!({ "{n} pages": ["{n} a", "{n} b", "{n} c"] })) + count(Lang::Ja, json!({ "{n} pages": ["{n} a"] })), 0);
    let mut got = Used::new();
    calls("tr(\"One\") ctx.tr(\"No\") str(\"No\") fill(\n  \"Two \\\"{a}\\\"\", x) tr(name) // later\n// tr(\"No\")\nfn tr(\"No\")", &[("tr", false), ("fill", false)], &mut got);
    assert_eq!(got.into_keys().collect::<Vec<_>>(), ["One", "Two \"{a}\""]);
}
