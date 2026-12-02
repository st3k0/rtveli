//! The Usage page: the period's switch, the limits (plan windows, budgets and who waits on them),
//! the chart's readout, the rows that open chats, and the forms that open only when asked.

use rtveli_core::model::{AgentId, ChannelId, ProviderKind, UsageRange};
use rune::{Runtime, TextEdit};

use super::{assert_on_screen, key, press, preview, set, text_of};
use crate::app::{App, Measure, Pane, Section, Target, UsageForm};
use crate::scenes;

fn agent(rt: &Runtime<App>, name: &str) -> AgentId {
    rt.state.core.agents().iter().find(|a| a.name() == name).map(|a| a.id).unwrap_or_else(|| panic!("no {name}"))
}

fn days(rt: &Runtime<App>) -> usize {
    rt.state.usage.report.as_ref().map_or(0, |r| r.days.len())
}

/// Put the pointer on the element keyed `key`, scrolled into view first.
fn point_at(rt: &mut Runtime<App>, key: &str) {
    rt.accessibility_action(key, rune::accesskit::Action::ScrollIntoView, None);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    let Some((x, y)) = rt.find(key) else { panic!("no `{key}` on screen") };
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
}

#[test]
fn the_range_switch_fetches_that_many_days() {
    let mut rt = preview(scenes::usage);
    assert_on_screen(&rt, &["usage-range", "usage-range-7", "usage-range-30", "usage-range-90"]);
    assert_eq!((rt.state.usage.range, days(&rt)), (UsageRange::Month, 30));
    let month = rt.state.usage.report.as_ref().map(|r| r.total.tokens.total()).unwrap();

    press(&mut rt, "usage-range-90");
    assert_eq!((rt.state.usage.range, days(&rt)), (UsageRange::Quarter, 90));
    assert_on_screen(&rt, &["usage-day-0", "usage-day-89"]);
    let quarter = rt.state.usage.report.as_ref().map(|r| r.total.tokens.total()).unwrap();
    assert!(quarter > month, "a quarter holds more than its last month: {quarter} and {month}");

    press(&mut rt, "usage-range-7");
    assert_eq!((rt.state.usage.range, days(&rt)), (UsageRange::Week, 7));
    assert_on_screen(&rt, &["usage-day-6"]);
    assert!(rt.find("usage-day-7").is_none(), "a week has seven bars");
    let report = rt.state.usage.report.as_ref().unwrap();
    assert!(report.previous.is_some_and(|before| !before.tokens.is_empty()), "the week before is beside it");
    assert_on_screen(&rt, &["usage-change"]);
}

#[test]
fn nothing_spent_says_so_and_offers_a_longer_look() {
    let mut rt = preview(scenes::usage_empty);
    assert_on_screen(&rt, &["usage-empty", "usage-show-90", "usage-plans", "budgets", "budget-new"]);
    for gone in ["usage-tiles", "usage-days", "usage-agents", "usage-models"] {
        assert!(rt.find(gone).is_none(), "`{gone}` has nothing to show");
    }
    press(&mut rt, "usage-show-90");
    assert_eq!(rt.state.usage.range, UsageRange::Quarter);
    assert!(rt.find("usage-show-90").is_none(), "there is no longer look than a quarter");
}

#[test]
fn forms_open_only_when_asked_and_cancel_closes_them() {
    let mut rt = preview(scenes::usage);
    assert_on_screen(&rt, &["budget-new", "price-new"]);
    assert!(rt.find("budget-form").is_none() && rt.find("price-form").is_none(), "no form until one is asked for");

    press(&mut rt, "budget-new");
    assert_on_screen(&rt, &["budget-form", "budget-amount", "budget-unit-tokens", "budget-cancel", "budget-save"]);
    assert!(rt.find("budget-new").is_none(), "the form takes the button's place");

    // One at a time: asking for the other closes this one.
    press(&mut rt, "price-new");
    assert_on_screen(&rt, &["price-form", "price-model", "price-cancel", "price-save", "budget-new"]);
    assert!(rt.find("budget-form").is_none());
    press(&mut rt, "price-cancel");
    assert!(rt.find("price-form").is_none() && rt.state.usage.editing.is_none());
    assert_on_screen(&rt, &["price-new"]);

    // Change opens the same form, filled with the budget as it is.
    press(&mut rt, "budget-change-workspace");
    assert_eq!(rt.state.usage.editing, Some(UsageForm::Budget));
    assert_eq!((rt.state.usage.budget.agent, rt.state.usage.budget.amount.text.as_str()), (None, "25M"));
    press(&mut rt, "budget-unit-dollars");
    assert!(rt.state.usage.budget.dollars);
    press(&mut rt, "budget-cancel");
    assert!(rt.find("budget-form").is_none());
    let budgets = &rt.state.usage.report.as_ref().unwrap().budgets;
    assert_eq!(budgets[0].budget.limit, rtveli_core::model::Limit::Tokens(25_000_000), "cancelled, nothing changed");

    // Escape closes an open form before it leaves the page: from a field of the form (the price
    // to change has the pointer in it), and from anywhere else on the page.
    press(&mut rt, "usage-price-gpt-6-luna");
    assert_eq!(rt.state.usage.form.input.text, "1.25");
    key(&mut rt, rune::Key::Escape, false);
    assert!(rt.find("price-form").is_none() && rt.state.usage.editing.is_none());
    assert_eq!(rt.state.pane, Pane::Usage, "the page stays");
    press(&mut rt, "budget-new");
    press(&mut rt, "budget-unit-dollars");
    key(&mut rt, rune::Key::Escape, false);
    assert!(rt.find("budget-form").is_none() && rt.state.usage.editing.is_none());
    assert_eq!(rt.state.pane, Pane::Usage, "the page stays");
}

#[test]
fn unpriced_spending_offers_to_price_its_model() {
    let mut rt = preview(scenes::usage);
    let unpriced = |rt: &Runtime<App>| rt.state.usage.report.as_ref().map(|r| r.unpriced.total()).unwrap();
    assert!(unpriced(&rt) > 0);
    assert_on_screen(&rt, &["usage-unpriced-hint", "usage-model-claude_code-default"]);
    let hint = text_of_inside(&rt, "usage-unpriced-hint");
    assert!(hint.ends_with("in this period are on models with no price."), "{hint}");
    let before = rt.state.usage.report.as_ref().and_then(|r| r.total.cost_micros).unwrap();

    press(&mut rt, "usage-price-claude_code-default");
    assert_eq!(rt.state.usage.form.model.text, "claude_code/default");
    set(&mut rt, |app| {
        app.usage.form.input = TextEdit::new("3");
        app.usage.form.output = TextEdit::new("15");
    });
    press(&mut rt, "price-save");
    assert_eq!(rt.state.usage.form.error, None);

    // The turns from before the price have a cost now.
    assert_eq!(unpriced(&rt), 0);
    assert!(rt.find("usage-unpriced-hint").is_none(), "every model has a price");
    let report = rt.state.usage.report.as_ref().unwrap();
    let model = report.models.iter().find(|m| m.model == "claude_code/default").unwrap();
    assert!(model.spend.cost_micros.is_some_and(|cost| cost > 0), "{:?}", model.spend);
    assert!(report.total.cost_micros.unwrap() > before);
    assert_on_screen(&rt, &["usage-unprice-claude_code-default", "usage-model-spend-claude_code-default"]);
}

/// The words inside the element keyed `key`, without what is on its way out.
fn text_of_inside(rt: &Runtime<App>, key: &str) -> String {
    let elements = rt.elements();
    let Some(path) = elements.iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.path.clone()) else {
        panic!("no `{key}` on screen")
    };
    elements
        .iter()
        .filter(|e| !e.exiting && e.path.starts_with(&path))
        .filter_map(|e| e.text.clone())
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn a_held_agent_shows_under_its_budget_with_continue_once() {
    let mut rt = preview(scenes::usage);
    let rusa = agent(&rt, "Rusa");
    let (row, held, once) =
        (format!("budget-{}", rusa.0), format!("usage-held-{}", rusa.0), format!("usage-continue-{}", rusa.0));
    assert!(rt.state.core.budget_hold(rusa).is_some(), "Rusa's daily budget is reached");
    assert_on_screen(&rt, &[row.as_str(), held.as_str(), once.as_str()]);
    assert!(text_of_inside(&rt, &held).contains("Rusa is waiting on this budget."));
    let said = text_of_inside(&rt, &row);
    assert!(said.contains("today \u{b7} Limit reached"), "reached is said in words, not only in red: {said}");
    // It waits on its own budget, so it isn't listed under the workspace's too.
    assert_eq!(rt.elements().iter().filter(|e| e.key.as_deref() == Some(held.as_str())).count(), 1);
    assert!(!text_of_inside(&rt, "budget-workspace").contains("is waiting"));

    press(&mut rt, &once);
    assert!(rt.state.core.budget_hold(rusa).is_none(), "one turn goes through");
    assert!(rt.find(&held).is_none() && rt.find(&once).is_none());
    assert_on_screen(&rt, &[row.as_str()]);
}

#[test]
fn plan_windows_show_under_limits() {
    let rt = preview(scenes::usage);
    assert_on_screen(
        &rt,
        &[
            "usage-plans",
            "usage-plan-claude_code",
            "usage-plan-claude_code-resets",
            "usage-plan-codex",
            "usage-plan-codex-1",
        ],
    );
    assert!(rt.find(&format!("usage-plan-{}", ProviderKind::Gemini.id())).is_none(), "nothing said, nothing shown");
    let claude = text_of_inside(&rt, "usage-plan-claude_code");
    assert!(claude.contains("5-hour \u{b7} 84% used"), "{claude}");
    assert_eq!(text_of(&rt, "usage-plan-claude_code-resets").as_deref(), Some("Resets in 2 h"));
    let weekly = text_of_inside(&rt, "usage-plan-codex-1");
    assert!(weekly.contains("Weekly \u{b7} 41% used"), "{weekly}");
    assert!(rt.find("usage-plan-codex-resets").is_none(), "Codex didn't say when it starts again");

    // Before any provider reports, the card says so.
    let empty = preview(scenes::usage_empty);
    assert!(text_of_inside(&empty, "usage-plans").contains("No provider has reported its plan's limits yet."));
}

#[test]
fn pressing_an_agents_row_opens_its_chat() {
    let mut rt = preview(scenes::usage);
    let dato = agent(&rt, "Dato");
    let harvest = rt.state.core.channels().iter().find(|c| c.name() == "harvest").map(|c| c.id).unwrap();
    assert_on_screen(&rt, &["usage-agents", "usage-channels"]);

    press(&mut rt, &format!("usage-agent-{}", dato.0));
    assert_eq!((rt.state.pane, rt.state.section), (Pane::Chat, Section::Chats));
    assert_eq!(rt.state.selected, rt.state.core.direct_channel(dato));

    press(&mut rt, "rail-usage");
    press(&mut rt, &format!("usage-channel-{}", harvest.0));
    assert_eq!((rt.state.pane, rt.state.selected), (Pane::Chat, Some::<ChannelId>(harvest)));

    // Who spent most opens that agent too.
    press(&mut rt, "rail-usage");
    press(&mut rt, "usage-most");
    assert_eq!(rt.state.selected, rt.state.core.direct_channel(agent(&rt, "Rusa")));
}

#[test]
fn usage_is_in_the_palette() {
    let mut rt = preview(scenes::team);
    key(&mut rt, rune::Key::Command('k'), true);
    set(&mut rt, |app| {
        if let Some(palette) = &mut app.palette {
            palette.query = TextEdit::new("usage");
        }
        app.palette_edited();
    });
    let items = rt.state.palette_items();
    let Some(at) = items.iter().position(|item| item.target == Target::Usage) else {
        panic!("Usage isn't offered: {items:?}")
    };
    assert_eq!(items[at].title, "Usage");
    press(&mut rt, &format!("palette-item-{at}"));
    assert!(rt.state.palette.is_none());
    assert_eq!(rt.state.pane, Pane::Usage);
    assert!(rt.state.usage.report.is_some(), "opened, it fetched its report");
    assert_on_screen(&rt, &["usage-page", "usage-range"]);
}

#[test]
fn the_chart_reads_out_the_day_under_the_pointer() {
    let mut rt = preview(scenes::usage);
    let date = |rt: &Runtime<App>, day: usize| {
        let report = rt.state.usage.report.as_ref().unwrap();
        crate::ui::time::civil(&report.days[day].date).map(crate::ui::time::weekday_day_month)
    };
    assert!(date(&rt, 29).is_some());
    assert_eq!(text_of(&rt, "usage-day-date"), date(&rt, 29), "today, until a day is pointed at");
    let today = text_of(&rt, "usage-day-spend");

    point_at(&mut rt, "usage-day-21");
    assert_eq!(rt.state.usage.hovered_day, Some(21));
    assert_eq!(text_of(&rt, "usage-day-date"), date(&rt, 21));
    assert_ne!(text_of(&rt, "usage-day-spend"), today, "that day's spending, not today's");

    // Onto the next day in one move: the readout follows, and never falls back to today between.
    point_at(&mut rt, "usage-day-22");
    assert_eq!(rt.state.usage.hovered_day, Some(22));

    // A day with nothing spent says so, with no line of what went in and out.
    let quiet = rt.state.usage.report.as_ref().unwrap().days.iter().position(|d| d.spend.tokens.is_empty()).unwrap();
    point_at(&mut rt, &format!("usage-day-{quiet}"));
    assert_eq!(text_of_inside(&rt, "usage-day-readout"), format!("{} 0 tokens", date(&rt, quiet).unwrap()));

    // Off the chart, it reads today again.
    point_at(&mut rt, "usage-range-30");
    assert_eq!(rt.state.usage.hovered_day, None);
    assert_eq!(text_of(&rt, "usage-day-date"), date(&rt, 29));
}

#[test]
fn the_chart_counts_money_only_when_asked_and_says_what_that_leaves_out() {
    let mut rt = preview(scenes::usage);
    assert_on_screen(&rt, &["usage-measure-tokens", "usage-measure-cost"]);
    assert!(rt.find("usage-cost-note").is_none());
    press(&mut rt, "usage-measure-cost");
    assert_eq!(rt.state.usage.measure, Measure::Cost);
    assert_on_screen(&rt, &["usage-cost-note"]);

    press(&mut rt, "usage-measure-tokens");
    assert_eq!(rt.state.usage.measure, Measure::Tokens);
    assert!(rt.find("usage-cost-note").is_none());

    // With nothing priced there is no money to chart, so no switch.
    let mut rt = preview(scenes::usage_empty);
    let rusa = agent(&rt, "Rusa");
    let chat = rt.state.core.direct_channel(rusa).unwrap();
    let tokens = rtveli_core::model::Tokens { input: 900, output: 100, cached: 0 };
    set(&mut rt, |app| {
        let core = app.core.local().unwrap();
        core.record_spend_at(rusa, chat, tokens, rtveli_core::model::Timestamp::now()).unwrap();
        app.load_usage();
    });
    assert_on_screen(&rt, &["usage-days", "usage-day-readout"]);
    assert_eq!(text_of(&rt, "usage-total-label").as_deref(), Some("1k tokens"));
    assert!(rt.find("usage-measure-cost").is_none() && rt.find("usage-measure").is_none());
}
