//! `locales/template.json` lists every string the clients translate: each `tr("…")`, `trf("…")`
//! and `mark("…")` in the desktop app's code, the web client's scripts and the iOS app's Swift, and
//! each count's
//! `trn(n, "…", "…")`, keyed by its English `other` form with a slot per plural form. This test fails when
//! it's out of date; `RTVELI_UPDATE_LOCALES=1 cargo test -p rtveli-i18n` writes it again. Each
//! language's file may only have strings the template has.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("tests.rs") {
            out.push(path);
        }
    }
}

/// The iOS app's Swift files under `dir`. Its calls take a plain literal first, as Rust's do
/// (`ios/README.md`).
fn swift_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            swift_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "swift") {
            out.push(path);
        }
    }
}

/// The string literal starting at `bytes[i]` (a `"`), as the compiler or a browser reads it, and
/// where it ends. Rust's `\` at a line's end skips the line break and the next line's indent.
fn literal(text: &str, start: usize) -> Option<(String, usize)> {
    let mut out = String::new();
    let mut chars = text[start + 1..].char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Some((out, start + 1 + i + 1)),
            '\\' => match chars.next()?.1 {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                '\n' => {
                    while chars.peek().is_some_and(|(_, c)| c.is_whitespace()) {
                        chars.next();
                    }
                }
                'u' => {
                    // \u{…} in Rust; \uXXXX in JavaScript.
                    let mut hex = String::new();
                    if chars.peek().is_some_and(|(_, c)| *c == '{') {
                        chars.next();
                        for (_, c) in chars.by_ref() {
                            if c == '}' {
                                break;
                            }
                            hex.push(c);
                        }
                    } else {
                        for _ in 0..4 {
                            hex.push(chars.next()?.1);
                        }
                    }
                    out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                }
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
    None
}

fn called(text: &str, at: usize) -> bool {
    let before = text[..at].chars().next_back().unwrap_or(' ');
    !(before.is_alphanumeric()
        || before == '_'
        || before == '.'
        || text[..at].ends_with("fn ")
        || text[..at].ends_with("func ")
        || text[..at].ends_with("function ")
        || text[..at].ends_with("const "))
}

/// Every string literal passed straight to `tr(`, `trf(` or `mark(` in `text`, and each `trn(`'s
/// English forms.
fn strings(text: &str, out: &mut BTreeMap<String, Value>) {
    let mut from = 0;
    while let Some(found) = text[from..].find("trn(") {
        let at = from + found;
        from = at + 4;
        if !called(text, at) {
            continue;
        }
        // The count comes first: the forms are the next two literals.
        let Some(quote) = text[from..].find('"') else { break };
        let Some((_, end)) = literal(text, from + quote) else { continue };
        let rest = text[end..].trim_start();
        let Some(rest) = rest.strip_prefix(',') else { continue };
        let skip = text.len() - rest.trim_start().len();
        if text[skip..].starts_with('"')
            && let Some((other, _)) = literal(text, skip)
        {
            out.insert(other, json!({"one": "", "other": ""}));
        }
    }
    for call in ["tr(", "trf(", "mark("] {
        let mut from = 0;
        while let Some(found) = text[from..].find(call) {
            let at = from + found;
            from = at + call.len();
            if !called(text, at) {
                continue;
            }
            let rest = &text[from..];
            let skip = rest.len() - rest.trim_start().len();
            if rest[skip..].starts_with('"')
                && let Some((string, _)) = literal(text, from + skip)
            {
                out.entry(string).or_insert(json!(""));
            }
        }
    }
}

/// The text without its comment lines, whose examples aren't strings to translate.
fn code(text: &str) -> String {
    text.lines().filter(|line| !line.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n")
}

fn template() -> BTreeMap<String, Value> {
    let root = root();
    let mut files = Vec::new();
    rust_files(&root.join("crates/rtveli-app/src"), &mut files);
    // Words the model gives clients to show, like how to sign in to an account.
    rust_files(&root.join("crates/rtveli-model/src"), &mut files);
    for script in [
        "app.js",
        "workflow.js",
        "workflow_panel.js",
        "workflow_runs.js",
        "workflow_pointer.js",
        "workflow_undo.js",
        "workflow_select.js",
        "workflow_kinds.js",
        "workflow_split.js",
        "workflow_start.js",
        "workflow_tools.js",
    ] {
        files.push(root.join("crates/rtveli-server/src/web").join(script));
    }
    swift_files(&root.join("ios/RtveliKit/Sources"), &mut files);
    swift_files(&root.join("ios/Rtveli"), &mut files);
    let mut out = BTreeMap::new();
    for file in files {
        strings(&code(&std::fs::read_to_string(&file).unwrap()), &mut out);
    }
    out
}

#[test]
fn the_template_lists_every_string_the_clients_translate() {
    let path = root().join("locales/template.json");
    let fresh = template();
    let text = serde_json::to_string_pretty(&fresh).unwrap() + "\n";
    if std::env::var_os("RTVELI_UPDATE_LOCALES").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    let kept = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        kept == text,
        "locales/template.json is out of date: run `RTVELI_UPDATE_LOCALES=1 cargo test -p rtveli-i18n` ({} strings now)",
        fresh.len()
    );
    // What's translated is what's asked for: no language keeps words for strings gone from the code.
    for language in rtveli_i18n::LANGUAGES {
        let words: BTreeMap<String, Value> =
            serde_json::from_str(rtveli_i18n::words_json(language.id).unwrap()).unwrap();
        let stale: Vec<&String> = words.keys().filter(|k| !fresh.contains_key(*k)).collect();
        assert!(stale.is_empty(), "{} has words for strings no longer in the code: {stale:?}", language.id);
        // A count may have one text or its forms; anything else has one text.
        let misshapen: Vec<&String> = words
            .iter()
            .filter(|(key, said)| match said {
                Value::String(_) => false,
                Value::Object(forms) => !fresh[*key].is_object() || forms.values().any(|v| !v.is_string()),
                _ => true,
            })
            .map(|(key, _)| key)
            .collect();
        assert!(misshapen.is_empty(), "{} has forms for strings that aren't counts: {misshapen:?}", language.id);
    }
}

#[test]
fn literals_read_as_the_compiler_reads_them() {
    let mut out = BTreeMap::new();
    strings(
        "tr(\"One \\\n                two\") trf(\"Goes to {name}.\", x) mark(\"Say \\\"hi\\\"\") ptr(\"no\") text(\"no\") \
         trn(tasks.len() as u64, \"{n} task\", \"{n} tasks\", &[]) i18n.trn(\"no\")",
        &mut out,
    );
    let keys: Vec<&str> = out.keys().map(String::as_str).collect();
    assert_eq!(keys, ["Goes to {name}.", "One two", "Say \"hi\"", "{n} tasks"]);
    assert_eq!(out["{n} tasks"], json!({"one": "", "other": ""}));
    let mut out = BTreeMap::new();
    strings(&code("// as tr(\"Example\")\n/// trn(n, \"a\", \"b\")\n  tr(\"Kept\")"), &mut out);
    assert_eq!(out.keys().collect::<Vec<_>>(), ["Kept"]);
    // Swift: calls read the same, and the functions' own definitions aren't calls.
    let mut out = BTreeMap::new();
    strings(
        "public func tr(_ text: String) -> String { text }\n\
         public func trn(_ n: Int, _ one: String = \"no\", _ other: String = \"no\") -> String { one }\n\
         Text(trf(\"Goes to {name}.\", [\"name\": name])) Text(trn(steps.count, \"{n} step\", \"{n} steps\"))\n\
         let title = mark(\"Sign out\"); Button(tr(\"Tap \u{201c}Stop\u{201d}\")) {}",
        &mut out,
    );
    let keys: Vec<&str> = out.keys().map(String::as_str).collect();
    assert_eq!(keys, ["Goes to {name}.", "Sign out", "Tap \u{201c}Stop\u{201d}", "{n} steps"]);
}
