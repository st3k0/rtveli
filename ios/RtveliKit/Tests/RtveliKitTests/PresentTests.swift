import Foundation
import Testing

@testable import RtveliKit

private let rusa = Author.agent(id: 1, name: "Rusa")
private let dato = Author.agent(id: 2, name: "Dato")
private let me = Author.person(id: 1, name: "Mirian")
private let minute: Timestamp = 60_000
/// Noon, so a few minutes either way stay within the day in any time zone's calendar below.
private let noon: Timestamp = 1_762_862_400_000

private var utc: Calendar {
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = TimeZone(identifier: "UTC")!
    return calendar
}

private func tool(_ id: MessageID, _ title: String, at: Timestamp, status: ToolStatus = .completed) -> Message {
    Message(id: id, author: rusa, at: at, body: .tool(ToolCall(title: title, status: status)))
}

// Grouping

@Test func historyIsGroupedIntoDaysMineTurnsAndEvents() {
    let messages = [
        Message(id: 1, author: me, at: noon, body: .user(text: "@Rusa fix it", attachments: [], replyTo: nil, edited: nil, steered: [1])),
        Message(id: 2, author: rusa, at: noon + minute, body: .thought(text: "Hm.")),
        tool(3, "Read src/session.rs", at: noon + minute),
        tool(4, "Edit src/session.rs", at: noon + 2 * minute),
        Message(id: 5, author: rusa, at: noon + 3 * minute, body: .agent(text: "Fixed.")),
        tool(6, "Run `cargo test`", at: noon + 3 * minute),
        Message(id: 7, author: rusa, at: noon + 4 * minute, body: .handoff(to: AgentRef(id: 2, name: "Dato"), task: "Review", branch: nil)),
        Message(id: 8, author: dato, at: noon + 5 * minute, body: .agent(text: "Looks right.")),
        Message(id: 9, author: .system, at: noon + 6 * minute, body: .notice(text: "Stopped.")),
        Message(id: 10, author: .person(id: 2, name: "Lela"), at: noon + 7 * minute, body: .user(text: "Thanks", attachments: [], replyTo: nil, edited: nil)),
        Message(id: 11, author: dato, at: noon + 24 * 60 * minute, body: .agent(text: "Morning.")),
    ]
    let grouped = blocks(messages, me: 1, calendar: utc)
    #expect(grouped.map(\.id) == [
        "day-\(noon)", "message-1", "turn-2", "message-7", "turn-8", "message-9", "turn-10",
        "day-\(noon + 24 * 60 * minute)", "turn-11",
    ])
    guard case .mine(let mine) = grouped[1], case .turn(let turn) = grouped[2], case .event(let handoff) = grouped[3],
        case .turn(let lela) = grouped[6]
    else {
        Issue.record("\(grouped.map(\.id))")
        return
    }
    #expect(mine.id == 1 && handoff.id == 7)
    // Rusa's turn: a thought, two steps in a row, her words, one more step.
    #expect(turn.author == rusa && turn.at == noon + minute)
    #expect(turn.items.map(\.id) == [2, 3, 5, 6])
    guard case .steps(let steps) = turn.items[1] else {
        Issue.record("steps fold together")
        return
    }
    #expect(steps.map(\.id) == [3, 4])
    #expect(turn.words == "Fixed.")
    #expect(grouped[2].messageIDs == [2, 3, 4, 5, 6])
    // Someone else's message is a turn of theirs, not a bubble of mine.
    #expect(lela.author == .person(id: 2, name: "Lela"))
}

@Test func reportsInARowFoldAndAMessageBetweenSplitsThem() {
    let report = { (id: MessageID, author: Author, outcome: String) in
        Message(
            id: id, author: author, at: noon + id * minute,
            body: .threadReport(thread: id, title: "T\(id)", summary: outcome == "done" ? "Done it." : "", outcome: outcome))
    }
    let grouped = blocks(
        [
            report(1, rusa, "done"), report(2, dato, "stopped"),
            Message(id: 3, author: rusa, at: noon + 3 * minute, body: .agent(text: "Both in.")),
            report(4, rusa, "failed"),
        ], me: 1, calendar: utc)
    #expect(grouped.map(\.id) == ["day-\(noon + minute)", "reports-1", "turn-3", "reports-4"])
    #expect(grouped[1].messageIDs == [1, 2] && grouped[3].messageIDs == [4])
    #expect(reportLine(report(1, rusa, "done")) == "Rusa finished “T1”: Done it.")
    #expect(reportLine(report(2, dato, "stopped")) == "Dato stopped “T2”.")
    #expect(reportLine(report(4, rusa, "failed")) == "Rusa ran into a problem in “T4”.")
    // A day line between two reports splits them too.
    let night = Message(
        id: 5, author: rusa, at: noon + 13 * 60 * minute,
        body: .threadReport(thread: 5, title: "T5", summary: "", outcome: "done"))
    let overnight = blocks([report(4, rusa, "done"), night], me: 1, calendar: utc)
    #expect(overnight.map(\.id) == ["day-\(noon + 4 * minute)", "reports-4", "day-\(night.at)", "reports-5"])
}

@Test func threadLinesSayWhereEachThreadStands() {
    let snapshot = Snapshot(
        me: nil, agents: [AgentState(id: 1, name: "Rusa", threadLimit: 3)],
        channels: [ChannelState(id: 1, kind: .group, name: "harvest")],
        threads: [
            ThreadInfo(id: 1, parent: 10, agent: 1, title: "Fix CSV export", state: .working, replies: 3),
            ThreadInfo(id: 2, parent: 10, agent: 1, title: "Add a test", state: .waiting),
            ThreadInfo(id: 3, parent: 10, agent: 1, title: "Ask", state: .asking, replies: 1),
            ThreadInfo(id: 4, parent: 11, agent: 1, title: "Docs", state: .done, replies: 4, unread: 2),
            ThreadInfo(id: 5, parent: 11, agent: 1, title: "Old", archived: true, state: .stopped, replies: 2),
        ])
    let line = { (id: ThreadID) in snapshot.threadLine(snapshot.thread(id)!) }
    #expect(line(1) == "3 replies · Rusa is working")
    #expect(line(2) == "Waiting its turn · Rusa works on 3 threads at once")
    #expect(line(3) == "Rusa asks you something")
    #expect(line(4) == "Done · 4 replies · 2 new")
    #expect(line(5) == "Stopped · 2 replies")
    #expect(snapshot.threads(under: [10, 11], in: 1).map(\.id) == [1, 2, 3, 4], "archived ones show only in the details")
    #expect(snapshot.thread(from: 11, agent: 1)?.id == 4 && snapshot.thread(from: 12, agent: 1) == nil)
    #expect(snapshot.threadPlace(snapshot.thread(1)!) == "Rusa · in #harvest")
}

@Test func aLongPauseStartsANewTurn() {
    let said = { (id: MessageID, at: Timestamp) in Message(id: id, author: rusa, at: at, body: .agent(text: "…")) }
    let near = blocks([said(1, noon), said(2, noon + 9 * minute)], me: 1, calendar: utc)
    #expect(near.map(\.id) == ["day-\(noon)", "turn-1"])
    let far = blocks([said(1, noon), said(2, noon + 11 * minute)], me: 1, calendar: utc)
    #expect(far.map(\.id) == ["day-\(noon)", "turn-1", "turn-2"])
}

@Test func aTurnAddsUpWhatItSpent() throws {
    let complete = try decode(ChannelMessages.self, "channel_complete")
    let turns = blocks(complete.messages, me: 1, calendar: utc).compactMap { block -> Turn? in
        if case .turn(let turn) = block { turn } else { nil }
    }
    let adas = try #require(turns.first { $0.author == rusa })
    #expect(adas.spent?.tokens.total == 12_780 && adas.spent?.costMicros == 31_000)
    #expect(spendLabel(try #require(adas.spent)) == "12.8k tokens · $0.031")
}

@Test func stepsFoldToOneLine() {
    let steps = [tool(1, "Read a.rs", at: noon), tool(2, "mcp__github__create_issue", at: noon, status: .failed), tool(3, "", at: noon, status: .inProgress)]
    let summary = StepsSummary(steps)
    #expect(summary.count == 3 && summary.failed == 1 && summary.running)
    #expect(summary.last == "other")
    #expect(toolTitle(ToolCall(title: "mcp__github__create_issue")) == "create_issue · github")
    #expect(toolTitle(ToolCall(title: "mcp__odd")) == "mcp__odd")
}

// Diffs

@Test func wholeTextsAreComparedLineByLine() {
    let edit = FileEdit(path: "/a/b/c/src/session.rs", oldText: "one\ntwo\nthree\n", newText: "one\n2\nthree\nfour\n")
    let diff = FileDiff(edit)
    #expect(diff.lines == [
        DiffLine(.same, "one"), DiffLine(.removed, "two"), DiffLine(.added, "2"), DiffLine(.same, "three"),
        DiffLine(.added, "four"),
    ])
    #expect(diff.added == 2 && diff.removed == 1)
    #expect(FileDiff.shortPath(edit.path) == "c/src/session.rs")
}

@Test func aNewFileIsAllAdded() {
    let diff = FileDiff(FileEdit(path: "notes.md", oldText: nil, newText: "Off by one.\nReally.\n"))
    #expect(diff.lines == [DiffLine(.added, "Off by one."), DiffLine(.added, "Really.")])
}

@Test func aPatchShowsItsHunks() {
    let patch = "--- a/x.rs\n+++ b/x.rs\n@@ -1,3 +1,3 @@\n fn expires() {\n-    wait(1);\n+    wait(2);\n }\n\\ No newline at end of file\n"
    let diff = FileDiff(FileEdit(path: "x.rs", oldText: nil, newText: "", diff: patch))
    #expect(diff.lines == [
        DiffLine(.same, "⋯"), DiffLine(.same, "fn expires() {"), DiffLine(.removed, "    wait(1);"),
        DiffLine(.added, "    wait(2);"), DiffLine(.same, "}"),
    ])
}

@Test func theFixturesEditsDiff() throws {
    let complete = try decode(ChannelMessages.self, "channel_complete")
    let edits = try #require(complete.messages.first { $0.id == 105 }?.body.toolCall?.edits)
    #expect(edits.map { FileDiff($0) }.map { [$0.added, $0.removed] } == [[1, 1], [1, 0], [1, 1]])
}

// Markdown

@Test func markdownSplitsIntoBlocks() {
    let text = """
        # Fixed

        The expiry check was off by one,
        so tokens lived a second too long.

        - `src/session.rs`
        - **one** test
          that was wrong
          1. nested

        ```rust
        if now >= expires_at {

        }
        ```
        > Careful:
        > it ships today.

        ---
        | File | Lines |
        |------|------:|
        | a.rs | 3 |
        | b.rs | 12 |
        Done.
        """
    #expect(markdownBlocks(text) == [
        .heading(level: 1, text: "Fixed"),
        .paragraph("The expiry check was off by one,\nso tokens lived a second too long."),
        .list([
            .init(marker: "•", text: "`src/session.rs`", depth: 0),
            .init(marker: "•", text: "**one** test that was wrong", depth: 0),
            .init(marker: "1.", text: "nested", depth: 1),
        ]),
        .code(language: "rust", text: "if now >= expires_at {\n\n}"),
        .quote("Careful:\nit ships today."),
        .rule,
        .table(header: ["File", "Lines"], rows: [["a.rs", "3"], ["b.rs", "12"]], align: [.leading, .trailing]),
        .paragraph("Done."),
    ])
}

@Test func taskListsTickTheirBoxesAndNumbersCountOnFromTheFirst() {
    #expect(markdownBlocks("- [x] The last slot can be booked\n- [ ] Deposits\n- [y] not a task") == [
        .list([
            .init(marker: "•", text: "The last slot can be booked", depth: 0, checked: true),
            .init(marker: "•", text: "Deposits", depth: 0, checked: false),
            .init(marker: "•", text: "[y] not a task", depth: 0),
        ]),
    ])
    #expect(markdownBlocks("3. three\n3. four\n  - detail\n  1. sub\n  1. sub\n3. five") == [
        .list([
            .init(marker: "3.", text: "three", depth: 0),
            .init(marker: "4.", text: "four", depth: 0),
            .init(marker: "•", text: "detail", depth: 1),
            .init(marker: "1.", text: "sub", depth: 1),
            .init(marker: "2.", text: "sub", depth: 1),
            .init(marker: "5.", text: "five", depth: 0),
        ]),
    ])
    #expect(markdownBlocks("| a | b | c |\n|:-:|---:|:--|\n| 1 | 2 | 3 |") == [
        .table(header: ["a", "b", "c"], rows: [["1", "2", "3"]], align: [.center, .trailing, .leading]),
    ])
}

@Test func singleAsterisksAreItalicsButNotArithmetic() {
    let line = inlineMarkdown("**Bold**, *italic*, and 2 * 3 * 4")
    #expect(String(line.characters) == "Bold, italic, and 2 * 3 * 4")
    let italic = line.runs.filter { $0.inlinePresentationIntent?.contains(.emphasized) == true }
    #expect(italic.map { String(line[$0.range].characters) } == ["italic"])
}

@Test func aFenceStillOpenHoldsWhatThereIs() {
    #expect(markdownBlocks("Here:\n```swift\nlet a = 1\nlet b") == [.paragraph("Here:"), .code(language: "swift", text: "let a = 1\nlet b")])
    #expect(markdownBlocks("```\n") == [.code(language: nil, text: "")])
    #expect(markdownBlocks("") == [])
}

@Test func onlyTheLastBlockChangesWhileAReplyStreams() {
    let before = markdownBlocks("First paragraph.\n\n- one\n\nThe end is ne")
    let after = markdownBlocks("First paragraph.\n\n- one\n\nThe end is near.")
    #expect(before.dropLast() == after.dropLast() && before.last != after.last)
}

@Test func whatIsInsideALineIsRead() {
    let line = inlineMarkdown("Run **cargo** `test` and see [the docs](https://example.com).")
    #expect(String(line.characters) == "Run cargo test and see the docs.")
    #expect(line.runs.contains { $0.link?.absoluteString == "https://example.com" })
    // A reply mid-stream, with its bold still open, shows as it is.
    #expect(String(inlineMarkdown("It is **almost").characters) == "It is **almost")
}

// Mentions

private func snapshotFixture() throws -> Snapshot { try decode(Snapshot.self, "snapshot") }

@Test func aMentionIsWhatFollowsAnAtTheCaretIsAfter() {
    let text = "ask @Li about (@src"
    #expect(mentionQuery(in: text, caret: text.endIndex)?.typed == "src")
    let middle = text.index(text.startIndex, offsetBy: 7)
    let query = mentionQuery(in: text, caret: middle)
    #expect(query?.typed == "Li" && query.map { String(text[$0.range]) } == "@Li")
    #expect(mentionQuery(in: "mail@example", caret: "mail@example".endIndex) == nil, "an address isn't a mention")
    #expect(mentionQuery(in: "@Rusa fix", caret: "@Rusa fix".endIndex) == nil, "past the name")
    #expect(mentionQuery(in: "no sign", caret: "no sign".endIndex) == nil)
    let skill = mentionQuery(in: "/rev", caret: "/rev".endIndex)
    #expect(skill?.isSkill == true && skill?.typed == "rev")
    #expect(mentionQuery(in: "/review src", caret: "/review src".endIndex) == nil)
}

@Test func suggestionsAreTheChannelsAgentsThenFiles() throws {
    let snapshot = try snapshotFixture()
    let harvest = try #require(snapshot.channel(1))
    let files = ["src/session.rs", "src/lib.rs", "docs/sessions.md", "tests/sign_in.rs"]
    func offered(_ text: String, in channel: ChannelState = harvest) -> [String] {
        guard let query = mentionQuery(in: text, caret: text.endIndex) else { return [] }
        return suggestions(for: query, in: channel, snapshot: snapshot, files: files).map(\.id)
    }
    #expect(offered("@") == ["@Rusa", "@Dato", "@all"])
    #expect(offered("@d") == ["@Dato", "@docs/sessions.md"])
    #expect(offered("@al") == ["@all"])
    #expect(offered("@ses") == ["@src/session.rs", "@docs/sessions.md"], "a name starting with it, the shorter first")
    #expect(offered("@sgn") == ["@tests/sign_in.rs"], "its letters in order")
    #expect(offered("/re") == ["/review"])
    // In an agent's own chat there's no one to choose: only files.
    #expect(offered("@", in: try #require(snapshot.channel(2))) == [])
    #expect(offered("@lib", in: try #require(snapshot.channel(2))) == ["@src/lib.rs"])
}

@Test func acceptingASuggestionPutsItInWithASpace() throws {
    let text = "ask @Li   about it"
    let caret = text.index(text.startIndex, offsetBy: 7)
    let query = try #require(mentionQuery(in: text, caret: caret))
    let (now, at) = accept(Suggestion(kind: .agent(2), text: "Dato", detail: ""), for: query, in: text)
    #expect(now == "ask @Dato about it")
    #expect(String(now[..<at]) == "ask @Dato ")
    let skill = try #require(mentionQuery(in: "/re", caret: "/re".endIndex))
    #expect(accept(Suggestion(kind: .skill, text: "review", detail: ""), for: skill, in: "/re").text == "/review ")
}

// Avatars

@Test func anAgentWithoutALookGetsRtvelisOwn() throws {
    // The same as `Look::for_id` in the core: the fixture's Rusa (id 1) has no look of her own.
    #expect(Avatar.look(forID: 1) == Look(shape: "square", color: "green"))
    #expect(Avatar.look(forID: 0) == Look(shape: "round", color: "violet"))
    #expect(Avatar.look(forID: 12) == Look(shape: "round", color: "teal"))
    #expect(Avatar.look(forID: -3) == Avatar.look(forID: 65533))
    #expect(try snapshotFixture().agents.map(\.face) == [Avatar.look(forID: 1), Look(shape: "gem", color: "teal"), Avatar.look(forID: 3)])
}

@Test func everyShapeAndColourCanBeDrawn() {
    #expect(Avatar.shapeOrder.count == 12 && Avatar.swatchOrder.count == 18)
    for shape in Avatar.shapeOrder {
        #expect(!Avatar.parts(shape: shape).isEmpty)
        #expect(shape == "round" || Avatar.parts(shape: shape) != Avatar.parts(shape: "round"), "\(shape) has its own drawing")
    }
    for swatch in Avatar.swatchOrder where swatch != "violet" {
        #expect(Avatar.color(swatch: swatch) != Avatar.color(swatch: "violet"), "\(swatch) has its own colour")
    }
    #expect(Avatar.parts(shape: "octagon") == Avatar.parts(shape: "round"))
    #expect(Avatar.darkEyes(swatch: "amber") && !Avatar.darkEyes(swatch: "navy"))
}

@Test func avatarsAreShadedDarkerBelowAndLitUpperLeft() {
    // The same numbers as `SHADING` in the web client's app.js.
    let shading = Avatar.shading
    #expect((shading.x1, shading.y1, shading.x2, shading.y2) == (0, 0, 0, 1))
    #expect(shading.shade.map(\.white) == [0, 0] && shading.shade.map(\.opacity) == [0, 0.18])
    #expect((shading.cx, shading.cy, shading.r) == (0.35, 0.22, 0.45))
    #expect(shading.glow.map(\.white) == [1, 1] && shading.glow.map(\.opacity) == [0.38, 0])
}

@Test func oklchBecomesTheSameSRGBABrowserShows() {
    func close(_ color: RGB, _ r: Double, _ g: Double, _ b: Double) -> Bool {
        abs(color.red - r) < 0.006 && abs(color.green - g) < 0.006 && abs(color.blue - b) < 0.006
    }
    #expect(close(RGB(oklchLightness: 100, chroma: 0, hue: 0), 1, 1, 1))
    #expect(close(RGB(oklchLightness: 0, chroma: 0, hue: 0), 0, 0, 0))
    // oklch(70% 0 0) is #9e9e9e; oklch(62.8% 0.2577 29.23) is pure red.
    #expect(close(Avatar.color(swatch: "gray"), 0.62, 0.62, 0.62))
    #expect(close(RGB(oklchLightness: 62.8, chroma: 0.2577, hue: 29.23), 1, 0, 0))
}

@Test func peopleGetALetterAndAColour() {
    #expect(Avatar.initial(of: "lela") == "L" && Avatar.initial(of: "  #7up") == "7" && Avatar.initial(of: "") == "?")
    #expect(Avatar.personColor(id: 1) != Avatar.personColor(id: 2))
}

// Words

@Test func countsAndMoneyReadShort() {
    #expect([0, 940, 1000, 12_400, 999_999, 3_000_000].map { countLabel($0) } == ["0", "940", "1k", "12.4k", "1000k", "3M"])
    #expect([0, 999, 31_000, 1_200_000].map { dollars($0) } == ["$0", "<$0.001", "$0.031", "$1.20"])
    #expect([512, 245_760, 3_250_586].map { sizeLabel($0) } == ["512 B", "240 KB", "3.1 MB"])
}

@Test func aMessageSaysWhereItGoes() throws {
    let snapshot = try snapshotFixture()
    let harvest = try #require(snapshot.channel(1))
    #expect(snapshot.routeText(harvest, replyingTo: nil) == "Goes to Rusa, who leads. Type @ to reach someone else.")
    let reply = WorkspaceStore.ReplyTarget(message: 117, author: "Dato", text: "Reading", agent: 2)
    #expect(snapshot.routeText(harvest, replyingTo: reply) == "Goes to Dato, whose message it answers. Type @ to reach someone else.")
    #expect(snapshot.routeText(try #require(snapshot.channel(3)), replyingTo: nil) == "Goes to Dato.")
    #expect(snapshot.previewLine(harvest.preview) == "Dato: Reading the diff")
}

@Test func mentionsAreReadAsTheCoreReadsThem() {
    #expect(mentions(in: "@Ada, ask @bob-") == ["Ada", "bob"])
    #expect(mentions(in: "@ada and @Ada again") == ["ada"], "each once, ignoring case")
    #expect(mentions(in: "mail ada@example.com or @1st") == [], "inside a word, or not a letter first")
    #expect(mentions(in: "see @src/main.rs and @notes.md, @Rusa.") == ["Rusa"], "files aren't agents")
    #expect(mentions(in: "(@Dato) @all") == ["Dato", "all"])
}

@Test func aModelIsPickedForTheOneAgentAMessageGoesTo() throws {
    let snapshot = try snapshotFixture()
    let harvest = try #require(snapshot.channel(1))
    func one(_ text: String, _ reply: WorkspaceStore.ReplyTarget? = nil) -> AgentID? {
        chipAgent(in: harvest, text: text, replyingTo: reply, snapshot: snapshot)
    }
    #expect(one("fix it") == 1, "the lead")
    #expect(one("@dato look") == 2)
    #expect(one("@Rusa @Dato both") == nil && one("@all") == nil, "several")
    #expect(one("@Eka?") == 1, "not here: the lead")
    #expect(one("this", WorkspaceStore.ReplyTarget(message: 117, author: "Dato", text: "", agent: 2)) == 2)
    #expect(chipAgent(in: try #require(snapshot.channel(3)), text: "@Rusa", replyingTo: nil, snapshot: snapshot) == 2, "a direct chat's own")
    // What each can be asked to answer on, and its own.
    #expect(snapshot.models(for: 2) == [ModelOption(id: "gpt-6-luna", name: "GPT-6-Luna")])
    #expect(snapshot.models(for: 1).isEmpty)
    #expect(snapshot.agent(1)?.providerModel == "claude-sonnet-4-5" && snapshot.agent(2)?.providerModel == nil)
}

@Test func steeringIsForOneAgentAtWorkAndNotForAWorkflowsStep() throws {
    var snapshot = try snapshotFixture()
    let harvest = try #require(snapshot.channel(1))
    var draft = WorkspaceStore.Draft()
    draft.text = "@Rusa use staging"
    // Rusa works in #harvest, on a step of "Harvest day": that turn can't be steered.
    #expect(snapshot.steering(in: harvest, draft: draft) == .step(1, "Harvest day"))
    #expect(snapshot.steering(in: harvest, draft: draft)?.why(snapshot) == "Rusa is on a step of “Harvest day”. Steering waits until it's done.")
    // Once that run is over, it can; not with a plan first or another model.
    snapshot.workflows = snapshot.workflows.filter { $0.name != "Harvest day" }
    #expect(snapshot.steering(in: harvest, draft: draft) == .ready(1))
    draft.plan = true
    #expect(snapshot.steering(in: harvest, draft: draft) == .off(1))
    // An agent that always plans first takes it as a turn of its own too.
    draft.plan = false
    snapshot.agents[0].spec?.planFirst = true
    #expect(snapshot.steering(in: harvest, draft: draft) == .off(1))
    snapshot.agents[0].spec?.planFirst = false
    // Nothing to steer: Dato is ready, not working; and two agents are more than one.
    draft.plan = false
    draft.text = "@Dato check it"
    #expect(snapshot.steering(in: harvest, draft: draft) == nil)
    draft.text = "@Rusa @Dato check it"
    #expect(snapshot.steering(in: harvest, draft: draft) == nil)

    // Who a steered message went into, as the core says: by name.
    let both = Message(id: 1, author: me, at: noon, body: .user(text: "@all use staging", attachments: [], replyTo: nil, edited: nil, steered: [1, 2]))
    let none = Message(id: 2, author: me, at: noon, body: .user(text: "Use staging", attachments: [], replyTo: nil, edited: nil))
    #expect(snapshot.steeredNames(both) == "Rusa and Dato")
    #expect(snapshot.steeredNames(none) == nil)
    // A waiting message with a plan or a model of its own can't be steered in.
    let waiting = try #require(harvest.sessions.first { $0.agent == 1 }?.waiting)
    #expect(waiting.map(\.steerable) == [false, false])
    #expect(waiting.last?.plan == true && waiting.last?.model == "claude-opus-5-5")
}

@Test func whatIsTypedAtAPairedComputerIsTheComputers() throws {
    var snapshot = try snapshotFixture()
    let typed = Preview(author: .user, text: "Ship it", at: noon)
    // On a server, whoever sits at it has no name there.
    #expect(!snapshot.desktop)
    #expect(snapshot.previewLine(typed) == "Someone: Ship it")
    #expect(snapshot.userTitle == "Someone at the server")
    // Paired with the desktop app, it's the person at that computer.
    snapshot.desktop = true
    #expect(snapshot.previewLine(typed) == "The computer: Ship it")
    #expect(snapshot.userTitle == "The computer")
    // The desktop app says so itself; an older server says nothing, and isn't one.
    let said = Data(#"{"me":null,"agents":[],"channels":[],"desktop":true}"#.utf8)
    #expect(try JSONDecoder().decode(Snapshot.self, from: said).desktop)
    let unsaid = Data(#"{"me":null,"agents":[],"channels":[]}"#.utf8)
    #expect(try !JSONDecoder().decode(Snapshot.self, from: unsaid).desktop)
}

@Test func daysAreNamedFromToday() {
    let now = Date(timestamp: noon)
    #expect(Clock.day(noon - 3 * 60 * minute, now: now, calendar: utc) == "Today")
    #expect(Clock.day(noon - 24 * 60 * minute, now: now, calendar: utc) == "Yesterday")
    #expect(Clock.day(noon - 72 * 60 * minute, now: now, calendar: utc) != "Yesterday")
}

@Test func aWaitSaysWhenItGoesOnWithTheDayWhenNotToday() {
    let now = Date(timestamp: noon), soon = noon + 60 * minute, later = noon + 48 * 60 * minute
    #expect(Clock.upcoming(soon, now: now, calendar: utc) == "13:00")
    #expect(Clock.upcoming(later, now: now, calendar: utc) == "Thu 12:00")
    #expect(Clock.upcoming(noon + 49 * 60 * minute + 5 * minute, now: now, calendar: utc) == "Thu 13:05")
}

@Test func translationsFillPlaceholdersAndPickPluralForms() {
    let russian = I18n.Words(
        id: "ru",
        json: Data(
            #"""
            {"Settings": "Настройки", "Empty": " ", "Goes to {name}.": "Для {name}.",
             "{n} tasks": {"one": "{n} задача", "few": "{n} задачи", "many": "{n} задач", "other": "{n} задачи"},
             "{n} files": "файлов: {n}", "{n} days": {"one": "", "other": ""}, "odd": 7}
            """#.utf8))
    #expect(russian.say("Settings") == "Настройки")
    #expect(russian.say("Empty") == "Empty" && russian.say("Unknown") == "Unknown" && russian.say("odd") == "odd")
    #expect(russian.say("{n} tasks") == "{n} tasks", "a count's forms aren't a plain string")
    #expect(fill(russian.say("Goes to {name}."), ["name": "Ада"]) == "Для Ада.")
    let tasks = { (n: Int) in russian.count(n, "{n} task", "{n} tasks", [:]) }
    #expect([1, 3, 5, 11, 21, 22].map(tasks) == ["1 задача", "3 задачи", "5 задач", "11 задач", "21 задача", "22 задачи"])
    #expect(russian.count(4, "{n} file", "{n} files", [:]) == "файлов: 4", "one text serves every count")
    #expect(russian.count(1, "{n} day", "{n} days", [:]) == "1 day", "empty forms stay English")
    #expect(russian.count(1204, "{n} token", "{n} tokens", ["n": "1,204"]) == "1,204 tokens")

    let english = I18n.Words()
    #expect(english.count(1, "{n} task", "{n} tasks", [:]) == "1 task" && english.count(0, "{n} task", "{n} tasks", [:]) == "0 tasks")
    #expect(I18n.Words(marked: true).say("Send") == "⟦Send⟧")
}

@Test func scheduleWordsAreTheWebsKeysTranslated() {
    let english = I18n.Words()
    let say = { (s: Schedule) in s.words(english.say) }
    #expect(say(Schedule(days: ["monday"], hour: 9, minute: 0)) == "Mondays at 09:00")
    #expect(say(Schedule(days: [], hour: 18, minute: 30)) == "Every day at 18:30")
    #expect(say(Schedule(days: ["sunday", "saturday", "friday", "thursday", "wednesday", "tuesday", "monday"], hour: 7, minute: 5)) == "Every day at 07:05")
    #expect(say(Schedule(days: ["friday", "monday", "tuesday", "thursday", "wednesday"], hour: 9, minute: 0)) == "Weekdays at 09:00")
    #expect(say(Schedule(days: ["friday", "monday", "wednesday"], hour: 8, minute: 15)) == "Mon, Wed, Fri at 08:15")

    let test = I18n.Words(
        id: "xx",
        json: Data(
            #"""
            {"Mondays at {time}": "MO-{time}", "Sundays at {time}": "SU-{time}", "Weekdays at {time}": "WD-{time}",
             "Every day at {time}": "DAILY {time}", "{days} at {time}": "{days} @ {time}", "Mon": "Mo", "Wed": "We", "Sat": "Sa"}
            """#.utf8))
    let translated = { (s: Schedule) in s.words(test.say) }
    #expect(translated(Schedule(days: ["monday"], hour: 9, minute: 0)) == "MO-09:00")
    #expect(translated(Schedule(days: ["sunday"], hour: 21, minute: 0)) == "SU-21:00")
    #expect(translated(Schedule(days: ["tuesday"], hour: 9, minute: 0)) == "Tuesdays at 09:00", "a missing word stays English")
    #expect(translated(Schedule(days: ["monday", "tuesday", "wednesday", "thursday", "friday"], hour: 9, minute: 0)) == "WD-09:00")
    #expect(translated(Schedule(days: [], hour: 9, minute: 0)) == "DAILY 09:00")
    #expect(translated(Schedule(days: ["saturday", "wednesday", "monday"], hour: 8, minute: 15)) == "Mo, We, Sa @ 08:15")
}

@Test func pluralRulesFollowTheDesktopApps() {
    let cases: [(String, Int, String)] = [
        ("en", 1, "one"), ("en", 0, "other"), ("ka", 1, "one"), ("fr", 0, "one"), ("ja", 1, "other"), ("pl", 22, "few"),
        ("pl", 21, "many"), ("uk", 111, "many"), ("cs", 3, "few"), ("ar", 102, "other"), ("ar", 105, "few"),
        ("ar", 111, "many"), ("he", 2, "two"),
    ]
    for (language, n, form) in cases {
        #expect(plural(language, n) == form, "\(language) \(n)")
    }
}

@Test func aLanguageIsPickedChosenFirstThenThePhones() {
    let has = [Language.english, Language(id: "ka", name: "ქართული")]
    #expect(I18n.pick(["ka-GE", "en-US"], from: has) == "ka")
    #expect(I18n.pick(["de-DE", "en_GB.UTF-8"], from: has) == "en")
    #expect(I18n.pick(["zz"], from: has) == "en" && I18n.pick([], from: has) == "en")
}

// Plan limits and budgets

@Test func aPlanSaysWhatIsLeftAndHowWorryingThatIs() {
    let fiveHour = UsageWindow(label: "5-hour", usedPercent: 48.4, resetsAt: noon)
    #expect(fiveHour.left == 51.6 && fiveHour.leftText == "52% left" && fiveHour.level == .plenty)
    #expect(UsageWindow(label: "Weekly", usedPercent: 80).level == .low)
    #expect(UsageWindow(label: "Weekly", usedPercent: 95).level == .out)
    // A provider that counts past its allowance is out, not below nothing.
    #expect(UsageWindow(label: "Weekly", usedPercent: 130).left == 0)
    #expect(UsageWindow(label: "Weekly", usedPercent: -4).left == 100)
    #expect(UsageWindow(label: "Weekly", usedPercent: 10).resetText == nil)
    #expect(fiveHour.resetText?.hasPrefix("Resets ") == true)

    let claude = ProviderUsage(kind: "claude_code", windows: [fiveHour, UsageWindow(label: "Weekly", usedPercent: 16)])
    #expect(claude.tightest?.label == "5-hour", "the ring shows the window that stops work first")
    #expect(ProviderUsage(kind: "codex", windows: []).tightest == nil)
    #expect(providerName("claude_code") == "Claude Code" && providerName("codex") == "Codex" && providerName("warp") == "warp")
}

@Test func aBudgetSaysWhatWasSpentOfIt() {
    let spent = Spend(tokens: .init(input: 480_000, output: 20_000), costMicros: 2_170_000)
    let dollars = Limit(kind: "dollars", amount: 20_000_000)
    #expect(dollars.label == "$20.00" && dollars.spentLabel(spent) == "$2.17")
    #expect(abs(dollars.fraction(of: spent) - 0.1085) < 0.0001 && !dollars.reached(spent))
    let tokens = Limit(kind: "tokens", amount: 500_000)
    #expect(tokens.label == "500k tokens" && tokens.spentLabel(spent) == "500k tokens")
    #expect(tokens.fraction(of: spent) == 1 && tokens.reached(spent))
    #expect(Limit(kind: "tokens", amount: 0).fraction(of: spent) == 1)
    #expect(BudgetState(agent: nil, limit: dollars, name: nil, spent: spent).text == "$2.17 of $20.00 this month")
    #expect(BudgetState(agent: 3, limit: tokens, name: "Eka", spent: spent).text == "500k tokens of 500k tokens today")
}

// Usage

private func spend(_ input: UInt64, _ output: UInt64 = 0, cached: UInt64 = 0, cost: UInt64? = nil) -> Spend {
    Spend(tokens: .init(input: input, output: output, cached: cached), costMicros: cost)
}

/// A report of `count` days, the last of them `first` plus `count - 1` days on.
private func report(
    days count: Int, from first: (year: Int, month: Int, day: Int) = (2026, 11, 3), total: Spend = spend(100), previous: Spend? = nil,
    unpriced: Spend.Tokens = .init(), each: Spend = spend(0)
) -> UsageReport {
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = .gmt
    let start = calendar.date(from: DateComponents(year: first.year, month: first.month, day: first.day, hour: 12)) ?? .distantPast
    let days = (0..<count).map { offset -> DaySpend in
        let parts = calendar.dateComponents([.year, .month, .day], from: start.addingTimeInterval(Double(offset) * 86_400))
        let date = String(format: "%04d-%02d-%02d", parts.year ?? 0, parts.month ?? 0, parts.day ?? 0)
        return DaySpend(day: "Day \(offset + 1)", date: date, spend: each)
    }
    return UsageReport(days: days, total: total, previous: previous, unpriced: unpriced)
}

@Test func spendingReadsMoneyFirstOnUsageAndTokensFirstInAChat() {
    let priced = spend(2_000_000, 600_000, cost: 4_780_000)
    let plan = spend(1)
    #expect(usageLabel(priced) == "$4.78 · 2.6M tokens" && spendLabel(priced) == "2.6M tokens · $4.78")
    #expect(usageLabel(plan) == "1 token" && spendLabel(plan) == "1 token")
    #expect(leadingLabel(priced) == "$4.78" && leadingLabel(plan) == "1 token")
    #expect(tokensLabel(0) == "0 tokens" && tokensLabel(12_400) == "12.4k tokens")
    #expect(inOutLabel(priced.tokens) == "2M in · 600k out")
    #expect(inOutLabel(.init(input: 205_000, output: 26_000, cached: 130_000)) == "205k in · 26k out · 130k cached")
}

@Test func moneyLeadsOnlyWhereSomethingWasPaid() {
    // A model that runs free is recorded as costing nothing: its tokens say more than "$0".
    let free = spend(900, 100, cost: 0)
    let paid = spend(900, 100, cost: 31_000)
    #expect(free.money == nil && paid.money == 31_000 && spend(900, 100).money == nil)
    #expect(usageLabel(free) == "1k tokens" && leadingLabel(free) == "1k tokens")
    #expect(usageLabel(paid) == "$0.031 · 1k tokens" && leadingLabel(paid) == "$0.031")
    #expect(report(days: 7, total: free).tokensLine == nil && !report(days: 7, total: free).hasCost)
}

@Test func aShareIsAWholePercentAndNeverRoundsSomethingToNothing() {
    #expect(percentLabel(71, of: 100) == "71")
    #expect(percentLabel(1, of: 1_000) == "<1")
    #expect(percentLabel(0, of: 1_000) == "0")
    #expect(percentLabel(5, of: 0) == "0")
    #expect(percentLabel(999, of: 1_000) == "100")
    // A half goes up, as it does on the web: an eighth is 13%, not 12%.
    #expect(percentLabel(1, of: 8) == "13" && percentLabel(5, of: 200) == "3" && percentLabel(3, of: 8) == "38")
    #expect([12.5, 13.5, 0.5, 12.49, .nan].map(wholeLabel) == ["13", "14", "1", "12", "0"])
    #expect(share(1, of: 4) == 0.25 && share(9, of: 4) == 1 && share(3, of: 0) == 0)
}

@Test(arguments: [
    (0.0, 1.0), (1.0, 1.0), (1.2, 1.5), (2.1, 2.5), (2.6, 3.0), (7.0, 8.0), (8.5, 10.0), (10.0, 10.0), (462_000.0, 500_000.0),
    (2_400_000.0, 2_500_000.0), (2_600_000.0, 3_000_000.0), (0.03, 0.03), (0.26, 0.3), (-4.0, 1.0),
])
func aChartsScaleEndsOnARoundNumber(most: Double, ceiling: Double) {
    // As `nice_ceiling` on the desktop: 1, 1.5, 2, 2.5, 3, 4, 5, 6 and 8 times a power of ten.
    let got = niceCeiling(most)
    #expect(abs(got - ceiling) <= ceiling * 1e-9, "\(most) ends on \(got), not \(ceiling)")
    #expect(niceCeiling(.nan) == 1 && niceCeiling(.infinity) == 1)
}

@Test func theScaleReadsShort() {
    #expect([0, 500, 1_250, 250_000, 1_000_000, 1_250_000, 2_500_000].map(scaleTokens) == ["0", "500", "1.25k", "250k", "1M", "1.25M", "2.5M"])
    // Cents at least, and as many more places as the amount needs, down to a millionth of a dollar.
    #expect(
        [0, 4_000_000, 2_500_000, 1_250_000, 1_125_000, 500_000, 50_000, 25_000, 1_250, 1].map(scaleDollars)
            == ["$0", "$4", "$2.50", "$1.25", "$1.125", "$0.50", "$0.05", "$0.025", "$0.00125", "$0.000001"])
    #expect(scaleLabel(1_500_000, in: .tokens) == "1.5M" && scaleLabel(1_500_000, in: .cost) == "$1.50")
}

@Test func thePeriodIsComparedWithTheOneBeforeInASentence() {
    let now = spend(1_000, 340)
    #expect(report(days: 30, total: now, previous: spend(1_000)).changeLine == "34% more tokens than the 30 days before")
    #expect(report(days: 7, total: now, previous: spend(2_680)).changeLine == "50% fewer tokens than the 7 days before")
    // Within one percent of what came before, either way.
    #expect(report(days: 90, total: now, previous: spend(1_350)).changeLine == "About the same as the 90 days before")
    #expect(report(days: 90, total: spend(1_010), previous: spend(1_000)).changeLine == "About the same as the 90 days before")
    #expect(report(days: 90, total: spend(1_011), previous: spend(1_000)).changeLine == "1% more tokens than the 90 days before")
    #expect(report(days: 30, total: now, previous: spend(0)).changeLine == "Nothing spent in the 30 days before.")
    #expect(report(days: 30, total: now).changeLine == nil, "an older server doesn't say what came before")
    #expect(report(days: 7).periodTitle == "Last 7 days")
}

@Test func aTotalPartlyWithoutAPriceSaysSo() {
    let mixed = report(days: 30, total: spend(30_000_000, 8_300_000, cost: 4_110_000), unpriced: .init(input: 10_000_000, output: 1_500_000))
    #expect(mixed.tokensLine == "38.3M tokens · 11.5M with no price")
    #expect(report(days: 30, total: spend(2_000_000, cost: 4_110_000)).tokensLine == "2M tokens")
    #expect(report(days: 30, total: spend(2_000_000), unpriced: .init(input: 2_000_000)).tokensLine == nil, "the tokens lead: nothing to put under them")
    #expect(mixed.ofSpending(spend(26_810_000)) == "70% of spending" && mixed.ofSpending(spend(1)) == "<1% of spending")
}

@Test func nothingSpentIsSaidForThePeriodWithALongerLookOffered() {
    let quiet = report(days: 7, total: spend(0))
    #expect(!quiet.spent && quiet.nothingSpentTitle == "Nothing spent in the last 7 days." && quiet.canShowLonger)
    #expect(!report(days: 90, total: spend(0)).canShowLonger)
    #expect(report(days: 30).spent && !UsageReport(total: spend(5)).spent)
    #expect(quiet.today == spend(0) && UsageReport(total: spend(5)).today.tokens.isEmpty)
    #expect(UsageRange.allCases.map(\.words) == ["7 days", "30 days", "90 days"])
    #expect(UsageRange(days: 30) == .month && UsageRange(days: 2) == nil && UsageRange.quarter.days == 90)
}

@Test func aPlansWindowSaysHowMuchIsUsedAndWhenItStartsAgain() {
    let now = Date(timestamp: noon)
    func window(_ used: Double, in left: Double? = nil) -> UsageWindow {
        UsageWindow(label: "5-hour", usedPercent: used, resetsAt: left.map { noon + Timestamp($0 * 60_000) })
    }
    #expect(window(83.6).usedText == "84% used" && !window(83.6).isReached)
    #expect(window(99.6).usedText == "Limit reached" && window(130).isReached, "reached is said in words, not only in red")
    #expect(window(-4).usedText == "0% used")
    // Minutes under an hour, 1 to 59; hours under a day, 1 to 23; then the day and the time.
    #expect(window(10, in: 12).resetsText(now: now) == "Resets in 12 min")
    #expect(window(10, in: 0.2).resetsText(now: now) == "Resets in 1 min")
    #expect(window(10, in: 59.9).resetsText(now: now) == "Resets in 59 min")
    #expect(window(10, in: 60).resetsText(now: now) == "Resets in 1 h")
    #expect(window(10, in: 150).resetsText(now: now) == "Resets in 3 h")
    #expect(window(10, in: 23.9 * 60).resetsText(now: now) == "Resets in 23 h")
    // Past a day, the date with its weekday and the time: a weekly window's weekday alone could be next week's.
    let later = window(10, in: 26 * 60)
    #expect(later.resetsText(now: now) == "Resets " + Clock.dayAndTime(noon + 26 * 60 * minute))
    #expect(later.resetsText(now: now) != later.resetText, "more than the plan pill's day and time")
    #expect(window(10, in: -5).resetsText(now: now) == nil && window(10).resetsText(now: now) == nil)

    #expect(LimitLevel(used: 0.79, reached: false) == .fine && LimitLevel(used: 0.8, reached: false) == .near)
    #expect(LimitLevel(used: 0.2, reached: true) == .reached)
}

@Test func eachPlanWindowIsARowNamedByItsAccountWhereThereAreSeveral() {
    let now = Date(timestamp: noon)
    let snapshot = Snapshot(
        me: nil,
        planUsage: [
            ProviderUsage(kind: "claude_code", windows: [
                UsageWindow(label: "5-hour", usedPercent: 84, resetsAt: noon + 120 * minute), UsageWindow(label: "Weekly", usedPercent: 12),
            ]),
            ProviderUsage(kind: "claude_code", account: 2, windows: [UsageWindow(label: "5-hour", usedPercent: 100)]),
            ProviderUsage(kind: "codex", windows: [UsageWindow(label: "Weekly", usedPercent: 41)]),
            ProviderUsage(kind: "gemini", windows: []),
        ],
        accounts: [AccountState(account: Account(id: 2, kind: "claude_code", name: "Work", signIn: .folder(path: "")))])
    let rows = snapshot.planRows(now: now)
    #expect(rows.map(\.id) == ["usage-plan-claude_code", "usage-plan-claude_code-1", "usage-plan-claude_code-2", "usage-plan-codex"])
    #expect(rows.map(\.title) == ["Claude Code", "Claude Code", "Claude Code", "Codex"])
    #expect(rows.map(\.sub) == [
        "The server's sign-in · 5-hour · 84% used", "The server's sign-in · Weekly · 12% used", "Work · 5-hour · Limit reached",
        "Weekly · 41% used",
    ])
    #expect(rows.map(\.level) == [.near, .fine, .reached, .fine] && rows.map(\.used) == [0.84, 0.12, 1, 0.41])
    #expect(rows.map(\.resets) == ["Resets in 2 h", nil, nil, nil])
    #expect(Snapshot(me: nil).planRows(now: now).isEmpty)
    // The colour is judged on the number the words show: "80% used" is amber, "100%" is reached.
    let rounded = Snapshot(me: nil, planUsage: [
        ProviderUsage(kind: "codex", windows: [UsageWindow(label: "5-hour", usedPercent: 79.6), UsageWindow(label: "Weekly", usedPercent: 99.5)]),
    ]).planRows(now: now)
    #expect(rounded.map(\.sub) == ["5-hour · 80% used", "Weekly · Limit reached"] && rounded.map(\.level) == [.near, .reached])
    #expect(rounded.map(\.id) == ["usage-plan-codex", "usage-plan-codex-1"])
}

@Test func aBudgetSaysWhereItStandsAndWhoWaitsOnIt() throws {
    let usage = try decode(UsageReport.self, "usage")
    // Eka's own budget is reached, so it waits there; Rusa has none of its own and waits on the workspace's.
    let snapshot = Snapshot(
        me: nil,
        agents: [
            AgentState(id: 1, name: "Rusa", held: "The workspace's budget is reached."),
            AgentState(id: 3, name: "Eka the second", held: "Eka's budget is reached."), AgentState(id: 4, name: "Dato"),
        ])
    let rows = usage.budgetRows(in: snapshot)
    #expect(rows.map(\.id) == ["budget-workspace", "budget-3"])
    #expect(rows.map(\.title) == ["The workspace", "Eka the second"], "an agent by the name it has now")
    #expect(rows.map(\.sub) == ["$2.17 of $20.00 this month", "500k tokens of 500k tokens today · Limit reached"])
    #expect(rows.map(\.level) == [.fine, .reached] && rows[1].used == 1 && abs(rows[0].used - 0.1085) < 0.0001)
    #expect(rows.map { $0.held.map(\.id) } == [[1], [3]])
    #expect(waitingOnBudget("Rusa") == "Rusa is waiting on this budget.")

    // An agent held while its own budget has room waits on the workspace's.
    var roomy = usage
    roomy.budgets[1].spent = spend(10)
    #expect(roomy.budgetRows(in: snapshot).map { $0.held.map(\.id) } == [[1, 3], []])
    // With no workspace budget, it's under its own all the same: one that's held is always under a budget.
    roomy.budgets.removeFirst()
    #expect(roomy.budgetRows(in: snapshot).map { $0.held.map(\.id) } == [[3]])
    // Without the workspace: the name the report gave, and nobody known to wait.
    #expect(usage.budgetRows(in: nil).map(\.title) == ["The workspace", "Eka"])
    #expect(usage.budgetRows(in: nil).allSatisfy { $0.held.isEmpty })
}

@Test func aDayIsWordedAsTheDayTheServerNamed() throws {
    let american = Locale(identifier: "en_US")
    let day = try #require(CivilDate("2026-11-08"))
    #expect(day.year == 2026 && day.month == 11 && day.day == 8)
    #expect(day.weekday(locale: american) == "Sun" && day.dayMonth(locale: american) == "Nov 8")
    #expect(day.weekdayDayMonth(locale: american) == "Sun, Nov 8")
    #expect(day.dayMonth(locale: Locale(identifier: "en_GB")) == "8 Nov")
    // The first and the last of a year stay themselves: no time zone moves them over its edge.
    #expect(CivilDate("2026-01-01")?.dayMonth(locale: american) == "Jan 1" && CivilDate("2026-12-31")?.dayMonth(locale: american) == "Dec 31")
    for text in ["", "Nov 8", "2026-02-31", "2026-13-01", "2026-1-08", "2026-11-08T00:00", "2026-11-0x", "20261108"] {
        #expect(CivilDate(text) == nil, "\(text) is no day")
    }
}

@Test func theChartIsLabelledByDayByWeekOrByFortnight() {
    let american = Locale(identifier: "en_US")
    #expect(usageTicks(days: 7) == [0, 1, 2, 3, 4, 5, 6])
    #expect(usageTicks(days: 30) == [1, 8, 15, 22, 29])
    #expect(usageTicks(days: 90) == [5, 19, 33, 47, 61, 75, 89])
    #expect(usageTicks(days: 1) == [0] && usageTicks(days: 0).isEmpty)

    // A week ending Sunday 8 November: each day by its weekday, the last "Today".
    let week = report(days: 7, from: (2026, 11, 2))
    #expect(week.ticks(locale: american).map(\.label) == ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Today"])
    // Thirty days ending Wednesday 2 December.
    let month = report(days: 30, from: (2026, 11, 3))
    #expect(month.ticks(locale: american) == [
        UsageTick(day: 1, label: "Nov 4"), UsageTick(day: 8, label: "Nov 11"), UsageTick(day: 15, label: "Nov 18"),
        UsageTick(day: 22, label: "Nov 25"), UsageTick(day: 29, label: "Today"),
    ])
    #expect(month.dayName(29, locale: american) == "Wed, Dec 2" && month.dayName(0, locale: american) == "Tue, Nov 3")
    #expect(month.dayName(30, locale: american).isEmpty)
    #expect(month.chartSummary == "Spending by day, last 30 days")

    // An older server names its days but doesn't date them: the first as it names it, and today.
    var old = month
    for index in old.days.indices { old.days[index].date = "" }
    #expect(old.ticks(locale: american) == [UsageTick(day: 0, label: "Day 1"), UsageTick(day: 29, label: "Today")])
    #expect(old.dayName(4, locale: american) == "Day 5")
    #expect(UsageReport(total: spend(1)).ticks().isEmpty)
}

@Test func theChartMeasuresTokensOrCostWhereThereIsSome() {
    var priced = report(days: 3, total: spend(3_000_000, cost: 4_110_000), unpriced: .init(input: 400_000))
    priced.days[0].spend = spend(2_400_000, 200_000, cost: 2_600_000)
    priced.days[1].spend = spend(400_000)
    #expect(priced.hasCost && !report(days: 3).hasCost && !report(days: 3, total: spend(5, cost: 0)).hasCost)
    #expect(priced.ceiling(in: .tokens) == 3_000_000 && priced.ceiling(in: .cost) == 3_000_000)
    #expect(priced.amount(priced.days[0], in: .tokens) == 2_600_000 && priced.amount(priced.days[1], in: .cost) == 0)
    #expect(priced.costLeavesSomeOut(in: .cost) && !priced.costLeavesSomeOut(in: .tokens))
    #expect(!report(days: 3, total: spend(5, cost: 5)).costLeavesSomeOut(in: .cost))
    #expect(report(days: 3).ceiling(in: .tokens) == 1, "a scale even when every day is empty")
}

@Test func whoSpentWhatIsARowThatOpensTheirChat() throws {
    let usage = try decode(UsageReport.self, "usage")
    let snapshot = try decode(Snapshot.self, "snapshot")
    let agents = usage.agentRows(in: snapshot)
    #expect(agents.map(\.id) == ["usage-agent-1", "usage-agent-gone-1"])
    #expect(agents.map(\.name) == ["Rusa", "A deleted agent"] && agents.map(\.gone) == [false, true])
    #expect(agents.map(\.percent) == ["97", "3"] && agents.map(\.spend) == ["$2.10 · 1.3M tokens", "42k tokens"])
    #expect(agents[0].agent == 1 && agents[0].opens == 2 && agents[1].agent == nil && agents[1].opens == nil)
    #expect(agents[0].label == "Rusa, 97% of spending, $2.10 · 1.3M tokens")
    #expect(abs(agents[0].share - 1_260_000.0 / 1_302_000.0) < 1e-9)

    let channels = usage.channelRows(in: snapshot)
    #expect(channels.map(\.id) == ["usage-channel-1"] && channels[0].name == "harvest" && channels[0].percent == "100")
    #expect(channels[0].agent == nil && channels[0].opens == 1)
    // A channel this person can't see is named, with nowhere to go.
    #expect(usage.channelRows(in: nil)[0].opens == nil && usage.agentRows(in: nil)[0].opens == nil)

    // Past six, the top five and a row that shows the rest.
    #expect(sharesShown(of: 6, all: false) == 6 && sharesToggle(of: 6, all: false) == nil)
    #expect(sharesShown(of: 7, all: false) == 5 && sharesToggle(of: 7, all: false) == "Show all 7")
    #expect(sharesShown(of: 7, all: true) == 7 && sharesToggle(of: 7, all: true) == "Show fewer")
}

@Test func modelsListWithTheirPriceAndMoneyFirst() throws {
    var usage = try decode(UsageReport.self, "usage")
    usage.models.append(ModelShare(provider: "claude_code", model: "claude_code/default", spend: spend(40_000, 2_000)))
    usage.models.append(ModelShare(provider: "", model: "mystery", spend: spend(0)))
    usage.prices.append(ModelPrice(model: "gpt-5", input: 3, output: 15, cached: 0.125))
    let rows = usage.modelRows
    #expect(rows.map(\.id) == ["usage-model-gpt-6-luna", "usage-model-claude_code-default", "usage-model-mystery", "usage-model-gpt-5"])
    #expect(rows.map(\.under) == [
        "Codex · $1.25 in · $10 out, per M tokens", "Claude Code · no price", "No price",
        "$3 in · $15 out · $0.125 cached, per M tokens",
    ])
    #expect(rows.map(\.lead) == ["$2.17", "42k tokens", nil, nil], "money where it's priced; nothing for a model nobody used")
    #expect(rows.map(\.tokens) == ["1.3M tokens", nil, nil, nil])
    #expect(usage.unpricedHint == "42k tokens in this period are on models with no price. An owner can set prices.")
    #expect(usage.showsModels)

    // The same model on two providers is two rows, told apart by the provider; one that cost nothing leads with its tokens.
    let twice = UsageReport(
        models: [
            ModelShare(provider: "codex", model: "gpt-6", spend: spend(1_000, cost: 31_000)),
            ModelShare(provider: "open_ai", model: "gpt-6", spend: spend(2_000, cost: 0)),
            ModelShare(provider: "ollama", model: "library/qwen", spend: spend(3_000, cost: 0)),
        ], total: spend(6_000, cost: 31_000))
    #expect(twice.modelRows.map(\.id) == ["usage-model-codex-gpt-6", "usage-model-open_ai-gpt-6", "usage-model-library-qwen"])
    #expect(Set(twice.modelRows.map(\.id)).count == 3)
    #expect(twice.modelRows.map(\.lead) == ["$0.031", "2k tokens", "3k tokens"] && twice.modelRows.map(\.tokens) == ["1k tokens", nil, nil])

    let quiet = UsageReport(total: spend(0))
    #expect(quiet.unpricedHint == nil && !quiet.showsModels && quiet.modelRows.isEmpty)
    #expect(UsageReport(total: spend(0), prices: [ModelPrice(model: "gpt-5", input: 3, output: 15)]).showsModels, "a price set still lists")
}

// Details

@Test func whatAnAgentIsOnIsTheStepItRuns() {
    let messages = [
        tool(1, "Read a.rs", at: noon),
        tool(2, "Run `cargo test`", at: noon, status: .inProgress),
        Message(id: 3, author: dato, at: noon, body: .tool(ToolCall(title: "Read b.rs", status: .inProgress))),
        Message(id: 4, author: rusa, at: noon, body: .agent(text: "Running the tests.")),
    ]
    #expect(doingNow(1, in: messages) == "Run `cargo test`")
    #expect(doingNow(2, in: messages) == "Read b.rs")
    #expect(doingNow(3, in: messages) == nil)
    #expect(doingNow(1, in: Array(messages.prefix(1))) == nil)
}

@Test func agentsStatusesReadAsTheOtherClientsSayThem() {
    #expect(statusWord(Status.ready) == "ready")
    #expect(statusWord(Status.working) == "working")
    #expect(statusWord(Status(rawValue: "Napping")) == "napping")
}

@Test func startWordsAreTheWebsKeys() {
    let english = I18n.Words()
    #expect(Trigger.schedule(Schedule(days: ["monday"], hour: 9, minute: 0)).words(english.say) == "Mondays at 09:00")
    #expect(Trigger.github(repo: "st3k0/rtveli", event: "issue_opened", label: nil).words(english.say) == "New issues in st3k0/rtveli")
    #expect(Trigger.github(repo: "st3k0/rtveli", event: "pull_request_opened", label: "bug").words(english.say)
        == "New pull requests labelled bug in st3k0/rtveli")
    #expect(Trigger.webhook.words(english.say) == "When its webhook is called")

    let test = I18n.Words(id: "xx", json: Data(#"{"New issues in {repo}": "Issues: {repo}"}"#.utf8))
    #expect(Trigger.github(repo: "a/b", event: "issue_opened", label: "").words(test.say) == "Issues: a/b")
}

@Test func aGitHubTriggersProblemIsShortAndPausedHidesIt() {
    let english = I18n.Words()
    let github = Trigger.github(repo: "st3k0/rtveli", event: "issue_opened", label: nil)
    var workflow = WorkflowState(id: 1, name: "Triage", channel: 1, trigger: github, github: GitHubWatch(problem: WatchProblem(type: "signed_out")))
    #expect(workflow.problemWords(english.say) == "GitHub isn't signed in")
    workflow.github = GitHubWatch(problem: WatchProblem(type: "repo_not_found"))
    #expect(workflow.problemWords(english.say) == "Can't find st3k0/rtveli")
    workflow.github = GitHubWatch(problem: WatchProblem(type: "failed", why: "HTTP 502"))
    #expect(workflow.problemWords(english.say) == nil, "tried again within the minute: not a lasting problem")
    workflow.github = GitHubWatch(problem: WatchProblem(type: "signed_out"))
    workflow.enabled = false
    #expect(workflow.problemWords(english.say) == nil)
}

@Test func aRunSaysWhatStartedIt() {
    let english = I18n.Words()
    let github = Run(id: 7, status: "running", trigger: "github",
                     event: TriggerEvent(kind: "github", summary: "#42 Pick the north rows", fields: ["url": "https://github.com/st3k0/harvest/issues/42"]))
    #expect(github.startedWords(english.say) == "Started by GitHub: #42 Pick the north rows")
    #expect(github.startedLink?.absoluteString == "https://github.com/st3k0/harvest/issues/42")
    #expect(Run(id: 6, status: "running", trigger: "webhook", event: TriggerEvent(kind: "webhook")).startedWords(english.say) == "Started by a webhook")
    #expect(Run(id: 5, status: "done", trigger: "schedule").startedWords(english.say) == "Started on schedule")
    #expect(Run(id: 4, status: "done", trigger: "manual").startedLink == nil)
    #expect(Run(id: 4, status: "done", trigger: "manual").startedWords(english.say) == "Started by hand")
    let step = RunStep(step: 5, number: 3, startedAt: 1, outcome: StepOutcome(type: "done"))
    #expect(Run(id: 9, status: "done", path: [step], trigger: "manual", fromStep: 5).startedWords(english.say) == "Started at step 3 by hand")
    #expect(Run(id: 3, status: "done").startedWords(english.say) == nil, "an older server doesn't say")
    let elsewhere = Run(id: 8, status: "done", trigger: "github", event: TriggerEvent(kind: "github", fields: ["url": "javascript:alert(1)"]))
    #expect(elsewhere.startedLink == nil)
}

@Test func whatThisVersionDoesNotKnowStillReads() throws {
    let english = I18n.Words()
    let json = #"""
        {"id": 9, "name": "Later", "channel": 1, "enabled": true, "trigger": {"type": "unknown"},
         "run": {"id": 3, "status": "running", "trigger": "unknown"},
         "deliveries": [{"at": 1, "outcome": {"type": "ignored", "reason": {"type": "other_event", "event": "push"}}},
                        {"at": 2, "outcome": {"type": "teleported"}}],
         "github": {"problem": {"type": "timed_out"}}}
        """#
    let workflow = try JSONDecoder().decode(WorkflowState.self, from: Data(json.utf8))
    #expect(workflow.trigger == .other("unknown"))
    #expect(workflow.trigger?.words(english.say) == "Starts in a way this version doesn't know")
    #expect(workflow.run?.startedWords(english.say) == "Started some other way")
    #expect(workflow.deliveries.map(\.outcome) == [.ignored(IgnoreReason(type: "other_event", event: "push")), .other("teleported")])
    #expect(workflow.github?.problem?.type == "timed_out" && workflow.problemWords(english.say) == nil)
}

@Test func aSecretSaysWhoCanUseItAndWhoSetIt() {
    let agents = [AgentState(id: 1, name: "Rusa"), AgentState(id: 2, name: "Dato"), AgentState(id: 3, name: "Eka"), AgentState(id: 4, name: "Lado")]
    let snapshot = Snapshot(me: nil, agents: agents)
    #expect(Secrets.scope(.all, in: snapshot) == ("Every agent", false))
    #expect(Secrets.scope(.agents([2, 1]), in: snapshot) == ("Dato, Rusa", false))
    #expect(Secrets.scope(.agents([1, 2, 3, 4]), in: snapshot) == ("Rusa, Dato and 2 more", false))
    #expect(Secrets.scope(.agents([9]), in: snapshot) == ("No agent can use it", true), "every agent it was kept for is gone")
    let now = Date(timestamp: 1_762_851_600_000)
    let token = Secret(id: 1, name: "GITHUB_TOKEN", scope: .agents([1]), hint: "••••3f9a", setBy: "Mk", updatedAt: 1_762_851_600_000)
    #expect(Secrets.meta(token, in: snapshot, now: now) == "••••3f9a · Rusa · Set by Mk, Today")
    let lost = Secret(id: 2, name: "A", scope: .all, hint: "••••", setBy: "Mk", updatedAt: 0, unreadable: true)
    #expect(Secrets.sorted([token, lost]).map(\.id) == [2, 1], "what needs setting again comes first")
    #expect(Secrets.answered(SecretAnswer(set: true, by: "Mk"), secret: "GITHUB_TOKEN", agent: "Rusa", me: "Mk") == "You set GITHUB_TOKEN for Rusa.")
    #expect(Secrets.answered(SecretAnswer(set: false, by: "Lela"), secret: "GITHUB_TOKEN", agent: "Rusa", me: "Mk") == "Lela said no to GITHUB_TOKEN.")
    #expect(Secrets.answered(SecretAnswer(set: true, kept: true, by: "Mk"), secret: "GITHUB_TOKEN", agent: "Rusa", me: "Mk") == "You kept GITHUB_TOKEN for Rusa.")
}

@Test func aCompactionIsSaidHowItWent() {
    let now = Date(timeIntervalSince1970: Double(noon) / 1000)
    let native = Compaction(at: noon - 5 * minute, how: .native, before: 182_000, after: 24_000)
    #expect(compactedWords(native, provider: "Codex", now: now, calendar: utc) == "Compacted 5 min ago: 182k → 24k")
    #expect(compactedWords(Compaction(at: noon - 2 * 60 * minute, how: .notes, before: 182_000), provider: "Codex", now: now, calendar: utc)
        == "Started afresh with notes 2 h ago")
    #expect(compactedWords(Compaction(at: noon, how: .provider), provider: "Claude Code", now: now, calendar: utc)
        == "Compacted by Claude Code by itself just now")
    #expect(ago(noon - 26 * 60 * minute, now: now, calendar: utc) == "Yesterday")
    #expect([950, 24_000, 24_500, 182_000, 1_200_000, 2_000_000].map(tokenCount) == ["950", "24k", "25k", "182k", "1.2M", "2M"])
    #expect(compactAtWords(80) == "Compacts by itself at 80% full" && compactAtWords(nil) == "Never compacts by itself")
}

@Test func compactingWaitsForTheTurnAndSaysWhy() {
    #expect(compactHeld(name: "Rusa", session: nil) == "Rusa has no conversation to compact here yet.")
    #expect(compactHeld(name: "Rusa", session: SessionState(agent: 1, status: .idle), briefly: true) == "Nothing to compact yet")
    #expect(compactHeld(name: "Rusa", session: SessionState(agent: 1, status: .working)) == "Rusa is working. It can compact once its turn is over.")
    #expect(compactHeld(name: "Rusa", session: SessionState(agent: 1, status: .working), briefly: true) == "Once its turn is over")
    #expect(compactHeld(name: "Rusa", session: SessionState(agent: 1, status: .working, compacting: true)) == "Rusa is already compacting its context.")
    #expect(compactHeld(name: "Rusa", session: SessionState(agent: 1, status: .working, compacting: true), briefly: true) == "Already compacting")
    #expect(compactHeld(name: "Rusa", session: SessionState(agent: 1, status: .ready)) == nil)
}

@Test func theAgentFormKeepsWhenItCompacts() {
    let spec = AgentSpec(name: "Eka", instructions: "", provider: .object(["kind": "codex"]), folder: "/a/Eka", compactAt: 60)
    var draft = AgentDraft(agent: 3, spec: spec, face: Look(shape: "round", color: "red"))
    #expect(draft.spec.compactAt == 60)
    draft.compactAt = nil
    #expect(draft.spec.compactAt == nil)
    draft.stepCompact(more: true)
    #expect(draft.spec.compactAt == 65, "stepping picks the percent again, as it was")
    for _ in 0..<10 { draft.stepCompact(more: true) }
    #expect(draft.compactPercent == 95)
    #expect(AgentDraft(look: Look(shape: "round", color: "red"), agentsFolder: nil).spec.compactAt == 80)
}

@Test func accountsSayWhereTheyStandAndHowTheySignIn() {
    let work = Account(id: 2, kind: "claude_code", name: "Work", signIn: .folder(path: "/srv/accounts/work"))
    let spare = Account(id: 3, kind: "claude_code", name: "Spare", signIn: .secret(4))
    let pool = Account(id: 5, kind: "custom", name: "Pool", signIn: .secret(4, variable: "POOL_KEY"))
    let token = Secret(id: 4, name: "CLAUDE_SPARE_TOKEN", scope: .all, hint: "••••", setBy: "Mk", updatedAt: noon)
    let owner = Snapshot(
        me: Person(id: 1, name: "Mk", role: .owner),
        agents: [AgentState(id: 1, name: "Rusa", providerKind: "claude_code")],
        accounts: [AccountState(account: work, inUse: true), AccountState(account: spare, limitedUntil: noon)],
        ownSignIns: [OwnSignIn(kind: "claude_code", limitedUntil: noon), OwnSignIn(kind: "codex", inUse: true)],
        secrets: [token])

    // Only providers an agent is on (or that have accounts) show.
    #expect(owner.shownAccountKinds == ["claude_code"])
    #expect(owner.accountInUse("claude_code") == 2 && owner.accountInUse("codex") == nil)

    // At its limit wins over in use.
    #expect(Accounts.standing(limitedUntil: noon, inUse: true) == .limited(until: noon))
    #expect(Accounts.words(.inUse) == "In use" && Accounts.words(.idle) == nil)
    #expect(Accounts.words(.limited(until: noon), now: Date(timestamp: noon))?.hasPrefix("Limit reached · back at ") == true)

    #expect(Accounts.signIn(work, in: owner).words == "Own folder · /srv/accounts/work")
    #expect(Accounts.signIn(spare, in: owner).words == "Token from Secrets: CLAUDE_SPARE_TOKEN")
    #expect(Accounts.signIn(pool, in: owner).words == "Token from Secrets: CLAUDE_SPARE_TOKEN, as POOL_KEY")
    let unreadable = Snapshot(me: owner.me, secrets: [Secret(id: 4, name: "T", scope: .all, hint: "", setBy: "", updatedAt: 0, unreadable: true)])
    #expect(Accounts.signIn(spare, in: unreadable).warn)

    // A member sees neither folders' paths nor secrets' names.
    let member = Snapshot(me: Person(id: 2, name: "Eka", role: .member))
    #expect(Accounts.signIn(Account(id: 2, kind: "codex", name: "Work", signIn: .folder(path: "")), in: member).words == "Own folder")
    #expect(Accounts.signIn(spare, in: member) == ("A token from Secrets", false))
    #expect(member.ownSignInName == "The server's sign-in")
}

@Test func movingAnAccountCountsPlacesAsTheCoreDoes() {
    let list = [2, 3, 5].map { AccountState(account: Account(id: $0, kind: "codex", name: "\($0)", signIn: .folder(path: ""))) }
    #expect(Accounts.place(of: 2, up: true, in: list) == nil)
    #expect(Accounts.place(of: 3, up: true, in: list) == 0)
    #expect(Accounts.place(of: 3, up: false, in: list) == 2)
    #expect(Accounts.place(of: 5, up: false, in: list) == nil)
    // List's onMove counts the place before the moved row is taken out; the core, after.
    #expect(Accounts.place(from: [0], to: 3).map { [$0.from, $0.to] } == [0, 2])
    #expect(Accounts.place(from: [2], to: 0).map { [$0.from, $0.to] } == [2, 0])
    #expect(Accounts.place(from: [1], to: 2) == nil)
}

@Test func thePillShowsEachProvidersAccountInUse() {
    let windows = [UsageWindow(label: "5-hour", usedPercent: 40)]
    let snapshot = Snapshot(
        me: nil,
        planUsage: [ProviderUsage(kind: "claude_code", windows: windows), ProviderUsage(kind: "claude_code", account: 2, windows: windows)],
        accounts: [AccountState(account: Account(id: 2, kind: "claude_code", name: "Work", signIn: .folder(path: "")), inUse: true)],
        ownSignIns: [OwnSignIn(kind: "claude_code")])
    #expect(snapshot.planInUse.map(\.account) == [2])
    // An older server: one per provider, no accounts.
    #expect(Snapshot(me: nil, planUsage: [ProviderUsage(kind: "codex", windows: windows)]).planInUse.count == 1)
}
