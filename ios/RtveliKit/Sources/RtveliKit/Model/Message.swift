import Foundation

// A channel's entries, as `crates/rtveli-model/src/message.rs` writes them.

/// One entry in a channel.
public struct Message: Decodable, Hashable, Sendable, Identifiable {
    public var id: MessageID
    public var channel: ChannelID
    /// The thread it's in; nil in the main chat.
    public var thread: ThreadID?
    public var author: Author
    public var at: Timestamp
    public var body: MessageBody
    /// What the turn this entry ends spent.
    public var spent: Spend?
    /// The model that answered, on a turn given a model of its own rather than the agent's.
    public var model: String?

    enum CodingKeys: String, CodingKey {
        case id, channel, thread, author, at, body, spent, model
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(MessageID.self, forKey: .id)
        channel = try c.decode(ChannelID.self, forKey: .channel)
        thread = try? c.decodeIfPresent(ThreadID.self, forKey: .thread)
        author = try c.decode(Author.self, forKey: .author)
        at = try c.decode(Timestamp.self, forKey: .at)
        body = try c.decode(MessageBody.self, forKey: .body)
        spent = try? c.decodeIfPresent(Spend.self, forKey: .spent)
        model = try? c.decodeIfPresent(String.self, forKey: .model)
    }

    init(
        id: MessageID, channel: ChannelID = 1, thread: ThreadID? = nil, author: Author, at: Timestamp, body: MessageBody,
        spent: Spend? = nil, model: String? = nil
    ) {
        self.id = id
        self.channel = channel
        self.thread = thread
        self.author = author
        self.at = at
        self.body = body
        self.spent = spent
        self.model = model
    }
}

/// Who an entry is from, tagged by `kind`.
public enum Author: Decodable, Hashable, Sendable {
    /// The person at the computer Rtveli runs on (the desktop app).
    case user
    /// Someone signed in through the server: a browser, a phone.
    case person(id: PersonID, name: String)
    case agent(id: AgentID, name: String)
    /// Rtveli itself.
    case system
    /// A kind this app doesn't know yet.
    case unknown(String)

    enum CodingKeys: String, CodingKey {
        case kind, id, name
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let kind = try c.decode(String.self, forKey: .kind)
        switch kind {
        case "user": self = .user
        case "system": self = .system
        case "person":
            self = .person(id: try c.decode(PersonID.self, forKey: .id), name: try c.decode(String.self, forKey: .name))
        case "agent":
            self = .agent(id: try c.decode(AgentID.self, forKey: .id), name: try c.decode(String.self, forKey: .name))
        default: self = .unknown(kind)
        }
    }

    public var agentID: AgentID? {
        if case .agent(let id, _) = self { id } else { nil }
    }

    /// What tells two authors' turns apart.
    var key: String {
        switch self {
        case .user: "user:"
        case .system: "system:"
        case .person(let id, _): "person:\(id)"
        case .agent(let id, _): "agent:\(id)"
        case .unknown(let kind): "\(kind):"
        }
    }
}

/// An agent as named at the time.
public struct AgentRef: Decodable, Hashable, Sendable {
    public var id: AgentID
    public var name: String
}

/// What an entry holds, tagged by `type`.
public enum MessageBody: Decodable, Hashable, Sendable {
    /// Something a person wrote, with the files they attached; `steered`, the agents that took it
    /// into the turn they were already on, as guidance for that work, rather than as a turn of its own.
    case user(text: String, attachments: [Attachment], replyTo: Reply?, edited: Timestamp?, steered: [AgentID] = [])
    /// An agent's visible reply.
    case agent(text: String)
    /// An agent's reasoning.
    case thought(text: String)
    /// A tool an agent ran.
    case tool(ToolCall)
    /// The author handed a task to another agent; `branch` when its changes went along.
    case handoff(to: AgentRef, task: String, branch: String?)
    /// A commit Rtveli made of an agent's work after a turn.
    case checkpoint(commit: String, files: Int, insertions: Int, deletions: Int)
    /// A workflow's step for an agent.
    case workflowStep(workflow: String, run: RunID, to: AgentRef, text: String)
    /// A workflow waits for approval; `approved` is filled in once answered, with `note` if the
    /// one who answered said why. `step` is the approval step it asks about, for the answer to
    /// name (none on approvals posted before steps had ids).
    case approval(workflow: String, run: RunID, step: StepID? = nil, text: String, approved: Bool?, note: String? = nil)
    /// An agent asks the people here something.
    case question(text: String, options: [String], answer: Answer?)
    /// An agent asks an owner for a secret it needs; the value never travels in the message.
    /// `exists`: one by that name was in the vault when it asked, so setting it means replacing it.
    case secretAsk(name: String, why: String, exists: Bool, answer: SecretAnswer?)
    /// An agent proposes how it will do what it was asked, and waits for an answer.
    case plan(text: String, steps: [PlanStep], state: PlanState, by: String?)
    /// One request put to several agents at once, each on its own, until one is kept.
    case attempts(text: String, attempts: [Attempt], kept: AgentID?, by: String?)
    /// A thread's first run ended: one line in the main chat, by the thread's agent. `title` is
    /// kept so the line still reads once the thread is deleted; `summary` is empty when it
    /// stopped or failed; `outcome` is `done`, `stopped` or `failed`.
    case threadReport(thread: ThreadID, title: String, summary: String, outcome: String)
    /// A note from Rtveli.
    case notice(text: String)
    case error(text: String)
    /// A type this app doesn't know yet, with its words if it has any.
    case unknown(type: String, text: String?)

    enum CodingKeys: String, CodingKey {
        case type, text, attachments, edited, steered, to, task, branch, commit, files, insertions, deletions, workflow, run
        case approved, note, options, answer, steps, state, by, attempts, kept, step, thread, title, summary, outcome
        case name, why, exists
        case replyTo = "reply_to"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let type = try c.decode(String.self, forKey: .type)
        func text() throws -> String { try c.decodeIfPresent(String.self, forKey: .text) ?? "" }
        switch type {
        case "user":
            self = .user(
                text: try text(),
                attachments: try c.decodeIfPresent(Lossy<Attachment>.self, forKey: .attachments)?.items ?? [],
                replyTo: try? c.decodeIfPresent(Reply.self, forKey: .replyTo),
                edited: try? c.decodeIfPresent(Timestamp.self, forKey: .edited),
                steered: (try? c.decodeIfPresent([AgentID].self, forKey: .steered)) ?? [])
        case "agent": self = .agent(text: try text())
        case "thought": self = .thought(text: try text())
        case "tool": self = .tool(try ToolCall(from: decoder))
        case "handoff":
            self = .handoff(
                to: try c.decode(AgentRef.self, forKey: .to),
                task: try c.decodeIfPresent(String.self, forKey: .task) ?? "",
                branch: try c.decodeIfPresent(String.self, forKey: .branch))
        case "checkpoint":
            self = .checkpoint(
                commit: try c.decode(String.self, forKey: .commit),
                files: try c.decodeIfPresent(Int.self, forKey: .files) ?? 0,
                insertions: try c.decodeIfPresent(Int.self, forKey: .insertions) ?? 0,
                deletions: try c.decodeIfPresent(Int.self, forKey: .deletions) ?? 0)
        case "workflow_step":
            self = .workflowStep(
                workflow: try c.decode(String.self, forKey: .workflow),
                run: try c.decode(RunID.self, forKey: .run),
                to: try c.decode(AgentRef.self, forKey: .to),
                text: try text())
        case "approval":
            self = .approval(
                workflow: try c.decode(String.self, forKey: .workflow),
                run: try c.decode(RunID.self, forKey: .run),
                step: try c.decodeIfPresent(StepID.self, forKey: .step),
                text: try text(),
                approved: try c.decodeIfPresent(Bool.self, forKey: .approved),
                note: try c.decodeIfPresent(String.self, forKey: .note))
        case "question":
            self = .question(
                text: try text(),
                options: try c.decodeIfPresent([String].self, forKey: .options) ?? [],
                answer: try? c.decodeIfPresent(Answer.self, forKey: .answer))
        case "secret_ask":
            self = .secretAsk(
                name: try c.decode(String.self, forKey: .name),
                why: try c.decodeIfPresent(String.self, forKey: .why) ?? "",
                exists: try c.decodeIfPresent(Bool.self, forKey: .exists) ?? false,
                answer: try? c.decodeIfPresent(SecretAnswer.self, forKey: .answer))
        case "plan":
            self = .plan(
                text: try text(),
                steps: try c.decodeIfPresent([PlanStep].self, forKey: .steps) ?? [],
                state: (try? c.decode(PlanState.self, forKey: .state)) ?? .done,
                by: try c.decodeIfPresent(String.self, forKey: .by))
        case "attempts":
            self = .attempts(
                text: try text(),
                attempts: try c.decodeIfPresent([Attempt].self, forKey: .attempts) ?? [],
                kept: try c.decodeIfPresent(AgentID.self, forKey: .kept),
                by: try c.decodeIfPresent(String.self, forKey: .by))
        case "thread_report":
            self = .threadReport(
                thread: try c.decode(ThreadID.self, forKey: .thread),
                title: try c.decodeIfPresent(String.self, forKey: .title) ?? "",
                summary: try c.decodeIfPresent(String.self, forKey: .summary) ?? "",
                outcome: (try? c.decodeIfPresent(String.self, forKey: .outcome)) ?? "done")
        case "notice": self = .notice(text: try text())
        case "error": self = .error(text: try text())
        default: self = .unknown(type: type, text: try? c.decodeIfPresent(String.self, forKey: .text))
        }
    }

    /// The `type` it has on the wire.
    public var type: String {
        switch self {
        case .user: "user"
        case .agent: "agent"
        case .thought: "thought"
        case .tool: "tool"
        case .handoff: "handoff"
        case .checkpoint: "checkpoint"
        case .workflowStep: "workflow_step"
        case .approval: "approval"
        case .question: "question"
        case .secretAsk: "secret_ask"
        case .plan: "plan"
        case .attempts: "attempts"
        case .threadReport: "thread_report"
        case .notice: "notice"
        case .error: "error"
        case .unknown(let type, _): type
        }
    }

    /// The words of an entry that has words (a handoff's task); nil for a tool call.
    public var text: String? {
        switch self {
        case .user(let text, _, _, _, _), .agent(let text), .thought(let text), .notice(let text), .error(let text),
            .handoff(_, let text, _), .workflowStep(_, _, _, let text), .approval(_, _, _, let text, _, _),
            .question(let text, _, _), .secretAsk(_, let text, _, _), .plan(let text, _, _, _), .attempts(let text, _, _, _), .threadReport(_, _, let text, _):
            text
        case .unknown(_, let text): text
        case .tool, .checkpoint: nil
        }
    }

    public var toolCall: ToolCall? {
        if case .tool(let call) = self { call } else { nil }
    }
}

/// One step of an agent's plan, and how far it got.
public struct PlanStep: Decodable, Hashable, Sendable {
    public var text: String
    /// `pending`, `running` or `done`.
    public var status: String

    enum CodingKeys: String, CodingKey { case text, status }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        text = try c.decode(String.self, forKey: .text)
        status = try c.decodeIfPresent(String.self, forKey: .status) ?? "pending"
    }

    public init(text: String, status: String = "pending") {
        self.text = text
        self.status = status
    }
}

/// One agent's go at a request several were asked.
public struct Attempt: Decodable, Hashable, Sendable {
    public var agent: AgentRef
    /// `running`, `done` or `failed`.
    public var status: String
    public var answer: String?
    public var changes: Changes?
    public var spent: Spend?

    public init(agent: AgentRef, status: String, answer: String? = nil, changes: Changes? = nil, spent: Spend? = nil) {
        self.agent = agent
        self.status = status
        self.answer = answer
        self.changes = changes
        self.spent = spent
    }
}

/// Files changed, and lines added and taken out.
public struct Changes: Decodable, Hashable, Sendable {
    public var files: Int
    public var insertions: Int
    public var deletions: Int
}

/// Where a plan stands.
public enum PlanState: String, Decodable, Hashable, Sendable {
    case proposed, approved, revised, discarded, done, stopped
}

/// What a reply answers, kept with the reply.
public struct Reply: Decodable, Hashable, Sendable {
    public var message: MessageID
    public var author: String
    public var text: String
}

/// Someone's answer to an agent's question.
public struct Answer: Decodable, Hashable, Sendable {
    public var text: String
    /// Who answered, as named then.
    public var by: String
}

/// A tool call as the agent reported it, updated in place as it goes.
public struct ToolCall: Decodable, Hashable, Sendable {
    public var title: String
    /// `read`, `edit`, `execute`, `search`…
    public var kind: String
    public var status: ToolStatus
    public var edits: [FileEdit]
    /// What it was given: the command it ran.
    public var input: String?
    /// What it printed, the end of it when long.
    public var output: String?

    enum CodingKeys: String, CodingKey {
        case title, kind, status, edits, input, output
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        title = try c.decodeIfPresent(String.self, forKey: .title) ?? ""
        kind = try c.decodeIfPresent(String.self, forKey: .kind) ?? ""
        status = try c.decodeIfPresent(ToolStatus.self, forKey: .status) ?? .pending
        edits = try c.decodeIfPresent(Lossy<FileEdit>.self, forKey: .edits)?.items ?? []
        input = try c.decodeIfPresent(String.self, forKey: .input)
        output = try c.decodeIfPresent(String.self, forKey: .output)
    }

    init(
        title: String, kind: String = "other", status: ToolStatus = .completed, edits: [FileEdit] = [],
        input: String? = nil, output: String? = nil
    ) {
        self.title = title
        self.kind = kind
        self.status = status
        self.edits = edits
        self.input = input
        self.output = output
    }

    public var isRunning: Bool { status == .pending || status == .inProgress }
}

/// `pending`, `in_progress`, `completed` or `failed`.
public struct ToolStatus: RawRepresentable, Codable, Hashable, Sendable {
    public var rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let pending = ToolStatus(rawValue: "pending")
    public static let inProgress = ToolStatus(rawValue: "in_progress")
    public static let completed = ToolStatus(rawValue: "completed")
    public static let failed = ToolStatus(rawValue: "failed")
}

/// One file's change: the whole old and new text (`oldText` is nil for a new file), or a patch.
public struct FileEdit: Decodable, Hashable, Sendable {
    public var path: String
    public var oldText: String?
    public var newText: String
    /// The change as unified-diff hunks, when the agent reports a patch.
    public var diff: String?

    enum CodingKeys: String, CodingKey {
        case path, diff
        case oldText = "old_text"
        case newText = "new_text"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        path = try c.decode(String.self, forKey: .path)
        oldText = try c.decodeIfPresent(String.self, forKey: .oldText)
        newText = try c.decodeIfPresent(String.self, forKey: .newText) ?? ""
        diff = try c.decodeIfPresent(String.self, forKey: .diff)
    }

    init(path: String, oldText: String?, newText: String, diff: String? = nil) {
        self.path = path
        self.oldText = oldText
        self.newText = newText
        self.diff = diff
    }
}

/// A file attached to a message. The server keeps it (its `path` there is of no use here);
/// clients ask for it by `id`.
public struct Attachment: Decodable, Hashable, Sendable, Identifiable {
    public var id: AttachmentID
    public var name: String
    /// In bytes.
    public var size: Int64

    /// The largest file Rtveli takes, in bytes.
    public static let maxSize: Int64 = 25 * 1024 * 1024

    enum CodingKeys: String, CodingKey {
        case id, name, size
    }

    /// Whether it's a picture, by its name.
    public var isImage: Bool {
        let lower = name.lowercased()
        return [".png", ".jpg", ".jpeg", ".gif", ".webp"].contains { lower.hasSuffix($0) }
    }
}

/// What a turn spent.
public struct Spend: Decodable, Hashable, Sendable {
    public var tokens: Tokens
    /// Millionths of a dollar; nil when the model has no price.
    public var costMicros: UInt64?

    enum CodingKeys: String, CodingKey {
        case tokens
        case costMicros = "cost_micros"
    }

    public struct Tokens: Decodable, Hashable, Sendable {
        /// Read, cached reads included.
        public var input: UInt64
        public var output: UInt64
        /// Of `input`, those read from the provider's cache. 0 from a server that doesn't say.
        public var cached: UInt64
        public var total: UInt64 { input + output }
        public var isEmpty: Bool { total == 0 }

        enum CodingKeys: String, CodingKey {
            case input, output, cached
        }

        public init(input: UInt64 = 0, output: UInt64 = 0, cached: UInt64 = 0) {
            self.input = input
            self.output = output
            self.cached = cached
        }

        public init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            input = try c.decode(UInt64.self, forKey: .input)
            output = try c.decode(UInt64.self, forKey: .output)
            cached = try c.decodeIfPresent(UInt64.self, forKey: .cached) ?? 0
        }
    }

    public mutating func add(_ more: Spend) {
        tokens.input += more.tokens.input
        tokens.output += more.tokens.output
        tokens.cached += more.tokens.cached
        if costMicros != nil || more.costMicros != nil {
            costMicros = (costMicros ?? 0) + (more.costMicros ?? 0)
        }
    }
}

/// One channel's messages, oldest first: its latest, or those that changed since a revision.
public struct ChannelMessages: Decodable, Equatable, Sendable {
    public var channel: ChannelID
    /// The thread they're from; nil: the main chat.
    public var thread: ThreadID?
    /// Which run of the server this is from: a random number over the whole 64 bits.
    public var epoch: UInt64
    /// The revision these messages bring a client up to.
    public var rev: UInt64
    /// True: the channel's latest messages, replacing what a client has. False: only those added
    /// or changed since the client's revision, to merge by id.
    public var complete: Bool
    public var messages: [Message]
    /// With `complete`: older messages come before these.
    public var earlier: Bool

    enum CodingKeys: String, CodingKey {
        case channel, thread, epoch, rev, complete, messages, earlier
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        channel = try c.decode(ChannelID.self, forKey: .channel)
        thread = try? c.decodeIfPresent(ThreadID.self, forKey: .thread)
        epoch = try c.decode(UInt64.self, forKey: .epoch)
        rev = try c.decode(UInt64.self, forKey: .rev)
        complete = try c.decode(Bool.self, forKey: .complete)
        messages = try c.decode(Lossy<Message>.self, forKey: .messages).items
        earlier = try c.decodeIfPresent(Bool.self, forKey: .earlier) ?? false
    }

    init(
        channel: ChannelID, thread: ThreadID? = nil, epoch: UInt64, rev: UInt64, complete: Bool, messages: [Message], earlier: Bool = false
    ) {
        self.channel = channel
        self.thread = thread
        self.epoch = epoch
        self.rev = rev
        self.complete = complete
        self.messages = messages
        self.earlier = earlier
    }
}

/// A page of a channel's messages from before the first a client has, oldest first.
public struct EarlierMessages: Decodable, Equatable, Sendable {
    public var messages: [Message]
    /// Whether there are more before them.
    public var more: Bool

    enum CodingKeys: String, CodingKey {
        case messages, more
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        messages = try c.decode(Lossy<Message>.self, forKey: .messages).items
        more = try c.decodeIfPresent(Bool.self, forKey: .more) ?? false
    }

    init(messages: [Message], more: Bool) {
        self.messages = messages
        self.more = more
    }
}

/// What a client has of a channel's messages: the server run and revision it saw.
public struct Seen: Hashable, Sendable {
    public var epoch: UInt64
    public var rev: UInt64

    public init(epoch: UInt64, rev: UInt64) {
        self.epoch = epoch
        self.rev = rev
    }
}
