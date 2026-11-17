import Charts
import RtveliKit
import SwiftUI

/// What the last thirty days cost: the total, day by day, the budgets, and who spent it.
struct UsageView: View {
    @Environment(WorkspaceStore.self) private var store
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let usage = store.usage
        NavigationStack {
            List {
                if let usage, usage.total.tokens.total > 0 {
                    Section(tr("Last 30 days")) {
                        VStack(alignment: .leading, spacing: 14) {
                            Text(spendLabel(usage.total)).font(Theme.title).monospacedDigit()
                            DayBars(days: usage.days)
                        }
                        .padding(.vertical, 6)
                    }
                    if !usage.budgets.isEmpty {
                        Section(tr("Budgets")) {
                            ForEach(Array(usage.budgets.enumerated()), id: \.offset) { BudgetRow(budget: $0.element) }
                        }
                    }
                    shares(tr("By agent"), usage.agents)
                    shares(tr("By channel"), usage.channels)
                }
            }
            .overlay {
                if usage == nil {
                    ProgressView()
                } else if usage?.total.tokens.total == 0 {
                    ContentUnavailableView(tr("Nothing spent in the last 30 days."), systemImage: "chart.bar.xaxis")
                }
            }
            .task { await store.loadUsage() }
            .refreshable { await store.loadUsage() }
            .navigationTitle(tr("Usage"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button(tr("Done")) { dismiss() } }
            }
        }
    }

    @ViewBuilder private func shares(_ title: String, _ shares: [Share]) -> some View {
        if !shares.isEmpty {
            Section(title) {
                ForEach(Array(shares.enumerated()), id: \.offset) { share in
                    LabeledContent(share.element.name) { Text(spendLabel(share.element.spend)).monospacedDigit() }
                        .font(Theme.text)
                }
            }
        }
    }
}

/// A bar a day, by tokens: the shape of the month, with its first and last day named.
private struct DayBars: View {
    let days: [DaySpend]

    var body: some View {
        VStack(spacing: 4) {
            Chart(Array(days.enumerated()), id: \.offset) { day in
                BarMark(x: .value(tr("Day"), day.offset), y: .value(tr("Tokens"), Int(clamping: day.element.spend.tokens.total)))
                    .foregroundStyle(Color.accentColor)
                    .cornerRadius(2)
            }
            .chartXAxis(.hidden)
            .chartYAxis {
                AxisMarks(position: .trailing, values: .automatic(desiredCount: 3)) { value in
                    AxisGridLine()
                    AxisValueLabel {
                        if let tokens = value.as(Int.self) { Text(countLabel(UInt64(max(tokens, 0)))) }
                    }
                }
            }
            .frame(height: 120)
            HStack {
                Text(days.first?.day ?? "")
                Spacer()
                Text(days.count > 1 ? days.last?.day ?? "" : "")
            }
            .font(Theme.small).foregroundStyle(.secondary)
        }
    }
}

/// A budget: whose it is, how far along, and in words. Red once it's reached and turns wait.
private struct BudgetRow: View {
    let budget: BudgetState

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(budget.agent == nil ? tr("The workspace, monthly") : budget.name ?? tr("An agent")).font(Theme.text)
            Meter(fraction: budget.limit.fraction(of: budget.spent), tint: budget.limit.reached(budget.spent) ? Theme.bad : Color.accentColor)
            Text(budget.text).font(Theme.small).foregroundStyle(.secondary).monospacedDigit()
        }
        .padding(.vertical, 4)
        .accessibilityElement(children: .combine)
    }
}
