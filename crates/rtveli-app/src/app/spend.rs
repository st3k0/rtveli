//! Usage, from the rail: what agents spent over the last week, month or quarter, fetched when the
//! page opens, the budgets that cap it, and the forms that set a budget or price a model (owners).

use rtveli_core::Command;
use rtveli_core::model::{AgentId, Budget, Limit, ModelPrice, UsageRange, UsageReport};
use rtveli_i18n::{mark, tr};
use rune::{Key, KeyEvent, TextEdit};

use super::{App, ChatRef, Confirm, Pane, Section, focused};

#[derive(Default)]
pub struct UsageView {
    pub report: Option<UsageReport>,
    pub error: Option<String>,
    /// How far back the report looks: what the header's switch says.
    pub range: UsageRange,
    /// What the chart's bars measure.
    pub measure: Measure,
    /// The form that's open, if one is: they open only when asked, one at a time.
    pub editing: Option<UsageForm>,
    /// The day of the chart under the pointer, counted from the oldest.
    pub hovered_day: Option<usize>,
    /// Whether every agent's row shows, or the first few.
    pub all_agents: bool,
    pub all_channels: bool,
    pub form: PriceForm,
    pub budget: BudgetForm,
}

/// What the chart's bars measure: tokens (every turn has them), or money (priced turns only).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Measure {
    #[default]
    Tokens,
    Cost,
}

/// One of Usage's two forms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsageForm {
    Budget,
    Price,
}

/// A budget as typed: whose (an agent's daily, or the workspace's monthly), in what, how much.
#[derive(Default)]
pub struct BudgetForm {
    pub agent: Option<AgentId>,
    pub dollars: bool,
    pub amount: TextEdit,
    pub error: Option<String>,
}

impl BudgetForm {
    /// The form filled with a budget to change.
    fn for_budget(budget: &Budget) -> BudgetForm {
        let amount = match budget.limit {
            Limit::Tokens(n) if n > 0 && n % 1_000_000 == 0 => format!("{}M", n / 1_000_000),
            Limit::Tokens(n) if n > 0 && n % 1_000 == 0 => format!("{}k", n / 1_000),
            Limit::Tokens(n) => n.to_string(),
            Limit::Dollars(micros) => format!("{}", micros as f64 / 1_000_000.0),
        };
        BudgetForm {
            agent: budget.agent,
            dollars: matches!(budget.limit, Limit::Dollars(_)),
            amount: focused(&amount),
            error: None,
        }
    }

    /// "1M", "500k", "250000" tokens; "20", "$12.50" dollars.
    fn limit(&self) -> Result<Limit, String> {
        let text = self.amount.text.trim().replace([',', '_'], "");
        if self.dollars {
            let dollars: f64 =
                text.trim_start_matches('$').parse().map_err(|_| tr("Type dollars, like 20 or 12.50."))?;
            return Ok(Limit::Dollars((dollars * 1_000_000.0).round().max(0.0) as u64));
        }
        let lower = text.to_lowercase();
        let (number, scale) = match lower.strip_suffix('m').or_else(|| lower.strip_suffix('k')) {
            Some(n) if lower.ends_with('m') => (n.to_string(), 1_000_000.0),
            Some(n) => (n.to_string(), 1_000.0),
            None => (lower.clone(), 1.0),
        };
        let n: f64 = number.trim().parse().map_err(|_| tr("Type tokens, like 500k or 2M."))?;
        Ok(Limit::Tokens((n * scale).round().max(0.0) as u64))
    }
}

/// A model's prices, in dollars per million tokens, as typed.
#[derive(Default)]
pub struct PriceForm {
    pub model: TextEdit,
    pub input: TextEdit,
    pub output: TextEdit,
    /// Empty prices cached reads like other input.
    pub cached: TextEdit,
    pub error: Option<String>,
}

impl PriceForm {
    /// The form filled with `price`, or with just `model` to price.
    pub fn for_model(model: &str, price: Option<&ModelPrice>) -> PriceForm {
        let number = |n: f64| TextEdit::new(format!("{n}"));
        match price {
            Some(p) => PriceForm {
                model: TextEdit::new(model),
                input: focused(&format!("{}", p.input)),
                output: number(p.output),
                cached: p.cached.map(number).unwrap_or_default(),
                error: None,
            },
            None => PriceForm { model: TextEdit::new(model), input: focused(""), ..PriceForm::default() },
        }
    }

    fn price(&self) -> Result<ModelPrice, String> {
        // `wrong`: what to say when it isn't a number.
        let number = |edit: &TextEdit, wrong: &str| -> Result<f64, String> {
            let text = edit.text.trim().trim_start_matches('$');
            text.parse::<f64>().map_err(|_| tr(wrong))
        };
        let cached = if self.cached.text.trim().is_empty() {
            None
        } else {
            Some(number(&self.cached, mark("Type the cached price as a number of dollars, like 3 or 0.25."))?)
        };
        Ok(ModelPrice {
            model: self.model.text.trim().to_string(),
            input: number(&self.input, mark("Type the input price as a number of dollars, like 3 or 0.25."))?,
            output: number(&self.output, mark("Type the output price as a number of dollars, like 3 or 0.25."))?,
            cached,
        })
    }
}

impl App {
    /// Show what was spent, fetched afresh each time the page opens.
    pub fn open_usage(&mut self) {
        if !self.may_leave() {
            return;
        }
        self.pane = Pane::Usage;
        self.error = None;
        self.confirming = None;
        self.usage.editing = None;
        self.usage.hovered_day = None;
        self.load_usage();
    }

    /// Fetch the report afresh (on a server, ask it). The report on screen stays until the new one
    /// is here, and if none comes.
    pub fn load_usage(&mut self) {
        match self.core.usage_report(self.usage.range) {
            Ok(report) => {
                self.usage.report = Some(report);
                self.usage.error = None;
            }
            Err(e) => self.usage.error = Some(e.to_string()),
        }
        // The switch says what the report on screen covers: an older server sends 30 days
        // whatever it was asked, and a fetch that failed leaves the report from before.
        let days = self.usage.report.as_ref().map_or(0, |r| r.days.len());
        if let Some(range) = u32::try_from(days).ok().and_then(UsageRange::from_days) {
            self.usage.range = range;
        }
        if self.usage.hovered_day.is_some_and(|day| day >= days) {
            self.usage.hovered_day = None;
        }
    }

    /// Look back over a week, a month or a quarter.
    pub fn set_usage_range(&mut self, range: UsageRange) {
        if self.usage.range == range && self.usage.report.is_some() {
            return;
        }
        self.usage.range = range;
        self.usage.hovered_day = None;
        self.load_usage();
    }

    pub fn set_usage_measure(&mut self, measure: Measure) {
        self.usage.measure = measure;
    }

    /// The pointer came onto (or left) a day of the chart.
    pub fn hover_usage_day(&mut self, day: usize, inside: bool) {
        if inside {
            self.usage.hovered_day = Some(day);
        } else if self.usage.hovered_day == Some(day) {
            self.usage.hovered_day = None;
        }
    }

    /// The pointer left the chart.
    pub fn leave_usage_days(&mut self) {
        self.usage.hovered_day = None;
    }

    /// Show every agent's row (or every channel's), or the first few again.
    pub fn toggle_usage_rows(&mut self, agents: bool) {
        let all = if agents { &mut self.usage.all_agents } else { &mut self.usage.all_channels };
        *all = !*all;
    }

    /// From a row of Usage to the agent's chat, or the channel.
    pub fn open_spender(&mut self, chat: ChatRef) {
        if !self.may_leave() {
            return;
        }
        self.section = Section::Chats;
        match chat {
            ChatRef::Channel(id) => self.open_channel(id),
            ChatRef::Agent(id) => self.open_agent(id),
        }
    }

    /// Open the form for a new budget.
    pub fn new_budget(&mut self) {
        self.usage.budget = BudgetForm { amount: focused(""), ..BudgetForm::default() };
        self.usage.editing = Some(UsageForm::Budget);
        self.confirming = None;
    }

    /// Open the form with an agent's budget (or the workspace's) to change.
    pub fn edit_budget(&mut self, agent: Option<AgentId>) {
        let budget = self.usage.report.as_ref().and_then(|r| r.budgets.iter().find(|b| b.budget.agent == agent));
        let Some(form) = budget.map(|b| BudgetForm::for_budget(&b.budget)) else { return };
        self.usage.budget = form;
        self.usage.editing = Some(UsageForm::Budget);
        self.confirming = None;
    }

    /// Open the form to price a model that isn't listed.
    pub fn new_price(&mut self) {
        self.usage.form = PriceForm { model: focused(""), ..PriceForm::default() };
        self.usage.editing = Some(UsageForm::Price);
        self.confirming = None;
    }

    /// Start pricing `model`, with its price so far.
    pub fn edit_price(&mut self, model: &str) {
        let price = self.usage.report.as_ref().and_then(|r| r.prices.iter().find(|p| p.model == model)).cloned();
        self.usage.form = PriceForm::for_model(model, price.as_ref());
        self.usage.editing = Some(UsageForm::Price);
        self.confirming = None;
    }

    /// Close the open form, dropping what was typed.
    pub fn cancel_usage_form(&mut self) {
        self.usage.editing = None;
        self.usage.form = PriceForm::default();
        self.usage.budget = BudgetForm::default();
    }

    /// A form's field's own keys: Escape closes the form, rather than only letting go of the field.
    pub fn usage_form_key(&mut self, key: &KeyEvent) -> bool {
        if key.key == Key::Escape && self.usage.editing.is_some() {
            self.cancel_usage_form();
            return true;
        }
        false
    }

    pub fn save_price(&mut self) {
        let price = match self.usage.form.price() {
            Ok(price) => price,
            Err(e) => {
                self.usage.form.error = Some(e);
                return;
            }
        };
        match self.core.execute(Command::SetPrice { price }) {
            Ok(_) => {
                self.cancel_usage_form();
                self.load_usage();
            }
            Err(e) => self.usage.form.error = Some(e.to_string()),
        }
    }

    /// Whose budget the form sets: an agent's (daily), or the workspace's (monthly).
    pub fn choose_budget_scope(&mut self, agent: Option<AgentId>) {
        self.usage.budget.agent = agent;
    }

    /// Whether the form's budget counts dollars, or tokens.
    pub fn set_budget_unit(&mut self, dollars: bool) {
        self.usage.budget.dollars = dollars;
    }

    pub fn save_budget(&mut self) {
        let form = &self.usage.budget;
        let limit = match form.limit() {
            Ok(limit) => limit,
            Err(e) => {
                self.usage.budget.error = Some(e);
                return;
            }
        };
        let budget = Budget { agent: form.agent, limit };
        match self.core.execute(Command::SetBudget { budget }) {
            Ok(_) => {
                self.cancel_usage_form();
                self.load_usage();
            }
            Err(e) => self.usage.budget.error = Some(e.to_string()),
        }
    }

    /// The first press asks; the second removes the budget.
    pub fn remove_budget(&mut self, agent: Option<AgentId>) {
        if !self.confirmed(Confirm::Budget(agent)) {
            return;
        }
        match self.core.execute(Command::RemoveBudget { agent }) {
            Ok(_) => self.load_usage(),
            Err(e) => self.usage.error = Some(e.to_string()),
        }
    }

    /// Let an agent held by a budget start one more turn.
    pub fn continue_once(&mut self, agent: AgentId) {
        if let Err(e) = self.core.execute(Command::ContinueOnce { agent }) {
            self.error = Some(e.to_string());
        }
    }

    /// The first press asks; the second removes the price.
    pub fn remove_price(&mut self, model: String) {
        if !self.confirmed(Confirm::Price(model.clone())) {
            return;
        }
        match self.core.execute(Command::RemovePrice { model }) {
            Ok(_) => self.load_usage(),
            Err(e) => self.usage.error = Some(e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limit(text: &str, dollars: bool) -> Result<Limit, String> {
        BudgetForm { dollars, amount: TextEdit::new(text), ..BudgetForm::default() }.limit()
    }

    #[test]
    fn budget_amounts_read_as_people_write_them() {
        assert_eq!(limit("2M", false), Ok(Limit::Tokens(2_000_000)));
        assert_eq!(limit("500k", false), Ok(Limit::Tokens(500_000)));
        assert_eq!(limit("1,500", false), Ok(Limit::Tokens(1_500)));
        assert_eq!(limit("$12.50", true), Ok(Limit::Dollars(12_500_000)));
        assert_eq!(limit("20", true), Ok(Limit::Dollars(20_000_000)));
        assert!(limit("lots", false).is_err());
        assert!(limit("", true).is_err());
    }

    #[test]
    fn a_budget_to_change_reads_back_as_it_was_typed() {
        let filled = |limit| BudgetForm::for_budget(&Budget { agent: None, limit });
        for limit in
            [Limit::Tokens(25_000_000), Limit::Tokens(800_000), Limit::Tokens(1_234), Limit::Dollars(12_500_000)]
        {
            assert_eq!(filled(limit).limit(), Ok(limit), "{}", filled(limit).amount.text);
        }
        assert_eq!(filled(Limit::Tokens(25_000_000)).amount.text, "25M");
        assert_eq!(filled(Limit::Dollars(20_000_000)).amount.text, "20");
    }
}
