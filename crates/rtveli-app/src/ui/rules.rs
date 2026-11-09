//! Permission rules as rows: who they answer for, yes or no, and the pattern, with Remove for
//! those who manage the workspace.

use rtveli_core::model::{AgentId, PermissionRule};
use rtveli_i18n::tr;
use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

use super::{avatar, tone};
use crate::app::App;

/// The rules for `agent` (and for everyone), or all of them with `None`.
pub fn list(app: &App, agent: Option<AgentId>, k: &Kit) -> El {
    let manage = app.core.place().can_manage();
    let rules: Vec<&PermissionRule> =
        app.core.rules().iter().filter(|r| agent.is_none() || r.agent.is_none() || r.agent == agent).collect();
    let mut body = col().key("rules").w_full().gap(0.0);
    if rules.is_empty() {
        let note = match agent {
            Some(_) => {
                tr("No rules yet. Press \u{201c}Always allow\u{201d} when it asks, and it won't ask about that again.")
            }
            None => tr("No rules yet. Press \u{201c}Always allow\u{201d} when an agent asks, or add one here."),
        };
        return body.child(text(note).key("rules-empty").font(k.ty.small).color(k.c.text_muted).wrap().w_full());
    }
    for (i, rule) in rules.into_iter().enumerate() {
        let id = rule.id;
        let (who, face) = match rule.agent.and_then(|a| app.core.agent(a)) {
            Some(agent) => (agent.name().to_string(), avatar::agent(app, agent.id, 22.0)),
            None => (tr("Every agent"), row().size(22.0, 22.0).radius(11.0).fill(tone(k, 0.08))),
        };
        let (verdict, color) = if rule.allow { (tr("Allow"), k.c.success.fg) } else { (tr("Refuse"), k.c.danger.fg) };
        let mut line = row()
            .key(format!("rule-{}", id.0))
            .w_full()
            .py(8.0)
            .gap(10.0)
            .center_y()
            .child(face)
            .child(text(who).font(k.ty.small_medium).color(k.c.text_base))
            .child(text(verdict).font(k.ty.small_medium).color(color))
            .child(text(rule.pattern.clone()).font(k.ty.mono).color(k.c.text_muted).truncate().grow(1.0).shrink());
        if manage {
            line = line.child(
                Button::new(tr("Remove"))
                    .variant(ButtonVariant::GhostMuted)
                    .on_press(move |s: &mut App| s.remove_rule(id))
                    .build(k)
                    .key(format!("rule-remove-{}", id.0)),
            );
        }
        if i > 0 {
            body = body.child(rune::el().w_full().h(1.0).fill(k.c.border_weak));
        }
        body = body.child(line);
    }
    body
}
