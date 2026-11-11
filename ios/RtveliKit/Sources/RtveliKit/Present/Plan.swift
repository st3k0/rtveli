import Foundation

// Plan limits and budgets, said the same way wherever they show: how much is left, how worrying
// that is, and when it starts again.

/// A provider's name, as the other clients write it (`ProviderKind::label`). One this app doesn't
/// know keeps its id.
public func providerName(_ kind: String) -> String {
    switch kind {
    case "claude_code": "Claude Code"
    case "codex": "Codex"
    case "gemini": "Gemini"
    case "opencode": "OpenCode"
    case "cursor": "Cursor"
    case "grok": "Grok"
    case "cline": "Cline"
    case "hermes": "Hermes"
    case "ollama": "Ollama"
    case "open_ai": "OpenAI API"
    case "custom": tr("Custom")
    default: kind
    }
}

/// How much of an allowance is left, as a colour would say it.
public enum PlanLevel: Sendable {
    /// Nothing to think about.
    case plenty
    /// A quarter or less left.
    case low
    /// A tenth or less left: nearly or wholly used.
    case out

    public init(left: Double) {
        self = left <= 10 ? .out : left <= 25 ? .low : .plenty
    }
}

extension UsageWindow {
    /// The percent left, 0 to 100, whatever the provider said.
    public var left: Double { min(max(100 - usedPercent, 0), 100) }

    public var level: PlanLevel { PlanLevel(left: left) }

    /// "52% left"
    public var leftText: String { trf("{percent}% left", ["percent": String(Int(left.rounded()))]) }

    /// "Resets Nov 11 at 6:39 PM", when the provider says when.
    public var resetText: String? {
        resetsAt.map { trf("Resets {time}", ["time": Clock.reset($0)]) }
    }
}

extension ProviderUsage {
    /// The window with the least left: the one that stops work first. Nil with no windows.
    public var tightest: UsageWindow? { windows.min { $0.left < $1.left } }
}

extension Clock {
    /// "Nov 11 at 6:39 PM": a day and a time, without the year.
    public static func reset(_ at: Timestamp) -> String {
        Date(timestamp: at).formatted(Date.FormatStyle().month(.abbreviated).day().hour().minute().locale(locale))
    }
}

extension Limit {
    public var isDollars: Bool { kind == "dollars" }

    /// What `spent` comes to in this limit's unit.
    func amount(of spent: Spend) -> UInt64 { isDollars ? spent.costMicros ?? 0 : spent.tokens.total }

    /// "1M tokens", "$20.00".
    public var label: String { Self.text(amount, dollars: isDollars) }

    /// What `spent` comes to, in its unit: "640k tokens", "$12.40".
    public func spentLabel(_ spent: Spend) -> String { Self.text(amount(of: spent), dollars: isDollars) }

    /// How far `spent` is toward the limit, 0 to 1.
    public func fraction(of spent: Spend) -> Double {
        amount == 0 ? 1 : min(Double(amount(of: spent)) / Double(amount), 1)
    }

    /// Whether `spent` reached it: the agent's next turns wait.
    public func reached(_ spent: Spend) -> Bool { amount(of: spent) >= amount }

    private static func text(_ amount: UInt64, dollars isDollars: Bool) -> String {
        isDollars ? dollars(amount) : trn(Int(clamping: amount), "{n} token", "{n} tokens", ["n": countLabel(amount)])
    }
}

extension BudgetState {
    /// "2.7M tokens of 25M tokens this month", "$1.20 of $5.00 today".
    public var text: String {
        let vars = ["spent": limit.spentLabel(spent), "limit": limit.label]
        return agent == nil ? trf("{spent} of {limit} this month", vars) : trf("{spent} of {limit} today", vars)
    }
}
