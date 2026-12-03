import Charts
import RtveliKit
import SwiftUI

/// Usage, from the drawer. Top to bottom: how today and the period stand, the limits (each
/// provider's plan windows and the budgets), spending day by day, who and where it went, and each
/// model with its price. The switch looks back a week, a month or a quarter; the limits keep their
/// own periods. The desktop app (`ui/usage.rs`) and the web client (`usageParts`) lay out the same
/// page; the phone only reads it: budgets and prices are set there.
struct UsageView: View {
    @Environment(WorkspaceStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State private var measure = UsageMeasure.tokens
    /// The day tapped in the chart; nil: today.
    @State private var day: Int?
    @State private var allAgents = false
    @State private var allChannels = false

    var body: some View {
        let usage = store.usage
        NavigationStack {
            ScrollView {
                if let usage {
                    VStack(alignment: .leading, spacing: 24) { parts(usage) }
                        .padding(16)
                        .frame(maxWidth: Theme.column)
                        .frame(maxWidth: .infinity)
                }
            }
            .overlay {
                if usage == nil {
                    if let error = store.usageError {
                        ContentUnavailableView {
                            Label(tr("Couldn't load usage"), systemImage: "exclamationmark.circle")
                        } description: {
                            Text(error)
                        } actions: {
                            Button(tr("Try again")) { Task { await store.loadUsage() } }
                                .buttonStyle(.bordered)
                                .accessibilityIdentifier("usage-retry")
                        }
                        .accessibilityIdentifier("usage-failed")
                    } else {
                        ProgressView(tr("Loading…")).accessibilityIdentifier("usage-loading")
                    }
                }
            }
            // The period's switch stays put while the page scrolls under it.
            .safeAreaInset(edge: .top, spacing: 0) { period }
            .task { await store.loadUsage() }
            .refreshable { await store.loadUsage() }
            // Another period has other days: the one tapped is no longer there.
            .onChange(of: usage?.days.count) { day = nil }
            .navigationTitle(tr("Usage"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button(tr("Done")) { dismiss() } }
            }
        }
    }

    /// 7, 30 or 90 days. What's shown stays until the new report is in.
    private var period: some View {
        Picker(tr("Period"), selection: Binding(get: { store.usageRange }, set: { store.showUsage(days: $0) })) {
            ForEach(UsageRange.allCases) { range in
                Text(range.words).tag(range).accessibilityIdentifier("usage-range-\(range.days)")
            }
        }
        .pickerStyle(.segmented)
        .frame(maxWidth: Theme.column)
        .padding(.horizontal, 16).padding(.vertical, 8)
        .frame(maxWidth: .infinity)
        .background(.bar)
        .accessibilityIdentifier("usage-range")
    }

    @ViewBuilder private func parts(_ usage: UsageReport) -> some View {
        let snapshot = store.snapshot
        if let error = store.usageError { failure(error) }
        if usage.spent {
            UsageTiles(usage: usage, top: usage.agentRows(in: snapshot).first, snapshot: snapshot, open: open)
        } else {
            nothingSpent(usage)
        }
        // Limits don't follow the period: each row says its own.
        UsageSection(title: tr("Limits")) {
            PlanWindows(snapshot: snapshot)
            Budgets(rows: usage.budgetRows(in: snapshot), snapshot: snapshot)
        }
        if usage.spent {
            UsageSection(title: tr("Over time")) {
                OverTime(usage: usage, measure: $measure, day: $day)
            }
            if !usage.agents.isEmpty {
                UsageSection(title: tr("By agent")) {
                    Shares(rows: usage.agentRows(in: snapshot), all: $allAgents, id: "usage-agents", snapshot: snapshot, open: open)
                }
                UsageSection(title: tr("By channel")) {
                    Shares(rows: usage.channelRows(in: snapshot), all: $allChannels, id: "usage-channels", snapshot: snapshot, open: open)
                }
            }
        }
        if usage.showsModels {
            UsageSection(title: tr("By model")) { Models(usage: usage) }
        }
    }

    /// Open a spender's chat, as Workflows opens a workflow's: the sheet goes, the chat shows.
    private func open(_ chat: ChannelID) {
        store.open(chat)
        dismiss()
    }

    /// The newest ask failed while a report shows: the report stays, with why over it.
    private func failure(_ error: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: "exclamationmark.circle").foregroundStyle(Theme.bad).accessibilityHidden(true)
            Text(error).font(Theme.text).frame(maxWidth: .infinity, alignment: .leading)
            Button(tr("Try again")) { Task { await store.loadUsage() } }
                .buttonStyle(.bordered).controlSize(.small)
                .accessibilityIdentifier("usage-retry")
        }
        .padding(12)
        .background(Theme.badBg, in: RoundedRectangle(cornerRadius: Theme.cardRadius))
        .accessibilityIdentifier("usage-error")
    }

    /// Nothing was spent in the period: said where the summary would be, with a longer look offered.
    private func nothingSpent(_ usage: UsageReport) -> some View {
        ContentUnavailableView {
            Label(usage.nothingSpentTitle, systemImage: "chart.bar.xaxis")
        } description: {
            Text(tr("What agents spend shows here, by day, agent, channel and model."))
        } actions: {
            if usage.canShowLonger {
                Button(tr("Show 90 days")) { store.showUsage(days: .quarter) }
                    .buttonStyle(.bordered)
                    .accessibilityIdentifier("usage-show-90")
            }
        }
        .accessibilityIdentifier("usage-empty")
    }
}

// The page's parts

/// A part of the page under its name.
private struct UsageSection<Content: View>: View {
    let title: String
    @ViewBuilder var content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(title).font(Theme.small.weight(.medium)).foregroundStyle(Theme.muted)
                .padding(.horizontal, 4)
                .accessibilityAddTraits(.isHeader)
            content
        }
    }
}

/// A list on a card: rows one under the other, a line between them.
private struct UsageCard<Content: View>: View {
    @ViewBuilder var content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 0) { content }
            .frame(maxWidth: .infinity, alignment: .leading)
            .boxed(Theme.cardRadius)
    }
}

/// The line between a card's rows.
private struct RowLine: View {
    var body: some View {
        Theme.border.frame(height: 1).accessibilityHidden(true)
    }
}

/// What a card says when it has no rows.
private struct CardNote: View {
    let words: String

    var body: some View {
        Text(words).font(Theme.small).foregroundStyle(Theme.muted)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(12)
    }
}

/// A small icon on a rounded square, where a row has no face of its own: a channel, the workspace,
/// an agent that's gone.
private struct IconTile: View {
    let symbol: String
    var size: CGFloat = 24

    var body: some View {
        RoundedRectangle(cornerRadius: (size * 0.3).rounded()).fill(Theme.selected)
            .frame(width: size, height: size)
            .overlay { Image(systemName: symbol).font(.system(size: size * 0.5)).foregroundStyle(Theme.muted) }
            .accessibilityHidden(true)
    }
}

extension LimitLevel {
    /// Blue while there's room, amber from 80%, red once reached: on this page only limits carry colour.
    var color: Color {
        switch self {
        case .fine: Theme.info
        case .near: Theme.warn
        case .reached: Theme.bad
        }
    }
}

// Summary

/// Today, the period, and who spent most: three across where each has room for 200 points (an
/// iPad), else one under the other (a phone).
private struct UsageTiles: View {
    let usage: UsageReport
    let top: ShareRow?
    let snapshot: Snapshot?
    let open: (ChannelID) -> Void

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(alignment: .top, spacing: 12) { tiles }.fixedSize(horizontal: false, vertical: true)
            VStack(spacing: 12) { tiles }
        }
    }

    @ViewBuilder private var tiles: some View {
        today
        total
        if let top { most(top) }
    }

    private var today: some View {
        let today = usage.today
        return Tile(caption: tr("Today")) {
            if today.tokens.isEmpty {
                Text(tr("Nothing yet")).font(Theme.title).foregroundStyle(Theme.muted)
            } else {
                Text(leadingLabel(today)).font(Theme.title).monospacedDigit()
                if today.money != nil { small(tokensLabel(today.tokens.total)) }
                faint(inOutLabel(today.tokens))
            }
        }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("usage-today")
    }

    private var total: some View {
        Tile(caption: usage.periodTitle) {
            Text(leadingLabel(usage.total)).font(Theme.title).monospacedDigit()
            if let tokens = usage.tokensLine { small(tokens) }
            // Never coloured: more isn't worse, nor fewer better.
            if let change = usage.changeLine { small(change) }
            faint(inOutLabel(usage.total.tokens))
        }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("usage-total")
    }

    /// Who spent most: pressing it opens that agent's chat, unless it's gone.
    @ViewBuilder private func most(_ top: ShareRow) -> some View {
        let tile = Tile(caption: tr("Spent most")) {
            HStack(spacing: 8) {
                ShareFace(row: top, channel: false, snapshot: snapshot, size: 22)
                Text(top.name).font(Theme.title).foregroundStyle(top.gone ? Theme.muted : Theme.ink).lineLimit(1)
            }
            small(trf("{percent}% of spending", ["percent": top.percent]))
            faint(top.spend)
        }
        .contentShape(Rectangle())
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(tr("Spent most") + ": " + top.label)
        if let chat = top.opens {
            Button { open(chat) } label: { tile }.buttonStyle(.plain).accessibilityIdentifier("usage-most")
        } else {
            tile.accessibilityIdentifier("usage-most")
        }
    }

    private func small(_ words: String) -> some View {
        Text(words).font(Theme.small).foregroundStyle(Theme.muted).monospacedDigit().fixedSize(horizontal: false, vertical: true)
    }

    private func faint(_ words: String) -> some View {
        Text(words).font(Theme.small).foregroundStyle(Theme.faint).monospacedDigit().fixedSize(horizontal: false, vertical: true)
    }
}

/// A summary tile: its caption, then the big line and the small ones.
private struct Tile<Content: View>: View {
    let caption: String
    @ViewBuilder var content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(caption).font(Theme.small.weight(.medium)).foregroundStyle(Theme.muted)
            content
        }
        .padding(16)
        .frame(minWidth: 200, idealWidth: 200, maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .boxed(Theme.cardRadius)
    }
}

// Limits

/// One limit, a plan's window or a budget: a face, what it is and where it stands, and under them
/// a meter the row's whole width, so every meter in the card shares both edges. The words say what
/// the colour says ("Limit reached"), and take the colour from 80%.
private struct LimitLine<Face: View, Under: View>: View {
    let title: String
    let sub: String
    let used: Double
    let level: LimitLevel
    var trailing: String?
    @ViewBuilder var face: Face
    @ViewBuilder var under: Under

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .top, spacing: 10) {
                face
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).font(Theme.text.weight(.medium))
                    Text(sub).font(Theme.small).monospacedDigit()
                        .foregroundStyle(level == .fine ? Theme.muted : level.color)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Spacer(minLength: 8)
                if let trailing {
                    Text(trailing).font(Theme.small).foregroundStyle(Theme.faint).multilineTextAlignment(.trailing)
                }
            }
            // The row is read as one line; the meter says nothing the words don't.
            .accessibilityElement(children: .combine)
            Meter(fraction: used, tint: level.color)
            under
        }
        .padding(12)
    }
}

/// Each provider's plan as its sessions last reported it: a row a window, account by account.
private struct PlanWindows: View {
    let snapshot: Snapshot?

    var body: some View {
        // "Resets in 12 min" counts down while the page is open.
        TimelineView(.everyMinute) { time in
            let rows = snapshot?.planRows(now: time.date) ?? []
            UsageCard {
                if rows.isEmpty { CardNote(words: tr("No provider has reported its plan's limits yet.")) }
                ForEach(Array(rows.enumerated()), id: \.element.id) { index, row in
                    if index > 0 { RowLine() }
                    LimitLine(title: row.title, sub: row.sub, used: row.used, level: row.level, trailing: row.resets) {
                        ProviderMark(kind: row.kind, size: 20)
                    } under: {
                        EmptyView()
                    }
                    .accessibilityIdentifier(row.id)
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("usage-plans")
        }
    }
}

/// The caps, each with what's spent against it and the agents waiting on it. Set and changed on
/// the desktop or the web; an owner can let a waiting agent through from here, as from its chat.
private struct Budgets: View {
    @Environment(WorkspaceStore.self) private var store
    let rows: [BudgetRow]
    let snapshot: Snapshot?

    var body: some View {
        UsageCard {
            if rows.isEmpty { CardNote(words: tr("No budgets: agents spend as they need.")) }
            ForEach(Array(rows.enumerated()), id: \.element.id) { index, row in
                if index > 0 { RowLine() }
                LimitLine(title: row.title, sub: row.sub, used: row.used, level: row.level) {
                    if let agent = row.agent {
                        agentFace(agent, in: snapshot, size: 20)
                    } else {
                        IconTile(symbol: "person.2", size: 20)
                    }
                } under: {
                    ForEach(row.held) { agent in held(agent) }
                }
                .accessibilityIdentifier(row.id)
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("budgets")
    }

    /// An agent waiting on the budget, and (owners) the way to let one turn through.
    private func held(_ agent: AgentState) -> some View {
        HStack(spacing: 8) {
            AgentFace(look: agent.face, size: 20)
            Text(waitingOnBudget(agent.name)).font(Theme.small).foregroundStyle(Theme.ink)
                .frame(maxWidth: .infinity, alignment: .leading)
            if snapshot?.isOwner == true {
                Button(tr("Continue once")) { Task { await store.run(.continueOnce(agent: agent.id)) } }
                    .buttonStyle(.bordered).controlSize(.small)
                    .accessibilityIdentifier("usage-continue-\(agent.id)")
            }
        }
        .padding(.leading, 8).padding(.trailing, 6).padding(.vertical, 6)
        .background(Theme.warnBg, in: RoundedRectangle(cornerRadius: Theme.rowRadius))
        .accessibilityIdentifier("usage-held-\(agent.id)")
    }
}

// Over time

/// A bar a day, oldest first, on a scale that ends on a round number; over it the day tapped
/// (today, until one is) in words.
private struct OverTime: View {
    let usage: UsageReport
    @Binding var measure: UsageMeasure
    @Binding var day: Int?

    var body: some View {
        // Cost only where the period has some.
        let shown = usage.hasCost ? measure : .tokens
        let index = day.flatMap { usage.days.indices.contains($0) ? $0 : nil } ?? usage.days.count - 1
        UsageCard {
            VStack(alignment: .leading, spacing: 12) {
                HStack(alignment: .top, spacing: 12) {
                    if usage.days.indices.contains(index) { readout(index, usage.days[index]) }
                    Spacer(minLength: 0)
                    if usage.hasCost {
                        Picker(tr("Over time"), selection: $measure) {
                            Text(tr("Tokens")).tag(UsageMeasure.tokens).accessibilityIdentifier("usage-measure-tokens")
                            Text(tr("Cost")).tag(UsageMeasure.cost).accessibilityIdentifier("usage-measure-cost")
                        }
                        .pickerStyle(.segmented)
                        .fixedSize()
                        .accessibilityIdentifier("usage-measure")
                    }
                }
                DayChart(usage: usage, measure: shown, day: $day)
                if usage.costLeavesSomeOut(in: shown) {
                    Text(tr("Cost counts priced models only.")).font(Theme.small).foregroundStyle(Theme.faint)
                        .accessibilityIdentifier("usage-cost-note")
                }
            }
            .padding(16)
        }
    }

    /// The day in words: its date, what it spent, and what went in and out. Three lines whatever
    /// the day, so the chart under them doesn't jump.
    private func readout(_ index: Int, _ day: DaySpend) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(usage.dayName(index)).font(Theme.small.weight(.medium))
            Text(usageLabel(day.spend)).font(Theme.small).foregroundStyle(Theme.muted)
            Text(day.spend.tokens.isEmpty ? " " : inOutLabel(day.spend.tokens)).font(Theme.small).foregroundStyle(Theme.faint)
        }
        .monospacedDigit()
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("usage-day-readout")
    }
}

/// The bars. A day nothing was spent on has no bar; a tap on a day's column says it in the
/// readout, and a tap on it again goes back to today.
private struct DayChart: View {
    let usage: UsageReport
    let measure: UsageMeasure
    @Binding var day: Int?

    /// How tall the plot is.
    private static let plot: CGFloat = 120

    var body: some View {
        let ceiling = usage.ceiling(in: measure)
        let ticks = usage.ticks()
        let last = usage.days.count - 1
        let week = usage.days.count <= 7
        let unit = measure == .cost ? tr("Cost") : tr("Tokens")
        Chart {
            if let day, usage.days.indices.contains(day) {
                RectangleMark(x: .value(tr("Day"), String(day)), yStart: .value(unit, 0), yEnd: .value(unit, ceiling))
                    .foregroundStyle(Theme.track)
                    .accessibilityHidden(true)
            }
            ForEach(Array(usage.days.enumerated()), id: \.offset) { index, spent in
                let amount = usage.amount(spent, in: measure)
                if amount > 0 {
                    // At least two points tall, so a small day still shows.
                    BarMark(
                        x: .value(tr("Day"), String(index)), y: .value(unit, max(amount, ceiling * 2 / Self.plot)),
                        width: .ratio(usage.days.count > 60 ? 0.7 : 0.8)
                    )
                    .foregroundStyle(Theme.info)
                    .clipShape(UnevenRoundedRectangle(topLeadingRadius: 2, topTrailingRadius: 2))
                    .accessibilityLabel(usage.dayName(index))
                    .accessibilityValue(usageLabel(spent.spend))
                }
            }
        }
        // Every day has its place, the empty ones too.
        .chartXScale(domain: usage.days.indices.map { String($0) })
        .chartYScale(domain: 0...ceiling)
        .chartYAxis {
            AxisMarks(position: .leading, values: [0, ceiling / 2, ceiling]) { value in
                AxisGridLine().foregroundStyle(Theme.border)
                AxisValueLabel {
                    if let amount = value.as(Double.self) {
                        Text(scaleLabel(amount, in: measure)).font(Theme.small).foregroundStyle(Theme.faint)
                    }
                }
            }
        }
        .chartXAxis {
            AxisMarks(values: ticks.map { String($0.day) }) { value in
                if let id = value.as(String.self), let tick = ticks.first(where: { String($0.day) == id }) {
                    // "Today" ends at the plot's edge, and stays when a date beside it has no room.
                    let today = tick.day == last
                    AxisValueLabel(
                        anchor: today && !week ? .topTrailing : .top,
                        collisionResolution: .greedy(priority: today ? 1 : 0, minimumSpacing: 6)
                    ) {
                        Text(tick.label).font(Theme.small).foregroundStyle(Theme.faint)
                    }
                }
            }
        }
        .chartOverlay { proxy in
            GeometryReader { box in
                Color.clear.contentShape(Rectangle())
                    .onTapGesture { place in
                        guard let frame = proxy.plotFrame.map({ box[$0] }),
                            let id: String = proxy.value(atX: place.x - frame.minX), let index = Int(id)
                        else { return }
                        day = day == index ? nil : index
                    }
                    .accessibilityHidden(true)
            }
        }
        .frame(height: Self.plot + 24)
        .accessibilityLabel(usage.chartSummary)
        .accessibilityIdentifier("usage-days")
    }
}

// By agent, by channel

/// Who spent what part of the period's tokens, most first. Past six, the top five and a row that
/// shows the rest. A row opens the agent's chat or the channel.
private struct Shares: View {
    let rows: [ShareRow]
    @Binding var all: Bool
    /// `usage-agents` or `usage-channels`.
    let id: String
    let snapshot: Snapshot?
    let open: (ChannelID) -> Void

    var body: some View {
        let shown = sharesShown(of: rows.count, all: all)
        UsageCard {
            if rows.isEmpty { CardNote(words: tr("Nothing yet")) }
            ForEach(Array(rows.prefix(shown).enumerated()), id: \.element.id) { index, row in
                if index > 0 { RowLine() }
                if let chat = row.opens {
                    Button { open(chat) } label: { line(row) }.buttonStyle(.plain).accessibilityIdentifier(row.id)
                } else {
                    line(row).accessibilityIdentifier(row.id)
                }
            }
            if let words = sharesToggle(of: rows.count, all: all) {
                RowLine()
                Button { all.toggle() } label: {
                    Text(words).font(Theme.small.weight(.medium)).foregroundStyle(Theme.muted)
                        .padding(.horizontal, 12)
                        .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("\(id)-all")
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier(id)
    }

    /// A face, the name with its percent, the spend, and the share as a bar the row's width, so
    /// the bars of a list compare. Neutral on purpose: only the limits carry colour.
    private func line(_ row: ShareRow) -> some View {
        HStack(alignment: .top, spacing: 10) {
            ShareFace(row: row, channel: id == "usage-channels", snapshot: snapshot, size: 24)
            VStack(alignment: .leading, spacing: 4) {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text(row.name).font(Theme.text).foregroundStyle(row.gone ? Theme.muted : Theme.ink).lineLimit(1)
                    Spacer(minLength: 4)
                    Text(row.percent + "%").font(Theme.small).monospacedDigit().fixedSize()
                }
                Text(row.spend).font(Theme.small).foregroundStyle(Theme.muted).monospacedDigit()
                Meter(fraction: row.share, tint: Theme.faint)
            }
        }
        .padding(.horizontal, 12).padding(.vertical, 10)
        .frame(minHeight: 44)
        .contentShape(Rectangle())
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(row.label)
    }
}

/// A row's face: the agent's avatar, a "#" tile for a channel, a plain tile for an agent that's gone.
private struct ShareFace: View {
    let row: ShareRow
    let channel: Bool
    let snapshot: Snapshot?
    let size: CGFloat

    var body: some View {
        if let agent = row.agent {
            agentFace(agent, in: snapshot, size: size)
        } else {
            IconTile(symbol: channel ? "number" : "person.slash", size: size)
        }
    }
}

// By model

/// Each model with its price and what it spent, money first. The phone sets no prices: the line
/// over the list says who can.
private struct Models: View {
    let usage: UsageReport

    var body: some View {
        let rows = usage.modelRows
        // Quiet: having no price is how it is for everyone on a plan, not a fault.
        if let hint = usage.unpricedHint {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Image(systemName: "info.circle").accessibilityHidden(true)
                Text(hint).fixedSize(horizontal: false, vertical: true)
            }
            .font(Theme.small).foregroundStyle(Theme.muted)
            .padding(.horizontal, 4)
            .accessibilityIdentifier("usage-unpriced-hint")
        }
        UsageCard {
            if rows.isEmpty { CardNote(words: tr("No models used yet.")) }
            ForEach(Array(rows.enumerated()), id: \.element.id) { index, row in
                if index > 0 { RowLine() }
                HStack(alignment: .top, spacing: 12) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(row.model).font(Theme.mono).lineLimit(1).truncationMode(.middle)
                        Text(row.under).font(Theme.small).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true)
                    }
                    Spacer(minLength: 8)
                    if let lead = row.lead {
                        VStack(alignment: .trailing, spacing: 2) {
                            // Money leads where there is some; tokens alone are said quietly.
                            if let tokens = row.tokens {
                                Text(lead).font(Theme.text.weight(.medium))
                                Text(tokens).font(Theme.small).foregroundStyle(Theme.muted)
                            } else {
                                Text(lead).font(Theme.small).foregroundStyle(Theme.muted)
                            }
                        }
                        .monospacedDigit()
                        .fixedSize()
                    }
                }
                .padding(12)
                .frame(minHeight: 44)
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier(row.id)
            }
        }
    }
}
