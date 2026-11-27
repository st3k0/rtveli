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
/// A workflow step's id, which stays the same when the workflow is edited.
public typealias StepID = Int64
public typealias AttachmentID = Int64
/// A waiting turn's number, for steering it.
public typealias WorkID = Int64
/// A thread in a chat: a side conversation with one agent, started from a message.
public typealias ThreadID = Int64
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
    /// The models each kind of provider offered, once an agent on it has started.
    public var models: [ProviderModels]
    /// How much of each account's plan is used, as its sessions last said. Empty until an agent
    /// on that provider has run: the server doesn't keep it. Each provider's account in use comes
    /// first among its own; `planInUse` has only those.
    public var planUsage: [ProviderUsage]
    /// The accounts added to providers, each provider's in order, with their state. Members get
    /// folders' paths empty and no sign-in commands.
    public var accounts: [AccountState]
    /// The own sign-in of each provider that takes accounts, which comes before them.
    public var ownSignIns: [OwnSignIn]
    /// Whether anything runs or waits anywhere.
    public var busy: Bool
    /// Whether this is someone's own computer, sharing its workspace from the desktop app: what
    /// `Author.user` wrote was written at that computer. A server never says so.
    public var desktop: Bool
    /// Where a new agent's folder goes by default, on the computer agents run on.
    public var agentsFolder: String?
    /// Agents waiting for the person in their browser: the needs of kind `browser`. The rest of
    /// what waits is read from the channels.
    public var browserWaits: [BrowserWait]
    /// Agents asking to open pages on a site in the desktop app's browser panel: the needs of
    /// kind `page_site`.
    public var pageSites: [PageSite]
    /// The side questions the person asked and hasn't put away, with their answers as far as
    /// they've come: only theirs.
    public var sideQuestions: [SideQuestion]
    /// The chats the person pinned, in the order they pinned them: only theirs.
    public var pinned: [ChannelID]
    /// Every chat's threads, oldest first, archived ones too; `unread` is the person's.
    public var threads: [ThreadInfo]
    /// The vault's secrets, without their values: owners only (a member gets none).
    public var secrets: [Secret]
    /// Which variables each Marketplace app reads are set and which are missing: owners only.
    public var appSecrets: [AppSecrets]
    /// Agents asking an owner for a secret: the needs of kind `secret`.
    public var secretAsks: [SecretAsk]

    enum CodingKeys: String, CodingKey {
        case me, people, agents, channels, workflows, skills, busy, desktop, models, needs, pinned, threads, secrets
        case appSecrets = "app_secrets"
        case planUsage = "plan_usage"
        case ownSignIns = "own_sign_ins"
        case accounts
        case agentsFolder = "agents_folder"
        case sideQuestions = "side_questions"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        me = try c.decodeIfPresent(Person.self, forKey: .me)
        people = try c.decodeIfPresent(Lossy<Person>.self, forKey: .people)?.items ?? []
        agents = try c.decode(Lossy<AgentState>.self, forKey: .agents).items
        channels = try c.decode(Lossy<ChannelState>.self, forKey: .channels).items
        workflows = try c.decodeIfPresent(Lossy<WorkflowState>.self, forKey: .workflows)?.items ?? []
        skills = try c.decodeIfPresent(Lossy<Skill>.self, forKey: .skills)?.items ?? []
        models = try c.decodeIfPresent(Lossy<ProviderModels>.self, forKey: .models)?.items ?? []
        planUsage = try c.decodeIfPresent(Lossy<ProviderUsage>.self, forKey: .planUsage)?.items ?? []
        accounts = (try? c.decodeIfPresent(Lossy<AccountState>.self, forKey: .accounts))?.items ?? []
        ownSignIns = (try? c.decodeIfPresent(Lossy<OwnSignIn>.self, forKey: .ownSignIns))?.items ?? []
        busy = try c.decodeIfPresent(Bool.self, forKey: .busy) ?? false
        desktop = try c.decodeIfPresent(Bool.self, forKey: .desktop) ?? false
        agentsFolder = try c.decodeIfPresent(String.self, forKey: .agentsFolder)
        browserWaits = try c.decodeIfPresent(Lossy<BrowserWait>.self, forKey: .needs)?.items ?? []
        pageSites = try c.decodeIfPresent(Lossy<PageSite>.self, forKey: .needs)?.items ?? []
        sideQuestions = (try? c.decodeIfPresent(Lossy<SideQuestion>.self, forKey: .sideQuestions))?.items ?? []
        pinned = (try? c.decodeIfPresent([ChannelID].self, forKey: .pinned)) ?? []
        threads = (try? c.decodeIfPresent(Lossy<ThreadInfo>.self, forKey: .threads))?.items ?? []
        secrets = (try? c.decodeIfPresent(Lossy<Secret>.self, forKey: .secrets))?.items ?? []
        appSecrets = (try? c.decodeIfPresent(Lossy<AppSecrets>.self, forKey: .appSecrets))?.items ?? []
        secretAsks = (try? c.decodeIfPresent(Lossy<SecretAsk>.self, forKey: .needs))?.items ?? []
    }

    init(
        me: Person?, people: [Person] = [], agents: [AgentState] = [], channels: [ChannelState] = [],
        workflows: [WorkflowState] = [], skills: [Skill] = [], models: [ProviderModels] = [], planUsage: [ProviderUsage] = [],
        accounts: [AccountState] = [], ownSignIns: [OwnSignIn] = [], busy: Bool = false,
        desktop: Bool = false, agentsFolder: String? = nil, browserWaits: [BrowserWait] = [],
        pageSites: [PageSite] = [], sideQuestions: [SideQuestion] = [], pinned: [ChannelID] = [], threads: [ThreadInfo] = [],
        secrets: [Secret] = [], appSecrets: [AppSecrets] = [], secretAsks: [SecretAsk] = []
    ) {
        self.me = me
        self.people = people
        self.agents = agents
        self.channels = channels
        self.workflows = workflows
        self.skills = skills
        self.models = models
        self.planUsage = planUsage
        self.accounts = accounts
        self.ownSignIns = ownSignIns
        self.busy = busy
        self.desktop = desktop
        self.agentsFolder = agentsFolder
        self.browserWaits = browserWaits
        self.pageSites = pageSites
        self.sideQuestions = sideQuestions
        self.pinned = pinned
        self.threads = threads
        self.secrets = secrets
        self.appSecrets = appSecrets
        self.secretAsks = secretAsks
    }

    public var isOwner: Bool { me?.role == .owner }

    public func agent(_ id: AgentID) -> AgentState? { agents.first { $0.id == id } }
    public func channel(_ id: ChannelID) -> ChannelState? { channels.first { $0.id == id } }
    public func isPinned(_ channel: ChannelID) -> Bool { pinned.contains(channel) }
    public func thread(_ id: ThreadID) -> ThreadInfo? { threads.first { $0.id == id } }
    public func secret(named name: String) -> Secret? { secrets.first { $0.name == name } }
    public func appSecrets(for app: String) -> AppSecrets? { appSecrets.first { $0.app == app } }

    /// The models an agent's provider offers, as the server last heard.
    public func models(for agent: AgentID) -> [ModelOption] {
        guard let kind = self.agent(agent)?.providerKind else { return [] }
        return models.first { $0.kind == kind }?.models ?? []
    }

    /// The agents in a channel waiting for the person in their browser.
    public func browserWaits(in channel: ChannelID) -> [BrowserWait] {
        browserWaits.filter { $0.channel == channel }
    }

    /// The agents in a channel asking to open pages on a site.
    public func pageSites(in channel: ChannelID) -> [PageSite] {
        pageSites.filter { $0.channel == channel }
    }

    /// Whether a workflow run still waits for its approval.
    public func isWaiting(run: RunID) -> Bool {
        workflows.contains { $0.run?.id == run }
    }

    /// Whether a workflow run waits at the approval `step`: lines running at once can wait at
    /// more than one. An approval with no step (posted before steps had ids) waits while its run
    /// goes on.
    public func isWaiting(run: RunID, step: StepID?) -> Bool {
        guard let step else { return isWaiting(run: run) }
        return workflows.contains { $0.run?.id == run && $0.run?.approvalSteps.contains(step) == true }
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
public struct Look: Codable, Hashable, Sendable {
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
    /// The model it runs on, when one is set rather than its provider's default.
    public var providerModel: String?
    public var status: Status
    public var directChannel: ChannelID?
    public var face: Look
    public var branch: BranchState?
    /// Why its work waits on a budget, while it does.
    public var held: String?
    /// It finishes its turn and starts nothing new until resumed.
    public var paused: Bool
    /// Its settings, to edit and send back whole; nil from a server that didn't send them.
    public var spec: AgentSpec?
    /// How many threads it works on at once: its `threadsAtOnce`, or 1 when `threadsShareFolder`.
    public var threadLimit: Int
    /// It has no branch of its own, so its threads would change the same files: they run one at
    /// a time.
    public var threadsShareFolder: Bool
    /// Why Rtveli won't compact its context by itself although its settings ask: its provider
    /// doesn't say how big its context window is.
    public var compactOff: String?
    /// Its provider changes files and runs sandboxed commands in its folder without asking,
    /// whatever its access says (Codex): what the access lines say for it.
    public var editsWithoutAskingInFolder: Bool

    enum CodingKeys: String, CodingKey {
        case id, name, role, status, face, branch, held, provider, paused
        case editsWithoutAskingInFolder = "edits_without_asking_in_folder"
        case threadLimit = "thread_limit"
        case threadsShareFolder = "threads_share_folder"
        case compactOff = "compact_off"
        case runsOn = "runs_on"
        case directChannel = "direct_channel"
    }

    private struct ProviderRef: Decodable {
        var kind: String
        var model: String?
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(AgentID.self, forKey: .id)
        name = try c.decode(String.self, forKey: .name)
        role = try c.decodeIfPresent(String.self, forKey: .role) ?? ""
        runsOn = try c.decodeIfPresent(String.self, forKey: .runsOn) ?? ""
        let provider = try? c.decodeIfPresent(ProviderRef.self, forKey: .provider)
        providerKind = provider?.kind
        providerModel = provider?.model.flatMap { $0.isEmpty ? nil : $0 }
        status = try c.decodeIfPresent(Status.self, forKey: .status) ?? .idle
        directChannel = try c.decodeIfPresent(ChannelID.self, forKey: .directChannel)
        face = (try? c.decodeIfPresent(Look.self, forKey: .face)) ?? Avatar.look(forID: id)
        branch = try? c.decodeIfPresent(BranchState.self, forKey: .branch)
        held = try c.decodeIfPresent(String.self, forKey: .held)
        paused = try c.decodeIfPresent(Bool.self, forKey: .paused) ?? false
        threadLimit = (try? c.decodeIfPresent(Int.self, forKey: .threadLimit)) ?? 1
        threadsShareFolder = (try? c.decodeIfPresent(Bool.self, forKey: .threadsShareFolder)) ?? false
        compactOff = try? c.decodeIfPresent(String.self, forKey: .compactOff)
        editsWithoutAskingInFolder = (try? c.decodeIfPresent(Bool.self, forKey: .editsWithoutAskingInFolder)) ?? false
        // The agent's own fields sit beside its state, so they read from the same object.
        spec = try? AgentSpec(from: decoder)
    }

    init(
        id: AgentID, name: String, role: String = "", runsOn: String = "", providerKind: String? = nil,
        providerModel: String? = nil, status: Status = .idle, directChannel: ChannelID? = nil, face: Look? = nil, held: String? = nil,
        paused: Bool = false, spec: AgentSpec? = nil, threadLimit: Int = 1, threadsShareFolder: Bool = false, compactOff: String? = nil,
        editsWithoutAskingInFolder: Bool = false
    ) {
        self.id = id
        self.name = name
        self.role = role
        self.runsOn = runsOn
        self.providerKind = providerKind
        self.providerModel = providerModel
        self.status = status
        self.directChannel = directChannel
        self.face = face ?? Avatar.look(forID: id)
        self.branch = nil
        self.held = held
        self.paused = paused
        self.spec = spec
        self.threadLimit = threadLimit
        self.threadsShareFolder = threadsShareFolder
        self.compactOff = compactOff
        self.editsWithoutAskingInFolder = editsWithoutAskingInFolder
    }
}

/// The models one kind of provider offers.
public struct ProviderModels: Decodable, Hashable, Sendable {
    public var kind: String
    public var models: [ModelOption]
}

/// A model to pick: its id ("gpt-6-luna") and what to call it ("GPT-6-Luna").
public struct ModelOption: Decodable, Hashable, Sendable, Identifiable {
    public var id: String
    public var name: String

    public init(id: String, name: String) {
        self.id = id
        self.name = name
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
    /// What waits, first in line first.
    public var waiting: [Waiting]
    /// Whether its streamed text is arriving now.
    public var streaming: Bool
    /// How full its context is, where its provider says.
    public var usage: ContextUsage?
    /// It is compacting its context now, asked to or by itself.
    public var compacting: Bool
    /// Its last compaction here since Rtveli started.
    public var compacted: Compaction?

    enum CodingKeys: String, CodingKey {
        case agent, status, queued, waiting, streaming, usage, compacting, compacted
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        agent = try c.decode(AgentID.self, forKey: .agent)
        status = try c.decodeIfPresent(Status.self, forKey: .status) ?? .idle
        queued = try c.decodeIfPresent(Int.self, forKey: .queued) ?? 0
        waiting = (try? c.decodeIfPresent([Waiting].self, forKey: .waiting)) ?? []
        streaming = try c.decodeIfPresent(Bool.self, forKey: .streaming) ?? false
        usage = try? c.decodeIfPresent(ContextUsage.self, forKey: .usage)
        compacting = (try? c.decodeIfPresent(Bool.self, forKey: .compacting)) ?? false
        compacted = try? c.decodeIfPresent(Compaction.self, forKey: .compacted)
    }

    init(
        agent: AgentID, status: Status, queued: Int = 0, waiting: [Waiting] = [], streaming: Bool = false,
        usage: ContextUsage? = nil, compacting: Bool = false, compacted: Compaction? = nil
    ) {
        self.agent = agent
        self.status = status
        self.queued = queued
        self.waiting = waiting
        self.streaming = streaming
        self.usage = usage
        self.compacting = compacting
        self.compacted = compacted
    }
}

/// How much of its context window a session uses, in tokens.
public struct ContextUsage: Decodable, Hashable, Sendable {
    public var used: Int
    public var size: Int

    public init(used: Int, size: Int) {
        self.used = used
        self.size = size
    }
}

/// A session's compaction: when, how, and the tokens in use before and after, where known.
public struct Compaction: Decodable, Hashable, Sendable {
    public enum How: String, Decodable, Sendable {
        /// The provider's own compaction, which Rtveli asked for.
        case native
        /// The provider compacted by itself, unasked.
        case provider
        /// The agent wrote notes on its work, and a fresh session started from them.
        case notes
        /// The chat model summarised the earlier messages.
        case summary
    }

    public var at: Timestamp
    public var how: How
    public var before: Int?
    public var after: Int?
    /// Rtveli started it because the context passed the agent's `compactAt`, not a person.
    public var automatic: Bool

    enum CodingKeys: String, CodingKey {
        case at, how, before, after, automatic
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        at = try c.decode(Timestamp.self, forKey: .at)
        // A way a newer core adds reads as its own compaction.
        how = (try? c.decode(How.self, forKey: .how)) ?? .native
        before = try c.decodeIfPresent(Int.self, forKey: .before)
        after = try c.decodeIfPresent(Int.self, forKey: .after)
        automatic = try c.decodeIfPresent(Bool.self, forKey: .automatic) ?? false
    }

    public init(at: Timestamp, how: How, before: Int? = nil, after: Int? = nil, automatic: Bool = false) {
        self.at = at
        self.how = how
        self.before = before
        self.after = after
        self.automatic = automatic
    }
}

/// A turn waiting for its agent.
public struct Waiting: Decodable, Hashable, Sendable, Identifiable {
    public var id: WorkID
    /// `message`, `handoff`, `workflow` or `resume`.
    public var kind: String
    /// Who asked: a person's or an agent's name, or the workflow's.
    public var from: String?
    /// What it asks, cut short to one line.
    public var preview: String
    public var message: MessageID?
    /// It plans first: it can't be steered in.
    public var plan: Bool
    /// A model picked for it alone: it can't be steered in either.
    public var model: String?

    enum CodingKeys: String, CodingKey { case id, kind, from, preview, message, plan, model }

    public init(
        id: WorkID, kind: String, from: String? = nil, preview: String, message: MessageID? = nil, plan: Bool = false, model: String? = nil
    ) {
        self.id = id
        self.kind = kind
        self.from = from
        self.preview = preview
        self.message = message
        self.plan = plan
        self.model = model
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(WorkID.self, forKey: .id)
        kind = try c.decode(String.self, forKey: .kind)
        from = try c.decodeIfPresent(String.self, forKey: .from)
        preview = try c.decode(String.self, forKey: .preview)
        message = try c.decodeIfPresent(MessageID.self, forKey: .message)
        plan = (try? c.decodeIfPresent(Bool.self, forKey: .plan)) ?? false
        model = try? c.decodeIfPresent(String.self, forKey: .model)
    }

    /// Whether it can go into the turn under way: a person's message, with no plan or model of its own.
    public var steerable: Bool { kind == "message" && !plan && model == nil }
}

/// An agent asking before it does something.
/// An agent that handed the person a tab in their browser (a sign-in, a code, a payment) and waits
/// for them to press Continue there. Other kinds of need don't decode as one.
public struct BrowserWait: Decodable, Hashable, Sendable {
    public var channel: ChannelID
    public var agent: AgentID
    /// What the agent asked them to do there; empty when it didn't say.
    public var text: String

    enum CodingKeys: String, CodingKey { case kind, channel, agent, text }

    public init(channel: ChannelID, agent: AgentID, text: String) {
        self.channel = channel
        self.agent = agent
        self.text = text
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        guard try c.decode(String.self, forKey: .kind) == "browser" else {
            throw DecodingError.dataCorruptedError(forKey: .kind, in: c, debugDescription: "Not a browser wait")
        }
        channel = try c.decode(ChannelID.self, forKey: .channel)
        agent = try c.decode(AgentID.self, forKey: .agent)
        text = try c.decodeIfPresent(String.self, forKey: .text) ?? ""
    }
}

/// An agent asking to open pages on a site that isn't the desktop's own, in its browser panel.
/// Other kinds of need don't decode as one.
public struct PageSite: Decodable, Hashable, Sendable {
    public var channel: ChannelID
    public var agent: AgentID
    public var site: String

    enum CodingKeys: String, CodingKey { case kind, channel, agent, site }

    public init(channel: ChannelID, agent: AgentID, site: String) {
        self.channel = channel
        self.agent = agent
        self.site = site
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        guard try c.decode(String.self, forKey: .kind) == "page_site" else {
            throw DecodingError.dataCorruptedError(forKey: .kind, in: c, debugDescription: "Not a site ask")
        }
        channel = try c.decode(ChannelID.self, forKey: .channel)
        agent = try c.decode(AgentID.self, forKey: .agent)
        site = try c.decode(String.self, forKey: .site)
    }
}

/// A side question: something the person asked an agent about a chat without adding to it, and
/// the answer as far as it's come. Only the one who asked gets it.
public struct SideQuestion: Decodable, Hashable, Sendable {
    public var agent: AgentID
    /// The chat whose conversation it's about.
    public var channel: ChannelID
    public var question: String
    public var answer: String
    /// `asking` (the answer streams in), `answered`, `stopped` or `failed`; a string, so one a
    /// newer server adds still decodes.
    public var state: String
    /// What went wrong, for the person.
    public var error: String?
    /// The thread it's about, when it was asked in one.
    public var thread: ThreadID?

    public init(
        agent: AgentID, channel: ChannelID, question: String, answer: String = "", state: String, error: String? = nil,
        thread: ThreadID? = nil
    ) {
        self.agent = agent
        self.channel = channel
        self.thread = thread
        self.question = question
        self.answer = answer
        self.state = state
        self.error = error
    }

    public var isAsking: Bool { state == "asking" }
}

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
    /// Whether its trigger starts it. An older server doesn't say: taken as on.
    public var enabled: Bool
    /// The run under way or waiting for approval.
    public var run: Run?
    /// The run before, once it ended.
    public var lastRun: Run?
    /// What starts it by itself; nil for a workflow started only by hand. Its words are
    /// `trigger.words`, in the phone's language, not the server's English `schedule_text`.
    public var trigger: Trigger?
    /// The next run in the server's time zone: "Mon 9 Nov 09:00".
    public var nextRunText: String?
    /// Its latest deliveries to its webhook, or items its GitHub trigger saw, newest first.
    public var deliveries: [Delivery] = []
    /// How its GitHub trigger's checks stand; nil without one, and from older servers.
    public var github: GitHubWatch?

    /// Its schedule, if a schedule starts it.
    public var schedule: Schedule? {
        if case .schedule(let schedule) = trigger { schedule } else { nil }
    }
    /// The agent each step asks, by step id: what tells a turn that's a workflow's step.
    public var stepAgents: [StepID: AgentID] = [:]

    enum CodingKeys: String, CodingKey {
        case id, name, channel, enabled, run, trigger, schedule, steps, deliveries, github
        case lastRun = "last_run"
        case nextRunText = "next_run_text"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(WorkflowID.self, forKey: .id)
        name = try c.decode(String.self, forKey: .name)
        channel = try c.decode(ChannelID.self, forKey: .channel)
        enabled = (try? c.decodeIfPresent(Bool.self, forKey: .enabled)) ?? true
        run = try c.decodeIfPresent(Run.self, forKey: .run)
        lastRun = try? c.decodeIfPresent(Run.self, forKey: .lastRun)
        // An older server sends `schedule` rather than `trigger`.
        trigger = (try? c.decodeIfPresent(Trigger.self, forKey: .trigger))
            ?? (try? c.decodeIfPresent(Schedule.self, forKey: .schedule)).map(Trigger.schedule)
        deliveries = (try? c.decodeIfPresent(Lossy<Delivery>.self, forKey: .deliveries))?.items ?? []
        github = try? c.decodeIfPresent(GitHubWatch.self, forKey: .github)
        nextRunText = try? c.decodeIfPresent(String.self, forKey: .nextRunText)
        let steps = (try? c.decodeIfPresent(Lossy<StepAgent>.self, forKey: .steps))?.items ?? []
        stepAgents = Dictionary(steps.compactMap { s in s.agent.map { (s.id, $0) } }, uniquingKeysWith: { first, _ in first })
    }

    /// A step's id and the agent it asks, if it asks one; the rest of a step isn't read here.
    private struct StepAgent: Decodable {
        var id: StepID
        var agent: AgentID?
    }

    init(
        id: WorkflowID, name: String, channel: ChannelID, enabled: Bool = true, run: Run? = nil, lastRun: Run? = nil,
        trigger: Trigger? = nil, nextRunText: String? = nil, deliveries: [Delivery] = [], github: GitHubWatch? = nil
    ) {
        self.id = id
        self.name = name
        self.channel = channel
        self.enabled = enabled
        self.run = run
        self.lastRun = lastRun
        self.trigger = trigger
        self.nextRunText = nextRunText
        self.deliveries = deliveries
        self.github = github
    }
}

/// What starts a workflow besides Run now: its schedule, something opened on GitHub, or its
/// webhook being called. One this app doesn't know yet (`unknown`, or a newer type) is kept by
/// its type.
public enum Trigger: Decodable, Hashable, Sendable {
    case schedule(Schedule)
    /// A new issue (`issue_opened`) or pull request (`pull_request_opened`) in `owner/name`,
    /// with this label only, if one is given.
    case github(repo: String, event: String, label: String?)
    case webhook
    case other(String)

    private enum CodingKeys: String, CodingKey {
        case type, repo, event, label
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let type = try c.decode(String.self, forKey: .type)
        switch type {
        case "schedule": self = .schedule(try Schedule(from: decoder))
        case "github":
            self = .github(
                repo: try c.decode(String.self, forKey: .repo), event: try c.decode(String.self, forKey: .event),
                label: try c.decodeIfPresent(String.self, forKey: .label))
        case "webhook": self = .webhook
        default: self = .other(type)
        }
    }
}

/// One delivery to a workflow's webhook, or one new item its GitHub trigger saw, and what came of it.
public struct Delivery: Decodable, Hashable, Sendable {
    public var at: Timestamp
    public var outcome: DeliveryOutcome
    /// What it was about: "#42 Fix the booking time", a webhook's title; empty when it says nothing.
    public var summary: String
    /// The top-level keys it brought (not their values).
    public var keys: [String]

    enum CodingKeys: String, CodingKey {
        case at, outcome, summary, keys
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        at = try c.decode(Timestamp.self, forKey: .at)
        outcome = (try? c.decode(DeliveryOutcome.self, forKey: .outcome)) ?? .other("")
        summary = try c.decodeIfPresent(String.self, forKey: .summary) ?? ""
        keys = try c.decodeIfPresent([String].self, forKey: .keys) ?? []
    }
}

/// Whether a delivery started a run, or why not.
public enum DeliveryOutcome: Decodable, Hashable, Sendable {
    case started(run: RunID)
    case ignored(IgnoreReason)
    case other(String)

    private enum CodingKeys: String, CodingKey {
        case type, run, reason
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let type = try c.decode(String.self, forKey: .type)
        switch type {
        case "started": self = .started(run: try c.decode(RunID.self, forKey: .run))
        case "ignored": self = .ignored(try c.decode(IgnoreReason.self, forKey: .reason))
        default: self = .other(type)
        }
    }
}

/// Why a delivery started no run: `paused`, `run_going`, `not_json`, `ping`, `too_big`,
/// `not_opened` (with GitHub's `action`), `no_label` (with the `label`) or `other_event` (with
/// GitHub's `event`); a string, so one a newer server adds still decodes.
public struct IgnoreReason: Decodable, Hashable, Sendable {
    public var type: String
    public var action: String?
    public var label: String?
    public var event: String?
}

/// How a GitHub trigger's checks stand: when one last got an answer, and what went wrong with the
/// latest, if anything.
public struct GitHubWatch: Decodable, Hashable, Sendable {
    public var checkedAt: Timestamp?
    public var problem: WatchProblem?

    enum CodingKeys: String, CodingKey {
        case problem
        case checkedAt = "checked_at"
    }

    public init(checkedAt: Timestamp? = nil, problem: WatchProblem? = nil) {
        self.checkedAt = checkedAt
        self.problem = problem
    }
}

/// Why checking GitHub didn't work: `gh_missing`, `signed_out`, `repo_not_found`, `timed_out`,
/// or `failed` (with `gh`'s words in `why`); a string, so one a newer server adds still decodes.
public struct WatchProblem: Decodable, Hashable, Sendable {
    public var type: String
    public var why: String?

    public init(type: String, why: String? = nil) {
        self.type = type
        self.why = why
    }
}

/// What started a run from GitHub or a webhook: a summary to show ("#42 Fix the booking time", a
/// webhook's title; empty when it has none) and the fields its steps read.
public struct TriggerEvent: Decodable, Hashable, Sendable {
    /// `github` or `webhook`.
    public var kind: String
    public var summary: String
    public var fields: [String: String]

    enum CodingKeys: String, CodingKey {
        case kind, summary, fields
    }

    public init(kind: String, summary: String = "", fields: [String: String] = [:]) {
        self.kind = kind
        self.summary = summary
        self.fields = fields
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        kind = try c.decode(String.self, forKey: .kind)
        summary = try c.decodeIfPresent(String.self, forKey: .summary) ?? ""
        fields = try c.decodeIfPresent([String: String].self, forKey: .fields) ?? [:]
    }
}

/// When a workflow runs by itself: on these days, or every day when there are none, at this time.
public struct Schedule: Decodable, Hashable, Sendable {
    /// "monday" … "sunday".
    public var days: [String]
    public var hour: Int
    public var minute: Int

    public init(days: [String], hour: Int, minute: Int) {
        self.days = days
        self.hour = hour
        self.minute = minute
    }
}

public struct Run: Decodable, Hashable, Sendable {
    public var id: RunID
    /// `running`, `awaiting_approval`, `done`, `rejected`, `failed`, `cancelled`.
    public var status: String
    /// Every step the run went through, in order; nil for runs from before paths were kept. The
    /// app doesn't show it yet: the desktop and web canvases do.
    public var path: [RunStep]?
    /// When a run waiting at a Wait step goes on; nil when it isn't waiting. Its status stays
    /// `running` meanwhile.
    public var resumeAt: Timestamp?
    /// The step it's on: the first line's still going, while steps run at once.
    public var stepID: StepID?
    /// Where each line of it is: one, outside a Run at once; empty from older servers and for runs
    /// that are over.
    public var threads: [RunThread] = []
    /// How it started: `manual`, `schedule`, `github`, `webhook`, or `unknown` for a way from a
    /// newer server; nil from servers that don't say.
    public var trigger: String?
    /// What GitHub or the webhook brought; nil for a run by hand or on schedule.
    public var event: TriggerEvent?
    /// When it started.
    public var startedAt: Timestamp?
    /// The step someone started it at by hand, when not the first; nil otherwise. Its number then
    /// is the first step in `path`.
    public var fromStep: StepID?

    enum CodingKeys: String, CodingKey {
        case id, status, path, threads, trigger, event
        case startedAt = "started_at"
        case fromStep = "from_step"
        case resumeAt = "resume_at"
        case stepID = "step_id"
    }

    /// Every line waits for approval. Its status says so, so a run with a line still working
    /// reads as running.
    /// Whether someone's approval holds it up: any line waiting counts, not only all of them, as the
    /// core's `Run::awaits_approval` does.
    public var awaitsApproval: Bool {
        status == "awaiting_approval" || threads.contains { $0.status == "awaiting_approval" }
    }

    /// The approval steps it waits at: one per line waiting, while steps run at once.
    public var approvalSteps: [StepID] {
        if threads.isEmpty { return awaitsApproval ? stepID.map { [$0] } ?? [] : [] }
        return threads.filter { $0.status == "awaiting_approval" }.map(\.stepID)
    }
}

extension Run {
    // In an extension, so the memberwise initializer stays for tests and previews.
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(RunID.self, forKey: .id)
        status = try c.decode(String.self, forKey: .status)
        path = try c.decodeIfPresent([RunStep].self, forKey: .path)
        resumeAt = try c.decodeIfPresent(Timestamp.self, forKey: .resumeAt)
        stepID = try c.decodeIfPresent(StepID.self, forKey: .stepID)
        // A thread this app can't read is left out, rather than losing the whole run.
        threads = (try? c.decodeIfPresent(Lossy<RunThread>.self, forKey: .threads))?.items ?? []
        trigger = try? c.decodeIfPresent(String.self, forKey: .trigger)
        event = try? c.decodeIfPresent(TriggerEvent.self, forKey: .event)
        startedAt = try? c.decodeIfPresent(Timestamp.self, forKey: .startedAt)
        fromStep = try? c.decodeIfPresent(StepID.self, forKey: .fromStep)
    }
}

/// Where one line of a run is: 0 outside a Run at once, 1 to 4 for its lines A to D.
public struct RunThread: Decodable, Hashable, Sendable {
    public var id: Int
    public var stepID: StepID
    /// `running`, `awaiting_approval` or `arrived` (waiting at its Wait for all); a string, so one
    /// a newer server adds still decodes.
    public var status: String
    public var resumeAt: Timestamp?

    enum CodingKeys: String, CodingKey {
        case id, status
        case stepID = "step_id"
        case resumeAt = "resume_at"
    }
}

/// One time a run went through a step.
public struct RunStep: Decodable, Hashable, Sendable {
    public var step: StepID
    /// The step's place in the list when it ran, from 1.
    public var number: Int
    public var startedAt: Timestamp
    public var finishedAt: Timestamp?
    public var outcome: StepOutcome
    /// The line of a Run at once that went through it (1 to 4); nil outside one.
    public var thread: Int?

    enum CodingKeys: String, CodingKey {
        case step, number, outcome, thread
        case startedAt = "started_at"
        case finishedAt = "finished_at"
    }
}

/// How a run's time on one step went.
public struct StepOutcome: Decodable, Hashable, Sendable {
    /// `running`, `waiting`, `done`, `approved`, `rejected`, `failed`, `stopped`; a string, so one
    /// a newer server adds still decodes.
    public var type: String
    /// What the person said when rejecting, if anything.
    public var note: String?
    /// Why the step failed.
    public var why: String?
}

/// How much of a provider's plan is used: one window each for the five hours and the week, as
/// the provider counts them.
public struct ProviderUsage: Decodable, Hashable, Sendable, Identifiable {
    /// The provider's id: "claude_code", "codex". A string, so one this app doesn't know still shows.
    public var kind: String
    /// The account it's on; nil: the provider's own sign-in.
    public var account: AccountID?
    public var windows: [UsageWindow]

    public var id: String { account.map { "\(kind)#\($0)" } ?? kind }

    public init(kind: String, account: AccountID? = nil, windows: [UsageWindow]) {
        self.kind = kind
        self.account = account
        self.windows = windows
    }
}

public struct UsageWindow: Decodable, Hashable, Sendable {
    /// "5-hour", "Weekly", "Weekly Opus".
    public var label: String
    /// 0 to 100.
    public var usedPercent: Double
    /// When the window starts again, if the provider says.
    public var resetsAt: Timestamp?

    enum CodingKeys: String, CodingKey {
        case label
        case usedPercent = "used_percent"
        case resetsAt = "resets_at"
    }

    public init(label: String, usedPercent: Double, resetsAt: Timestamp? = nil) {
        self.label = label
        self.usedPercent = usedPercent
        self.resetsAt = resetsAt
    }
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
