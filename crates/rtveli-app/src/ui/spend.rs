//! How spending reads: token counts and money in words, a part's share of the whole, and the
//! round number a chart's scale ends on. The web client says the same in `app.js` (`tokensLabel`,
//! `spendLabel`); change them together.

use rtveli_core::model::{Limit, Spend, Tokens, count_label, dollars};
use rtveli_i18n::{trf, trn};

/// "12.4k tokens", "1 token".
pub fn tokens_label(n: u64) -> String {
    trn(n, "{n} token", "{n} tokens", &[("n", &count_label(n))])
}

/// What a spend cost, where Usage leads with money: only a cost above zero. Turns on a model
/// that runs free (Ollama) are recorded as costing nothing, and "$0" in front of a team that is
/// otherwise on plans says less than its tokens do. The chart's Tokens | Cost switch shows by the
/// same test.
pub fn money_of(spend: Spend) -> Option<u64> {
    spend.cost_micros.filter(|&cost| cost > 0)
}

/// What was spent, on Usage: money first where it cost some ("$4.78 · 2.6M tokens"), tokens
/// alone where it didn't ("6.3M tokens").
pub fn spend_label(spend: Spend) -> String {
    let tokens = tokens_label(spend.tokens.total());
    match money_of(spend) {
        Some(cost) => format!("{} \u{b7} {tokens}", dollars(cost)),
        None => tokens,
    }
}

/// What a turn spent, in the chat: its tokens, then money where it's priced
/// ("12.4k tokens · $0.031").
pub fn turn_label(spend: Spend) -> String {
    let tokens = tokens_label(spend.tokens.total());
    match spend.cost_micros {
        Some(cost) => format!("{tokens} \u{b7} {}", dollars(cost)),
        None => tokens,
    }
}

/// How much a budget allows: "1M tokens", "$20.00".
pub fn limit_label(limit: Limit) -> String {
    match limit {
        Limit::Tokens(n) => tokens_label(n),
        Limit::Dollars(micros) => dollars(micros),
    }
}

/// What `spent` comes to against a budget, in the budget's unit: "640k tokens", "$12.40".
pub fn limit_spent_label(limit: Limit, spent: Spend) -> String {
    match limit {
        Limit::Tokens(_) => tokens_label(spent.tokens.total()),
        Limit::Dollars(_) => dollars(spent.cost_micros.unwrap_or(0)),
    }
}

/// How far `spent` is toward a budget, 0 to 1.
pub fn limit_used(limit: Limit, spent: Spend) -> f32 {
    let (used, cap) = match limit {
        Limit::Tokens(cap) => (spent.tokens.total(), cap),
        Limit::Dollars(cap) => (spent.cost_micros.unwrap_or(0), cap),
    };
    (used as f32 / cap.max(1) as f32).min(1.0)
}

/// "205k in · 26k out · 130k cached"; the cached part is left out when nothing was.
pub fn in_out_label(tokens: Tokens) -> String {
    let (input, output) = (count_label(tokens.input), count_label(tokens.output));
    if tokens.cached == 0 {
        return trf("{in} in \u{b7} {out} out", &[("in", &input), ("out", &output)]);
    }
    trf(
        "{in} in \u{b7} {out} out \u{b7} {cached} cached",
        &[("in", &input), ("out", &output), ("cached", &count_label(tokens.cached))],
    )
}

/// `part` of `whole`, 0 to 1 (0 of nothing).
pub fn share(part: u64, whole: u64) -> f64 {
    if whole == 0 { 0.0 } else { (part as f64 / whole as f64).clamp(0.0, 1.0) }
}

/// A number to the nearest whole, a half going up, as the web client's `Math.round` has it:
/// formatting alone would send 12.5 to "12".
pub fn whole(number: f64) -> String {
    format!("{:.0}", number.round())
}

/// A share as a whole percent: "71", "13" for an eighth, and "<1" for a part too small to round
/// up to one.
pub fn percent_label(part: u64, whole_of: u64) -> String {
    let percent = share(part, whole_of) * 100.0;
    if part > 0 && whole_of > 0 && percent < 1.0 { "<1".to_string() } else { whole(percent) }
}

/// The first of 1, 1.5, 2, 2.5, 3, 4, 5, 6 and 8 times a power of ten that `most` fits under:
/// where a chart's scale ends, so its lines sit on numbers that read well ("2.6M" has "3M" over
/// it, with "1.5M" halfway) and the tallest bar fills most of the plot. 1 for nothing.
pub fn nice_ceiling(most: f64) -> f64 {
    if !most.is_finite() || most <= 0.0 {
        return 1.0;
    }
    let power = 10f64.powf(most.log10().floor());
    for step in [1.0, 1.5, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 8.0] {
        // A hair of slack, so a number that is a step isn't pushed to the next by rounding.
        if most <= step * power * (1.0 + 1e-9) {
            return step * power;
        }
    }
    10.0 * power
}

/// A number of tokens on a chart's scale, half steps kept: "0", "500", "250k", "1.25M".
pub fn scale_tokens(n: f64) -> String {
    let n = n.max(0.0);
    // Two places, without the zeros they'd trail: 1.25, 2.5, 3.
    let short = |amount: f64| {
        let text = format!("{amount:.2}");
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    if n >= 1_000_000.0 {
        format!("{}M", short(n / 1_000_000.0))
    } else if n >= 1_000.0 {
        format!("{}k", short(n / 1_000.0))
    } else {
        short(n)
    }
}

/// Money on a chart's scale, in dollars: "$0", "$4", "$2.50", "$0.50", "$0.00125". Cents at
/// least, and as many more places as the amount needs (a millionth of a dollar at the smallest),
/// as the web client's `axisLabel` writes it.
pub fn scale_dollars(micros: f64) -> String {
    let dollars = micros.max(0.0) / 1_000_000.0;
    if dollars.fract() == 0.0 {
        return format!("${dollars:.0}");
    }
    let exact = format!("{dollars:.6}");
    let places = exact.trim_end_matches('0').split('.').nth(1).map_or(0, str::len).max(2);
    format!("${dollars:.places$}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_charts_scale_ends_on_a_round_number() {
        for (most, ceiling) in [
            (0.0, 1.0),
            (1.0, 1.0),
            (1.2, 1.5),
            (2.1, 2.5),
            (2.6, 3.0),
            (7.0, 8.0),
            (10.0, 10.0),
            (462_000.0, 500_000.0),
            (2_400_000.0, 2_500_000.0),
            (2_600_000.0, 3_000_000.0),
            (0.03, 0.03),
            (0.26, 0.3),
        ] {
            let got = nice_ceiling(most);
            assert!((got - ceiling).abs() <= ceiling * 1e-9, "{most} ends on {got}, not {ceiling}");
        }
        assert_eq!(nice_ceiling(f64::NAN), 1.0);
    }

    #[test]
    fn the_scale_reads_short() {
        assert_eq!(
            [0.0, 500.0, 1_250.0, 250_000.0, 1_000_000.0, 1_250_000.0, 2_500_000.0].map(scale_tokens),
            ["0", "500", "1.25k", "250k", "1M", "1.25M", "2.5M"].map(String::from)
        );
        assert_eq!(
            [0.0, 4_000_000.0, 2_500_000.0, 1_250_000.0, 1_125_000.0, 500_000.0, 50_000.0, 25_000.0, 1_250.0, 1.0]
                .map(scale_dollars),
            ["$0", "$4", "$2.50", "$1.25", "$1.125", "$0.50", "$0.05", "$0.025", "$0.00125", "$0.000001"]
                .map(String::from)
        );
    }

    #[test]
    fn spending_reads_money_first_on_usage_and_tokens_first_in_a_chat() {
        let priced =
            Spend { tokens: Tokens { input: 2_000_000, output: 600_000, cached: 0 }, cost_micros: Some(4_780_000) };
        let plan = Spend { tokens: Tokens { input: 1, output: 0, cached: 0 }, cost_micros: None };
        assert_eq!(spend_label(priced), "$4.78 \u{b7} 2.6M tokens");
        assert_eq!(turn_label(priced), "2.6M tokens \u{b7} $4.78");
        assert_eq!((spend_label(plan), turn_label(plan)), ("1 token".into(), "1 token".into()));
        assert_eq!(in_out_label(priced.tokens), "2M in \u{b7} 600k out");
        assert_eq!(
            in_out_label(Tokens { input: 205_000, output: 26_000, cached: 130_000 }),
            "205k in \u{b7} 26k out \u{b7} 130k cached"
        );
    }

    #[test]
    fn a_share_is_a_whole_percent_and_never_rounds_something_to_nothing() {
        assert_eq!(percent_label(71, 100), "71");
        assert_eq!(percent_label(1, 1_000), "<1");
        assert_eq!(percent_label(0, 1_000), "0");
        assert_eq!(percent_label(5, 0), "0");
        assert_eq!(percent_label(999, 1_000), "100");
        // A half goes up, as it does on the web: an eighth is 13%, not 12%.
        assert_eq!(percent_label(1, 8), "13");
        assert_eq!(percent_label(5, 200), "3");
        assert_eq!(percent_label(3, 8), "38");
        // Worked out as the web does, part over whole times a hundred: 29 of 200 comes to a hair
        // under 14.5 there and here, and reads 14 in both.
        assert_eq!(percent_label(29, 200), "14");
        assert_eq!(
            (whole(12.5), whole(13.5), whole(0.5), whole(12.49)),
            ("13".into(), "14".into(), "1".into(), "12".into())
        );
    }

    #[test]
    fn money_leads_only_where_something_was_paid() {
        let tokens = Tokens { input: 900, output: 100, cached: 0 };
        let free = Spend { tokens, cost_micros: Some(0) };
        let paid = Spend { tokens, cost_micros: Some(31_000) };
        assert_eq!(
            (money_of(free), money_of(paid), money_of(Spend { tokens, cost_micros: None })),
            (None, Some(31_000), None)
        );
        assert_eq!(spend_label(free), "1k tokens", "a turn that cost nothing reads as its tokens");
        assert_eq!(spend_label(paid), "$0.031 \u{b7} 1k tokens");
    }

    #[test]
    fn a_budget_fills_as_its_own_unit_is_spent() {
        let spent = Spend { tokens: Tokens { input: 400, output: 100, cached: 0 }, cost_micros: Some(5_000_000) };
        assert_eq!(limit_used(Limit::Tokens(1_000), spent), 0.5);
        assert_eq!(limit_used(Limit::Dollars(2_000_000), spent), 1.0);
        assert_eq!(
            (limit_label(Limit::Tokens(1_000)), limit_spent_label(Limit::Dollars(1), spent)),
            ("1k tokens".into(), "$5.00".into())
        );
    }
}
