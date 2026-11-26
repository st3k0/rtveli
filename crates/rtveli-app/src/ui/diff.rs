//! A compact inline diff for one file edit: computed with the kit's Myers diff from whole texts,
//! or parsed by the kit from the unified-diff hunks an agent reported (Codex). Lines are coloured
//! by the file's language, and a changed line marks the words that differ from the line it
//! replaced.

use std::ops::Range;
use std::path::Path;
use std::rc::Rc;

use rtveli_core::model::{FileEdit, MessageId};
use rtveli_i18n::{tr, trf, trn};
use rune::{Color, El, Span, col, row, spacer, text};
use rune_kit::Kit;
use rune_kit::diff::{self, FileDiff, Hunk, LineKind};
use rune_kit::syntax::{self, Paint, SyntaxTheme};

use crate::app::{App, DiffKey};

/// Changed lines shown per edit before "… more".
const MAX_LINES: usize = 40;

/// One line of an edit as shown.
#[derive(Debug, PartialEq)]
pub struct DiffLine {
    pub kind: LineKind,
    pub text: String,
    /// Byte ranges of `text` that differ from the line it replaced or was replaced by.
    pub changes: Vec<Range<usize>>,
    /// Byte ranges of `text` coloured by the file's language.
    pub syntax: Vec<(Range<usize>, Paint)>,
}

impl DiffLine {
    fn plain(kind: LineKind, text: impl Into<String>) -> DiffLine {
        DiffLine { kind, text: text.into(), changes: Vec::new(), syntax: Vec::new() }
    }
}

/// The lines worth showing for one edit, with counts.
#[derive(Debug, Default, PartialEq)]
pub struct DiffLines {
    pub added: usize,
    pub removed: usize,
    pub lines: Vec<DiffLine>,
    /// Lines left out after [`MAX_LINES`].
    pub hidden: usize,
}

impl DiffLines {
    /// The first [`MAX_LINES`] lines.
    #[cfg(test)]
    pub fn of(edit: &FileEdit) -> DiffLines {
        DiffLines::up_to(edit, MAX_LINES)
    }

    /// The first `limit` lines, and how many more there are.
    pub fn up_to(edit: &FileEdit, limit: usize) -> DiffLines {
        let lang = syntax::lang_for_path(&edit.path);
        let hunks: Vec<Vec<DiffLine>> = match &edit.diff {
            Some(patch) => {
                let hunks = patch_hunks(patch);
                if hunks.is_empty() {
                    // Not a patch: a new file's whole text, or a note such as "Binary file changed".
                    vec![coloured(patch.lines().map(|l| DiffLine::plain(LineKind::Context, l)).collect(), lang)]
                } else {
                    hunks.iter().map(|hunk| hunk_lines(hunk, lang)).collect()
                }
            }
            None => FileDiff::from_texts(edit.path.clone(), edit.old_text.as_deref().unwrap_or(""), &edit.new_text)
                .hunks
                .iter()
                .map(|hunk| hunk_lines(hunk, lang))
                .collect(),
        };
        let mut out = DiffLines::default();
        let mut shown = 0;
        for (h, hunk) in hunks.into_iter().enumerate() {
            if h > 0 && shown < limit {
                out.lines.push(DiffLine::plain(LineKind::Context, "⋯"));
            }
            for line in hunk {
                match line.kind {
                    LineKind::Added => out.added += 1,
                    LineKind::Removed => out.removed += 1,
                    LineKind::Context => {}
                }
                if shown < limit {
                    out.lines.push(line);
                    shown += 1;
                } else {
                    out.hidden += 1;
                }
            }
        }
        out
    }
}

/// The hunks of a unified diff. The kit reads hunks only under a file header (`---`/`+++` or
/// `diff --git`), and Codex and a branch's changes send the hunks alone, so those get one. It's
/// decided by what comes before the first hunk, not by trying without: a headerless hunk's own
/// `-- …` and `++ …` lines would otherwise read as a header and drop the hunks before them.
fn patch_hunks(patch: &str) -> Vec<Hunk> {
    let read = |patch: &str| diff::parse(patch).into_iter().flat_map(|file| file.hunks).collect::<Vec<_>>();
    let first = patch.match_indices("@@ ").map(|(at, _)| at).find(|&at| at == 0 || patch[..at].ends_with('\n'));
    let Some(at) = first else { return read(patch) };
    let headed = patch[..at].lines().any(|line| line.starts_with("--- ") || line.starts_with("diff --git "));
    if headed { read(patch) } else { read(&format!("--- a/file\n+++ b/file\n{}", &patch[at..])) }
}

/// A hunk's lines with their word changes and syntax colours.
fn hunk_lines(hunk: &Hunk, lang: Option<&str>) -> Vec<DiffLine> {
    let lines = hunk
        .lines
        .iter()
        .map(|line| DiffLine { changes: line.changes.clone(), ..DiffLine::plain(line.kind, line.text.clone()) })
        .collect();
    coloured(lines, lang)
}

/// `lines` with syntax colours, each side of them highlighted as one text so a string or
/// comment that spans lines is coloured through. Plain when the language is unknown.
fn coloured(mut lines: Vec<DiffLine>, lang: Option<&str>) -> Vec<DiffLine> {
    if lang.is_none() {
        return lines;
    }
    for side in [LineKind::Removed, LineKind::Added] {
        let on_side = |kind: LineKind| kind == LineKind::Context || kind == side;
        let mut code = String::new();
        let mut starts = Vec::new();
        for line in lines.iter().filter(|l| on_side(l.kind)) {
            starts.push(code.len());
            code.push_str(&line.text);
            code.push('\n');
        }
        // Uncached, unlike `syntax::highlight`: the app caches the finished lines per edit.
        let found = syntax::builtin(lang, &code);
        for (line, start) in lines.iter_mut().filter(|l| on_side(l.kind)).zip(starts) {
            // Context lines are on both sides; they take the new side's colours.
            if line.kind == LineKind::Context && side == LineKind::Removed {
                continue;
            }
            let end = start + line.text.len();
            line.syntax = found
                .iter()
                .filter(|(r, _)| r.start < end && r.end > start)
                .map(|(r, paint)| (r.start.max(start) - start..r.end.min(end) - start, *paint))
                .collect();
        }
    }
    lines
}

/// Spans for a line: its syntax colours, with `word` behind its changed words. Cut wherever
/// either starts or ends, so each piece has one colour and one background.
fn spans(line: &DiffLine, theme: &SyntaxTheme, word: Option<Color>) -> Vec<Span> {
    let changes: &[Range<usize>] = if word.is_some() { &line.changes } else { &[] };
    let mut cuts: Vec<usize> = line
        .syntax
        .iter()
        .map(|(r, _)| r)
        .chain(changes)
        .flat_map(|r| [r.start, r.end])
        .filter(|&at| at <= line.text.len())
        .collect();
    cuts.sort_unstable();
    cuts.dedup();
    let mut out: Vec<Span> = Vec::new();
    for pair in cuts.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let color = line.syntax.iter().find(|(r, _)| r.start <= a && a < r.end).map(|(_, paint)| theme.paint(*paint));
        let bg = word.filter(|_| changes.iter().any(|r| r.start <= a && a < r.end));
        if color.is_none() && bg.is_none() {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.end as usize == a && last.color == color && last.bg == bg => last.end = b as u32,
            _ => {
                let mut span = Span::new(a, b);
                span.color = color;
                span.bg = bg;
                out.push(span);
            }
        }
    }
    out
}

/// The diff for edit `index` of `message`, from the app's cache.
fn lines(app: &App, message: MessageId, index: usize, edit: &FileEdit, full: bool) -> Rc<DiffLines> {
    let key = DiffKey {
        message,
        edit: index,
        full,
        old_len: edit.old_text.as_ref().map_or(0, String::len),
        new_len: edit.new_text.len() + edit.diff.as_ref().map_or(0, String::len),
    };
    let limit = if full { usize::MAX } else { MAX_LINES };
    app.diffs.borrow_mut().entry(key).or_insert_with(|| Rc::new(DiffLines::up_to(edit, limit))).clone()
}

pub fn view(app: &App, message: MessageId, index: usize, edit: &FileEdit, folder: Option<&Path>, k: &Kit) -> El {
    let full = app.full_diffs.contains(&(message, index));
    let folded = app.folded_diffs.contains(&(message, index));
    let diff = lines(app, message, index, edit, full);
    let path = Path::new(&edit.path);
    let shown_path = folder.and_then(|f| path.strip_prefix(f).ok()).unwrap_or(path).to_string_lossy().into_owned();
    // Where the file is: as given, or under the agent's folder when the agent gave it relative.
    let whole = match folder {
        Some(folder) if path.is_relative() => folder.join(path),
        _ => path.to_path_buf(),
    };
    let new_file = edit.old_text.is_none();

    let menu_path = whole.clone();
    let name = text(shown_path.clone())
        .key(format!("diff-path-{}-{index}", message.0))
        .role("link")
        .label(trf("Open {file}", &[("file", &shown_path)]))
        .help(trf("Open {file}", &[("file", &whole.display().to_string())]))
        .focusable(true)
        .font(k.ty.mono)
        .color(k.c.text_base)
        .truncate()
        .shrink()
        .on_press_tx(move |s: &mut App, tx| s.open_path(&whole, tx))
        .on_secondary_press(move |s: &mut App, at, _| {
            s.open_context(crate::app::MenuTarget::File(menu_path.clone()), at)
        });
    let header = row()
        .key(format!("diff-head-{}-{index}", message.0))
        .w_full()
        .h(super::style::ROW)
        .px(10.0)
        .gap(super::style::S)
        .center_y()
        .child(
            row()
                .key(format!("diff-fold-{}-{index}", message.0))
                .role("button")
                .label(if folded { tr("Show the changes") } else { tr("Fold the changes") })
                .focusable(true)
                .expanded(!folded)
                .child(super::style::chevron(!folded, k))
                .on_press(move |s: &mut App| s.toggle_diff(message, index)),
        )
        .child(name)
        .child(spacer())
        .child(text(if new_file { tr("new file") } else { String::new() }).font(k.ty.small).color(k.c.text_muted))
        .child(text(format!("+{}", diff.added)).font(k.ty.small).color(k.c.success.fg))
        .child(text(format!("−{}", diff.removed)).font(k.ty.small).color(k.c.danger.fg));

    let theme = SyntaxTheme::from_kit(k);
    // Changed words: a stronger step of the line's own fill towards its hue.
    let word = |fill: Color, hue: Color| super::style::mix(fill, hue, if k.dark { 0.28 } else { 0.22 });
    let mut body = col().w_full().py(4.0);
    for line in &diff.lines {
        let (sign, ink, tint, word) = match line.kind {
            LineKind::Added => {
                ("+", k.c.success.fg, Some(k.c.success.bg), Some(word(k.c.success.bg, k.c.success.icon)))
            }
            LineKind::Removed => ("−", k.c.danger.fg, Some(k.c.danger.bg), Some(word(k.c.danger.bg, k.c.danger.icon))),
            LineKind::Context => (" ", k.c.text_muted, None, None),
        };
        let code = text(line.text.clone())
            .spans(spans(line, &theme, word))
            .font(k.ty.mono)
            .color(k.c.text_base)
            .wrap()
            .grow(1.0)
            .shrink()
            .selectable(true);
        let mut line_row =
            row().w_full().px(10.0).gap(8.0).child(text(sign).font(k.ty.mono).color(ink).w(10.0)).child(code);
        if let Some(tint) = tint {
            line_row = line_row.fill(tint);
        }
        body = body.child(line_row);
    }
    if diff.hidden > 0 || full {
        let label = if full {
            tr("Show less")
        } else {
            trn(diff.hidden as u64, "\u{2026} {n} more line", "\u{2026} {n} more lines", &[])
        };
        body = body.child(
            text(label)
                .key(format!("diff-more-{}-{index}", message.0))
                .role("button")
                .focusable(true)
                .font(k.ty.small)
                .color(k.c.text_muted)
                .px(10.0)
                .py(4.0)
                .on_press(move |s: &mut App| s.toggle_full_diff(message, index)),
        );
    }

    let out = col()
        .key(format!("diff-{}-{index}", message.0))
        .w_full()
        .radius(super::style::R_ROW)
        .border(1.0, k.c.border_weak)
        .clip_rounded(super::style::R_ROW)
        .child(header);
    if folded { out } else { out.child(super::separator(k)).child(body) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shown lines as (kind, text), as a reader sees them.
    fn plain(diff: &DiffLines) -> Vec<(LineKind, &str)> {
        diff.lines.iter().map(|l| (l.kind, l.text.as_str())).collect()
    }

    fn line<'a>(diff: &'a DiffLines, kind: LineKind, text: &str) -> &'a DiffLine {
        diff.lines
            .iter()
            .find(|l| l.kind == kind && l.text == text)
            .unwrap_or_else(|| panic!("no {kind:?} line {text:?}"))
    }

    #[test]
    fn counts_and_lines_of_an_edit() {
        let edit = FileEdit {
            diff: None,
            path: "/w/a.txt".into(),
            old_text: Some("one\ntwo\n".into()),
            new_text: "one\n2\nthree\n".into(),
        };
        let diff = DiffLines::of(&edit);
        assert_eq!((diff.added, diff.removed, diff.hidden), (2, 1, 0));
        assert!(plain(&diff).contains(&(LineKind::Removed, "two")));
        assert!(plain(&diff).contains(&(LineKind::Added, "three")));
    }

    #[test]
    fn patches_with_a_file_header_read_as_hunks() {
        let patch = "--- a/calc.py\n+++ b/calc.py\n@@ -1,3 +1,3 @@\n def average(n):\n-    return sum(n) / len(n) - 1\n+    return sum(n) / len(n)\n     # done\n@@ -9 +9,2 @@\n x = 1\n+# end\n\\ No newline at end of file\n";
        let diff = DiffLines::of(&FileEdit::patch("/w/calc.py", patch));
        assert_eq!((diff.added, diff.removed), (2, 1));
        assert_eq!(plain(&diff)[0], (LineKind::Context, "def average(n):"));
        assert!(plain(&diff).contains(&(LineKind::Context, "⋯")), "hunks are separated");
        assert!(plain(&diff).contains(&(LineKind::Added, "# end")));
    }

    #[test]
    fn bare_hunks_read_without_a_file_header() {
        // As Codex reports an edit, and a branch's changes come: hunks with no `---`/`+++`.
        let patch = "@@ -1,2 +1,2 @@\n-a = 1\n+a = 2\n b = 3\n@@ -7 +7 @@\n--- old rule\n+++ new rule\n";
        let diff = DiffLines::of(&FileEdit::patch("/w/calc.py", patch));
        assert_eq!((diff.added, diff.removed), (2, 2));
        assert_eq!(
            plain(&diff),
            [
                (LineKind::Removed, "a = 1"),
                (LineKind::Added, "a = 2"),
                (LineKind::Context, "b = 3"),
                (LineKind::Context, "⋯"),
                (LineKind::Removed, "-- old rule"),
                (LineKind::Added, "++ new rule"),
            ]
        );
    }

    #[test]
    fn a_bare_hunks_dashed_lines_are_not_taken_for_a_header() {
        // `--- old` and `+++ new` followed by another hunk look like a file header to the kit.
        let patch = "@@ -1,2 +1,2 @@\n x\n--- old\n+++ new\n@@ -9 +9 @@\n-a\n+b\n";
        let diff = DiffLines::of(&FileEdit::patch("/w/notes.txt", patch));
        assert_eq!((diff.added, diff.removed), (2, 2));
        assert_eq!(
            plain(&diff),
            [
                (LineKind::Context, "x"),
                (LineKind::Removed, "-- old"),
                (LineKind::Added, "++ new"),
                (LineKind::Context, "⋯"),
                (LineKind::Removed, "a"),
                (LineKind::Added, "b"),
            ]
        );
    }

    #[test]
    fn text_that_is_not_a_patch_shows_as_it_is() {
        let diff = DiffLines::of(&FileEdit::patch("/w/logo.png", "Binary file changed\n"));
        assert_eq!(plain(&diff), [(LineKind::Context, "Binary file changed")]);
        assert_eq!((diff.added, diff.removed), (0, 0));
    }

    #[test]
    fn a_changed_line_marks_the_words_that_differ() {
        let edit = FileEdit::texts("/w/a.txt", Some("let limit = 10;\n"), "let limit = 20;\n");
        let diff = DiffLines::of(&edit);
        let old = line(&diff, LineKind::Removed, "let limit = 10;");
        let new = line(&diff, LineKind::Added, "let limit = 20;");
        assert_eq!(&old.text[old.changes[0].clone()], "10");
        assert_eq!(&new.text[new.changes[0].clone()], "20");
    }

    #[test]
    fn code_is_coloured_by_the_language_of_its_path() {
        let edit = FileEdit::texts("/w/src/lib.rs", Some("fn a() {}\n"), "fn b() {}\n");
        let diff = DiffLines::of(&edit);
        let added = line(&diff, LineKind::Added, "fn b() {}");
        assert!(
            added.syntax.iter().any(|(r, _)| added.text[r.clone()].trim() == "fn"),
            "the keyword is coloured: {:?}",
            added.syntax
        );
        let plain_text = DiffLines::of(&FileEdit::texts("/w/notes.unknown", Some("fn a\n"), "fn b\n"));
        assert!(plain_text.lines.iter().all(|l| l.syntax.is_empty()), "an unknown language stays plain");
    }

    #[test]
    fn word_marks_sit_under_the_syntax_colours() {
        let k = Kit::neutral(false);
        let edit = FileEdit::texts("/w/src/lib.rs", Some("let n = 10;\n"), "let n = 20;\n");
        let diff = DiffLines::of(&edit);
        let added = line(&diff, LineKind::Added, "let n = 20;");
        let word = Color::WHITE;
        let spans = spans(added, &SyntaxTheme::from_kit(&k), Some(word));
        let marked: Vec<&str> = spans
            .iter()
            .filter(|s| s.bg == Some(word))
            .map(|s| &added.text[s.start as usize..s.end as usize])
            .collect();
        assert_eq!(marked, ["20"]);
        assert!(
            spans.iter().any(|s| s.color.is_some() && added.text[s.start as usize..s.end as usize].trim() == "let")
        );
    }

    #[test]
    fn long_diffs_are_cut_with_a_count() {
        let new_text: String = (0..100).map(|i| format!("line {i}\n")).collect();
        let diff = DiffLines::of(&FileEdit::texts("/w/b.txt", None, new_text));
        assert_eq!((diff.added, diff.lines.len(), diff.hidden), (100, MAX_LINES, 60));
    }
}
