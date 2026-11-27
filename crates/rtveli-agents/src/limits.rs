//! Telling a plan's limit from other failures, so Rtveli can move an agent to its fallback.

/// Phrases providers use when a plan or key has run out, lowercased.
const LIMIT_PHRASES: &[&str] = &[
    "usage limit",
    "rate limit",
    "rate_limit",
    "limit reached",
    "hit your limit",
    "quota",
    "too many requests",
    "credit balance is too low",
    "insufficient credits",
    "out of credits",
    "429",
];

/// Whether an error message says the provider's plan or key hit a limit. Errors only: an agent's
/// reply may well talk about rate limits without having hit one.
pub fn is_limit_error(message: &str) -> bool {
    let message = message.to_lowercase();
    LIMIT_PHRASES.iter().any(|phrase| message.contains(phrase))
}

/// When a limit ends, as Unix seconds, if the message says: Claude's
/// "Claude AI usage limit reached|1794063600".
pub fn limit_resets_at(message: &str) -> Option<i64> {
    let (_, after) = message.rsplit_once('|')?;
    let digits: String = after.trim().chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_says_when_its_limit_ends() {
        assert_eq!(limit_resets_at("Claude AI usage limit reached|1794063600"), Some(1_794_063_600));
        assert_eq!(limit_resets_at("5-hour limit reached ∙ resets 3pm"), None);
        assert_eq!(limit_resets_at("limit | soon"), None);
    }

    #[test]
    fn plan_limits_are_recognised() {
        for message in [
            "Claude AI usage limit reached|1794063600",
            "5-hour limit reached ∙ resets 3pm",
            "You've hit your usage limit. Upgrade to Plus to continue.",
            "Rate limit exceeded, please retry",
            "HTTP 429 Too Many Requests",
            "Your credit balance is too low to access the Anthropic API.",
            "You exceeded your current quota",
        ] {
            assert!(is_limit_error(message), "{message}");
        }
    }

    #[test]
    fn other_failures_are_not_limits() {
        for message in ["The agent program stopped", "model 'x' not found", "Internal error", "Not logged in"] {
            assert!(!is_limit_error(message), "{message}");
        }
    }
}
