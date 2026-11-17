//! A compact inline diff for one file edit: computed with the kit's Myers diff from whole texts,
//! or read from the unified-diff hunks an agent reported (Codex).

use std::path::Path;
use std::rc::Rc;

use rtveli_core::model::{FileEdit, MessageId};
use rtveli_i18n::{tr, trf, trn};
use rune::{El, col, row, spacer, text};
use rune_kit::Kit;
use rune_kit::diff::{FileDiff, LineKind};

use crate::app::{App, DiffKey};

/// Changed lines shown per edit before "… more".
const MAX_LINES: usize = 40;

/// The lines worth showing for one edit, with counts.
#[derive(Debug, Default, PartialEq)]
pub struct DiffLines {
    pub added: usize,
    pub removed: usize,
    pub lines: Vec<(LineKind, String)>,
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
        let hunks: Vec<Vec<(LineKind, String)>> = match &edit.diff {
            Some(patch) => patch_hunks(patch),
            None => FileDiff::from_texts(edit.path.clone(), edit.old_text.as_deref().unwrap_or(""), &edit.new_text)
                .hunks
                .iter()
                .map(|hunk| hunk.lines.iter().map(|line| (line.kind, line.text.clone())).collect())
                .collect(),
        };
        let mut out = DiffLines::default();
        let mut shown = 0;
        for (h, hunk) in hunks.into_iter().enumerate() {
            if h > 0 && shown < limit {
                out.lines.push((LineKind::Context, "⋯".into()));
            }
            for (kind, text) in hunk {
                match kind {
                    LineKind::Added => out.added += 1,
                    LineKind::Removed => out.removed += 1,
                    LineKind::Context => {}
                }
                if shown < limit {
                    out.lines.push((kind, text));
                    shown += 1;
                } else {
                    out.hidden += 1;
                }
            }
        }
        out
    }
}

/// The lines of unified-diff hunks (`@@ … @@`, then ` `, `+` and `-` lines), one list per hunk.
/// File headers and `\ No newline` markers are skipped.
fn patch_hunks(patch: &str) -> Vec<Vec<(LineKind, String)>> {
    let mut hunks: Vec<Vec<(LineKind, String)>> = Vec::new();
    for line in patch.lines() {
        if line.starts_with("@@") {
            hunks.push(Vec::new());
            continue;
        }
        if line.starts_with("+++") || line.starts_with("---") || line.starts_with('\\') {
            continue;
        }
        let (kind, rest) = match line.chars().next() {
            Some('+') => (LineKind::Added, &line[1..]),
            Some('-') => (LineKind::Removed, &line[1..]),
            Some(' ') => (LineKind::Context, &line[1..]),
            _ => (LineKind::Context, line),
        };
        if hunks.is_empty() {
            hunks.push(Vec::new());
        }
        if let Some(hunk) = hunks.last_mut() {
            hunk.push((kind, rest.to_string()));
        }
    }
    hunks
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

    let mut body = col().w_full().py(4.0);
    for (kind, line) in &diff.lines {
        let (sign, ink, tint) = match kind {
            LineKind::Added => ("+", k.c.success.fg, Some(k.c.success.bg)),
            LineKind::Removed => ("−", k.c.danger.fg, Some(k.c.danger.bg)),
            LineKind::Context => (" ", k.c.text_muted, None),
        };
        let mut line_row =
            row().w_full().px(10.0).gap(8.0).child(text(sign).font(k.ty.mono).color(ink).w(10.0)).child(
                text(line.clone()).font(k.ty.mono).color(k.c.text_base).wrap().grow(1.0).shrink().selectable(true),
            );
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
        assert!(diff.lines.contains(&(LineKind::Removed, "two".into())));
        assert!(diff.lines.contains(&(LineKind::Added, "three".into())));
    }

    #[test]
    fn patches_read_as_hunks() {
        let patch = "--- a/calc.py\n+++ b/calc.py\n@@ -1,3 +1,3 @@\n def average(n):\n-    return sum(n) / len(n) - 1\n+    return sum(n) / len(n)\n@@ -9 +9,2 @@\n+# end\n\\ No newline at end of file\n";
        let diff = DiffLines::of(&FileEdit::patch("/w/calc.py", patch));
        assert_eq!((diff.added, diff.removed), (2, 1));
        assert_eq!(diff.lines[0], (LineKind::Context, "def average(n):".to_string()));
        assert!(diff.lines.contains(&(LineKind::Context, "⋯".into())), "hunks are separated");
        assert!(diff.lines.contains(&(LineKind::Added, "# end".into())));
    }

    #[test]
    fn long_diffs_are_cut_with_a_count() {
        let new_text: String = (0..100).map(|i| format!("line {i}\n")).collect();
        let diff = DiffLines::of(&FileEdit::texts("/w/b.txt", None, new_text));
        assert_eq!((diff.added, diff.lines.len(), diff.hidden), (100, MAX_LINES, 60));
    }
}
