import Foundation

// What an agent, a channel and a skill are made of, as the core takes them in a command
// (`AgentSpec`, `ChannelSpec` and `SkillSpec` in `crates/rtveli-model`). Written as the core
// writes them: fields at their defaults are left out.

/// An agent's settings. Read from the state (an agent's own fields sit beside how it is now) and
/// sent back whole when it changes, so what the phone doesn't edit stays as it was.
public struct AgentSpec: Codable, Hashable, Sendable {
    public var name: String
    public var instructions: String
    /// What it runs on, as the server wrote it: `{"kind": "claude_code", "model": …}` and the
    /// like. Kept whole, since some kinds carry more than a model.
    public var provider: JSONValue
    public var folder: String
    /// Where it carries on when its provider's plan hits a limit.
    public var fallback: JSONValue?
    /// How hard it thinks (`low` … `max`); nil: the provider's default.
    public var effort: String?
    /// Its avatar; nil: one picked from its id.
    public var look: Look?
    /// Works on a branch of its own.
    public var isolated: Bool
    public var mcpServers: [McpServer]
    public var needsReview: Bool
    public var planFirst: Bool
    /// It may use a web browser: the desktop app's browser panel, or with `browse` the person's own.
    public var browser: Bool
    /// The person's own browser, through Browse, rather than the panel.
    public var browse: Bool
    /// How many threads it works on at the same time, 1 to 8; more wait their turn. Without a
    /// branch of its own its threads run one at a time anyway.
    public var threadsAtOnce: Int
    /// How full its context may get, as a percent of the context window (10 to 95), before
    /// Rtveli compacts it between turns; nil: never by itself.
    public var compactAt: Int?
    /// How much it may do without asking a person: `ask_first`, `workspace_only` or
    /// `full_access`. A string, so a choice this app doesn't know yet goes back as it came.
    public var access: String
    /// Who may ask it something on a server: `everyone` or `owners`.
    public var askedBy: String
    /// The fields this app doesn't know yet, sent back as they came, so saving from the phone
    /// never undoes what a newer client set.
    public var extra: [String: JSONValue]

    /// The access choices, in the forms' order (`Access::ALL`).
    public static let accessChoices = ["ask_first", "workspace_only", "full_access"]
    /// Who may ask an agent, in the forms' order (`AskedBy::ALL`).
    public static let askedByChoices = ["everyone", "owners"]

    /// How many threads an agent works on at once unless told otherwise.
    public static let threadsAtOnceDefault = 3
    /// How full an agent's context gets before it's compacted, unless told otherwise.
    public static let compactAtDefault = 80
    /// The percents compacting may be set to start at, in the forms' steps.
    public static let compactAtChoices = Array(stride(from: 10, through: 95, by: 5))

    enum CodingKeys: String, CodingKey {
        case name, instructions, provider, folder, fallback, effort, look, isolated
        case mcpServers = "mcp_servers"
        case needsReview = "needs_review"
        case planFirst = "plan_first"
        case browser, browse
        case threadsAtOnce = "threads_at_once"
        case compactAt = "compact_at"
        case access
        case askedBy = "asked_by"
    }

    /// Any field by its name, for those this app doesn't know.
    private struct AnyKey: CodingKey {
        var stringValue: String
        var intValue: Int? { nil }
        init(stringValue: String) { self.stringValue = stringValue }
        init?(intValue: Int) { nil }
    }

    /// What the state says beside an agent's own fields (`AgentState` in the core): not the
    /// agent's, so not kept in `extra`.
    private static let stateOnly: Set<String> = [
        "id", "role", "runs_on", "on_fallback", "status", "direct_channel", "face", "branch", "held", "paused",
        "thread_limit", "threads_share_folder", "compact_off", "edits_without_asking_in_folder",
    ]

    public init(
        name: String, instructions: String, provider: JSONValue, folder: String, fallback: JSONValue? = nil,
        effort: String? = nil, look: Look? = nil, isolated: Bool = false, mcpServers: [McpServer] = [],
        needsReview: Bool = false, planFirst: Bool = false, browser: Bool = false, browse: Bool = false,
        threadsAtOnce: Int = AgentSpec.threadsAtOnceDefault, compactAt: Int? = AgentSpec.compactAtDefault,
        access: String = "ask_first", askedBy: String = "everyone", extra: [String: JSONValue] = [:]
    ) {
        self.name = name
        self.instructions = instructions
        self.provider = provider
        self.folder = folder
        self.fallback = fallback
        self.effort = effort
        self.look = look
        self.isolated = isolated
        self.mcpServers = mcpServers
        self.needsReview = needsReview
        self.planFirst = planFirst
        self.browser = browser
        self.browse = browse
        self.threadsAtOnce = threadsAtOnce
        self.compactAt = compactAt
        self.access = access
        self.askedBy = askedBy
        self.extra = extra
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        name = try c.decode(String.self, forKey: .name)
        instructions = try c.decode(String.self, forKey: .instructions)
        provider = try c.decode(JSONValue.self, forKey: .provider)
        folder = try c.decode(String.self, forKey: .folder)
        fallback = try c.decodeIfPresent(JSONValue.self, forKey: .fallback).flatMap { $0 == .null ? nil : $0 }
        effort = try c.decodeIfPresent(String.self, forKey: .effort)
        look = try? c.decodeIfPresent(Look.self, forKey: .look)
        isolated = try c.decodeIfPresent(Bool.self, forKey: .isolated) ?? false
        mcpServers = try c.decodeIfPresent([McpServer].self, forKey: .mcpServers) ?? []
        needsReview = try c.decodeIfPresent(Bool.self, forKey: .needsReview) ?? false
        planFirst = try c.decodeIfPresent(Bool.self, forKey: .planFirst) ?? false
        browser = try c.decodeIfPresent(Bool.self, forKey: .browser) ?? false
        browse = try c.decodeIfPresent(Bool.self, forKey: .browse) ?? false
        threadsAtOnce = (try? c.decodeIfPresent(Int.self, forKey: .threadsAtOnce)) ?? AgentSpec.threadsAtOnceDefault
        // Absent means the default (an older server), and null never.
        compactAt = c.contains(.compactAt) ? (try? c.decodeIfPresent(Int.self, forKey: .compactAt)) ?? nil : AgentSpec.compactAtDefault
        // Absent from an older server: it asks first, and anyone may ask it, as the core reads it.
        access = (try? c.decodeIfPresent(String.self, forKey: .access)) ?? "ask_first"
        askedBy = (try? c.decodeIfPresent(String.self, forKey: .askedBy)) ?? "everyone"
        let all = try decoder.container(keyedBy: AnyKey.self)
        var extra: [String: JSONValue] = [:]
        for key in all.allKeys where CodingKeys(stringValue: key.stringValue) == nil && !Self.stateOnly.contains(key.stringValue) {
            extra[key.stringValue] = try? all.decode(JSONValue.self, forKey: key)
        }
        self.extra = extra
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(name, forKey: .name)
        try c.encode(instructions, forKey: .instructions)
        try c.encode(provider, forKey: .provider)
        try c.encode(folder, forKey: .folder)
        try c.encodeIfPresent(fallback, forKey: .fallback)
        try c.encodeIfPresent(effort, forKey: .effort)
        try c.encodeIfPresent(look, forKey: .look)
        try c.encode(isolated, forKey: .isolated)
        if !mcpServers.isEmpty { try c.encode(mcpServers, forKey: .mcpServers) }
        if needsReview { try c.encode(needsReview, forKey: .needsReview) }
        if planFirst { try c.encode(planFirst, forKey: .planFirst) }
        if browser { try c.encode(browser, forKey: .browser) }
        if browse { try c.encode(browse, forKey: .browse) }
        // The core always writes it.
        try c.encode(threadsAtOnce, forKey: .threadsAtOnce)
        // Written always, as the core does: null is never, where leaving it out would be the default.
        if let compactAt { try c.encode(compactAt, forKey: .compactAt) } else { try c.encodeNil(forKey: .compactAt) }
        try c.encode(access, forKey: .access)
        try c.encode(askedBy, forKey: .askedBy)
        var rest = encoder.container(keyedBy: AnyKey.self)
        for (name, value) in extra where CodingKeys(stringValue: name) == nil {
            try rest.encode(value, forKey: AnyKey(stringValue: name))
        }
    }

    /// The kind of provider it runs on (`claude_code`, `open_ai`…).
    public var providerKind: String? { provider["kind"]?.string }

    /// The model it was given, if any.
    public var providerModel: String? { provider["model"]?.string.flatMap { $0.isEmpty ? nil : $0 } }
}

/// An MCP server an agent connects to: a command it starts, or an address it reaches.
public struct McpServer: Codable, Hashable, Sendable {
    /// What its tools are prefixed with.
    public var name: String
    /// The command line, or the address.
    public var source: String
    /// HTTP headers sent to an address (`Authorization: Bearer ${GITHUB_TOKEN}`): values name
    /// secrets as `${NAME}`, filled in only where the agent starts. Kept as they are when an
    /// agent is edited here.
    public var headers: [McpHeader]

    enum CodingKeys: String, CodingKey { case name, source, headers }

    public init(name: String, source: String, headers: [McpHeader] = []) {
        self.name = name
        self.source = source
        self.headers = headers
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        name = try c.decode(String.self, forKey: .name)
        source = try c.decode(String.self, forKey: .source)
        headers = (try? c.decodeIfPresent([McpHeader].self, forKey: .headers)) ?? []
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(name, forKey: .name)
        try c.encode(source, forKey: .source)
        if !headers.isEmpty { try c.encode(headers, forKey: .headers) }
    }
}

/// A header for an MCP server at an address. Its value may name secrets as `${NAME}`.
public struct McpHeader: Codable, Hashable, Sendable {
    public var name: String
    public var value: String

    public init(name: String, value: String) {
        self.name = name
        self.value = value
    }
}

/// A group channel's settings.
public struct ChannelSpec: Encodable, Hashable, Sendable {
    public var name: String
    public var topic: String
    public var members: [AgentID]
    /// The member a message that mentions nobody goes to.
    public var lead: AgentID?

    public init(name: String, topic: String, members: [AgentID], lead: AgentID?) {
        self.name = name
        self.topic = topic
        self.members = members
        self.lead = lead
    }

    enum CodingKeys: String, CodingKey {
        case name, topic, members, lead
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(name, forKey: .name)
        try c.encode(topic, forKey: .topic)
        try c.encode(members, forKey: .members)
        try c.encodeIfPresent(lead, forKey: .lead)
    }
}

/// Instructions used by starting a message with `/name`.
public struct SkillSpec: Codable, Hashable, Sendable {
    /// What follows the slash.
    public var name: String
    public var description: String
    /// The instructions agents get.
    public var text: String

    public init(name: String, description: String, text: String) {
        self.name = name
        self.description = description
        self.text = text
    }
}
