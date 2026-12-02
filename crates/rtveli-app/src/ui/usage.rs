//! Usage, from the rail. Top to bottom: how today and the period stand, the limits (each
//! provider's plan windows and the budgets), spending day by day, who and where it went, and each
//! model with its price. The header's switch looks back a week, a month or a quarter; the limits
//! keep their own periods. The web client and the iOS app lay out the same page.

use rtveli_core::Place;
use rtveli_core::model::{
    Account, AccountId, AgentId, BudgetState, ChannelId, DaySpend, ModelPrice, ProviderKind, Share, Spend, Timestamp,
    UsageRange, UsageReport, UsageWindow,
};
use rtveli_i18n::{mark, tr, trf};
use rune::{El, col, el, icon, row, spacer, text};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

use super::settings::{divided, list_card, section};
use super::spend::{
    in_out_label, limit_label, limit_spent_label, limit_used, money_of, nice_ceiling, percent_label, scale_dollars,
    scale_tokens, share, spend_label, tokens_label, whole,
};
use crate::app::{App, ChatRef, Confirm, Measure, UsageForm, short_label};
use crate::ui::{avatar, form, icons, logos, style, time};

/// A page across the whole window, as the Marketplace is. The period's switch stays in the
/// header while the page scrolls. `width` is the window's, as layout has it now: what fits side
/// by side is decided from it, on the first frame too.
pub fn view(app: &App, width: f32, k: &Kit) -> El {
    col()
        .key("usage-page")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(header(app, k))
        .child(style::separator(k))
        .child(super::scrolling("usage-page-scroll", parts(app, width, k), k))
}

fn header(app: &App, k: &Kit) -> El {
    let ranges =
        [("usage-range-7", mark("7 days")), ("usage-range-30", mark("30 days")), ("usage-range-90", mark("90 days"))];
    let items = UsageRange::ALL
        .into_iter()
        .zip(ranges)
        .map(|(range, (key, words))| -> form::Segment {
            (key, tr(words), Box::new(move |s: &mut App| s.set_usage_range(range)))
        })
        .collect();
    let chosen = UsageRange::ALL.iter().position(|range| *range == app.usage.range).unwrap_or(1);
    style::header_bar("usage-page-header")
        .child(icon(&icons::CHART_COLUMN, 16.0).color(k.c.icon_muted))
        .child(style::header_title(tr("Usage"), k))
        .child(spacer())
        .child(row().child(form::segments("usage-range", tr("Period"), items, chosen, false, k)))
}

fn parts(app: &App, width: f32, k: &Kit) -> El {
    let page = col().w_full().padding(style::PAGE).gap(style::PAGE);
    let Some(report) = &app.usage.report else {
        return page.child(match &app.usage.error {
            Some(error) => style::empty_state(
                "usage-failed",
                &icons::CIRCLE_ALERT,
                tr("Couldn't load usage"),
                error.clone(),
                Some(Button::new(tr("Try again")).on_press(App::load_usage).build(k).key("usage-retry")),
                k,
            ),
            None => row()
                .key("usage-loading")
                .w_full()
                .py(48.0)
                .center()
                .child(text(tr("Loading\u{2026}")).font(k.ty.ui).color(k.c.text_muted)),
        });
    };
    let wide = two_fit(width);
    let mut page = page;
    if let Some(error) = &app.usage.error {
        page = page.child(form::error("usage-error", error, k));
    }
    let spent = !report.total.tokens.is_empty() && !report.days.is_empty();
    page = page.child(if spent { tiles(app, report, width, k) } else { nothing_spent(app, report, k) });
    page = page.child(limits(app, report, wide, k));
    if spent {
        page = page.child(over_time(app, report, width, k));
        if !report.agents.is_empty() {
            let total = report.total.tokens.total();
            page = page.child(pair(
                section(mark("By agent"), shares(app, Rows::Agents, &report.agents, total, k), k),
                section(mark("By channel"), shares(app, Rows::Channels, &report.channels, total, k), k),
                wide,
            ));
        }
    }
    if spent || !report.prices.is_empty() || !report.models.is_empty() {
        page = page.child(models(app, report, k));
    }
    page
}

/// The room the page's parts have in a window `width` wide: the rail, the card's edges and the
/// page's padding taken off.
fn content_width(width: f32) -> f32 {
    width - 56.0 - 8.0 - 2.0 * style::PAGE
}

/// The narrowest a list on the page reads well.
const COLUMN: f32 = 420.0;
/// The narrowest a summary tile reads well.
const TILE: f32 = 200.0;

/// Whether two lists fit side by side in a window `width` wide.
fn two_fit(width: f32) -> bool {
    content_width(width) >= 2.0 * COLUMN + style::PAGE
}

/// Two parts side by side, each as wide as the other, or one above the other.
fn pair(a: El, b: El, wide: bool) -> El {
    if wide {
        row()
            .w_full()
            .gap(style::PAGE)
            .items_start()
            .child(a.w(0.0).grow(1.0).min_w(0.0))
            .child(b.w(0.0).grow(1.0).min_w(0.0))
    } else {
        col().w_full().gap(style::PAGE).child(a).child(b)
    }
}

/// How many days the report on screen covers, as its words say it.
fn days_of(report: &UsageReport) -> String {
    report.days.len().to_string()
}

/// A small icon on a rounded square, where a row has no face of its own: a channel, the workspace.
fn tile_face(glyph: &'static rune::Icon, size: f32, k: &Kit) -> El {
    row()
        .size(size, size)
        .radius((size * 0.3).round())
        .center()
        .fill(style::selected(k))
        .child(icon(glyph, (size * 0.65).round()).color(k.c.icon_muted))
}

// ── Summary ─────────────────────────────────────────────────────────────────────────────────────

/// Today, the period, and who spent most: three across where each has room, else one a line.
fn tiles(app: &App, report: &UsageReport, width: f32, k: &Kit) -> El {
    let today = report.days.last().map(|day| day.spend).unwrap_or_default();
    let mut all = vec![today_tile(today, k), period_tile(report, k)];
    all.extend(top_tile(app, report, k));
    let across = content_width(width) >= all.len() as f32 * TILE + (all.len() as f32 - 1.0) * style::M;
    if across {
        let mut line = row().key("usage-tiles").w_full().gap(style::M).items_stretch();
        for tile in all {
            line = line.child(tile.w(0.0).grow(1.0).min_w(0.0));
        }
        line
    } else {
        let mut stack = col().key("usage-tiles").w_full().gap(style::M);
        for tile in all {
            stack = stack.child(tile);
        }
        stack
    }
}

/// A summary tile: its caption; the big line and the small ones come after.
fn tile(key: &str, caption: String, k: &Kit) -> El {
    style::card(k)
        .key(key.to_string())
        .padding(style::L)
        .gap(style::XS)
        .child(text(caption).font(k.ty.small_medium).color(k.c.text_muted))
}

fn big(words: String, k: &Kit) -> El {
    text(words).font(super::title(k)).color(k.c.text_base).truncate()
}

fn small(words: String, k: &Kit) -> El {
    text(words).font(k.ty.small).color(k.c.text_muted).wrap().w_full()
}

fn faint(words: String, k: &Kit) -> El {
    text(words).font(k.ty.small).color(k.c.text_faint).wrap().w_full()
}

/// A spend's leading number: its money where it cost some, else its tokens.
fn leading(spend: Spend) -> String {
    match money_of(spend) {
        Some(cost) => rtveli_core::model::dollars(cost),
        None => tokens_label(spend.tokens.total()),
    }
}

fn today_tile(today: Spend, k: &Kit) -> El {
    let out = tile("usage-today", tr("Today"), k);
    if today.tokens.is_empty() {
        return out.child(text(tr("Nothing yet")).font(super::title(k)).color(k.c.text_muted));
    }
    let mut out = out.child(big(leading(today), k).key("usage-today-label"));
    if money_of(today).is_some() {
        out = out.child(small(tokens_label(today.tokens.total()), k));
    }
    out.child(faint(in_out_label(today.tokens), k))
}

fn period_tile(report: &UsageReport, k: &Kit) -> El {
    let (n, total) = (days_of(report), report.total);
    let mut out = tile("usage-total", trf("Last {n} days", &[("n", &n)]), k)
        .child(big(leading(total), k).key("usage-total-label"));
    if money_of(total).is_some() {
        let tokens = tokens_label(total.tokens.total());
        out = out.child(small(
            if report.unpriced.is_empty() {
                tokens
            } else {
                let unpriced = rtveli_core::model::count_label(report.unpriced.total());
                trf("{tokens} \u{b7} {unpriced} with no price", &[("tokens", &tokens), ("unpriced", &unpriced)])
            },
            k,
        ));
    }
    if let Some(change) = change_line(report) {
        out = out.child(small(change, k).key("usage-change"));
    }
    out.child(faint(in_out_label(total.tokens), k))
}

/// The period against the equally long one before it, in tokens: the one measure every turn has.
/// Nothing when the server didn't say what came before.
fn change_line(report: &UsageReport) -> Option<String> {
    let n = days_of(report);
    let before = report.previous?.tokens.total();
    let now = report.total.tokens.total();
    if before == 0 {
        return Some(trf("Nothing spent in the {n} days before.", &[("n", &n)]));
    }
    let apart = now.abs_diff(before);
    let percent = whole(apart as f64 / before as f64 * 100.0);
    let args = [("percent", percent.as_str()), ("n", n.as_str())];
    // Within a hundredth of what came before, counted in whole tokens.
    Some(if u128::from(apart) * 100 <= u128::from(before) {
        trf("About the same as the {n} days before", &[("n", &n)])
    } else if now > before {
        trf("{percent}% more tokens than the {n} days before", &args)
    } else {
        trf("{percent}% fewer tokens than the {n} days before", &args)
    })
}

/// Who spent most: pressing it opens that agent, unless it's gone.
fn top_tile(app: &App, report: &UsageReport, k: &Kit) -> Option<El> {
    let top = report.agents.first()?;
    let percent = percent_label(top.spend.tokens.total(), report.total.tokens.total());
    let of_spending = trf("{percent}% of spending", &[("percent", &percent)]);
    let (face, name, color) = match top.id {
        Some(id) => (avatar::agent(app, AgentId(id), style::FACE_CHIP), top.name.clone(), k.c.text_base),
        None => (tile_face(&icons::BOT, style::FACE_CHIP, k), tr("A deleted agent"), k.c.text_muted),
    };
    let label = format!("{}: {name}, {of_spending}, {}", tr("Spent most"), spend_label(top.spend));
    let out = tile("usage-most", tr("Spent most"), k)
        .child(
            row()
                .w_full()
                .gap(style::S)
                .center_y()
                .child(face)
                .child(text(name).font(super::title(k)).color(color).truncate().shrink().min_w(0.0)),
        )
        .child(small(of_spending, k))
        .child(faint(spend_label(top.spend), k));
    Some(match top.id {
        Some(id) => k.interactive(
            out.role("button")
                .label(label)
                .focusable(true)
                .focus_ring(2.0, 1.0, k.c.border_focus)
                .on_press(move |s: &mut App| s.open_spender(ChatRef::Agent(AgentId(id)))),
        ),
        None => out,
    })
}

/// Nothing was spent in the period: say so where the summary would be, and offer a longer look.
fn nothing_spent(app: &App, report: &UsageReport, k: &Kit) -> El {
    let longer = (app.usage.range != UsageRange::Quarter).then(|| {
        Button::new(tr("Show 90 days"))
            .on_press(|s: &mut App| s.set_usage_range(UsageRange::Quarter))
            .build(k)
            .key("usage-show-90")
    });
    style::empty_state(
        "usage-empty",
        &icons::CHART_COLUMN,
        trf("Nothing spent in the last {n} days.", &[("n", &days_of(report))]),
        tr("What agents spend shows here, by day, agent, channel and model."),
        longer,
        k,
    )
}

// ── Limits ──────────────────────────────────────────────────────────────────────────────────────

/// The plans' windows and the budgets. Neither follows the period's switch, so each row says its
/// own period.
fn limits(app: &App, report: &UsageReport, wide: bool, k: &Kit) -> El {
    section(mark("Limits"), pair(plans(app, k), budgets(app, report, k), wide), k)
}

/// One limit: a face, what it is and where it stands, what can be done about it, and under them
/// a meter the row's whole width, so every meter in the card shares both edges.
struct Limit {
    key: String,
    face: El,
    title: String,
    sub: String,
    /// How full, 0 to 1.
    used: f32,
    /// From 80% of the way: said in amber. Judged on the number the words show, where they show one.
    near: bool,
    /// Whether it's reached: said in red, and in words.
    reached: bool,
    trailing: Vec<El>,
    /// What waits on it, under the meter.
    under: Vec<El>,
}

/// A limit's colour, here only: info, amber once it's near, red once it's reached. Other screens'
/// meters keep `style::meter_color`, which never turns red.
fn limit_color(near: bool, reached: bool, k: &Kit) -> rune::Color {
    if reached {
        k.c.danger.fg
    } else if near {
        k.c.warning.fg
    } else {
        k.c.info.fg
    }
}

fn limit_row(limit: Limit, k: &Kit) -> El {
    let color = limit_color(limit.near, limit.reached, k);
    let sub_color = if limit.reached || limit.near { color } else { k.c.text_muted };
    col()
        .key(limit.key)
        .w_full()
        .px(style::M)
        .py(style::ROW_PY)
        .gap(style::S)
        .child(
            row()
                .w_full()
                .min_h(24.0)
                .gap(style::S)
                .center_y()
                .child(limit.face)
                .child(text(limit.title).font(k.ty.ui_medium).color(k.c.text_base))
                .child(text(limit.sub).font(k.ty.small).color(sub_color).truncate().grow(1.0).min_w(0.0))
                .children(limit.trailing),
        )
        .child(style::meter(if limit.reached { 1.0 } else { limit.used }, color, k))
        .children(limit.under)
}

/// Each provider's plan as its sessions last reported it: a row a window, account by account.
/// By provider, the account its new sessions use now first, then its own sign-in, then the others
/// in their order: the order a server's snapshot lists them in, so every client shows the same.
fn plans(app: &App, k: &Kit) -> El {
    let accounts = app.core.accounts();
    let now = Timestamp::now();
    let mut rows = Vec::new();
    let mut taken = std::collections::HashSet::new();
    for kind in ProviderKind::ALL.iter().copied() {
        let added: Vec<&Account> = accounts.iter().filter(|a| a.kind == kind).collect();
        let own = match app.core.place() {
            Place::Here => tr(Account::OWN_SIGN_IN),
            Place::Server { .. } => tr(Account::SERVER_SIGN_IN),
        };
        let pool = std::iter::once((None, own)).chain(added.iter().map(|a| (Some(a.id), a.name.clone()))).collect();
        for (account, name) in in_use_first(pool, app.core.account_in_use(kind)) {
            // The account is named only where there's more than one to tell apart.
            let name = (!added.is_empty()).then_some(name);
            let base = match account {
                Some(account) => format!("usage-plan-{}-{}", kind.id(), account.0),
                None => format!("usage-plan-{}", kind.id()),
            };
            for (i, window) in app.core.plan_usage_of(kind, account).iter().enumerate() {
                // A second window on the same account takes its place in the list, to tell them
                // apart (and again, should that read as another account's key).
                let mut key = base.clone();
                while !taken.insert(key.clone()) {
                    key.push_str(&format!("-{i}"));
                }
                rows.push(plan_row(key, kind, name.as_deref(), window, now, k));
            }
        }
    }
    let mut list = list_card(k).key("usage-plans");
    if rows.is_empty() {
        return list.child(style::card_note(tr("No provider has reported its plan's limits yet."), k));
    }
    for (i, line) in rows.into_iter().enumerate() {
        list = list.child(divided(i, line, k));
    }
    list
}

/// A provider's accounts (`None`: its own sign-in, then the added ones in their order) with the
/// one new sessions use now moved to the front, the rest as they were.
fn in_use_first<T>(mut pool: Vec<(Option<AccountId>, T)>, in_use: Option<AccountId>) -> Vec<(Option<AccountId>, T)> {
    pool.sort_by_key(|(account, _)| *account != in_use);
    pool
}

fn plan_row(
    key: String,
    kind: ProviderKind,
    account_name: Option<&str>,
    window: &UsageWindow,
    now: Timestamp,
    k: &Kit,
) -> El {
    // One rounded number says where the window stands, in words and in colour alike.
    let percent = window.used_percent.max(0.0).round();
    let reached = percent >= 100.0;
    let standing =
        if reached { tr("Limit reached") } else { trf("{percent}% used", &[("percent", &whole(percent.into()))]) };
    let mut parts: Vec<&str> = account_name.into_iter().collect();
    parts.push(&window.label);
    parts.push(&standing);
    let resets = window
        .resets_at
        .and_then(|at| resets_label(at, now))
        .map(|words| text(words).key(format!("{key}-resets")).font(k.ty.small).color(k.c.text_faint));
    limit_row(
        Limit {
            key,
            face: logos::logo(kind, style::FACE_INLINE, k),
            title: tr(short_label(kind)),
            sub: parts.join(" \u{b7} "),
            used: window.used_percent / 100.0,
            near: percent >= 80.0,
            reached,
            trailing: resets.into_iter().collect(),
            under: Vec::new(),
        },
        k,
    )
}

/// When a plan's window starts again: in minutes under an hour (1 to 59), in hours under a day
/// (1 to 23), then the date and time (a weekly window's weekday alone could be next week's).
/// Nothing once it's past.
fn resets_label(at: Timestamp, now: Timestamp) -> Option<String> {
    const MINUTE: f64 = 60_000.0;
    const HOUR: i64 = 3_600_000;
    let left = at.0 - now.0;
    if left <= 0 {
        return None;
    }
    Some(if left < HOUR {
        let minutes = (left as f64 / MINUTE).round().clamp(1.0, 59.0);
        trf("Resets in {n} min", &[("n", &format!("{minutes:.0}"))])
    } else if left < 24 * HOUR {
        let hours = (left as f64 / HOUR as f64).round().clamp(1.0, 23.0);
        trf("Resets in {n} h", &[("n", &format!("{hours:.0}"))])
    } else {
        trf("Resets {time}", &[("time", &time::day_and_time(at))])
    })
}

/// The caps: each with what's spent against it, the agents waiting on it, and (owners) the
/// ways to change it; under the card, the button that opens the form for one.
fn budgets(app: &App, report: &UsageReport, k: &Kit) -> El {
    let manage = app.core.place().can_manage();
    let mut list = list_card(k).key("budgets");
    for (i, state) in report.budgets.iter().enumerate() {
        list = list.child(divided(i, budget_row(app, report, state, manage, k), k));
    }
    if report.budgets.is_empty() {
        list = list.child(style::card_note(tr("No budgets: agents spend as they need."), k));
    }
    let mut part = col().w_full().gap(10.0).child(list);
    if manage {
        part = part.child(if app.usage.editing == Some(UsageForm::Budget) {
            budget_form(app, k)
        } else {
            row().child(
                Button::new(tr("Set a budget\u{2026}"))
                    .variant(ButtonVariant::Neutral)
                    .on_press(App::new_budget)
                    .build(k)
                    .key("budget-new"),
            )
        });
    }
    part
}

fn budget_row(app: &App, report: &UsageReport, state: &BudgetState, manage: bool, k: &Kit) -> El {
    let agent = state.budget.agent;
    let limit = state.budget.limit;
    let key = agent.map_or_else(|| "workspace".to_string(), |a| a.0.to_string());
    let reached = limit.reached(state.spent);
    let args = [("spent", limit_spent_label(limit, state.spent)), ("limit", limit_label(limit))];
    let args = [(args[0].0, args[0].1.as_str()), (args[1].0, args[1].1.as_str())];
    let against = match agent {
        Some(_) => trf("{spent} of {limit} today", &args),
        None => trf("{spent} of {limit} this month", &args),
    };
    let sub = if reached { format!("{against} \u{b7} {}", tr("Limit reached")) } else { against };
    let (face, title) = match agent {
        Some(id) => (
            avatar::agent(app, id, style::FACE_INLINE),
            // The agent's name now, where it still has one here.
            app.core.agent(id).map(|a| a.name().to_string()).or_else(|| state.name.clone()).unwrap_or_default(),
        ),
        None => (tile_face(&icons::USERS, style::FACE_INLINE, k), tr("The workspace")),
    };
    let mut trailing = Vec::new();
    if manage {
        trailing.push(
            Button::new(tr("Change"))
                .variant(ButtonVariant::GhostMuted)
                .on_press(move |s: &mut App| s.edit_budget(agent))
                .build(k)
                .key(format!("budget-change-{key}")),
        );
        trailing.push(form::remove_button(
            mark("Remove"),
            format!("budget-remove-{key}"),
            app.confirming == Some(Confirm::Budget(agent)),
            "",
            move |s: &mut App| s.remove_budget(agent),
            k,
        ));
    }
    let under = held_by(app, report, agent).into_iter().map(|held| held_strip(app, held, manage, k)).collect();
    let used = limit_used(limit, state.spent);
    limit_row(
        Limit { key: format!("budget-{key}"), face, title, sub, used, near: used >= 0.8, reached, trailing, under },
        k,
    )
}

/// The agents whose work waits on this budget (`None`: the workspace's). An agent waits on its
/// own when that one is reached, else on the workspace's; and on its own all the same when the
/// workspace has none, so one that's held is always under a budget with its Continue once (the
/// report can be from before its cap was crossed).
fn held_by(app: &App, report: &UsageReport, budget: Option<AgentId>) -> Vec<AgentId> {
    let own_reached = |agent: AgentId| {
        report.budgets.iter().any(|b| b.budget.agent == Some(agent) && b.budget.limit.reached(b.spent))
    };
    let held = |agent: AgentId| app.core.budget_hold(agent).is_some();
    let workspace = report.budgets.iter().any(|b| b.budget.agent.is_none());
    match budget {
        Some(agent) if held(agent) && (own_reached(agent) || !workspace) => vec![agent],
        Some(_) => Vec::new(),
        None => app.core.agents().iter().map(|a| a.id).filter(|&a| held(a) && !own_reached(a)).collect(),
    }
}

/// An agent waiting on a budget, and the way to let one turn through.
fn held_strip(app: &App, agent: AgentId, manage: bool, k: &Kit) -> El {
    let name = app.core.agent(agent).map(|a| a.name().to_string()).unwrap_or_default();
    let mut strip = row()
        .key(format!("usage-held-{}", agent.0))
        .w_full()
        .min_h(36.0)
        .pl(style::S)
        .pr(style::XS)
        .py(style::XS)
        .gap(style::S)
        .radius(style::R_ROW)
        .fill(k.c.warning.bg)
        .center_y()
        .child(avatar::agent(app, agent, style::FACE_INLINE))
        .child(
            text(trf("{name} is waiting on this budget.", &[("name", &name)]))
                .font(k.ty.small)
                .color(k.c.text_base)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        );
    if manage {
        strip = strip.child(
            Button::new(tr("Continue once"))
                .variant(ButtonVariant::Neutral)
                .on_press(move |s: &mut App| s.continue_once(agent))
                .build(k)
                .key(format!("usage-continue-{}", agent.0)),
        );
    }
    strip
}

/// Whose cap (the workspace this month, or an agent today), in tokens or dollars, how much.
fn budget_form(app: &App, k: &Kit) -> El {
    let form = &app.usage.budget;
    let mut whose = row().gap(6.0).flex_wrap().child(form::chip(
        "budget-scope-workspace".into(),
        tr("The workspace, monthly"),
        form.agent.is_none(),
        None,
        Box::new(|s| s.choose_budget_scope(None)),
        k,
    ));
    for agent in app.core.agents() {
        let id = agent.id;
        whose = whose.child(form::chip(
            format!("budget-scope-{}", id.0),
            trf("{name}, daily", &[("name", agent.name())]),
            form.agent == Some(id),
            Some(avatar::agent(app, id, style::FACE_INLINE)),
            Box::new(move |s| s.choose_budget_scope(Some(id))),
            k,
        ));
    }
    let units: Vec<form::Segment> = vec![
        ("budget-unit-tokens", tr("Tokens"), Box::new(|s: &mut App| s.set_budget_unit(false))),
        ("budget-unit-dollars", tr("Dollars"), Box::new(|s: &mut App| s.set_budget_unit(true))),
    ];
    let unit = form::segments("budget-unit", tr("Counted in"), units, usize::from(form.dollars), false, k);
    let amount = TextInput::new(&form.amount)
        .placeholder(if form.dollars { "20" } else { "2M" })
        .width(None)
        .on_edit(|s: &mut App| &mut s.usage.budget.amount)
        .on_submit(|s: &mut App, _| s.save_budget())
        .on_key(|s: &mut App, key, _| s.usage_form_key(key))
        .build(k)
        .key("budget-amount");
    let mut body = style::card(k)
        .key("budget-form")
        .padding(style::L)
        .gap(10.0)
        .child(text(tr("Set a budget")).font(k.ty.ui_medium).color(k.c.text_base))
        .child(whose)
        .child(
            row()
                .w_full()
                .gap(style::S)
                .center_y()
                .child(row().child(unit))
                .child(row().grow(1.0).shrink().min_w(0.0).child(amount)),
        )
        .child(
            text(tr("When a budget is reached, the agent's next turns wait until the day or month ends, you raise \
                     it, or you let one through. Dollars count priced turns only."))
            .font(k.ty.small)
            .color(k.c.text_muted)
            .wrap()
            .w_full(),
        );
    if let Some(error) = &form.error {
        body = body.child(form::error("budget-error", error, k));
    }
    body.child(form_actions("budget-cancel", "budget-save", tr("Save budget"), App::save_budget, k))
}

/// A form's last line: Cancel and what saves it, on the right.
fn form_actions(cancel: &str, save: &str, saving: String, submit: fn(&mut App), k: &Kit) -> El {
    row()
        .w_full()
        .gap(style::S)
        .center_y()
        .child(spacer())
        .child(
            Button::new(tr("Cancel"))
                .variant(ButtonVariant::GhostMuted)
                .on_press(App::cancel_usage_form)
                .build(k)
                .key(cancel.to_string()),
        )
        .child(Button::new(saving).variant(ButtonVariant::Submit).on_press(submit).build(k).key(save.to_string()))
}

// ── Over time ───────────────────────────────────────────────────────────────────────────────────

/// How tall the plot is.
const PLOT: f32 = 120.0;
/// The room left of the plot for its scale's numbers.
const GUTTER: f32 = 40.0;
/// Between the scale's numbers and the plot.
const GUTTER_GAP: f32 = 8.0;
/// The least room a day's label needs clear of "Today" beside it.
const TICK_ROOM: f32 = 64.0;

/// A bar a day, oldest first, on a scale that ends on a round number; over it the day under the
/// pointer (today, when it's elsewhere) in words.
fn over_time(app: &App, report: &UsageReport, width: f32, k: &Kit) -> El {
    let n = report.days.len();
    let last = n.saturating_sub(1);
    let priced = money_of(report.total).is_some();
    let by_cost = priced && app.usage.measure == Measure::Cost;
    let value = |day: &DaySpend| {
        if by_cost { day.spend.cost_micros.unwrap_or(0) as f64 } else { day.spend.tokens.total() as f64 }
    };
    let ceiling = nice_ceiling(report.days.iter().map(value).fold(0.0, f64::max));
    let scale = |amount: f64| if by_cost { scale_dollars(amount) } else { scale_tokens(amount) };
    let hovered = app.usage.hovered_day.filter(|&day| day < n);

    let mut top = row().w_full().h(32.0).gap(style::M).center_y();
    if let Some(day) = report.days.get(hovered.unwrap_or(last)) {
        top = top.child(readout(day, k));
    }
    if priced {
        let items: Vec<form::Segment> = vec![
            ("usage-measure-tokens", tr("Tokens"), Box::new(|s: &mut App| s.set_usage_measure(Measure::Tokens))),
            ("usage-measure-cost", tr("Cost"), Box::new(|s: &mut App| s.set_usage_measure(Measure::Cost))),
        ];
        let switch = form::segments("usage-measure", tr("Over time"), items, usize::from(by_cost), false, k);
        top = top.child(row().child(switch));
    }

    // The bars, each in a column the plot's whole height: the column is what the pointer finds,
    // so a short day is as easy to point at as a long one. No gap between columns (each pads its
    // bar instead), so the labels' row under them, split the same way, lines up.
    let pad = if n > 60 { 0.5 } else { 1.5 };
    let mut bars = row().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    for (i, day) in report.days.iter().enumerate() {
        let amount = value(day);
        let mut column = col()
            .key(format!("usage-day-{i}"))
            .label(format!("{}: {}", date_label(day), spend_label(day.spend)))
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .px(pad)
            .justify_end()
            .corners([3.0, 3.0, 0.0, 0.0])
            .on_hover_change(move |s: &mut App, inside, _| s.hover_usage_day(i, inside));
        if hovered == Some(i) {
            column = column.fill(style::hovered(k));
        }
        if amount > 0.0 {
            let height = ((amount / ceiling) as f32 * PLOT).clamp(2.0, PLOT);
            column = column.child(el().w_full().h(height).corners([2.0, 2.0, 0.0, 0.0]).fill(k.c.info.fg));
        }
        bars = bars.child(column);
    }
    let lines = [(0.0, ceiling), (PLOT / 2.0 - 0.5, ceiling / 2.0), (PLOT - 1.0, 0.0)];
    let line_height = k.ty.small.line_height;
    let mut gutter = el().w(GUTTER).h(PLOT);
    let mut plot = el().grow(1.0).min_w(0.0).h(PLOT);
    for (y, amount) in lines {
        gutter = gutter.child(
            row()
                .pin(Some(0.0), Some(y + 0.5 - line_height / 2.0), Some(0.0), None)
                .justify_end()
                .child(text(scale(amount)).font(k.ty.small).color(k.c.text_faint)),
        );
        plot = plot.child(el().pin(Some(0.0), Some(y), Some(0.0), None).h(1.0).fill(style::gridline(k)));
    }
    let plot_width = content_width(width) - 2.0 * style::L - GUTTER - GUTTER_GAP;
    let chart = col()
        .key("usage-days")
        .role("img")
        .label(trf("Spending by day, last {n} days", &[("n", &n.to_string())]))
        .w_full()
        .gap(6.0)
        // The scale's top number is centred on its line, so it stands half a line over the plot.
        .pt(line_height / 2.0)
        .child(row().w_full().gap(GUTTER_GAP).child(gutter).child(plot.child(bars)))
        .child(row().w_full().gap(GUTTER_GAP).child(el().w(GUTTER)).child(ticks(&report.days, plot_width, k)))
        .on_hover_change(|s: &mut App, inside, _| {
            if !inside {
                s.leave_usage_days();
            }
        });

    let mut body = style::card(k).key("usage-over-time").padding(style::L).gap(style::M).child(top).child(chart);
    if by_cost && !report.unpriced.is_empty() {
        body = body.child(
            text(tr("Cost counts priced models only."))
                .key("usage-cost-note")
                .font(k.ty.small)
                .color(k.c.text_faint)
                .wrap()
                .w_full(),
        );
    }
    section(mark("Over time"), body, k)
}

/// A day as the chart names it: "Mon 9 Nov" (today too), or the server's own label when it sent
/// no date.
fn date_label(day: &DaySpend) -> String {
    time::civil(&day.date).map_or_else(|| day.day.clone(), time::weekday_day_month)
}

/// The day the chart is pointed at, in words: its date, then what it spent.
fn readout(day: &DaySpend, k: &Kit) -> El {
    let mut spent = row()
        .w_full()
        .gap(style::S)
        .child(text(spend_label(day.spend)).key("usage-day-spend").font(k.ty.small).color(k.c.text_muted).truncate());
    if !day.spend.tokens.is_empty() {
        spent = spent
            .child(text(in_out_label(day.spend.tokens)).font(k.ty.small).color(k.c.text_faint).truncate().shrink());
    }
    col()
        .key("usage-day-readout")
        .grow(1.0)
        .min_w(0.0)
        .child(text(date_label(day)).key("usage-day-date").font(k.ty.small_medium).color(k.c.text_base).truncate())
        .child(spent)
}

/// The dates under the plot, a cell a day as the bars are, so each sits under its own bar: every
/// weekday for a week, every 7th day back from today for a month, every 14th for a quarter. The
/// last is "Today"; one that would run into it is left out.
fn ticks(days: &[DaySpend], plot_width: f32, k: &Kit) -> El {
    let n = days.len();
    let last = n.saturating_sub(1);
    let line_height = k.ty.small.line_height;
    let words = |said: String| text(said).font(k.ty.small).color(k.c.text_faint);
    let mut cells = row().key("usage-ticks").grow(1.0).min_w(0.0).h(line_height);
    // An older server names no dates: the first day as it labels it, and today.
    if days.iter().any(|day| time::civil(&day.date).is_none()) {
        return cells
            .child(words(days.first().map(|day| day.day.clone()).unwrap_or_default()))
            .child(spacer())
            .child(words(tr("Today")));
    }
    let week = n <= 7;
    let every = if week {
        1
    } else if n <= 31 {
        7
    } else {
        14
    };
    let cell_width = plot_width / n.max(1) as f32;
    for (i, day) in days.iter().enumerate() {
        let back = last - i;
        let mut cell = row().grow(1.0).min_w(0.0).h(line_height).center();
        // A week's labels each have a cell of their own; the others are wider than theirs, and
        // one too near "Today" would run into it.
        let clear = week || back as f32 * cell_width >= TICK_ROOM;
        let said = match time::civil(&day.date) {
            _ if back == 0 => Some(tr("Today")),
            Some(date) if back.is_multiple_of(every) && clear => {
                Some(if week { time::weekday_of(date) } else { time::day_month(date) })
            }
            _ => None,
        };
        if let Some(said) = said {
            cell = cell.child(if week {
                words(said)
            } else if back == 0 {
                // Against the plot's right edge, where a label centred on the last bar would run out.
                row().pin(Some(-80.0), Some(0.0), Some(0.0), None).justify_end().child(words(said))
            } else {
                // Wider than its cell: centred on it all the same, out of the row's flow.
                row().pin(Some(-24.0), Some(0.0), Some(-24.0), None).center().child(words(said))
            });
        }
        cells = cells.child(cell);
    }
    cells
}

// ── By agent, by channel ────────────────────────────────────────────────────────────────────────

/// Which list of shares.
#[derive(Clone, Copy, PartialEq)]
enum Rows {
    Agents,
    Channels,
}

/// How many rows show before "Show all".
const FEW: usize = 5;

/// Who spent what: a face, a name, the part of the period's tokens as a bar and a number, and
/// the spend. Pressing a row opens the agent's chat or the channel.
fn shares(app: &App, rows: Rows, shares: &[Share], total: u64, k: &Kit) -> El {
    let agents = rows == Rows::Agents;
    let all = if agents { app.usage.all_agents } else { app.usage.all_channels };
    let many = shares.len() > FEW + 1;
    let shown = if many && !all { FEW } else { shares.len() };
    // One width for every row's spend, so the bars and percents line up down the list.
    let longest = shares[..shown].iter().map(|s| spend_label(s.spend).chars().count()).max().unwrap_or(0);
    let spend_width = (longest as f32 * 6.2).clamp(56.0, 180.0);
    let mut list = list_card(k).key(if agents { "usage-agents" } else { "usage-channels" });
    for (i, part) in shares[..shown].iter().enumerate() {
        list = list.child(divided(i, share_row(app, rows, i, part, total, spend_width, k), k));
    }
    if many {
        let words = if all { tr("Show fewer") } else { trf("Show all {n}", &[("n", &shares.len().to_string())]) };
        let toggle = row()
            .key(if agents { "usage-agents-all" } else { "usage-channels-all" })
            .role("button")
            .label(words.clone())
            .focusable(true)
            .focus_ring(2.0, -2.0, k.c.border_focus)
            .w_full()
            .h(36.0)
            .px(style::M)
            .center_y()
            .child(text(words).font(k.ty.small_medium).color(k.c.text_muted))
            .on_press(move |s: &mut App| s.toggle_usage_rows(agents));
        list = list.child(divided(shown, k.interactive(toggle), k));
    }
    list
}

fn share_row(app: &App, rows: Rows, i: usize, part: &Share, total: u64, spend_width: f32, k: &Kit) -> El {
    let agents = rows == Rows::Agents;
    let prefix = if agents { "usage-agent" } else { "usage-channel" };
    let tokens = part.spend.tokens.total();
    let percent = percent_label(tokens, total);
    let spend = spend_label(part.spend);
    let (face, name, color) = match (part.id, agents) {
        (Some(id), true) => (avatar::agent(app, AgentId(id), style::FACE_CHIP), part.name.clone(), k.c.text_base),
        (Some(_), false) => (tile_face(&icons::HASH, style::FACE_CHIP, k), part.name.clone(), k.c.text_base),
        (None, true) => (tile_face(&icons::BOT, style::FACE_CHIP, k), tr("A deleted agent"), k.c.text_muted),
        (None, false) => (tile_face(&icons::HASH, style::FACE_CHIP, k), tr("A deleted channel"), k.c.text_muted),
    };
    let label = format!("{name}, {}, {spend}", trf("{percent}% of spending", &[("percent", &percent)]));
    // Neutral on purpose: on this page only the limits carry colour.
    let mut bar = row().w(160.0).min_w(64.0).shrink().h(6.0).radius(3.0).fill(style::track(k));
    if tokens > 0 {
        bar =
            bar.child(el().w_frac(share(tokens, total) as f32).min_w(2.0).h_full().radius(3.0).fill(style::measure(k)));
    }
    let line = row()
        .key(part.id.map_or_else(|| format!("{prefix}-gone-{i}"), |id| format!("{prefix}-{id}")))
        .w_full()
        .min_h(44.0)
        .px(style::M)
        .gap(style::M)
        .center_y()
        .child(face)
        .child(text(name).font(k.ty.ui).color(color).truncate().grow(1.0).min_w(48.0))
        .child(bar)
        .child(row().w(36.0).justify_end().child(text(format!("{percent}%")).font(k.ty.small).color(k.c.text_base)))
        .child(row().w(spend_width).justify_end().child(text(spend).font(k.ty.small).color(k.c.text_muted)));
    let Some(id) = part.id else { return line.label(label) };
    let chat = if agents { ChatRef::Agent(AgentId(id)) } else { ChatRef::Channel(ChannelId(id)) };
    k.interactive(
        line.role("button")
            .label(label)
            .focusable(true)
            .focus_ring(2.0, -2.0, k.c.border_focus)
            .on_press(move |s: &mut App| s.open_spender(chat)),
    )
}

// ── By model ────────────────────────────────────────────────────────────────────────────────────

/// Each model used, with its price, and (owners) the ways to price one.
fn models(app: &App, report: &UsageReport, k: &Kit) -> El {
    let manage = app.core.place().can_manage();
    let mut list = list_card(k).key("usage-models");
    let mut priced: Vec<(String, String, Spend, Option<ModelPrice>)> =
        report.models.iter().map(|m| (m.model.clone(), m.provider.clone(), m.spend, m.price.clone())).collect();
    // Prices set for models nobody used lately still show, to change or remove.
    for price in &report.prices {
        if !priced.iter().any(|(model, ..)| model == &price.model) {
            priced.push((price.model.clone(), String::new(), Spend::default(), Some(price.clone())));
        }
    }
    if priced.is_empty() {
        list = list.child(style::card_note(tr("No models used yet."), k));
    }
    for (i, (model, provider, spend, price)) in priced.iter().enumerate() {
        // The report has a row for each provider a model ran on: where a model has more than one,
        // the provider goes into its rows' keys to tell them apart.
        let shared = priced.iter().filter(|(other, ..)| other == model).count() > 1;
        let slug = if shared { format!("{provider}-{}", key_of(model)) } else { key_of(model) };
        let row = ModelRow { model, provider, slug, spend: *spend, price: price.as_ref() };
        list = list.child(divided(i, model_row(app, row, manage, k), k));
    }
    let mut part = col().w_full().gap(10.0);
    if !report.unpriced.is_empty() {
        part = part.child(unpriced_hint(report, manage, k));
    }
    part = part.child(list);
    if manage {
        part = part.child(if app.usage.editing == Some(UsageForm::Price) {
            price_form(app, k)
        } else {
            row().child(
                Button::new(tr("Price another model\u{2026}"))
                    .variant(ButtonVariant::Neutral)
                    .on_press(App::new_price)
                    .build(k)
                    .key("price-new"),
            )
        });
    }
    section(mark("By model"), part, k)
}

/// Tokens on models with no price. Quiet: that's how it is for everyone on a plan, not a fault.
fn unpriced_hint(report: &UsageReport, manage: bool, k: &Kit) -> El {
    let tokens = tokens_label(report.unpriced.total());
    let mut words = trf("{tokens} in this period are on models with no price.", &[("tokens", &tokens)]);
    if !manage {
        words = format!("{words} {}", tr("An owner can set prices."));
    }
    row()
        .key("usage-unpriced-hint")
        .w_full()
        .gap(6.0)
        .items_start()
        .child(row().h(k.ty.small.line_height).center_y().child(icon(&icons::INFO, 13.0).color(k.c.icon_muted)))
        .child(text(words).font(k.ty.small).color(k.c.text_muted).wrap().grow(1.0).min_w(0.0))
}

/// One row of By model: a model on a provider, what it spent there, its price, and the part of
/// its controls' keys that is its own.
struct ModelRow<'a> {
    model: &'a str,
    provider: &'a str,
    slug: String,
    spend: Spend,
    price: Option<&'a ModelPrice>,
}

fn model_row(app: &App, row_of: ModelRow<'_>, manage: bool, k: &Kit) -> El {
    let ModelRow { model, provider, slug, spend, price } = row_of;
    let under = match (price, provider.is_empty()) {
        (Some(p), true) => price_label(p),
        (Some(p), false) => format!("{} \u{b7} {}", provider_label(provider), price_label(p)),
        (None, false) => trf("{provider} \u{b7} no price", &[("provider", &provider_label(provider))]),
        (None, true) => tr("No price"),
    };
    let mut line = row()
        .key(format!("usage-model-{slug}"))
        .w_full()
        .min_h(44.0)
        .px(style::M)
        .py(style::ROW_PY)
        .gap(style::M)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(model.to_string()).font(k.ty.mono).color(k.c.text_base).truncate())
                .child(text(under.clone()).font(k.ty.small).color(k.c.text_muted).truncate().help(under)),
        );
    if !spend.tokens.is_empty() {
        let tokens = text(tokens_label(spend.tokens.total())).font(k.ty.small).color(k.c.text_muted);
        let mut spent = col().key(format!("usage-model-spend-{slug}")).items_end();
        if let Some(cost) = money_of(spend) {
            spent = spent.child(text(rtveli_core::model::dollars(cost)).font(k.ty.ui_medium).color(k.c.text_base));
        }
        line = line.child(spent.child(tokens));
    }
    if manage {
        let edited = model.to_string();
        line = line.child(
            Button::new(if price.is_some() { tr("Change") } else { tr("Price\u{2026}") })
                .variant(ButtonVariant::GhostMuted)
                .on_press(move |s: &mut App| s.edit_price(&edited))
                .build(k)
                .key(format!("usage-price-{slug}")),
        );
        if price.is_some() {
            let removed = model.to_string();
            line = line.child(form::remove_button(
                mark("Remove"),
                format!("usage-unprice-{slug}"),
                app.confirming == Some(Confirm::Price(model.to_string())),
                "",
                move |s: &mut App| s.remove_price(removed.clone()),
                k,
            ));
        }
    }
    line
}

/// "$3 in · $15 out · $0.3 cached, per M tokens".
fn price_label(price: &ModelPrice) -> String {
    let money = |n: f64| if n.fract() == 0.0 { format!("${n:.0}") } else { format!("${n}") };
    let (input, output) = (money(price.input), money(price.output));
    match price.cached {
        Some(cached) => trf(
            "{input} in · {output} out · {cached} cached, per M tokens",
            &[("input", &input), ("output", &output), ("cached", &money(cached))],
        ),
        None => trf("{input} in · {output} out, per M tokens", &[("input", &input), ("output", &output)]),
    }
}

/// "Claude Code" for `claude_code`.
fn provider_label(id: &str) -> String {
    ProviderKind::ALL.iter().find(|k| k.id() == id).map_or_else(|| id.to_string(), |&k| tr(short_label(k)))
}

/// A model's prices, in dollars per million tokens.
fn price_form(app: &App, k: &Kit) -> El {
    let f = &app.usage.form;
    let input = |edit: &rune::TextEdit, placeholder: &str, key: &str, field: fn(&mut App) -> &mut rune::TextEdit| {
        TextInput::new(edit)
            .placeholder(placeholder)
            .width(None)
            .on_edit(field)
            .on_submit(|s: &mut App, _| s.save_price())
            .on_key(|s: &mut App, key, _| s.usage_form_key(key))
            .build(k)
            .key(key.to_string())
    };
    let labelled = |label: String, field: El| {
        col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .gap(4.0)
            .child(text(label).font(k.ty.small).color(k.c.text_muted))
            .child(field)
    };
    let mut body = style::card(k)
        .key("price-form")
        .padding(style::L)
        .gap(10.0)
        .child(text(tr("Price a model, in dollars per million tokens")).font(k.ty.ui_medium).color(k.c.text_base))
        .child(labelled(tr("Model"), input(&f.model, "gpt-5", "price-model", |s| &mut s.usage.form.model)))
        .child(
            row()
                .w_full()
                .gap(style::S)
                .child(labelled(tr("Input"), input(&f.input, "3", "price-input", |s| &mut s.usage.form.input)))
                .child(labelled(tr("Output"), input(&f.output, "15", "price-output", |s| &mut s.usage.form.output)))
                .child(labelled(
                    tr("Cached (optional)"),
                    input(&f.cached, "0.3", "price-cached", |s| &mut s.usage.form.cached),
                )),
        )
        .child(
            text(tr("Earlier turns on this model that had no cost get one too."))
                .key("price-note")
                .font(k.ty.small)
                .color(k.c.text_muted)
                .wrap()
                .w_full(),
        );
    if let Some(error) = &f.error {
        body = body.child(form::error("price-error", error, k));
    }
    body.child(form_actions("price-cancel", "price-save", tr("Save price"), App::save_price, k))
}

/// A model's name as an element key: rune reads a `/` in a key as a path.
fn key_of(model: &str) -> String {
    model.replace('/', "-")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_providers_plan_rows_start_with_the_account_in_use() {
        let pool = || vec![(None, "own"), (Some(AccountId(4)), "Work"), (Some(AccountId(9)), "Spare")];
        let names = |in_use| in_use_first(pool(), in_use).into_iter().map(|(_, name)| name).collect::<Vec<_>>();
        assert_eq!(names(None), ["own", "Work", "Spare"]);
        assert_eq!(names(Some(AccountId(4))), ["Work", "own", "Spare"]);
        assert_eq!(names(Some(AccountId(9))), ["Spare", "own", "Work"]);
        // An account that's gone moves nothing.
        assert_eq!(names(Some(AccountId(2))), ["own", "Work", "Spare"]);
    }

    #[test]
    fn a_plans_reset_reads_in_minutes_then_hours_then_as_a_date() {
        const MINUTE: i64 = 60_000;
        let now = Timestamp::now();
        let after = |ms: i64| resets_label(Timestamp(now.0 + ms), now);
        assert_eq!(after(-MINUTE), None, "past, it says nothing");
        assert_eq!(after(20_000).as_deref(), Some("Resets in 1 min"));
        assert_eq!(after(59 * MINUTE + 50_000).as_deref(), Some("Resets in 59 min"));
        assert_eq!(after(130 * MINUTE).as_deref(), Some("Resets in 2 h"));
        assert_eq!(after(23 * 60 * MINUTE + 50 * MINUTE).as_deref(), Some("Resets in 23 h"));
        // More than a day off, the date: a weekday alone could be next week's.
        let week = Timestamp(now.0 + 8 * 24 * 60 * MINUTE);
        assert_eq!(resets_label(week, now), Some(format!("Resets {}", time::day_and_time(week))));
        let day = time::date(week).unwrap();
        assert!(time::day_and_time(week).starts_with(&time::weekday_day_month(day)));
    }

    #[test]
    fn a_period_within_a_hundredth_of_the_one_before_is_about_the_same() {
        use rtveli_core::model::Tokens;
        let report = |now: u64, before: u64| UsageReport {
            days: vec![DaySpend { day: String::new(), date: String::new(), spend: Spend::default() }; 7],
            total: Spend { tokens: Tokens { input: now, output: 0, cached: 0 }, cost_micros: None },
            previous: Some(Spend { tokens: Tokens { input: before, output: 0, cached: 0 }, cost_micros: None }),
            ..UsageReport::default()
        };
        let line = |now, before| change_line(&report(now, before)).unwrap_or_default();
        assert_eq!(line(101, 100), "About the same as the 7 days before");
        assert_eq!(line(99, 100), "About the same as the 7 days before");
        assert_eq!(line(500, 0), "Nothing spent in the 7 days before.");
        // A half goes up, as the web's rounding has it.
        assert_eq!(line(225, 200), "13% more tokens than the 7 days before");
        assert_eq!(line(175, 200), "13% fewer tokens than the 7 days before");
        assert_eq!(line(134, 100), "34% more tokens than the 7 days before");
        assert_eq!(change_line(&UsageReport { previous: None, ..report(5, 5) }), None);
    }
}
