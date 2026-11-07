//! A compact inline diff for one file edit, computed with the kit's Myers diff.

use std::path::Path;
use std::rc::Rc;

use rtveli_core::model::{FileEdit, MessageId};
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
    pub fn of(edit: &FileEdit) -> DiffLines {
        let diff = FileDiff::from_texts(edit.path.clone(), edit.old_text.as_deref().unwrap_or(""), &edit.new_text);
        let mut out = DiffLines::default();
        let mut shown = 0;
        for (h, hunk) in diff.hunks.iter().enumerate() {
            if h > 0 && shown < MAX_LINES {
                out.lines.push((LineKind::Context, "⋯".into()));
            }
            for line in &hunk.lines {
                match line.kind {
                    LineKind::Added => out.added += 1,
                    LineKind::Removed => out.removed += 1,
                    LineKind::Context => {}
                }
                if shown < MAX_LINES {
                    out.lines.push((line.kind, line.text.clone()));
                    shown += 1;
                } else {
                    out.hidden += 1;
                }
            }
        }
        out
    }
}

/// The diff for edit `index` of `message`, from the app's cache.
fn lines(app: &App, message: MessageId, index: usize, edit: &FileEdit) -> Rc<DiffLines> {
    let key = DiffKey {
        message,
        edit: index,
        old_len: edit.old_text.as_ref().map_or(0, String::len),
        new_len: edit.new_text.len(),
    };
    app.diffs.borrow_mut().entry(key).or_insert_with(|| Rc::new(DiffLines::of(edit))).clone()
}

pub fn view(app: &App, message: MessageId, index: usize, edit: &FileEdit, folder: Option<&Path>, k: &Kit) -> El {
    let diff = lines(app, message, index, edit);
    let path = Path::new(&edit.path);
    let shown_path = folder.and_then(|f| path.strip_prefix(f).ok()).unwrap_or(path).to_string_lossy().into_owned();
    let new_file = edit.old_text.is_none();

    let header = row()
        .w_full()
        .px(10.0)
        .py(6.0)
        .gap(8.0)
        .center_y()
        .child(text(shown_path).font(k.ty.mono).color(k.c.text_base).truncate().shrink())
        .child(spacer())
        .child(text(if new_file { "new file".into() } else { String::new() }).font(k.ty.small).color(k.c.text_muted))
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
    if diff.hidden > 0 {
        body = body.child(
            text(format!("… {} more lines", diff.hidden)).font(k.ty.small).color(k.c.text_muted).px(10.0).py(4.0),
        );
    }

    col()
        .key(format!("diff-{}-{index}", message.0))
        .w_full()
        .radius(k.radius.md)
        .border(1.0, k.c.border_weak)
        .clip_rounded(k.radius.md)
        .child(header)
        .child(super::separator(k))
        .child(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_lines_of_an_edit() {
        let edit = FileEdit {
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
    fn long_diffs_are_cut_with_a_count() {
        let new_text: String = (0..100).map(|i| format!("line {i}\n")).collect();
        let diff = DiffLines::of(&FileEdit { path: "/w/b.txt".into(), old_text: None, new_text });
        assert_eq!((diff.added, diff.lines.len(), diff.hidden), (100, MAX_LINES, 60));
    }
}
