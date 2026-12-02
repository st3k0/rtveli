import RtveliKit
import SwiftUI

/// What opens as a sheet over the workspace: from the drawer, or the plan's rings.
enum Destination: String, Identifiable {
    case limits, workflows, usage, members, market, settings

    var id: String { rawValue }
}

/// The workspace: the list of chats beside the open one on an iPad, a stack on an iPhone, with
/// the drawer over both.
struct WorkspaceView: View {
    @Environment(WorkspaceStore.self) private var store
    @State private var menu = false
    @State private var showing: Destination?

    var body: some View {
        Drawer(isOpen: $menu) {
            MenuView { destination in
                menu = false
                // Back to the chats: the list, on a phone showing a chat.
                if let destination { showing = destination } else if store.selected != nil { store.open(nil) }
            }
        } content: {
            NavigationSplitView {
                ChatList(menu: $menu, showing: $showing)
            } detail: {
                if let channel = store.channel {
                    // A chat of its own each time, so one chat's scrolling and folds don't leak into the next.
                    // In a stack of its own, so a thread can open over the chat.
                    NavigationStack { ChatView(channel: channel) }.id(channel.id)
                } else {
                    ContentUnavailableView {
                        Label(tr("No chat open"), systemImage: "bubble.left.and.bubble.right")
                    } description: {
                        Text(tr("Choose a channel or an agent from the list."))
                    }
                }
            }
        }
        // The total on the drawer's Usage row: the last thirty days, asked for each time it's drawn
        // open. So the Usage page opens on thirty days too, with that number at its top.
        .onChange(of: menu) { _, open in
            if open { Task { await store.loadUsage(days: .month) } }
        }
        .sheet(item: $showing) { destination in
            switch destination {
            case .limits: PlanLimitsView()
            case .workflows: WorkflowsView()
            case .usage: UsageView()
            case .members: MembersView()
            case .market: MarketView()
            case .settings: SettingsView()
            }
        }
    }
}

/// Something went wrong, said over whatever is on screen: the server out of reach, or a
/// command it refused.
struct Banner: View {
    @Environment(WorkspaceStore.self) private var store

    var body: some View {
        if let message = store.banner {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Image(systemName: store.offline ? "wifi.slash" : "exclamationmark.triangle.fill")
                Text(message).font(Theme.text).frame(maxWidth: .infinity, alignment: .leading)
                if !store.offline {
                    Button { store.dismissBanner() } label: { Image(systemName: "xmark") }
                        .accessibilityLabel(tr("Close"))
                }
            }
            .foregroundStyle(.white)
            .padding(.horizontal, 14).padding(.vertical, 10)
            .background(store.offline ? Theme.warn : Theme.bad)
            .accessibilityIdentifier("banner")
            .transition(.move(edge: .top).combined(with: .opacity))
        }
    }
}

/// The chats: those pinned first, in the order they were pinned, then a thin line; then channels
/// and agents' direct messages, the latest first, and those with nothing yet last.
struct ChatList: View {
    @Environment(WorkspaceStore.self) private var store
    @Binding var menu: Bool
    @Binding var showing: Destination?
    @State private var search = ""
    @State private var editingAgent: Shown<AgentDraft>?
    @State private var editingChannel: Shown<ChannelDraft>?
    @State private var exported: ExportedFile?

    private struct Row: Identifiable {
        var id: ChannelID
        var at: Timestamp
        /// Channels before agents, when neither has anything yet.
        var order: Int
        var channel: ChannelState
        var agent: AgentState?
    }

    private var rows: [Row] {
        guard let snapshot = store.snapshot else { return [] }
        let query = search.trimmingCharacters(in: .whitespaces).lowercased()
        let matches = { (texts: [String]) in query.isEmpty || texts.contains { $0.lowercased().contains(query) } }
        var rows: [Row] = []
        for channel in snapshot.channels where channel.kind == .group && matches([channel.name, channel.topic]) {
            rows.append(Row(id: channel.id, at: channel.preview?.at ?? -1, order: 0, channel: channel, agent: nil))
        }
        for agent in snapshot.agents where matches([agent.name]) {
            guard let direct = agent.directChannel.flatMap({ snapshot.channel($0) }) else { continue }
            rows.append(Row(id: direct.id, at: direct.preview?.at ?? -1, order: 1, channel: direct, agent: agent))
        }
        return rows.sorted { ($1.at, $0.order) < ($0.at, $1.order) }
    }

    var body: some View {
        let all = rows
        let pins = store.snapshot?.pinned ?? []
        let pinned = all.filter { pins.contains($0.id) }.sorted { (pins.firstIndex(of: $0.id) ?? 0) < (pins.firstIndex(of: $1.id) ?? 0) }
        let rest = all.filter { !pins.contains($0.id) }
        List(selection: Binding(get: { store.selected }, set: { store.open($0) })) {
            // No heading: the pin on each row says it, and a line ends the block.
            if !pinned.isEmpty {
                Section {
                    ForEach(pinned) { row in chatRow(row, pinned: true).listRowSeparator(.hidden) }
                    if !rest.isEmpty {
                        // Untagged, so it can't be selected; a screen reader skips it.
                        Rectangle().fill(Theme.border).frame(height: 1)
                            .listRowInsets(EdgeInsets(top: 4, leading: 20, bottom: 4, trailing: 20))
                            .listRowSeparator(.hidden)
                            .listRowBackground(Color.clear)
                            .accessibilityHidden(true)
                            .accessibilityIdentifier("chats-pinned-end")
                    }
                }
                .listSectionSeparator(.hidden)
            }
            Section {
                ForEach(rest) { row in chatRow(row, pinned: false).listRowSeparator(.hidden) }
            }
            .listSectionSeparator(.hidden)
        }
        .listStyle(.plain)
        // The line after the pins is a row of its own, 4 pt above and below; chat rows are taller.
        .environment(\.defaultMinListRowHeight, 9)
        // The list sits on the window, the chat on the card, as on the desktop.
        .scrollContentBackground(.hidden)
        .background(Theme.window)
        .overlay {
            if store.snapshot == nil {
                ProgressView()
            } else if rows.isEmpty {
                ContentUnavailableView(
                    search.isEmpty ? tr("No agents yet.") : tr("Nothing matches."), systemImage: "bubble.left.and.bubble.right")
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) { Banner().animation(.default, value: store.banner) }
        .searchable(text: $search, prompt: tr("Search"))
        .refreshable { store.refreshSoon() }
        .sheet(item: $editingAgent) { AgentForm(draft: $0.value) }
        .sheet(item: $editingChannel) { ChannelForm(draft: $0.value) }
        .sheet(item: $exported) { ShareSheet(items: [$0.url]).ignoresSafeArea() }
        .navigationTitle(tr("Chats"))
        .toolbar {
            ToolbarItem(placement: .topBarLeading) {
                // On an iPad the list's own bar already has a button with the sidebar's picture.
                Button { menu = true } label: {
                    Label(tr("Menu"), systemImage: UIDevice.current.userInterfaceIdiom == .pad ? "line.3.horizontal" : "sidebar.left")
                }
                    .accessibilityIdentifier("open-menu")
            }
            // How much of each provider's plan is left, once any has said.
            if let usage = store.snapshot?.planInUse, !usage.isEmpty {
                ToolbarItem(placement: .topBarTrailing) {
                    Button { showing = .limits } label: { PlanPill(usage: usage) }
                        .accessibilityIdentifier("open-limits")
                }
            }
            if store.snapshot?.isOwner == true, store.snapshot?.busy == true {
                ToolbarItem(placement: .topBarTrailing) {
                    Button(tr("Stop all"), role: .destructive) { Task { await store.run(.stopAll) } }
                        .accessibilityIdentifier("stop-all")
                }
            }
        }
    }
}

extension ChatList {
    private func chatRow(_ row: Row, pinned: Bool) -> some View {
        ChatRow(channel: row.channel, agent: row.agent, draft: row.id == store.selected ? nil : store.drafts[row.id], pinned: pinned)
            .tag(row.id)
            .listRowBackground(
                RoundedRectangle(cornerRadius: Theme.rowRadius).fill(row.id == store.selected ? Theme.selected : .clear).padding(.horizontal, 8))
            .accessibilityIdentifier("chat-\(row.channel.name)")
            .swipeActions(edge: .leading) {
                Button { Task { await store.pin(row.id, !pinned) } } label: {
                    Label(pinned ? tr("Unpin") : tr("Pin"), systemImage: pinned ? "pin.slash" : "pin")
                }
                .tint(Theme.warn)
            }
            .contextMenu {
                // As the desktop's list: an agent's own chat has the agent's menu, a channel the chat's.
                if let agent = row.agent {
                    AgentMenu(agent: agent) { editingAgent = Shown(value: $0) }
                } else {
                    chatMenu(row.channel)
                }
            }
    }

    /// What can be done with a channel in the list: open it, mark it read, pin it, edit it
    /// (owners), export it.
    @ViewBuilder fileprivate func chatMenu(_ channel: ChannelState) -> some View {
        Button { store.open(channel.id) } label: { Label(tr("Open"), systemImage: "bubble.left") }
        if channel.unread > 0 {
            Button { Task { await store.markChatRead(channel.id) } } label: { Label(tr("Mark as read"), systemImage: "checkmark") }
        }
        if store.snapshot?.isPinned(channel.id) == true {
            Button { Task { await store.pin(channel.id, false) } } label: { Label(tr("Unpin"), systemImage: "pin.slash") }
        } else {
            Button { Task { await store.pin(channel.id, true) } } label: { Label(tr("Pin"), systemImage: "pin") }
        }
        if store.snapshot?.isOwner == true, channel.kind == .group {
            Button { editingChannel = Shown(value: ChannelDraft(channel)) } label: { Label(tr("Edit channel…"), systemImage: "pencil") }
        }
        Button {
            Task {
                let name = channel.kind == .direct ? channel.name : "#" + channel.name
                if let url = await store.exportChat(channel.id, name: name) { exported = ExportedFile(url: url) }
            }
        } label: {
            Label(tr("Export chat…"), systemImage: "doc")
        }
    }
}

/// A row of the list. A chat with something written but not sent says so in its preview's place;
/// a pinned one has a pin before its time.
struct ChatRow: View {
    @Environment(WorkspaceStore.self) private var store
    let channel: ChannelState
    /// The agent whose own chat this is; nil for a channel.
    let agent: AgentState?
    let draft: WorkspaceStore.Draft?
    var pinned = false

    var body: some View {
        let snapshot = store.snapshot
        let busy = agent.map { $0.status.isBusy } ?? !channel.busySessions.isEmpty
        HStack(spacing: 14) {
            face(snapshot)
            VStack(alignment: .leading, spacing: 3) {
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    let name = agent?.name ?? "# \(channel.name)"
                    Text(name).font(Theme.strong).lineLimit(1)
                        .accessibilityLabel(pinned ? trf("{name}, pinned", ["name": name]) : name)
                    Spacer(minLength: 4)
                    if pinned {
                        Image(systemName: "pin").font(.system(size: 11)).foregroundStyle(Theme.faint).accessibilityHidden(true)
                    }
                    if let preview = channel.preview {
                        Text(Clock.short(preview.at)).font(Theme.small).foregroundStyle(.secondary)
                    }
                }
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    // An agent compacting its context says so in place of the latest line.
                    if let agent, channel.sessions.contains(where: { $0.agent == agent.id && $0.compacting }) {
                        Spinner(size: 10)
                        Text(tr("Compacting its context")).font(Theme.small).foregroundStyle(.secondary).lineLimit(1)
                    } else {
                        line(snapshot).font(Theme.small).foregroundStyle(.secondary).lineLimit(2)
                    }
                    Spacer(minLength: 4)
                    if channel.asking {
                        Circle().fill(Theme.warn).frame(width: 9, height: 9).accessibilityLabel(tr("Waits for an answer"))
                    } else if busy {
                        Circle().fill(Theme.info).frame(width: 9, height: 9).accessibilityLabel(tr("working"))
                    }
                    if channel.unread > 0 { CountPill(count: channel.unread) }
                }
            }
        }
        .padding(.vertical, 4)
    }

    @ViewBuilder private func face(_ snapshot: Snapshot?) -> some View {
        if let agent {
            AgentFace(look: agent.face, size: Self.side, busy: agent.status.isBusy)
        } else if channel.members.count == 1 {
            agentFace(channel.members[0], in: snapshot, size: Self.side)
        } else if channel.members.count > 1 {
            cluster(snapshot)
        } else {
            RoundedRectangle(cornerRadius: Theme.cardRadius).fill(Theme.selected).frame(width: Self.side, height: Self.side)
                .overlay { Image(systemName: "number").foregroundStyle(.secondary) }
        }
    }

    /// The avatar's side.
    private static let side: CGFloat = 48

    /// A channel's agents, huddled: two overlapping, three or four in the corners, and past four
    /// the first three with how many more.
    private func cluster(_ snapshot: Snapshot?) -> some View {
        let members = channel.members
        let corners: [Alignment] = members.count == 2 ? [.topLeading, .bottomTrailing] : [.topLeading, .topTrailing, .bottomLeading, .bottomTrailing]
        let size = Self.side * (members.count == 2 ? 0.66 : 0.54)
        let shown = members.count > 4 ? 3 : min(members.count, 4)
        return ZStack {
            ForEach(0..<shown, id: \.self) { index in
                // The third of three sits under the middle of the two above it.
                let corner = members.count == 3 && index == 2 ? Alignment.bottom : corners[index]
                agentFace(members[index], in: snapshot, size: size).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: corner)
            }
            if members.count > 4 {
                Text("+" + String(members.count - 3))
                    .font(.system(size: size * 0.42, weight: .semibold)).monospacedDigit()
                    .frame(width: size, height: size)
                    .background(Theme.selected, in: Circle())
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
            }
        }
        .frame(width: Self.side, height: Self.side)
    }

    private func line(_ snapshot: Snapshot?) -> Text {
        if let draft, !draft.isEmpty {
            // "Draft:" in the accent, so the row doesn't read like any other.
            return Text(tr("Draft:")).fontWeight(.medium).foregroundStyle(.tint) + Text(" " + draft.line)
        }
        let preview = snapshot?.previewLine(channel.preview) ?? ""
        // Agents write Markdown: its marks read better drawn than spelled out.
        if !preview.isEmpty { return Text(inlineMarkdown(preview)) }
        if let agent { return Text(agent.role.isEmpty ? tr("No messages yet") : agent.role) }
        return Text(channel.topic)
    }
}
