import RtveliKit
import SwiftUI

/// What a chat is about, as the desktop's details beside it. For an agent: its face, name and
/// status, while it works the step it's on, what it's for, Pause and a … menu; then what it runs
/// on. For a channel: its name, how many agents, its topic, and its members.
struct DetailsView: View {
    @Environment(WorkspaceStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    let channel: ChannelState

    @State private var exported: ExportedFile?
    @State private var exporting = false
    @State private var editingAgent: Shown<AgentDraft>?
    @State private var editingChannel: Shown<ChannelDraft>?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                if channel.kind == .direct, let id = channel.members.first, let agent = store.snapshot?.agent(id) {
                    agentHero(agent)
                    section(tr("About")) { about(agent) }
                } else {
                    channelHero
                    section(tr("Members")) { members }
                }
            }
            .padding(16)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .background(Theme.card)
        .presentationDragIndicator(.visible)
        .sheet(item: $exported) { file in
            ShareSheet(items: [file.url]).ignoresSafeArea()
        }
        .sheet(item: $editingAgent) { AgentForm(draft: $0.value) }
        .sheet(item: $editingChannel) { ChannelForm(draft: $0.value) }
        .accessibilityIdentifier("details-sheet")
    }

    // An agent

    private func agentHero(_ agent: AgentState) -> some View {
        let session = channel.sessions.first { $0.agent == agent.id }
        let status = session?.status ?? agent.status
        let waiting = session?.queued ?? 0
        let doing = session?.compacting == true ? tr("Compacting its context")
            : status.isBusy ? store.views[channel.id].flatMap { doingNow(agent.id, in: $0.messages) } : nil
        let owner = store.snapshot?.isOwner == true
        return VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 12) {
                AgentFace(look: agent.face, size: Theme.hero, busy: status.isBusy, blinksOnTap: true)
                VStack(alignment: .leading, spacing: 4) {
                    Text(agent.name).font(Theme.title).lineLimit(1)
                    HStack(spacing: 8) {
                        StatusTag(status: status)
                        if waiting > 0 {
                            Text(trn(waiting, "{n} waiting", "{n} waiting")).font(Theme.small).foregroundStyle(Theme.muted)
                        }
                    }
                }
            }
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("details-agent")
            // What it's on now, under who it is: a spinner and the step, while it works.
            if let doing {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Spinner(size: 12).alignmentGuide(.firstTextBaseline) { $0[.bottom] - 2 }
                    Text(inlineMarkdown(doing)).font(Theme.text).fixedSize(horizontal: false, vertical: true)
                }
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("details-now")
            }
            if agent.paused {
                Text(tr("Paused. It starts nothing new until resumed.")).font(Theme.small).foregroundStyle(Theme.warn)
                    .accessibilityIdentifier("details-paused")
            }
            if !agent.role.isEmpty {
                Text(agent.role).font(Theme.small).foregroundStyle(Theme.muted).lineLimit(3)
            }
            HStack(spacing: 8) {
                if owner {
                    Button(agent.paused ? tr("Resume") : tr("Pause")) {
                        Task { await store.run(.pauseAgent(agent: agent.id, paused: !agent.paused)) }
                    }
                    .buttonStyle(.bordered).controlSize(.small)
                    .accessibilityHint(agent.paused ? tr("Start what waits for it again") : tr("Let it finish this turn, then start nothing new until resumed"))
                    .accessibilityIdentifier("details-pause")
                }
                Spacer(minLength: 0)
                more
            }
        }
    }

    @ViewBuilder private func about(_ agent: AgentState) -> some View {
        VStack(spacing: 0) {
            fact(tr("Runs on"), agent.runsOn) {
                if let kind = agent.providerKind { ProviderMark(kind: kind) } else { Image(systemName: "cpu").foregroundStyle(Theme.muted) }
            }
            if let branch = agent.branch {
                Theme.border.frame(height: 1)
                fact(tr("Branch"), branch.name) { Image(systemName: "arrow.triangle.branch").foregroundStyle(Theme.muted) }
            }
            Theme.border.frame(height: 1)
            context(agent)
            // What it may do without asking, and who may ask it, when not the default, as the
            // desktop says them; Full access in the warning colour.
            if let access = agent.spec?.access, access != "ask_first" {
                Theme.border.frame(height: 1)
                line(access == "full_access" ? tr("Access: Full access") : tr("Access: Workspace only"), symbol: "checkmark.shield",
                     tint: access == "full_access" ? Theme.warn : nil)
                    .accessibilityIdentifier("about-access")
            }
            if agent.ownersOnly {
                Theme.border.frame(height: 1)
                line(tr("Only owners may ask it"), symbol: "person.2").accessibilityIdentifier("about-asked-by")
            }
        }
        .boxed(Theme.cardRadius)
    }

    /// A line of the About box with an icon, in the warning colour when `tint` says so.
    private func line(_ text: String, symbol: String, tint: Color? = nil) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            Image(systemName: symbol).font(Theme.text).foregroundStyle(tint ?? Theme.muted).frame(width: 16)
            Text(text).font(Theme.text).foregroundStyle(tint ?? Theme.ink)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 12).padding(.vertical, 10)
        .accessibilityElement(children: .combine)
    }

    /// Its context: how full, with Compact now for owners (held while it works or compacts, why in
    /// its hint); whether it's compacting, its last compaction, and when it compacts by itself.
    private func context(_ agent: AgentState) -> some View {
        let session = channel.sessions.first { $0.agent == agent.id }
        let held = compactHeld(name: agent.name, session: session)
        let usage = session?.usage.map {
            trf("Context: {used} / {size} tokens", ["used": countLabel(UInt64(max(0, $0.used))), "size": countLabel(UInt64(max(0, $0.size)))])
        }
        return VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .firstTextBaseline, spacing: 12) {
                Image(systemName: "brain").font(Theme.text).foregroundStyle(Theme.muted).frame(width: 16)
                Text(usage ?? tr("Context")).font(Theme.text)
                Spacer(minLength: 0)
                if store.snapshot?.isOwner == true {
                    Button(tr("Compact now")) { Task { await store.run(.compactAgent(channel: channel.id, agent: agent.id)) } }
                        .buttonStyle(.bordered).controlSize(.small)
                        .disabled(held != nil)
                        .accessibilityHint(held ?? tr("Shorten its context now, before its next turn"))
                        .accessibilityIdentifier("about-compact")
                }
            }
            Group {
                if session?.compacting == true {
                    HStack(spacing: 6) {
                        Spinner(size: 10)
                        Text(tr("Compacting its context"))
                    }
                    .accessibilityElement(children: .combine)
                    .accessibilityIdentifier("about-compacting")
                }
                if let compacted = session?.compacted {
                    Text(compactedWords(compacted, provider: agent.providerKind.map(providerName) ?? agent.runsOn))
                        .accessibilityIdentifier("about-compacted")
                }
                // Why it won't compact by itself takes the place of when it would, as on the desktop.
                if let off = agent.compactOff {
                    Text(off).foregroundStyle(Theme.muted).accessibilityIdentifier("about-compact-off")
                } else {
                    Text(compactAtWords(agent.spec?.compactAt ?? AgentSpec.compactAtDefault)).foregroundStyle(Theme.muted)
                        .accessibilityIdentifier("about-compact-at")
                }
            }
            .font(Theme.small)
            .padding(.leading, 28)
            .fixedSize(horizontal: false, vertical: true)
        }
        .padding(.horizontal, 12).padding(.vertical, 10)
    }

    private func fact<Icon: View>(_ title: String, _ value: String, @ViewBuilder icon: () -> Icon) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            icon().font(Theme.text).frame(width: 16)
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(Theme.small).foregroundStyle(Theme.muted)
                Text(value).font(Theme.text).lineLimit(2).truncationMode(.middle)
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 12).padding(.vertical, 10)
        .accessibilityElement(children: .combine)
    }

    // A channel

    private var channelHero: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 12) {
                Image(systemName: "number").font(.system(size: 22, weight: .medium)).foregroundStyle(Theme.muted)
                    .frame(width: Theme.hero, height: Theme.hero)
                    .background(Theme.selected, in: RoundedRectangle(cornerRadius: Theme.cardRadius))
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 4) {
                    Text(channel.name).font(Theme.title).lineLimit(1)
                    Text(trn(channel.members.count, "{n} agent", "{n} agents")).font(Theme.small).foregroundStyle(Theme.muted)
                }
                .accessibilityElement(children: .combine)
                Spacer(minLength: 0)
                more
            }
            Text(channel.topic.isEmpty ? tr("No topic") : channel.topic).font(Theme.small).foregroundStyle(Theme.muted).lineLimit(3)
        }
    }

    private var members: some View {
        let snapshot = store.snapshot
        let agents = channel.members.compactMap { snapshot?.agent($0) }
        return VStack(spacing: 0) {
            ForEach(Array(agents.enumerated()), id: \.element.id) { index, agent in
                if index > 0 { Theme.border.frame(height: 1) }
                HStack(spacing: 10) {
                    AgentFace(look: agent.face, size: 28)
                    Text(agent.name).font(Theme.text).lineLimit(1)
                    if channel.lead == agent.id {
                        Text(tr("Lead")).font(Theme.small).foregroundStyle(Theme.info)
                            .padding(.horizontal, 6).frame(minHeight: 18)
                            .background(Theme.infoBg, in: RoundedRectangle(cornerRadius: Theme.chipRadius))
                    }
                    Spacer(minLength: 4)
                    if channel.sessions.first(where: { $0.agent == agent.id })?.compacting == true {
                        HStack(spacing: 6) {
                            Spinner(size: 10)
                            Text(tr("Compacting its context")).font(Theme.small).foregroundStyle(Theme.muted)
                        }
                    } else {
                        StatusTag(status: channel.sessions.first { $0.agent == agent.id }?.status ?? agent.status)
                    }
                }
                .padding(.horizontal, 12).padding(.vertical, 8)
                .accessibilityElement(children: .combine)
                .contentShape(.contextMenuPreview, RoundedRectangle(cornerRadius: Theme.rowRadius))
                .contextMenu {
                    AgentMenu(agent: agent, channel: channel.id, opened: { dismiss() }) { editingAgent = Shown(value: $0) }
                }
            }
            if agents.isEmpty {
                Text(tr("No agents here yet.")).font(Theme.small).foregroundStyle(Theme.muted)
                    .padding(12).frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .boxed(Theme.cardRadius)
    }

    // Both

    /// The rest of what can be done with the chat: changing it (owners), pinning it, and saving
    /// it as Markdown.
    private var more: some View {
        Menu {
            if store.snapshot?.isOwner == true {
                if channel.kind == .group {
                    Button { editingChannel = Shown(value: ChannelDraft(channel)) } label: {
                        Label(tr("Edit channel…"), systemImage: "pencil")
                    }
                    .accessibilityIdentifier("edit-channel")
                } else if let id = channel.members.first, let agent = store.snapshot?.agent(id), let spec = agent.spec {
                    Button { editingAgent = Shown(value: AgentDraft(agent: id, spec: spec, face: agent.face)) } label: {
                        Label(tr("Edit agent…"), systemImage: "pencil")
                    }
                    .accessibilityIdentifier("edit-agent")
                }
            }
            let pinned = store.snapshot?.isPinned(channel.id) == true
            Button { Task { await store.pin(channel.id, !pinned) } } label: {
                Label(pinned ? tr("Unpin") : tr("Pin"), systemImage: pinned ? "pin.slash" : "pin")
            }
            .accessibilityIdentifier("details-pin")
            Button {
                exporting = true
                Task {
                    let name = channel.kind == .direct ? channel.name : "#" + channel.name
                    if let url = await store.exportChat(channel.id, name: name) { exported = ExportedFile(url: url) }
                    exporting = false
                }
            } label: {
                Label(tr("Export chat…"), systemImage: "doc")
            }
            .accessibilityIdentifier("export-chat")
        } label: {
            Group {
                if exporting { ProgressView().controlSize(.small) } else { Image(systemName: "ellipsis") }
            }
            .foregroundStyle(Theme.muted)
            .frame(width: 32, height: 32)
            .contentShape(Rectangle())
        }
        .accessibilityLabel(tr("More"))
        .accessibilityIdentifier("details-more")
    }

    private func section<Content: View>(_ title: String, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title).font(Theme.small.weight(.medium)).foregroundStyle(Theme.muted)
            content()
        }
    }
}

