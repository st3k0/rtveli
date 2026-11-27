import Foundation

// The secrets vault, as `crates/rtveli-model/src/secret.rs` writes it: API keys and tokens kept
// by name and given to agents as environment variables. A value only ever goes to the server,
// in a command; nothing the server sends holds one.

public typealias SecretID = Int64

/// Which agents get a secret: every agent (those made later too), or only these.
public enum SecretScope: Codable, Hashable, Sendable {
    case all
    case agents([AgentID])

    enum CodingKeys: String, CodingKey { case kind, agents }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        switch try c.decode(String.self, forKey: .kind) {
        case "agents": self = .agents(try c.decodeIfPresent([AgentID].self, forKey: .agents) ?? [])
        default: self = .all
        }
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .all: try c.encode("all", forKey: .kind)
        case .agents(let agents):
            try c.encode("agents", forKey: .kind)
            try c.encode(agents, forKey: .agents)
        }
    }

    public func allows(_ agent: AgentID) -> Bool {
        switch self {
        case .all: true
        case .agents(let agents): agents.contains(agent)
        }
    }
}

/// A secret as clients see it: everything but its value. Owners only; members get none.
public struct Secret: Decodable, Hashable, Sendable, Identifiable {
    public var id: SecretID
    /// As an environment variable: `OPENAI_API_KEY`.
    public var name: String
    public var scope: SecretScope
    /// "••••" and the value's last four characters, or just "••••" for a short value.
    public var hint: String
    /// Who set its value, as named then.
    public var setBy: String
    public var updatedAt: Timestamp
    /// Its value can't be read where agents run (it came from a backup, or another computer's
    /// vault): it reaches no agent until it's set again.
    public var unreadable: Bool
    /// Agents running now that get its latest change only the next time they start.
    public var nextStart: [AgentID]

    enum CodingKeys: String, CodingKey {
        case id, name, scope, hint, unreadable
        case setBy = "set_by"
        case updatedAt = "updated_at"
        case nextStart = "next_start"
    }

    public init(
        id: SecretID, name: String, scope: SecretScope, hint: String, setBy: String, updatedAt: Timestamp,
        unreadable: Bool = false, nextStart: [AgentID] = []
    ) {
        self.id = id
        self.name = name
        self.scope = scope
        self.hint = hint
        self.setBy = setBy
        self.updatedAt = updatedAt
        self.unreadable = unreadable
        self.nextStart = nextStart
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(SecretID.self, forKey: .id)
        name = try c.decode(String.self, forKey: .name)
        scope = (try? c.decode(SecretScope.self, forKey: .scope)) ?? .all
        hint = try c.decodeIfPresent(String.self, forKey: .hint) ?? Secret.dots
        setBy = try c.decodeIfPresent(String.self, forKey: .setBy) ?? ""
        updatedAt = try c.decodeIfPresent(Timestamp.self, forKey: .updatedAt) ?? 0
        unreadable = try c.decodeIfPresent(Bool.self, forKey: .unreadable) ?? false
        nextStart = (try? c.decodeIfPresent([AgentID].self, forKey: .nextStart)) ?? []
    }

    /// What a hint shows in place of the value.
    public static let dots = "••••"
    /// Names the system or Rtveli sets for programs, which a secret mustn't replace.
    public static let reserved: Set<String> = ["PATH", "HOME", "USER", "SHELL"]
    public static let maxName = 64

    /// A name as the core keeps it: trimmed, spaces and dashes as `_`, upper-case.
    public static func normalize(_ name: String) -> String {
        String(name.trimmingCharacters(in: .whitespacesAndNewlines).map { $0 == " " || $0 == "-" ? "_" : Character($0.uppercased()) })
    }

    /// What's wrong with a name as kept, in the core's words (they're translated where shown);
    /// nil when it's fine. `taken` are the names already in the vault.
    public static func problem(with name: String, taken: [String] = []) -> NameProblem? {
        let isUpper: (Character) -> Bool = { $0.isASCII && $0.isUppercase }
        let isDigit: (Character) -> Bool = { $0.isASCII && $0.isNumber }
        guard let first = name.first, isUpper(first) || first == "_",
            name.allSatisfy({ isUpper($0) || isDigit($0) || $0 == "_" }), name.utf8.count <= maxName
        else { return .badName }
        if reserved.contains(name) || name.hasPrefix("RTVELI_") { return .reserved }
        if taken.contains(name) { return .taken }
        return nil
    }

    public enum NameProblem: Equatable, Sendable {
        case badName, reserved, taken
    }
}

/// Where a Marketplace app's variables stand: in the vault, set where Rtveli runs, or missing.
/// Owners only.
public struct AppSecrets: Decodable, Hashable, Sendable {
    /// The app's id in the catalog.
    public var app: String
    public var vault: [String]
    public var environment: [String]
    public var missing: [String]

    enum CodingKeys: String, CodingKey { case app, vault, environment, missing }

    public init(app: String, vault: [String] = [], environment: [String] = [], missing: [String] = []) {
        self.app = app
        self.vault = vault
        self.environment = environment
        self.missing = missing
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        app = try c.decode(String.self, forKey: .app)
        vault = try c.decodeIfPresent([String].self, forKey: .vault) ?? []
        environment = try c.decodeIfPresent([String].self, forKey: .environment) ?? []
        missing = try c.decodeIfPresent([String].self, forKey: .missing) ?? []
    }

    /// Whether `name` is set, in the vault or where Rtveli runs.
    public func isSet(_ name: String) -> Bool { vault.contains(name) || environment.contains(name) }
}

/// An owner's answer to an agent's ask for a secret: set (the value went to the vault, never
/// here), kept (the agent uses the one already there; `set` too), or declined.
public struct SecretAnswer: Decodable, Hashable, Sendable {
    /// The agent has it now: set, or kept.
    public var set: Bool
    public var kept: Bool
    /// Who answered, as named then.
    public var by: String

    enum CodingKeys: String, CodingKey { case set, kept, by }

    public init(set: Bool, kept: Bool = false, by: String) {
        self.set = set
        self.kept = kept
        self.by = by
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        set = try c.decodeIfPresent(Bool.self, forKey: .set) ?? false
        kept = try c.decodeIfPresent(Bool.self, forKey: .kept) ?? false
        by = try c.decodeIfPresent(String.self, forKey: .by) ?? ""
    }
}

/// An agent waiting for an owner to set a secret it asked for: the needs of kind `secret`.
/// Other kinds of need don't decode as one.
public struct SecretAsk: Decodable, Hashable, Sendable {
    public var channel: ChannelID
    public var agent: AgentID
    /// The ask's message, which the answer names.
    public var message: MessageID
    public var name: String
    public var why: String
    /// One by that name is in the vault: setting it means replacing it.
    public var exists: Bool
    public var thread: ThreadID?

    enum CodingKeys: String, CodingKey { case kind, channel, agent, message, name, why, exists, thread }

    public init(
        channel: ChannelID, agent: AgentID, message: MessageID, name: String, why: String, exists: Bool = false,
        thread: ThreadID? = nil
    ) {
        self.channel = channel
        self.agent = agent
        self.message = message
        self.name = name
        self.why = why
        self.exists = exists
        self.thread = thread
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        guard try c.decode(String.self, forKey: .kind) == "secret" else {
            throw DecodingError.dataCorruptedError(forKey: .kind, in: c, debugDescription: "Not a secret ask")
        }
        channel = try c.decode(ChannelID.self, forKey: .channel)
        agent = try c.decode(AgentID.self, forKey: .agent)
        message = try c.decode(MessageID.self, forKey: .message)
        name = try c.decode(String.self, forKey: .name)
        why = try c.decodeIfPresent(String.self, forKey: .why) ?? ""
        exists = try c.decodeIfPresent(Bool.self, forKey: .exists) ?? false
        thread = try c.decodeIfPresent(ThreadID.self, forKey: .thread)
    }
}
