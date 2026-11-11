import Foundation

// What a server sends about a workspace, as `crates/rtveli-core/src/workspace.rs` writes it.
// Only what the app reads is here; everything else in the JSON is skipped. The fixtures in the
// tests are written by the Rust side (`crates/rtveli-core/tests/wire.rs`), so a change there
// that these types can't read fails `swift test`.
//
// Ids and times are bare integers (times in milliseconds since 1970). Words the server may add
// to later (a status, a role, a kind) are kept as the strings they are, so a newer server never
// blanks an older app.

public typealias AgentID = Int64
public typealias ChannelID = Int64
public typealias MessageID = Int64
public typealias PersonID = Int64
public typealias RunID = Int64
public typealias WorkflowID = Int64
public typealias AttachmentID = Int64
/// Milliseconds since 1970, UTC.
public typealias Timestamp = Int64

extension Date {
    public init(timestamp: Timestamp) {
        self.init(timeIntervalSince1970: Double(timestamp) / 1000)
    }
}

/// A workspace's state for the person asking, without messages.
public struct Snapshot: Decodable, Equatable, Sendable {
    public var me: Person?
    public var people: [Person]
    public var agents: [AgentState]
    public var channels: [ChannelState]
    public var workflows: [WorkflowState]
    public var skills: [Skill]
    /// Whether anything runs or waits anywhere.
    public var busy: Bool
    /// Whether this is someone's own computer, sharing its workspace from the desktop app: what
    /// `Author.user` wrote was written at that computer. A server never says so.
    public var desktop: Bool

    enum CodingKeys: String, CodingKey {
        case me, people, agents, channels, workflows, skills, busy, desktop
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        me = try c.decodeIfPresent(Person.self, forKey: .me)
        people = try c.decodeIfPresent(Lossy<Person>.self, forKey: .people)?.items ?? []
        agents = try c.decode(Lossy<AgentState>.self, forKey: .agents).items
        channels = try c.decode(Lossy<ChannelState>.self, forKey: .channels).items
        workflows = try c.decodeIfPresent(Lossy<WorkflowState>.self, forKey: .workflows)?.items ?? []
        skills = try c.decodeIfPresent(Lossy<Skill>.self, forKey: .skills)?.items ?? []
        busy = try c.decodeIfPresent(Bool.self, forKey: .busy) ?? false
        desktop = try c.decodeIfPresent(Bool.self, forKey: .desktop) ?? false
    }

    init(
        me: Person?, people: [Person] = [], agents: [AgentState] = [], channels: [ChannelState] = [],
        workflows: [WorkflowState] = [], skills: [Skill] = [], busy: Bool = false, desktop: Bool = false
    ) {
        self.me = me
        self.people = people
        self.agents = agents
        self.channels = channels
        self.workflows = workflows
        self.skills = skills
        self.busy = busy
        self.desktop = desktop
    }

    public var isOwner: Bool { me?.role == .owner }

    public func agent(_ id: AgentID) -> AgentState? { agents.first { $0.id == id } }
    public func channel(_ id: ChannelID) -> ChannelState? { channels.first { $0.id == id } }

    /// Whether a workflow run still waits for its approval.
    public func isWaiting(run: RunID) -> Bool {
        workflows.contains { $0.run?.id == run }
    }
}

public struct Person: Decodable, Hashable, Sendable, Identifiable {
    public var id: PersonID
    public var name: String
    public var role: Role
}

/// `owner` or `member`.
public struct Role: RawRepresentable, Codable, Hashable, Sendable {
    public var rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let owner = Role(rawValue: "owner")
    public static let member = Role(rawValue: "member")
}

/// Where an agent's session stands. PascalCase on the wire, unlike everything else.
public struct Status: RawRepresentable, Codable, Hashable, Sendable {
    public var rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let idle = Status(rawValue: "Idle")
    public static let stopped = Status(rawValue: "Stopped")
    public static let ready = Status(rawValue: "Ready")
    public static let starting = Status(rawValue: "Starting")
    public static let working = Status(rawValue: "Working")

    public var isBusy: Bool { self == .starting || self == .working }
}

/// An agent's avatar, by name: a shape in a colour.
public struct Look: Decodable, Hashable, Sendable {
    public var shape: String
    public var color: String

    public init(shape: String, color: String) {
        self.shape = shape
        self.color = color
    }
}

/// An agent and how it is now. The agent's own fields sit beside the state's.
public struct AgentState: Decodable, Hashable, Sendable, Identifiable {
    public var id: AgentID
    public var name: String
    /// The first line of its instructions.
    public var role: String
    /// "Codex (gpt-6-luna)"
    public var runsOn: String
    /// `claude_code`, `codex`…
    public var providerKind: String?
    public var status: Status
    public var directChannel: ChannelID?
    public var face: Look
    public var branch: BranchState?
    /// Why its work waits on a budget, while it does.
    public var held: String?

    enum CodingKeys: String, CodingKey {
        case id, name, role, status, face, branch, held, provider
        case runsOn = "runs_on"
        case directChannel = "direct_channel"
    }

    private struct ProviderRef: Decodable {
        var kind: String
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(AgentID.self, forKey: .id)
        name = try c.decode(String.self, forKey: .name)
        role = try c.decodeIfPresent(String.self, forKey: .role) ?? ""
        runsOn = try c.decodeIfPresent(String.self, forKey: .runsOn) ?? ""
        providerKind = (try? c.decodeIfPresent(ProviderRef.self, forKey: .provider))?.kind
        status = try c.decodeIfPresent(Status.self, forKey: .status) ?? .idle
        directChannel = try c.decodeIfPresent(ChannelID.self, forKey: .directChannel)
        face = (try? c.decodeIfPresent(Look.self, forKey: .face)) ?? Avatar.look(forID: id)
        branch = try? c.decodeIfPresent(BranchState.self, forKey: .branch)
        held = try c.decodeIfPresent(String.self, forKey: .held)
    }

    init(
        id: AgentID, name: String, role: String = "", runsOn: String = "", providerKind: String? = nil,
        status: Status = .idle, directChannel: ChannelID? = nil, face: Look? = nil, held: String? = nil
    ) {
        self.id = id
        self.name = name
        self.role = role
        self.runsOn = runsOn
        self.providerKind = providerKind
        self.status = status
        self.directChannel = directChannel
        self.face = face ?? Avatar.look(forID: id)
        self.branch = nil
        self.held = held
    }
}

/// An agent's own branch: `rtveli/ada`, and what it changed.
public struct BranchState: Decodable, Hashable, Sendable {
    public var name: String
    public var base: String
    public var changes: DiffStat
}

public struct DiffStat: Decodable, Hashable, Sendable {
    public var files: Int
    public var insertions: Int
    public var deletions: Int
}

/// `group` (people and any number of agents) or `direct` (one agent's own).
public struct ChannelKind: RawRepresentable, Codable, Hashable, Sendable {
    public var rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let group = ChannelKind(rawValue: "group")
    public static let direct = ChannelKind(rawValue: "direct")
}

/// A channel and what happens in it now. The channel's own fields sit beside the state's.
public struct ChannelState: Decodable, Hashable, Sendable, Identifiable {
    public var id: ChannelID
    public var kind: ChannelKind
    public var name: String
    public var topic: String
    public var members: [AgentID]
    /// The member a message that mentions nobody goes to.
    public var lead: AgentID?
    public var sessions: [SessionState]
    /// Agents' permission questions waiting for an answer.
    public var permissions: [Asking]
    /// Messages still receiving streamed text.
    public var streaming: [MessageID]
    /// Whether someone must answer something here.
    public var asking: Bool
    public var preview: Preview?
    public var unread: Int

    enum CodingKeys: String, CodingKey {
        case id, kind, name, topic, members, lead, sessions, permissions, streaming, asking, preview, unread
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(ChannelID.self, forKey: .id)
        kind = try c.decode(ChannelKind.self, forKey: .kind)
        name = try c.decode(String.self, forKey: .name)
        topic = try c.decodeIfPresent(String.self, forKey: .topic) ?? ""
        members = try c.decodeIfPresent([AgentID].self, forKey: .members) ?? []
        lead = try c.decodeIfPresent(AgentID.self, forKey: .lead)
        sessions = try c.decodeIfPresent(Lossy<SessionState>.self, forKey: .sessions)?.items ?? []
        permissions = try c.decodeIfPresent(Lossy<Asking>.self, forKey: .permissions)?.items ?? []
        streaming = try c.decodeIfPresent([MessageID].self, forKey: .streaming) ?? []
        asking = try c.decodeIfPresent(Bool.self, forKey: .asking) ?? false
        preview = try? c.decodeIfPresent(Preview.self, forKey: .preview)
        unread = try c.decodeIfPresent(Int.self, forKey: .unread) ?? 0
    }

    init(
        id: ChannelID, kind: ChannelKind, name: String, topic: String = "", members: [AgentID] = [],
        lead: AgentID? = nil, sessions: [SessionState] = [], permissions: [Asking] = [],
        streaming: [MessageID] = [], asking: Bool = false, preview: Preview? = nil, unread: Int = 0
    ) {
        self.id = id
        self.kind = kind
        self.name = name
        self.topic = topic
        self.members = members
        self.lead = lead
        self.sessions = sessions
        self.permissions = permissions
        self.streaming = streaming
        self.asking = asking
        self.preview = preview
        self.unread = unread
    }

    /// The sessions that are working or starting.
    public var busySessions: [SessionState] { sessions.filter { $0.status.isBusy } }
}

/// A channel's latest entry, as one line.
public struct Preview: Decodable, Hashable, Sendable {
    public var author: Author
    public var text: String
    public var at: Timestamp
}

public struct SessionState: Decodable, Hashable, Sendable {
    public var agent: AgentID
    public var status: Status
    /// Turns waiting behind the one running.
    public var queued: Int
    /// Whether its streamed text is arriving now.
    public var streaming: Bool

    enum CodingKeys: String, CodingKey {
        case agent, status, queued, streaming
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        agent = try c.decode(AgentID.self, forKey: .agent)
        status = try c.decodeIfPresent(Status.self, forKey: .status) ?? .idle
        queued = try c.decodeIfPresent(Int.self, forKey: .queued) ?? 0
        streaming = try c.decodeIfPresent(Bool.self, forKey: .streaming) ?? false
    }

    init(agent: AgentID, status: Status, queued: Int = 0, streaming: Bool = false) {
        self.agent = agent
        self.status = status
        self.queued = queued
        self.streaming = streaming
    }
}

/// An agent asking before it does something.
public struct Asking: Decodable, Hashable, Sendable {
    public var agent: AgentID
    public var request: PermissionRequest
}

public struct PermissionRequest: Decodable, Hashable, Sendable {
    /// What the agent wants to do: "Run `cargo test`".
    public var title: String
    public var options: [PermissionOption]
}

public struct PermissionOption: Decodable, Hashable, Sendable {
    public var id: String
    public var name: String
    /// `allow_once`, `allow_always`, `reject_once`, `reject_always`.
    public var kind: String

    public var allows: Bool { kind.hasPrefix("allow") }
}

/// A workflow and its run under way. The workflow's own fields sit beside the state's.
public struct WorkflowState: Decodable, Hashable, Sendable, Identifiable {
    public var id: WorkflowID
    public var name: String
    public var channel: ChannelID
    /// The run under way or waiting for approval.
    public var run: Run?
}

public struct Run: Decodable, Hashable, Sendable {
    public var id: RunID
    /// `running`, `awaiting_approval`, `done`, `rejected`, `failed`, `cancelled`.
    public var status: String

    public var awaitsApproval: Bool { status == "awaiting_approval" }
}

/// Instructions used by starting a message with `/name`.
public struct Skill: Decodable, Hashable, Sendable, Identifiable {
    public var id: Int64
    public var name: String
    public var description: String
}

/// An array that keeps what it can read: one element a newer server shaped differently doesn't
/// lose the rest.
struct Lossy<Element: Decodable>: Decodable {
    var items: [Element]

    private struct Skipped: Decodable {}

    init(from decoder: Decoder) throws {
        var container = try decoder.unkeyedContainer()
        var items: [Element] = []
        while !container.isAtEnd {
            if let item = try? container.decode(Element.self) {
                items.append(item)
            } else if (try? container.decode(Skipped.self)) == nil {
                break
            }
        }
        self.items = items
    }
}
