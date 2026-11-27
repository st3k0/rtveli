import Foundation
import Testing

@testable import RtveliKit

// The Marketplace, Help and the forms that change agents and channels.

/// The catalog Rtveli ships (`assets/catalog.json`), which the server serves at `/catalog.json`.
private func shippedCatalog() throws -> Data {
    let root = URL(filePath: #filePath).deletingLastPathComponent().appending(path: "../../../../assets/catalog.json")
    return try Data(contentsOf: root.standardized)
}

@Test func theShippedCatalogReads() throws {
    let catalog = try JSONDecoder().decode(Catalog.self, from: try shippedCatalog())
    let raw = try #require(try JSONSerialization.jsonObject(with: try shippedCatalog()) as? [String: [Any]])
    // Every listing reads: none was dropped as one this app doesn't understand.
    #expect(catalog.apps.count == raw["apps"]?.count && !catalog.apps.isEmpty)
    #expect(catalog.agents.count == raw["agents"]?.count && !catalog.agents.isEmpty)
    #expect(catalog.skills.count == raw["skills"]?.count && !catalog.skills.isEmpty)
    let git = try #require(catalog.apps.first { $0.id == "git" })
    #expect(git.mcp == McpServer(name: "git", source: "uvx mcp-server-git"))
    #expect(catalog.agents.allSatisfy { Avatar.shapeOrder.contains($0.look.shape) && Avatar.swatchOrder.contains($0.look.color) })
}

@Test func aCatalogSampleReadsAndAnOddListingIsLeftOut() throws {
    let json = """
        {"apps": [
          {"id": "sentry", "name": "Sentry", "about": "Read errors.", "publisher": "Sentry", "homepage": "https://sentry.io",
           "mcp": {"name": "sentry", "source": "https://mcp.sentry.dev/mcp"}, "needs": ["SENTRY_TOKEN"], "tags": ["errors"]},
          {"id": "broken", "name": "Broken"}
         ],
         "agents": [{"id": "fixer", "name": "Fixer", "about": "Fixes.", "instructions": "You fix bugs.",
                     "look": {"shape": "triangle", "color": "sky"}}],
         "skills": [{"id": "review", "name": "review", "description": "Review changes", "text": "Review them."}]}
        """
    let catalog = try JSONDecoder().decode(Catalog.self, from: Data(json.utf8))
    #expect(catalog.apps.map(\.id) == ["sentry"])
    #expect(catalog.apps[0].needs == ["SENTRY_TOKEN"] && catalog.apps[0].tags == ["errors"])
    #expect(catalog.agents == [CatalogAgent(id: "fixer", name: "Fixer", about: "Fixes.", instructions: "You fix bugs.", look: Look(shape: "triangle", color: "sky"))])
    #expect(catalog.skills == [CatalogSkill(id: "review", skill: SkillSpec(name: "review", description: "Review changes", text: "Review them."))])
}

@Test func anAgentsSettingsReadFromTheState() throws {
    let snapshot = try decode(Snapshot.self, "snapshot")
    let rusa = try #require(snapshot.agent(1)?.spec)
    #expect(rusa.name == "Rusa" && rusa.instructions == "You fix failing tests.\nKeep changes small.")
    #expect(rusa.providerKind == "claude_code" && rusa.providerModel == "claude-sonnet-4-5")
    #expect(rusa.folder == "/srv/rtveli/agents/Rusa")
    #expect(snapshot.agentsFolder != nil)
}

private func agent(_ id: AgentID, _ name: String, servers: [McpServer] = []) -> AgentState {
    let spec = AgentSpec(
        name: name, instructions: "You help.", provider: .object(["kind": "codex", "model": "gpt-5"]), folder: "/a/\(name)",
        fallback: .object(["kind": "gemini"]), effort: "high", isolated: true, mcpServers: servers, needsReview: true)
    return AgentState(id: id, name: name, spec: spec)
}

@Test func anAppIsAddedOnlyToAgentsWithoutIt() throws {
    let git = CatalogApp(
        id: "git", name: "Git", about: "", publisher: "", homepage: "", mcp: McpServer(name: "git", source: "uvx mcp-server-git"))
    let fetch = McpServer(name: "fetch", source: "uvx mcp-server-fetch")
    let snapshot = Snapshot(
        me: nil,
        agents: [agent(1, "Rusa", servers: [McpServer(name: "Git", source: "git-mcp")]), agent(2, "Dato", servers: [fetch]), agent(3, "Eka")])
    #expect(Market.agents(with: git, in: snapshot).map(\.id) == [1], "names match whatever their case")

    // Rusa has it already and agent 9 isn't there: one command adds it to the rest.
    #expect(Market.adding(git, to: [1, 2, 3, 9], in: snapshot) == .addApp(app: "git", agents: [2, 3]))
    #expect(
        Market.adding(git, to: [2], in: snapshot, secrets: ["GIT_TOKEN": "t"]) == .addApp(app: "git", agents: [2], secrets: ["GIT_TOKEN": "t"]))
    #expect(Market.adding(git, to: [1], in: snapshot) == nil, "nobody left to add it to")
}

@Test func anAppsMissingKeysAreThoseSetNowhere() {
    let github = CatalogApp(
        id: "github", name: "GitHub", about: "", publisher: "", homepage: "", mcp: McpServer(name: "github", source: "x"),
        needs: ["GITHUB_TOKEN", "GITHUB_HOST", "GITHUB_ORG"])
    var snapshot = Snapshot(me: nil)
    #expect(Market.missing(github, in: snapshot).isEmpty, "a member hears nothing about keys")
    snapshot.appSecrets = [AppSecrets(app: "github", vault: ["GITHUB_HOST"], environment: ["GITHUB_ORG"], missing: ["GITHUB_TOKEN"])]
    #expect(Market.missing(github, in: snapshot) == ["GITHUB_TOKEN"])
}

@Test func theSearchLooksAtNamesAboutsPublishersAndTags() {
    let catalog = Catalog(
        apps: [
            CatalogApp(id: "a", name: "Playwright", about: "Drive a browser.", publisher: "Microsoft", homepage: "", mcp: McpServer(name: "p", source: "x"), tags: ["testing"]),
            CatalogApp(id: "b", name: "Time", about: "Clocks.", publisher: "MCP", homepage: "", mcp: McpServer(name: "t", source: "x")),
        ],
        skills: [CatalogSkill(id: "r", skill: SkillSpec(name: "review", description: "Review changes", text: ""))])
    #expect(Market.apps(in: catalog, matching: "").count == 2)
    #expect(Market.apps(in: catalog, matching: " TEST ").map(\.id) == ["a"])
    #expect(Market.apps(in: catalog, matching: "microsoft").map(\.id) == ["a"])
    #expect(Market.skills(in: catalog, matching: "changes").map(\.id) == ["r"])
    #expect(Market.skills(in: catalog, matching: "deploy").isEmpty)
}

@Test func aReadyMadeAgentFillsTheNewAgentForm() {
    let fixer = CatalogAgent(id: "fixer", name: "Fixer", about: "", instructions: "You fix bugs.", look: Look(shape: "triangle", color: "sky"))
    var draft = AgentDraft(preset: fixer, look: Look(shape: "round", color: "red"), agentsFolder: "/srv/agents")
    #expect(draft.folder == "/srv/agents/Fixer" && draft.isolated)
    draft.setName("Mender")
    #expect(draft.folder == "/srv/agents/Mender", "the folder follows the name until one is typed")
    draft.setFolder("/work")
    draft.setName("Fixer")
    #expect(draft.folder == "/work")
    draft.model = "claude-opus-5-5"
    #expect(
        draft.command
            == .createAgent(
                spec: AgentSpec(
                    name: "Fixer", instructions: "You fix bugs.", provider: .object(["kind": "claude_code", "model": "claude-opus-5-5"]),
                    folder: "/work", look: Look(shape: "triangle", color: "sky"), isolated: true)))
}

@Test func editingAnAgentKeepsWhatTheFormDoesNotShow() throws {
    // A server's headers, which name secrets, go back as they came.
    let github = McpServer(
        name: "github", source: "https://api.githubcopilot.com/mcp/", headers: [McpHeader(name: "Authorization", value: "Bearer ${GITHUB_TOKEN}")])
    let state = agent(2, "Dato", servers: [McpServer(name: "fetch", source: "uvx mcp-server-fetch"), github])
    let spec = try #require(state.spec)
    var draft = AgentDraft(agent: 2, spec: spec, face: state.face)
    #expect(draft.kind == "codex" && draft.model == "gpt-5")
    draft.instructions = "You review."
    var wanted = spec
    wanted.instructions = "You review."
    wanted.provider = .object(["kind": "codex", "model": "gpt-5"])
    wanted.look = state.face
    #expect(draft.command == .updateAgent(agent: 2, spec: wanted))

    // A provider without effort drops it, and without a branch there's no review to need.
    draft.setKind("cursor")
    draft.isolated = false
    let changed = draft.spec
    #expect(changed.provider == .object(["kind": "cursor"]) && changed.effort == nil && !changed.needsReview)
    #expect(changed.fallback == spec.fallback && changed.mcpServers == spec.mcpServers)
}

@Test func savingAnAgentFromThePhoneKeepsItsAccessWhoMayAskItAndFieldsItDoesNotKnow() throws {
    // As a server sends it: the agent's own fields beside its state, one of them newer than this app.
    let json = """
        {"id": 3, "name": "Rusa", "instructions": "You fix.", "provider": {"kind": "codex"}, "folder": "/a/Rusa",
         "threads_at_once": 3, "compact_at": 80, "access": "full_access", "asked_by": "owners", "later": {"on": true},
         "role": "You fix.", "runs_on": "Codex", "status": "Idle", "direct_channel": 4, "face": {"shape": "gem", "color": "teal"},
         "paused": false, "thread_limit": 1, "threads_share_folder": true}
        """
    let state = try JSONDecoder().decode(AgentState.self, from: Data(json.utf8))
    let spec = try #require(state.spec)
    #expect(spec.access == "full_access" && spec.askedBy == "owners" && state.ownersOnly)
    var draft = AgentDraft(agent: 3, spec: spec, face: state.face)
    draft.instructions = "You fix tests."
    let sent = try #require(try JSONSerialization.jsonObject(with: JSONEncoder().encode(draft.spec)) as? [String: Any])
    #expect(sent["access"] as? String == "full_access" && sent["asked_by"] as? String == "owners")
    #expect((sent["later"] as? [String: Any])?["on"] as? Bool == true, "a field this app doesn't know goes back as it came")
    #expect(sent["role"] == nil && sent["status"] == nil && sent["id"] == nil, "the state's own fields aren't the agent's")
    draft.access = "workspace_only"
    draft.askedBy = "everyone"
    #expect(draft.spec.access == "workspace_only" && draft.spec.askedBy == "everyone")
    // From an older server: it asks first, and anyone may ask it.
    let older = try JSONDecoder().decode(AgentSpec.self, from: Data(#"{"name": "Eka", "instructions": "", "provider": {"kind": "codex"}, "folder": "/a"}"#.utf8))
    #expect(older.access == "ask_first" && older.askedBy == "everyone" && older.extra.isEmpty)
    // Codex already edits and runs sandboxed commands in its folder: its lines say so.
    #expect(AgentDraft.accessLine("ask_first", kind: "codex").hasPrefix("Codex edits in its folder"))
    #expect(AgentDraft.accessLine("workspace_only", kind: "codex").hasSuffix("(the same as Ask first for Codex)."))
    #expect(AgentDraft.accessLine("workspace_only", kind: "claude_code") == AgentDraft.accessLine("workspace_only"))
    #expect(AgentDraft(agent: 5, spec: AgentSpec(name: "Nino", instructions: "", provider: .object(["kind": "ollama"]), folder: "/a"), face: state.face).takesTools == false)
}

@Test func aMembersBoxSaysWhenItWouldAskAnAgentOnlyOwnersMayAsk() {
    let rusa = AgentState(
        id: 1, name: "Rusa", directChannel: 3,
        spec: AgentSpec(name: "Rusa", instructions: "", provider: .object(["kind": "codex"]), folder: "/a", askedBy: "owners"))
    let dato = AgentState(id: 2, name: "Dato", spec: AgentSpec(name: "Dato", instructions: "", provider: .object(["kind": "codex"]), folder: "/b"))
    let harvest = ChannelState(id: 1, kind: .group, name: "harvest", topic: "", members: [1, 2], lead: 2)
    let direct = ChannelState(id: 3, kind: .direct, name: "Rusa", topic: "", members: [1], lead: nil)
    var draft = WorkspaceStore.Draft()
    let member = Snapshot(me: Person(id: 2, name: "Lela", role: .member), agents: [rusa, dato], channels: [harvest, direct])
    #expect(member.ownersOnly(in: direct, draft: draft)?.id == 1, "its direct chat is shut, typed or not")
    #expect(member.ownersOnly(in: harvest, draft: draft) == nil, "the lead answers")
    draft.text = "@Rusa look"
    #expect(member.ownersOnly(in: harvest, draft: draft).map(ownersOnlyLine) == "Only owners may ask Rusa.")
    draft.text = "@all look"
    #expect(member.ownersOnly(in: harvest, draft: draft)?.id == 1)
    // A thread is with its one agent; its cards are the owners' to answer.
    #expect(member.ownersOnly(in: WorkspaceStore.ThreadTarget.new(channel: 1, parent: 9, agent: 1))?.id == 1)
    #expect(member.ownersOnly(in: WorkspaceStore.ThreadTarget.new(channel: 1, parent: 9, agent: 2)) == nil)
    #expect(member.ownersOnly(1) && !member.ownersOnly(2) && ownersAnswerLine("Rusa") == "Only owners may answer Rusa.")
    let owner = Snapshot(me: Person(id: 1, name: "Mirian", role: .owner), agents: [rusa, dato], channels: [harvest, direct])
    #expect(owner.ownersOnly(in: direct, draft: draft) == nil && owner.ownersOnly(in: harvest, draft: draft) == nil && !owner.ownersOnly(1))
}

@Test func theBrowserSwitchIsKeptAndSentOnlyForAgentPrograms() throws {
    var spec = try #require(agent(2, "Dato").spec)
    spec.browser = true
    var draft = AgentDraft(agent: 2, spec: spec, face: Look(shape: "gem", color: "teal"))
    #expect(draft.browser && draft.spec.browser, "saving from the phone keeps it on")
    draft.browser = false
    #expect(!draft.spec.browser)
    let api = AgentSpec(
        name: "Nino", instructions: "", provider: .object(["kind": "open_ai", "model": "gpt-5"]), folder: "/a/Nino", browser: true)
    #expect(!AgentDraft(agent: 4, spec: api, face: Look(shape: "round", color: "red")).spec.browser)
}

@Test func anAgentOnAnApiKeepsItsProviderUntilAnotherIsPicked() {
    let api: JSONValue = .object(["kind": "open_ai", "base_url": "https://api.example.com/v1", "model": "gpt-5"])
    let spec = AgentSpec(name: "Nino", instructions: "", provider: api, folder: "/a/Nino")
    var draft = AgentDraft(agent: 4, spec: spec, face: Look(shape: "round", color: "red"))
    #expect(draft.kinds.last == "open_ai" && !draft.picksModel)
    #expect(draft.spec.provider == api)
    draft.setKind("claude_code")
    #expect(draft.spec.provider == .object(["kind": "claude_code"]))
    draft.setKind("open_ai")
    #expect(draft.spec.provider == api)
}

@Test func takingTheLeadOutOfAChannelLeavesItWithoutOne() {
    let channel = ChannelState(id: 1, kind: .group, name: "launch", topic: "Ship", members: [1, 2], lead: 2)
    var draft = ChannelDraft(channel)
    draft.toggle(3)
    draft.toggle(2)
    draft.name = " launch-v2 "
    #expect(draft.command == .updateChannel(channel: 1, spec: ChannelSpec(name: "launch-v2", topic: "Ship", members: [1, 3], lead: nil)))
}

@Test func reportingAProblemSaysWhichRtveli() throws {
    let url = try #require(Help.issueURL(version: "0.4.0", system: "iOS 18.1"))
    #expect(url.absoluteString == "https://github.com/st3k0/rtveli/issues/new?body=Rtveli%200.4.0%20for%20iPhone%20on%20iOS%2018.1")
    #expect(Help.docsURL?.absoluteString == "https://github.com/st3k0/rtveli#readme")
}
