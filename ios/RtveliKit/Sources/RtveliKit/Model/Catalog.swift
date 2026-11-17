import Foundation

/// The Marketplace's catalog: apps (MCP servers agents call), ready-made agents, and skills, as
/// the server serves it at `/catalog.json` (`crates/rtveli-model/src/catalog.rs`). A listing this
/// app can't read is left out rather than losing the rest.
public struct Catalog: Decodable, Equatable, Sendable {
    public var apps: [CatalogApp]
    public var agents: [CatalogAgent]
    public var skills: [CatalogSkill]

    enum CodingKeys: String, CodingKey {
        case apps, agents, skills
    }

    public init(apps: [CatalogApp] = [], agents: [CatalogAgent] = [], skills: [CatalogSkill] = []) {
        self.apps = apps
        self.agents = agents
        self.skills = skills
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        apps = try c.decodeIfPresent(Lossy<CatalogApp>.self, forKey: .apps)?.items ?? []
        agents = try c.decodeIfPresent(Lossy<CatalogAgent>.self, forKey: .agents)?.items ?? []
        skills = try c.decodeIfPresent(Lossy<CatalogSkill>.self, forKey: .skills)?.items ?? []
    }
}

/// An MCP server agents can call, added to the agents chosen.
public struct CatalogApp: Decodable, Hashable, Sendable, Identifiable {
    public var id: String
    public var name: String
    /// One line on what it lets agents do.
    public var about: String
    public var publisher: String
    public var homepage: String
    public var mcp: McpServer
    /// Environment variables to set where Rtveli runs, which the server reads.
    public var needs: [String]
    public var tags: [String]

    enum CodingKeys: String, CodingKey {
        case id, name, about, publisher, homepage, mcp, needs, tags
    }

    public init(
        id: String, name: String, about: String, publisher: String, homepage: String, mcp: McpServer,
        needs: [String] = [], tags: [String] = []
    ) {
        self.id = id
        self.name = name
        self.about = about
        self.publisher = publisher
        self.homepage = homepage
        self.mcp = mcp
        self.needs = needs
        self.tags = tags
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        name = try c.decode(String.self, forKey: .name)
        about = try c.decode(String.self, forKey: .about)
        publisher = try c.decode(String.self, forKey: .publisher)
        homepage = try c.decode(String.self, forKey: .homepage)
        mcp = try c.decode(McpServer.self, forKey: .mcp)
        needs = try c.decodeIfPresent([String].self, forKey: .needs) ?? []
        tags = try c.decodeIfPresent([String].self, forKey: .tags) ?? []
    }
}

/// A ready-made agent: its name, what it's for, its instructions and how it looks.
public struct CatalogAgent: Decodable, Hashable, Sendable, Identifiable {
    public var id: String
    public var name: String
    public var about: String
    public var instructions: String
    public var look: Look

    public init(id: String, name: String, about: String, instructions: String, look: Look) {
        self.id = id
        self.name = name
        self.about = about
        self.instructions = instructions
        self.look = look
    }
}

/// A skill to add to the workspace. Its fields sit beside its id, as the core flattens them.
public struct CatalogSkill: Decodable, Hashable, Sendable, Identifiable {
    public var id: String
    public var skill: SkillSpec

    enum CodingKeys: String, CodingKey {
        case id
    }

    public init(id: String, skill: SkillSpec) {
        self.id = id
        self.skill = skill
    }

    public init(from decoder: Decoder) throws {
        id = try decoder.container(keyedBy: CodingKeys.self).decode(String.self, forKey: .id)
        skill = try SkillSpec(from: decoder)
    }
}
