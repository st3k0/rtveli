import Foundation

/// The agent form, as it's filled in: a new agent (perhaps from a ready-made one), or one to
/// change. What the phone's form doesn't show (a fallback, MCP servers, how hard it thinks) is
/// kept from the agent as it was, as the other clients would send it.
public struct AgentDraft: Equatable, Sendable {
    /// The providers that are programs: what the form offers, with a model to pick.
    public static let programs = ["claude_code", "codex", "gemini", "opencode", "cursor", "grok", "cline", "hermes"]
    /// Those that let you choose how hard they think (`ProviderKind::has_effort`).
    public static let withEffort: Set<String> = ["claude_code", "codex", "gemini", "grok"]

    public var name: String
    public var instructions: String
    public var kind: String
    /// Empty: the provider's default.
    public var model: String
    public var folder: String
    public var look: Look
    public var isolated: Bool
    public var planFirst: Bool
    /// It may use a web browser: the browser panel, or with `browse` the person's own.
    public var browser: Bool
    /// The person's own browser, through Browse, rather than the panel.
    public var browse: Bool
    /// How full its context gets before Rtveli compacts it, in percent, kept while `compactNever`
    /// is chosen so choosing the percent again finds it as it was.
    public var compactPercent: Int
    /// It doesn't compact by itself.
    public var compactNever: Bool
    /// The agent being changed, as it was; nil for a new one.
    public let agent: AgentID?
    private let base: AgentSpec?
    private let agentsFolder: String?
    /// Whether a folder was typed: until then, a new agent's follows its name.
    private var folderTyped: Bool

    /// A new agent, filled in from a ready-made one if there is one.
    public init(preset: CatalogAgent? = nil, look: Look, agentsFolder: String?) {
        name = preset?.name ?? ""
        instructions = preset?.instructions ?? ""
        kind = "claude_code"
        model = ""
        self.look = preset?.look ?? look
        isolated = true
        planFirst = false
        browser = false
        browse = false
        compactPercent = AgentSpec.compactAtDefault
        compactNever = false
        agent = nil
        base = nil
        self.agentsFolder = agentsFolder
        folderTyped = false
        folder = ""
        folder = followingName
    }

    /// An agent to change.
    public init(agent: AgentID, spec: AgentSpec, face: Look) {
        name = spec.name
        instructions = spec.instructions
        kind = spec.providerKind ?? "claude_code"
        model = spec.providerModel ?? ""
        folder = spec.folder
        look = spec.look ?? face
        isolated = spec.isolated
        planFirst = spec.planFirst
        browser = spec.browser
        browse = spec.browse
        compactPercent = Self.clampCompact(spec.compactAt ?? AgentSpec.compactAtDefault)
        compactNever = spec.compactAt == nil
        self.agent = agent
        base = spec
        agentsFolder = nil
        folderTyped = true
    }

    /// When it compacts by itself: the percent, or nil for never.
    public var compactAt: Int? {
        get { compactNever ? nil : compactPercent }
        set {
            compactNever = newValue == nil
            if let newValue { compactPercent = Self.clampCompact(newValue) }
        }
    }

    /// A step of 5% fuller or less full, as the desktop's stepper; stepping picks the percent.
    public mutating func stepCompact(more: Bool) {
        compactPercent = Self.clampCompact(compactPercent + (more ? 5 : -5))
        compactNever = false
    }

    private static func clampCompact(_ at: Int) -> Int {
        min(AgentSpec.compactAtChoices.last ?? 95, max(AgentSpec.compactAtChoices.first ?? 10, at))
    }

    /// The providers to choose from: the programs, and the one it runs on if it isn't one.
    public var kinds: [String] {
        guard let own = base?.providerKind, !Self.programs.contains(own) else { return Self.programs }
        return Self.programs + [own]
    }

    /// Whether the provider takes a model chosen here; one that isn't a program keeps its own.
    public var picksModel: Bool { Self.programs.contains(kind) }

    public mutating func setName(_ name: String) {
        self.name = name
        if !folderTyped { folder = followingName }
    }

    public mutating func setFolder(_ folder: String) {
        self.folder = folder
        folderTyped = true
    }

    /// Another provider: its own default model until one is picked.
    public mutating func setKind(_ kind: String) {
        guard kind != self.kind else { return }
        self.kind = kind
        model = kind == base?.providerKind ? base?.providerModel ?? "" : ""
    }

    private var followingName: String {
        let name = name.trimmingCharacters(in: .whitespaces)
        guard let agentsFolder, !name.isEmpty else { return "" }
        return agentsFolder + "/" + name
    }

    /// What to send.
    public var spec: AgentSpec {
        var spec = base ?? AgentSpec(name: "", instructions: "", provider: .null, folder: "")
        spec.name = name.trimmingCharacters(in: .whitespaces)
        spec.instructions = instructions
        spec.folder = folder.trimmingCharacters(in: .whitespaces)
        spec.look = look
        spec.isolated = isolated
        spec.planFirst = planFirst
        // Chat-only providers take no tools, so no browser.
        spec.browser = browser && Self.programs.contains(kind)
        spec.browse = browse && spec.browser
        spec.compactAt = compactAt
        // Reviews are for branches: without one there's nothing to review.
        spec.needsReview = isolated && spec.needsReview
        if picksModel {
            let model = model.trimmingCharacters(in: .whitespaces)
            var fields: [String: JSONValue] = ["kind": .string(kind)]
            if !model.isEmpty { fields["model"] = .string(model) }
            spec.provider = .object(fields)
        } else if let base, base.providerKind == kind {
            spec.provider = base.provider
        }
        if !Self.withEffort.contains(kind) { spec.effort = nil }
        return spec
    }

    /// The command that saves it.
    public var command: Command {
        if let agent { .updateAgent(agent: agent, spec: spec) } else { .createAgent(spec: spec) }
    }
}

/// The channel form, as it's filled in: a group channel to change.
public struct ChannelDraft: Equatable, Sendable {
    public let channel: ChannelID
    public var name: String
    public var topic: String
    /// In the order they were added.
    public private(set) var members: [AgentID]
    public var lead: AgentID?

    public init(_ channel: ChannelState) {
        self.channel = channel.id
        name = channel.name
        topic = channel.topic
        members = channel.members
        lead = channel.lead
    }

    /// Put an agent in, or take it out. The lead must be a member: taking it out leaves none.
    public mutating func toggle(_ agent: AgentID) {
        if let at = members.firstIndex(of: agent) {
            members.remove(at: at)
            if lead == agent { lead = nil }
        } else {
            members.append(agent)
        }
    }

    public var command: Command {
        .updateChannel(
            channel: channel,
            spec: ChannelSpec(name: name.trimmingCharacters(in: .whitespaces), topic: topic, members: members, lead: lead))
    }
}
