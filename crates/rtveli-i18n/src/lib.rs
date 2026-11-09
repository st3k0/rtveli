//! Translations, keyed by the English text, per thread: `tr("Settings")` is the word for Settings in the
//! language in use, or "Settings" itself where that language has none yet. Placeholders are
//! named: `trf("Goes to {name}.", &[("name", "Ada")])`. Counts pick their plural form:
//! `trn(n, "{n} task", "{n} tasks", &[])`, by the language's own rules (Georgian has two forms,
//! Russian four).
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
    /// The language's id, for its plural rules.
    id: &'static str,
    map: HashMap<String, Entry>,
    /// For tests: every string comes back marked, to see what goes through here.
    marked: bool,
}

/// A string's words: one text, or (for a count) a text per plural form, by the form's CLDR name
/// (`zero`, `one`, `two`, `few`, `many`, `other`).
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(untagged)]
enum Entry {
    Text(String),
    Forms(HashMap<String, String>),
}

impl Entry {
    fn is_empty(&self) -> bool {
        match self {
            Entry::Text(text) => text.trim().is_empty(),
            Entry::Forms(forms) => forms.values().all(|text| text.trim().is_empty()),
        }
    }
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
    let map: HashMap<String, Entry> = serde_json::from_str(language.json).unwrap_or_default();
    let words = Words { id: language.id, map: map.into_iter().filter(|(_, v)| !v.is_empty()).collect(), marked: false };
    CURRENT.with(|c| *c.borrow_mut() = Some(words));
}

/// Mark every string that goes through [`tr`] as ⟦this⟧, to check what's translatable (tests).
pub fn use_marked() {
    CURRENT.with(|c| *c.borrow_mut() = Some(Words { id: "en", map: HashMap::new(), marked: true }));
}

/// The words for `text` in the language in use.
pub fn tr(text: &str) -> String {
    CURRENT.with(|c| match c.borrow().as_ref() {
        Some(words) if words.marked => format!("\u{27e6}{text}\u{27e7}"),
        Some(words) => match words.map.get(text) {
            Some(Entry::Text(said)) => said.clone(),
            _ => text.to_string(),
        },
        None => text.to_string(),
    })
}

/// [`tr`], then each `{name}` in it replaced with its value.
pub fn trf(text: &str, args: &[(&str, &str)]) -> String {
    fill(tr(text), args)
}

fn fill(mut text: String, args: &[(&str, &str)]) -> String {
    for (name, value) in args {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

/// A count's words: `trn(3, "{n} task", "{n} tasks", &[])` is "3 tasks". The language's form for
/// `n` is picked by its plural rules; `{n}` is the count (unless `args` gives an `n` of its own,
/// such as "1,204"), and the other placeholders are filled as in [`trf`]. Translations are keyed
/// by the English `other` form.
pub fn trn(n: u64, one: &str, other: &str, args: &[(&str, &str)]) -> String {
    let english = if n == 1 { one } else { other };
    let text = CURRENT.with(|c| match c.borrow().as_ref() {
        Some(words) if words.marked => format!("\u{27e6}{english}\u{27e7}"),
        Some(words) => match words.map.get(other) {
            Some(Entry::Text(said)) => said.clone(),
            Some(Entry::Forms(forms)) => forms
                .get(plural(words.id, n))
                .or_else(|| forms.get("other"))
                .filter(|said| !said.trim().is_empty())
                .cloned()
                .unwrap_or_else(|| english.to_string()),
            None => english.to_string(),
        },
        None => english.to_string(),
    });
    let count = n.to_string();
    let text = if args.iter().any(|(name, _)| *name == "n") { text } else { text.replace("{n}", &count) };
    fill(text, args)
}

/// The CLDR plural form of a whole number in a language: "one", "few", "other"…
pub fn plural(id: &str, n: u64) -> &'static str {
    let (n10, n100) = (n % 10, n % 100);
    match id {
        // One form for every count.
        "ja" | "zh" | "ko" | "vi" | "th" | "id" | "ms" | "lo" | "my" => "other",
        // 0 and 1 are both "one".
        "fr" | "hi" | "bn" | "fa" | "hy" | "pa" => {
            if n <= 1 {
                "one"
            } else {
                "other"
            }
        }
        "ru" | "uk" | "be" | "sr" | "hr" | "bs" => {
            if n10 == 1 && n100 != 11 {
                "one"
            } else if (2..=4).contains(&n10) && !(12..=14).contains(&n100) {
                "few"
            } else {
                "many"
            }
        }
        "pl" => {
            if n == 1 {
                "one"
            } else if (2..=4).contains(&n10) && !(12..=14).contains(&n100) {
                "few"
            } else {
                "many"
            }
        }
        "cs" | "sk" => match n {
            1 => "one",
            2..=4 => "few",
            _ => "other",
        },
        "lt" => {
            if n10 == 1 && !(11..=19).contains(&n100) {
                "one"
            } else if (2..=9).contains(&n10) && !(11..=19).contains(&n100) {
                "few"
            } else {
                "other"
            }
        }
        "lv" => {
            if n10 == 0 || (11..=19).contains(&n100) {
                "zero"
            } else if n10 == 1 && n100 != 11 {
                "one"
            } else {
                "other"
            }
        }
        "ro" => {
            if n == 1 {
                "one"
            } else if n == 0 || (2..=19).contains(&n100) {
                "few"
            } else {
                "other"
            }
        }
        "he" => match n {
            1 => "one",
            2 => "two",
            _ => "other",
        },
        "ar" => match (n, n100) {
            (0, _) => "zero",
            (1, _) => "one",
            (2, _) => "two",
            (_, 3..=10) => "few",
            (_, 11..=99) => "many",
            _ => "other",
        },
        "cy" => match n {
            0 => "zero",
            1 => "one",
            2 => "two",
            3 => "few",
            6 => "many",
            _ => "other",
        },
        "ga" => match n {
            1 => "one",
            2 => "two",
            3..=6 => "few",
            7..=10 => "many",
            _ => "other",
        },
        "sl" => match n100 {
            1 => "one",
            2 => "two",
            3 | 4 => "few",
            _ => "other",
        },
        // English, Georgian, German, Spanish, Italian, Dutch, the Nordic languages, Greek,
        // Turkish, Hungarian, Portuguese…: one form for 1, another for the rest.
        _ => {
            if n == 1 {
                "one"
            } else {
                "other"
            }
        }
    }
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

    fn speak(id: &'static str, json: &str) {
        let map: HashMap<String, Entry> = serde_json::from_str(json).unwrap_or_default();
        CURRENT.with(|c| *c.borrow_mut() = Some(Words { id, map, marked: false }));
    }

    #[test]
    fn counts_take_the_english_form_for_their_number() {
        CURRENT.with(|c| *c.borrow_mut() = None);
        assert_eq!(trn(1, "{n} task", "{n} tasks", &[]), "1 task");
        assert_eq!(trn(0, "{n} task", "{n} tasks", &[]), "0 tasks");
        assert_eq!(trn(1204, "{n} token", "{n} tokens", &[("n", "1,204")]), "1,204 tokens");
        assert_eq!(trn(2, "{n} task by {who}", "{n} tasks by {who}", &[("who", "Ada")]), "2 tasks by Ada");
    }

    #[test]
    fn counts_take_the_languages_own_forms() {
        speak(
            "ru",
            r#"{"{n} tasks": {"one": "{n} задача", "few": "{n} задачи", "many": "{n} задач", "other": "{n} задачи"},
                "{n} files": "файлов: {n}", "{n} days": {"one": "", "other": ""}}"#,
        );
        let tasks = |n| trn(n, "{n} task", "{n} tasks", &[]);
        assert_eq!([tasks(1), tasks(3), tasks(5), tasks(11), tasks(21), tasks(22)], [
            "1 задача",
            "3 задачи",
            "5 задач",
            "11 задач",
            "21 задача",
            "22 задачи"
        ]);
        assert_eq!(trn(4, "{n} file", "{n} files", &[]), "файлов: 4", "one text serves every count");
        assert_eq!(trn(1, "{n} day", "{n} days", &[]), "1 day", "empty forms stay English");
        assert_eq!(trn(1, "{n} hour", "{n} hours", &[]), "1 hour", "untranslated stays English");
        CURRENT.with(|c| *c.borrow_mut() = None);
    }

    #[test]
    fn a_language_with_counts_still_loads_its_other_words() {
        speak("ka", r#"{"Settings": "პარამეტრები", "{n} tasks": {"one": "{n} ამოცანა", "other": "{n} ამოცანა"}}"#);
        assert_eq!(tr("Settings"), "პარამეტრები");
        assert_eq!(tr("{n} tasks"), "{n} tasks", "a count's forms aren't a plain string");
        assert_eq!(trn(7, "{n} task", "{n} tasks", &[]), "7 ამოცანა");
        CURRENT.with(|c| *c.borrow_mut() = None);
    }

    #[test]
    fn plural_rules_follow_cldr() {
        assert_eq!(plural("en", 1), "one");
        assert_eq!(plural("en", 0), "other");
        assert_eq!(plural("ka", 1), "one");
        assert_eq!(plural("fr", 0), "one");
        assert_eq!(plural("ja", 1), "other");
        assert_eq!(plural("pl", 22), "few");
        assert_eq!(plural("pl", 21), "many");
        assert_eq!(plural("uk", 111), "many");
        assert_eq!(plural("cs", 3), "few");
        assert_eq!(plural("ar", 102), "other");
        assert_eq!(plural("ar", 105), "few");
        assert_eq!(plural("ar", 111), "many");
        assert_eq!(plural("he", 2), "two");
    }
}
