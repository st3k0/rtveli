import Foundation

// Threads, as `ThreadInfo` in `crates/rtveli-core/src/workspace.rs` writes them: a side
// conversation with one agent, started from a message in a chat, run in a session of its own
// beside the main chat and kept with it.

/// Where a thread stands: `waiting`, `working`, `asking`, `done`, `stopped` or `failed`. A string,
/// so one a newer server adds still decodes.
public struct ThreadState: RawRepresentable, Codable, Hashable, Sendable {
    public var rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    /// Work waits its turn: the agent already works on as many threads as it may at once.
    public static let waiting = ThreadState(rawValue: "waiting")
    public static let working = ThreadState(rawValue: "working")
    /// The agent asks someone something in it.
    public static let asking = ThreadState(rawValue: "asking")
    public static let done = ThreadState(rawValue: "done")
    public static let stopped = ThreadState(rawValue: "stopped")
    public static let failed = ThreadState(rawValue: "failed")
}

/// A thread in a chat, and how it stands for the person asking.
public struct ThreadInfo: Decodable, Hashable, Sendable, Identifiable {
    public var id: ThreadID
    public var channel: ChannelID
    /// The message in the main chat it started from.
    public var parent: MessageID
    /// Whose thread it is.
    public var agent: AgentID
    public var title: String
    public var startedBy: Author?
    /// The branch of its own it works on, for an agent with one.
    public var branch: String?
    /// Put away: it shows only in the chat's details.
    public var archived: Bool
    public var createdAt: Timestamp
    public var state: ThreadState
    /// What people and agents said in it.
    public var replies: Int
    /// News the person hasn't read in it.
    public var unread: Int
    /// What its branch changed since it forked.
    public var changes: DiffStat?
    /// The first line of its last answer, once nothing runs or waits in it.
    public var summary: String?
    /// Each agent's session in it: its own agent first.
    public var sessions: [SessionState]
    /// Permission questions waiting in it.
    public var permissions: [Asking]
    /// Its messages still receiving streamed text.
    public var streaming: [MessageID]

    enum CodingKeys: String, CodingKey {
        case id, channel, parent, agent, title, branch, archived, state, replies, unread, changes, summary, sessions
        case permissions, streaming
        case startedBy = "started_by"
        case createdAt = "created_at"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(ThreadID.self, forKey: .id)
        channel = try c.decode(ChannelID.self, forKey: .channel)
        parent = try c.decode(MessageID.self, forKey: .parent)
        agent = try c.decode(AgentID.self, forKey: .agent)
        title = try c.decodeIfPresent(String.self, forKey: .title) ?? ""
        startedBy = try? c.decodeIfPresent(Author.self, forKey: .startedBy)
        branch = try? c.decodeIfPresent(String.self, forKey: .branch)
        archived = (try? c.decodeIfPresent(Bool.self, forKey: .archived)) ?? false
        createdAt = (try? c.decodeIfPresent(Timestamp.self, forKey: .createdAt)) ?? 0
        state = (try? c.decodeIfPresent(ThreadState.self, forKey: .state)) ?? .done
        replies = (try? c.decodeIfPresent(Int.self, forKey: .replies)) ?? 0
        unread = (try? c.decodeIfPresent(Int.self, forKey: .unread)) ?? 0
        changes = try? c.decodeIfPresent(DiffStat.self, forKey: .changes)
        summary = try? c.decodeIfPresent(String.self, forKey: .summary)
        sessions = (try? c.decodeIfPresent(Lossy<SessionState>.self, forKey: .sessions))?.items ?? []
        permissions = (try? c.decodeIfPresent(Lossy<Asking>.self, forKey: .permissions))?.items ?? []
        streaming = (try? c.decodeIfPresent([MessageID].self, forKey: .streaming)) ?? []
    }

    public init(
        id: ThreadID, channel: ChannelID = 1, parent: MessageID, agent: AgentID, title: String, archived: Bool = false,
        state: ThreadState = .working, replies: Int = 0, unread: Int = 0, sessions: [SessionState] = [],
        permissions: [Asking] = [], streaming: [MessageID] = []
    ) {
        self.id = id
        self.channel = channel
        self.parent = parent
        self.agent = agent
        self.title = title
        self.startedBy = nil
        self.branch = nil
        self.archived = archived
        self.createdAt = 0
        self.state = state
        self.replies = replies
        self.unread = unread
        self.changes = nil
        self.summary = nil
        self.sessions = sessions
        self.permissions = permissions
        self.streaming = streaming
    }

    /// Whether work runs or waits in it, so it can be stopped.
    public var isUnderWay: Bool { state == .working || state == .waiting || state == .asking }
}
