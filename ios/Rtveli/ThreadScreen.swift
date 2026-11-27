import RtveliKit
import SwiftUI

/// A thread, pushed over its chat: the message it started from, its history, its agent's row
/// with Stop, and a box that writes into it (Send, Steer, Ask on the side). Or a thread about to
/// start from a message, whose first words start it. Branch review and Merge stay on the desktop.
struct ThreadScreen: View {
    @Environment(WorkspaceStore.self) private var store
    let target: WorkspaceStore.ThreadTarget

    @State private var folds = Folds()
    @State private var position = ScrollPosition(edge: .bottom)
    @State private var renaming = false
    @State private var title = ""
    @State private var deleting = false

    private static let end = "end"

    /// The chat, the message it started from, and its agent.
    private var place: (channel: ChannelID, parent: MessageID, agent: AgentID)? {
        switch target {
        case .thread(let id): store.snapshot?.thread(id).map { ($0.channel, $0.parent, $0.agent) }
        case .new(let channel, let parent, let agent): (channel, parent, agent)
        }
    }

    private var info: ThreadInfo? {
        if case .thread(let id) = target { store.snapshot?.thread(id) } else { nil }
    }

    var body: some View {
        if let place, let base = store.snapshot?.channel(place.channel) {
            content(place, base: base)
        } else {
            ContentUnavailableView(tr("That thread is gone."), systemImage: "bubble.left.and.text.bubble.right")
        }
    }

    @ViewBuilder private func content(_ place: (channel: ChannelID, parent: MessageID, agent: AgentID), base: ChannelState) -> some View {
        let snapshot = store.snapshot
        let info = info
        let channel = info?.inside(base) ?? base
        let name = snapshot?.agentName(place.agent) ?? ""
        let view = info.flatMap { store.threadViews[$0.id] }
        let history = view.map { blocks($0.messages, me: snapshot?.me?.id) } ?? []
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                ParentLine(channel: place.channel, message: place.parent)
                if let info, let view, view.earlier {
                    EarlierRow(loading: store.loadingEarlier) {
                        Task { await store.loadEarlier(thread: info.id) }
                    }
                }
                ForEach(history) { block in
                    BlockView(block: block, channel: channel, thread: info?.id).id(block.id)
                }
                if info == nil {
                    Text(trf("Starts a thread with {name}. The chat stays free.", ["name": name]))
                        .font(Theme.small).foregroundStyle(.secondary)
                }
                if let info {
                    ThreadStrip(thread: info)
                    WorkingRows(channel: channel, thread: info.id)
                }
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
        .overlay {
            if info != nil, view == nil { ProgressView() }
        }
        .safeAreaInset(edge: .top, spacing: 0) { Banner().animation(.default, value: store.banner) }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            VStack(spacing: 0) {
                if let info { ThreadAside(thread: info) }
                if let info { Asks(channel: channel, thread: info.id) }
                ThreadComposer(target: target, name: name, working: info.map(working) ?? false)
            }
            .frame(maxWidth: Theme.column)
            .frame(maxWidth: .infinity)
            .background(Theme.card)
        }
        .navigationTitle(info?.title ?? tr("Reply in thread"))
        .navigationBarTitleDisplayMode(.inline)
        .toolbarBackground(Theme.card, for: .navigationBar)
        .toolbar {
            ToolbarItem(placement: .principal) {
                VStack(spacing: 0) {
                    Text(info?.title ?? tr("Reply in thread")).font(Theme.title).lineLimit(1)
                    if let info, let line = snapshot?.threadPlace(info) {
                        Text(line).font(Theme.small).foregroundStyle(.secondary).lineLimit(1)
                    }
                }
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("thread-header")
            }
            if let info {
                ToolbarItem(placement: .topBarTrailing) { menu(info) }
            }
        }
        .alert(tr("Rename"), isPresented: $renaming) {
            TextField(tr("Title"), text: $title).accessibilityIdentifier("thread-title-field")
            Button(tr("Save")) {
                let title = title.trimmingCharacters(in: .whitespacesAndNewlines)
                if let info, !title.isEmpty, title != info.title {
                    Task { await store.run(.renameThread(thread: info.id, title: title)) }
                }
            }
            Button(tr("Cancel"), role: .cancel) {}
        }
        .confirmationDialog(
            info.map {
                trn($0.replies, "Delete “{title}”? Its {n} message goes too. Its branch stays.", "Delete “{title}”? Its {n} messages go too. Its branch stays.", ["title": $0.title])
            } ?? "",
            isPresented: $deleting, titleVisibility: .visible
        ) {
            Button(tr("Delete"), role: .destructive) {
                guard let info else { return }
                Task {
                    if await store.run(.deleteThread(thread: info.id)) != nil { store.openThread(nil) }
                }
            }
            Button(tr("Cancel"), role: .cancel) {}
        }
        .onAppear { store.markRead() }
    }

    private func working(_ thread: ThreadInfo) -> Bool {
        thread.sessions.first { $0.agent == thread.agent }?.status.isBusy == true
    }

    /// Rename, put away or bring back, and (owners) compact its context and delete. Not while it works.
    private func menu(_ info: ThreadInfo) -> some View {
        Menu {
            Button {
                title = info.title
                renaming = true
            } label: {
                Label(tr("Rename"), systemImage: "pencil")
            }
            .accessibilityIdentifier("thread-rename")
            if info.archived {
                Button {
                    Task { await store.run(.restoreThread(thread: info.id)) }
                } label: {
                    Label(tr("Restore thread"), systemImage: "tray.and.arrow.up")
                }
            } else {
                Button {
                    Task {
                        if await store.run(.archiveThread(thread: info.id)) != nil { store.openThread(nil) }
                    }
                } label: {
                    Label {
                        Text(tr("Archive thread"))
                        if info.isUnderWay { Text(tr("Stop it first.")) }
                    } icon: {
                        Image(systemName: "archivebox")
                    }
                }
                .disabled(info.isUnderWay)
            }
            if store.snapshot?.isOwner == true {
                // The thread's own session: its context, not the main chat's.
                let held = compactHeld(name: store.snapshot?.agentName(info.agent) ?? "", session: info.sessions.first { $0.agent == info.agent }, briefly: true)
                Button {
                    Task { await store.run(.compactAgent(channel: info.channel, agent: info.agent, thread: info.id)) }
                } label: {
                    Label {
                        Text(tr("Compact its context"))
                        if let held { Text(held) }
                    } icon: {
                        Image(systemName: "arrow.down.right.and.arrow.up.left")
                    }
                }
                .disabled(held != nil)
                .accessibilityIdentifier("menu-compact")
                Button(role: .destructive) {
                    deleting = true
                } label: {
                    Label {
                        Text(tr("Delete thread…"))
                        if info.isUnderWay { Text(tr("Stop it first.")) }
                    } icon: {
                        Image(systemName: "trash")
                    }
                }
                .disabled(info.isUnderWay)
            }
        } label: {
            Image(systemName: "ellipsis.circle")
        }
        .accessibilityLabel(tr("More"))
        .accessibilityIdentifier("thread-menu")
    }
}

/// The message the thread started from, compact and muted. Pressing it goes back to the chat.
private struct ParentLine: View {
    @Environment(WorkspaceStore.self) private var store
    let channel: ChannelID
    let message: MessageID

    var body: some View {
        if let parent = store.views[channel]?.messages.first(where: { $0.id == message }) {
            Button {
                store.openThread(nil)
            } label: {
                VStack(alignment: .leading, spacing: 2) {
                    Text(authorName(parent.author)).font(Theme.smallStrong)
                    Text(parent.body.text ?? "").font(Theme.small).lineLimit(3).multilineTextAlignment(.leading)
                }
                .foregroundStyle(.secondary)
                .padding(.horizontal, 12).padding(.vertical, 8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .boxed(Theme.cardRadius)
            }
            .buttonStyle(.plain)
            .accessibilityHint(tr("Back to the chat"))
            .accessibilityIdentifier("thread-parent")
        }
    }
}

/// The thread's own strip: its agent, where it stands, and Stop while work runs or waits there.
private struct ThreadStrip: View {
    @Environment(WorkspaceStore.self) private var store
    let thread: ThreadInfo

    var body: some View {
        let snapshot = store.snapshot
        let name = snapshot?.agentName(thread.agent) ?? ""
        let session = thread.sessions.first { $0.agent == thread.agent }
        if thread.isUnderWay, !(session?.streaming ?? false) || thread.state == .waiting {
            HStack(alignment: .top, spacing: 10) {
                agentFace(thread.agent, in: snapshot, size: 32, busy: thread.state == .working)
                HStack(spacing: 8) {
                    if thread.state == .working { ProgressView().controlSize(.small) }
                    Text(line(name, session))
                    Spacer(minLength: 4)
                    Button(tr("Stop")) { Task { await store.run(.stopThread(thread: thread.id)) } }
                        .buttonStyle(.bordered).controlSize(.small)
                        .accessibilityIdentifier("thread-stop")
                }
                .font(Theme.small).foregroundStyle(.secondary)
                .padding(.horizontal, 12).padding(.vertical, 8)
                .boxed(Theme.cardRadius)
            }
            .accessibilityIdentifier("thread-strip")
        } else if thread.isUnderWay {
            // Its reply streams in above: only Stop.
            HStack {
                Spacer()
                Button(tr("Stop")) { Task { await store.run(.stopThread(thread: thread.id)) } }
                    .buttonStyle(.bordered).controlSize(.small)
                    .accessibilityIdentifier("thread-stop")
            }
        }
    }

    private func line(_ name: String, _ session: SessionState?) -> String {
        switch thread.state {
        case .waiting: return store.snapshot?.threadLine(thread) ?? ""
        case .asking: return trf("{name} asks you something", ["name": name])
        default:
            if session?.compacting == true { return name + " · " + tr("Compacting its context") }
            return session?.status == .starting || session == nil ? name + " · " + tr("Starting") : name + " · " + tr("Working")
        }
    }
}

/// A side question about the thread: the answer as far as it's come, Stop while it comes, and
/// Close, which puts it away. Only the one who asked sees it, and it isn't kept.
private struct ThreadAside: View {
    @Environment(WorkspaceStore.self) private var store
    let thread: ThreadInfo

    var body: some View {
        let snapshot = store.snapshot
        let question = snapshot?.sideQuestions(inThread: thread.id).first
        let refused = store.asideRefused[thread.agent]
        if question != nil || refused != nil {
            let agent = question?.agent ?? thread.agent
            let name = snapshot?.agentName(agent) ?? ""
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 8) {
                    agentFace(agent, in: snapshot, size: 20)
                    Text(trf("Asking {name} on the side", ["name": name])).font(Theme.smallStrong).lineLimit(1)
                    Spacer(minLength: 4)
                    if question?.isAsking == true {
                        Button(tr("Stop")) { Task { await store.run(.stopSideQuestion(agent: agent)) } }
                            .font(Theme.text).foregroundStyle(Theme.muted).buttonStyle(.borderless)
                    }
                    Button {
                        Task { await store.run(.dismissSideQuestion(agent: agent)) }
                    } label: {
                        Image(systemName: "xmark").font(.system(size: 13, weight: .semibold)).foregroundStyle(Theme.muted)
                            .frame(width: 28, height: 28)
                    }
                    .buttonStyle(.borderless)
                    .accessibilityLabel(tr("Close"))
                    .accessibilityHint(tr("The answer isn't kept."))
                }
                if let question {
                    Text(trf("You asked: {question}", ["question": question.question]))
                        .font(Theme.small).foregroundStyle(Theme.muted).lineLimit(1)
                    if question.isAsking, question.answer.isEmpty {
                        HStack(spacing: 6) {
                            ProgressView().controlSize(.mini)
                            Text(tr("Reading the chat…"))
                        }
                        .font(Theme.small).foregroundStyle(Theme.muted)
                    }
                    if !question.answer.isEmpty {
                        ScrollView {
                            MarkdownView(text: question.answer, streaming: question.isAsking).font(Theme.text).lineSpacing(Theme.reading)
                                .textSelection(.enabled)
                                .frame(maxWidth: .infinity, alignment: .leading)
                        }
                        .frame(maxHeight: 220)
                        .fixedSize(horizontal: false, vertical: true)
                    }
                    if let error = question.error { Text(error).font(Theme.small).foregroundStyle(Theme.bad) }
                } else if let refused {
                    Text(refused).font(Theme.small).foregroundStyle(Theme.bad)
                }
            }
            .padding(12)
            .boxed(Theme.cardRadius, fill: Theme.card)
            .shadow(color: .black.opacity(0.12), radius: 10, y: 3)
            .padding(.horizontal, 12).padding(.top, 8)
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("thread-aside")
        }
    }
}

/// The box to write in a thread: Send, Steer while its agent works there, and Ask on the side.
private struct ThreadComposer: View {
    @Environment(WorkspaceStore.self) private var store
    let target: WorkspaceStore.ThreadTarget
    let name: String
    let working: Bool

    @State private var selection: TextSelection?
    @State private var dictator = Dictator()
    @FocusState private var typing: Bool

    private var text: Binding<String> {
        Binding(get: { store.threadDrafts[target] ?? "" }, set: { store.threadDrafts[target] = $0 })
    }

    /// Where the caret is, only while it still points into the text: the box is emptied from
    /// outside when a message goes (as `Composer.caret`).
    private var caret: Binding<TextSelection?> {
        Binding(
            get: {
                guard let selection, case .selection(let range) = selection.indices else { return nil }
                return range.upperBound <= (store.threadDrafts[target] ?? "").endIndex ? selection : nil
            },
            set: { selection = $0 })
    }

    private var canSend: Bool { !(store.threadDrafts[target] ?? "").trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }

    private var isThread: Bool {
        if case .thread = target { true } else { false }
    }

    /// For a member, an agent only owners may ask: the thread is to read, not to write in.
    private var locked: AgentState? { store.snapshot?.ownersOnly(in: target) }

    var body: some View {
        let locked = locked
        let canSend = canSend && locked == nil
        VStack(alignment: .leading, spacing: 6) {
            VStack(alignment: .leading, spacing: 8) {
                TextField(trf("Message {name} in this thread", ["name": name]), text: text, selection: caret,
                          prompt: locked.map { Text(ownersOnlyLine($0)) } ?? (dictator.state.isListening ? Text(tr("Listening…")) : nil), axis: .vertical)
                    .font(Theme.text)
                    .disabled(locked != nil)
                    .lineLimit(1...6)
                    .focused($typing)
                    .onKeyPress(.return, phases: .down) { press in
                        guard !press.modifiers.contains(.shift) else { return .ignored }
                        if press.modifiers.contains(.command) {
                            steer()
                        } else if press.modifiers.contains(.option) {
                            askAside()
                        } else {
                            send()
                        }
                        return .handled
                    }
                    .accessibilityIdentifier("thread-composer")
                HStack(spacing: 6) {
                    if isThread, locked == nil {
                        Button(action: askAside) {
                            Image(systemName: "questionmark.bubble").font(.system(size: 15)).foregroundStyle(Theme.muted)
                                .frame(width: 30, height: 30)
                        }
                        .buttonStyle(.borderless)
                        .disabled(!canSend)
                        .accessibilityLabel(tr("Ask on the side"))
                        .accessibilityHint(trf("Ask {name} on the side about this thread: only you see the answer", ["name": name]))
                        .accessibilityIdentifier("thread-aside-send")
                    }
                    Spacer(minLength: 0)
                    if working {
                        Button(action: steer) {
                            Label(tr("Steer"), systemImage: "arrow.turn.down.right")
                                .font(Theme.text).foregroundStyle(Theme.accentInk)
                                .opacity(canSend ? 1 : 0.45)
                        }
                        .buttonStyle(.borderless)
                        .disabled(!canSend)
                        .accessibilityHint(trf("Add this to what {name} is doing now, without stopping it", ["name": name]))
                        .accessibilityIdentifier("thread-steer")
                    }
                    if locked == nil {
                        DictateButton(dictator: dictator, box: text, caret: caret)
                            .accessibilityIdentifier("thread-dictate")
                    }
                    Button(action: send) {
                        Image(systemName: "arrow.up").font(.system(size: 14, weight: .semibold)).foregroundStyle(.white)
                            .frame(width: 30, height: 30)
                            .background(Theme.accentFill, in: Circle())
                            .opacity(canSend ? 1 : 0.45)
                    }
                    .disabled(!canSend)
                    .accessibilityLabel(tr("Send"))
                    .accessibilityIdentifier("thread-send")
                }
            }
            .padding(.leading, 14).padding(.trailing, 8).padding(.top, 12).padding(.bottom, 8)
            .boxed(Theme.cardRadius)
            .contentShape(Rectangle())
            .onTapGesture { typing = true }
            DictationHint(dictator: dictator)
            Text(note).font(Theme.small).foregroundStyle(store.threadHint?.target == target ? Theme.warn : Theme.faint)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, 4)
        }
        .padding(.horizontal, 12).padding(.top, 8).padding(.bottom, 8)
        .onChange(of: target) { dictator.abort() }
        .onDisappear { dictator.abort() }
    }

    private var note: String {
        if let hint = store.threadHint, hint.target == target { return hint.text }
        if let locked { return ownersOnlyLine(locked) }
        if working {
            return trf("{name} is working here: Send puts this in the queue, Steer adds it to the work under way.", ["name": name])
        }
        return trf("Goes to {name} in this thread.", ["name": name])
    }

    private func send() {
        guard canSend, locked == nil else { return }
        selection = nil
        Task { await store.send(in: target) }
    }

    private func steer() {
        guard canSend, locked == nil else { return }
        selection = nil
        Task { await store.steer(in: target) }
    }

    private func askAside() {
        guard canSend, locked == nil, case .thread(let id) = target else { return }
        typing = false
        Task { await store.askAside(in: id) }
    }
}
