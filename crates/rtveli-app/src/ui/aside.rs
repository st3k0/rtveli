//! A side question's card: it floats over the bottom of the chat, as wide as the conversation,
//! and shows the question to one agent and its answer, which only the person who asked sees and
//! the chat doesn't keep. One card per agent; with several open in a chat, one shows and the
//! others are chips in its head.

use rtveli_core::SideState;
use rtveli_core::model::{AgentId, Channel};
use rtveli_i18n::{tr, trf, trn};
use rune::{El, ScrollSpec, col, row, spacer, text, text_input};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, Kit, ScrollBar, Spinner};

use super::{avatar, icons, message, style};
use crate::app::App;

/// How much of the conversation the card may cover, and in a narrow window.
const COVER: f32 = 0.5;
const COVER_NARROW: f32 = 0.6;
/// The card's head, subline and field, around the answer that scrolls.
const AROUND: f32 = 118.0;

/// A line of no height under the conversation, which the shown card stands on.
pub fn line(app: &App, channel: &Channel, k: &Kit) -> El {
    let line = row().w_full().h(0.0);
    let Some(card) = card(app, channel, k) else { return line };
    let column = row()
        .w_full()
        .justify_center()
        .px(20.0)
        .child(col().w_full().max_w(super::chat::COLUMN).child(card))
        .pin(Some(0.0), None, Some(0.0), Some(8.0));
    line.child(column)
}

fn card(app: &App, channel: &Channel, k: &Kit) -> Option<El> {
    let id = app.shown_aside(channel.id)?;
    let agent = app.core.agent(id)?;
    let name = agent.name().to_string();
    let asked = app.side_answer(channel.id, id);
    let asking = asked.as_ref().is_some_and(|q| q.state == SideState::Asking);
    let key = format!("aside-{}", id.0);
    let inner = &style::on_float(k);
    let cover = if app.is_narrow() { COVER_NARROW } else { COVER };
    let most = (app.conversation_height * cover).max(AROUND + 60.0);

    let mut head = row()
        .key(format!("{key}-head"))
        .w_full()
        .h(34.0)
        .pl(12.0)
        .pr(4.0)
        .gap(8.0)
        .center_y()
        .child(avatar::agent(app, id, style::FACE_CHIP))
        .child(
            text(trf("Asking {name} on the side", &[("name", &name)]))
                .font(k.ty.small_medium)
                .color(k.c.text_base)
                .truncate()
                .shrink(),
        )
        .children(tabs(app, channel, id, inner))
        .child(spacer());
    if asking {
        head = head.child(
            Button::new(tr("Stop"))
                .variant(ButtonVariant::GhostMuted)
                .on_press(move |s: &mut App| s.stop_aside(id))
                .build(inner)
                .key(format!("{key}-stop")),
        );
    }
    head = head.child(
        IconButton::new(&icons::X)
            .variant(IconButtonVariant::GhostMuted)
            .label(tr("Close"))
            .help(tr("Close (Esc). The answer isn't kept."))
            .on_press(move |s: &mut App| s.close_aside(id))
            .build(inner)
            .key(format!("{key}-close")),
    );

    let mut about = tr("Only you see this, and it isn't kept in the chat.");
    if app.core.status(id, channel.id).is_busy() {
        about = format!("{about} {}", trf("{name} keeps working meanwhile.", &[("name", &name)]));
    }
    let about = text(about).font(k.ty.small).color(k.c.text_faint).wrap().w_full().px(12.0);

    let mut body = col().w_full().gap(8.0).px(12.0).pt(8.0).pb(10.0);
    if let Some(q) = &asked {
        body = body.child(
            text(trf("You asked: {question}", &[("question", &q.question)]))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate()
                .w_full(),
        );
        if q.answer.trim().is_empty() && asking {
            body = body.child(
                row()
                    .key(format!("{key}-state"))
                    .gap(6.0)
                    .center_y()
                    .child(Spinner::new().size(12.0).color(k.c.info.fg).build(k))
                    .child(text(tr("Reading the chat…")).font(k.ty.small).color(k.c.text_muted)),
            );
        } else if !q.answer.trim().is_empty() {
            let words = message::agent_words(app, &format!("{key}-code"), &q.answer, asking, inner);
            body = body.child(col().key(format!("{key}-answer")).w_full().child(words));
        }
        match q.state {
            SideState::Asking => {}
            SideState::Answered => body = body.child(answer_actions(app, &key, &q.answer, inner)),
            SideState::Stopped => {
                let said = match &q.error {
                    Some(why) => format!("{} {why}", tr("Stopped.")),
                    None => tr("Stopped."),
                };
                body = body.child(
                    text(said).key(format!("{key}-state")).font(k.ty.small).color(k.c.text_faint).wrap().w_full(),
                );
            }
            SideState::Failed => {
                let why = q.error.clone().unwrap_or_default();
                body = body.child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .child(
                            text(trf("The answer stopped: {reason}", &[("reason", &why)]))
                                .key(format!("{key}-state"))
                                .font(k.ty.small)
                                .color(k.c.danger.fg)
                                .wrap()
                                .grow(1.0)
                                .shrink(),
                        )
                        .child(
                            Button::new(tr("Try again"))
                                .variant(ButtonVariant::GhostMuted)
                                .on_press(move |s: &mut App| s.retry_aside(id))
                                .build(inner)
                                .key(format!("{key}-retry")),
                        ),
                );
            }
        }
    }
    if let Some(why) = app.asides.refused.get(&id) {
        body = body.child(
            text(trf("{name} can't answer on the side right now: {reason}", &[("name", &name), ("reason", why)]))
                .key(format!("{key}-state"))
                .font(k.ty.small)
                .color(k.c.danger.fg)
                .wrap()
                .w_full(),
        );
    }
    // The answer scrolls inside the card, following it as it streams in.
    let body = col()
        .key(format!("{key}-scroll"))
        .w_full()
        .child(body)
        .scroll(ScrollSpec { stick_bottom: true })
        .max_h(most - AROUND)
        .scroll_bar(k);

    let mut inside = col().w_full().pb(4.0).child(head).child(about).child(body);
    if !asking {
        inside = inside.child(field(app, &key, asked.is_some(), inner));
    }
    Some(style::grow_in(
        style::floating(col().key(key).w_full().max_h(most).child(inside), k),
        rune_kit::Placement::Bottom,
    ))
}

/// The other cards open in the chat, as chips that show them; in a narrow window, past one,
/// a count that shows the next.
fn tabs(app: &App, channel: &Channel, shown: AgentId, k: &Kit) -> Vec<El> {
    let others: Vec<AgentId> = app.aside_cards(channel.id).into_iter().filter(|&a| a != shown).collect();
    if app.is_narrow() && others.len() >= 2 {
        let next = others[0];
        let more = row()
            .key("aside-tabs-more")
            .role("button")
            .label(trn(others.len() as u64, "{n} more side question", "{n} more side questions", &[]))
            .focusable(true)
            .h(22.0)
            .px(8.0)
            .radius(11.0)
            .center()
            .fill(style::bubble(k))
            .child(text(format!("+{}", others.len())).font(k.ty.small_medium).color(k.c.text_muted))
            .on_press(move |s: &mut App| s.show_aside(next));
        return vec![k.interactive(more)];
    }
    others
        .into_iter()
        .map(|other| {
            let name = app.core.agent(other).map(|a| a.name().to_string()).unwrap_or_default();
            let mut chip = row()
                .key(format!("aside-tab-{}", other.0))
                .role("button")
                .label(trf("Asking {name} on the side", &[("name", &name)]))
                .help(trf("Asking {name} on the side", &[("name", &name)]))
                .focusable(true)
                .size(24.0, 24.0)
                .radius(12.0)
                .center()
                .child(avatar::agent(app, other, style::FACE_INLINE))
                .on_press(move |s: &mut App| s.show_aside(other));
            if app.side_asking(other) {
                chip = chip.child(
                    row()
                        .size(10.0, 10.0)
                        .center()
                        .radius(5.0)
                        .fill(k.c.bg_base)
                        .child(Spinner::new().size(8.0).color(k.c.info.fg).build(k))
                        .pin(None, None, Some(-1.0), Some(-1.0)),
                );
            }
            k.interactive(chip)
        })
        .collect()
}

/// Copy and Quote, under an answer.
fn answer_actions(app: &App, key: &str, answer: &str, k: &Kit) -> El {
    let copy_key = format!("{key}-copy");
    let copied = app.copied.as_deref() == Some(copy_key.as_str());
    let (glyph, label) = if copied { (&icons::CHECK, tr("Copied")) } else { (&icons::COPY, tr("Copy")) };
    let (copy_text, quoted, pressed_key) = (answer.to_string(), answer.to_string(), copy_key.clone());
    row()
        .gap(2.0)
        .child(
            IconButton::new(glyph)
                .variant(IconButtonVariant::GhostMuted)
                .label(label.clone())
                .help(label)
                .on_press_tx(move |s: &mut App, tx| s.copy(pressed_key.clone(), &copy_text, tx))
                .build(k)
                .key(copy_key),
        )
        .child(
            IconButton::new(&icons::QUOTE)
                .variant(IconButtonVariant::GhostMuted)
                .label(tr("Quote"))
                .help(tr("Quote in your message"))
                .on_press(move |s: &mut App| s.quote(&quoted))
                .build(k)
                .key(format!("{key}-quote")),
        )
}

/// Where the question is typed: Return asks, Escape closes the card.
fn field(app: &App, key: &str, again: bool, k: &Kit) -> El {
    let placeholder = if again { tr("Ask something else") } else { tr("Ask about this chat") };
    let input = text_input(&app.asides.field, k.ty.ui)
        .key(format!("{key}-text"))
        .w_full()
        .color(k.c.text_base)
        .placeholder(placeholder, k.c.text_faint)
        .on_edit(|s: &mut App| &mut s.asides.field)
        .on_input_key(|s: &mut App, key, _| s.aside_key(key))
        .on_submit(|s: &mut App, _| s.submit_aside());
    let empty = app.asides.field.text.trim().is_empty();
    row()
        .w_full()
        .gap(8.0)
        .px(12.0)
        .pt(6.0)
        .pb(6.0)
        .center_y()
        .child(
            row()
                .grow(1.0)
                .shrink()
                .min_h(32.0)
                .px(10.0)
                .py(6.0)
                .center_y()
                .radius(style::R_ROW)
                .fill(style::subtle(k))
                .border(1.0, k.c.border_weak)
                .child(input),
        )
        .child(
            Button::new(tr("Ask"))
                .variant(ButtonVariant::Submit)
                .help(tr("Ask (Return)"))
                .disabled(empty)
                .on_press(App::submit_aside)
                .build(k)
                .key(format!("{key}-ask")),
        )
}
