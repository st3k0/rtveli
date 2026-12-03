import Foundation

/// How far back a usage report looks, today included (`UsageRange` in
/// `crates/rtveli-model/src/spend.rs`): the server takes these three and no other.
public enum UsageRange: Int, CaseIterable, Hashable, Sendable, Identifiable {
    case week = 7
    case month = 30
    case quarter = 90

    public var id: Int { rawValue }
    /// How many days it covers: 7, 30 or 90.
    public var days: Int { rawValue }

    /// The range that covers `days` days, if there is one.
    public init?(days: Int) {
        self.init(rawValue: days)
    }
}

/// What was spent over the last 7, 30 or 90 days (`UsageReport` in
/// `crates/rtveli-model/src/spend.rs`). An older server sends thirty days whatever it's asked, and
/// neither what came before nor what has no price.
public struct UsageReport: Decodable, Equatable, Sendable {
    /// Each day, oldest first, in the workspace's time zone.
    public var days: [DaySpend]
    /// By agent and by channel, most tokens first.
    public var agents: [Share]
    public var channels: [Share]
    /// By model, each with its price where it has one.
    public var models: [ModelShare]
    public var total: Spend
    /// What the equally long stretch just before spent. Nil only from an older server.
    public var previous: Spend?
    /// The tokens of this period's turns that have no cost.
    public var unpriced: Spend.Tokens
    /// Every price set, those of models nobody used in the period too.
    public var prices: [ModelPrice]
    /// The workspace's budget first, then agents', with this period's spending.
    public var budgets: [BudgetState]

    enum CodingKeys: String, CodingKey {
        case days, agents, channels, models, total, previous, unpriced, prices, budgets
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        days = try c.decodeIfPresent(Lossy<DaySpend>.self, forKey: .days)?.items ?? []
        agents = try c.decodeIfPresent(Lossy<Share>.self, forKey: .agents)?.items ?? []
        channels = try c.decodeIfPresent(Lossy<Share>.self, forKey: .channels)?.items ?? []
        // What a newer server shapes differently is left out, never the whole report with it.
        models = (try? c.decodeIfPresent(Lossy<ModelShare>.self, forKey: .models))?.items ?? []
        total = try c.decode(Spend.self, forKey: .total)
        previous = try? c.decodeIfPresent(Spend.self, forKey: .previous)
        unpriced = (try? c.decodeIfPresent(Spend.Tokens.self, forKey: .unpriced)) ?? Spend.Tokens()
        prices = (try? c.decodeIfPresent(Lossy<ModelPrice>.self, forKey: .prices))?.items ?? []
        budgets = try c.decodeIfPresent(Lossy<BudgetState>.self, forKey: .budgets)?.items ?? []
    }

    init(
        days: [DaySpend] = [], agents: [Share] = [], channels: [Share] = [], models: [ModelShare] = [], total: Spend,
        previous: Spend? = nil, unpriced: Spend.Tokens = Spend.Tokens(), prices: [ModelPrice] = [], budgets: [BudgetState] = []
    ) {
        self.days = days
        self.agents = agents
        self.channels = channels
        self.models = models
        self.total = total
        self.previous = previous
        self.unpriced = unpriced
        self.prices = prices
        self.budgets = budgets
    }
}

public struct DaySpend: Decodable, Hashable, Sendable {
    /// "Nov 8", as the server names it.
    public var day: String
    /// "2026-11-08": the workspace's civil date. Empty from an older server.
    public var date: String
    public var spend: Spend

    enum CodingKeys: String, CodingKey {
        case day, date, spend
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        day = try c.decode(String.self, forKey: .day)
        date = (try? c.decodeIfPresent(String.self, forKey: .date)) ?? ""
        spend = try c.decode(Spend.self, forKey: .spend)
    }

    public init(day: String, date: String = "", spend: Spend) {
        self.day = day
        self.date = date
        self.spend = spend
    }
}

/// One model's part, with the provider it ran on and its price where it has one.
public struct ModelShare: Decodable, Hashable, Sendable {
    /// The provider's id: "codex". A string, so one this app doesn't know still shows.
    public var provider: String
    public var model: String
    public var spend: Spend
    public var price: ModelPrice?

    enum CodingKeys: String, CodingKey {
        case provider, model, spend, price
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        provider = try c.decodeIfPresent(String.self, forKey: .provider) ?? ""
        model = try c.decode(String.self, forKey: .model)
        spend = try c.decode(Spend.self, forKey: .spend)
        price = try? c.decodeIfPresent(ModelPrice.self, forKey: .price)
    }

    public init(provider: String, model: String, spend: Spend, price: ModelPrice? = nil) {
        self.provider = provider
        self.model = model
        self.spend = spend
        self.price = price
    }
}

/// A model's price, in dollars per million tokens.
public struct ModelPrice: Decodable, Hashable, Sendable {
    public var model: String
    public var input: Double
    public var output: Double
    /// For tokens read from the provider's cache, where it prices them apart.
    public var cached: Double?

    public init(model: String, input: Double, output: Double, cached: Double? = nil) {
        self.model = model
        self.input = input
        self.output = output
        self.cached = cached
    }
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
