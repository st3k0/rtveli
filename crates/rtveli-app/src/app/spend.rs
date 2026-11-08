//! Settings → Usage: what agents spent lately, fetched when the part opens, and the form that
//! prices a model (owners).

use rtveli_core::Command;
use rtveli_core::model::{ModelPrice, UsageReport};
use rune::TextEdit;

use super::App;

#[derive(Default)]
pub struct UsageView {
    pub report: Option<UsageReport>,
    pub error: Option<String>,
    pub form: PriceForm,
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
        let number = |edit: &TextEdit, what: &str| -> Result<f64, String> {
            let text = edit.text.trim().trim_start_matches('$');
            text.parse::<f64>().map_err(|_| format!("Type the {what} price as a number of dollars, like 3 or 0.25."))
        };
        let cached = if self.cached.text.trim().is_empty() { None } else { Some(number(&self.cached, "cached")?) };
        Ok(ModelPrice {
            model: self.model.text.trim().to_string(),
            input: number(&self.input, "input")?,
            output: number(&self.output, "output")?,
            cached,
        })
    }
}

impl App {
    /// Fetch the report afresh (on a server, ask it).
    pub fn load_usage(&mut self) {
        match self.core.usage_report() {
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

    pub fn remove_price(&mut self, model: String) {
        match self.core.execute(Command::RemovePrice { model }) {
            Ok(_) => self.load_usage(),
            Err(e) => self.usage.error = Some(e.to_string()),
        }
    }
}
