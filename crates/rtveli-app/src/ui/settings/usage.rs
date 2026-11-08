//! Settings → Usage: the last 30 days' spending, day by day, by agent, channel and model, and
//! each model's price (owners set them).

use rtveli_core::model::{ModelPrice, Share, Spend};
use rune::{El, col, el, row, spacer, text};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

use super::{card, section};
use crate::app::App;
use crate::ui::form;

/// The tallest a day's bar grows.
const CHART_HEIGHT: f32 = 96.0;

pub fn view(app: &App, k: &Kit) -> Vec<El> {
    let Some(report) = &app.usage.report else {
        let message = app.usage.error.clone().unwrap_or_else(|| "Loading…".into());
        return vec![section("Usage", card(k).child(text(message).font(k.ty.small).color(k.c.text_muted)), k)];
    };
    let mut parts = vec![last_days(app, k)];
    if !report.agents.is_empty() {
        parts.push(section("By agent", shares("usage-agent", &report.agents, k), k));
        parts.push(section("By channel", shares("usage-channel", &report.channels, k), k));
    }
    parts.push(models(app, k));
    parts
}

/// The total, then a bar a day.
fn last_days(app: &App, k: &Kit) -> El {
    let Some(report) = &app.usage.report else { return col() };
    let mut body = card(k).key("usage-total");
    if report.total.tokens.is_empty() {
        body = body.child(text("Nothing spent in the last 30 days.").font(k.ty.ui).color(k.c.text_muted));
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
            .child(text("Today").font(k.ty.small).color(k.c.text_faint));
        body = body.child(bars).child(ends);
    }
    body = body.child(
        text(
            "Agents on Claude Code, Codex and the other programs spend from their plans, so they count tokens; price a model below to count money too. Ollama runs on this computer, free.",
        )
        .font(k.ty.small)
        .color(k.c.text_muted)
        .wrap()
        .w_full(),
    );
    section("Last 30 days", body, k)
}

/// Rows of names and what each spent.
fn shares(key: &str, shares: &[Share], k: &Kit) -> El {
    let mut list = card(k).gap(0.0).padding(0.0);
    for (i, share) in shares.iter().enumerate() {
        let line = row()
            .key(format!("{key}-{}", share.id.map_or_else(|| format!("gone-{i}"), |id| id.to_string())))
            .w_full()
            .px(14.0)
            .py(9.0)
            .gap(12.0)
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
    let mut list = card(k).key("usage-models").gap(0.0).padding(0.0);
    let mut priced: Vec<(String, String, Spend, Option<ModelPrice>)> =
        report.models.iter().map(|m| (m.model.clone(), m.provider.clone(), m.spend, m.price.clone())).collect();
    // Prices set for models nobody used lately still show, to change or remove.
    for price in &report.prices {
        if !priced.iter().any(|(model, ..)| model == &price.model) {
            priced.push((price.model.clone(), String::new(), Spend::default(), Some(price.clone())));
        }
    }
    if priced.is_empty() {
        list = list
            .child(row().px(14.0).py(12.0).child(text("No models used yet.").font(k.ty.small).color(k.c.text_muted)));
    }
    for (i, (model, provider, spend, price)) in priced.into_iter().enumerate() {
        let under = match (&price, provider.is_empty()) {
            (Some(p), _) => price_label(p),
            (None, false) => format!("{} · no price", provider_label(&provider)),
            (None, true) => "No price".into(),
        };
        let mut line = row()
            .key(format!("usage-model-{}", key_of(&model)))
            .w_full()
            .px(14.0)
            .py(9.0)
            .gap(12.0)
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
                Button::new(if price.is_some() { "Change" } else { "Price…" })
                    .variant(ButtonVariant::GhostMuted)
                    .on_press(move |s: &mut App| s.edit_price(&edited))
                    .build(k)
                    .key(format!("usage-price-{}", key_of(&model))),
            );
            if price.is_some() {
                let removed = model.clone();
                line = line.child(
                    Button::new("Remove")
                        .variant(ButtonVariant::GhostMuted)
                        .on_press(move |s: &mut App| s.remove_price(removed.clone()))
                        .build(k)
                        .key(format!("usage-unprice-{}", key_of(&model))),
                );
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
    section("By model", part, k)
}

/// "$3 in · $15 out · $0.3 cached, per M tokens".
fn price_label(price: &ModelPrice) -> String {
    let money = |n: f64| if n.fract() == 0.0 { format!("${n:.0}") } else { format!("${n}") };
    let cached = price.cached.map(|c| format!(" · {} cached", money(c))).unwrap_or_default();
    format!("{} in · {} out{cached}, per M tokens", money(price.input), money(price.output))
}

/// "Claude Code" for `claude_code`.
fn provider_label(id: &str) -> String {
    rtveli_core::model::ProviderKind::ALL
        .iter()
        .find(|k| k.id() == id)
        .map_or_else(|| id.to_string(), |&k| crate::app::short_label(k).to_string())
}

/// A model's prices, in dollars per million tokens.
fn price_form(app: &App, k: &Kit) -> El {
    let f = &app.usage.form;
    let input = |edit: &rune::TextEdit, placeholder: &str, key: &str, field: fn(&mut App) -> &mut rune::TextEdit| {
        TextInput::new(edit).placeholder(placeholder).width(None).on_edit(field).build(k).key(key.to_string())
    };
    let labelled = |label: &str, field: El| {
        col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .gap(4.0)
            .child(text(label.to_string()).font(k.ty.small).color(k.c.text_muted))
            .child(field)
    };
    let mut body = card(k)
        .key("price-form")
        .child(text("Price a model, in dollars per million tokens").font(k.ty.small_medium).color(k.c.text_muted))
        .child(labelled("Model", input(&f.model, "gpt-5", "price-model", |s| &mut s.usage.form.model)))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(labelled("Input", input(&f.input, "3", "price-input", |s| &mut s.usage.form.input)))
                .child(labelled("Output", input(&f.output, "15", "price-output", |s| &mut s.usage.form.output)))
                .child(labelled(
                    "Cached (optional)",
                    input(&f.cached, "0.3", "price-cached", |s| &mut s.usage.form.cached),
                )),
        )
        .child(row().child(Button::new("Save price").on_press(App::save_price).build(k).key("price-save")));
    if let Some(error) = &f.error {
        body = body.child(form::error("price-error", error, k));
    }
    body
}

/// A model's name as an element key: rune reads a `/` in a key as a path.
fn key_of(model: &str) -> String {
    model.replace('/', "-")
}

fn divided(i: usize, line: El, k: &Kit) -> El {
    if i == 0 { line } else { col().w_full().child(el().w_full().h(1.0).fill(k.c.border_weak)).child(line) }
}
