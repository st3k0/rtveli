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

    /// What adds an app to the agents picked, in one step: the core adds its server after each
    /// one's own, and keeps the keys typed for it (`secrets`) for those agents. An agent that
    /// already calls it, or isn't there, is left out, so none gets it twice; nil when none is left.
    public static func adding(
        _ app: CatalogApp, to picked: [AgentID], in snapshot: Snapshot, secrets: [String: String] = [:]
    ) -> Command? {
        let has = Set(agents(with: app, in: snapshot).map(\.id))
        let agents = picked.filter { !has.contains($0) && snapshot.agent($0) != nil }
        guard !agents.isEmpty else { return nil }
        return .addApp(app: app.id, agents: agents, secrets: secrets)
    }

    /// The variables an app reads that are set nowhere, as the server last said (owners only:
    /// a member hears nothing, so nothing is missing).
    public static func missing(_ app: CatalogApp, in snapshot: Snapshot) -> [String] {
        guard let stand = snapshot.appSecrets(for: app.id) else { return [] }
        return app.needs.filter { !stand.isSet($0) }
    }

    /// Whether the workspace already has a skill by this name.
    public static func has(_ skill: CatalogSkill, in snapshot: Snapshot) -> Bool {
        snapshot.skills.contains { $0.name == skill.skill.name }
    }
}
