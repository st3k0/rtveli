import RtveliKit
import SwiftUI

/// The workspace: the list of chats beside the open one on an iPad, a stack on an iPhone.
struct WorkspaceView: View {
    @Environment(WorkspaceStore.self) private var store
    @State private var settings = false

    var body: some View {
        NavigationSplitView {
            ChatList(settings: $settings)
        } detail: {
            if let channel = store.channel {
                // A chat of its own each time, so one chat's scrolling and folds don't leak into the next.
                ChatView(channel: channel).id(channel.id)
            } else {
                ContentUnavailableView {
                    Label(tr("No chat open"), systemImage: "bubble.left.and.bubble.right")
                } description: {
                    Text(tr("Choose a channel or an agent from the list."))
                }
            }
        }
        .sheet(isPresented: $settings) { SettingsView() }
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
                Text(message).font(.callout).frame(maxWidth: .infinity, alignment: .leading)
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

/// The chats: channels and agents' direct messages, the latest first; those with nothing yet last.
struct ChatList: View {
    @Environment(WorkspaceStore.self) private var store
    @Binding var settings: Bool
    @State private var search = ""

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
        let rows = rows
        List(selection: Binding(get: { store.selected }, set: { store.open($0) })) {
            ForEach(rows) { row in
                ChatRow(channel: row.channel, agent: row.agent, draft: row.id == store.selected ? nil : store.drafts[row.id])
                    .tag(row.id)
                    .accessibilityIdentifier("chat-\(row.channel.name)")
            }
        }
        .listStyle(.plain)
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
        .navigationTitle(tr("Chats"))
        .toolbar {
            ToolbarItem(placement: .topBarLeading) {
                Button { settings = true } label: { Label(tr("Settings"), systemImage: "gearshape") }
                    .accessibilityIdentifier("open-settings")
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

/// A row of the list. A chat with something written but not sent says so in its preview's place.
struct ChatRow: View {
    @Environment(WorkspaceStore.self) private var store
    let channel: ChannelState
    /// The agent whose own chat this is; nil for a channel.
    let agent: AgentState?
    let draft: WorkspaceStore.Draft?

    var body: some View {
        let snapshot = store.snapshot
        let busy = agent.map { $0.status.isBusy } ?? !channel.busySessions.isEmpty
        HStack(spacing: 12) {
            face(snapshot)
            VStack(alignment: .leading, spacing: 3) {
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Text(agent?.name ?? "# \(channel.name)").font(.headline).lineLimit(1)
                    Spacer(minLength: 4)
                    if let preview = channel.preview {
                        Text(Clock.short(preview.at)).font(.caption).foregroundStyle(.secondary)
                    }
                }
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    line(snapshot).font(.subheadline).foregroundStyle(.secondary).lineLimit(2)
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
            AgentFace(look: agent.face, size: 40, busy: agent.status.isBusy)
        } else if channel.members.count == 1 {
            agentFace(channel.members[0], in: snapshot, size: 40)
        } else if channel.members.count > 1 {
            // Two of its agents, overlapping.
            ZStack {
                agentFace(channel.members[0], in: snapshot, size: 27).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                agentFace(channel.members[1], in: snapshot, size: 27).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
            }
            .frame(width: 40, height: 40)
        } else {
            RoundedRectangle(cornerRadius: 10).fill(Theme.tone).frame(width: 40, height: 40)
                .overlay { Image(systemName: "number").foregroundStyle(.secondary) }
        }
    }

    private func line(_ snapshot: Snapshot?) -> Text {
        if let draft, !draft.isEmpty {
            let words = draft.text.split(whereSeparator: \.isWhitespace).joined(separator: " ")
            return Text(tr("Draft") + ": ").fontWeight(.semibold) + Text(words.isEmpty ? draft.attachments.map(\.name).joined(separator: ", ") : words)
        }
        let preview = snapshot?.previewLine(channel.preview) ?? ""
        // Agents write Markdown: its marks read better drawn than spelled out.
        if !preview.isEmpty { return Text(inlineMarkdown(preview)) }
        if let agent { return Text(agent.role.isEmpty ? tr("No messages yet") : agent.role) }
        return Text(channel.topic)
    }
}
