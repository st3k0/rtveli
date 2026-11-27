import RtveliKit
import SwiftUI

/// The workflows: when each runs, how it stands now, and a button to start it. Pressing one opens
/// the channel it runs in.
struct WorkflowsView: View {
    @Environment(WorkspaceStore.self) private var store
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let workflows = store.snapshot?.workflows ?? []
        NavigationStack {
            List(workflows) { workflow in
                HStack(spacing: 12) {
                    Button {
                        store.open(workflow.channel)
                        dismiss()
                    } label: {
                        WorkflowLabel(workflow: workflow, channel: store.snapshot?.channel(workflow.channel)?.name)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    if workflow.run == nil {
                        // A member can't run one that asks an agent only owners may ask.
                        let locked = store.snapshot?.ownersOnly(in: workflow)
                        Button(tr("Run")) { Task { await store.run(.runWorkflow(workflow: workflow.id)) } }
                            .buttonStyle(.bordered)
                            .disabled(locked != nil)
                            .accessibilityHint(locked.map(ownersOnlyLine) ?? "")
                            .accessibilityIdentifier("run-\(workflow.name)")
                    }
                }
                .accessibilityIdentifier("workflow-\(workflow.name)")
                // As the desktop's right-click menu: starting it is for owners; editing isn't on the phone yet.
                .contextMenu {
                    if store.snapshot?.isOwner == true, workflow.run == nil {
                        Button { Task { await store.run(.runWorkflow(workflow: workflow.id)) } } label: {
                            Label(tr("Run now"), systemImage: "play")
                        }
                    }
                    Button {
                        store.open(workflow.channel)
                        dismiss()
                    } label: {
                        Label(tr("Open"), systemImage: "bubble.left")
                    }
                    // The issue or pull request its run started from.
                    if let link = workflow.run?.startedLink {
                        Link(destination: link) { Label(tr("Open on GitHub"), systemImage: "arrow.up.right.square") }
                    }
                }
            }
            .overlay {
                if workflows.isEmpty {
                    ContentUnavailableView {
                        Label(tr("No workflows yet"), systemImage: "point.3.connected.trianglepath.dotted")
                    } description: {
                        Text(tr("Workflows run steps for agents: by hand, on a schedule, or when something happens on GitHub or calls their webhook."))
                    }
                }
            }
            .navigationTitle(tr("Workflows"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button(tr("Done")) { dismiss() } }
            }
        }
    }
}

/// A workflow's name, how it stands (running and what started it, waiting, or how it starts, with
/// its GitHub trigger's problem), and its channel.
private struct WorkflowLabel: View {
    let workflow: WorkflowState
    let channel: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(workflow.name).font(Theme.strong).lineLimit(1)
            if let run = workflow.run {
                Text(run.awaitsApproval ? tr("Waiting for approval")
                    : run.resumeAt.map { trf("Waiting until {time}", ["time": Clock.upcoming($0)]) } ?? tr("Running"))
                    .font(Theme.small).foregroundStyle(run.awaitsApproval ? Theme.warn : Theme.info)
                // Only a start from GitHub, a webhook, a later step or some other way says more than
                // the row does.
                if run.trigger != "schedule", run.trigger != "manual" || run.fromStep != nil, let started = run.startedWords {
                    Text(started).font(Theme.small).foregroundStyle(.secondary).lineLimit(1)
                }
            } else if let problem = workflow.problemWords {
                Text(problem).font(Theme.small).foregroundStyle(Theme.warn).lineLimit(1)
            } else {
                Text(workflow.startWords).font(Theme.small).foregroundStyle(.secondary).lineLimit(1)
            }
            Text(detail).font(Theme.small).foregroundStyle(.secondary).lineLimit(1)
        }
        .padding(.vertical, 2)
    }

    /// "# harvest · Next run Mon 17 Nov 09:00"
    private var detail: String {
        let next = workflow.run == nil && workflow.enabled ? workflow.nextRunText.map { trf("Next run {time}", ["time": $0]) } : nil
        let paused = workflow.trigger != nil && !workflow.enabled ? tr("Paused") : nil
        return [channel.map { "# " + $0 }, next, paused].compactMap { $0 }.joined(separator: " · ")
    }
}
