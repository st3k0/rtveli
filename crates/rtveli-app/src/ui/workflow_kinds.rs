//! What each kind of workflow step looks like: its card's words, the "Yes" on a decision's
//! bottom port, and its own fields in the panel.

use rtveli_core::model::WaitFor;
use rtveli_i18n::{mark, tr, trf, trn};
use rune::{El, Icon, row, text};
use rune_kit::{Field, Kit, SegmentedControl, TextArea, TextInput};

use super::{avatar, form, icons, style};
use crate::app::workflow_canvas::CHIP_GAP;
use crate::app::{App, CanvasDrag, Node, Selected, StepFields, StepType, WorkflowEditor};

/// A label chip's height on the canvas.
const CHIP_H: f32 = 20.0;

/// A kind's icon and name, as the palette and a card's head show it.
pub(super) fn kind_words(kind: StepType) -> (&'static Icon, String) {
    match kind {
        StepType::Ask => (&icons::BOT, tr("Ask an agent")),
        StepType::Decide => (&icons::SPLIT, tr("Let an agent decide")),
        StepType::Approve => (&icons::SHIELD_CHECK, tr("Wait for approval")),
        StepType::Wait => (&icons::CLOCK, tr("Wait")),
        StepType::Post => (&icons::MESSAGE_SQUARE, tr("Post a message")),
        StepType::Split => (&icons::GIT_FORK, tr("Run at once")),
        StepType::Join => (&icons::MERGE, tr("Wait for all")),
    }
}

/// A card's middle and last rows: who or what does the step, by a face or a tile, and the
/// first line of what it says (or what a Wait does). As `(face, name, line)`.
pub(super) fn body(app: &App, step: &StepFields, k: &Kit) -> (El, String, El) {
    let agent = |empty: &'static Icon| match step.agent {
        Some(agent) => (
            avatar::agent(app, agent, style::FACE_CHIP),
            app.core.agent(agent).map(|a| a.name().to_string()).unwrap_or_default(),
        ),
        // A template's or a file's agent nobody was picked for yet: the name it gave.
        None => (style::icon_tile(empty, style::FACE_CHIP, k), step.slot.clone().unwrap_or_else(|| tr("No agent yet"))),
    };
    let line = |empty: String| first_line(&step.text.text, empty, k);
    match step.kind {
        StepType::Ask => {
            let (face, name) = agent(&icons::BOT);
            (face, name, line(tr("No instructions yet")))
        }
        StepType::Decide => {
            let (face, name) = agent(&icons::SPLIT);
            (face, name, line(tr("No question yet")))
        }
        StepType::Approve => (avatar::you(style::FACE_CHIP, k), tr("You"), line(tr("No instructions yet"))),
        StepType::Wait => (
            style::icon_tile(&icons::CLOCK, style::FACE_CHIP, k),
            wait_words(step),
            text(tr("Goes on by itself")).color(k.c.text_faint),
        ),
        StepType::Post => {
            let channel = app.workflow_editor.channel.and_then(|c| app.core.channel(c));
            let name = channel.map_or_else(|| tr("No channel yet"), |c| format!("#{}", c.name()));
            (style::icon_tile(&icons::MESSAGE_SQUARE, style::FACE_CHIP, k), name, line(tr("No message yet")))
        }
        // Their cards say something else (`workflow_split::rows`); this is their name alone.
        StepType::Split | StepType::Join => {
            let (glyph, name) = kind_words(step.kind);
            (style::icon_tile(glyph, style::FACE_CHIP, k), name, text(String::new()))
        }
    }
}

/// A new step's card under the pointer, before it's dropped: as [`body`] with nothing filled in.
pub(super) fn ghost_body(kind: StepType, k: &Kit) -> (El, String, El) {
    let faint = |words: String| text(words).color(k.c.text_faint);
    let (glyph, name) = kind_words(kind);
    match kind {
        StepType::Approve => (avatar::you(style::FACE_CHIP, k), tr("You"), faint(tr("No instructions yet"))),
        StepType::Ask => (style::icon_tile(glyph, style::FACE_CHIP, k), name, faint(tr("No instructions yet"))),
        StepType::Decide => (style::icon_tile(glyph, style::FACE_CHIP, k), name, faint(tr("No question yet"))),
        StepType::Wait => (style::icon_tile(glyph, style::FACE_CHIP, k), name, faint(tr("Goes on by itself"))),
        StepType::Post => (style::icon_tile(glyph, style::FACE_CHIP, k), name, faint(tr("No message yet"))),
        StepType::Split | StepType::Join => (style::icon_tile(glyph, style::FACE_CHIP, k), name, faint(String::new())),
    }
}

/// The first line of a step's text, or `empty` when there's none yet.
pub(super) fn first_line(line: &str, empty: String, k: &Kit) -> El {
    match line.lines().map(str::trim).find(|l| !l.is_empty()) {
        Some(l) => text(l.to_string()).color(k.c.text_muted),
        None => text(empty).color(k.c.text_faint),
    }
}

/// "Wait 30 minutes" or "Wait until 09:00", as typed; just "Wait" while it can't be read.
pub(super) fn wait_words(step: &StepFields) -> String {
    match step.wait() {
        Some(WaitFor::Minutes { minutes }) => {
            trn(minutes.into(), "Wait {count} minute", "Wait {count} minutes", &[("count", &minutes.to_string())])
        }
        Some(WaitFor::Until { hour, minute }) => {
            trf("Wait until {time}", &[("time", &format!("{hour:02}:{minute:02}"))])
        }
        None => tr("Wait"),
    }
}

/// A decision's "Yes", on the line leaving its bottom port: always once the line goes
/// somewhere, as the branch's label is; before that, while the card is pointed at or selected,
/// or a line is drawn.
pub(super) fn yes_chip(editor: &WorkflowEditor, step: usize, k: &Kit) -> Option<El> {
    let fields = editor.steps.get(step).filter(|s| s.kind == StepType::Decide)?;
    let node = Node::Step(step);
    let shown = editor.next_of(node).is_some()
        || editor.hover_card == Some(node)
        || editor.selected == Some(Selected::Card(node))
        || matches!(editor.drag, Some(CanvasDrag::Line { .. } | CanvasDrag::Branch { .. }));
    if !shown {
        return None;
    }
    let word = tr("Yes");
    // Centred on the line: its width is its words', 6pt each side and the edge.
    let width = rune::text::measure(&word, &[], k.ty.small, None).0 + 14.0;
    let [x, y] = editor.out_port(node);
    let chip = row()
        .key(format!("workflow-step-{}-next-label", fields.serial))
        .absolute(x - width / 2.0, y + CHIP_GAP)
        .w(width)
        .h(CHIP_H)
        .radius(CHIP_H / 2.0)
        .fill(k.c.surface_raised)
        .border(1.0, k.c.border_weak)
        .center()
        .child(text(word).font(k.ty.small).color(k.c.text_muted));
    Some(chip)
}

/// What the branch port says to a screen reader.
pub(super) fn branch_port_label(kind: StepType) -> String {
    match kind {
        StepType::Approve => tr("If rejected, go to another step"),
        StepType::Decide => tr("If no, go to another step"),
        StepType::Ask | StepType::Wait | StepType::Post | StepType::Split | StepType::Join => {
            tr("If it fails, go to another step")
        }
    }
}

/// "Step 2 · Let an agent decide".
pub(super) fn title(kind: StepType, number: usize) -> String {
    let number = number.to_string();
    let n = [("number", number.as_str())];
    match kind {
        StepType::Ask => trf("Step {number} \u{b7} Ask an agent", &n),
        StepType::Decide => trf("Step {number} \u{b7} Let an agent decide", &n),
        StepType::Approve => trf("Step {number} \u{b7} Wait for approval", &n),
        StepType::Wait => trf("Step {number} \u{b7} Wait", &n),
        StepType::Post => trf("Step {number} \u{b7} Post a message", &n),
        StepType::Split => trf("Step {number} \u{b7} Run at once", &n),
        StepType::Join => trf("Step {number} \u{b7} Wait for all", &n),
    }
}

/// The label and help over the list of where a step goes on to.
pub(super) fn next_words(kind: StepType) -> (&'static str, &'static str) {
    match kind {
        StepType::Decide => (
            mark("If yes, go to"),
            mark(
                "Where the workflow goes when the answer is yes. You can also drag from the dot on its bottom \
                 edge.",
            ),
        ),
        _ => (mark("Goes on to"), mark("The step after this one. You can also drag from the dot on its bottom edge.")),
    }
}

/// The label and help over the list of where a step's branch goes, for a kind that has one.
pub(super) fn branch_words(kind: StepType) -> Option<(&'static str, &'static str)> {
    Some(match kind {
        StepType::Approve => (
            mark("If rejected, go to"),
            mark(
                "Where the workflow goes when you reject this step. You can also drag from the dot on its right \
                 edge.",
            ),
        ),
        StepType::Ask => (
            mark("If it fails, go to"),
            mark(
                "Where the workflow goes when this step doesn't finish. You can also drag from the dot on its right \
                 edge.",
            ),
        ),
        StepType::Decide => (
            mark("If no, go to"),
            mark("Where the workflow goes when the answer is no. You can also drag from the dot on its right edge."),
        ),
        StepType::Wait | StepType::Post | StepType::Split | StepType::Join => return None,
    })
}

/// The step's own field in the panel: what to do, check, ask or post, or how long to wait.
pub(super) fn field(app: &App, i: usize, k: &Kit) -> El {
    let Some(step) = app.workflow_editor.steps.get(i) else { return rune::el() };
    let text_field = text_field(app, step, i, k);
    match step.kind {
        // A step with text can use the fields a run brings.
        StepType::Ask | StepType::Approve | StepType::Decide | StepType::Post => {
            rune::col().w_full().gap(6.0).child(text_field).child(super::workflow_fields::under_text(app, i, k))
        }
        _ => text_field,
    }
}

fn text_field(app: &App, step: &StepFields, i: usize, k: &Kit) -> El {
    let area = |label: &str, placeholder: String, rows: usize| {
        TextArea::new(&step.text)
            .placeholder(placeholder)
            .label(tr(label))
            .width(None)
            .rows(rows)
            .on_edit(move |s: &mut App| &mut s.workflow_editor.steps[i].text)
            .build(k)
            .key("step-text")
    };
    match step.kind {
        StepType::Ask => {
            let placeholder = tr("What to do. For example: Write this week's report in report.md, from the git log.");
            Field::new().label(tr("What to do")).control(area("What to do", placeholder, 4)).build(k)
        }
        StepType::Approve => {
            let placeholder = tr("What to check before going on. For example: Read report.md. Publish it?");
            Field::new().label(tr("What to check")).control(area("What to check", placeholder, 4)).build(k)
        }
        StepType::Decide => {
            let placeholder = tr("A yes-or-no question. For example: Did every test pass?");
            form::field(
                mark("Question"),
                mark("The agent answers Yes or No first, then says why."),
                area("Question", placeholder, 3),
                k,
            )
        }
        StepType::Post => {
            let placeholder = tr("What to post. For example: This week's notes are in notes.md.");
            form::field(
                mark("Message"),
                mark(
                    "Posted in the channel as a note from the workflow. Mentioning an agent here doesn't start it: use \
                     Ask an agent for that.",
                ),
                area("Message", placeholder, 4),
                k,
            )
        }
        StepType::Wait => wait_field(app, step, i, k),
        StepType::Split | StepType::Join => super::workflow_split::field(app, i, k).unwrap_or_else(rune::el),
    }
}

/// A Wait's choice of For (some minutes) or Until (a time of day), and the field for it.
fn wait_field(app: &App, step: &StepFields, i: usize, k: &Kit) -> El {
    let choice = SegmentedControl::new(&[tr("For"), tr("Until")], Some(usize::from(step.until)))
        .label(tr("Wait"))
        .fit()
        .on_pick(move |s: &mut App, n, _| s.set_step_wait_until(i, n == 1))
        .build(k)
        .key("step-wait");
    let (input, help) = if step.until {
        let time = TextInput::new(&step.time)
            .placeholder("09:00")
            .label(tr("Time"))
            .width(Some(120.0))
            .on_edit(move |s: &mut App| &mut s.workflow_editor.steps[i].time)
            .build(k)
            .key("step-wait-time");
        // The core works out the time in its own zone: the server's, when connected to one.
        let help = match app.core.place() {
            rtveli_core::Place::Here => {
                mark("24-hour, like 09:00. It goes on the next time the clock shows it, on this computer.")
            }
            rtveli_core::Place::Server { .. } => {
                mark("24-hour, like 09:00. It goes on the next time the clock shows it, on the server.")
            }
        };
        (time, help)
    } else {
        let minutes = TextInput::new(&step.minutes)
            .placeholder("30")
            .label(tr("minutes"))
            .width(Some(96.0))
            .on_edit(move |s: &mut App| &mut s.workflow_editor.steps[i].minutes)
            .build(k)
            .key("step-wait-minutes");
        let input = row()
            .gap(style::S)
            .center_y()
            .child(minutes)
            .child(text(tr("minutes")).font(k.ty.ui).color(k.c.text_muted));
        (input, mark("From 1 to 10080 minutes (a week)."))
    };
    let controls = rune::col().w_full().gap(style::S).child(row().child(choice)).child(input);
    form::group(mark("Wait"), help, controls, k)
}
