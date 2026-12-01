import RtveliKit
import SwiftUI

/// One piece of the history: a day line, the reader's own message, an event, or an author's turn.
struct BlockView: View {
    @Environment(WorkspaceStore.self) private var store
    let block: Block
    let channel: ChannelState
    /// The thread it's in; nil in the main chat. Threads are one level deep, so a thread's
    /// messages offer no thread of their own, and no quote or fork from the main chat.
    var thread: ThreadID? = nil

    var body: some View {
        switch block {
        case .day(let at):
            Text(Clock.day(at)).font(Theme.smallStrong).foregroundStyle(.secondary)
                .frame(maxWidth: .infinity).padding(.top, 4)
        case .mine(let message):
            MineView(message: message)
                .contextMenu {
                    actions(text: message.body.text ?? "", reply: message, last: message.id)
                    threadAction(from: [message.id], parent: message.id, agent: agentFor(message))
                }
        case .event(let message):
            EventView(message: message, channel: channel)
        case .turn(let turn):
            TurnView(turn: turn, channel: channel)
                .contextMenu {
                    actions(text: turn.words, reply: replyTarget(turn), last: turn.messages.last?.id)
                    if let parent = replyTarget(turn) ?? turn.messages.last {
                        threadAction(
                            from: turn.messages.map(\.id), parent: parent.id, agent: turn.author.agentID ?? agentFor(parent))
                    }
                }
        case .reports(let reports):
            ReportsView(reports: reports)
        }
    }

    /// What a message offers when held: copy its words, answer it, and (owners) carry on from it
    /// in a new chat, the history up to and including `last` going along.
    @ViewBuilder private func actions(text: String, reply: Message?, last: MessageID?) -> some View {
        if !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            Button {
                UIPasteboard.general.string = text
            } label: {
                Label(tr("Copy"), systemImage: "doc.on.doc")
            }
        }
        if let reply, thread == nil {
            Button {
                store.reply(to: reply)
            } label: {
                Label(tr("Reply"), systemImage: "arrowshape.turn.up.left")
            }
        }
        if let last, thread == nil, store.snapshot?.isOwner == true {
            Button {
                Task { await store.fork(channel.id, from: last) }
            } label: {
                Label(tr("Fork from here"), systemImage: "arrow.triangle.branch")
            }
        }
    }

    /// Reply in thread: a side conversation with `agent` from `parent`, or Open thread when one
    /// with it already started from any of `messages`. Off, saying why, when the message went to
    /// no agent. Only in the main chat.
    @ViewBuilder private func threadAction(from messages: [MessageID], parent: MessageID, agent: AgentID?) -> some View {
        if thread == nil {
            let open = agent.flatMap { agent in messages.lazy.compactMap { store.snapshot?.thread(from: $0, agent: agent) }.first }
            if let open {
                Button {
                    store.openThread(open.id)
                } label: {
                    Label(tr("Open thread"), systemImage: "bubble.left.and.text.bubble.right")
                }
                .accessibilityIdentifier("open-thread-\(open.id)")
            } else if let agent {
                Button {
                    store.replyInThread(parent, in: channel.id, agent: agent)
                } label: {
                    Label(tr("Reply in thread"), systemImage: "bubble.left.and.text.bubble.right")
                }
                .accessibilityIdentifier("thread-\(parent)")
            } else {
                Button {} label: {
                    Label {
                        Text(tr("Reply in thread"))
                        Text(tr("Mention an agent to start a thread."))
                    } icon: {
                        Image(systemName: "bubble.left.and.text.bubble.right")
                    }
                }
                .disabled(true)
            }
        }
    }

    /// The agent a person's message went to, as the box works it out: the one it mentions, the
    /// only one here, or the lead. Nil when it went to several, or nobody.
    private func agentFor(_ message: Message) -> AgentID? {
        if let agent = message.author.agentID { return agent }
        guard let snapshot = store.snapshot else { return nil }
        return chipAgent(in: channel, text: message.body.text ?? "", replyingTo: nil, snapshot: snapshot)
    }

    /// A reply answers the turn's last words.
    private func replyTarget(_ turn: Turn) -> Message? {
        turn.messages.last { message in
            switch message.body {
            case .agent(let text), .user(let text, _, _, _, _): !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            default: false
            }
        }
    }
}

/// Threads' reports back to the main chat: one muted line each, with Open thread while the
/// thread is there. Several in a row are one card, "3 threads finished", so a batch reads as one
/// event.
private struct ReportsView: View {
    @Environment(WorkspaceStore.self) private var store
    let reports: [Message]

    var body: some View {
        if reports.count == 1, let report = reports.first {
            line(report)
                .padding(.leading, 42)
                .accessibilityIdentifier("thread-report-\(report.id)")
        } else {
            HeadedCard {
                Image(systemName: "bubble.left.and.text.bubble.right")
                Text(trn(reports.count, "{n} thread finished", "{n} threads finished"))
                Spacer(minLength: 4)
                if let last = reports.last { Text(Clock.time(last.at)).foregroundStyle(Theme.faint) }
            } content: {
                VStack(alignment: .leading, spacing: 6) {
                    ForEach(reports) { report in line(report) }
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("thread-reports-\(reports.first?.id ?? 0)")
        }
    }

    private func line(_ report: Message) -> some View {
        let thread: ThreadID? = if case .threadReport(let id, _, _, _) = report.body, store.snapshot?.thread(id) != nil { id } else { nil }
        return HStack(alignment: .firstTextBaseline, spacing: 8) {
            if let agent = report.author.agentID { agentFace(agent, in: store.snapshot, size: 16) }
            Text(inlineMarkdown(reportLine(report))).font(Theme.small).foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 4)
            if let thread {
                Button(tr("Open thread")) { store.openThread(thread) }
                    .font(Theme.smallStrong).buttonStyle(.borderless)
                    .accessibilityIdentifier("thread-report-open-\(report.id)")
            }
        }
    }
}

/// The threads that started from a message, under it: what each is about and how it stands.
/// Three show; the rest fold into "2 more threads". Pressing one opens it.
struct ThreadLines: View {
    @Environment(WorkspaceStore.self) private var store
    let channel: ChannelState
    let messages: [MessageID]

    @State private var all = false

    var body: some View {
        let threads = store.snapshot?.threads(under: messages, in: channel.id) ?? []
        if !threads.isEmpty {
            VStack(alignment: .leading, spacing: 2) {
                ForEach(all ? threads : Array(threads.prefix(3))) { thread in
                    ThreadLine(thread: thread)
                }
                if !all, threads.count > 3 {
                    Button {
                        all = true
                    } label: {
                        Text(trn(threads.count - 3, "{n} more thread", "{n} more threads"))
                            .font(Theme.small).foregroundStyle(Theme.accentInk)
                            .padding(.horizontal, 10).frame(minHeight: 32)
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("thread-lines-more-\(messages.first ?? 0)")
                }
            }
            .padding(.leading, 42)
        }
    }
}

private struct ThreadLine: View {
    @Environment(WorkspaceStore.self) private var store
    let thread: ThreadInfo

    var body: some View {
        let snapshot = store.snapshot
        let asking = thread.state == .asking
        Button {
            store.openThread(thread.id)
        } label: {
            HStack(spacing: 8) {
                Image(systemName: "bubble.left.and.text.bubble.right").font(.system(size: 13)).foregroundStyle(Theme.muted)
                Text(thread.title).font(Theme.text).foregroundStyle(Theme.ink).lineLimit(1)
                if asking { Circle().fill(Theme.waiting).frame(width: 6, height: 6) }
                Text(snapshot?.threadLine(thread) ?? "").font(Theme.small)
                    .foregroundStyle(asking ? Theme.warn : Theme.muted).lineLimit(1)
                Spacer(minLength: 0)
                if thread.state == .working {
                    ProgressView().controlSize(.mini)
                    agentFace(thread.agent, in: snapshot, size: 16)
                }
            }
            .padding(.horizontal, 10).frame(minHeight: 32)
            .background(Theme.tone.opacity(0.6), in: RoundedRectangle(cornerRadius: Theme.rowRadius))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("thread-line-\(thread.id)")
    }
}

/// What the reader wrote, or did (an answer to an agent's question shows as a note of theirs):
/// a bubble on the right.
private struct MineView: View {
    let message: Message

    var body: some View {
        VStack(alignment: .trailing, spacing: 4) {
            if case .user(let text, let attachments, let reply, let edited, let steered) = message.body {
                if let reply { ReplyQuote(reply: reply) }
                if !text.isEmpty { bubble(text) }
                Files(attachments: attachments)
                HStack(spacing: 6) {
                    if !steered.isEmpty {
                        SteeredMark(message: message)
                        Text(verbatim: "·")
                    }
                    if edited != nil {
                        Text(tr("edited"))
                        Text(verbatim: "·")
                    }
                    Text(Clock.time(message.at))
                }
                .font(Theme.small).foregroundStyle(.secondary)
            } else if let text = message.body.text, !text.isEmpty {
                bubble(text)
                Text(Clock.time(message.at)).font(Theme.small).foregroundStyle(.secondary)
            }
        }
        .frame(maxWidth: .infinity, alignment: .trailing)
        .padding(.leading, 48)
    }

    private func bubble(_ text: String) -> some View {
        Text(text).font(Theme.text).lineSpacing(Theme.reading)
            .foregroundStyle(Theme.ink)
            .padding(.horizontal, 14).padding(.vertical, 9)
            .background(Theme.bubble, in: RoundedRectangle(cornerRadius: 16))
    }
}

/// A message that went into the turn an agent was on, as guidance, rather than waiting its turn:
/// "steered Rusa", as the desktop's and the web's time line say it: the agents that took it.
private struct SteeredMark: View {
    @Environment(WorkspaceStore.self) private var store
    let message: Message

    var body: some View {
        let name = store.snapshot?.steeredNames(message) ?? ""
        HStack(spacing: 3) {
            Image(systemName: "arrow.turn.down.right").font(.system(size: 10, weight: .semibold)).foregroundStyle(Theme.info)
            Text(trf("steered {name}", ["name": name]))
        }
        .accessibilityElement(children: .combine)
        .accessibilityHint(trn(store.snapshot?.steeredCount(message) ?? 1, "Added to what {name} was doing, without stopping it", "Added to what {name} were doing, without stopping it", ["name": name]))
        .accessibilityIdentifier("steered-\(message.id)")
    }
}

/// What a reply answers, above it.
private struct ReplyQuote: View {
    let reply: Reply

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: "arrowshape.turn.up.left").imageScale(.small)
            (Text(reply.author).fontWeight(.semibold) + Text(verbatim: " ") + Text(reply.text)).lineLimit(2)
        }
        .font(Theme.small).foregroundStyle(.secondary)
    }
}

/// What one author said and did in a row, under their avatar.
private struct TurnView: View {
    @Environment(WorkspaceStore.self) private var store
    let turn: Turn
    let channel: ChannelState

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            face
            VStack(alignment: .leading, spacing: 8) {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text(name).font(Theme.strong)
                    Text(Clock.time(turn.at)).font(Theme.small).foregroundStyle(.secondary)
                    if let spent = turn.spent {
                        Text(spendLabel(spent)).font(Theme.small).foregroundStyle(.secondary)
                            .accessibilityLabel(tr("What this turn spent") + ": " + spendLabel(spent))
                    }
                    if let model = turn.model {
                        Text(trf("answered by {model}", ["model": model])).font(Theme.small).foregroundStyle(Theme.accentInk)
                            .accessibilityIdentifier("answered-by-\(turn.id)")
                    }
                }
                ForEach(turn.items) { item in
                    switch item {
                    case .message(let message): EntryView(message: message, channel: channel)
                    case .steps(let steps): StepsView(steps: steps)
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    @ViewBuilder private var face: some View {
        switch turn.author {
        case .agent(let id, _): agentFace(id, in: store.snapshot, size: 32, blinksOnTap: true)
        case .person(let id, let name): PersonFace(id: id, name: name)
        default: PersonFace(id: 0, name: "?")
        }
    }

    private var name: String {
        switch turn.author {
        case .agent(_, let name), .person(_, let name): name
        default: store.snapshot?.userTitle ?? tr("Someone at the server")
        }
    }
}

/// One thing an author said within their turn.
private struct EntryView: View {
    let message: Message
    let channel: ChannelState

    var body: some View {
        switch message.body {
        case .agent(let text):
            MarkdownView(text: text, streaming: channel.streaming.contains(message.id)).font(Theme.text).lineSpacing(Theme.reading)
        case .user(let text, let attachments, let reply, let edited, let steered):
            VStack(alignment: .leading, spacing: 4) {
                if let reply { ReplyQuote(reply: reply) }
                if !text.isEmpty {
                    Text(text).font(Theme.text).lineSpacing(Theme.reading).padding(.horizontal, 14).padding(.vertical, 9)
                        .background(Theme.tone, in: RoundedRectangle(cornerRadius: 16))
                }
                Files(attachments: attachments)
                if !steered.isEmpty || edited != nil {
                    HStack(spacing: 6) {
                        if !steered.isEmpty { SteeredMark(message: message) }
                        if !steered.isEmpty, edited != nil { Text(verbatim: "·") }
                        if edited != nil { Text(tr("edited")) }
                    }
                    .font(Theme.small).foregroundStyle(.secondary)
                }
            }
        case .thought(let text):
            ThoughtView(id: message.id, text: text, arriving: channel.streaming.contains(message.id))
        case .error(let text):
            ErrorBox(text: text)
        case .checkpoint(let commit, let files, let insertions, let deletions):
            HStack(spacing: 8) {
                Circle().fill(Theme.ok).frame(width: 7, height: 7)
                Text(tr("Checkpoint")) + Text(verbatim: " ") + Text(commit.prefix(7)).font(Theme.mono)
                Text(trn(files, "{n} file", "{n} files")).foregroundStyle(.secondary)
                Text(verbatim: "+\(insertions)").foregroundStyle(Theme.ok)
                Text(verbatim: "−\(deletions)").foregroundStyle(Theme.bad)
            }
            .font(Theme.small)
        case .question(let text, let options, let answer):
            QuestionCard(message: message, text: text, options: options, answer: answer)
        case .secretAsk(let name, let why, _, let answer):
            SecretAskCard(message: message, name: name, why: why, answer: answer)
        case .plan(let text, let steps, let state, let by):
            PlanCard(message: message, text: text, steps: steps, state: state, by: by)
        default:
            Text(message.body.text ?? "").font(Theme.small).foregroundStyle(.secondary)
        }
    }
}

private struct ErrorBox: View {
    let text: String

    var body: some View {
        Text(text).font(Theme.text).foregroundStyle(Theme.bad)
            .padding(.horizontal, 10).padding(.vertical, 6).frame(maxWidth: .infinity, alignment: .leading)
            .background(Theme.badBg, in: RoundedRectangle(cornerRadius: Theme.rowRadius))
    }
}

/// An agent's thinking: open while it arrives, then folded to a line that opens it again.
private struct ThoughtView: View {
    @Environment(Folds.self) private var folds
    let id: MessageID
    let text: String
    let arriving: Bool

    var body: some View {
        let open = arriving != folds.thoughts.contains(id)
        VStack(alignment: .leading, spacing: 6) {
            Button {
                if folds.thoughts.remove(id) == nil { folds.thoughts.insert(id) }
            } label: {
                HStack(spacing: 4) {
                    Text(arriving ? tr("Thinking") : tr("Thought"))
                    Image(systemName: open ? "chevron.down" : "chevron.right").imageScale(.small)
                }
                .font(Theme.small).foregroundStyle(.secondary)
            }
            .buttonStyle(.plain)
            if open {
                Text(text).font(Theme.small).italic().foregroundStyle(.secondary)
                    .padding(.leading, 10)
                    .overlay(alignment: .leading) { Rectangle().fill(Theme.border).frame(width: 2) }
            }
        }
    }
}

/// Tool calls in a row, folded into one line that opens them. File edits always show: they are
/// the work.
private struct StepsView: View {
    @Environment(Folds.self) private var folds
    let steps: [Message]

    var body: some View {
        let summary = StepsSummary(steps)
        let first = steps.first?.id ?? 0
        let open = steps.count == 1 || (summary.running != folds.steps.contains(first))
        VStack(alignment: .leading, spacing: 6) {
            if steps.count > 1 {
                Button {
                    if folds.steps.remove(first) == nil { folds.steps.insert(first) }
                } label: {
                    HStack(spacing: 8) {
                        Image(systemName: open ? "chevron.down" : "chevron.right").font(.system(size: 11, weight: .semibold))
                            .foregroundStyle(Theme.faint)
                        Text(trn(summary.count, "{n} step", "{n} steps")).fontWeight(.semibold)
                        Text(summary.last).lineLimit(1).truncationMode(.middle).foregroundStyle(Theme.faint)
                        Spacer(minLength: 4)
                        Group {
                            if summary.running {
                                Text(tr("running"))
                            } else if summary.failed > 0 {
                                Text(trn(summary.failed, "{n} failed", "{n} failed")).foregroundStyle(Theme.bad)
                            } else {
                                Text(tr("done"))
                            }
                        }
                        .font(Theme.small).foregroundStyle(Theme.muted)
                        StateMark(status: summary.running ? .inProgress : summary.failed > 0 ? .failed : .completed)
                    }
                    .font(Theme.text)
                    .padding(.horizontal, 10).frame(minHeight: Theme.row)
                    .boxed()
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("steps-\(first)")
            }
            ForEach(steps) { message in
                if let call = message.body.toolCall {
                    if open { StepRow(id: message.id, call: call, inner: steps.count > 1) }
                    ForEach(Array(call.edits.enumerated()), id: \.offset) { index, edit in
                        DiffView(key: "\(message.id)-\(index)", edit: edit)
                    }
                }
            }
        }
    }
}

/// One step; with what it was given and printed, it opens to show them (a failed one starts open).
private struct StepRow: View {
    @Environment(Folds.self) private var folds
    let id: MessageID
    let call: ToolCall
    let inner: Bool

    var body: some View {
        let has = call.input != nil || call.output != nil
        let open = has && ((call.status == .failed) != folds.details.contains(id))
        VStack(alignment: .leading, spacing: 4) {
            Button {
                if folds.details.remove(id) == nil { folds.details.insert(id) }
            } label: {
                HStack(spacing: 8) {
                    StateMark(status: call.status)
                    Text(inlineMarkdown(toolTitle(call))).font(Theme.text).lineLimit(2).multilineTextAlignment(.leading)
                    Spacer(minLength: 4)
                    Text(statusWord(call.status)).font(Theme.small).foregroundStyle(call.status == .failed ? Theme.bad : Theme.muted)
                    if has {
                        Image(systemName: open ? "chevron.down" : "chevron.right").font(.system(size: 11, weight: .semibold))
                            .foregroundStyle(Theme.faint)
                    }
                }
                .padding(.leading, inner ? 20 : 10).padding(.trailing, 10).frame(minHeight: Theme.row)
                .modifier(BlockBox(on: !inner))
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(!has)
            if open {
                VStack(alignment: .leading, spacing: 2) {
                    if let input = call.input { Text(verbatim: "$ \(input)").foregroundStyle(.secondary) }
                    if let output = call.output { Text(output).foregroundStyle(call.status == .failed ? Theme.bad : .primary) }
                }
                .font(Theme.mono)
                .textSelection(.enabled)
                .padding(10).frame(maxWidth: .infinity, alignment: .leading)
                .boxed()
                .padding(.leading, inner ? 20 : 0)
            }
        }
    }
}

/// A block's box, or none: a step inside an opened group sits bare under the group's line.
private struct BlockBox: ViewModifier {
    let on: Bool

    func body(content: Content) -> some View {
        if on { content.boxed() } else { content }
    }
}

/// A file's change: its path, how much changed, and the lines, the first of them until asked
/// for all.
private struct DiffView: View {
    @Environment(Folds.self) private var folds
    let key: String
    let edit: FileEdit

    var body: some View {
        let diff = FileDiff(edit)
        let folded = folds.foldedDiffs.contains(key)
        let full = folds.fullDiffs.contains(key)
        let shown = full ? diff.lines : Array(diff.lines.prefix(FileDiff.folded))
        VStack(alignment: .leading, spacing: 0) {
            Button {
                if folds.foldedDiffs.remove(key) == nil { folds.foldedDiffs.insert(key) }
            } label: {
                HStack(spacing: 8) {
                    Image(systemName: folded ? "chevron.right" : "chevron.down").font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(Theme.faint)
                    Text(FileDiff.shortPath(edit.path)).lineLimit(1).truncationMode(.head)
                    Spacer(minLength: 4)
                    Text(verbatim: "+\(diff.added)").foregroundStyle(Theme.ok)
                    Text(verbatim: "−\(diff.removed)").foregroundStyle(Theme.bad)
                }
                .font(Theme.mono)
                .padding(.horizontal, 10).frame(minHeight: Theme.row)
                .overlay(alignment: .bottom) { if !folded { Theme.border.frame(height: 1) } }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(folded ? tr("Show the changes") : tr("Fold the changes"))
            if !folded {
                ScrollView(.horizontal, showsIndicators: false) {
                    VStack(alignment: .leading, spacing: 0) {
                        ForEach(Array(shown.enumerated()), id: \.offset) { _, line in
                            Text(verbatim: "\(sign(line.kind)) \(line.text)")
                                .padding(.horizontal, 10).padding(.vertical, 1)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .background(ground(line.kind))
                        }
                    }
                    .font(Theme.mono)
                }
                if diff.lines.count > FileDiff.folded {
                    Button(full ? tr("Show less") : trn(diff.lines.count - shown.count, "… {n} more line", "… {n} more lines")) {
                        if folds.fullDiffs.remove(key) == nil { folds.fullDiffs.insert(key) }
                    }
                    .font(Theme.small).padding(.horizontal, 10).padding(.vertical, 6)
                }
            }
        }
        .boxed(fill: .clear)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("diff-\(key)")
    }

    private func sign(_ kind: DiffLine.Kind) -> String {
        switch kind {
        case .added: "+"
        case .removed: "-"
        case .same: " "
        }
    }

    private func ground(_ kind: DiffLine.Kind) -> Color {
        switch kind {
        case .added: Theme.okBg
        case .removed: Theme.badBg
        case .same: .clear
        }
    }
}

/// A handoff, a workflow's step or approval, or something Rtveli itself said.
private struct EventView: View {
    @Environment(WorkspaceStore.self) private var store
    let message: Message
    let channel: ChannelState

    var body: some View {
        let snapshot = store.snapshot
        switch message.body {
        // Work handed to an agent, by another or by a workflow's step: one card, who handed what to
        // whom across its top and the task under it.
        case .handoff(let to, let task, let branch):
            HeadedCard {
                if let from = message.author.agentID { agentFace(from, in: snapshot, size: 16) }
                (Text(trf("{name} handed a task to {to}", ["name": by, "to": to.name]))
                    + (branch.map { Text(verbatim: " ") + Text(tr("with")) + Text(verbatim: " ") + Text($0).font(Theme.mono) } ?? Text(verbatim: "")))
                    .lineLimit(2)
                agentFace(to.id, in: snapshot, size: 16)
                Spacer(minLength: 4)
                Text(Clock.time(message.at)).foregroundStyle(Theme.faint)
            } content: {
                quote(task)
            }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("handoff-\(message.id)")
        case .workflowStep(let workflow, _, let to, let text):
            HeadedCard {
                Image(systemName: "sparkle")
                Text(trf("{workflow} asked {name}", ["workflow": workflow, "name": to.name])).lineLimit(2)
                agentFace(to.id, in: snapshot, size: 16)
            } content: {
                quote(text)
            }
        case .approval(let workflow, let run, let step, let text, let approved, let note):
            ApprovalCard(
                workflow: workflow, run: run, step: step, text: text, approved: approved, note: note,
                waiting: approved == nil && snapshot?.isWaiting(run: run, step: step) == true)
        case .error(let text):
            ErrorBox(text: text)
        case .attempts(let text, let attempts, let kept, let by):
            AttemptsCard(message: message, text: text, attempts: attempts, kept: kept, by: by)
        case .question(let text, let options, let answer):
            QuestionCard(message: message, text: text, options: options, answer: answer)
        case .secretAsk(let name, let why, _, let answer):
            SecretAskCard(message: message, name: name, why: why, answer: answer)
        default:
            Text(message.body.text ?? "").font(Theme.small).foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, alignment: .center)
        }
    }

    private var by: String {
        switch message.author {
        case .agent(_, let name), .person(_, let name): name
        case .user: store.snapshot?.userName ?? tr("Someone")
        default: "Rtveli"
        }
    }

    private func quote(_ text: String) -> some View {
        MarkdownView(text: text, streaming: false).font(Theme.text).lineSpacing(Theme.reading)
    }
}

/// A workflow waiting for a yes or a no, and what was answered.
private struct ApprovalCard: View {
    @Environment(WorkspaceStore.self) private var store
    let workflow: String
    let run: RunID
    let step: StepID?
    let text: String
    let approved: Bool?
    let note: String?
    let waiting: Bool
    @State private var rejecting = false
    @State private var why = ""
    /// An answer was sent: the buttons wait for the message to say it was taken, so a second
    /// press can't answer twice. A failed answer lets them go again.
    @State private var sent = false

    var body: some View {
        Card(waiting: waiting) {
            Label(trf("{workflow} asks you", ["workflow": workflow]), systemImage: "sparkle").font(Theme.smallStrong).foregroundStyle(.secondary)
            MarkdownView(text: text, streaming: false).font(Theme.text)
            switch approved {
            case true?: Text(tr("Approved")).font(Theme.smallStrong).foregroundStyle(Theme.ok)
            case false?:
                Text(tr("Rejected")).font(Theme.smallStrong).foregroundStyle(Theme.bad)
                if let note, !note.isEmpty {
                    Text(note).font(Theme.text).foregroundStyle(Theme.muted).textSelection(.enabled)
                        .accessibilityIdentifier("approval-note")
                }
            case nil:
                if waiting {
                    HStack(spacing: 8) {
                        Button(tr("Approve")) { answer(approve: true, note: nil) }
                            .buttonStyle(.borderedProminent).accessibilityIdentifier("approve")
                        Button(tr("Reject")) { rejecting = true }
                            .buttonStyle(.bordered).accessibilityIdentifier("reject")
                    }
                    .disabled(sent)
                } else {
                    Text(tr("No longer waiting")).font(Theme.small).foregroundStyle(.secondary)
                }
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("approval-\(run)")
        .alert(tr("Reject this step?"), isPresented: $rejecting) {
            TextField(tr("What should change? (optional)"), text: $why)
                .accessibilityIdentifier("reject-note")
            Button(tr("Reject")) {
                let said = why.trimmingCharacters(in: .whitespacesAndNewlines)
                why = ""
                answer(approve: false, note: said.isEmpty ? nil : said)
            }
            Button(tr("Cancel"), role: .cancel) {}
        }
        .onChange(of: approved) { sent = false }
    }

    private func answer(approve: Bool, note: String?) {
        guard !sent else { return }
        sent = true
        Task {
            if await store.run(.answerApproval(run: run, step: step, approve: approve, note: note)) == nil { sent = false }
        }
    }
}

/// An agent's question for the people here: its answers to pick, or one to write; and once
/// answered, who said what.
private struct QuestionCard: View {
    @Environment(WorkspaceStore.self) private var store
    let message: Message
    let text: String
    let options: [String]
    let answer: Answer?

    @State private var writing = false
    @State private var written = ""

    var body: some View {
        Card(waiting: answer == nil) {
            Text(answer == nil ? tr("Asks you") : tr("Asked")).font(Theme.smallStrong).foregroundStyle(.secondary)
            MarkdownView(text: text, streaming: false).font(Theme.text)
            if let answer {
                (Text(trf("{name} answered:", ["name": answer.by])).foregroundStyle(Theme.ok).fontWeight(.semibold) + Text(verbatim: " ") + Text(answer.text))
                    .font(Theme.text)
            } else if let asker = message.author.agentID, store.snapshot?.ownersOnly(asker) == true {
                OwnersAnswer(name: store.snapshot?.agentName(asker) ?? "")
            } else {
                FlowButtons {
                    ForEach(options, id: \.self) { option in
                        Button(option) { send(option) }.buttonStyle(.bordered)
                    }
                    if options.isEmpty {
                        Button(tr("Answer…")) { writing = true }.buttonStyle(.borderedProminent)
                    } else {
                        Button(tr("Write another answer…")) { writing = true }.buttonStyle(.borderless)
                    }
                }
                .controlSize(.small)
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("question-\(message.id)")
        .alert(tr("Answer"), isPresented: $writing) {
            TextField(tr("Your answer"), text: $written)
            Button(tr("Answer")) { send(written) }
            Button(tr("Cancel"), role: .cancel) {}
        } message: {
            Text(text)
        }
    }

    private func send(_ answer: String) {
        guard !answer.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
        written = ""
        Task { await store.run(.answerQuestion(channel: message.channel, message: message.id, answer: answer)) }
    }
}

/// An agent's plan: its steps with how far each got. While it waits: approve it, say what to
/// change, or discard it.
private struct PlanCard: View {
    @Environment(WorkspaceStore.self) private var store
    let message: Message
    let text: String
    let steps: [PlanStep]
    let state: PlanState
    let by: String?

    @State private var changing = false
    @State private var note = ""

    private var word: (String, Color) {
        let name = by ?? ""
        return switch state {
        case .proposed: (tr("Waiting for your approval"), Theme.warn)
        case .approved: (trf("Approved by {name}", ["name": name]), Theme.info)
        case .revised: (trf("{name} asked for changes", ["name": name]), .secondary)
        case .discarded: (trf("Discarded by {name}", ["name": name]), .secondary)
        case .done: (tr("Carried out"), Theme.ok)
        case .stopped: (tr("Stopped before it was done"), Theme.bad)
        }
    }

    var body: some View {
        Card(waiting: state == .proposed) {
            HStack(spacing: 6) {
                Image(systemName: "checklist").foregroundStyle(word.1)
                Text(tr("Plan")).fontWeight(.semibold)
                Text(word.0).foregroundStyle(word.1)
                Spacer()
                if !steps.isEmpty && state != .proposed {
                    Text(trf("{done} of {total} done", ["done": String(steps.filter { $0.status == "done" }.count), "total": String(steps.count)]))
                        .foregroundStyle(.secondary)
                }
            }
            .font(Theme.small)
            MarkdownView(text: text, streaming: false).font(Theme.text)
            ForEach(Array(steps.enumerated()), id: \.offset) { i, step in
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Group {
                        switch step.status {
                        case "done": Image(systemName: "checkmark").foregroundStyle(Theme.ok)
                        case "running": Spinner(size: 10)
                        default: Text(verbatim: "\(i + 1).").foregroundStyle(.secondary)
                        }
                    }
                    .frame(width: 18)
                    MarkdownView(text: step.text, streaming: false).foregroundStyle(step.status == "done" ? .secondary : .primary)
                }
                .font(Theme.text)
            }
            if state == .proposed, let asker = message.author.agentID, store.snapshot?.ownersOnly(asker) == true {
                OwnersAnswer(name: store.snapshot?.agentName(asker) ?? "")
            } else if state == .proposed {
                FlowButtons {
                    Button(tr("Approve")) { send(.approve) }.buttonStyle(.borderedProminent)
                    Button(tr("Change…")) { changing = true }.buttonStyle(.bordered)
                    Button(tr("Discard"), role: .destructive) { send(.discard) }.buttonStyle(.borderless)
                }
                .controlSize(.small)
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("plan-\(message.id)")
        .alert(tr("Change the plan"), isPresented: $changing) {
            TextField(tr("What to change"), text: $note)
            Button(tr("Send changes")) {
                let said = note.trimmingCharacters(in: .whitespacesAndNewlines)
                note = ""
                if !said.isEmpty { send(.edit(note: said)) }
            }
            Button(tr("Cancel"), role: .cancel) {}
        } message: {
            Text(text)
        }
    }

    private func send(_ answer: PlanAnswer) {
        Task { await store.run(.answerPlan(channel: message.channel, message: message.id, answer: answer)) }
    }
}

/// One request, several agents' goes at it: each one's answer, what it changed and spent, and
/// which was kept. Once all are done, an owner keeps one (merging its branch, if it has one).
private struct AttemptsCard: View {
    @Environment(WorkspaceStore.self) private var store
    let message: Message
    let text: String
    let attempts: [Attempt]
    let kept: AgentID?
    let by: String?

    private var running: Bool { attempts.contains { $0.status == "running" } }

    /// Whether this person picks one now: all are done, none kept yet, and they may.
    private var choosing: Bool { kept == nil && !running && store.snapshot?.isOwner == true }

    private var head: String {
        if let kept, let by, let name = attempts.first(where: { $0.agent.id == kept })?.agent.name {
            return trf("{by} kept {name}'s", ["by": by, "name": name])
        }
        return running ? tr("Each is trying on its own") : tr("Keep the one you like best")
    }

    var body: some View {
        Card(waiting: choosing) {
            HStack(spacing: 6) {
                Image(systemName: "person.2")
                Text(tr("Asked of several")).fontWeight(.semibold)
                Text(head).foregroundStyle(.secondary)
            }
            .font(Theme.small)
            Text(text).font(Theme.small).foregroundStyle(.secondary)
            ForEach(attempts, id: \.agent.id) { attempt in
                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 6) {
                        agentFace(attempt.agent.id, in: store.snapshot, size: 18)
                        Text(attempt.agent.name).fontWeight(.semibold)
                        Spacer()
                        Text(word(attempt)).foregroundStyle(attempt.agent.id == kept ? Theme.ok : .secondary)
                    }
                    .font(Theme.small)
                    if let answer = attempt.answer {
                        MarkdownView(text: answer.count > 600 ? String(answer.prefix(600)) + "…" : answer, streaming: false).font(Theme.text)
                    } else {
                        Text(attempt.status == "running" ? tr("Working…") : tr("No answer")).font(Theme.small).foregroundStyle(.secondary)
                    }
                    if let changes = attempt.changes {
                        HStack(spacing: 8) {
                            Text(trn(changes.files, "{n} file", "{n} files")).foregroundStyle(.secondary)
                            Text(verbatim: "+\(changes.insertions)").foregroundStyle(Theme.ok)
                            Text(verbatim: "−\(changes.deletions)").foregroundStyle(Theme.bad)
                        }
                        .font(Theme.small)
                    }
                    if choosing && attempt.status == "done" {
                        HStack(spacing: 8) {
                            Button(tr("Keep this one")) { keep(attempt.agent.id, merge: false) }
                                .buttonStyle(.borderedProminent)
                                .accessibilityIdentifier("attempt-\(message.id)-\(attempt.agent.id)-keep")
                            if store.snapshot?.agent(attempt.agent.id)?.branch != nil {
                                Button(tr("Keep and merge")) { keep(attempt.agent.id, merge: true) }
                                    .buttonStyle(.bordered)
                                    .accessibilityIdentifier("attempt-\(message.id)-\(attempt.agent.id)-merge")
                            }
                        }
                        .controlSize(.small)
                    }
                }
                .padding(10)
                .frame(maxWidth: .infinity, alignment: .leading)
                .boxed(fill: Theme.card, edge: attempt.agent.id == kept ? Theme.ok : Theme.border)
                .accessibilityIdentifier("attempt-\(message.id)-\(attempt.agent.id)")
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("attempts-\(message.id)")
    }

    private func keep(_ agent: AgentID, merge: Bool) {
        Task { await store.run(.keepAttempt(channel: message.channel, message: message.id, agent: agent, merge: merge)) }
    }

    private func word(_ attempt: Attempt) -> String {
        if attempt.agent.id == kept { return tr("kept") }
        return switch attempt.status {
        case "running": tr("working")
        case "failed": tr("stopped")
        default: tr("done")
        }
    }
}

/// A message's files: pictures as pictures, the rest as chips that open the share sheet.
struct Files: View {
    let attachments: [Attachment]

    var body: some View {
        if !attachments.isEmpty {
            VStack(alignment: .trailing, spacing: 6) {
                ForEach(attachments) { attachment in
                    if attachment.isImage {
                        Picture(attachment: attachment)
                    } else {
                        FileChip(attachment: attachment)
                    }
                }
            }
        }
    }
}

/// A picture, fetched with the sign-in header once it's on screen.
private struct Picture: View {
    @Environment(WorkspaceStore.self) private var store
    let attachment: Attachment
    @State private var image: UIImage?
    @State private var failed = false

    var body: some View {
        Group {
            if let image {
                Image(uiImage: image).resizable().scaledToFit()
                    .frame(maxWidth: 260, maxHeight: 260)
                    .clipShape(RoundedRectangle(cornerRadius: 12))
                    .accessibilityLabel(attachment.name)
            } else if failed {
                FileChip(attachment: attachment)
            } else {
                RoundedRectangle(cornerRadius: 12).fill(Theme.tone).frame(width: 160, height: 120).overlay { ProgressView() }
            }
        }
        .task(id: attachment.id) {
            guard image == nil else { return }
            if let data = await store.attachmentData(attachment.id), let loaded = UIImage(data: data) {
                image = loaded
            } else {
                failed = true
            }
        }
    }
}

/// A file by its name and size. Pressed, it's fetched and handed to the share sheet.
struct FileChip: View {
    @Environment(WorkspaceStore.self) private var store
    let attachment: Attachment
    /// Takes it off a draft, when it's on one.
    var remove: (() -> Void)?
    @State private var fetched: URL?
    @State private var fetching = false

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: attachment.isImage ? "photo" : "doc")
            Text(attachment.name).lineLimit(1).truncationMode(.middle)
            Text(sizeLabel(attachment.size)).foregroundStyle(.secondary)
            if let remove {
                Button(action: remove) { Image(systemName: "xmark.circle.fill").foregroundStyle(.secondary) }
                    .buttonStyle(.plain)
                    .accessibilityLabel(trf("Remove {name}", ["name": attachment.name]))
            } else if let fetched {
                ShareLink(item: fetched) { Image(systemName: "square.and.arrow.up") }
            } else if fetching {
                ProgressView().controlSize(.mini)
            } else {
                Button { fetch() } label: { Image(systemName: "arrow.down.circle") }
                    .buttonStyle(.plain)
                    .accessibilityLabel(trf("Download {name}", ["name": attachment.name]))
            }
        }
        .font(Theme.small)
        .padding(.horizontal, 10).padding(.vertical, 6)
        .boxed(fill: Theme.card)
    }

    private func fetch() {
        fetching = true
        Task {
            defer { fetching = false }
            guard let data = await store.attachmentData(attachment.id) else { return }
            // Under its own name, in a folder of its own, so the share sheet names it right.
            let folder = FileManager.default.temporaryDirectory.appending(path: "attachment-\(attachment.id)", directoryHint: .isDirectory)
            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            let file = folder.appending(path: attachment.name.replacingOccurrences(of: "/", with: "_"))
            if (try? data.write(to: file, options: .atomic)) != nil { fetched = file }
        }
    }
}
