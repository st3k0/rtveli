//! An agent's ask for a secret it needs: the card in its chat, and the same controls on its card
//! in Waiting on you. An owner sets it (or replaces one by that name) or says no; members see
//! that it waits for an owner. The value is typed in the shared secret field, and never shown
//! again once set.

use rtveli_core::Place;
use rtveli_core::model::{AgentId, ChannelId, MessageId, SecretAnswer, SecretScope};
use rtveli_i18n::{tr, trf};
use rune::{El, TextStyle, col, icon, row, text};
use rune_kit::{Button, ButtonVariant, Checkbox, Kit, Markdown};

use super::{form, icons, style};
use crate::app::App;

/// "{agent} asks for {secret}", the secret's name set apart in mono. The sentence is translated
/// whole, then cut where the name goes, so the words stay in the order a language puts them.
pub fn heading(agent: &str, secret: &str, font: TextStyle, k: &Kit) -> El {
    let line = trf("{agent} asks for {secret}", &[("agent", agent), ("secret", "\u{0}")]);
    let (before, after) = line.split_once('\u{0}').unwrap_or((line.as_str(), ""));
    let words = |w: &str| text(w.to_string()).font(font).color(k.c.text_base);
    row()
        .shrink()
        .min_w(0.0)
        .center_y()
        .children((!before.is_empty()).then(|| words(before)))
        .child(text(secret.to_string()).font(k.ty.mono).color(k.c.text_base).truncate().shrink())
        .children((!after.is_empty()).then(|| words(after)))
}

fn agent_name(app: &App, agent: Option<AgentId>) -> String {
    agent.and_then(|a| app.core.agent(a)).map_or_else(|| tr("An agent"), |a| a.name().to_string())
}

/// The card in the chat: while it waits, what's asked and why, and the controls (or, for
/// members, that it waits for an owner); once answered, one muted line without the value.
pub fn card(
    app: &App,
    channel: ChannelId,
    message: MessageId,
    agent: Option<AgentId>,
    (name, why): (&str, &str),
    answer: Option<&SecretAnswer>,
    k: &Kit,
) -> El {
    let who = agent_name(app, agent);
    if let Some(answer) = answer {
        return text(answered(app, answer, name, &who)).font(k.ty.small).color(k.c.text_muted).wrap().w_full();
    }
    let prefix = format!("secret-ask-{}", message.0);
    let mut card = col()
        .w_full()
        .gap(10.0)
        .padding(style::M)
        .radius(style::R_CARD)
        .fill(style::subtle(k))
        .border(1.0, k.c.warning.border)
        .child(
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .child(icon(&icons::KEY_ROUND, 13.0).color(k.c.warning.fg))
                .child(heading(&who, name, k.ty.small_medium, k)),
        );
    if !why.trim().is_empty() {
        card = card.child(Markdown::new(why.to_string()).style(super::markdown_style(k)).selectable(true).build(k));
    }
    match agent {
        Some(agent) => card.child(controls(app, &prefix, (channel, message), agent, name, None, k)),
        None => card,
    }
}

/// "You set GITHUB_TOKEN for Rusa." / "Mk said no to GITHUB_TOKEN."
fn answered(app: &App, answer: &SecretAnswer, name: &str, agent: &str) -> String {
    let you = answer.by == "The user" || app.core.place().me().is_some_and(|me| me.name == answer.by);
    match (answer.set, answer.kept, you) {
        (true, true, true) => trf("You kept {secret} for {agent}.", &[("secret", name), ("agent", agent)]),
        (true, true, false) => {
            trf("{name} kept {secret} for {agent}.", &[("name", &answer.by), ("secret", name), ("agent", agent)])
        }
        (true, false, true) => trf("You set {secret} for {agent}.", &[("secret", name), ("agent", agent)]),
        (true, false, false) => {
            trf("{name} set {secret} for {agent}.", &[("name", &answer.by), ("secret", name), ("agent", agent)])
        }
        (false, _, true) => trf("You said no to {secret}.", &[("secret", name)]),
        (false, _, false) => trf("{name} said no to {secret}.", &[("name", &answer.by), ("secret", name)]),
    }
}

/// What answers an ask, keyed under `prefix`: the value field and Set, or for one already set
/// Replace; No; and `open` after them (Open chat, in Waiting on you). Members get a line saying
/// it waits for an owner.
pub fn controls(
    app: &App,
    prefix: &str,
    (channel, message): (ChannelId, MessageId),
    agent: AgentId,
    name: &str,
    open: Option<El>,
    k: &Kit,
) -> El {
    let mut out = col().w_full().gap(8.0);
    if !app.core.place().can_manage() {
        let line = text(tr("Waiting for an owner.")).key(format!("{prefix}-waiting")).font(k.ty.small);
        return out.child(line.color(k.c.text_muted)).children(open.map(|o| row().child(o)));
    }
    let who = agent_name(app, Some(agent));
    let secret = app.core.secrets().into_iter().find(|s| s.name == name);
    let draft = app.secret_asks.get(&message);
    let replacing = draft.is_some_and(|d| d.replacing);
    let small = |words: String, key: &str| {
        text(words).key(format!("{prefix}-{key}")).font(k.ty.small).color(k.c.text_muted).wrap().w_full()
    };
    let name_owned = name.to_string();
    let no = Button::new(tr("No"))
        .variant(ButtonVariant::GhostMuted)
        .on_press(move |s: &mut App| s.decline_secret_ask(channel, message))
        .build(k)
        .key(format!("{prefix}-no"));

    // One by that name that can be read: keep it as it is, or replace it.
    if let Some(secret) = secret.as_ref().filter(|s| !s.unreadable && !replacing) {
        out = out.child(
            text(trf("{secret} is already set ({hint}).", &[("secret", name), ("hint", &secret.hint)]))
                .key(format!("{prefix}-current"))
                .font(k.ty.ui)
                .color(k.c.text_base)
                .wrap()
                .w_full(),
        );
        // Keep widens who may use it when the agent is left out: then it says so, and isn't the
        // button a press "to leave things as they are" lands on.
        let widens = !secret.scope.allows(agent);
        if widens {
            let kept = super::settings::secrets::scope_words(app, &secret.scope).0;
            out = out.child(small(
                trf("It's kept for {names}. Keep lets {agent} use it too.", &[("names", &kept), ("agent", &who)]),
                "scope",
            ));
        }
        let keep =
            Button::new(if widens { trf("Keep, and let {agent} use it", &[("agent", &who)]) } else { tr("Keep") })
                .variant(if widens { ButtonVariant::Neutral } else { ButtonVariant::Submit })
                .on_press(move |s: &mut App| s.keep_secret_ask(channel, message))
                .build(k)
                .key(format!("{prefix}-keep"));
        let replace = Button::new(tr("Replace"))
            .variant(ButtonVariant::Neutral)
            .on_press(move |s: &mut App| s.replace_secret_ask(message, true))
            .build(k)
            .key(format!("{prefix}-replace"));
        return out.child(row().gap(8.0).flex_wrap().child(keep).child(replace).child(no).children(open));
    }

    if secret.as_ref().is_some_and(|s| s.unreadable) && !replacing {
        out = out.child(
            row().w_full().gap(6.0).center_y().child(icon(&icons::CIRCLE_ALERT, 13.0).color(k.c.warning.fg)).child(
                text(tr("Its saved value can't be read here. Paste it again."))
                    .key(format!("{prefix}-unreadable"))
                    .font(k.ty.small)
                    .color(k.c.warning.fg)
                    .wrap()
                    .grow(1.0)
                    .shrink(),
            ),
        );
    }
    let typed = draft.is_some_and(|d| !d.value.text.trim().is_empty());
    let (value, revealed) = match draft {
        Some(draft) => (draft.value.clone(), draft.revealed),
        None => (crate::app::value_field(), false),
    };
    let set_name = name_owned.clone();
    let submit_name = name_owned.clone();
    out = out.child(form::secret_value(
        form::SecretInput {
            key: &format!("{prefix}-value"),
            draft: &value,
            revealed,
            placeholder: trf("Paste {secret}", &[("secret", name)]),
        },
        move |s: &mut App| &mut s.secret_ask(message).value,
        move |s: &mut App| s.toggle_secret_ask_shown(message),
        move |s: &mut App| s.set_secret_ask(channel, message, &submit_name),
        k,
    ));
    // One by that name keeps its scope: the new value reaches those agents too, so the card
    // doesn't say "only", and doesn't offer every agent.
    let others = secret.as_ref().map(|s| super::settings::secrets::scope_words(app, &s.scope));
    let here = matches!(app.core.place(), Place::Here);
    let note = match (&others, here) {
        (None | Some((_, true)), true) => trf(
            "Saved encrypted on this computer, for {agent} only. {agent} gets it the next time it starts.",
            &[("agent", &who)],
        ),
        (None | Some((_, true)), false) => trf(
            "Saved encrypted on the server, for {agent} only. {agent} gets it the next time it starts.",
            &[("agent", &who)],
        ),
        (Some(_), _) if secret.as_ref().is_some_and(|s| s.scope == SecretScope::All) => {
            if here {
                tr(
                    "Saved encrypted on this computer, for every agent. They get the new value the next time they start.",
                )
            } else {
                tr("Saved encrypted on the server, for every agent. They get the new value the next time they start.")
            }
        }
        (Some((names, false)), true) => trf(
            "Saved encrypted on this computer, for {agent}. Agents in its scope ({names}) get the new value too.",
            &[("agent", &who), ("names", names)],
        ),
        (Some((names, false)), false) => trf(
            "Saved encrypted on the server, for {agent}. Agents in its scope ({names}) get the new value too.",
            &[("agent", &who), ("names", names)],
        ),
    };
    out = out.child(small(note, "note"));
    if secret.is_none() {
        out = out.child(
            Checkbox::new(draft.is_some_and(|d| d.every))
                .label(tr("Let every agent use it"))
                .on_toggle(move |s: &mut App| s.toggle_secret_ask_every(message))
                .build(k)
                .key(format!("{prefix}-every")),
        );
    }
    let set = Button::new(tr("Set"))
        .variant(ButtonVariant::Submit)
        .disabled(!typed)
        .on_press(move |s: &mut App| s.set_secret_ask(channel, message, &set_name))
        .build(k)
        .key(format!("{prefix}-set"));
    let back = if replacing {
        Button::new(tr("Cancel"))
            .variant(ButtonVariant::GhostMuted)
            .on_press(move |s: &mut App| s.replace_secret_ask(message, false))
            .build(k)
            .key(format!("{prefix}-cancel"))
    } else {
        no
    };
    out.child(row().gap(8.0).flex_wrap().child(set).child(back).children(open))
}
