//! Usage, from the rail: what agents spent lately, fetched when the page opens, the budgets that
//! cap it, and the form that prices a model (owners).

use rtveli_core::Command;
use rtveli_core::model::{AgentId, Budget, Limit, ModelPrice, UsageReport};
use rtveli_i18n::{mark, tr};
use rune::TextEdit;

use super::{App, Confirm, Pane};

#[derive(Default)]
pub struct UsageView {
    pub report: Option<UsageReport>,
    pub error: Option<String>,
    pub form: PriceForm,
    pub budget: BudgetForm,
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
                input: number(p.input),
                output: number(p.output),
                cached: p.cached.map(number).unwrap_or_default(),
                error: None,
            },
            None => PriceForm { model: TextEdit::new(model), ..PriceForm::default() },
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
        self.load_usage();
    }

    /// Fetch the report afresh (on a server, ask it).
    pub fn load_usage(&mut self) {
        match self.core.usage_report(rtveli_core::model::UsageRange::default()) {
            Ok(report) => {
                self.usage.report = Some(report);
                self.usage.error = None;
            }
            Err(e) => self.usage.error = Some(e.to_string()),
        }
    }

    /// Start pricing `model`, with its price so far.
    pub fn edit_price(&mut self, model: &str) {
        let price = self.usage.report.as_ref().and_then(|r| r.prices.iter().find(|p| p.model == model)).cloned();
        self.usage.form = PriceForm::for_model(model, price.as_ref());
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
                self.usage.form = PriceForm::default();
                self.load_usage();
            }
            Err(e) => self.usage.form.error = Some(e.to_string()),
        }
    }

    /// Whose budget the form sets: an agent's (daily), or the workspace's (monthly).
    pub fn choose_budget_scope(&mut self, agent: Option<AgentId>) {
        self.usage.budget.agent = agent;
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
                self.usage.budget = BudgetForm::default();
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
}
