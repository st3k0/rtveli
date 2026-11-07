//! `@Name` mentions in what the user writes.

/// The word that mentions every agent in a channel.
pub const MENTION_ALL: &str = "all";

/// The handles mentioned in `text`, in order, without repeats (compared ignoring case).
///
/// A mention is `@` at the start or after a space or punctuation, then a handle: a letter, then
/// letters, digits, `-` or `_`. So `@Ada,` mentions Ada, while `ada@example.com` mentions nobody.
pub fn mentions(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut prev: Option<char> = None;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let starts = c == '@' && prev.is_none_or(|p| !(p.is_alphanumeric() || p == '_' || p == '-'));
        prev = Some(c);
        if !starts || !chars.peek().is_some_and(|&(_, n)| n.is_alphabetic()) {
            continue;
        }
        let start = i + 1;
        let mut end = start;
        while let Some(&(j, n)) = chars.peek() {
            if !(n.is_alphanumeric() || n == '-' || n == '_') {
                break;
            }
            end = j + n.len_utf8();
            prev = Some(n);
            chars.next();
        }
        // `@src/main.rs` and `@notes.md` name files, not agents.
        let rest = &text[end..];
        let mut after = rest.chars();
        let path = match after.next() {
            Some('/') => true,
            Some('.') => after.next().is_some_and(char::is_alphanumeric),
            _ => false,
        };
        if path {
            continue;
        }
        // A trailing `-` or `_` is punctuation ("@Ada-"), not part of the handle.
        let handle = text[start..end].trim_end_matches(['-', '_']);
        if !found.iter().any(|f| f.to_lowercase() == handle.to_lowercase()) {
            found.push(handle.to_string());
        }
    }
    found
}

/// The files a message names with `@`: a path with a `/` or an extension (`@src/main.rs`,
/// `@notes.md`), in the order written, each once. Trailing punctuation isn't part of it.
pub fn file_mentions(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for (i, _) in text.match_indices('@') {
        if text[..i].chars().next_back().is_some_and(|p| !p.is_whitespace() && !"([{\"'`".contains(p)) {
            continue;
        }
        let word: &str = text[i + 1..].split(char::is_whitespace).next().unwrap_or_default();
        let path = word.trim_end_matches(|c: char| ",;:!?)]}\"'`".contains(c) || c == '.');
        let named =
            path.contains('/') || path.rsplit_once('.').is_some_and(|(stem, ext)| !stem.is_empty() && !ext.is_empty());
        if named && !path.contains("..") && !path.starts_with('/') && !found.iter().any(|f| f == path) {
            found.push(path.to_string());
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_paths_after_an_at_sign() {
        assert_eq!(
            file_mentions("@Ada look at @src/session.rs, and (@notes.md). Also @README."),
            ["src/session.rs", "notes.md"]
        );
        assert_eq!(file_mentions("see @docs/ and mail ada@example.com"), ["docs/"]);
        assert!(file_mentions("@../secrets.txt @/etc/passwd @Ada").is_empty(), "inside the folder only");
        assert_eq!(mentions("@Ada read @Ada.md and @src/x.rs"), ["Ada"], "paths aren't agents");
    }

    #[test]
    fn mentions_are_handles_after_an_at_sign() {
        assert_eq!(mentions("@Ada fix the test, then @linus review it"), ["Ada", "linus"]);
        assert_eq!(mentions("(@Ada) and @Ada again, @ADA"), ["Ada"]);
        assert_eq!(mentions("@Ada, @code-reviewer_2."), ["Ada", "code-reviewer_2"]);
        assert_eq!(mentions("@ნინო გამარჯობა"), ["ნინო"]);
        assert_eq!(mentions("@all hands"), ["all"]);
    }

    #[test]
    fn emails_lone_signs_and_numbers_are_not_mentions() {
        assert!(mentions("mail ada@example.com").is_empty());
        assert!(mentions("@ alone, @1st, trailing @").is_empty());
    }
}
