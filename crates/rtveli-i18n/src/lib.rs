//! Translations, keyed by the English text, per thread: `tr("Settings")` is the word for Settings in the
//! language in use, or "Settings" itself where that language has none yet. Placeholders are
//! named: `trf("Goes to {name}.", &[("name", "Ada")])`.
//!
//! Each language is a JSON object in `locales/<id>.json` at the repository's top, from the English
//! to its words; the desktop app builds them in, and the server serves them to the web client.
//! `locales/template.json` lists every string the clients translate, kept current by a test: copy
//! it to start a language. See `locales/README.md`.

use std::cell::RefCell;
use std::collections::HashMap;

/// A language Rtveli speaks: its id ("en", "ka"), its own name, and its words.
#[derive(Clone, Copy, Debug)]
pub struct Language {
    pub id: &'static str,
    /// As its speakers write it: "English", "ქართული".
    pub name: &'static str,
    json: &'static str,
}

/// Every language, English first. Adding one: its JSON file in `locales/`, and a line here.
pub const LANGUAGES: &[Language] = &[Language { id: "en", name: "English", json: "{}" }];

thread_local! {
    /// The words in use on this thread (the window's, or a test's); none for English.
    static CURRENT: RefCell<Option<Words>> = const { RefCell::new(None) };
}

#[derive(Clone, Debug, Default)]
struct Words {
    map: HashMap<String, String>,
    /// For tests: every string comes back marked, to see what goes through here.
    marked: bool,
}

/// The language with this id, if Rtveli has it.
pub fn language(id: &str) -> Option<&'static Language> {
    let base = id.split(['-', '_', '.']).next().unwrap_or(id).to_lowercase();
    LANGUAGES.iter().find(|l| l.id == base)
}

/// The language to use: the one chosen, else the first of the system's that Rtveli has, else
/// English.
pub fn pick(chosen: Option<&str>, system: &[String]) -> &'static Language {
    chosen.and_then(language).or_else(|| system.iter().find_map(|s| language(s))).unwrap_or(&LANGUAGES[0])
}

/// The system's languages, best first, from the environment (`LC_ALL`, `LC_MESSAGES`, `LANG`,
/// `LANGUAGE`).
pub fn system_languages() -> Vec<String> {
    let mut out = Vec::new();
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(value) = std::env::var(var)
            && !value.is_empty()
            && value != "C"
            && value != "POSIX"
        {
            out.push(value);
        }
    }
    if let Ok(list) = std::env::var("LANGUAGE") {
        out.extend(list.split(':').filter(|l| !l.is_empty()).map(String::from));
    }
    out
}

/// Use this language's words from now on.
pub fn use_language(language: &Language) {
    let map: HashMap<String, String> = serde_json::from_str(language.json).unwrap_or_default();
    let words = Words { map: map.into_iter().filter(|(_, v)| !v.trim().is_empty()).collect(), marked: false };
    CURRENT.with(|c| *c.borrow_mut() = Some(words));
}

/// Mark every string that goes through [`tr`] as ⟦this⟧, to check what's translatable (tests).
pub fn use_marked() {
    CURRENT.with(|c| *c.borrow_mut() = Some(Words { map: HashMap::new(), marked: true }));
}

/// The words for `text` in the language in use.
pub fn tr(text: &str) -> String {
    CURRENT.with(|c| match c.borrow().as_ref() {
        Some(words) if words.marked => format!("\u{27e6}{text}\u{27e7}"),
        Some(words) => words.map.get(text).cloned().unwrap_or_else(|| text.to_string()),
        None => text.to_string(),
    })
}

/// [`tr`], then each `{name}` in it replaced with its value.
pub fn trf(text: &str, args: &[(&str, &str)]) -> String {
    let mut out = tr(text);
    for (name, value) in args {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

/// Marks a string to translate where it's defined, for one translated where it's shown:
/// `const TITLE: &str = mark("Settings");` then `tr(TITLE)`. It finds its way into the template.
pub const fn mark(text: &'static str) -> &'static str {
    text
}

/// The JSON for a language's words, as the web client loads it.
pub fn words_json(id: &str) -> Option<&'static str> {
    LANGUAGES.iter().find(|l| l.id == id).map(|l| l.json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_are_picked_chosen_first_then_the_systems_then_english() {
        assert_eq!(pick(None, &[]).id, "en");
        assert_eq!(pick(Some("en"), &["xx".into()]).id, "en");
        assert_eq!(pick(None, &["en_GB.UTF-8".into()]).id, "en");
        assert_eq!(pick(Some("zz"), &["yy-YY".into()]).id, "en", "nothing Rtveli has: English");
        assert_eq!(language("EN-us").map(|l| l.id), Some("en"));
        assert_eq!(words_json("en"), Some("{}"));
    }

    #[test]
    fn placeholders_are_filled_after_translating() {
        assert_eq!(trf("Goes to {name}, who leads.", &[("name", "Ada")]), "Goes to Ada, who leads.");
    }
}
