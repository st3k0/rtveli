import Foundation
import Testing

@testable import RtveliKit

// The fixtures are written by the Rust side (`crates/rtveli-core/tests/wire.rs`): what a server
// really sends and takes. These tests are what keeps the hand-written Swift types honest.

func fixture(_ name: String) throws -> Data {
    let url = try #require(Bundle.module.url(forResource: name, withExtension: "json", subdirectory: "Fixtures"))
    return try Data(contentsOf: url)
}

func decode<T: Decodable>(_ type: T.Type, _ name: String) throws -> T {
    try JSONDecoder().decode(type, from: try fixture(name))
}

@Test func aSnapshotReadsAsTheServerWroteIt() throws {
    let snapshot = try decode(Snapshot.self, "snapshot")
    #expect(snapshot.me == Person(id: 1, name: "Mirian", role: .owner))
    #expect(snapshot.isOwner)
    #expect(snapshot.people.map(\.name) == ["Mirian", "Lela"])
    #expect(snapshot.busy)

    // Agents: their own fields sit beside the state's, and the status is capitalised.
    #expect(snapshot.agents.map(\.name) == ["Rusa", "Dato", "Eka"])
    // Dato runs on Codex, which edits and runs sandboxed commands in its folder without asking.
    #expect(snapshot.agents.map(\.editsWithoutAskingInFolder) == [false, true, false])
    #expect(snapshot.agents[1].spec?.extra["edits_without_asking_in_folder"] == nil, "the state's, not the agent's")
    let rusa = try #require(snapshot.agent(1))
    #expect(rusa.status == .working && rusa.status.isBusy)
    #expect(rusa.role == "You fix failing tests.")
    #expect(rusa.runsOn == "Claude Code (claude-sonnet-4-5)")
    #expect(rusa.providerKind == "claude_code")
    #expect(rusa.directChannel == 2)
    #expect(rusa.face == Look(shape: "square", color: "green"))
    #expect(rusa.branch?.name == "rtveli/rusa" && rusa.branch?.changes.insertions == 12)
    #expect(snapshot.agent(2)?.face == Look(shape: "gem", color: "teal"))
    #expect(snapshot.agent(2)?.branch == nil)
    #expect(snapshot.agent(3)?.status == .stopped)
    #expect(snapshot.agent(3)?.held == "Eka reached today's budget.")
    #expect(snapshot.agent(3)?.paused == true && snapshot.agent(1)?.paused == false)

    // Channels, flattened the same way.
    #expect(snapshot.channels.map(\.name) == ["harvest", "Rusa", "Dato", "Eka"])
    let harvest = try #require(snapshot.channel(1))
    #expect(harvest.kind == .group && harvest.topic == "Ship v2")
    #expect(harvest.members == [1, 2] && harvest.lead == 1)
    #expect(harvest.streaming == [117] && harvest.asking && harvest.unread == 2)
    #expect(harvest.sessions.first?.waiting == [
        Waiting(id: 7, kind: "handoff", from: "Dato", preview: "Add a test for the last slot of the day.", message: 118),
        Waiting(id: 8, kind: "message", from: "Lela", preview: "Plan the deposit refunds", message: 102, plan: true, model: "claude-opus-5-5"),
    ])
    #expect(harvest.sessions.map(\.status) == [.working, .ready])
    #expect(harvest.sessions[0].queued == 2 && harvest.sessions[1].streaming)
    #expect(harvest.busySessions.map(\.agent) == [1])
    #expect(harvest.preview?.author == .agent(id: 2, name: "Dato"))
    let ask = try #require(harvest.permissions.first)
    #expect(ask.agent == 1 && ask.request.title == "Run `cargo test`")
    #expect(ask.request.options.map(\.id) == ["allow", "always", "reject"])
    #expect(ask.request.options.map(\.allows) == [true, true, false])
    #expect(snapshot.channel(2)?.kind == .direct)
    // Of what waits, only an agent waiting in the person's browser is read from the list.
    #expect(snapshot.browserWaits == [BrowserWait(channel: 1, agent: 1, text: "Sign in to GitHub, then press Continue.")])
    #expect(snapshot.browserWaits(in: 1).count == 1 && snapshot.browserWaits(in: 2).isEmpty)
    #expect(snapshot.pageSites == [PageSite(channel: 1, agent: 2, site: "example.com")])

    // Workflows and the run that waits.
    #expect(snapshot.workflows.map(\.name) == ["Release", "Harvest notes", "Morning check", "Harvest day"])
    #expect(snapshot.workflows[0].run?.awaitsApproval == true)
    #expect(snapshot.workflows[1].run == nil)
    #expect(snapshot.isWaiting(run: 5) && !snapshot.isWaiting(run: 4))
    #expect(snapshot.workflows[0].enabled && snapshot.workflows[0].schedule == nil)
    #expect(snapshot.workflows[1].schedule == Schedule(days: ["monday"], hour: 9, minute: 0))
    #expect(snapshot.workflows[1].nextRunText == "Mon 17 Nov 09:00")
    // What starts each: by hand, a schedule, a webhook, GitHub; with the deliveries and GitHub's checks.
    #expect(snapshot.workflows[0].trigger == nil && snapshot.workflows[2].trigger == .webhook)
    #expect(snapshot.workflows[3].trigger == .github(repo: "st3k0/harvest", event: "issue_opened", label: "harvest"))
    let deliveries = snapshot.workflows[2].deliveries
    #expect(deliveries.map(\.outcome) == [.started(run: 6), .ignored(IgnoreReason(type: "not_json"))])
    #expect(deliveries[0].summary == "Frost tonight" && deliveries[0].keys == ["low", "title"] && deliveries[1].keys.isEmpty)
    #expect(snapshot.workflows[3].deliveries[1].outcome == .ignored(IgnoreReason(type: "no_label", label: "harvest")))
    #expect(snapshot.workflows[3].github == GitHubWatch(checkedAt: 1762856400000, problem: WatchProblem(type: "signed_out")))
    #expect(snapshot.workflows[2].github == nil)
    // A run says how it started, and what GitHub or the webhook brought.
    #expect(snapshot.workflows[0].run?.trigger == "manual" && snapshot.workflows[0].run?.event == nil)
    let event = snapshot.workflows[3].run?.event
    #expect(snapshot.workflows[3].run?.trigger == "github" && event?.kind == "github" && event?.summary == "#42 Pick the north rows")
    #expect(event?.fields["url"] == "https://github.com/st3k0/harvest/issues/42")
    #expect(snapshot.workflows[1].lastRun?.status == "done")
    // A run started by hand at a later step says which; one from the first step doesn't.
    #expect(snapshot.workflows[0].lastRun?.fromStep == 3 && snapshot.workflows[0].lastRun?.path?.first?.number == 3)
    #expect(snapshot.workflows[1].lastRun?.fromStep == nil)
    // The live run's path, step by step; a run from before paths has none.
    let path = snapshot.workflows[0].run?.path ?? []
    #expect(path.map(\.step) == [1, 2, 1, 3, 2] && path.map(\.number) == [1, 2, 1, 3, 2])
    #expect(path.map(\.outcome.type) == ["done", "rejected", "failed", "done", "waiting"])
    #expect(path[1].outcome.note == "Bump the version." && path[2].outcome.why == "the tests failed")
    #expect(path[0].startedAt == 1762855740000 && path[0].finishedAt == 1762855800000 && path[4].finishedAt == nil)
    #expect(snapshot.workflows[1].lastRun?.path == nil)
    // A run waiting at a Wait step stays running, with when it goes on; a decision's outcome reads.
    let waiting = snapshot.workflows[2].run
    #expect(waiting?.status == "running" && !(waiting?.awaitsApproval ?? true) && waiting?.resumeAt == 1762857960000)
    #expect(waiting?.path?.map(\.outcome.type) == ["decided", "waiting"])
    #expect(snapshot.workflows[0].run?.resumeAt == nil)
    #expect(waiting?.threads.map(\.resumeAt) == [1762857960000])
    // Lines running at once: a thread each, one working and one waiting for approval, so the run's
    // summary reads as running, yet it does wait on an approval, and only that step's card does.
    let lines = snapshot.workflows[3].run
    #expect(lines?.status == "running" && lines?.awaitsApproval == true)
    #expect(lines?.threads.map(\.id) == [1, 2] && lines?.threads.map(\.status) == ["running", "awaiting_approval"])
    #expect(lines?.approvalSteps == [3] && snapshot.workflows[0].run?.approvalSteps == [2])
    #expect(snapshot.isWaiting(run: 7, step: 3) && !snapshot.isWaiting(run: 7, step: 2) && snapshot.isWaiting(run: 7, step: nil))
    #expect(snapshot.isWaiting(run: 5, step: 2) && !snapshot.isWaiting(run: 5, step: 3))
    #expect(lines?.path?.map(\.thread) == [nil, 1, 2])
    #expect(snapshot.skills.map(\.name) == ["review"])

    // How much of each account's plan is used: the account in use first, so the pill shows it.
    #expect(snapshot.planUsage == [
        ProviderUsage(kind: "claude_code", account: 2, windows: [UsageWindow(label: "5-hour", usedPercent: 42.5, resetsAt: 1_762_862_400_000)]),
        ProviderUsage(kind: "claude_code", windows: [UsageWindow(label: "5-hour", usedPercent: 100, resetsAt: 1_762_860_600_000)]),
    ])
    #expect(snapshot.planInUse.map(\.account) == [2])
    #expect(snapshot.plan("claude_code", account: nil)?.windows.first?.usedPercent == 100)

    // Accounts: each provider's own sign-in first, then those added to it, in order.
    #expect(snapshot.accounts.map(\.account.name) == ["Work", "Spare"])
    #expect(snapshot.accounts[0].account.signIn == .folder(path: "/srv/rtveli/accounts/claude_code-work"))
    #expect(snapshot.accounts[0].inUse && snapshot.accounts[0].limitedUntil == nil)
    #expect(snapshot.accounts[0].signInCommand?.command == "CLAUDE_CONFIG_DIR='/srv/rtveli/accounts/claude_code-work' claude")
    #expect(snapshot.accounts[1].account.signIn == .secret(4) && snapshot.accounts[1].signInCommand == nil)
    #expect(snapshot.ownSignIns.map(\.kind) == ["claude_code", "codex"])
    #expect(snapshot.ownSignIn("claude_code")?.limitedUntil == 1_762_860_600_000 && snapshot.ownSignIn("codex")?.inUse == true)
    #expect(snapshot.accountInUse("claude_code") == 2 && snapshot.accountInUse("codex") == nil)

    // Side questions: only the reader's, with the answer as far as it's come.
    #expect(snapshot.sideQuestions == [
        SideQuestion(agent: 1, channel: 1, question: "Which test failed first?", answer: "`sign_in::expires`, at 9:02", state: "asking"),
        SideQuestion(agent: 2, channel: 1, question: "Did anyone change the deploy script?", state: "failed", error: "Dato stopped before answering."),
    ])
    #expect(snapshot.sideQuestions[0].isAsking && !snapshot.sideQuestions[1].isAsking)

    // Pins: only the reader's, in the order they pinned them.
    #expect(snapshot.pinned == [1, 3])
}

@Test func theUsageReportReads() throws {
    let usage = try decode(UsageReport.self, "usage")
    #expect(usage.days.map(\.day) == ["Nov 10", "Nov 11"])
    #expect(usage.total.tokens.total == 1_302_000 && usage.total.costMicros == 2_170_000)
    #expect(usage.agents.map(\.name) == ["Rusa", "Margaret"])
    #expect(usage.agents[1].id == nil && usage.agents[1].spend.costMicros == nil, "a deleted agent, on a model with no price")
    #expect(usage.channels.map(\.name) == ["harvest"])
    #expect(usage.budgets.map(\.limit) == [Limit(kind: "dollars", amount: 20_000_000), Limit(kind: "tokens", amount: 500_000)])
    #expect(usage.budgets[0].agent == nil && usage.budgets[1].agent == 3 && usage.budgets[1].name == "Eka")
}

@Test func theUsageReportSaysWhatCameBeforeAndWhatHasNoPrice() throws {
    let usage = try decode(UsageReport.self, "usage")
    #expect(usage.days.map(\.date) == ["2026-11-10", "2026-11-11"])
    #expect(usage.previous == Spend(tokens: .init(input: 900_000, output: 45_000), costMicros: 1_600_000))
    #expect(usage.unpriced == Spend.Tokens(input: 40_000, output: 2_000))
    let price = ModelPrice(model: "gpt-6-luna", input: 1.25, output: 10)
    #expect(usage.models == [ModelShare(provider: "codex", model: "gpt-6-luna", spend: usage.total, price: price)])
    #expect(usage.prices == [price])
}

@Test func anOlderServersUsageReportStillReads() throws {
    // No dates, nothing about before or about prices, and tokens without their cached part.
    let json = """
        {"days": [{"day": "Nov 10", "spend": {"tokens": {"input": 5, "output": 1}}}],
         "agents": [{"id": 1, "name": "Rusa", "spend": {"tokens": {"input": 5, "output": 1}}}], "channels": [],
         "models": [{"provider": "codex", "model": "gpt-5", "spend": {"tokens": {"input": 5, "output": 1}}, "price": null}],
         "total": {"tokens": {"input": 5, "output": 1}}, "prices": []}
        """
    let usage = try JSONDecoder().decode(UsageReport.self, from: Data(json.utf8))
    #expect(usage.days == [DaySpend(day: "Nov 10", spend: usage.total)] && usage.days[0].date.isEmpty)
    #expect(usage.previous == nil && usage.unpriced.isEmpty && usage.total.tokens.cached == 0)
    #expect(usage.models == [ModelShare(provider: "codex", model: "gpt-5", spend: usage.total)])
    #expect(usage.agents.count == 1 && usage.prices.isEmpty && usage.budgets.isEmpty)
}

@Test func aNewerServersUsageReportStillReads() throws {
    // Keys this app doesn't know, wherever they are; a model and a price shaped differently; a
    // "previous" it can't read.
    let json = """
        {"days": [{"day": "Nov 10", "date": "2026-11-10", "weekday": 2,
                   "spend": {"tokens": {"input": 5, "output": 1, "cached": 3, "reasoning": 2}, "cost_micros": 7, "currency": "usd"}}],
         "agents": [{"id": 1, "name": "Rusa", "spend": {"tokens": {"input": 5, "output": 1, "cached": 3}}, "rank": 1}],
         "channels": [],
         "models": [
           {"provider": "codex", "model": "gpt-7", "tier": "flex", "spend": {"tokens": {"input": 5, "output": 1, "cached": 3}},
            "price": {"model": "gpt-7", "input": 1, "output": 2, "cached": 0.5, "batch": 0.1}},
           {"model": 7}],
         "total": {"tokens": {"input": 5, "output": 1, "cached": 3}, "cost_micros": 7},
         "previous": {"tokens": "many"},
         "unpriced": {"input": 1, "output": 1, "cached": 0, "why": "plan"},
         "forecast": {"next": 12},
         "prices": [{"model": "gpt-7", "input": 1, "output": 2, "cached": 0.5}, 5],
         "budgets": []}
        """
    let usage = try JSONDecoder().decode(UsageReport.self, from: Data(json.utf8))
    #expect(usage.days[0].date == "2026-11-10" && usage.days[0].spend.tokens == Spend.Tokens(input: 5, output: 1, cached: 3))
    let price = ModelPrice(model: "gpt-7", input: 1, output: 2, cached: 0.5)
    #expect(usage.models.map(\.model) == ["gpt-7"] && usage.models[0].price == price, "the model it can't read is left out, alone")
    #expect(usage.prices == [price])
    #expect(usage.previous == nil, "no word on what came before, rather than no report")
    #expect(usage.unpriced.total == 2 && usage.total.costMicros == 7)
}

@Test func aNewerServersPlanAndBudgetsStillRead() throws {
    let json = """
        {"me": null, "agents": [], "channels": [], "plan_usage": [
          {"kind": "warp", "windows": [{"label": "Daily", "used_percent": 12, "extra": 1}]},
          {"kind": 7}
        ], "workflows": [{"id": 1, "name": "Tidy", "channel": 2}]}
        """
    let snapshot = try JSONDecoder().decode(Snapshot.self, from: Data(json.utf8))
    #expect(snapshot.planUsage == [ProviderUsage(kind: "warp", windows: [UsageWindow(label: "Daily", usedPercent: 12)])])
    #expect(snapshot.workflows.first?.enabled == true, "an older server doesn't say whether a workflow is on")

    let report = """
        {"total": {"tokens": {"input": 1, "output": 2}}, "budgets": [
          {"agent": null, "limit": {"kind": "minutes", "amount": 90}, "spent": {"tokens": {"input": 0, "output": 0}}},
          {"agent": null, "limit": "none"}
        ]}
        """
    let usage = try JSONDecoder().decode(UsageReport.self, from: Data(report.utf8))
    #expect(usage.budgets.map(\.limit) == [Limit(kind: "minutes", amount: 90)], "a kind of limit this app doesn't know is kept")
    #expect(usage.days.isEmpty && usage.total.tokens.total == 3)
}

@Test func everyKindOfEntryReads() throws {
    let channel = try decode(ChannelMessages.self, "channel_complete")
    #expect(channel.channel == 1 && channel.complete && channel.earlier && channel.rev == 40)
    // A run of the server is a number over the whole 64 bits: more than a signed one holds.
    #expect(channel.epoch == 17_293_822_569_102_704_642)
    #expect(channel.messages.map(\.id) == Array(100...122))

    // Nothing the server sends today is unknown to the app.
    for message in channel.messages {
        if case .unknown = message.body { Issue.record("message \(message.id) has a body the app doesn't know") }
        if case .unknown = message.author { Issue.record("message \(message.id) has an author the app doesn't know") }
    }
    let kinds = Set(channel.messages.map(\.body.type))
    #expect(
        kinds == [
            "user", "agent", "thought", "tool", "handoff", "checkpoint", "workflow_step", "approval", "question",
            "plan", "attempts", "notice", "error", "thread_report", "secret_ask",
        ])
    #expect(channel.messages.first { $0.id == 118 }?.body == .plan(
        text: "Open group bookings for the autumn",
        steps: [
            PlanStep(text: "Add a group size to the booking form", status: "done"),
            PlanStep(text: "Check the cellar's capacity", status: "running"),
            PlanStep(text: "Write the tests"),
        ],
        state: .approved, by: "Lela"))
    guard case .attempts(let asked, let attempts, let kept, _) = channel.messages.first(where: { $0.id == 119 })?.body else {
        Issue.record("no attempts")
        return
    }
    #expect(asked == "Why is the last tasting refused?" && kept == nil)
    #expect(attempts.map(\.status) == ["done", "running"])
    #expect(attempts.first?.changes == Changes(files: 1, insertions: 1, deletions: 1) && attempts.first?.answer == "Changed `<` to `<=`.")

    let byID = Dictionary(uniqueKeysWithValues: channel.messages.map { ($0.id, $0) })
    let first = try #require(byID[100])
    #expect(first.author == .person(id: 2, name: "Lela"))
    #expect(first.at == 1_762_855_200_000)
    guard case .user(let text, let attachments, let reply, let edited, let steered) = first.body else {
        Issue.record("100 is a person's message")
        return
    }
    #expect(text == "Here's the failing log.")
    #expect(attachments == [Attachment(id: 9, name: "booking.png", size: 245_760)])
    #expect(attachments[0].isImage)
    #expect(reply == Reply(message: 90, author: "Rusa", text: "Which test fails?"))
    #expect(edited == 1_762_855_260_000)
    #expect(steered.isEmpty)
    #expect(byID[101]?.author == .user)
    guard case .user(_, _, _, _, let into)? = byID[101]?.body else {
        Issue.record("101 is a message typed at the computer")
        return
    }
    #expect(into == [1], "it went into the turn Rusa was on")

    let ran = try #require(byID[104]?.body.toolCall)
    #expect(ran.title == "Run `cargo test sign_in`" && ran.kind == "execute" && ran.status == .completed)
    #expect(ran.input == "cargo test sign_in" && ran.output == "test sign_in ... FAILED")
    let edit = try #require(byID[105]?.body.toolCall)
    #expect(edit.edits.count == 3)
    #expect(edit.edits[0].oldText != nil && edit.edits[1].oldText == nil && edit.edits[2].diff != nil)
    #expect(byID[106]?.body.toolCall?.status == .failed)

    #expect(byID[107]?.spent?.tokens.total == 12_780 && byID[107]?.spent?.costMicros == 31_000)
    #expect(byID[107]?.model == "claude-opus-5-5" && byID[100]?.model == nil)
    #expect(byID[108]?.body == .handoff(to: AgentRef(id: 2, name: "Dato"), task: "Review the expiry fix.", branch: "rtveli/rusa"))
    #expect(byID[109]?.body == .checkpoint(commit: "3f9c2ab71d0e", files: 2, insertions: 12, deletions: 3))
    #expect(byID[110]?.author == .system)
    #expect(byID[111]?.body == .approval(workflow: "Release", run: 5, step: 2, text: "Ship it?", approved: nil))
    #expect(byID[112]?.body == .question(text: "Squash the commits?", options: ["Squash", "Keep them"], answer: nil))
    #expect(
        byID[113]?.body
            == .approval(workflow: "Release", run: 4, text: "Ship last week's?", approved: false, note: "Add the changelog first."))
    #expect(byID[114]?.body == .question(text: "Which branch?", options: [], answer: Answer(text: "main", by: "Mirian")))
    #expect(byID[115]?.body == .notice(text: "Stopped."))
    #expect(byID[116]?.body == .error(text: "Claude Code stopped (exit code 1)"))
    #expect(
        byID[120]?.body
            == .threadReport(thread: 4, title: "Fix CSV export", summary: "Export now quotes fields with commas.", outcome: "done"))
    #expect(
        byID[121]?.body
            == .secretAsk(name: "SENTRY_AUTH_TOKEN", why: "To read the crash reports for the export bug.", exists: false, answer: nil))
    #expect(byID[121]?.body.text == "To read the crash reports for the export bug.")
    #expect(
        byID[122]?.body
            == .secretAsk(name: "OPENAI_API_KEY", why: "To summarise the tickets.", exists: true, answer: SecretAnswer(set: true, kept: true, by: "Mirian")))
    #expect(channel.thread == nil && channel.messages.allSatisfy { $0.thread == nil })
}

@Test func aThreadsMessagesReadAsAChannels() throws {
    let thread = try decode(ChannelMessages.self, "thread_complete")
    #expect(thread.channel == 1 && thread.thread == 4 && thread.complete && !thread.earlier)
    #expect(thread.messages.map(\.id) == [131, 132] && thread.messages.allSatisfy { $0.thread == 4 })
    let view = ChannelView(thread)
    #expect(view.thread == 4)
    #expect(view.merging(try decode(ChannelMessages.self, "channel_changes")) == nil, "the main chat's changes aren't the thread's")
}

@Test func threadsInTheStateRead() throws {
    let snapshot = try decode(Snapshot.self, "snapshot")
    #expect(snapshot.threads.map(\.id) == [4, 5])
    let csv = try #require(snapshot.thread(4))
    #expect(csv.channel == 1 && csv.parent == 117 && csv.agent == 1 && csv.title == "Fix CSV export")
    #expect(csv.startedBy == .agent(id: 1, name: "Rusa") && csv.branch == "rtveli-threads/rusa/fix-csv-export")
    #expect(csv.state == .done && csv.replies == 2 && csv.unread == 1 && !csv.archived)
    #expect(csv.changes == DiffStat(files: 2, insertions: 12, deletions: 3) && csv.summary == "Export now quotes fields with commas.")
    #expect(csv.sessions.map(\.agent) == [1])
    let test = try #require(snapshot.thread(5))
    #expect(test.archived && test.state == .asking && test.streaming == [134] && test.sessions.first?.queued == 1)
    #expect(snapshot.agent(1)?.threadLimit == 1 && snapshot.agent(1)?.threadsShareFolder == true)
    #expect(snapshot.agent(1)?.spec?.threadsAtOnce == 3)
}

@Test func theVaultReadsWithoutAnyValue() throws {
    let snapshot = try decode(Snapshot.self, "snapshot")
    #expect(
        snapshot.secrets == [
            Secret(id: 1, name: "GITHUB_TOKEN", scope: .all, hint: "••••9f2c", setBy: "Mirian", updatedAt: 1_762_851_600_000, nextStart: [1]),
            Secret(
                id: 2, name: "OPENAI_API_KEY", scope: .agents([2]), hint: "••••", setBy: "Mirian", updatedAt: 1_762_819_200_000,
                unreadable: true),
        ])
    #expect(snapshot.secret(named: "OPENAI_API_KEY")?.scope.allows(1) == false)
    #expect(snapshot.appSecrets == [AppSecrets(app: "context7", environment: ["CONTEXT7_URL"], missing: ["CONTEXT7_API_KEY"])])
    #expect(
        snapshot.secretAsks == [
            SecretAsk(
                channel: 1, agent: 1, message: 121, name: "SENTRY_AUTH_TOKEN", why: "To read the crash reports for the export bug.",
                exists: true)
        ])
    // A member's state has no vault at all, and an older server's neither.
    let bare = try JSONDecoder().decode(Snapshot.self, from: Data(#"{"agents": [], "channels": []}"#.utf8))
    #expect(bare.secrets.isEmpty && bare.appSecrets.isEmpty && bare.secretAsks.isEmpty)
    // A member's asks say nothing of the vault, `exists` included: they still read.
    let member = try JSONDecoder().decode(Snapshot.self, from: Data(#"""
        {"agents": [], "channels": [], "needs": [{"kind": "secret", "channel": 1, "agent": 1, "message": 121, "name": "SENTRY_AUTH_TOKEN", "why": "To read the crash reports."}]}
        """#.utf8))
    #expect(member.secretAsks == [SecretAsk(channel: 1, agent: 1, message: 121, name: "SENTRY_AUTH_TOKEN", why: "To read the crash reports.")])
}

@Test func secretNamesAreCheckedAsTheCoreChecksThem() {
    #expect(Secret.normalize(" openai-api key ") == "OPENAI_API_KEY")
    #expect(Secret.problem(with: "OPENAI_API_KEY") == nil)
    #expect(Secret.problem(with: "_X1") == nil)
    #expect(Secret.problem(with: "1X") == .badName)
    #expect(Secret.problem(with: "") == .badName)
    #expect(Secret.problem(with: "A.B") == .badName)
    #expect(Secret.problem(with: String(repeating: "A", count: 65)) == .badName)
    #expect(Secret.problem(with: "PATH") == .reserved)
    #expect(Secret.problem(with: "RTVELI_HUB_TOKEN") == .reserved)
    #expect(Secret.problem(with: "GITHUB_TOKEN", taken: ["GITHUB_TOKEN"]) == .taken)
}

@Test func changesAndEarlierPagesRead() throws {
    let changes = try decode(ChannelMessages.self, "channel_changes")
    #expect(!changes.complete && changes.rev == 42 && changes.messages.map(\.id) == [117, 130])
    let page = try decode(EarlierMessages.self, "earlier")
    #expect(page.more && page.messages.map(\.id) == [89, 90])
}

@Test func commandsAreWrittenAsTheCoreReadsThem() throws {
    let ours: [Command] = [
        .send(channel: 1, text: "@Rusa deploy"),
        .send(channel: 1, text: "Here it is.", attachments: [9, 10], replyTo: 107),
        .send(channel: 1, text: "@Rusa plan the expiry fix", model: "claude-opus-5-5", plan: true),
        .sendAttempts(channel: 1, text: "Make sign-in faster", attachments: [9], agents: [1, 2]),
        .keepAttempt(channel: 1, message: 119, agent: 2, merge: true),
        .keepAttempt(channel: 1, message: 119, agent: 1, merge: false),
        .forkChannel(channel: 1, message: 117),
        .editMessage(channel: 1, message: 102, text: "@Rusa fix it"),
        .markRead(channel: 1, message: 117),
        .pinChat(channel: 1, pinned: true),
        .pinChat(channel: 3, pinned: false),
        .answerPermission(channel: 1, agent: 1, optionID: "allow"),
        .answerPermission(channel: 1, agent: 1, optionID: nil),
        .addPermissionRule(agent: 1, pattern: "Run `cargo test`", allow: true),
        .allowSite(channel: 1, agent: 1, site: "example.com", allow: true, always: false),
        .answerApproval(run: 5, step: 2, approve: false, note: "Add the changelog first."),
        .answerQuestion(channel: 1, message: 112, answer: "Squash"),
        .cancel(channel: 1),
        .cancelQueued(channel: 1, item: 7),
        .moveQueued(channel: 1, item: 7, up: true),
        .runQueuedNow(channel: 1, item: 7),
        .steerQueued(channel: 1, item: 7),
        .steer(channel: 1, text: "Use the staging database"),
        .askSideQuestion(channel: 1, agent: 1, text: "Which test failed first?"),
        .stopSideQuestion(agent: 1),
        .dismissSideQuestion(agent: 1),
        .pauseAgent(agent: 3, paused: true),
        .compactAgent(channel: 1, agent: 1),
        .compactAgent(channel: 1, agent: 1, thread: 4),
        .answerPlan(channel: 1, message: 118, answer: .approve),
        .answerPlan(channel: 1, message: 118, answer: .edit(note: "Ask about deposits first")),
        .answerPlan(channel: 1, message: 118, answer: .discard),
        .restartAgent(agent: 3, channel: 4),
        .continueOnce(agent: 3),
        .stopAll,
        .startThread(channel: 1, parent: 117, agent: 2, text: "Check the other bookings too"),
        .startThread(channel: 1, text: "@Rusa fix the CSV export", attachments: [9]),
        .send(channel: 1, text: "Quote the commas too", thread: 4),
        .steer(channel: 1, text: "Skip the empty rows", thread: 4),
        .askSideQuestion(channel: 1, agent: 1, text: "Which rows broke it?", thread: 4),
        .answerPermission(channel: 1, agent: 1, optionID: "allow", thread: 4),
        .markRead(channel: 1, message: 132, thread: 4),
        .stopThread(thread: 4),
        .renameThread(thread: 4, title: "Fix the CSV export"),
        .archiveThread(thread: 4),
        .restoreThread(thread: 4),
        .deleteThread(thread: 4),
        .mergeThread(thread: 4),
        .runWorkflow(workflow: 2),
        .runWorkflow(workflow: 1, fromStep: 3),
        .createAgent(
            spec: AgentSpec(
                name: "Fixer", instructions: "You fix bugs and keep the tests green.", provider: .object(["kind": "claude_code"]),
                folder: "/srv/rtveli/agents/Fixer", look: Look(shape: "triangle", color: "sky"), isolated: true)),
        .updateAgent(
            agent: 1,
            spec: AgentSpec(
                name: "Rusa", instructions: "You fix failing tests.",
                provider: .object([
                    "kind": "open_ai", "base_url": "https://api.example.com/v1", "model": "gpt-5", "api_key_env": "EXAMPLE_KEY",
                ]),
                folder: "/srv/rtveli/agents/Rusa", fallback: .object(["kind": "codex", "model": "gpt-5-codex"]), effort: "high",
                isolated: true,
                mcpServers: [
                    McpServer(name: "git", source: "uvx mcp-server-git"), McpServer(name: "fetch", source: "uvx mcp-server-fetch"),
                    McpServer(
                        name: "github", source: "https://api.githubcopilot.com/mcp/",
                        headers: [McpHeader(name: "Authorization", value: "Bearer ${GITHUB_TOKEN}")]),
                ],
                needsReview: true, planFirst: true, browser: true, browse: true, access: "workspace_only", askedBy: "owners")),
        .updateChannel(channel: 1, spec: ChannelSpec(name: "launch", topic: "Ship v2 by Friday", members: [1, 2], lead: 2)),
        .createSkill(
            spec: SkillSpec(name: "review", description: "Review changes for bugs and risks", text: "Review the changes named below.")),
        .setSecret(name: "GITHUB_TOKEN", value: "ghp_example_not_a_real_token", scope: .agents([1, 2])),
        .scopeSecret(secret: 1, scope: .all),
        .renameSecret(secret: 1, name: "GH_TOKEN"),
        .deleteSecret(secret: 2),
        .saveAccount(kind: "claude_code", name: "Work", signIn: .folder(path: "")),
        .saveAccount(id: 3, kind: "custom", name: "Spare", signIn: .secret(4, variable: "POOL_KEY")),
        .removeAccount(id: 3),
        .moveAccount(id: 2, to: 0),
        .answerSecretAsk(channel: 1, message: 121, answer: .set(value: "sntrys_example_not_real", every: true)),
        .answerSecretAsk(channel: 1, message: 122, answer: .keep),
        .answerSecretAsk(channel: 1, message: 122, answer: .no),
        .addApp(app: "context7", agents: [1], secrets: ["CONTEXT7_API_KEY": "ctx7_example_not_real"]),
    ]
    let theirs = try #require(try JSONSerialization.jsonObject(with: fixture("commands")) as? [NSDictionary])
    #expect(ours.count == theirs.count)
    for (command, wanted) in zip(ours, theirs) {
        let written = try JSONSerialization.jsonObject(with: JSONEncoder().encode(command)) as? NSDictionary
        #expect(written == wanted, "\(command)")
    }
}

@Test func outcomesReadAndUnknownOnesAreKept() throws {
    let outcomes = try decode([Outcome].self, "outcomes")
    #expect(
        outcomes == [
            .done, .other("AgentCreated"), .channelCreated(8), .other("WorkflowCreated"), .workflowHook(workflow: 3, token: "9c2e"),
            .other("RunStarted"),
            .other("TaskCreated"), .other("HookCreated"), .other("Imported"), .sent(to: [1, 2]), .sent(to: []),
            .threadStarted(4), .accountSaved(2),
        ])
}

@Test func aNewerServerDoesNotBlankAnOlderApp() throws {
    let json = """
        {"channel": 1, "epoch": 7, "rev": 1, "complete": true, "messages": [
          {"id": 1, "channel": 1, "author": {"kind": "robot", "serial": 4}, "at": 5, "body": {"type": "poll", "text": "Lunch?"}},
          {"id": 2, "channel": 1, "author": {"kind": "system"}, "at": 6, "body": {"type": "hologram"}},
          {"id": "three"},
          {"id": 4, "channel": 1, "author": {"kind": "agent", "id": 1, "name": "Rusa"}, "at": 7,
           "body": {"type": "tool", "call_id": "x", "title": "Fly", "kind": "soar", "status": "hovering"}, "extra": true}
        ], "later": [1, 2]}
        """
    let channel = try JSONDecoder().decode(ChannelMessages.self, from: Data(json.utf8))
    #expect(channel.messages.map(\.id) == [1, 2, 4], "one entry that can't be read doesn't lose the rest")
    #expect(channel.messages[0].author == .unknown("robot"))
    #expect(channel.messages[0].body == .unknown(type: "poll", text: "Lunch?"))
    #expect(channel.messages[1].body == .unknown(type: "hologram", text: nil))
    #expect(channel.messages[2].body.toolCall?.status == ToolStatus(rawValue: "hovering"))
    #expect(!channel.earlier)

    let state = """
        {"me": {"id": 1, "name": "Mirian", "role": "auditor"}, "agents": [{"id": 9, "name": "Zed", "status": "Dreaming"}],
         "channels": [{"id": 3, "kind": "thread", "name": "side"}], "agents_folder": "/x", "future": {}}
        """
    let snapshot = try JSONDecoder().decode(Snapshot.self, from: Data(state.utf8))
    #expect(snapshot.me?.role == Role(rawValue: "auditor") && !snapshot.isOwner)
    #expect(snapshot.agents[0].status == Status(rawValue: "Dreaming") && !snapshot.agents[0].status.isBusy)
    #expect(snapshot.agents[0].face == Avatar.look(forID: 9))
    #expect(snapshot.channels[0].kind == ChannelKind(rawValue: "thread"))
    #expect(snapshot.workflows.isEmpty && snapshot.skills.isEmpty)
}

@Test func compactingReadsFromTheState() throws {
    let snapshot = try decode(Snapshot.self, "snapshot")
    #expect(snapshot.agent(1)?.spec?.compactAt == 80 && snapshot.agent(1)?.compactOff == nil)
    #expect(snapshot.agent(3)?.spec?.compactAt == nil, "null is never")
    #expect(snapshot.agent(3)?.compactOff?.hasPrefix("Eka's provider doesn't say") == true)
    let rusa = try #require(snapshot.channel(1)?.sessions.first { $0.agent == 1 })
    #expect(rusa.compacting && rusa.usage == ContextUsage(used: 41_200, size: 200_000))
    #expect(rusa.compacted == Compaction(at: 1_762_856_160_000, how: .native, before: 182_000, after: 24_000, automatic: true))
    let dato = try #require(snapshot.channel(1)?.sessions.first { $0.agent == 2 })
    #expect(!dato.compacting && dato.compacted == nil)
    // An older server says nothing of it: the default; a newer core's way still reads.
    let older = try JSONDecoder().decode(AgentSpec.self, from: Data(#"{"name": "Ada", "instructions": "", "provider": {"kind": "codex"}, "folder": "/a"}"#.utf8))
    #expect(older.compactAt == AgentSpec.compactAtDefault)
    let newer = try JSONDecoder().decode(Compaction.self, from: Data(#"{"at": 1, "how": "something_new"}"#.utf8))
    #expect(newer.how == .native && newer.before == nil && !newer.automatic)
}

@Test func neverCompactingIsWrittenAsNull() throws {
    let spec = AgentSpec(name: "Ada", instructions: "", provider: .object(["kind": "codex"]), folder: "/a", compactAt: nil)
    let written = try #require(try JSONSerialization.jsonObject(with: JSONEncoder().encode(spec)) as? [String: Any])
    #expect(written["compact_at"] is NSNull)
}
