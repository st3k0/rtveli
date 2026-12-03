import Foundation

// The Usage page's sums and words, as the desktop app (`ui/spend.rs`, `ui/usage.rs`) and the web
// client (`niceCeiling` … `usageParts` in `app.js`) say them, by the same keys: change the three
// together.

extension UsageRange {
    /// The period's switch: "7 days", "30 days", "90 days".
    public var words: String {
        switch self {
        case .week: tr("7 days")
        case .month: tr("30 days")
        case .quarter: tr("90 days")
        }
    }
}

// Numbers

/// "12.4k tokens", "1 token".
public func tokensLabel(_ n: UInt64) -> String {
    trn(Int(clamping: n), "{n} token", "{n} tokens", ["n": countLabel(n)])
}

extension Spend {
    /// What it cost, where Usage leads with money: only a cost above zero. Turns on a model that
    /// runs free (Ollama) are recorded as costing nothing, and "$0" in front of a team that is
    /// otherwise on plans says less than its tokens do.
    public var money: UInt64? { costMicros.flatMap { $0 > 0 ? $0 : nil } }
}

/// What was spent, on Usage: money first where it cost some ("$4.78 · 2.6M tokens"), tokens alone
/// where it didn't ("6.3M tokens"). A turn's label in a chat (`spendLabel`) keeps its tokens first.
public func usageLabel(_ spend: Spend) -> String {
    let tokens = tokensLabel(spend.tokens.total)
    return spend.money.map { "\(dollars($0)) · \(tokens)" } ?? tokens
}

/// A spend's leading number: its money where it cost some, else its tokens.
public func leadingLabel(_ spend: Spend) -> String {
    spend.money.map { dollars($0) } ?? tokensLabel(spend.tokens.total)
}

/// "205k in · 26k out · 130k cached"; the cached part is left out when nothing was.
public func inOutLabel(_ tokens: Spend.Tokens) -> String {
    let vars = ["in": countLabel(tokens.input), "out": countLabel(tokens.output), "cached": countLabel(tokens.cached)]
    return tokens.cached == 0 ? trf("{in} in · {out} out", vars) : trf("{in} in · {out} out · {cached} cached", vars)
}

/// `part` of `whole`, 0 to 1 (0 of nothing).
public func share(_ part: UInt64, of whole: UInt64) -> Double {
    whole == 0 ? 0 : min(max(Double(part) / Double(whole), 0), 1)
}

/// A number to the nearest whole, a half going up, as the web client's `Math.round` has it.
func wholeLabel(_ number: Double) -> String {
    number.isFinite ? String(Int(min(max(number, 0), 1e15).rounded(.toNearestOrAwayFromZero))) : "0"
}

/// A share as a whole percent: "71", "13" for an eighth, and "<1" for a part too small to round
/// up to one.
public func percentLabel(_ part: UInt64, of all: UInt64) -> String {
    let percent = share(part, of: all) * 100
    return part > 0 && all > 0 && percent < 1 ? "<1" : wholeLabel(percent)
}

/// The first of 1, 1.5, 2, 2.5, 3, 4, 5, 6 and 8 times a power of ten that `most` fits under:
/// where a chart's scale ends, so its lines sit on numbers that read well ("2.6M" has "3M" over
/// it, with "1.5M" halfway) and the tallest bar fills most of the plot. 1 for nothing.
public func niceCeiling(_ most: Double) -> Double {
    guard most.isFinite, most > 0 else { return 1 }
    let power = pow(10, log10(most).rounded(.down))
    // A hair of slack, so a number that is a step isn't pushed to the next by rounding.
    for step in [1, 1.5, 2, 2.5, 3, 4, 5, 6, 8] where most <= step * power * (1 + 1e-9) {
        return step * power
    }
    return 10 * power
}

/// A number of tokens on a chart's scale, half steps kept: "0", "500", "250k", "1.25M".
public func scaleTokens(_ n: Double) -> String {
    let n = max(n, 0)
    // Two places, without the zeros they'd trail: 1.25, 2.5, 3.
    func short(_ amount: Double) -> String {
        var text = String(format: "%.2f", amount)
        while text.hasSuffix("0") { text.removeLast() }
        if text.hasSuffix(".") { text.removeLast() }
        return text
    }
    return n >= 1_000_000 ? short(n / 1_000_000) + "M" : n >= 1000 ? short(n / 1000) + "k" : short(n)
}

/// Money on a chart's scale, from millionths of a dollar: "$0", "$4", "$2.50", "$0.50",
/// "$0.00125". Cents at least, and as many more places as the amount needs (a millionth of a
/// dollar at the smallest), as the other clients write it.
public func scaleDollars(_ micros: Double) -> String {
    let dollars = max(micros, 0) / 1_000_000
    if dollars == dollars.rounded() { return "$" + String(format: "%.0f", dollars) }
    var exact = String(format: "%.6f", dollars)
    while exact.hasSuffix("0") { exact.removeLast() }
    let places = max(exact.split(separator: ".", omittingEmptySubsequences: false).dropFirst().first?.count ?? 0, 2)
    return "$" + String(format: "%.\(places)f", dollars)
}

// The summary

extension UsageReport {
    /// How many days it covers, as its words say it: what the server sent, whatever was asked.
    var n: String { String(days.count) }

    /// Whether anything was spent in the period. When nothing was, the page says so where the
    /// summary, the chart and the shares would be.
    public var spent: Bool { !total.tokens.isEmpty && !days.isEmpty }

    /// What today spent: the last day.
    public var today: Spend { days.last?.spend ?? Spend(tokens: Spend.Tokens(), costMicros: nil) }

    /// "Last 30 days"
    public var periodTitle: String { trf("Last {n} days", ["n": n]) }

    /// The period's tokens, under its money: "7.7M tokens", or "7.7M tokens · 5.4M with no price"
    /// when some of them have no cost. Nil when the tokens lead, with no money over them.
    public var tokensLine: String? {
        guard total.money != nil else { return nil }
        let tokens = tokensLabel(total.tokens.total)
        if unpriced.isEmpty { return tokens }
        return trf("{tokens} · {unpriced} with no price", ["tokens": tokens, "unpriced": countLabel(unpriced.total)])
    }

    /// The period against the equally long one before it, in tokens (the one measure every turn
    /// has), always a sentence. Nil when the server didn't say what came before.
    public var changeLine: String? {
        guard let previous else { return nil }
        let (now, before) = (total.tokens.total, previous.tokens.total)
        if before == 0 { return trf("Nothing spent in the {n} days before.", ["n": n]) }
        let apart = Double(now > before ? now - before : before - now)
        // Within a hundredth of what came before.
        if apart * 100 <= Double(before) { return trf("About the same as the {n} days before", ["n": n]) }
        let vars = ["percent": wholeLabel(apart / Double(before) * 100), "n": n]
        return now > before
            ? trf("{percent}% more tokens than the {n} days before", vars)
            : trf("{percent}% fewer tokens than the {n} days before", vars)
    }

    /// "70% of spending": a part of the period's tokens.
    public func ofSpending(_ spend: Spend) -> String {
        trf("{percent}% of spending", ["percent": percentLabel(spend.tokens.total, of: total.tokens.total)])
    }

    /// "Nothing spent in the last 7 days."
    public var nothingSpentTitle: String { trf("Nothing spent in the last {n} days.", ["n": n]) }

    /// Whether a longer look can be offered where nothing was spent.
    public var canShowLonger: Bool { days.count < UsageRange.quarter.days }
}

// Limits

/// How near a limit is, as its colour says it: blue below 80%, amber from there, red once reached.
public enum LimitLevel: Equatable, Sendable {
    case fine
    case near
    case reached

    /// `used` from 0 to 1, judged on the number the words show where they show one. `reached`
    /// wins, whatever `used` is.
    public init(used: Double, reached: Bool) {
        self = reached ? .reached : used >= 0.8 ? .near : .fine
    }
}

extension UsageWindow {
    /// The percent used, whole, and never below nothing.
    var usedWhole: Int { usedPercent.isFinite ? Int(min(max(usedPercent, 0), 1000).rounded()) : 0 }

    public var isReached: Bool { usedWhole >= 100 }

    /// "84% used", or "Limit reached" at 100%.
    public var usedText: String {
        isReached ? tr("Limit reached") : trf("{percent}% used", ["percent": String(usedWhole)])
    }

    /// When the window starts again: in minutes under an hour (1 to 59), in hours under a day
    /// (1 to 23), then the date and time (a weekly window's weekday alone could be next week's).
    /// Nil when the provider doesn't say, or once it's past.
    public func resetsText(now: Date = .now) -> String? {
        guard let resetsAt else { return nil }
        let left = Double(resetsAt) - now.timeIntervalSince1970 * 1000
        let (minute, hour) = (60_000.0, 3_600_000.0)
        if left <= 0 { return nil }
        if left < hour { return trf("Resets in {n} min", ["n": String(Int(min(max((left / minute).rounded(), 1), 59)))]) }
        if left < 24 * hour { return trf("Resets in {n} h", ["n": String(Int(min(max((left / hour).rounded(), 1), 23)))]) }
        return trf("Resets {time}", ["time": Clock.dayAndTime(resetsAt)])
    }
}

extension Clock {
    /// "Thu 12 Nov, 09:00", in the phone's own order and clock: a time on a day that may be weeks off.
    public static func dayAndTime(_ at: Timestamp) -> String {
        Date(timestamp: at).formatted(Date.FormatStyle().weekday(.abbreviated).day().month(.abbreviated).hour().minute().locale(locale))
    }
}

/// One of a provider's plan windows, as a row under Limits.
public struct PlanRow: Identifiable, Equatable, Sendable {
    /// `usage-plan-{kind}`, with the account's id after it for an added account, and the window's
    /// place when that is already taken: the same as the other clients' keys.
    public var id: String
    /// The provider's id, for its mark.
    public var kind: String
    /// The provider's name.
    public var title: String
    /// The account's name (only where the provider has more than one), the window as the provider
    /// names it, and how much is used: "Work · 5-hour · 84% used".
    public var sub: String
    /// How full, 0 to 1.
    public var used: Double
    public var level: LimitLevel
    /// "Resets in 2 h"
    public var resets: String?
}

extension Snapshot {
    /// Each provider's plan as its sessions last reported it: a row a window, on each account that
    /// reported some. They don't follow the Usage page's period, so each says its own.
    public func planRows(now: Date = .now) -> [PlanRow] {
        let reported = planUsage.filter { !$0.windows.isEmpty }
        var taken = Set<String>()
        var rows: [PlanRow] = []
        for usage in reported {
            let added = accounts(of: usage.kind)
            // An account is named only where there's more than one to tell apart: the provider's
            // own sign-in and any added to it.
            let several = !added.isEmpty || reported.filter { $0.kind == usage.kind }.count > 1
            let account: String? =
                !several ? nil : usage.account.map { id in added.first { $0.account.id == id }?.account.name } ?? ownSignInName
            let base = usage.account.map { "usage-plan-\(usage.kind)-\($0)" } ?? "usage-plan-\(usage.kind)"
            for (index, window) in usage.windows.enumerated() {
                // A second window on the same account takes its place in the list, to tell them apart.
                let id = taken.contains(base) ? "\(base)-\(index)" : base
                taken.insert(id)
                rows.append(
                    PlanRow(
                        id: id, kind: usage.kind, title: providerName(usage.kind),
                        sub: [account, window.label, window.usedText].compactMap { $0 }.joined(separator: " · "),
                        used: window.usedPercent.isFinite ? min(max(window.usedPercent / 100, 0), 1) : 0,
                        // One rounded number says where the window stands, in words and in colour alike.
                        level: LimitLevel(used: Double(window.usedWhole) / 100, reached: window.isReached),
                        resets: window.resetsText(now: now)))
            }
        }
        return rows
    }
}

/// A budget as a row under Limits, with the agents whose work waits on it.
public struct BudgetRow: Identifiable, Equatable, Sendable {
    /// `budget-workspace`, or `budget-{agent id}`.
    public var id: String
    /// Whose: nil for the workspace's.
    public var agent: AgentID?
    /// The agent's name, or "The workspace".
    public var title: String
    /// "$2.17 of $20.00 this month", "500k tokens of 500k tokens today · Limit reached".
    public var sub: String
    /// How full, 0 to 1.
    public var used: Double
    public var level: LimitLevel
    /// The agents waiting on this budget.
    public var held: [AgentState]
}

extension UsageReport {
    /// The budgets, the workspace's first: each with what's spent against it (an agent's today,
    /// the workspace's this month) and who waits on it. An agent waits on its own budget when that
    /// one is reached, else on the workspace's; and on its own all the same when the workspace has
    /// none, so one that's held is always under a budget (the report can be from before its cap
    /// was crossed).
    public func budgetRows(in snapshot: Snapshot?) -> [BudgetRow] {
        let workspace = budgets.contains { $0.agent == nil }
        let onOwn = { (agent: AgentID) in !workspace || budgets.contains { $0.agent == agent && $0.limit.reached($0.spent) } }
        let waiting = snapshot?.agents.filter { $0.held != nil } ?? []
        return budgets.map { budget in
            let reached = budget.limit.reached(budget.spent)
            let used = budget.limit.fraction(of: budget.spent)
            let title =
                budget.agent.map { snapshot?.agent($0)?.name ?? budget.name ?? tr("An agent") } ?? tr("The workspace")
            return BudgetRow(
                id: "budget-" + (budget.agent.map { String($0) } ?? "workspace"), agent: budget.agent, title: title,
                sub: reached ? "\(budget.text) · \(tr("Limit reached"))" : budget.text, used: reached ? 1 : used,
                level: LimitLevel(used: used, reached: reached),
                held: budget.agent.map { own in waiting.filter { $0.id == own && onOwn(own) } }
                    ?? waiting.filter { !onOwn($0.id) })
        }
    }
}

/// "Rusa is waiting on this budget."
public func waitingOnBudget(_ name: String) -> String {
    trf("{name} is waiting on this budget.", ["name": name])
}

// Over time

/// A day on the calendar as the server names it ("2026-11-08"): the workspace's, with no time and
/// no time zone. It's worded as that day wherever the phone is, never through the phone's own zone,
/// which could make it the day before.
public struct CivilDate: Hashable, Sendable {
    public var year: Int
    public var month: Int
    public var day: Int

    /// Nil for anything but a real day written `yyyy-mm-dd`: an older server sends no date.
    public init?(_ text: String) {
        let parts = text.split(separator: "-", omittingEmptySubsequences: false)
        guard parts.count == 3, parts[0].count == 4, parts[1].count == 2, parts[2].count == 2,
            parts.allSatisfy({ $0.allSatisfy { $0.isASCII && $0.isNumber } }),
            let year = Int(parts[0]), let month = Int(parts[1]), let day = Int(parts[2])
        else { return nil }
        (self.year, self.month, self.day) = (year, month, day)
        // The 31st of February isn't a day.
        guard let date else { return nil }
        let real = Self.calendar.dateComponents([.year, .month, .day], from: date)
        guard real.year == year, real.month == month, real.day == day else { return nil }
    }

    private static let utc = TimeZone.gmt
    private static let calendar: Calendar = {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = utc
        return calendar
    }()

    /// Noon of the day in UTC, to be worded in UTC too (`style`).
    private var date: Date? {
        Self.calendar.date(from: DateComponents(year: year, month: month, day: day, hour: 12))
    }

    private func style(_ locale: Locale?) -> Date.FormatStyle {
        Date.FormatStyle(locale: locale ?? Clock.locale, calendar: Self.calendar, timeZone: Self.utc)
    }

    /// "Sun"
    public func weekday(locale: Locale? = nil) -> String {
        date?.formatted(style(locale).weekday(.abbreviated)) ?? ""
    }

    /// "8 Nov", in the language's own order.
    public func dayMonth(locale: Locale? = nil) -> String {
        date?.formatted(style(locale).day().month(.abbreviated)) ?? ""
    }

    /// "Sun 8 Nov", as a day's line in a chat reads.
    public func weekdayDayMonth(locale: Locale? = nil) -> String {
        date?.formatted(style(locale).weekday(.abbreviated).day().month(.abbreviated)) ?? ""
    }
}

/// What the chart's bars measure.
public enum UsageMeasure: Hashable, Sendable {
    case tokens
    case cost
}

/// The days with a label under the chart, oldest first: each day of a week, every 7th back from
/// today in a month, every 14th beyond. Today is always the last.
public func usageTicks(days: Int) -> [Int] {
    guard days > 0 else { return [] }
    let step = days <= 7 ? 1 : days <= 31 ? 7 : 14
    return stride(from: days - 1, through: 0, by: -step).reversed()
}

/// A label under the chart: which day it's under, and what it says.
public struct UsageTick: Equatable, Sendable {
    public var day: Int
    public var label: String
}

extension UsageReport {
    /// Whether the period has any cost: the chart offers Cost beside Tokens then.
    public var hasCost: Bool { total.money != nil }

    /// What a day comes to on the chart: its tokens, or its cost in millionths of a dollar.
    public func amount(_ day: DaySpend, in measure: UsageMeasure) -> Double {
        measure == .cost ? Double(day.spend.costMicros ?? 0) : Double(day.spend.tokens.total)
    }

    /// Where the chart's scale ends: a round number over the largest day.
    public func ceiling(in measure: UsageMeasure) -> Double {
        niceCeiling(days.map { amount($0, in: measure) }.max() ?? 0)
    }

    /// A day as the chart names it: "Mon 9 Nov" (today too), or the server's own label when it
    /// sent no date.
    public func dayName(_ index: Int, locale: Locale? = nil) -> String {
        guard days.indices.contains(index) else { return "" }
        return CivilDate(days[index].date)?.weekdayDayMonth(locale: locale) ?? days[index].day
    }

    /// The labels under the chart: a weekday for each day of a week, a date every 7th or 14th
    /// day back from today beyond, and "Today" last. An older server names its days but doesn't
    /// date them: its first day as it names it, and today.
    public func ticks(locale: Locale? = nil) -> [UsageTick] {
        let last = days.count - 1
        let dates = days.map { CivilDate($0.date) }
        guard !dates.contains(nil) else {
            return (last > 0 ? [UsageTick(day: 0, label: days[0].day)] : []) + (last >= 0 ? [UsageTick(day: last, label: tr("Today"))] : [])
        }
        return usageTicks(days: days.count).map { index in
            let date = dates[index]
            let label = index == last ? tr("Today") : days.count <= 7 ? date?.weekday(locale: locale) : date?.dayMonth(locale: locale)
            return UsageTick(day: index, label: label ?? "")
        }
    }

    /// "Spending by day, last 30 days": what the chart is, for someone who can't see it.
    public var chartSummary: String { trf("Spending by day, last {n} days", ["n": n]) }

    /// Whether the chart in Cost leaves some of the period out: the turns on models with no price.
    public func costLeavesSomeOut(in measure: UsageMeasure) -> Bool { measure == .cost && !unpriced.isEmpty }
}

/// A number on the chart's scale: "1.5M", or "$2.50" in Cost.
public func scaleLabel(_ amount: Double, in measure: UsageMeasure) -> String {
    measure == .cost ? scaleDollars(amount) : scaleTokens(amount)
}

// By agent, by channel

/// One agent's or channel's part of the period, as a row.
public struct ShareRow: Identifiable, Equatable, Sendable {
    /// `usage-agent-{id}` or `usage-channel-{id}`; one that's gone has its place in the list.
    public var id: String
    /// The agent whose part it is, for its face; nil for a channel, or an agent that's gone.
    public var agent: AgentID?
    /// Its name, or "A deleted agent", "A deleted channel".
    public var name: String
    /// Whether it was deleted: said quietly, and not pressable.
    public var gone: Bool
    /// "70", "<1"
    public var percent: String
    /// Its part of the period's tokens, 0 to 1.
    public var share: Double
    /// "$4.11 · 2.3M tokens"
    public var spend: String
    /// The chat a press opens: the agent's own, or the channel. Nil when there's none to open.
    public var opens: ChannelID?

    /// "Rusa, 70% of spending, 5.4M tokens": the whole row, read out.
    public var label: String { "\(name), \(trf("{percent}% of spending", ["percent": percent])), \(spend)" }
}

extension UsageReport {
    /// Who spent what part of the period's tokens, most first.
    public func agentRows(in snapshot: Snapshot?) -> [ShareRow] {
        rows(agents, prefix: "usage-agent", gone: mark("A deleted agent")) { id in (id, snapshot?.agent(id)?.directChannel) }
    }

    /// Where it was spent, most first.
    public func channelRows(in snapshot: Snapshot?) -> [ShareRow] {
        rows(channels, prefix: "usage-channel", gone: mark("A deleted channel")) { id in (nil, snapshot?.channel(id)?.id) }
    }

    private func rows(_ shares: [Share], prefix: String, gone: String, find: (Int64) -> (AgentID?, ChannelID?)) -> [ShareRow] {
        let whole = total.tokens.total
        return shares.enumerated().map { index, part in
            let found = part.id.map(find)
            let tokens = part.spend.tokens.total
            return ShareRow(
                id: part.id.map { "\(prefix)-\($0)" } ?? "\(prefix)-gone-\(index)", agent: found?.0,
                name: part.id == nil ? tr(gone) : part.name, gone: part.id == nil, percent: percentLabel(tokens, of: whole),
                share: share(tokens, of: whole), spend: usageLabel(part.spend), opens: found?.1)
        }
    }
}

/// How many rows of a list of shares show: all of them up to six; past that the top five, until
/// "Show all" is pressed.
public func sharesShown(of count: Int, all: Bool) -> Int {
    count > 6 && !all ? 5 : count
}

/// What the row under a long list says: "Show all 9", or "Show fewer" once they all show. Nil for
/// a list short enough to show whole.
public func sharesToggle(of count: Int, all: Bool) -> String? {
    count > 6 ? (all ? tr("Show fewer") : trf("Show all {n}", ["n": String(count)])) : nil
}

// By model

/// A model as a row: what it's priced at, and what it spent.
public struct ModelRow: Identifiable, Equatable, Sendable {
    /// `usage-model-{model}`, a `/` in its name written `-`, with its provider in front where the
    /// same model is listed under more than one: a row is a model on a provider.
    public var id: String
    public var model: String
    /// "Codex · $1.25 in · $10 out, per M tokens", "Claude Code · no price".
    public var under: String
    /// What leads on the right: its money where it's priced, else its tokens. Nil for a model
    /// nobody used in the period.
    public var lead: String?
    /// Its tokens, under its money. Nil when the tokens lead.
    public var tokens: String?
}

extension ModelPrice {
    /// "$3 in · $15 out · $0.3 cached, per M tokens".
    public var label: String {
        func money(_ n: Double) -> String { n == n.rounded() ? "$" + String(format: "%.0f", n) : "$\(n)" }
        let vars = ["input": money(input), "output": money(output), "cached": cached.map(money) ?? ""]
        return cached == nil
            ? trf("{input} in · {output} out, per M tokens", vars)
            : trf("{input} in · {output} out · {cached} cached, per M tokens", vars)
    }
}

extension UsageReport {
    /// Each model used, with its price; then the models that have a price but that nobody used in
    /// the period, which still list.
    public var modelRows: [ModelRow] {
        let unused = prices.filter { price in !models.contains { $0.model == price.model } }
        var all: [(model: String, provider: String, spend: Spend?, price: ModelPrice?)] = models.map { ($0.model, $0.provider, $0.spend, $0.price) }
        all += unused.map { ($0.model, "", nil, $0) }
        return all.map { model, provider, spend, price in
            let under: String =
                switch (price, provider.isEmpty) {
                case (let price?, true): price.label
                case (let price?, false): "\(providerName(provider)) · \(price.label)"
                case (nil, false): trf("{provider} · no price", ["provider": providerName(provider)])
                case (nil, true): tr("No price")
                }
            let used = spend.flatMap { $0.tokens.isEmpty ? nil : $0 }
            let slug = model.replacingOccurrences(of: "/", with: "-")
            let shared = all.filter { $0.model == model }.count > 1
            return ModelRow(
                id: "usage-model-" + (shared ? "\(provider)-\(slug)" : slug), model: model, under: under,
                lead: used.map(leadingLabel), tokens: used.flatMap { $0.money == nil ? nil : tokensLabel($0.tokens.total) })
        }
    }

    /// "5.4M tokens in this period are on models with no price. An owner can set prices.": quiet,
    /// since having no price is how it is for everyone on a plan. Nil when every turn has a cost.
    /// The phone sets no prices, so it says who can to everyone.
    public var unpricedHint: String? {
        guard !unpriced.isEmpty else { return nil }
        let words = trf("{tokens} in this period are on models with no price.", ["tokens": tokensLabel(unpriced.total)])
        return "\(words) \(tr("An owner can set prices."))"
    }

    /// Whether By model has anything to show.
    public var showsModels: Bool { spent || !prices.isEmpty || !models.isEmpty }
}
