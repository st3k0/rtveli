//! Usage, from the rail: the last 30 days' spending, day by day, by agent, channel and model, the
//! budgets that cap it, and each model's price (owners set them).

use rtveli_core::model::{ModelPrice, Share, Spend};
use rtveli_i18n::{mark, tr, trf};
use rune::{El, col, el, icon, row, spacer, text};
use rune_kit::{Button, ButtonVariant, Kit, SegmentedControl, TextInput};

use super::settings::{card, divided, list_card, section};
use crate::app::{App, Confirm};
use crate::ui::{form, icons, style};

/// The tallest a day's bar grows.
const CHART_HEIGHT: f32 = 96.0;

/// A page across the whole window, as the Marketplace is: the chart along the top, then the
/// lists in pairs side by side where there's room for two.
pub fn view(app: &App, k: &Kit) -> El {
    col()
        .key("usage-page")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(
            style::header_bar("usage-page-header")
                .child(icon(&icons::CHART_COLUMN, 16.0).color(k.c.icon_muted))
                .child(style::header_title(tr("Usage"), k)),
        )
        .child(style::separator(k))
        .child(super::scrolling("usage-page-scroll", parts(app, k), k))
}

fn parts(app: &App, k: &Kit) -> El {
    let page = col().w_full().padding(style::PAGE).gap(style::PAGE);
    let Some(report) = &app.usage.report else {
        let message = app.usage.error.clone().unwrap_or_else(|| tr("Loading…"));
        return page.child(section(
            mark("Usage"),
            card(k).child(text(message).font(k.ty.small).color(k.c.text_muted)),
            k,
        ));
    };
    let wide = two_fit(app.width);
    let mut page = page.child(last_days(app, k));
    if !report.agents.is_empty() {
        page = page.child(pair(
            section(mark("By agent"), shares("usage-agent", &report.agents, k), k),
            section(mark("By channel"), shares("usage-channel", &report.channels, k), k),
            wide,
        ));
    }
    page.child(pair(budgets(app, k), models(app, k), wide))
}

/// The narrowest a list on the page reads well.
const COLUMN: f32 = 420.0;

/// Whether two lists fit side by side in a window `width` wide: the rail, the card's edges and
/// the page's padding taken off.
fn two_fit(width: f32) -> bool {
    width - 56.0 - 8.0 - 2.0 * style::PAGE >= 2.0 * COLUMN + style::PAGE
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

/// The caps: each with this period's spending against it, and (owners) a form for one.
fn budgets(app: &App, k: &Kit) -> El {
    let Some(report) = &app.usage.report else { return col() };
    let manage = app.core.place().can_manage();
    let mut list = list_card(k).key("budgets");
    for (i, state) in report.budgets.iter().enumerate() {
        let today = state.name.is_some();
        let title = state.name.clone().unwrap_or_else(|| tr("The workspace"));
        let limit = state.budget.limit;
        let amount = match limit {
            rtveli_core::model::Limit::Tokens(n) | rtveli_core::model::Limit::Dollars(n) => n.max(1),
        };
        let used = match limit {
            rtveli_core::model::Limit::Tokens(_) => state.spent.tokens.total(),
            rtveli_core::model::Limit::Dollars(_) => state.spent.cost_micros.unwrap_or(0),
        };
        let share = (used as f32 / amount as f32).min(1.0);
        let reached = limit.reached(state.spent);
        let key = state.budget.agent.map_or_else(|| "workspace".to_string(), |a| a.0.to_string());
        // Spent against the cap: the filled part grows by its share, the rest by what's left.
        let bar = row()
            .w_full()
            .h(6.0)
            .radius(3.0)
            .fill(k.c.border_weak)
            .child(rune::el().grow(share).h_full().radius(3.0).fill(if reached { k.c.danger.fg } else { k.c.info.fg }))
            .child(rune::el().grow(1.0 - share).h_full());
        let mut line =
            row().key(format!("budget-{key}")).w_full().px(style::M).py(style::ROW_PY).gap(style::M).center_y().child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(6.0)
                    .child(
                        row()
                            .w_full()
                            .gap(8.0)
                            .center_y()
                            .child(text(title).font(k.ty.ui_medium).color(k.c.text_base))
                            .child(
                                text({
                                    let (spent, limit) = (limit.spent_label(state.spent), limit.label());
                                    let args = [("spent", spent.as_str()), ("limit", limit.as_str())];
                                    if today {
                                        trf("{spent} of {limit} today", &args)
                                    } else {
                                        trf("{spent} of {limit} this month", &args)
                                    }
                                })
                                .font(k.ty.small)
                                .color(if reached {
                                    k.c.danger.fg
                                } else {
                                    k.c.text_muted
                                }),
                            ),
                    )
                    .child(bar),
            );
        if manage {
            let agent = state.budget.agent;
            line = line.child(form::remove_button(
                mark("Remove"),
                format!("budget-remove-{key}"),
                app.confirming == Some(Confirm::Budget(agent)),
                "",
                move |s: &mut App| s.remove_budget(agent),
                k,
            ));
        }
        list = list.child(divided(i, line, k));
    }
    if report.budgets.is_empty() {
        list = list.child(style::card_note(tr("No budgets: agents spend as they need."), k));
    }
    let mut part = col().w_full().gap(10.0).child(list);
    if manage {
        part = part.child(budget_form(app, k));
    }
    section(mark("Budgets"), part, k)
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
            Some(crate::ui::avatar::agent(app, id, crate::ui::style::FACE_INLINE)),
            Box::new(move |s| s.choose_budget_scope(Some(id))),
            k,
        ));
    }
    let units = [tr("Tokens"), tr("Dollars")];
    let unit = SegmentedControl::new(&units, Some(usize::from(form.dollars)))
        .label(tr("Counted in"))
        .fit()
        .on_pick(|s: &mut App, i, _| s.usage.budget.dollars = i == 1)
        .build(k)
        .key("budget-unit");
    let amount = TextInput::new(&form.amount)
        .placeholder(if form.dollars { "20" } else { "2M" })
        .width(None)
        .on_edit(|s: &mut App| &mut s.usage.budget.amount)
        .on_submit(|s: &mut App, _| s.save_budget())
        .build(k)
        .key("budget-amount");
    let mut body = card(k)
        .key("budget-form")
        .child(text(tr("Set a budget")).font(k.ty.small_medium).color(k.c.text_muted))
        .child(whose)
        .child(
            row().w_full().gap(8.0).center_y().child(unit).child(row().grow(1.0).shrink().child(amount)).child(
                Button::new(tr("Save budget"))
                    .variant(ButtonVariant::Submit)
                    .on_press(App::save_budget)
                    .build(k)
                    .key("budget-save"),
            ),
        )
        .child(
            text(tr(
                "Reached, an agent's next turns wait (they aren't dropped) until the day or month turns over, the \
                 budget is raised, or you let one more through. Dollars count priced turns only.",
            ))
            .font(k.ty.small)
            .color(k.c.text_faint)
            .wrap()
            .w_full(),
        );
    if let Some(error) = &form.error {
        body = body.child(form::error("budget-error", error, k));
    }
    body
}

/// The total, then a bar a day.
fn last_days(app: &App, k: &Kit) -> El {
    let Some(report) = &app.usage.report else { return col() };
    let mut body = card(k).key("usage-total");
    if report.total.tokens.is_empty() {
        body = body.child(text(tr("Nothing spent in the last 30 days.")).font(k.ty.ui).color(k.c.text_muted));
    } else {
        body =
            body.child(text(report.total.label()).key("usage-total-label").font(k.ty.ui_medium).color(k.c.text_base));
        let most = report.days.iter().map(|d| d.spend.tokens.total()).max().unwrap_or(0).max(1);
        let mut bars = row().key("usage-days").w_full().h(CHART_HEIGHT).gap(3.0).items_end();
        for (i, day) in report.days.iter().enumerate() {
            let share = day.spend.tokens.total() as f32 / most as f32;
            let height = if day.spend.tokens.is_empty() { 2.0 } else { (share * CHART_HEIGHT).max(4.0) };
            let color = if day.spend.tokens.is_empty() { k.c.border_weak } else { k.c.info.fg };
            bars = bars.child(
                el().key(format!("usage-day-{i}"))
                    .grow(1.0)
                    .h(height)
                    .radius(2.0)
                    .fill(color)
                    .label(format!("{}: {}", day.day, day.spend.label()))
                    .help(format!("{}: {}", day.day, day.spend.label())),
            );
        }
        let ends = row()
            .w_full()
            .child(
                text(report.days.first().map(|d| d.day.clone()).unwrap_or_default())
                    .font(k.ty.small)
                    .color(k.c.text_faint),
            )
            .child(spacer())
            .child(text(tr("Today")).font(k.ty.small).color(k.c.text_faint));
        body = body.child(bars).child(ends);
    }
    body = body.child(
        text(tr(
            "Agents on Claude Code, Codex and the other programs spend from their plans, so they count tokens; price a model below to count money too. Ollama runs on this computer, free.",
        ))
        .font(k.ty.small)
        .color(k.c.text_muted)
        .wrap()
        .w_full(),
    );
    section(mark("Last 30 days"), body, k)
}

/// Rows of names and what each spent.
fn shares(key: &str, shares: &[Share], k: &Kit) -> El {
    let mut list = list_card(k);
    for (i, share) in shares.iter().enumerate() {
        let line = row()
            .key(format!("{key}-{}", share.id.map_or_else(|| format!("gone-{i}"), |id| id.to_string())))
            .w_full()
            .px(style::M)
            .py(style::ROW_PY)
            .gap(style::M)
            .center_y()
            .child(text(share.name.clone()).font(k.ty.ui).color(k.c.text_base).truncate().grow(1.0).shrink())
            .child(text(share.spend.label()).font(k.ty.small).color(k.c.text_muted));
        list = list.child(divided(i, line, k));
    }
    list
}

/// Each model used, its price, and the form that prices one.
fn models(app: &App, k: &Kit) -> El {
    let Some(report) = &app.usage.report else { return col() };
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
    for (i, (model, provider, spend, price)) in priced.into_iter().enumerate() {
        let under = match (&price, provider.is_empty()) {
            (Some(p), _) => price_label(p),
            (None, false) => trf("{provider} · no price", &[("provider", &provider_label(&provider))]),
            (None, true) => tr("No price"),
        };
        let mut line = row()
            .key(format!("usage-model-{}", key_of(&model)))
            .w_full()
            .px(style::M)
            .py(style::ROW_PY)
            .gap(style::M)
            .center_y()
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .child(text(model.clone()).font(k.ty.mono).color(k.c.text_base).truncate())
                    .child(text(under).font(k.ty.small).color(k.c.text_muted).truncate()),
            )
            .child(
                text(if spend.tokens.is_empty() { String::new() } else { spend.label() })
                    .font(k.ty.small)
                    .color(k.c.text_muted),
            );
        if manage {
            let edited = model.clone();
            line = line.child(
                Button::new(if price.is_some() { tr("Change") } else { tr("Price…") })
                    .variant(ButtonVariant::GhostMuted)
                    .on_press(move |s: &mut App| s.edit_price(&edited))
                    .build(k)
                    .key(format!("usage-price-{}", key_of(&model))),
            );
            if price.is_some() {
                let removed = model.clone();
                line = line.child(form::remove_button(
                    mark("Remove"),
                    format!("usage-unprice-{}", key_of(&model)),
                    app.confirming == Some(Confirm::Price(model.clone())),
                    "",
                    move |s: &mut App| s.remove_price(removed.clone()),
                    k,
                ));
            }
        }
        list = list.child(divided(i, line, k));
    }
    let mut part = col().w_full().gap(10.0).child(list);
    if manage {
        part = part.child(price_form(app, k));
    }
    if let Some(error) = &app.usage.error {
        part = part.child(form::error("usage-error", error, k));
    }
    section(mark("By model"), part, k)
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
    rtveli_core::model::ProviderKind::ALL
        .iter()
        .find(|k| k.id() == id)
        .map_or_else(|| id.to_string(), |&k| tr(crate::app::short_label(k)))
}

/// A model's prices, in dollars per million tokens.
fn price_form(app: &App, k: &Kit) -> El {
    let f = &app.usage.form;
    let input = |edit: &rune::TextEdit, placeholder: &str, key: &str, field: fn(&mut App) -> &mut rune::TextEdit| {
        TextInput::new(edit).placeholder(placeholder).width(None).on_edit(field).build(k).key(key.to_string())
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
    let mut body = card(k)
        .key("price-form")
        .child(text(tr("Price a model, in dollars per million tokens")).font(k.ty.small_medium).color(k.c.text_muted))
        .child(labelled(tr("Model"), input(&f.model, "gpt-5", "price-model", |s| &mut s.usage.form.model)))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(labelled(tr("Input"), input(&f.input, "3", "price-input", |s| &mut s.usage.form.input)))
                .child(labelled(tr("Output"), input(&f.output, "15", "price-output", |s| &mut s.usage.form.output)))
                .child(labelled(
                    tr("Cached (optional)"),
                    input(&f.cached, "0.3", "price-cached", |s| &mut s.usage.form.cached),
                )),
        )
        .child(
            row().child(
                Button::new(tr("Save price"))
                    .variant(ButtonVariant::Submit)
                    .on_press(App::save_price)
                    .build(k)
                    .key("price-save"),
            ),
        );
    if let Some(error) = &f.error {
        body = body.child(form::error("price-error", error, k));
    }
    body
}

/// A model's name as an element key: rune reads a `/` in a key as a path.
fn key_of(model: &str) -> String {
    model.replace('/', "-")
}
