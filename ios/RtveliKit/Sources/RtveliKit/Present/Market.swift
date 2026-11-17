import Foundation

/// The Marketplace, as the web client's `renderMarket` and `addApp` have it: what a search
/// finds, which agents already call an app, and what to send to add one.
public enum Market {
    /// The Marketplace's three kinds of listing.
    public enum Tab: String, CaseIterable, Identifiable, Sendable {
        case apps, agents, skills

        public var id: String { rawValue }
    }

    /// Whether a listing is one the search asks for: any of its texts holds what's typed.
    public static func matches(_ query: String, _ texts: [String]) -> Bool {
        let query = query.trimmingCharacters(in: .whitespaces).lowercased()
        return query.isEmpty || texts.contains { $0.lowercased().contains(query) }
    }

    public static func apps(in catalog: Catalog, matching query: String) -> [CatalogApp] {
        catalog.apps.filter { matches(query, [$0.name, $0.about, $0.publisher, $0.tags.joined(separator: " ")]) }
    }

    public static func agents(in catalog: Catalog, matching query: String) -> [CatalogAgent] {
        catalog.agents.filter { matches(query, [$0.name, $0.about]) }
    }

    public static func skills(in catalog: Catalog, matching query: String) -> [CatalogSkill] {
        catalog.skills.filter { matches(query, [$0.skill.name, $0.skill.description]) }
    }

    /// The agents that already call an app's server, by its name, whatever its case.
    public static func agents(with app: CatalogApp, in snapshot: Snapshot) -> [AgentState] {
        let name = app.mcp.name.lowercased()
        return snapshot.agents.filter { agent in agent.spec?.mcpServers.contains { $0.name.lowercased() == name } ?? false }
    }

    /// What adds an app to the agents picked: each one's settings, sent whole with the app's
    /// server after its own. An agent that already calls it is skipped, so none gets it twice.
    public static func adding(_ app: CatalogApp, to picked: [AgentID], in snapshot: Snapshot) -> [Command] {
        let has = Set(agents(with: app, in: snapshot).map(\.id))
        return picked.compactMap { id in
            guard !has.contains(id), var spec = snapshot.agent(id)?.spec else { return nil }
            spec.mcpServers.append(app.mcp)
            return .updateAgent(agent: id, spec: spec)
        }
    }

    /// Whether the workspace already has a skill by this name.
    public static func has(_ skill: CatalogSkill, in snapshot: Snapshot) -> Bool {
        snapshot.skills.contains { $0.name == skill.skill.name }
    }
}
