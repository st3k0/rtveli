# Translations

Rtveli's words are keyed by their English. `template.json` lists every string the desktop app and
the web client translate, each with an empty translation; a test keeps it current with the code.

## Adding a language

1. Copy `template.json` to `<id>.json`, where `<id>` is the language's code (`ka`, `de`, `pt`).
2. Fill in the translations. Leave out (or leave empty) what you haven't translated: it stays English.
   Keep the `{name}`-style placeholders as they are; they may move within the sentence.
   A count (its template entry is `{"one": "", "other": ""}`, keyed by the English plural) takes a
   text per plural form your language has, by its CLDR name: `zero`, `one`, `two`, `few`, `many`,
   `other`. Russian, for "{n} tasks":
   `{"one": "{n} задача", "few": "{n} задачи", "many": "{n} задач", "other": "{n} задачи"}`.
   Add or remove forms as your language needs; a single text serves every count. On the desktop,
   check that your language's rules are in `plural()` in `crates/rtveli-i18n/src/lib.rs` (the web
   client uses the browser's).
3. Add a line to `LANGUAGES` in `crates/rtveli-i18n/src/lib.rs`:
   `Language { id: "ka", name: "ქართული", json: include_str!("../../../locales/ka.json") }`.
4. Run `cargo test -p rtveli-i18n`: it fails if the file has strings the code no longer uses.

Both clients pick it up: the desktop app by its Language setting (or the system's language), the
web client by its own (or the browser's).

## When the code changes

After adding or changing strings in `tr("…")`, `trf("…")`, `trn(n, "…", "…")` or `mark("…")` calls,
write the template
again:

```sh
RTVELI_UPDATE_LOCALES=1 cargo test -p rtveli-i18n
```

Then bring the languages' files up to date with it.
