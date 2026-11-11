import Foundation

/// What was spent over the last thirty days (`UsageReport` in `crates/rtveli-model/src/spend.rs`).
/// Models and their prices aren't read: the phone doesn't show them.
public struct UsageReport: Decodable, Equatable, Sendable {
    /// Each day, oldest first, in the workspace's time zone.
    public var days: [DaySpend]
    /// By agent and by channel, most tokens first.
    public var agents: [Share]
    public var channels: [Share]
    public var total: Spend
    /// The workspace's budget first, then agents', with this period's spending.
    public var budgets: [BudgetState]

    enum CodingKeys: String, CodingKey {
        case days, agents, channels, total, budgets
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        days = try c.decodeIfPresent(Lossy<DaySpend>.self, forKey: .days)?.items ?? []
        agents = try c.decodeIfPresent(Lossy<Share>.self, forKey: .agents)?.items ?? []
        channels = try c.decodeIfPresent(Lossy<Share>.self, forKey: .channels)?.items ?? []
        total = try c.decode(Spend.self, forKey: .total)
        budgets = try c.decodeIfPresent(Lossy<BudgetState>.self, forKey: .budgets)?.items ?? []
    }

    init(days: [DaySpend] = [], agents: [Share] = [], channels: [Share] = [], total: Spend, budgets: [BudgetState] = []) {
        self.days = days
        self.agents = agents
        self.channels = channels
        self.total = total
        self.budgets = budgets
    }
}

public struct DaySpend: Decodable, Hashable, Sendable {
    /// "Nov 8"
    public var day: String
    public var spend: Spend
}

/// One agent's or channel's part. `id` is gone for one that was deleted.
public struct Share: Decodable, Hashable, Sendable {
    public var id: Int64?
    public var name: String
    public var spend: Spend
}

/// A cap on spending with what's been spent against it this period: the whole workspace's in a
/// month, or one agent's in a day.
public struct BudgetState: Decodable, Hashable, Sendable {
    /// Whose: an agent's daily cap, or (nil) the workspace's monthly one.
    public var agent: AgentID?
    public var limit: Limit
    /// Its agent's name, when it's an agent's.
    public var name: String?
    public var spent: Spend
}

/// How much a budget allows.
public struct Limit: Decodable, Hashable, Sendable {
    /// `tokens` or `dollars`. A string, so a kind a newer server adds doesn't lose the budget.
    public var kind: String
    /// Tokens, or millionths of a dollar.
    public var amount: UInt64

    public init(kind: String, amount: UInt64) {
        self.kind = kind
        self.amount = amount
    }
}
