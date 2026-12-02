import Foundation
import Observation

/// Everything the app's views show, and everything they can do. Views read it and call its
/// actions; they never change state themselves (the desktop app's rule for `App`).
///
/// It follows a server as the web client does (`refresh` in `app.js`): the events socket says
/// when something may have changed, and the store then fetches the state and the open chat's
/// messages. A reply streaming in is one message whose text grows.
@MainActor
@Observable
public final class WorkspaceStore {
    public enum Phase: Equatable, Sendable {
        case signedOut
        /// Checking a link that was just given.
        case connecting
        case ready
    }

    /// A server to talk to: its API and its events.
    public struct Connection: Sendable {
        public var api: any WorkspaceAPI
        public var events: any EventSource

        public init(api: any WorkspaceAPI, events: any EventSource) {
            self.api = api
            self.events = events
        }

        public static func live(_ link: InviteLink) -> Connection {
            Connection(api: APIClient(link: link), events: WebSocketEvents(link: link))
        }
    }

    /// What's being written in a chat, kept while another is open, and on this phone between
    /// launches (`DraftsFile`).
    public struct Draft: Equatable, Sendable {
        public var text = ""
        public var replyingTo: ReplyTarget?
        public var attachments: [Attachment] = []
        /// A model for this message alone, while it goes to one agent (nil: the agent's own).
        public var model: String?
        /// The agents it goes to propose a plan and wait for approval before they act.
        public var plan = false
        /// Asking several: the agents it goes to at once, each on its own (nil: not asking several).
        public var several: [AgentID]?

        public init() {}

        public var isEmpty: Bool {
            text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && replyingTo == nil && attachments.isEmpty
        }

        /// Whether there's something to send: words or files.
        public var canSend: Bool {
            !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || !attachments.isEmpty
        }

        /// What its chat's row says after "Draft:": its words on one line, else its files, else
        /// whom it answers.
        public var line: String {
            let words = text.split(whereSeparator: \.isWhitespace).joined(separator: " ")
            if !words.isEmpty { return words }
            if !attachments.isEmpty { return attachments.map(\.name).joined(separator: ", ") }
            return replyingTo.map { trf("Replying to {name}", ["name": $0.author]) } ?? ""
        }
    }

    /// What a thread screen shows: a thread, or one about to start from `parent` with `agent`.
    public enum ThreadTarget: Hashable, Sendable {
        case thread(ThreadID)
        case new(channel: ChannelID, parent: MessageID, agent: AgentID)
    }

    /// The message a draft answers.
    public struct ReplyTarget: Equatable, Sendable {
        public var message: MessageID
        public var author: String
        /// The start of what they said, on one line.
        public var text: String
        /// The agent who wrote it, who a reply that names no one goes to.
        public var agent: AgentID?
    }

    // What views read

    public private(set) var phase: Phase = .signedOut
    public private(set) var link: InviteLink?
    public private(set) var snapshot: Snapshot?
    /// The chat being looked at.
    public private(set) var selected: ChannelID?
    /// Each chat's messages, as far as they were fetched.
    public private(set) var views: [ChannelID: ChannelView] = [:]
    /// What's held of each thread's messages, as `views` holds a chat's.
    public private(set) var threadViews: [ThreadID: ChannelView] = [:]
    /// The thread shown over the open chat, or one about to start from a message.
    public private(set) var threadOpen: ThreadTarget?
    /// What's being written in each thread (or thread about to start).
    public var threadDrafts: [ThreadTarget: String] = [:]
    /// A line under a thread's box saying why what was written didn't go.
    public private(set) var threadHint: (target: ThreadTarget, text: String)?
    /// The server can't be reached; it is being tried again.
    public private(set) var offline = false
    /// Something went wrong, in words: a refused command, or the server out of reach.
    public private(set) var banner: String?
    /// Why signing in didn't work, or why the app signed out.
    public private(set) var signInError: String?
    /// A note under the composer of one chat: nobody was mentioned.
    public private(set) var hint: (channel: ChannelID, text: String)?
    public var drafts: [ChannelID: Draft] = [:]
    /// Side questions' cards opened in each chat that haven't been asked yet (the server holds
    /// those that have), and the one in front: in memory, as the other clients keep them.
    public private(set) var asidesOpen: [ChannelID: [AgentID]] = [:]
    public private(set) var asideFront: [ChannelID: AgentID] = [:]
    /// Why the server refused a side question just asked, by agent.
    public private(set) var asideRefused: [AgentID: String] = [:]
    /// The agents asked on the side, the latest last, as asked here (the server doesn't say when).
    @ObservationIgnored private var asideRecent: [AgentID] = []
    public private(set) var loadingEarlier = false
    /// Files on their way to the server.
    public private(set) var uploading = 0
    /// The files that can be mentioned in each chat, once asked for.
    public private(set) var files: [ChannelID: [String]] = [:]
    /// What was spent lately, once asked for (`loadUsage`): the report the Usage page shows.
    public private(set) var usage: UsageReport?
    /// The period the Usage page's switch is on: the one asked for last, or the one an older
    /// server answered with instead.
    public private(set) var usageRange = UsageRange.month
    /// Why the last ask for usage failed; nil once one arrives.
    public private(set) var usageError: String?
    /// What the last thirty days spent, for the drawer's row: kept while the Usage page looks at
    /// another period.
    public private(set) var monthSpend: Spend?
    /// Counts the asks for usage, so the answer to an earlier one (the period changed since) is dropped.
    @ObservationIgnored private var usageAsked = 0
    /// The Marketplace's catalog, once asked for (`loadCatalog`).
    public private(set) var catalog: Catalog?
    /// What's new, as Markdown, once asked for (`loadWhatsNew`).
    public private(set) var whatsNew: String?
    public private(set) var languages: [Language] = [.english]
    /// The language in use. Views that read it are drawn again when it changes.
    public private(set) var languageID = "en"

    /// Whether the person is looking at the app. While they are, the open chat is read; while
    /// they aren't, they're told what happens through `onAlert`.
    public var isLooking = true {
        didSet { if isLooking, !oldValue { markRead() } }
    }
    /// Shows an alert to someone who isn't looking (a notification).
    @ObservationIgnored public var onAlert: (@MainActor (Alert) -> Void)?

    // What it works with

    @ObservationIgnored private let credentials: any CredentialStore
    @ObservationIgnored private let connect: @Sendable (InviteLink) -> Connection
    @ObservationIgnored private let wordsCache: WordsCache?
    @ObservationIgnored private let draftsFile: DraftsFile?
    /// The workspace whose drafts `drafts` holds, as `draftsFile` names it: nil until the state
    /// says who you are.
    @ObservationIgnored private var draftsKey: String?
    @ObservationIgnored private var api: (any WorkspaceAPI)?
    @ObservationIgnored private var listening: Task<Void, Never>?
    @ObservationIgnored private var loop: RefreshLoop?
    /// Which sign-in this is: answers that come back after signing out (or in again) are dropped.
    @ObservationIgnored private var session = 0
    @ObservationIgnored private var watch = NotificationWatch()
    /// The last message each chat was marked read at.
    @ObservationIgnored private var marked: [ChannelID: MessageID] = [:]
    @ObservationIgnored private var markedThreads: [ThreadID: MessageID] = [:]
    /// A chat just made (a fork), to open as soon as the state has it.
    @ObservationIgnored private var opening: ChannelID?
    @ObservationIgnored private var pictures: [AttachmentID: Task<Data?, Never>] = [:]
    /// Diagrams and maths being drawn, with how many views wait for each; and those drawn, the
    /// last few megabytes of them (nil: they don't draw).
    @ObservationIgnored private var drawings: [RenderRequest: (task: Task<Drawing?, Never>, waiting: Int)] = [:]
    @ObservationIgnored private var drawn = DrawingCache()
    /// Drawings being asked for, and those waiting their turn: the server draws two at a time.
    @ObservationIgnored private var drawingNow = 0
    @ObservationIgnored private var drawingQueue: [(id: UUID, turn: CheckedContinuation<Bool, Never>)] = []
    /// When the server said to wait: nothing is asked before then.
    @ObservationIgnored private var drawingPausedUntil = ContinuousClock.now
    @ObservationIgnored private var chosenLanguage: String?
    @ObservationIgnored private var systemLanguages: [String] = []

    public init(
        credentials: any CredentialStore = KeychainCredentialStore(),
        wordsCache: WordsCache? = WordsCache(),
        draftsFile: DraftsFile? = DraftsFile(),
        connect: @escaping @Sendable (InviteLink) -> Connection = Connection.live
    ) {
        self.credentials = credentials
        self.wordsCache = wordsCache
        self.draftsFile = draftsFile
        self.connect = connect
    }

    // Signing in and out

    /// Carry on with the link kept from last time, if there is one.
    public func start() {
        guard phase == .signedOut, let link = credentials.load() else { return }
        begin(link, connect(link), snapshot: nil)
    }

    /// Sign in with a link as pasted, scanned or opened.
    public func signIn(_ text: String) async {
        let link: InviteLink
        do {
            link = try InviteLink(parsing: text)
        } catch {
            signInError = tr("That isn't an invite link. One looks like https://rtveli.example.com/#token=…")
            return
        }
        guard link.isReachable else {
            signInError = APIError.insecureHost.message
            return
        }
        if phase == .ready { end() }
        signInError = nil
        phase = .connecting
        let connection = connect(link)
        switch await attempt({ () async throws(APIError) in try await connection.api.state() }) {
        case .success(let snapshot):
            credentials.save(link)
            begin(link, connection, snapshot: snapshot)
        case .failure(let error):
            phase = .signedOut
            signInError = error == .offline ? trf("Can't reach {host}. Check the address, and that this phone is on the same network.", ["host": link.host]) : error.message
        }
    }

    /// Forget the link and everything fetched with it.
    public func signOut(_ message: String? = nil) {
        end()
        credentials.clear()
        signInError = message
    }

    private func begin(_ link: InviteLink, _ connection: Connection, snapshot: Snapshot?) {
        session += 1
        self.link = link
        api = connection.api
        phase = .ready
        watch = NotificationWatch()
        if let snapshot { apply(snapshot) }
        let loop = RefreshLoop { [weak self] in await self?.refresh() }
        self.loop = loop
        loop.start()
        loop.request()
        let signals = connection.events.signals()
        listening = Task { [weak self] in
            for await signal in signals {
                guard let self else { return }
                switch signal {
                case .changed: self.loop?.request()
                case .lost: break
                case .unauthorized: self.signOut(tr("This link no longer works. Ask for a new one."))
                }
            }
        }
        Task { await loadLanguage() }
    }

    private func end() {
        keepDrafts()
        draftsKey = nil
        session += 1
        listening?.cancel()
        listening = nil
        loop?.stop()
        loop = nil
        api = nil
        link = nil
        snapshot = nil
        selected = nil
        views = [:]
        threadViews = [:]
        threadOpen = nil
        threadDrafts = [:]
        threadHint = nil
        markedThreads = [:]
        drafts = [:]
        files = [:]
        usage = nil
        usageRange = .month
        usageError = nil
        monthSpend = nil
        marked = [:]
        opening = nil
        pictures = [:]
        for fetching in drawings.values { fetching.task.cancel() }
        drawings = [:]
        drawn.removeAll()
        offline = false
        banner = nil
        hint = nil
        uploading = 0
        loadingEarlier = false
        phase = .signedOut
    }

    // Following the server

    /// Fetch the state, then the open chat's messages. Called by the loop; views ask with
    /// `refreshSoon`.
    func refresh() async {
        guard let api else { return }
        let session = session
        let result = await attempt { () async throws(APIError) -> (Snapshot, ChannelMessages?, ChannelMessages?) in
            let snapshot = try await api.state()
            let open = self.selected.flatMap { id in snapshot.channel(id) != nil ? id : nil }
            guard let open else { return (snapshot, nil, nil) }
            let messages = try await self.fetchMessages(api, open)
            guard case .thread(let thread)? = self.threadOpen, snapshot.thread(thread) != nil else { return (snapshot, messages, nil) }
            return (snapshot, messages, try await self.fetchMessages(api, thread: thread))
        }
        guard session == self.session else { return }
        switch result {
        case .success(let (snapshot, messages, inThread)):
            apply(snapshot)
            if let messages { merge(messages) }
            if let inThread { merge(thread: inThread) }
            // Back after losing the server: its banner goes (a command's stays until the next command).
            if offline { banner = nil }
            offline = false
            let alerts = watch.alerts(for: snapshot)
            if !isLooking { alerts.forEach { onAlert?($0) } }
            markRead()
        case .failure(.unauthorized(let message)):
            signOut(message)
        case .failure(let error):
            offline = true
            banner = error.message
        }
    }

    public func refreshSoon() {
        loop?.request()
    }

    private func apply(_ snapshot: Snapshot) {
        if snapshot != self.snapshot { self.snapshot = snapshot }
        if let opening, snapshot.channel(opening) != nil {
            self.opening = nil
            selected = opening
            // Its messages come with the next pass.
            loop?.request()
        }
        if let selected, snapshot.channel(selected) == nil { self.selected = nil }
        // A thread deleted (or its chat gone) closes, and what was held of it goes.
        let threads = Set(snapshot.threads.map(\.id))
        for id in threadViews.keys where !threads.contains(id) { threadViews[id] = nil }
        switch threadOpen {
        case .thread(let id)? where !threads.contains(id): threadOpen = nil
        case .new(let channel, _, _)? where snapshot.channel(channel) == nil: threadOpen = nil
        default: break
        }
        if draftsKey == nil, let me = snapshot.me, let link {
            restoreDrafts(DraftsFile.workspace(server: link.server, person: me.id))
        }
        // Chats that are gone take what was held of them along, their drafts too.
        let known = Set(snapshot.channels.map(\.id))
        for id in views.keys where !known.contains(id) { views[id] = nil }
        let gone = drafts.keys.filter { !known.contains($0) }
        for id in drafts.keys where !known.contains(id) || drafts[id]?.isEmpty == true && id != selected { drafts[id] = nil }
        if !gone.isEmpty { keepDrafts() }
    }

    // Drafts kept on this phone

    /// Keep what's being written, to find it again after the app is closed. Called as the app
    /// leaves the screen, and when a draft goes (sent, or its chat deleted).
    public func keepDrafts() {
        guard let draftsKey, let draftsFile else { return }
        draftsFile.save(drafts, workspace: draftsKey)
    }

    /// This workspace's kept drafts, back in their chats, unless one was started meanwhile.
    private func restoreDrafts(_ key: String) {
        draftsKey = key
        guard let kept = draftsFile?.load(workspace: key), !kept.isEmpty else { return }
        for (channel, draft) in kept where drafts[channel] == nil { drafts[channel] = draft }
        let session = session
        Task { await checkDrafts(session) }
    }

    /// What a kept draft refers to may be gone since: a reply to a deleted message, a file the
    /// server no longer has. Both are dropped quietly; what can't be checked now stays.
    private func checkDrafts(_ session: Int) async {
        guard let api else { return }
        var goneReplies: Set<MessageID> = []
        for (channel, draft) in drafts {
            guard let reply = draft.replyingTo else { continue }
            guard case .success(let answer) = await attempt({ () async throws(APIError) in try await api.messages(channel: channel, seen: nil) })
            else { continue }
            // Only what's loaded can be missed: an older message may be further back.
            let first = answer.messages.first?.id
            if !answer.messages.contains(where: { $0.id == reply.message }), !answer.earlier || first.map({ reply.message >= $0 }) ?? true {
                goneReplies.insert(reply.message)
            }
        }
        var goneFiles: Set<AttachmentID> = []
        for id in Set(drafts.values.flatMap { $0.attachments.map(\.id) }) {
            if case .success(false) = await attempt({ () async throws(APIError) in try await api.attachmentExists(id) }) { goneFiles.insert(id) }
        }
        guard session == self.session, !goneReplies.isEmpty || !goneFiles.isEmpty else { return }
        for (channel, var draft) in drafts {
            if let reply = draft.replyingTo, goneReplies.contains(reply.message) { draft.replyingTo = nil }
            draft.attachments.removeAll { goneFiles.contains($0.id) }
            if draft != drafts[channel] { drafts[channel] = draft.isEmpty && channel != selected ? nil : draft }
        }
        keepDrafts()
    }

    /// A channel's messages: what changed since what's held, or (when the server started over)
    /// everything again.
    private func fetchMessages(_ api: any WorkspaceAPI, _ channel: ChannelID) async throws(APIError) -> ChannelMessages {
        let held = views[channel]
        let answer = try await api.messages(channel: channel, seen: held?.seen)
        if answer.complete || held?.merging(answer) != nil { return answer }
        return try await api.messages(channel: channel, seen: nil)
    }

    /// A thread's messages, as `fetchMessages` fetches a chat's.
    private func fetchMessages(_ api: any WorkspaceAPI, thread: ThreadID) async throws(APIError) -> ChannelMessages {
        let held = threadViews[thread]
        let answer = try await api.messages(thread: thread, seen: held?.seen)
        if answer.complete || held?.merging(answer) != nil { return answer }
        return try await api.messages(thread: thread, seen: nil)
    }

    private func merge(thread answer: ChannelMessages) {
        guard let thread = answer.thread else { return }
        let fresh = threadViews[thread]?.merging(answer) ?? (answer.complete ? ChannelView(answer) : nil)
        if let fresh, fresh != threadViews[thread] { threadViews[thread] = fresh }
    }

    private func merge(_ answer: ChannelMessages) {
        let fresh = views[answer.channel]?.merging(answer) ?? (answer.complete ? ChannelView(answer) : nil)
        if let fresh, fresh != views[answer.channel] { views[answer.channel] = fresh }
    }

    // Chats

    /// Look at a chat (nil: none, the list).
    public func open(_ channel: ChannelID?) {
        guard channel != selected else { return }
        selected = channel
        threadOpen = nil
        if channel != nil { loop?.request() }
    }

    /// The open chat, as the state has it.
    public var channel: ChannelState? {
        selected.flatMap { snapshot?.channel($0) }
    }

    /// Older messages of a chat, a page in front of those held.
    public func loadEarlier(_ channel: ChannelID) async {
        guard let api, !loadingEarlier, let view = views[channel], view.earlier, let before = view.messages.first?.id
        else { return }
        loadingEarlier = true
        defer { loadingEarlier = false }
        let session = session
        let result = await attempt { () async throws(APIError) in try await api.earlier(channel: channel, before: before) }
        guard session == self.session else { return }
        switch result {
        case .success(let page):
            if var now = views[channel], now.prepend(page, before: before) { views[channel] = now }
        case .failure(let error): fail(error)
        }
    }

    /// The open chat is read up to its last message, while the person is looking.
    public func markRead() {
        markThreadRead()
        guard isLooking, let api, let channel, channel.unread > 0, let last = views[channel.id]?.messages.last?.id,
            marked[channel.id] ?? -1 < last
        else { return }
        marked[channel.id] = last
        let id = channel.id
        Task {
            // Quietly: a chat that stays unread a moment longer is no one's trouble.
            _ = await attempt { () async throws(APIError) in try await api.run(.markRead(channel: id, message: last)) }
            loop?.request()
        }
    }

    // Commands

    /// Ask the server to do something. Its refusal shows as the banner; nil then.
    @discardableResult
    public func run(_ command: Command) async -> Outcome? {
        guard let api else { return nil }
        let session = session
        let result = await attempt { () async throws(APIError) in try await api.run(command) }
        guard session == self.session else { return nil }
        switch result {
        case .success(let outcome):
            banner = nil
            loop?.request()
            return outcome
        case .failure(let error):
            fail(error)
            return nil
        }
    }

    /// Run what the box in `channel` sends. The core's refusal for an agent only owners may ask
    /// ("Only owners may ask Rusa.") shows under the box, where the words come back; anything
    /// else over the screen, as `run` does.
    private func run(_ command: Command, refusedIn channel: ChannelID) async -> Outcome? {
        guard let api else { return nil }
        let session = session
        let result = await attempt { () async throws(APIError) in try await api.run(command) }
        guard session == self.session else { return nil }
        switch result {
        case .success(let outcome):
            banner = nil
            loop?.request()
            return outcome
        case .failure(.refused(let message)) where message.hasPrefix("Only owners may ask "):
            hint = (channel, message)
            return nil
        case .failure(let error):
            fail(error)
            return nil
        }
    }

    /// For a member: the agent only owners may ask that `draft` would reach in `channel`.
    private func ownersOnly(in channel: ChannelID, draft: Draft) -> AgentState? {
        guard let snapshot, let state = snapshot.channel(channel) else { return nil }
        return snapshot.ownersOnly(in: state, draft: draft)
    }

    private func fail(_ error: APIError) {
        if case .unauthorized(let message) = error {
            signOut(message)
        } else {
            banner = error.message
        }
    }

    public func dismissBanner() {
        banner = nil
    }

    /// Send what's written in a chat: to the agents it names, or (asking several) to each of
    /// those picked at once. The box clears at once; if the server refuses the message, it comes
    /// back.
    public func send(in channel: ChannelID) async {
        guard let draft = drafts[channel], draft.canSend else { return }
        if let locked = ownersOnly(in: channel, draft: draft) {
            hint = (channel, ownersOnlyLine(locked))
            return
        }
        let text = draft.text.trimmingCharacters(in: .whitespacesAndNewlines)
        drafts[channel] = nil
        hint = nil
        let attachments = draft.attachments.map(\.id)
        let command: Command
        if let several = draft.several, several.count >= 2 {
            command = .sendAttempts(channel: channel, text: text, attachments: attachments, agents: several)
        } else {
            // A model picked earlier counts only while the message still goes to one agent.
            let one = snapshot.flatMap { snapshot in
                snapshot.channel(channel).flatMap { chipAgent(in: $0, text: text, replyingTo: draft.replyingTo, snapshot: snapshot) }
            }
            command = .send(
                channel: channel, text: text, attachments: attachments, replyTo: draft.replyingTo?.message,
                model: one == nil ? nil : draft.model, plan: draft.plan)
        }
        // Sent, the draft goes; a refusal brings it back.
        keepDrafts()
        let outcome = await run(command, refusedIn: channel)
        guard let outcome else {
            // What was typed since stays; the rest of what didn't go comes back around it.
            var now = drafts[channel] ?? Draft()
            if now.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { now.text = text }
            if now.replyingTo == nil { now.replyingTo = draft.replyingTo }
            if now.attachments.isEmpty { now.attachments = draft.attachments }
            if now.model == nil { now.model = draft.model }
            if !now.plan { now.plan = draft.plan }
            if now.several == nil { now.several = draft.several }
            if snapshot?.channel(channel) != nil { drafts[channel] = now }
            keepDrafts()
            return
        }
        if case .sent(let to) = outcome, to.isEmpty, snapshot?.channel(channel)?.kind == .group {
            hint = (channel, tr("No agent was mentioned, so nobody will answer. Type @ and a name, or @all."))
        }
    }

    /// Send what's written in a chat as steering: into the turn its one agent is on, which carries
    /// on with it in mind. Where nothing runs to steer it's sent as usual. Refused, the words come
    /// back to the box with why under it.
    public func steer(in channel: ChannelID) async {
        guard let snapshot, let state = snapshot.channel(channel), let draft = drafts[channel], draft.canSend else { return }
        guard let steering = snapshot.steering(in: state, draft: draft) else { return await send(in: channel) }
        if let locked = snapshot.ownersOnly(in: state, draft: draft) {
            hint = (channel, ownersOnlyLine(locked))
            return
        }
        if case .step = steering {
            hint = (channel, tr("You can't steer a workflow step. Send puts this in the queue."))
            return
        }
        if let why = steering.why(snapshot) {
            hint = (channel, why)
            return
        }
        guard let api else { return }
        let name = snapshot.agentName(steering.agent)
        let text = draft.text.trimmingCharacters(in: .whitespacesAndNewlines)
        drafts[channel] = nil
        hint = nil
        let command = Command.steer(
            channel: channel, text: text, attachments: draft.attachments.map(\.id), replyTo: draft.replyingTo?.message)
        keepDrafts()
        let session = session
        let result = await attempt { () async throws(APIError) in try await api.run(command) }
        guard session == self.session else { return }
        switch result {
        case .success:
            banner = nil
            loop?.request()
        case .failure(.unauthorized(let message)):
            signOut(message)
        case .failure(let error):
            hint = (channel, trf("Couldn't steer {name}: {reason}", ["name": name, "reason": error.message]))
            var now = drafts[channel] ?? Draft()
            if now.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { now.text = text }
            if now.replyingTo == nil { now.replyingTo = draft.replyingTo }
            if now.attachments.isEmpty { now.attachments = draft.attachments }
            if self.snapshot?.channel(channel) != nil { drafts[channel] = now }
            keepDrafts()
        }
    }

    // Side questions: ask an agent about a chat without adding to it. Only the one who asks sees
    // the answer, on a card over the composer, and it isn't kept.

    /// The agents with a card in `channel`: those asked (the server's), then those opened here.
    public func asideAgents(in channel: ChannelID) -> [AgentID] {
        var out = snapshot?.sideQuestions(in: channel).map(\.agent) ?? []
        for id in asidesOpen[channel] ?? [] where !out.contains(id) { out.append(id) }
        // Only agents still in the chat.
        let members = snapshot?.channel(channel)?.members ?? []
        return out.filter { members.contains($0) }
    }

    /// The agent whose card shows in `channel`, if any: the one brought to the front, otherwise
    /// the one asked most lately.
    public func shownAside(in channel: ChannelID) -> AgentID? {
        let agents = asideAgents(in: channel)
        if let front = asideFront[channel], agents.contains(front) { return front }
        let recent = { (id: AgentID) in self.asideRecent.firstIndex(of: id) ?? -1 }
        return agents.reduce(nil) { best, id in best.map { recent(id) >= recent($0) ? id : $0 } ?? id }
    }

    /// Open `agent`'s card: in the open chat if it's there, otherwise in its own chat, which
    /// opens. A card it has already comes to the front. Returns the chat it's in.
    @discardableResult
    public func openAside(_ agent: AgentID) -> ChannelID? {
        let here = channel.flatMap { $0.members.contains(agent) ? $0.id : nil }
        guard let target = here ?? snapshot?.agent(agent)?.directChannel else { return nil }
        if target != selected { open(target) }
        if !(asidesOpen[target] ?? []).contains(agent) { asidesOpen[target, default: []].append(agent) }
        asideFront[target] = agent
        return target
    }

    /// Bring another card in `channel` to the front.
    public func frontAside(_ agent: AgentID, in channel: ChannelID) {
        asideFront[channel] = agent
    }

    /// Ask `agent`, on the side, about `channel`. A refusal shows on its card.
    public func askAside(_ agent: AgentID, in channel: ChannelID, text: String) async {
        let text = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let api, !text.isEmpty else { return }
        asideRefused[agent] = nil
        asideRecent.removeAll { $0 == agent }
        asideRecent.append(agent)
        if !(asidesOpen[channel] ?? []).contains(agent) { asidesOpen[channel, default: []].append(agent) }
        asideFront[channel] = agent
        let session = session
        let result = await attempt { () async throws(APIError) in
            try await api.run(.askSideQuestion(channel: channel, agent: agent, text: text))
        }
        guard session == self.session else { return }
        switch result {
        case .success: loop?.request()
        case .failure(.unauthorized(let message)): signOut(message)
        case .failure(let error): asideRefused[agent] = error.message
        }
    }

    /// Ask on the side from the box: what's written is asked of the one agent it goes to, and the
    /// box clears. Returns that agent, whose card is open now; nil when it goes to several or none.
    @discardableResult
    public func askAsideFromComposer(in channel: ChannelID) async -> AgentID? {
        guard let snapshot, let state = snapshot.channel(channel) else { return nil }
        guard drafts[channel]?.several == nil else {
            hint = (channel, tr("Ask on the side needs one agent: type @ and a name."))
            return nil
        }
        let draft = drafts[channel] ?? Draft()
        guard let agent = chipAgent(in: state, text: draft.text, replyingTo: draft.replyingTo, snapshot: snapshot) else {
            hint = (channel, tr("Ask on the side needs one agent: type @ and a name."))
            return nil
        }
        if let locked = snapshot.ownersOnly(in: state, draft: draft) {
            hint = (channel, ownersOnlyLine(locked))
            return nil
        }
        openAside(agent)
        let text = draft.text.trimmingCharacters(in: .whitespacesAndNewlines)
        let asking = snapshot.sideQuestions(in: channel).contains { $0.agent == agent && $0.isAsking }
        guard !text.isEmpty, !asking else { return agent }
        drafts[channel]?.text = ""
        await askAside(agent, in: channel, text: text)
        return agent
    }

    /// Stop the answer coming; the card keeps what came, marked stopped.
    public func stopAside(_ agent: AgentID) async {
        await run(.stopSideQuestion(agent: agent))
    }

    /// Put the card away, stopping an answer still coming: the answer isn't kept.
    public func closeAside(_ agent: AgentID, in channel: ChannelID) async {
        asidesOpen[channel]?.removeAll { $0 == agent }
        if asideFront[channel] == agent { asideFront[channel] = nil }
        asideRefused[agent] = nil
        guard snapshot?.sideQuestions(in: channel).contains(where: { $0.agent == agent }) == true else { return }
        snapshot?.sideQuestions.removeAll { $0.agent == agent }
        await run(.dismissSideQuestion(agent: agent))
    }

    /// Ask several, or stop: the message then goes to the first two agents here at once, each on
    /// its own, until others are picked.
    public func toggleSeveral(in channel: ChannelID) {
        if drafts[channel]?.several != nil {
            drafts[channel]?.several = nil
        } else {
            drafts[channel, default: Draft()].several = Array((snapshot?.channel(channel)?.members ?? []).prefix(2))
        }
    }

    /// Add or take out one of the agents a message goes to at once (up to three).
    public func toggleAsked(_ agent: AgentID, in channel: ChannelID) {
        guard var several = drafts[channel]?.several else { return }
        if let at = several.firstIndex(of: agent) {
            several.remove(at: at)
        } else if several.count < 3 {
            several.append(agent)
        }
        drafts[channel]?.several = several
    }

    /// Whether the message being written asks for a plan first.
    public func togglePlan(in channel: ChannelID) {
        drafts[channel, default: Draft()].plan.toggle()
    }

    /// Answer the message being written with `model`, or with its agent's own for nil.
    public func pickModel(_ model: String?, in channel: ChannelID) {
        drafts[channel, default: Draft()].model = model
    }

    /// A new chat with `channel`'s agents and its history up to `message`, opened once it's there.
    public func fork(_ channel: ChannelID, from message: MessageID) async {
        guard case .channelCreated(let id)? = await run(.forkChannel(channel: channel, message: message)) else { return }
        if snapshot?.channel(id) != nil {
            open(id)
        } else {
            opening = id
        }
    }

    /// Answer `message` with what's written next in its chat.
    public func reply(to message: Message) {
        let words = (message.body.text ?? "").split(whereSeparator: \.isWhitespace).joined(separator: " ")
        let quote = words.count > 200 ? String(words.prefix(200)) + "…" : words
        drafts[message.channel, default: Draft()].replyingTo = ReplyTarget(
            message: message.id, author: authorName(message.author), text: quote, agent: message.author.agentID)
    }

    /// Keep a file on the server and put it on a chat's draft.
    public func attach(name: String, data: Data, to channel: ChannelID) async {
        guard let api else { return }
        guard Int64(data.count) <= Attachment.maxSize else {
            banner = trf("{name} is too big to attach: files can be up to {max} MB.", ["name": name, "max": "25"])
            return
        }
        uploading += 1
        let session = session
        let result = await attempt { () async throws(APIError) in try await api.attach(name: name, data: data) }
        guard session == self.session else { return }
        uploading -= 1
        switch result {
        case .success(let attachment):
            if snapshot?.channel(channel) != nil { drafts[channel, default: Draft()].attachments.append(attachment) }
            banner = nil
        case .failure(let error): fail(error)
        }
    }

    /// An attached file's bytes, fetched once.
    public func attachmentData(_ id: AttachmentID) async -> Data? {
        if let fetching = pictures[id] { return await fetching.value }
        guard let api else { return nil }
        let fetching = Task { try? await api.attachment(id) }
        pictures[id] = fetching
        let data = await fetching.value
        // One that didn't come is asked for again next time.
        if data == nil { pictures[id] = nil }
        return data
    }

    /// A diagram or maths already drawn: `.some(nil)` when it doesn't draw, nil when not asked yet
    /// (or let go since).
    public func drawnNow(_ request: RenderRequest) -> Drawing?? {
        drawn[request]
    }

    /// A diagram or maths drawn by the server, fetched once however many views ask; nil when it
    /// doesn't draw (it shows as its source), or when the server is busy or out of reach, or the
    /// view went away (asked again next time). A drawing no view waits for any more isn't asked.
    public func drawing(_ request: RenderRequest) async -> Drawing? {
        if let settled = drawn[request] { return settled }
        if Task.isCancelled { return nil }
        let fetching: Task<Drawing?, Never>
        if let known = drawings[request] {
            fetching = known.task
            drawings[request]?.waiting += 1
        } else {
            guard api != nil else { return nil }
            fetching = Task { await self.fetchDrawing(request, session: session) }
            drawings[request] = (fetching, 1)
        }
        return await withTaskCancellationHandler {
            let drawing = await fetching.value
            if drawings[request]?.task == fetching { drawings[request] = nil }
            return drawing
        } onCancel: {
            Task { @MainActor in self.stopWaiting(request, for: fetching) }
        }
    }

    private func stopWaiting(_ request: RenderRequest, for fetching: Task<Drawing?, Never>) {
        guard let known = drawings[request], known.task == fetching else { return }
        if known.waiting > 1 {
            drawings[request]?.waiting -= 1
        } else {
            drawings[request] = nil
            fetching.cancel()
        }
    }

    private func fetchDrawing(_ request: RenderRequest, session: Int) async -> Drawing? {
        for tries in 0..<4 {
            guard await drawingTurn() else { return nil }
            // Signed out, or on another server, since it was asked for: nothing goes out.
            guard session == self.session, !Task.isCancelled, let api else {
                drawingDone()
                return nil
            }
            let result = await attempt { () async throws(APIError) in try await api.render(request) }
            drawingDone()
            guard session == self.session else { return nil }
            switch result {
            case .success(let drawing):
                drawn[request] = .some(drawing)
                return drawing
            case .failure(.rateLimited(let seconds)) where tries < 3:
                // The wait the server gave, or one that doubles; nothing else is asked meanwhile.
                let wait = Duration.seconds(max(seconds, 1 << tries))
                drawingPausedUntil = max(drawingPausedUntil, .now + wait)
            case .failure:
                return nil
            }
        }
        return nil
    }

    /// Waits for one of the two drawings at a time, and for any wait the server asked for: false
    /// when the drawing stopped being wanted meanwhile.
    private func drawingTurn() async -> Bool {
        if Task.isCancelled { return false }
        if drawingNow < 2 {
            drawingNow += 1
        } else {
            let id = UUID()
            let granted = await withTaskCancellationHandler {
                await withCheckedContinuation { (turn: CheckedContinuation<Bool, Never>) in
                    drawingQueue.append((id, turn))
                }
            } onCancel: {
                Task { @MainActor in self.dropTurn(id) }
            }
            if !granted { return false }
        }
        if drawingPausedUntil > .now {
            do {
                try await Task.sleep(until: drawingPausedUntil)
            } catch {
                drawingDone()
                return false
            }
        }
        if Task.isCancelled {
            drawingDone()
            return false
        }
        return true
    }

    private func dropTurn(_ id: UUID) {
        if let index = drawingQueue.firstIndex(where: { $0.id == id }) { drawingQueue.remove(at: index).turn.resume(returning: false) }
    }

    private func drawingDone() {
        if drawingQueue.isEmpty { drawingNow -= 1 } else { drawingQueue.removeFirst().turn.resume(returning: true) }
    }

    /// A chat saved as Markdown in a file of its own, named after it, for the share sheet; nil
    /// (with the reason on the banner) when the server didn't send it.
    public func exportChat(_ channel: ChannelID, name: String) async -> URL? {
        guard let api else { return nil }
        let session = session
        let result = await attempt { () async throws(APIError) in try await api.exportChat(channel: channel) }
        guard session == self.session else { return nil }
        switch result {
        case .success(let data):
            let folder = FileManager.default.temporaryDirectory.appending(path: "export-\(channel)", directoryHint: .isDirectory)
            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            let file = folder.appending(path: exportName(name))
            return (try? data.write(to: file, options: .atomic)) != nil ? file : nil
        case .failure(let error):
            fail(error)
            return nil
        }
    }

    /// The files that can be mentioned in a chat: fetched again each time an `@` is typed.
    public func loadFiles(_ channel: ChannelID) async {
        guard let api else { return }
        let session = session
        if case .success(let list) = await attempt({ () async throws(APIError) in try await api.files(channel: channel) }),
            session == self.session
        {
            files[channel] = list
        }
    }

    /// What was spent over the last 7, 30 or 90 days: fetched each time it's about to be shown, and
    /// when the period changes. `days` moves the switch at once; nil asks again for the period it's
    /// on. What was shown stays while the new report loads, and through a failure, which says why.
    public func loadUsage(days: UsageRange? = nil) async {
        guard let api else { return }
        if let days { usageRange = days }
        let range = usageRange
        usageAsked += 1
        let (session, asked) = (session, usageAsked)
        let result = await attempt { () async throws(APIError) in try await api.usage(days: range) }
        guard session == self.session, asked == usageAsked else { return }
        switch result {
        case .success(let report):
            usage = report
            usageError = nil
            // An older server answers with thirty days whatever was asked: the switch says what's shown.
            if report.days.count != range.days, let shown = UsageRange(days: report.days.count) { usageRange = shown }
            if usageRange == .month { monthSpend = report.total }
        case .failure(let error):
            usageError = error.message
            fail(error)
        }
    }

    /// Move the Usage page's switch to another period and fetch it. The switch moves at once,
    /// before the first word from the server.
    public func showUsage(days range: UsageRange) {
        guard range != usageRange else { return }
        usageRange = range
        Task { await loadUsage() }
    }

    // The Marketplace and Help

    /// The Marketplace's catalog: fetched once, the first time it's shown, and again if that failed.
    public func loadCatalog() async {
        guard catalog == nil, let api else { return }
        let session = session
        let result = await attempt { () async throws(APIError) in try await api.catalog() }
        guard session == self.session else { return }
        switch result {
        case .success(let fetched): catalog = fetched
        case .failure(let error): fail(error)
        }
    }

    /// What's new in this version, from the server: fetched each time it's shown.
    public func loadWhatsNew() async {
        guard let api else { return }
        let session = session
        let result = await attempt { () async throws(APIError) in try await api.whatsNew() }
        guard session == self.session else { return }
        switch result {
        case .success(let text): whatsNew = text
        case .failure(let error): fail(error)
        }
    }

    /// Add an app to the agents picked, skipping those that already call it. False when the
    /// server refused one (its reason on the banner): those after it aren't sent.
    public func addApp(_ app: CatalogApp, to agents: [AgentID]) async -> Bool {
        guard let snapshot else { return false }
        guard let command = Market.adding(app, to: agents, in: snapshot) else { return true }
        return await run(command) != nil
    }

    /// Keep a chat at the top of the list, after the other pins, or let it go back among the
    /// rest. Pins are each person's own.
    public func pin(_ channel: ChannelID, _ pinned: Bool) async {
        await run(.pinChat(channel: channel, pinned: pinned))
    }

    /// A chat in the list is read up to its last message, as its menu asks. Its messages are
    /// fetched first when they aren't held.
    public func markChatRead(_ channel: ChannelID) async {
        guard let api else { return }
        var last = views[channel]?.messages.last?.id
        if last == nil {
            let session = session
            let result = await attempt { () async throws(APIError) in try await api.messages(channel: channel, seen: nil) }
            guard session == self.session else { return }
            switch result {
            case .success(let answer):
                merge(answer)
                last = answer.messages.last?.id
            case .failure(let error):
                fail(error)
                return
            }
        }
        guard let last else { return }
        marked[channel] = max(marked[channel] ?? -1, last)
        await run(.markRead(channel: channel, message: last))
    }

    // Threads: a side conversation with one agent, started from a message in a chat, in a
    // session of its own beside the main chat. It shows on a screen of its own over the chat.

    /// Show a thread over its chat, opening the chat first; nil closes it.
    public func openThread(_ thread: ThreadID?) {
        guard let thread else {
            threadOpen = nil
            return
        }
        if let channel = snapshot?.thread(thread)?.channel, channel != selected { open(channel) }
        guard threadOpen != .thread(thread) else { return }
        threadOpen = .thread(thread)
        loop?.request()
    }

    /// Show the screen for a thread about to start from `message`, with `agent`: what's written
    /// there first starts it. One that already started from it opens instead.
    public func replyInThread(_ message: MessageID, in channel: ChannelID, agent: AgentID) {
        if let thread = snapshot?.thread(from: message, agent: agent) { return openThread(thread.id) }
        if channel != selected { open(channel) }
        threadOpen = .new(channel: channel, parent: message, agent: agent)
    }

    /// Older messages of a thread, a page in front of those held.
    public func loadEarlier(thread: ThreadID) async {
        guard let api, !loadingEarlier, let view = threadViews[thread], view.earlier, let before = view.messages.first?.id
        else { return }
        loadingEarlier = true
        defer { loadingEarlier = false }
        let session = session
        let result = await attempt { () async throws(APIError) in try await api.earlier(thread: thread, before: before) }
        guard session == self.session else { return }
        switch result {
        case .success(let page):
            if var now = threadViews[thread], now.prepend(page, before: before) { threadViews[thread] = now }
        case .failure(let error): fail(error)
        }
    }

    /// The open thread is read up to its last message, while the person is looking.
    private func markThreadRead() {
        guard isLooking, let api, case .thread(let id)? = threadOpen, let thread = snapshot?.thread(id), thread.unread > 0,
            let last = threadViews[id]?.messages.last?.id, markedThreads[id] ?? -1 < last
        else { return }
        markedThreads[id] = last
        let channel = thread.channel
        Task {
            _ = await attempt { () async throws(APIError) in try await api.run(.markRead(channel: channel, message: last, thread: id)) }
            loop?.request()
        }
    }

    /// Send what's written in a thread to its agent; in a thread about to start, start it, and
    /// show it once it has. Refused, the words come back.
    public func send(in target: ThreadTarget) async {
        let text = (threadDrafts[target] ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        if let locked = snapshot?.ownersOnly(in: target) {
            threadHint = (target, ownersOnlyLine(locked))
            return
        }
        threadDrafts[target] = nil
        threadHint = nil
        let command: Command
        switch target {
        case .thread(let id):
            guard let thread = snapshot?.thread(id) else { return }
            command = .send(channel: thread.channel, text: text, thread: id)
        case .new(let channel, let parent, let agent):
            command = .startThread(channel: channel, parent: parent, agent: agent, text: text)
        }
        let outcome = await run(command)
        guard let outcome else {
            if (threadDrafts[target] ?? "").trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { threadDrafts[target] = text }
            return
        }
        if case .threadStarted(let id) = outcome, threadOpen == target { threadOpen = .thread(id) }
    }

    /// Send what's written in a thread as steering, into the turn its agent is on there. Where
    /// nothing runs it's sent as usual.
    public func steer(in target: ThreadTarget) async {
        guard case .thread(let id) = target, let snapshot, let thread = snapshot.thread(id),
            thread.sessions.first(where: { $0.agent == thread.agent })?.status.isBusy == true
        else { return await send(in: target) }
        if let locked = snapshot.ownersOnly(in: target) {
            threadHint = (target, ownersOnlyLine(locked))
            return
        }
        guard let api else { return }
        let text = (threadDrafts[target] ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        threadDrafts[target] = nil
        threadHint = nil
        let session = session
        let result = await attempt { () async throws(APIError) in try await api.run(.steer(channel: thread.channel, text: text, thread: id)) }
        guard session == self.session else { return }
        switch result {
        case .success:
            banner = nil
            loop?.request()
        case .failure(.unauthorized(let message)):
            signOut(message)
        case .failure(let error):
            threadHint = (target, trf("Couldn't steer {name}: {reason}", ["name": snapshot.agentName(thread.agent), "reason": error.message]))
            if (threadDrafts[target] ?? "").trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { threadDrafts[target] = text }
        }
    }

    /// Ask the thread's agent something on the side about the thread, with what's written; the
    /// box clears and the answer shows on a card in the thread.
    public func askAside(in thread: ThreadID) async {
        guard let api, let info = snapshot?.thread(thread) else { return }
        let target = ThreadTarget.thread(thread)
        let text = (threadDrafts[target] ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        threadDrafts[target] = nil
        asideRefused[info.agent] = nil
        let session = session
        let result = await attempt { () async throws(APIError) in
            try await api.run(.askSideQuestion(channel: info.channel, agent: info.agent, text: text, thread: thread))
        }
        guard session == self.session else { return }
        switch result {
        case .success: loop?.request()
        case .failure(.unauthorized(let message)): signOut(message)
        case .failure(let error):
            asideRefused[info.agent] = error.message
            threadDrafts[target] = text
        }
    }

    // Languages

    /// Use the language chosen (nil: the phone's), if the server has it; English otherwise.
    public func setLanguage(chosen: String?, system: [String]) async {
        chosenLanguage = chosen
        systemLanguages = system
        await loadLanguage()
    }

    private func loadLanguage() async {
        guard let api, let host = link?.host else { return }
        let session = session
        if case .success(let list) = await attempt({ () async throws(APIError) in try await api.languages() }),
            session == self.session, !list.isEmpty
        {
            languages = list
        }
        let id = I18n.pick(chosenLanguage.map { [$0] } ?? systemLanguages, from: languages)
        guard id != "en" else {
            I18n.useEnglish()
            languageID = "en"
            return
        }
        // What was fetched last time, at once; then the server's own, in case it changed.
        if let kept = wordsCache?.load(host: host, language: id) {
            I18n.use(language: id, json: kept)
            languageID = id
        }
        if case .success(let words) = await attempt({ () async throws(APIError) in try await api.words(language: id) }),
            session == self.session
        {
            wordsCache?.save(words, host: host, language: id)
            I18n.use(language: id, json: words)
            languageID = id
        }
    }
}

/// Run `work` where the caller runs, with its error as a value.
func attempt<T: Sendable>(
    isolation: isolated (any Actor)? = #isolation, _ work: () async throws(APIError) -> T
) async -> Result<T, APIError> {
    do {
        return .success(try await work())
    } catch {
        return .failure(error)
    }
}
