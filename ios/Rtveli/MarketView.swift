import RtveliKit
import SwiftUI

/// The Marketplace: apps (MCP servers) to add to agents, ready-made agents to start from, and
/// skills to add, from the catalog Rtveli ships, as the other clients have it. Anyone can look;
/// only owners add.
struct MarketView: View {
    @Environment(WorkspaceStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State private var tab = Market.Tab.apps
    @State private var query = ""
    @State private var adding: CatalogApp?
    @State private var newAgent: Shown<AgentDraft>?

    var body: some View {
        NavigationStack {
            List {
                Section {
                    cards
                } header: {
                    VStack(alignment: .leading, spacing: 8) {
                        Picker(tr("Marketplace"), selection: $tab) {
                            Text(tr("Apps")).tag(Market.Tab.apps)
                            Text(tr("Agents")).tag(Market.Tab.agents)
                            Text(tr("Skills")).tag(Market.Tab.skills)
                        }
                        .pickerStyle(.segmented)
                        .accessibilityIdentifier("market-tab")
                        Text(intro).font(Theme.small).foregroundStyle(Theme.muted).textCase(nil)
                    }
                    .padding(.bottom, 6)
                }
            }
            .listStyle(.insetGrouped)
            .overlay { empty }
            .searchable(text: $query, prompt: tr("Search the Marketplace"))
            .task { await store.loadCatalog() }
            .navigationTitle(tr("Marketplace"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button(tr("Done")) { dismiss() } }
            }
            .sheet(item: $adding) { AddAppView(app: $0) }
            .sheet(item: $newAgent) { AgentForm(draft: $0.value) }
        }
    }

    private var intro: String {
        switch tab {
        case .apps: tr("Tools agents call through MCP. Add one to the agents that need it.")
        case .agents: tr("Ready-made agents. Start from one, then pick what it runs on.")
        case .skills: tr("Instructions any agent follows when a message starts with /name.")
        }
    }

    private var owner: Bool { store.snapshot?.isOwner == true }

    @ViewBuilder private var cards: some View {
        if let catalog = store.catalog, let snapshot = store.snapshot {
            switch tab {
            case .apps:
                ForEach(Market.apps(in: catalog, matching: query)) { app in appCard(app, snapshot) }
            case .agents:
                ForEach(Market.agents(in: catalog, matching: query)) { agent in agentCard(agent, snapshot) }
            case .skills:
                ForEach(Market.skills(in: catalog, matching: query)) { skill in skillCard(skill, snapshot) }
            }
        }
    }

    @ViewBuilder private var empty: some View {
        if let catalog = store.catalog {
            let found =
                switch tab {
                case .apps: Market.apps(in: catalog, matching: query).count
                case .agents: Market.agents(in: catalog, matching: query).count
                case .skills: Market.skills(in: catalog, matching: query).count
                }
            if found == 0 {
                ContentUnavailableView(tr("Nothing matches"), systemImage: "magnifyingglass", description: Text(tr("Try another word.")))
            }
        } else {
            ProgressView(tr("Loading…"))
        }
    }

    private func appCard(_ app: CatalogApp, _ snapshot: Snapshot) -> some View {
        let has = Market.agents(with: app, in: snapshot)
        let line = app.tags.isEmpty ? app.publisher : app.publisher + " · " + app.tags.joined(separator: ", ")
        return card(name: app.name, line: line, about: app.about) {
            Group {
                if let mark = AppMark.mark(for: app.id) {
                    AppMark(mark: mark, size: 20)
                } else {
                    Text(String(app.name.prefix(1)).uppercased())
                        .font(Theme.title).foregroundStyle(Theme.muted)
                }
            }
            .frame(width: 36, height: 36)
            .background(Theme.selected, in: RoundedRectangle(cornerRadius: Theme.rowRadius))
        } footer: {
            if !has.isEmpty {
                HStack(spacing: 4) {
                    Image(systemName: "checkmark")
                    Text(trf("Added to {agents}", ["agents": has.map(\.name).joined(separator: ", ")]))
                }
                .font(Theme.small).foregroundStyle(Theme.ok)
            }
            HStack(spacing: 12) {
                if owner, !snapshot.agents.isEmpty {
                    Button(tr("Add to agents…")) { adding = app }
                        .buttonStyle(.bordered).controlSize(.small)
                        .accessibilityIdentifier("market-install-\(app.id)")
                }
                Spacer(minLength: 0)
                if let homepage = URL(string: app.homepage) {
                    Link(destination: homepage) {
                        HStack(spacing: 4) {
                            Text(tr("Homepage"))
                            Image(systemName: "arrow.up.right")
                        }
                    }
                    .font(Theme.small)
                    .buttonStyle(.borderless)
                }
            }
        }
        .accessibilityIdentifier("market-app-\(app.id)")
    }

    private func agentCard(_ agent: CatalogAgent, _ snapshot: Snapshot) -> some View {
        card(name: agent.name, line: tr("Agent"), about: agent.about) {
            AgentFace(look: agent.look, size: 36)
        } footer: {
            if owner {
                Button(tr("Use")) {
                    let next = (snapshot.agents.map(\.id).max() ?? 0) + 1
                    newAgent = Shown(value: AgentDraft(preset: agent, look: Avatar.look(forID: next), agentsFolder: snapshot.agentsFolder))
                }
                .buttonStyle(.bordered).controlSize(.small)
                .accessibilityIdentifier("market-install-\(agent.id)")
            }
        }
        .accessibilityIdentifier("market-agent-\(agent.id)")
    }

    private func skillCard(_ skill: CatalogSkill, _ snapshot: Snapshot) -> some View {
        let added = Market.has(skill, in: snapshot)
        return card(name: "/" + skill.skill.name, line: tr("Skill"), about: skill.skill.description) {
            Text(verbatim: "/")
                .font(Theme.title).foregroundStyle(Theme.muted)
                .frame(width: 36, height: 36)
                .background(Theme.selected, in: RoundedRectangle(cornerRadius: Theme.rowRadius))
        } footer: {
            if owner {
                Button {
                    Task { await store.run(.createSkill(spec: skill.skill)) }
                } label: {
                    Label(added ? tr("Added") : tr("Add"), systemImage: added ? "checkmark" : "plus")
                }
                .buttonStyle(.bordered).controlSize(.small)
                .disabled(added)
                .accessibilityIdentifier("market-install-\(skill.id)")
            }
        }
        .accessibilityIdentifier("market-skill-\(skill.id)")
    }

    /// One listing: its face, name and a line under it, what it does, then what can be done with it.
    private func card<Face: View, Footer: View>(
        name: String, line: String, about: String, @ViewBuilder face: () -> Face, @ViewBuilder footer: () -> Footer
    ) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 12) {
                face().accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text(name).font(Theme.strong)
                    Text(line).font(Theme.small).foregroundStyle(Theme.muted).lineLimit(1)
                }
            }
            Text(about).font(Theme.text).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true)
            footer()
        }
        .padding(.vertical, 4)
        // The line between listings runs under the whole card, not from the last link in it.
        .alignmentGuide(.listRowSeparatorLeading) { _ in 0 }
    }
}

/// Choosing the agents an app is added to. Those that already call it are shown, but not chosen again.
private struct AddAppView: View {
    @Environment(WorkspaceStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    let app: CatalogApp
    @State private var picked: [AgentID] = []
    @State private var saving = false
    @State private var error: String?

    var body: some View {
        let snapshot = store.snapshot
        let has = Set(snapshot.map { Market.agents(with: app, in: $0).map(\.id) } ?? [])
        NavigationStack {
            List {
                if let error {
                    Section { Label(error, systemImage: "exclamationmark.triangle.fill").foregroundStyle(Theme.bad) }
                }
                Section {
                    ForEach(snapshot?.agents ?? []) { agent in
                        let already = has.contains(agent.id)
                        let on = already || picked.contains(agent.id)
                        Button {
                            if let at = picked.firstIndex(of: agent.id) { picked.remove(at: at) } else { picked.append(agent.id) }
                        } label: {
                            HStack(spacing: 10) {
                                AgentFace(look: agent.face, size: 26)
                                Text(agent.name).foregroundStyle(Theme.ink)
                                Spacer(minLength: 4)
                                if already {
                                    Text(tr("Added")).font(Theme.small).foregroundStyle(Theme.muted)
                                } else if on {
                                    Image(systemName: "checkmark").foregroundStyle(.tint)
                                }
                            }
                        }
                        .disabled(already)
                        .accessibilityAddTraits(on ? .isSelected : [])
                        .accessibilityIdentifier("market-agent-\(app.id)-\(agent.name)")
                    }
                } header: {
                    Text(tr("Agents"))
                }
                if !app.needs.isEmpty, let snapshot, let stand = snapshot.appSecrets(for: app.id) {
                    keys(stand, snapshot)
                }
            }
            .navigationTitle(app.name)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button(tr("Cancel")) { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button(tr("Add")) { add() }
                        .disabled(saving || picked.isEmpty)
                        .accessibilityIdentifier("market-add-\(app.id)")
                }
            }
        }
    }

    /// The keys the app reads: which are set, and which still need setting in Settings → Secrets.
    /// Only owners hear where keys stand; they're the ones who add apps.
    private func keys(_ stand: AppSecrets, _ snapshot: Snapshot) -> some View {
        let missing = app.needs.filter { !stand.isSet($0) || snapshot.secret(named: $0)?.unreadable == true }
        return Section {
            ForEach(app.needs, id: \.self) { name in
                let set = stand.isSet(name)
                let unreadable = snapshot.secret(named: name)?.unreadable == true
                HStack(spacing: 8) {
                    Image(systemName: set && !unreadable ? "checkmark" : "exclamationmark.circle")
                        .foregroundStyle(set && !unreadable ? Theme.ok : Theme.warn)
                    Text(name).font(Theme.mono).foregroundStyle(set && !unreadable ? Theme.muted : Theme.ink)
                    Spacer(minLength: 4)
                    if let hint = snapshot.secret(named: name)?.hint, !unreadable {
                        Text(hint).font(Theme.mono).foregroundStyle(Theme.muted)
                    }
                    Text(unreadable ? tr("Set it again") : set ? tr("Set") : tr("Not set yet"))
                        .font(Theme.small).foregroundStyle(set && !unreadable ? Theme.ok : Theme.warn)
                }
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("market-need-\(app.id)-\(name)")
            }
        } header: {
            Text(tr("Keys it needs"))
        } footer: {
            if !missing.isEmpty {
                Text(
                    trf(
                        "{app} needs {names} to start. Add them in Settings → Secrets.",
                        ["app": app.name, "names": missing.joined(separator: ", ")]))
            }
        }
    }

    private func add() {
        saving = true
        Task {
            if await store.addApp(app, to: picked) {
                dismiss()
            } else {
                error = store.banner
                store.dismissBanner()
            }
            saving = false
        }
    }
}
