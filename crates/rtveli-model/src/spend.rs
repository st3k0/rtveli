//! What agents' turns spend: tokens read and written, and money where a model has a price.
//!
//! Money is kept in millionths of a dollar ([`Spend::cost_micros`]) so totals add up exactly.
//! Prices are per model, in dollars per million tokens, set by whoever runs the workspace: Rtveli
//! ships none, since providers change them. Plan-based programs (Claude Code, Codex…) spend from a
//! plan, not per token, so their turns show tokens alone unless their model is priced.

use serde::{Deserialize, Serialize};

/// Tokens one turn (or several) read and wrote.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tokens {
    /// Read, cached reads included.
    pub input: u64,
    pub output: u64,
    /// Of `input`, those read from the provider's cache (cheaper where priced).
    #[serde(default)]
    pub cached: u64,
}

impl Tokens {
    pub fn total(self) -> u64 {
        self.input + self.output
    }

    pub fn is_empty(self) -> bool {
        self.total() == 0
    }

    pub fn add(&mut self, more: Tokens) {
        self.input += more.input;
        self.output += more.output;
        self.cached += more.cached;
    }
}

/// What a turn spent: its tokens, and what they cost where the model has a price.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spend {
    pub tokens: Tokens,
    /// Millionths of a dollar; `None` when the model has no price.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_micros: Option<u64>,
}

impl Spend {
    pub fn add(&mut self, more: Spend) {
        self.tokens.add(more.tokens);
        self.cost_micros = match (self.cost_micros, more.cost_micros) {
            (None, None) => None,
            (a, b) => Some(a.unwrap_or(0) + b.unwrap_or(0)),
        };
    }

    /// "12.4k tokens · $0.031", or "12.4k tokens" unpriced.
    pub fn label(&self) -> String {
        match self.cost_micros {
            Some(cost) => format!("{} tokens · {}", count_label(self.tokens.total()), dollars(cost)),
            None => format!("{} tokens", count_label(self.tokens.total())),
        }
    }
}

/// A model's price, in dollars per million tokens.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelPrice {
    /// The model's id, as agents name it ("gpt-5", "claude-sonnet-4-5").
    pub model: String,
    pub input: f64,
    pub output: f64,
    /// Cached reads; `None` prices them as other input.
    #[serde(default)]
    pub cached: Option<f64>,
}

impl ModelPrice {
    /// What `tokens` cost at this price, in millionths of a dollar.
    pub fn cost_micros(&self, tokens: Tokens) -> u64 {
        let cached = tokens.cached.min(tokens.input);
        let fresh = tokens.input - cached;
        // $p per million tokens is p millionths of a dollar per token.
        let rate = |per_million: f64| per_million.max(0.0);
        let micros = fresh as f64 * rate(self.input)
            + cached as f64 * rate(self.cached.unwrap_or(self.input))
            + tokens.output as f64 * rate(self.output);
        micros.round() as u64
    }

    /// Whether the prices are usable: finite and not negative.
    pub fn is_valid(&self) -> bool {
        let ok = |p: f64| p.is_finite() && p >= 0.0;
        !self.model.trim().is_empty() && ok(self.input) && ok(self.output) && self.cached.is_none_or(ok)
    }
}

/// A cap on spending: the whole workspace's in a month, or one agent's in a day (in the
/// workspace's time zone). Reached, the agent's next turns wait until the period turns over, the
/// cap is raised, or someone lets one more through.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Budget {
    /// Whose: an agent's daily cap, or (`None`) the workspace's monthly one.
    pub agent: Option<crate::AgentId>,
    pub limit: Limit,
}

/// How much a budget allows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "amount", rename_all = "snake_case")]
pub enum Limit {
    Tokens(u64),
    /// Millionths of a dollar. Only priced turns count toward it.
    Dollars(u64),
}

impl Limit {
    /// Whether `spent` reached it.
    pub fn reached(self, spent: Spend) -> bool {
        match self {
            Limit::Tokens(cap) => spent.tokens.total() >= cap,
            Limit::Dollars(cap) => spent.cost_micros.unwrap_or(0) >= cap,
        }
    }

    /// "1M tokens", "$20.00".
    pub fn label(self) -> String {
        match self {
            Limit::Tokens(n) => format!("{} tokens", count_label(n)),
            Limit::Dollars(micros) => dollars(micros),
        }
    }

    /// What `spent` comes to, in its unit: "640k tokens", "$12.40".
    pub fn spent_label(self, spent: Spend) -> String {
        match self {
            Limit::Tokens(_) => format!("{} tokens", count_label(spent.tokens.total())),
            Limit::Dollars(_) => dollars(spent.cost_micros.unwrap_or(0)),
        }
    }
}

/// A budget with what's been spent against it this period.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BudgetState {
    #[serde(flatten)]
    pub budget: Budget,
    /// Its agent's name, when it's an agent's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub spent: Spend,
}

/// How far back a usage report looks, today included.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum UsageRange {
    Week,
    #[default]
    Month,
    Quarter,
}

impl UsageRange {
    pub const ALL: [UsageRange; 3] = [UsageRange::Week, UsageRange::Month, UsageRange::Quarter];

    /// How many days it covers: 7, 30 or 90.
    pub fn days(self) -> u32 {
        match self {
            UsageRange::Week => 7,
            UsageRange::Month => 30,
            UsageRange::Quarter => 90,
        }
    }

    /// The range that covers `days` days, if there is one.
    pub fn from_days(days: u32) -> Option<UsageRange> {
        UsageRange::ALL.into_iter().find(|range| range.days() == days)
    }
}

/// What was spent over the last days, for Usage.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UsageReport {
    /// Each day of the range, oldest first, in the workspace's time zone.
    pub days: Vec<DaySpend>,
    /// By agent, by channel and by model, most tokens first.
    pub agents: Vec<Share>,
    pub channels: Vec<Share>,
    pub models: Vec<ModelShare>,
    pub total: Spend,
    /// What was spent in the equally long stretch just before this one, up to the same time of
    /// day. `None` only when a server didn't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<Spend>,
    /// Of `total`, the tokens of turns that have no cost: their model had no price.
    #[serde(default)]
    pub unpriced: Tokens,
    /// Every price set, priced models or not.
    pub prices: Vec<ModelPrice>,
    /// The workspace's budget first, then agents', with this period's spending.
    #[serde(default)]
    pub budgets: Vec<BudgetState>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DaySpend {
    /// "Nov 8": for clients from before `date`.
    pub day: String,
    /// The civil date in the workspace's time zone: "2026-11-08".
    #[serde(default)]
    pub date: String,
    pub spend: Spend,
}

/// One agent's or channel's part. `id` is gone for one that was deleted.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Share {
    pub id: Option<i64>,
    pub name: String,
    pub spend: Spend,
}

/// One model's part, with its price if it has one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelShare {
    /// The provider's id ("claude_code").
    pub provider: String,
    pub model: String,
    pub spend: Spend,
    pub price: Option<ModelPrice>,
}

/// "950", "12.4k", "3.1M".
pub fn count_label(n: u64) -> String {
    match n {
        n if n < 1_000 => n.to_string(),
        n if n < 1_000_000 => trim_point(format!("{:.1}k", n as f64 / 1_000.0)),
        n => trim_point(format!("{:.1}M", n as f64 / 1_000_000.0)),
    }
}

/// "$0.031", "$12.40", "<$0.001".
pub fn dollars(micros: u64) -> String {
    match micros {
        0 => "$0".into(),
        m if m < 1_000 => "<$0.001".into(),
        m if m < 1_000_000 => format!("${:.3}", m as f64 / 1_000_000.0),
        m => format!("${:.2}", m as f64 / 1_000_000.0),
    }
}

fn trim_point(s: String) -> String {
    s.replace(".0k", "k").replace(".0M", "M")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_cost_fresh_cached_and_written_tokens() {
        let price = ModelPrice { model: "m".into(), input: 3.0, output: 15.0, cached: Some(0.3) };
        let tokens = Tokens { input: 10_000, output: 2_000, cached: 4_000 };
        // 6,000 fresh at $3/M, 4,000 cached at $0.30/M, 2,000 written at $15/M.
        assert_eq!(price.cost_micros(tokens), 18_000 + 1_200 + 30_000);
        let flat = ModelPrice { cached: None, ..price };
        assert_eq!(flat.cost_micros(tokens), 30_000 + 30_000);
    }

    #[test]
    fn spends_add_and_read_well() {
        let mut spend = Spend { tokens: Tokens { input: 9_000, output: 3_400, cached: 0 }, cost_micros: None };
        assert_eq!(spend.label(), "12.4k tokens");
        spend.add(Spend { tokens: Tokens::default(), cost_micros: Some(31_000) });
        assert_eq!(spend.label(), "12.4k tokens · $0.031");
        assert_eq!(
            (count_label(950), count_label(2_000_000), dollars(12_400_000), dollars(5)),
            ("950".to_string(), "2M".to_string(), "$12.40".to_string(), "<$0.001".to_string())
        );
        assert!(!ModelPrice { model: "m".into(), input: -1.0, output: 0.0, cached: None }.is_valid());
    }

    #[test]
    fn a_usage_range_is_a_week_a_month_or_a_quarter() {
        assert_eq!(UsageRange::ALL.map(UsageRange::days), [7, 30, 90]);
        assert_eq!(UsageRange::default().days(), 30);
        assert_eq!(UsageRange::from_days(90), Some(UsageRange::Quarter));
        assert_eq!((UsageRange::from_days(0), UsageRange::from_days(31)), (None, None));
    }

    #[test]
    fn a_report_from_an_older_server_reads_without_the_new_fields() {
        let old = r#"{"days":[{"day":"Nov 8","spend":{"tokens":{"input":1,"output":2}}}],"agents":[],"channels":[],
            "models":[],"total":{"tokens":{"input":1,"output":2}},"prices":[]}"#;
        let report: UsageReport = serde_json::from_str(old).unwrap();
        assert_eq!((report.days[0].date.as_str(), report.previous, report.unpriced), ("", None, Tokens::default()));
    }
}
