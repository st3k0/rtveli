//! The first start's checklist, above the first agent's form: each agent program, whether it's
//! installed and signed in, the one to start with, and a demo agent to try first.

use rtveli_core::model::{CheckState, ProviderKind};
use rtveli_i18n::tr;
use rune::{El, col, el, row, spacer, text};
use rune_kit::{Button, ButtonVariant, Kit, Spinner};

use super::{logos, tone};
use crate::app::{App, short_label};

pub fn checklist(app: &App, k: &Kit, width: f32) -> El {
    let mut list = col().key("first-run-programs").w_full().gap(0.0);
    let chosen = app.agent_editor.provider.kind;
    for kind in ProviderKind::ALL.into_iter().filter(|k| k.is_program()) {
        list = list.child(program(app, kind, kind == chosen, k));
    }
    let checking = ProviderKind::ALL.into_iter().any(|kind| app.core.checking_provider(kind));
    col()
        .key("first-run")
        .padding(16.0)
        .radius(12.0)
        .fill(tone(k, 0.03))
        .border(1.0, k.c.border_weak)
        .w_full()
        .max_w(width)
        .gap(12.0)
        .child(
            row()
                .w_full()
                .center_y()
                .child(text(tr("Get set up")).font(k.ty.ui_medium).color(k.c.text_base))
                .child(spacer())
                .child(
                    Button::new(tr("Check again"))
                        .variant(ButtonVariant::GhostMuted)
                        .disabled(checking)
                        .on_press(App::recheck_programs)
                        .build(k)
                        .key("first-run-recheck"),
                ),
        )
        .child(
            text(tr("Agents run on the programs you already use, signed in as they are in a terminal. \
                 Here's what this computer has; pick one that's ready for your first agent."))
            .font(k.ty.small)
            .color(k.c.text_muted)
            .wrap()
            .w_full(),
        )
        .child(list)
        .child(el().w_full().h(1.0).fill(k.c.border_weak))
        .child(
            row()
                .w_full()
                .gap(12.0)
                .center_y()
                .child(
                    text(tr("Not ready to choose? A demo agent answers and pretends to work, spending nothing."))
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .wrap()
                        .grow(1.0)
                        .shrink(),
                )
                .child(
                    Button::new(tr("Try a demo agent"))
                        .variant(ButtonVariant::Neutral)
                        .on_press(App::make_demo_agent)
                        .build(k)
                        .key("first-run-demo"),
                ),
        )
}

/// One program: its mark, whether it's ready, and Use when it is.
fn program(app: &App, kind: ProviderKind, chosen: bool, k: &Kit) -> El {
    let (status, color, ready): (El, _, bool) = if app.core.checking_provider(kind) {
        (
            row()
                .gap(6.0)
                .center_y()
                .child(Spinner::new().size(11.0).color(k.c.text_muted).build(k))
                .child(text(tr("Checking…")).font(k.ty.small).color(k.c.text_muted)),
            k.c.text_muted,
            false,
        )
    } else if let Some(check) = app.core.provider_check(kind) {
        let (word, color) = match check.state {
            CheckState::Ready => (tr("Ready"), k.c.success.fg),
            CheckState::SignedOut => (tr("Needs signing in"), k.c.warning.fg),
            CheckState::Missing => (tr("Not installed"), k.c.text_faint),
            CheckState::Unclear => (tr("Installed"), k.c.text_muted),
        };
        // How to install it is long: it shows on hover, so the list stays short.
        let line = match check.state {
            CheckState::Ready | CheckState::Missing => word,
            // It says what to do, which says it isn't signed in.
            CheckState::SignedOut => check.detail.clone(),
            CheckState::Unclear => format!("{word}. {}", check.detail),
        };
        let help = if check.state == CheckState::Missing { check.detail.clone() } else { String::new() };
        (
            text(line).font(k.ty.small).color(k.c.text_muted).wrap().w_full().help(help),
            color,
            matches!(check.state, CheckState::Ready | CheckState::Unclear),
        )
    } else {
        (text(tr("Not checked")).font(k.ty.small).color(k.c.text_faint), k.c.text_faint, false)
    };
    let mut line = row()
        .key(format!("first-run-{}", kind.id()))
        .w_full()
        .gap(10.0)
        .py(7.0)
        .center_y()
        .child(el().size(7.0, 7.0).radius(4.0).fill(color))
        .child(logos::logo(kind, 16.0, k))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(1.0)
                .child(text(tr(short_label(kind))).font(k.ty.small_medium).color(k.c.text_base))
                .child(status),
        );
    if ready {
        line = line.child(
            Button::new(if chosen { tr("Chosen") } else { tr("Use") })
                .variant(if chosen { ButtonVariant::Submit } else { ButtonVariant::GhostMuted })
                .on_press(move |s: &mut App| s.use_provider(kind))
                .build(k)
                .key(format!("first-run-use-{}", kind.id())),
        );
    }
    line
}
