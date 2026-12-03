import Foundation
import Testing
import os

@testable import RtveliKit

// Holding a chat

private func said(_ id: MessageID, _ text: String) -> Message {
    Message(id: id, author: .agent(id: 1, name: "Rusa"), at: Timestamp(id) * 1000, body: .agent(text: text))
}

private func whole(_ ids: ClosedRange<MessageID>, epoch: UInt64 = 7, rev: UInt64 = 10, earlier: Bool = false) -> ChannelMessages {
    ChannelMessages(channel: 1, epoch: epoch, rev: rev, complete: true, messages: ids.map { said($0, "m\($0)") }, earlier: earlier)
}

private func changed(_ messages: [Message], epoch: UInt64 = 7, rev: UInt64) -> ChannelMessages {
    ChannelMessages(channel: 1, epoch: epoch, rev: rev, complete: false, messages: messages)
}

@Test func changesMergeByIdIntoWhatIsHeld() throws {
    let view = ChannelView(whole(1...3))
    #expect(view.seen == Seen(epoch: 7, rev: 10))
    // A streamed entry grows, one arrives after it, and one (late to be stored) lands between.
    let merged = try #require(view.merging(changed([said(3, "m3, and more"), said(5, "m5")], rev: 12)))
    let again = try #require(merged.merging(changed([said(4, "m4")], rev: 13)))
    #expect(again.messages.map(\.id) == [1, 2, 3, 4, 5])
    #expect(again.messages[2].body.text == "m3, and more")
    #expect(again.seen == Seen(epoch: 7, rev: 13))
    // An answer older than what's held never moves the revision back.
    #expect(try #require(again.merging(changed([], rev: 11))).rev == 13)
}

@Test func theFixturesChangesMergeAsTheCoresDo() throws {
    let view = ChannelView(try decode(ChannelMessages.self, "channel_complete"))
    let merged = try #require(view.merging(try decode(ChannelMessages.self, "channel_changes")))
    #expect(merged.messages.count == 24 && merged.rev == 42)
    #expect(merged.messages[17].body.text == "Reading the diff. It looks right.")
    #expect(merged.messages[23].id == 130)
}

@Test func anotherRunOfTheServerStartsOver() throws {
    let view = ChannelView(whole(1...3))
    #expect(view.merging(changed([said(4, "m4")], epoch: 8, rev: 1)) == nil, "changes against a run we don't have")
    let fresh = try #require(view.merging(whole(10...12, epoch: 8, rev: 2)))
    #expect(fresh.messages.map(\.id) == [10, 11, 12] && fresh.seen == Seen(epoch: 8, rev: 2))
    #expect(view.merging(ChannelMessages(channel: 2, epoch: 7, rev: 11, complete: false, messages: [])) == nil)
}

@Test func onlyTheLatestAreKeptUntilOlderPagesAreLoaded() throws {
    let view = ChannelView(whole(1...300))
    let grown = try #require(view.merging(changed([said(301, "new"), said(302, "newer")], rev: 11)))
    #expect(grown.messages.count == 300 && grown.messages.first?.id == 3 && grown.earlier)

    var back = ChannelView(whole(101...400, earlier: true))
    let stale = back.prepend(EarlierMessages(messages: [said(1, "old")], more: true), before: 50)
    #expect(!stale, "the view moved on")
    let fits = back.prepend(EarlierMessages(messages: (1...100).map { said($0, "old") }, more: false), before: 101)
    #expect(fits)
    #expect(back.messages.count == 400 && !back.earlier && back.loadedEarlier == 100)
    // Having gone back to read them, nothing drops off the front any more.
    let more = try #require(back.merging(changed([said(401, "new")], rev: 11)))
    #expect(more.messages.count == 401 && more.messages.first?.id == 1)
    // And a whole answer on the same run keeps them in front.
    let whole = try #require(more.merging(whole(102...401, rev: 12, earlier: true)))
    #expect(whole.messages.count == 401 && whole.loadedEarlier == 100 && !whole.earlier)
}

// Refreshing

@MainActor
@Test func overlappingRefreshesMakeOneMore() async throws {
    var passes = 0
    let loop = RefreshLoop(gap: .milliseconds(20), fallback: .seconds(60)) {
        passes += 1
        try? await Task.sleep(for: .milliseconds(30))
    }
    // Asked three times before it starts: one pass answers them all.
    for _ in 0..<3 { loop.request() }
    try await Task.sleep(for: .milliseconds(10))
    #expect(passes == 1)
    // Asked four times while it runs: one more pass, not four.
    for _ in 0..<4 { loop.request() }
    try await Task.sleep(for: .milliseconds(300))
    #expect(passes == 2, "the one under way, and one for everything asked meanwhile")
    loop.request()
    try await Task.sleep(for: .milliseconds(200))
    #expect(passes == 3)
}

@MainActor
@Test func aSlowTimerAsksToo() async throws {
    var passes = 0
    let loop = RefreshLoop(gap: .milliseconds(1), fallback: .milliseconds(40)) { passes += 1 }
    loop.start()
    try await Task.sleep(for: .milliseconds(150))
    loop.stop()
    // Stopping ends the asking, not a pass asked for a moment before: let that one run, then count.
    try await Task.sleep(for: .milliseconds(30))
    let ran = passes
    #expect(ran >= 2)
    try await Task.sleep(for: .milliseconds(100))
    #expect(passes == ran, "stopped")
}

// Being told

@Test func alertsComeOnceForWhatIsNew() throws {
    let base = try decode(Snapshot.self, "snapshot")
    var watch = NotificationWatch()
    #expect(watch.alerts(for: base).isEmpty, "the first state only notes what's there")
    #expect(watch.alerts(for: base).isEmpty, "nothing new")

    // Dato asks, and another run waits for approval.
    var next = base
    next.channels[2].permissions = [Asking(agent: 2, request: PermissionRequest(title: "Run `git push`", options: []))]
    next.workflows[1].run = Run(id: 9, status: "awaiting_approval")
    #expect(watch.alerts(for: next) == [
        Alert(channel: 3, title: "Dato asks to", body: "Run `git push`"),
        Alert(channel: 1, title: "Harvest notes needs your approval", body: "Approve or reject it in #harvest."),
    ])
    #expect(watch.alerts(for: next).isEmpty, "told once")

    // Dato asks an owner for a key; a member isn't told, since only an owner can set it.
    var key = next
    key.secretAsks.append(SecretAsk(channel: 3, agent: 2, message: 140, name: "STRIPE_KEY", why: "To refund the order."))
    var member = watch
    key.me?.role = .member
    #expect(member.alerts(for: key).isEmpty)
    key.me?.role = .owner
    #expect(watch.alerts(for: key) == [Alert(channel: 3, title: "Dato asks for STRIPE_KEY", body: "To refund the order.")])
    next = key

    // News in #harvest while Rusa still works: told once her turn is over, not before.
    var busy = next
    busy.channels[0].unread = 4
    busy.channels[0].preview = Preview(author: .agent(id: 1, name: "Rusa"), text: "Fixed.", at: 5)
    #expect(watch.alerts(for: busy).isEmpty)
    var rested = busy
    rested.channels[0].sessions = [SessionState(agent: 1, status: .ready), SessionState(agent: 2, status: .ready)]
    #expect(watch.alerts(for: rested) == [Alert(channel: 1, title: "Rusa in #harvest · 4 new", body: "Fixed.")])
    #expect(watch.alerts(for: rested).isEmpty)

    // In an agent's own chat, one new message is just from them.
    var direct = rested
    direct.channels[1].unread = 1
    direct.channels[1].preview = Preview(author: .agent(id: 1, name: "Rusa"), text: "Done.", at: 6)
    #expect(watch.alerts(for: direct) == [Alert(channel: 2, title: "Rusa", body: "Done.")])

    // Dato hands a tab over in the browser: told once, with what to do there.
    var browsing = direct
    browsing.browserWaits.append(BrowserWait(channel: 3, agent: 2, text: "Enter the code we texted you"))
    #expect(watch.alerts(for: browsing) == [
        Alert(channel: 3, title: "Dato is waiting for you in the browser", body: "Enter the code we texted you"),
    ])
    #expect(watch.alerts(for: browsing).isEmpty)
}

// The store, against a server that answers from memory

/// A workspace that answers as a server would, and remembers what it was asked to do.
final class FakeServer: WorkspaceAPI, EventSource {
    struct State: Sendable {
        var snapshot: Snapshot
        var messages: [ChannelID: ChannelMessages] = [:]
        var threadMessages: [ThreadID: ChannelMessages] = [:]
        var commands: [Command] = []
        var usage: UsageReport?
        var asked: [String] = []
        /// What the next command is refused with.
        var refusal: APIError?
        var outcome: Outcome = .done
        var failing: APIError?
        /// Attachments the server no longer has.
        var goneFiles: Set<AttachmentID> = []
        /// Drawings wait while this holds.
        var holdDrawings = false
        var signals: AsyncStream<EventSignal>.Continuation?
    }

    let state: OSAllocatedUnfairLock<State>

    init(_ snapshot: Snapshot) {
        state = OSAllocatedUnfairLock(initialState: State(snapshot: snapshot))
    }

    func change(_ change: @Sendable (inout State) -> Void) {
        state.withLock { change(&$0) }
    }

    var commands: [Command] { state.withLock { $0.commands } }
    var asked: [String] { state.withLock { $0.asked } }
    /// The asks for usage alone, in order: other fetches go on beside them.
    var usageAsks: [String] { asked.filter { $0.hasPrefix("usage ") } }

    /// Say something changed, as the events socket does.
    func signal(_ signal: EventSignal = .changed) {
        _ = state.withLock { $0.signals?.yield(signal) }
    }

    private func answer<T: Sendable>(_ what: String, _ read: @Sendable (inout State) -> T?) throws(APIError) -> T {
        let result: Result<T, APIError> = state.withLock { state in
            state.asked.append(what)
            if let failing = state.failing { return .failure(failing) }
            return read(&state).map { .success($0) } ?? .failure(.refused("No such thing."))
        }
        return try result.get()
    }

    func state() async throws(APIError) -> Snapshot { try answer("state") { $0.snapshot } }

    func messages(channel: ChannelID, seen: Seen?) async throws(APIError) -> ChannelMessages {
        try answer("messages \(channel) \(seen.map { "since \($0.rev)" } ?? "whole")") { state in
            guard let all = state.messages[channel] else { return nil }
            guard let seen, seen.epoch == all.epoch, seen.rev <= all.rev else { return all }
            // What changed since: here, the entries past the revision the client saw.
            let fresh = all.messages.filter { UInt64($0.id) > seen.rev }
            return ChannelMessages(channel: channel, epoch: all.epoch, rev: all.rev, complete: false, messages: fresh)
        }
    }

    func earlier(channel: ChannelID, before: MessageID) async throws(APIError) -> EarlierMessages {
        try answer("earlier \(channel) before \(before)") { _ in
            EarlierMessages(messages: [said(before - 2, "older"), said(before - 1, "old")], more: false)
        }
    }

    func messages(thread: ThreadID, seen: Seen?) async throws(APIError) -> ChannelMessages {
        try answer("thread \(thread) \(seen.map { "since \($0.rev)" } ?? "whole")") { state in state.threadMessages[thread] }
    }

    func earlier(thread: ThreadID, before: MessageID) async throws(APIError) -> EarlierMessages {
        try answer("thread earlier \(thread) before \(before)") { _ in EarlierMessages(messages: [], more: false) }
    }

    func run(_ command: Command) async throws(APIError) -> Outcome {
        let result: Result<Outcome, APIError> = state.withLock { state in
            state.commands.append(command)
            if let refusal = state.refusal {
                state.refusal = nil
                return .failure(refusal)
            }
            return .success(state.outcome)
        }
        return try result.get()
    }

    func files(channel: ChannelID) async throws(APIError) -> [String] { try answer("files") { _ in ["src/lib.rs"] } }

    func attach(name: String, data: Data) async throws(APIError) -> RtveliKit.Attachment {
        try answer("attach \(name)") { _ in Attachment(id: 9, name: name, size: Int64(data.count)) }
    }

    func attachment(_ id: AttachmentID) async throws(APIError) -> Data { try answer("attachment \(id)") { _ in Data([1, 2]) } }

    func attachmentExists(_ id: AttachmentID) async throws(APIError) -> Bool {
        try answer("exists \(id)") { !$0.goneFiles.contains(id) }
    }

    func exportChat(channel: ChannelID) async throws(APIError) -> Data {
        try answer("export \(channel)") { _ in Data("# Rusa\n".utf8) }
    }

    func usage(days: UsageRange) async throws(APIError) -> UsageReport { try answer("usage \(days.days)") { $0.usage } }

    func languages() async throws(APIError) -> [Language] {
        try answer("languages") { _ in [.english, Language(id: "ka", name: "ქართული")] }
    }

    func words(language: String) async throws(APIError) -> Data {
        try answer("words \(language)") { _ in Data(#"{"Stop": "შეჩერება"}"#.utf8) }
    }

    func catalog() async throws(APIError) -> Catalog {
        try answer("catalog") { _ in
            Catalog(apps: [
                CatalogApp(
                    id: "git", name: "Git", about: "History and commits.", publisher: "MCP", homepage: "https://example.com",
                    mcp: McpServer(name: "git", source: "uvx mcp-server-git"))
            ])
        }
    }

    func whatsNew() async throws(APIError) -> String { try answer("whats-new") { _ in "## A calmer window\n" } }

    func render(_ request: RenderRequest) async throws(APIError) -> Drawing? {
        let asked: Void = try answer("render \(request.source)") { _ in () }
        _ = asked
        while state.withLock({ $0.holdDrawings }) {
            if Task.isCancelled { throw .offline }
            try? await Task.sleep(for: .milliseconds(5))
        }
        return request.source == "bad" ? nil : Drawing(png: Data(request.source.utf8), baseline: 0.5)
    }

    func signals() -> AsyncStream<EventSignal> {
        AsyncStream { continuation in
            state.withLock { $0.signals = continuation }
            continuation.yield(.changed)
        }
    }
}

private let invite = "http://127.0.0.1:7420/#token=abc123"

@MainActor
private func signedIn(draftsFile: DraftsFile? = nil) async throws -> (WorkspaceStore, FakeServer, MemoryCredentialStore) {
    let server = FakeServer(try decode(Snapshot.self, "snapshot"))
    // Revision 117: the fake tells "since" by message id.
    var whole = try decode(ChannelMessages.self, "channel_complete")
    whole.rev = 117
    let harvest = whole
    server.change { $0.messages[1] = harvest }
    let credentials = MemoryCredentialStore()
    let store = WorkspaceStore(credentials: credentials, wordsCache: nil, draftsFile: draftsFile) { _ in
        WorkspaceStore.Connection(api: server, events: server)
    }
    await store.signIn(invite)
    return (store, server, credentials)
}

/// Wait until `done`, for at most a couple of seconds.
@MainActor
private func until(_ done: @MainActor () -> Bool) async {
    for _ in 0..<400 where !done() {
        try? await Task.sleep(for: .milliseconds(5))
    }
}

@MainActor
@Test func signingInKeepsTheLinkAndShowsTheWorkspace() async throws {
    let (store, _, credentials) = try await signedIn()
    #expect(store.phase == .ready && store.signInError == nil)
    #expect(store.link?.host == "127.0.0.1:7420")
    #expect(credentials.load()?.token == "abc123")
    #expect(store.snapshot?.agents.map(\.name) == ["Rusa", "Dato", "Eka"])
    #expect(store.selected == nil && store.views.isEmpty, "no chat is fetched until one is opened")

    // The next start carries on with the kept link.
    let server = FakeServer(try decode(Snapshot.self, "snapshot"))
    let again = WorkspaceStore(credentials: credentials, wordsCache: nil, draftsFile: nil) { _ in .init(api: server, events: server) }
    again.start()
    #expect(again.phase == .ready)
    await until { again.snapshot != nil }
    #expect(again.snapshot?.me?.name == "Mirian")
}

@MainActor
@Test func aBadLinkOrAServerOutOfReachSaysSo() async throws {
    let server = FakeServer(try decode(Snapshot.self, "snapshot"))
    let credentials = MemoryCredentialStore()
    let store = WorkspaceStore(credentials: credentials, wordsCache: nil, draftsFile: nil) { _ in .init(api: server, events: server) }
    await store.signIn("hello")
    #expect(store.phase == .signedOut && store.signInError?.contains("invite link") == true)
    await store.signIn("http://rtveli.example.com/#token=ab")
    #expect(store.signInError == APIError.insecureHost.message)

    server.change { $0.failing = .offline }
    await store.signIn(invite)
    #expect(store.phase == .signedOut && store.signInError?.contains("127.0.0.1:7420") == true)
    server.change { $0.failing = .unauthorized("This link no longer works. Ask for a new one.") }
    await store.signIn(invite)
    #expect(store.signInError == "This link no longer works. Ask for a new one.")
    #expect(credentials.load() == nil, "a link that didn't work isn't kept")
}

@MainActor
@Test func anOpenChatFollowsTheServer() async throws {
    let (store, server, _) = try await signedIn()
    store.open(1)
    await until { store.views[1] != nil }
    #expect(store.views[1]?.messages.count == 23)
    #expect(store.channel?.name == "harvest")

    // The streamed reply grows and another entry arrives: only what changed is asked for.
    let changes = try decode(ChannelMessages.self, "channel_changes")
    server.change { state in
        let streaming = state.messages[1]?.messages.firstIndex { $0.id == 119 }
        if let streaming { state.messages[1]?.messages[streaming] = said(119, "Reading the diff. It looks right.") }
        state.messages[1]?.messages += [changes.messages[1]]
        state.messages[1]?.rev = 131
    }
    server.signal()
    await until { store.views[1]?.messages.count == 24 }
    #expect(store.views[1]?.messages.suffix(3).map(\.id) == [121, 122, 130])
    #expect(store.views[1]?.messages.first { $0.id == 119 }?.body.text == "Reading the diff. It looks right.")
    #expect(server.asked.contains("messages 1 since 117"))

    // The server starts again: its changes are against a run we don't have, so everything is asked for anew.
    server.change { state in
        state.messages[1] = ChannelMessages(channel: 1, epoch: 99, rev: 3, complete: true, messages: [said(1, "Fresh.")])
    }
    server.signal()
    await until { store.views[1]?.messages.count == 1 }
    #expect(store.views[1]?.seen == Seen(epoch: 99, rev: 3))
}

@MainActor
@Test func aThreadStartsFromAMessageAndOpensOverItsChat() async throws {
    let (store, server, _) = try await signedIn()
    let thread = try decode(ChannelMessages.self, "thread_complete")
    server.change { $0.threadMessages[4] = thread }
    // Not looking: nothing is marked read meanwhile, so the commands below are all there is.
    store.isLooking = false
    store.open(1)
    await until { store.views[1] != nil }

    // Reply in thread from Dato's message: what's written first starts it, and it opens.
    store.replyInThread(117, in: 1, agent: 2)
    let target = WorkspaceStore.ThreadTarget.new(channel: 1, parent: 117, agent: 2)
    #expect(store.threadOpen == target)
    store.threadDrafts[target] = "Check the other bookings too"
    server.change { $0.outcome = .threadStarted(4) }
    await store.send(in: target)
    #expect(server.commands.last == .startThread(channel: 1, parent: 117, agent: 2, text: "Check the other bookings too"))
    #expect(store.threadOpen == .thread(4) && store.threadDrafts[target] == nil)
    await until { store.threadViews[4] != nil }
    #expect(store.threadViews[4]?.messages.map(\.id) == [131, 132])

    // What's written there goes into the thread; the open chat stays open under it.
    store.threadDrafts[.thread(4)] = "Quote the commas too"
    server.change { $0.outcome = .done }
    await store.send(in: .thread(4))
    #expect(server.commands.last == .send(channel: 1, text: "Quote the commas too", thread: 4))
    #expect(store.selected == 1)

    // Opening another chat closes the thread.
    store.open(2)
    #expect(store.threadOpen == nil)
}

@MainActor
@Test func theOpenChatIsReadWhileLooking() async throws {
    let (store, server, _) = try await signedIn()
    store.isLooking = false
    store.open(1)
    await until { store.views[1] != nil }
    #expect(server.commands.isEmpty, "not while the app is in the background")
    store.isLooking = true
    await until { !server.commands.isEmpty }
    #expect(server.commands == [.markRead(channel: 1, message: 122)])
    server.signal()
    await until { server.asked.filter { $0 == "state" }.count > 3 }
    #expect(server.commands.count == 1, "once per message")
}

@MainActor
@Test func aRefusedMessageComesBackToTheBox() async throws {
    let (store, server, _) = try await signedIn()
    store.open(1)
    store.drafts[1, default: .init()].text = "  @Rusa deploy  "
    store.reply(to: said(107, "Fixed.   The expiry check\nwas off by one."))
    #expect(store.drafts[1]?.replyingTo == .init(message: 107, author: "Rusa", text: "Fixed. The expiry check was off by one.", agent: 1))

    server.change { $0.refusal = .refused("Rusa is busy. Wait for the reply, or press Stop.") }
    await store.send(in: 1)
    #expect(server.commands.last == .send(channel: 1, text: "@Rusa deploy", attachments: [], replyTo: 107))
    #expect(store.banner == "Rusa is busy. Wait for the reply, or press Stop." && store.hint == nil)
    #expect(store.drafts[1]?.text == "@Rusa deploy" && store.drafts[1]?.replyingTo?.message == 107)

    // Only owners may ask an agent: that goes under the box, where the words come back.
    server.change { $0.refusal = .refused("Only owners may ask Rusa.") }
    await store.send(in: 1)
    #expect(store.hint?.channel == 1 && store.hint?.text == "Only owners may ask Rusa.")
    #expect(store.drafts[1]?.text == "@Rusa deploy")

    // Sent this time: the box clears, and so does the banner.
    server.change { $0.outcome = .sent(to: [1]) }
    await store.send(in: 1)
    #expect(store.drafts[1] == nil && store.banner == nil && store.hint == nil)
}

@MainActor
@Test func steeringGoesIntoTheWorkUnderWayOrComesBackWithWhy() async throws {
    let (store, server, _) = try await signedIn()
    // Not looking: marking the chat read would be a command of its own, racing the ones here.
    store.isLooking = false
    store.open(1)
    store.drafts[1, default: .init()].text = "@Rusa use staging"
    // On a workflow's step: nothing is sent, and the words stay.
    await store.steer(in: 1)
    #expect(server.commands.isEmpty)
    #expect(store.hint?.text == "You can't steer a workflow step. Send puts this in the queue." && store.drafts[1]?.text == "@Rusa use staging")

    // That run over, it goes as steering; refused, it comes back with why, under the box.
    server.change { state in state.snapshot.workflows.removeAll { $0.name == "Harvest day" } }
    await store.refresh()
    server.change { $0.refusal = .refused("Rusa had finished.") }
    await store.steer(in: 1)
    #expect(server.commands.last == .steer(channel: 1, text: "@Rusa use staging"))
    #expect(store.hint?.text == "Couldn't steer Rusa: Rusa had finished." && store.banner == nil)
    #expect(store.drafts[1]?.text == "@Rusa use staging")
}

@MainActor
@Test func aSideQuestionIsAskedOnACardAndClosedForGood() async throws {
    let (store, server, _) = try await signedIn()
    store.isLooking = false
    store.open(1)
    // The server holds Rusa's and Dato's; the one in front is the one brought there.
    #expect(store.asideAgents(in: 1) == [1, 2])
    store.frontAside(1, in: 1)
    #expect(store.shownAside(in: 1) == 1)
    store.frontAside(2, in: 1)
    #expect(store.shownAside(in: 1) == 2)

    // From the box: what's written is asked of the one agent it goes to, and the box clears.
    store.drafts[1, default: .init()].text = "@Dato what changed?"
    #expect(await store.askAsideFromComposer(in: 1) == 2)
    #expect(server.commands.last == .askSideQuestion(channel: 1, agent: 2, text: "@Dato what changed?"))
    #expect(store.drafts[1]?.text == "")

    // Refused: said on its card, not in the banner.
    server.change { $0.refusal = .refused("You're already asking Dato something on the side. Wait for the answer, or stop it.") }
    await store.askAside(2, in: 1, text: "And now?")
    #expect(store.asideRefused[2] == "You're already asking Dato something on the side. Wait for the answer, or stop it." && store.banner == nil)

    // Stopping keeps the answer so far; closing puts it away on the server too; one never asked
    // just closes.
    await store.stopAside(2)
    #expect(server.commands.last == .stopSideQuestion(agent: 2))
    // Asked most lately, Rusa's comes to the front by itself once Dato's is closed.
    await store.askAside(1, in: 1, text: "Which test failed first?")
    store.frontAside(2, in: 1)
    await store.closeAside(2, in: 1)
    #expect(server.commands.last == .dismissSideQuestion(agent: 2))
    #expect(store.shownAside(in: 1) == 1)
    store.openAside(3)
    #expect(store.selected == 4 && store.shownAside(in: 4) == 3, "Eka isn't in #harvest: its own chat opens")
    let sent = server.commands.count
    await store.closeAside(3, in: 4)
    #expect(server.commands.count == sent && store.shownAside(in: 4) == nil)

    // With no one agent to ask, it says so under the box; an agent who left the chat has no card.
    store.open(1)
    store.drafts[1, default: .init()].text = "@Rusa @Dato what changed?"
    #expect(await store.askAsideFromComposer(in: 1) == nil)
    #expect(store.hint?.text == "Ask on the side needs one agent: type @ and a name.")
    server.change { state in state.snapshot.channels[0].members = [2] }
    await store.refresh()
    #expect(!store.asideAgents(in: 1).contains(1), "Rusa left #harvest, so its question has no card there")
}

@MainActor
@Test func aMessageCanAskForAPlanAModelOrSeveralAgents() async throws {
    let (store, server, _) = try await signedIn()
    // A model and a plan, for a message to one agent.
    store.drafts[1, default: .init()].text = "@Dato check it"
    store.pickModel("gpt-6-luna", in: 1)
    store.togglePlan(in: 1)
    await store.send(in: 1)
    #expect(server.commands.last == .send(channel: 1, text: "@Dato check it", model: "gpt-6-luna", plan: true))
    #expect(store.drafts[1] == nil, "it goes back to the agent's own model, and no plan")

    // A model picked for one agent isn't sent once the message names two.
    store.pickModel("gpt-6-luna", in: 1)
    store.drafts[1, default: .init()].text = "@Rusa @Dato both"
    await store.send(in: 1)
    #expect(server.commands.last == .send(channel: 1, text: "@Rusa @Dato both"))

    // Several at once: the first two to start with, up to three.
    store.toggleSeveral(in: 1)
    #expect(store.drafts[1]?.several == [1, 2])
    store.toggleAsked(1, in: 1)
    store.toggleAsked(3, in: 1)
    store.toggleAsked(1, in: 1)
    #expect(store.drafts[1]?.several == [2, 3, 1])
    store.toggleAsked(4, in: 1)
    #expect(store.drafts[1]?.several == [2, 3, 1], "three at most")
    store.drafts[1]?.text = "Make sign-in faster"
    server.change { $0.refusal = .refused("Rusa is busy. Ask several only when each one is free.") }
    await store.send(in: 1)
    #expect(server.commands.last == .sendAttempts(channel: 1, text: "Make sign-in faster", agents: [2, 3, 1]))
    #expect(store.drafts[1]?.several == [2, 3, 1], "refused: who it was for comes back too")
    store.toggleSeveral(in: 1)
    #expect(store.drafts[1]?.several == nil)
}

@MainActor
@Test func aForkOpensOnceTheStateHasIt() async throws {
    let (store, server, _) = try await signedIn()
    store.open(1)
    let kept = try #require(store.snapshot?.channel(4))
    server.change { $0.snapshot.channels.removeAll { $0.id == 4 } }
    server.signal()
    await until { store.snapshot?.channel(4) == nil }

    server.change { $0.outcome = .channelCreated(4) }
    // Opening chat 1 marks it read from a task nobody waits for, so that command may land after the
    // fork's: look for the fork among what was sent from here on, not at the very end.
    let before = server.commands.count
    await store.fork(1, from: 117)
    #expect(server.commands.dropFirst(before).contains(.forkChannel(channel: 1, message: 117)))
    #expect(store.selected == 1, "not there yet")
    server.change { $0.snapshot.channels.append(kept) }
    server.signal()
    await until { store.selected == 4 }
    #expect(store.selected == 4)
    await until { store.views[4] != nil || server.asked.contains("messages 4 whole") }
    #expect(server.asked.contains("messages 4 whole"))
}

@MainActor
@Test func aMessageThatReachesNobodySaysSo() async throws {
    let (store, server, _) = try await signedIn()
    server.change { $0.outcome = .sent(to: []) }
    store.drafts[1, default: .init()].text = "anyone?"
    await store.send(in: 1)
    #expect(store.hint?.channel == 1 && store.hint?.text.contains("@all") == true)
    // In an agent's own chat there's always someone.
    store.drafts[2, default: .init()].text = "hello"
    await store.send(in: 2)
    #expect(store.hint == nil)
    // Nothing written, nothing sent.
    let sent = server.commands.count
    store.drafts[2, default: .init()].text = "   "
    await store.send(in: 2)
    #expect(server.commands.count == sent)
}

@MainActor
@Test func answersGoToTheServerAsCommands() async throws {
    let (store, server, _) = try await signedIn()
    await store.run(.answerPermission(channel: 1, agent: 1, optionID: "allow"))
    await store.run(.answerApproval(run: 5, approve: false))
    await store.run(.answerQuestion(channel: 1, message: 112, answer: "Squash"))
    await store.run(.cancel(channel: 1))
    #expect(server.commands.count == 4 && store.banner == nil)
}

@MainActor
@Test func aLinkThatStopsWorkingSignsOut() async throws {
    let (store, server, credentials) = try await signedIn()
    store.open(1)
    await until { store.views[1] != nil }
    server.change { $0.refusal = .unauthorized("This link no longer works. Ask for a new one.") }
    await store.run(.stopAll)
    #expect(store.phase == .signedOut && store.snapshot == nil && store.views.isEmpty && store.link == nil)
    #expect(store.signInError == "This link no longer works. Ask for a new one.")
    #expect(credentials.load() == nil)

    // The events socket being refused does the same.
    let (other, otherServer, kept) = try await signedIn()
    otherServer.signal(.unauthorized)
    await until { other.phase == .signedOut }
    #expect(other.phase == .signedOut && kept.load() == nil)
}

@MainActor
@Test func losingTheServerShowsABannerUntilItIsBack() async throws {
    let (store, server, _) = try await signedIn()
    await until { server.asked.contains("languages") }
    server.change { $0.failing = .offline }
    server.signal()
    await until { store.offline }
    #expect(store.offline && store.banner == APIError.offline.message)
    #expect(store.phase == .ready && store.snapshot != nil, "what was fetched stays on screen")
    server.change { $0.failing = nil }
    server.signal()
    await until { !store.offline }
    #expect(!store.offline && store.banner == nil)
}

@MainActor
@Test func olderMessagesLoadInFront() async throws {
    let (store, server, _) = try await signedIn()
    store.open(1)
    await until { store.views[1] != nil }
    await store.loadEarlier(1)
    #expect(server.asked.contains("earlier 1 before 100"))
    #expect(store.views[1]?.messages.prefix(3).map(\.id) == [98, 99, 100])
    #expect(store.views[1]?.earlier == false && !store.loadingEarlier)
    await store.loadEarlier(1)
    #expect(server.asked.filter { $0.hasPrefix("earlier") }.count == 1, "nothing more to load")
}

@MainActor
@Test func filesAreKeptOnTheServerAndPutOnTheDraft() async throws {
    let (store, server, _) = try await signedIn()
    await store.attach(name: "log.txt", data: Data([1, 2, 3]), to: 1)
    #expect(store.drafts[1]?.attachments == [Attachment(id: 9, name: "log.txt", size: 3)])
    #expect(store.drafts[1]?.canSend == true && store.uploading == 0)
    await store.send(in: 1)
    #expect(server.commands.last == .send(channel: 1, text: "", attachments: [9], replyTo: nil))

    #expect(await store.attachmentData(9) == Data([1, 2]))
    #expect(await store.attachmentData(9) == Data([1, 2]))
    #expect(server.asked.filter { $0 == "attachment 9" }.count == 1, "fetched once")
    await store.loadFiles(1)
    #expect(store.files[1] == ["src/lib.rs"])
}

@MainActor
@Test func signingOutForgetsEverything() async throws {
    let (store, _, credentials) = try await signedIn()
    store.open(1)
    store.drafts[1, default: .init()].text = "half a thought"
    store.signOut()
    #expect(store.phase == .signedOut && store.drafts.isEmpty && store.selected == nil && store.signInError == nil)
    #expect(credentials.load() == nil)
}

@MainActor
@Test func aChatThatIsGoneClosesAndTakesItsDraftAlong() async throws {
    let (store, server, _) = try await signedIn()
    store.open(4)
    store.drafts[4, default: .init()].text = "for Eka"
    await until { server.asked.contains("languages") }
    server.change { state in
        state.snapshot.channels.removeAll { $0.id == 4 }
    }
    server.signal()
    await until { store.selected == nil }
    #expect(store.selected == nil && store.drafts[4] == nil)
}

@Test @MainActor func usageIsFetchedWhenAskedAndKeptThroughAFailure() async throws {
    let (store, server, _) = try await signedIn()
    #expect(store.usage == nil)
    let report = try decode(UsageReport.self, "usage")
    server.change { $0.usage = report }
    await store.loadUsage()
    #expect(store.usage == report && server.asked.contains("usage 30"), "thirty days, until another period is asked for")
    #expect(store.usageError == nil)

    server.change { $0.failing = .refused("Not now.") }
    await store.loadUsage()
    #expect(store.usage == report && store.banner == "Not now.", "what was shown stays, and the reason is said")
    #expect(store.usageError == "Not now.", "on the page too, which is over the banner")

    server.change { $0.failing = nil }
    await store.loadUsage()
    #expect(store.usage == report && store.usageError == nil)

    store.signOut()
    #expect(store.usage == nil && store.usageError == nil && store.monthSpend == nil && store.usageRange == .month)
}

@Test @MainActor func usageIsAskedForThePeriodChosenAndTheMonthsTotalIsKept() async throws {
    let (store, server, _) = try await signedIn()
    let report = try decode(UsageReport.self, "usage")
    server.change { $0.usage = report }
    await store.loadUsage(days: .month)
    #expect(store.usageRange == .month && store.monthSpend == report.total)

    // A week: the switch moves, and the week's report takes the month's place once it's in.
    var week = report
    week.total.tokens.input = 7
    let sent = week
    server.change { $0.usage = sent }
    await store.loadUsage(days: .week)
    #expect(server.usageAsks.last == "usage 7" && store.usageRange == .week && store.usage == week)
    #expect(store.monthSpend == report.total, "the drawer's row still says the thirty days")

    // Asked again with no period (pulled down, Try again): the one the switch is on.
    await store.loadUsage()
    #expect(server.usageAsks.last == "usage 7")

    // The page's switch: it moves at once, and the period is fetched.
    store.showUsage(days: .month)
    #expect(store.usageRange == .month && store.usage == week)
    await until { server.usageAsks.last == "usage 30" && store.monthSpend == week.total }
    #expect(server.usageAsks.last == "usage 30" && store.monthSpend == week.total)
    store.showUsage(days: .month)
    await store.loadUsage(days: .week)
    #expect(server.usageAsks.suffix(2) == ["usage 30", "usage 7"], "the period it's already on isn't fetched again")

    // A failure keeps the week on the page, and the switch where it was put.
    server.change { $0.failing = .refused("Not now.") }
    await store.loadUsage(days: .quarter)
    #expect(server.usageAsks.last == "usage 90" && store.usage == week && store.usageRange == .quarter && store.usageError == "Not now.")
}

@Test @MainActor func anOlderServersThirtyDaysMoveTheSwitchBack() async throws {
    let (store, server, _) = try await signedIn()
    // It answers with thirty days whatever it's asked.
    let nothing = Spend(tokens: .init(), costMicros: nil)
    let month = UsageReport(days: (1...30).map { DaySpend(day: "Nov \($0)", spend: nothing) }, total: Spend(tokens: .init(input: 9, output: 1), costMicros: nil))
    server.change { $0.usage = month }
    await store.loadUsage(days: .week)
    #expect(server.usageAsks.last == "usage 7" && store.usageRange == .month, "the switch says what's shown")
    #expect(store.monthSpend == month.total)
}

@Test @MainActor func aWorkflowIsStartedByItsCommand() async throws {
    let (store, server, _) = try await signedIn()
    await store.run(.runWorkflow(workflow: 2))
    #expect(server.commands.last == .runWorkflow(workflow: 2))
}

@Test @MainActor func anExportedChatIsAMarkdownFileNamedAfterIt() async throws {
    let (store, server, _) = try await signedIn()
    let file = try #require(await store.exportChat(1, name: "harvest/2026"))
    #expect(file.lastPathComponent == "harvest-2026.md")
    #expect(try String(contentsOf: file, encoding: .utf8) == "# Rusa\n")
    #expect(server.asked.contains("export 1"))
    server.change { $0.failing = .refused("No such chat.") }
    #expect(await store.exportChat(1, name: "harvest") == nil)
    #expect(store.banner == "No such chat.")
}

@Test @MainActor func theCatalogIsFetchedOnceAndWhatsNewEachTime() async throws {
    let (store, server, _) = try await signedIn()
    await store.loadCatalog()
    await store.loadCatalog()
    #expect(store.catalog?.apps.map(\.id) == ["git"])
    #expect(server.asked.filter { $0 == "catalog" }.count == 1)
    await store.loadWhatsNew()
    await store.loadWhatsNew()
    #expect(store.whatsNew == "## A calmer window\n")
    #expect(server.asked.filter { $0 == "whats-new" }.count == 2)
}

@Test @MainActor func aChatIsMarkedReadFromTheListUpToItsLastMessage() async throws {
    let (store, server, _) = try await signedIn()
    #expect(store.views[1] == nil)
    await store.markChatRead(1)
    #expect(server.commands.last == .markRead(channel: 1, message: 122))
    #expect(server.asked.contains("messages 1 whole"), "a chat not held is fetched for its last message")
}

@Test @MainActor func addingAnAppSendsOneCommandForTheAgentsPicked() async throws {
    let (store, server, _) = try await signedIn()
    let app = CatalogApp(
        id: "time", name: "Time", about: "", publisher: "", homepage: "", mcp: McpServer(name: "time", source: "uvx mcp-server-time"))
    #expect(await store.addApp(app, to: [1, 2]))
    #expect(server.commands == [.addApp(app: "time", agents: [1, 2])], "one command adds it to both")

    server.change { $0.refusal = .refused("No.") }
    #expect(await store.addApp(app, to: [1, 2]) == false)
    #expect(server.commands.count == 2)
    #expect(store.banner == "No.")
}

@MainActor
@Test func draftsAreKeptOnThePhoneAndComeBackWithoutWhatIsGone() async throws {
    let folder = FileManager.default.temporaryDirectory.appending(path: "rtveli-drafts-\(UUID())", directoryHint: .isDirectory)
    defer { try? FileManager.default.removeItem(at: folder) }
    let file = DraftsFile(folder: folder)
    let (store, server, credentials) = try await signedIn(draftsFile: file)
    let log = Attachment(id: 9, name: "log.txt", size: 3)
    // Words, a reply to a message deleted since, a file, and Plan first (for one send: not kept).
    store.drafts[1, default: .init()].text = "Ship it\n  on Friday"
    store.drafts[1]?.replyingTo = .init(message: 150, author: "Rusa", text: "Gone now", agent: 1)
    store.drafts[1]?.attachments = [log]
    store.drafts[1]?.plan = true
    // Files only, one of them gone from the server since.
    store.drafts[3, default: .init()].attachments = [log, Attachment(id: 12, name: "old.png", size: 5)]
    // Whitespace alone is no draft.
    store.drafts[4, default: .init()].text = "  \n "
    store.keepDrafts()

    // The app starts again.
    server.change { $0.goneFiles = [12] }
    let again = WorkspaceStore(credentials: credentials, wordsCache: nil, draftsFile: file) { _ in .init(api: server, events: server) }
    again.start()
    await until { again.drafts[1]?.replyingTo == nil && again.drafts[3]?.attachments.count == 1 }
    #expect(again.drafts[1]?.text == "Ship it\n  on Friday" && again.drafts[1]?.attachments == [log])
    #expect(again.drafts[1]?.replyingTo == nil && again.drafts[1]?.plan == false)
    #expect(again.drafts[1]?.line == "Ship it on Friday")
    #expect(again.drafts[3]?.attachments == [log] && again.drafts[3]?.line == "log.txt")
    #expect(again.drafts[4] == nil)
    #expect(!server.asked.contains { $0.hasPrefix("attachment ") }, "files are checked, not fetched")

    // Sent, it's gone from the phone too; another server's chats are other chats.
    let workspace = DraftsFile.workspace(server: try #require(again.link).server, person: 1)
    await again.send(in: 1)
    #expect(Set(file.load(workspace: workspace).keys) == [3])
    #expect(file.load(workspace: DraftsFile.workspace(server: "https://other.example.com", person: 1)).isEmpty)
}

@Test func aDraftsLineIsItsWordsElseItsFilesElseWhomItAnswers() {
    var draft = WorkspaceStore.Draft()
    draft.replyingTo = .init(message: 107, author: "Rusa", text: "Fixed.", agent: 1)
    #expect(draft.line == "Replying to Rusa")
    draft.attachments = [Attachment(id: 9, name: "a.png", size: 1), Attachment(id: 10, name: "b.txt", size: 1)]
    #expect(draft.line == "a.png, b.txt")
    draft.text = "  two\n\nlines "
    #expect(draft.line == "two lines")
}

@MainActor
@Test func pinningAChatIsACommandForTheOneWhoAsks() async throws {
    let (store, server, _) = try await signedIn()
    #expect(store.snapshot?.isPinned(1) == true && store.snapshot?.isPinned(2) == false)
    await store.pin(2, true)
    await store.pin(1, false)
    #expect(server.commands == [.pinChat(channel: 2, pinned: true), .pinChat(channel: 1, pinned: false)])
}

@MainActor
@Test func someoneElseSigningInFindsNoneOfTheDraftsBefore() async throws {
    let folder = FileManager.default.temporaryDirectory.appending(path: "rtveli-drafts-\(UUID())", directoryHint: .isDirectory)
    defer { try? FileManager.default.removeItem(at: folder) }
    let file = DraftsFile(folder: folder)
    let (store, server, _) = try await signedIn(draftsFile: file)
    store.drafts[1, default: .init()].text = "for my eyes"
    let mine = DraftsFile.workspace(server: try #require(store.link).server, person: 1)

    // Someone else's link, on the same server: the first person's draft is kept for them, and gone from the store.
    server.change { $0.snapshot.me?.id = 2 }
    await store.signIn("http://127.0.0.1:7420/#token=other")
    await until { store.snapshot?.me?.id == 2 }
    #expect(store.drafts.isEmpty)
    #expect(file.load(workspace: mine)[1]?.text == "for my eyes")
    store.drafts[3, default: .init()].text = "theirs"
    store.keepDrafts()
    #expect(file.load(workspace: mine).keys.sorted() == [1])
    #expect(file.load(workspace: DraftsFile.workspace(server: try #require(store.link).server, person: 2)).keys.sorted() == [3])
}

// Diagrams and maths, drawn by the server

private func drawing(_ source: String) -> RenderRequest {
    RenderRequest(kind: .math, source: source, dark: false, scale: 2)
}

@MainActor
@Test func aDrawingIsAskedForOnceAndKept() async throws {
    let (store, server, _) = try await signedIn()
    async let first = store.drawing(drawing("x"))
    async let second = store.drawing(drawing("x"))
    let (a, b) = await (first, second)
    #expect(a?.png == Data("x".utf8) && a == b)
    #expect(await store.drawing(drawing("bad")) == nil)
    #expect(await store.drawing(drawing("bad")) == nil)
    #expect(server.asked.filter { $0.hasPrefix("render") } == ["render x", "render bad"])
    #expect(store.drawnNow(drawing("x")) == .some(a))
    #expect(store.drawnNow(drawing("bad")) == .some(nil))
    #expect(store.drawnNow(drawing("y")) == nil)
}

@MainActor
@Test func aDrawingNoViewWaitsForIsNotAsked() async throws {
    let (store, server, _) = try await signedIn()
    server.change { $0.holdDrawings = true }
    let a = Task { await store.drawing(drawing("a")) }
    let b = Task { await store.drawing(drawing("b")) }
    await until { server.asked.filter { $0.hasPrefix("render") }.count == 2 }
    // Two at a time: this one waits its turn, and its view goes away meanwhile.
    let gone = Task { await store.drawing(drawing("gone")) }
    try await Task.sleep(for: .milliseconds(20))
    gone.cancel()
    #expect(await gone.value == nil)
    server.change { $0.holdDrawings = false }
    _ = await (a.value, b.value)
    // A view asking again later asks the server.
    let later = await store.drawing(drawing("next"))
    #expect(later != nil)
    #expect(server.asked.filter { $0.hasPrefix("render") } == ["render a", "render b", "render next"])
}

@MainActor
@Test func nothingIsDrawnForTheServerSignedOutOf() async throws {
    let (store, server, _) = try await signedIn()
    server.change { $0.holdDrawings = true }
    let a = Task { await store.drawing(drawing("a")) }
    let b = Task { await store.drawing(drawing("b")) }
    await until { server.asked.filter { $0.hasPrefix("render") }.count == 2 }
    let waiting = Task { await store.drawing(drawing("waiting")) }
    try await Task.sleep(for: .milliseconds(20))
    store.signOut()
    server.change { $0.holdDrawings = false }
    _ = await (a.value, b.value)
    #expect(await waiting.value == nil)
    #expect(!server.asked.contains("render waiting"))
    #expect(store.drawnNow(drawing("a")) == nil)
}

@Test func theDrawingCacheKeepsTheLastUsedWithinItsBytes() {
    var cache = DrawingCache(bytes: 400)
    let picture = { (source: String) in Drawing(png: Data(count: 100), baseline: nil) }
    cache[drawing("a")] = .some(picture("a"))
    cache[drawing("b")] = .some(picture("b"))
    _ = cache[drawing("a")]
    // Over its bytes: the least recently used goes.
    cache[drawing("c")] = .some(picture("c"))
    #expect(cache[drawing("b")] == nil)
    #expect(cache[drawing("a")] != nil && cache[drawing("c")] != nil)
    #expect(cache.count == 2 && cache.bytes <= 400)
    // A failure is kept too.
    cache[drawing("bad")] = .some(nil)
    #expect(cache[drawing("bad")] == .some(nil))
}
