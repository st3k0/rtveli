import RtveliKit
import SwiftUI

/// The providers in use, each in a ring of how much of its plan is left: the first two, and how
/// many more. Press it for every window.
struct PlanPill: View {
    let usage: [ProviderUsage]

    var body: some View {
        HStack(spacing: 4) {
            ForEach(usage.prefix(2)) { PlanRing(usage: $0, size: 28) }
            if usage.count > 2 {
                Text("+" + String(usage.count - 2)).font(Theme.smallStrong).foregroundStyle(.secondary)
                    .padding(.horizontal, 3)
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(tr("Plan limits"))
    }
}

/// How much of each provider's plan is left, window by window, and when each starts again.
struct PlanLimitsView: View {
    @Environment(WorkspaceStore.self) private var store

    var body: some View {
        let usage = store.snapshot?.planUsage ?? []
        NavigationStack {
            ScrollView {
                VStack(spacing: 16) {
                    ForEach(usage) { PlanCard(usage: $0) }
                    if !usage.isEmpty {
                        Text(tr("As each provider last said. One shows here once an agent on it has run."))
                            .font(Theme.small).foregroundStyle(.secondary)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.horizontal, 4)
                    }
                }
                .padding(16)
            }
            .overlay {
                if usage.isEmpty {
                    ContentUnavailableView {
                        Label(tr("No plan limits yet"), systemImage: "gauge.with.dots.needle.33percent")
                    } description: {
                        Text(tr("Claude Code and Codex say how much of their plan is left once an agent on them has run."))
                    }
                }
            }
            .navigationTitle(tr("Plan limits"))
            .navigationBarTitleDisplayMode(.inline)
        }
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
    }
}

/// One provider: its mark and name, then each of its windows.
private struct PlanCard: View {
    let usage: ProviderUsage

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 12) {
                PlanRing(usage: usage, size: 36)
                Text(providerName(usage.kind)).font(Theme.strong)
            }
            .padding(16)
            ForEach(usage.windows, id: \.label) { window in
                Divider().padding(.leading, 16)
                VStack(alignment: .leading, spacing: 10) {
                    HStack(alignment: .firstTextBaseline) {
                        Text(window.label)
                        Spacer(minLength: 8)
                        Text(window.leftText).monospacedDigit()
                    }
                    .font(Theme.text)
                    Meter(fraction: window.left / 100, tint: window.level.color)
                    if let reset = window.resetText {
                        Text(reset).font(Theme.small).foregroundStyle(.secondary)
                    }
                }
                .padding(16)
                .accessibilityElement(children: .combine)
            }
        }
        .background(Theme.tone, in: RoundedRectangle(cornerRadius: 20))
        .accessibilityIdentifier("plan-\(usage.kind)")
    }
}
