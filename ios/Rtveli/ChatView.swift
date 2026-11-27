import RtveliKit
import SwiftUI

/// What the reader opened or closed in a chat, against how each thing starts: steps (open
/// while they run), thoughts (open while they arrive), a step's details (open when it failed)
/// and diffs (unfolded, their first lines).
@MainActor
@Observable
final class Folds {
    var steps: Set<MessageID> = []
    var thoughts: Set<MessageID> = []
    var details: Set<MessageID> = []
    var foldedDiffs: Set<String> = []
    var fullDiffs: Set<String> = []
}

/// One chat: its history, who's working, what agents ask, and the box to write in.
struct ChatView: View {
    @Environment(WorkspaceStore.self) private var store
    let channel: ChannelState

    @State private var folds = Folds()
    @State private var position = ScrollPosition(edge: .bottom)
    @State private var atBottom = true
    @State private var details = false

    /// The mark after the last thing in the chat, to scroll to.
    private static let end = "end"

    /// Where the reader is in the chat, and how much there is of it and of room to show it.
    private struct Reach: Equatable {
        var atEnd: Bool
        var content: CGFloat
        var room: CGFloat
    }
    /// The last message there was when the reader was last at the end: what came since is new.
    @State private var lastSeen: MessageID = 0

    var body: some View {
        let snapshot = store.snapshot
        let view = store.views[channel.id]
        let history = view.map { blocks($0.messages, me: snapshot?.me?.id) } ?? []
        ScrollView {
            // Not lazy: a chat holds a few hundred entries at most, and a stack that knows its real
            // height is what lets it stay at its end while a reply streams in.
            VStack(alignment: .leading, spacing: 16) {
                if let view, view.earlier {
                    EarlierRow(loading: store.loadingEarlier) { loadEarlier(before: history) }
                }
                if let view, view.messages.isEmpty {
                    Welcome(channel: channel)
                }
                ForEach(history) { block in
                    VStack(alignment: .leading, spacing: 6) {
                        BlockView(block: block, channel: channel)
                        // The threads that started from it, as the plan sits under its message.
                        ThreadLines(channel: channel, messages: block.messageIDs)
                    }
                    .id(block.id)
                }
                WorkingRows(channel: channel)
                Color.clear.frame(height: 1).id(Self.end)
            }
            .scrollTargetLayout()
            .environment(folds)
            .padding(.horizontal, 16).padding(.vertical, 12)
            .frame(maxWidth: Theme.column)
            .frame(maxWidth: .infinity)
        }
        .background(Theme.card)
        .scrollPosition($position)
        .defaultScrollAnchor(.bottom, for: .initialOffset)
        .scrollDismissesKeyboard(.interactively)
        .onScrollGeometryChange(for: Reach.self) { geometry in
            let insets = geometry.contentInsets
            return Reach(
                atEnd: geometry.visibleRect.maxY - insets.bottom >= geometry.contentSize.height - 60,
                content: geometry.contentSize.height.rounded(),
                room: (geometry.visibleRect.height - insets.top - insets.bottom).rounded())
        } action: { old, new in
            if old.atEnd, !new.atEnd, old.content != new.content || old.room != new.room {
                // The reader was at the end, and the chat grew (a reply streaming in) or its room
                // shrank (the keyboard, an agent asking): stay at the end.
                position.scrollTo(id: Self.end, anchor: .bottom)
            } else {
                atBottom = new.atEnd
            }
            if new.atEnd { lastSeen = view?.messages.last?.id ?? lastSeen }
        }
        .overlay {
            if view == nil { ProgressView() }
        }
        .overlay(alignment: .bottomTrailing) {
            if !atBottom, let view {
                let fresh = view.messages.filter { $0.id > lastSeen }.count
                Button {
                    withAnimation { position.scrollTo(id: Self.end, anchor: .bottom) }
                } label: {
                    Label(fresh > 0 ? trn(fresh, "{n} new", "{n} new") : tr("Latest"), systemImage: "arrow.down")
                        .font(Theme.smallStrong)
                        .padding(.horizontal, 12).padding(.vertical, 8)
                        .background(.regularMaterial, in: Capsule())
                        .overlay(Capsule().strokeBorder(Theme.border, lineWidth: 1))
                        .shadow(color: .black.opacity(0.15), radius: 4, y: 2)
                }
                .padding(12)
                .accessibilityIdentifier("to-latest")
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) { Banner().animation(.default, value: store.banner) }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            VStack(spacing: 0) {
                if let agent = store.shownAside(in: channel.id) {
                    AsideCard(channel: channel, agent: agent).id(agent)
                }
                Asks(channel: channel)
                Composer(channel: channel)
            }
            .frame(maxWidth: Theme.column)
            .frame(maxWidth: .infinity)
            .background(Theme.card)
        }
        .navigationTitle(channel.kind == .direct ? channel.name : "# \(channel.name)")
        .navigationBarTitleDisplayMode(.inline)
        .toolbarBackground(Theme.card, for: .navigationBar)
        .toolbar {
            ToolbarItem(placement: .principal) {
                Button { details = true } label: { ChatTitle(channel: channel) }
                    .buttonStyle(.plain)
                    .accessibilityHint(tr("Details"))
            }
            ToolbarItem(placement: .topBarTrailing) {
                Button { details = true } label: { Image(systemName: "sidebar.right") }
                    .accessibilityLabel(tr("Details"))
                    .accessibilityIdentifier("details")
            }
        }
        .navigationDestination(item: Binding(get: { store.threadOpen }, set: { if $0 == nil { store.openThread(nil) } })) { target in
            ThreadScreen(target: target)
        }
        .sheet(isPresented: $details) {
            DetailsView(channel: store.snapshot?.channel(channel.id) ?? channel)
                .presentationDetents([.medium, .large])
                .presentationBackground(Theme.card)
        }
        .onAppear { store.markRead() }
    }

    /// Load the page before what's held, and keep the reader where they were.
    private func loadEarlier(before history: [Block]) {
        let first = history.first { if case .day = $0 { false } else { true } }?.id
        Task {
            await store.loadEarlier(channel.id)
            if let first { position.scrollTo(id: first, anchor: .top) }
        }
    }
}

/// The chat's name with who's in it: the agent's face, or the channel's members.
private struct ChatTitle: View {
    @Environment(WorkspaceStore.self) private var store
    let channel: ChannelState

    var body: some View {
        let snapshot = store.snapshot
        HStack(spacing: 8) {
            if channel.kind == .direct, let agent = channel.members.first {
                agentFace(agent, in: snapshot, size: 26, busy: snapshot?.agent(agent)?.status.isBusy == true)
            }
            VStack(spacing: 0) {
                Text(channel.kind == .direct ? channel.name : "# \(channel.name)").font(Theme.title).lineLimit(1)
                if let line = subtitle(snapshot) {
                    Text(line).font(Theme.small).foregroundStyle(.secondary).lineLimit(1)
                }
            }
        }
        .accessibilityElement(children: .combine)
    }

    private func subtitle(_ snapshot: Snapshot?) -> String? {
        if channel.kind == .direct {
            let runsOn = channel.members.first.flatMap { snapshot?.agent($0)?.runsOn } ?? ""
            return runsOn.isEmpty ? nil : runsOn
        }
        let names = channel.members.compactMap { snapshot?.agent($0)?.name }
        return names.isEmpty ? (channel.topic.isEmpty ? nil : channel.topic) : names.joined(separator: ", ")
    }
}

/// The row above the oldest message held: older ones load as it scrolls into view, or when pressed.
struct EarlierRow: View {
    let loading: Bool
    let load: () -> Void

    var body: some View {
        Button(action: load) {
            HStack(spacing: 8) {
                if loading { ProgressView() }
                Text(tr("Earlier messages"))
            }
            .font(Theme.small).frame(maxWidth: .infinity)
        }
        .buttonStyle(.borderless)
        .disabled(loading)
        .onScrollVisibilityChange(threshold: 0.5) { visible in
            if visible { load() }
        }
        .accessibilityIdentifier("earlier")
    }
}

/// A chat with nothing in it yet: who's here, and how to ask them.
private struct Welcome: View {
    @Environment(WorkspaceStore.self) private var store
    let channel: ChannelState

    var body: some View {
        let snapshot = store.snapshot
        let members = channel.members.compactMap { snapshot?.agent($0) }
        VStack(alignment: .leading, spacing: 12) {
            Text(channel.kind == .direct ? channel.name : "# \(channel.name)").font(Theme.title)
            Text(hint(members, snapshot)).font(Theme.text).foregroundStyle(.secondary)
            ForEach(members) { agent in
                Button {
                    var draft = store.drafts[channel.id] ?? .init()
                    let text = draft.text.trimmingCharacters(in: .whitespaces)
                    draft.text = (text.isEmpty ? "" : text + " ") + "@\(agent.name) "
                    store.drafts[channel.id] = draft
                } label: {
                    HStack(spacing: 10) {
                        AgentFace(look: agent.face, size: 32)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(agent.name).font(Theme.strong).foregroundStyle(.primary)
                            Text(agent.role.isEmpty ? agent.runsOn : agent.role).font(Theme.small).foregroundStyle(.secondary).lineLimit(2)
                        }
                        Spacer(minLength: 0)
                    }
                    .padding(10)
                    .boxed(Theme.cardRadius)
                }
                .buttonStyle(.plain)
            }
        }
        .padding(.vertical, 24)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func hint(_ members: [AgentState], _ snapshot: Snapshot?) -> String {
        let mentions = members.map { "@\($0.name)" }.joined(separator: ", ")
        if channel.kind == .direct {
            // A member can't ask an agent only owners may ask: its chat says so, and that the owners' show here.
            if snapshot?.ownersOnly(in: channel, draft: WorkspaceStore.Draft()) != nil {
                return trf("Only owners may ask {name}. What they ask shows here.", ["name": channel.name])
            }
            return trf("Ask {name} something.", ["name": channel.name])
        }
        if let lead = channel.lead, let name = snapshot?.agentName(lead) {
            return trf(
                "Write here and {name} takes it: it leads, and splits bigger work into tasks for the others. Or mention someone: {mentions}.",
                ["name": name, "mentions": mentions])
        }
        if !members.isEmpty {
            return trf("Mention an agent to ask them: {mentions}. They can hand work to each other here.", ["mentions": mentions])
        }
        return tr("No agents here yet.")
    }
}

/// Agents that are busy but quiet, agents that stopped mid-work, and agents whose work waits on
/// a budget: each with what can be done about it.
struct WorkingRows: View {
    @Environment(WorkspaceStore.self) private var store
    let channel: ChannelState
    /// The thread it's the strip of; nil in the main chat.
    var thread: ThreadID? = nil

    var body: some View {
        let snapshot = store.snapshot
        let name = { (agent: AgentID) in snapshot?.agentName(agent) ?? "" }
        let elsewhere = thread == nil ? (snapshot?.browserWaits(in: channel.id).map(\.agent) ?? []) + (snapshot?.pageSites(in: channel.id).map(\.agent) ?? []) : []
        let asking = Set(channel.permissions.map(\.agent) + elsewhere)
        // A thread's screen draws its own row for its agent at work, with Stop.
        ForEach(thread == nil ? channel.busySessions.filter { !$0.streaming && !asking.contains($0.agent) } : [], id: \.agent) { session in
            row(session.agent, snapshot) {
                ProgressView().controlSize(.small)
                Text(
                    (session.status == .starting ? trf("Starting {name}…", ["name": name(session.agent)])
                        : session.compacting ? name(session.agent) + " · " + tr("Compacting its context")
                        : trf("{name} is working…", ["name": name(session.agent)]))
                        + (session.queued > 0 ? " · " + trn(session.queued, "{n} more waiting", "{n} more waiting") : ""))
            }
            .accessibilityIdentifier(session.compacting ? "compacting-\(session.agent)" : "working-\(session.agent)")
        }
        ForEach(channel.sessions.filter { $0.queued > 0 && snapshot?.agent($0.agent)?.held != nil }, id: \.agent) { session in
            row(session.agent, snapshot) {
                Image(systemName: "chart.bar").foregroundStyle(Theme.warn)
                Text((snapshot?.agent(session.agent)?.held ?? "") + " " + trn(session.queued, "{n} thing waits.", "{n} things wait."))
                if snapshot?.isOwner == true {
                    Button(tr("Continue once")) { Task { await store.run(.continueOnce(agent: session.agent)) } }
                        .buttonStyle(.bordered).controlSize(.small)
                }
            }
        }
        ForEach(channel.sessions.filter { snapshot?.agent($0.agent)?.paused == true && !$0.status.isBusy }, id: \.agent) { session in
            row(session.agent, snapshot) {
                Image(systemName: "pause.circle").foregroundStyle(Theme.warn)
                Text(
                    session.queued > 0
                        ? trn(session.queued, "{name} is paused. {n} thing waits.", "{name} is paused. {n} things wait.", ["name": name(session.agent)])
                        : trf("{name} is paused.", ["name": name(session.agent)]))
                if snapshot?.isOwner == true {
                    Button(tr("Resume")) { Task { await store.run(.pauseAgent(agent: session.agent, paused: false)) } }
                        .buttonStyle(.bordered).controlSize(.small)
                }
            }
            .accessibilityIdentifier("paused-\(session.agent)")
        }
        // What waits for each agent, first in line first: move it, run it now, or take it out.
        ForEach(channel.sessions.filter { !$0.waiting.isEmpty }, id: \.agent) { session in
            QueueList(channel: channel, session: session, thread: thread)
        }
        ForEach(channel.sessions.filter { $0.status == .stopped && $0.queued > 0 }, id: \.agent) { session in
            row(session.agent, snapshot) {
                Image(systemName: "exclamationmark.circle").foregroundStyle(Theme.bad)
                Text(
                    session.queued == 1
                        ? trf("{name} stopped. What it was doing waits.", ["name": name(session.agent)])
                        : trn(session.queued, "{name} stopped. {n} thing waits.", "{name} stopped. {n} things wait.", ["name": name(session.agent)]))
                if snapshot?.ownersOnly(session.agent) != true {
                    Button(tr("Restart")) { Task { await store.run(.restartAgent(agent: session.agent, channel: channel.id, thread: thread)) } }
                        .buttonStyle(.bordered).controlSize(.small)
                }
            }
        }
    }

    private func row<Content: View>(_ agent: AgentID, _ snapshot: Snapshot?, @ViewBuilder content: () -> Content) -> some View {
        HStack(alignment: .top, spacing: 10) {
            agentFace(agent, in: snapshot, size: 32)
            HStack(spacing: 8) { content() }
                .font(Theme.small).foregroundStyle(.secondary)
                .padding(.horizontal, 12).padding(.vertical, 8)
                .boxed(Theme.cardRadius)
        }
    }
}

/// What waits for one agent here, first in line first: each can go sooner or later, run now
/// (stopping what the agent is doing here), or be taken out. While the agent works, owners can
/// pause it so it starts nothing new.
private struct QueueList: View {
    @Environment(WorkspaceStore.self) private var store
    let channel: ChannelState
    let session: SessionState
    var thread: ThreadID? = nil

    var body: some View {
        let snapshot = store.snapshot
        let name = snapshot?.agentName(session.agent) ?? ""
        let items = session.waiting
        // A person's message waiting can go into the turn under way, except a workflow's step.
        let onStep = session.status.isBusy && thread == nil ? snapshot?.stepWorkflow(agent: session.agent, channel: channel.id) : nil
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                agentFace(session.agent, in: snapshot, size: 18)
                Text(trn(items.count, "{n} waits for {name}", "{n} wait for {name}", ["name": name]))
                    .fontWeight(.semibold).foregroundStyle(.secondary)
                Spacer(minLength: 4)
                if snapshot?.isOwner == true, session.status.isBusy {
                    let paused = snapshot?.agent(session.agent)?.paused == true
                    Button(paused ? tr("Resume") : tr("Pause")) {
                        Task { await store.run(.pauseAgent(agent: session.agent, paused: !paused)) }
                    }
                    .buttonStyle(.bordered).controlSize(.mini)
                    .accessibilityHint(paused ? "" : tr("Let it finish this turn, then start nothing new until resumed"))
                    .accessibilityIdentifier("pause-\(session.agent)")
                }
            }
            ForEach(Array(items.enumerated()), id: \.element.id) { place, item in
                HStack(spacing: 8) {
                    Text(verbatim: "\(place + 1).").foregroundStyle(.tertiary)
                    Text(waitingFrom(item)).fontWeight(.semibold).foregroundStyle(.secondary)
                    Text(item.preview).lineLimit(1).truncationMode(.tail)
                    Spacer(minLength: 4)
                    Menu {
                        if place > 0 {
                            Button { steer(.moveQueued(channel: channel.id, item: item.id, up: true, thread: thread)) } label: {
                                Label(tr("Sooner"), systemImage: "arrow.up")
                            }
                        }
                        if place + 1 < items.count {
                            Button { steer(.moveQueued(channel: channel.id, item: item.id, up: false, thread: thread)) } label: {
                                Label(tr("Later"), systemImage: "arrow.down")
                            }
                        }
                        // A member can't start an agent only owners may ask on anything.
                        let locked = store.snapshot?.ownersOnly(session.agent) == true
                        if session.status.isBusy, item.kind == "message", !locked {
                            Button { steer(.steerQueued(channel: channel.id, item: item.id, thread: thread)) } label: {
                                Label {
                                    Text(tr("Steer"))
                                    Text(
                                        !item.steerable
                                            ? tr("Steering joins the work under way, so it can't plan first or use another model.")
                                            : onStep.map { trf("{name} is on a step of “{workflow}”. Steering waits until it's done.", ["name": name, "workflow": $0]) }
                                                ?? trf("Add this to what {name} is doing now, without stopping it", ["name": name]))
                                } icon: {
                                    Image(systemName: "arrow.turn.down.right")
                                }
                            }
                            .disabled(onStep != nil || !item.steerable)
                            .accessibilityIdentifier("queued-\(item.id)-steer")
                        }
                        if !locked {
                            Button { steer(.runQueuedNow(channel: channel.id, item: item.id, thread: thread)) } label: {
                                Label {
                                    Text(tr("Run now"))
                                    Text(tr("Stop what it's doing here and start this next"))
                                } icon: {
                                    Image(systemName: "play")
                                }
                            }
                        }
                    } label: {
                        Image(systemName: "ellipsis.circle").frame(minWidth: 28, minHeight: 28)
                    }
                    .accessibilityLabel(tr("More"))
                    .accessibilityIdentifier("queued-\(item.id)-more")
                    Button {
                        steer(.cancelQueued(channel: channel.id, item: item.id, thread: thread))
                    } label: {
                        Image(systemName: "xmark").frame(minWidth: 28, minHeight: 28)
                    }
                    .buttonStyle(.borderless)
                    .accessibilityLabel(tr("Take out of the queue"))
                    .accessibilityIdentifier("queued-\(item.id)-cancel")
                }
                .accessibilityIdentifier("queued-\(item.id)")
            }
        }
        .font(Theme.small)
        .padding(.horizontal, 12).padding(.vertical, 8)
        .boxed(Theme.cardRadius)
        .padding(.leading, 42)
        .accessibilityIdentifier("queue-\(session.agent)")
    }

    private func steer(_ command: Command) {
        Task { await store.run(command) }
    }

    /// Who asked for a waiting turn, as its line starts.
    private func waitingFrom(_ item: Waiting) -> String {
        switch item.kind {
        case "handoff": item.from.map { trf("From {name}", ["name": $0]) } ?? tr("You")
        case "resume": tr("Carrying on")
        default: item.from ?? tr("You")
        }
    }
}

/// Agents' permission questions, above the box: a strip saying who asks across the top, then
/// what it wants to do and the answers it offers. Then agents waiting in the person's browser.
struct Asks: View {
    @Environment(WorkspaceStore.self) private var store
    let channel: ChannelState
    /// The thread they're asked in; nil in the main chat.
    var thread: ThreadID? = nil

    var body: some View {
        let snapshot = store.snapshot
        ForEach(Array(channel.permissions.enumerated()), id: \.offset) { _, ask in
            let name = snapshot?.agentName(ask.agent) ?? ""
            HeadedCard(strip: Theme.warnBg, edge: Theme.waiting) {
                Image(systemName: "exclamationmark.circle").foregroundStyle(Theme.warn)
                agentFace(ask.agent, in: snapshot, size: 16)
                Text(trf("{name} asks to", ["name": name]))
            } content: {
                Text(inlineMarkdown(ask.request.title)).font(Theme.mono).fixedSize(horizontal: false, vertical: true)
                if snapshot?.ownersOnly(ask.agent) == true {
                    OwnersAnswer(name: name)
                } else {
                FlowButtons {
                    ForEach(Array(ask.request.options.enumerated()), id: \.element.id) { index, option in
                        let answer = { Task { await store.run(.answerPermission(channel: channel.id, agent: ask.agent, optionID: option.id, thread: thread)) } }
                        if index == 0, option.allows {
                            Button(option.name) { _ = answer() }.buttonStyle(.borderedProminent)
                                .accessibilityIdentifier("ask-\(option.id)")
                        } else {
                            Button(option.name) { _ = answer() }.buttonStyle(.bordered)
                                .accessibilityIdentifier("ask-\(option.id)")
                        }
                    }
                    if snapshot?.isOwner == true {
                        Button(trf("Always allow for {name}", ["name": name])) {
                            Task { await store.run(.addPermissionRule(agent: ask.agent, pattern: ask.request.title, allow: true)) }
                        }
                        .buttonStyle(.borderless)
                    }
                }
                .controlSize(.small)
                }
            }
            .padding(.horizontal, 12).padding(.top, 8)
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("ask")
        }
        // An agent asking to open pages on a site, in the desktop app's browser panel.
        ForEach(thread == nil ? snapshot?.pageSites(in: channel.id) ?? [] : [], id: \.self) { ask in
            let name = snapshot?.agentName(ask.agent) ?? ""
            let answer = { (allow: Bool, always: Bool) in
                Task { await store.run(.allowSite(channel: channel.id, agent: ask.agent, site: ask.site, allow: allow, always: always)) }
            }
            HeadedCard(strip: Theme.warnBg, edge: Theme.waiting) {
                Image(systemName: "globe").foregroundStyle(Theme.warn)
                agentFace(ask.agent, in: snapshot, size: 16)
                Text(trf("{name} asks to open pages on {site}", ["name": name, "site": ask.site]))
            } content: {
                Text(tr("In the browser panel, beside the chat. You can see what it does there.")).font(.footnote).foregroundStyle(.secondary)
                if snapshot?.ownersOnly(ask.agent) == true {
                    OwnersAnswer(name: name)
                } else {
                FlowButtons {
                    Button(tr("Allow this once")) { _ = answer(true, false) }.buttonStyle(.borderedProminent)
                        .accessibilityIdentifier("site-once")
                    if snapshot?.isOwner == true {
                        Button(trf("Always allow for {name}", ["name": name])) { _ = answer(true, true) }.buttonStyle(.bordered)
                    }
                    Button(tr("Don't allow")) { _ = answer(false, false) }.buttonStyle(.borderless)
                }
                .controlSize(.small)
                }
            }
            .padding(.horizontal, 12).padding(.top, 8)
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("site-\(ask.agent)")
        }
        // An agent waiting in the person's browser: Continue is pressed on the page, not here.
        ForEach(thread == nil ? snapshot?.browserWaits(in: channel.id) ?? [] : [], id: \.agent) { wait in
            HeadedCard(strip: Theme.warnBg, edge: Theme.waiting) {
                Image(systemName: "exclamationmark.circle").foregroundStyle(Theme.warn)
                agentFace(wait.agent, in: snapshot, size: 16)
                Text(trf("{name} is waiting for you in the browser", ["name": snapshot?.agentName(wait.agent) ?? ""]))
            } content: {
                if wait.text.isEmpty {
                    Text(tr("Finish there, then press Continue on the page.")).foregroundStyle(.secondary)
                } else {
                    Text(wait.text).fixedSize(horizontal: false, vertical: true)
                }
            }
            .padding(.horizontal, 12).padding(.top, 8)
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("in-browser-\(wait.agent)")
        }
    }
}

/// Buttons in a row that wraps onto the next line when they don't fit.
struct FlowButtons: Layout {
    var spacing: CGFloat = 8

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let rows = arrange(subviews, width: proposal.width ?? .infinity)
        return CGSize(width: proposal.width ?? rows.map(\.width).max() ?? 0, height: rows.last.map { $0.y + $0.height } ?? 0)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for row in arrange(subviews, width: bounds.width) {
            var x = bounds.minX
            for index in row.items {
                let size = subviews[index].sizeThatFits(.unspecified)
                subviews[index].place(at: CGPoint(x: x, y: bounds.minY + row.y), proposal: ProposedViewSize(size))
                x += size.width + spacing
            }
        }
    }

    private struct Row {
        var items: [Int] = []
        var width: CGFloat = 0
        var height: CGFloat = 0
        var y: CGFloat = 0
    }

    private func arrange(_ subviews: Subviews, width: CGFloat) -> [Row] {
        var rows: [Row] = [Row()]
        for index in subviews.indices {
            let size = subviews[index].sizeThatFits(.unspecified)
            var row = rows[rows.count - 1]
            if !row.items.isEmpty, row.width + spacing + size.width > width {
                rows.append(Row(y: row.y + row.height + spacing))
                row = rows[rows.count - 1]
            }
            row.width += (row.items.isEmpty ? 0 : spacing) + size.width
            row.height = max(row.height, size.height)
            row.items.append(index)
            rows[rows.count - 1] = row
        }
        return rows
    }
}

/// Where a card's answers would be, for a member and an agent only owners may ask.
struct OwnersAnswer: View {
    let name: String

    var body: some View {
        Text(ownersAnswerLine(name)).font(.footnote).foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
            .accessibilityIdentifier("owners-answer")
    }
}
