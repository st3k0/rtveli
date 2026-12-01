import RtveliKit
import SwiftUI

/// Something a sheet is shown for, new each time it's asked: a form's draft, a file.
struct Shown<Value>: Identifiable {
    let id = UUID()
    var value: Value
}

/// An agent's form: a new one (perhaps from the Marketplace's ready-made ones), or one to
/// change. The phone's form has what's needed to start one and what's most often changed; a
/// fallback, how hard it thinks and its MCP servers stay as they were.
struct AgentForm: View {
    @Environment(WorkspaceStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State var draft: AgentDraft
    @State private var saving = false
    @State private var error: String?

    var body: some View {
        NavigationStack {
            Form {
                if let error {
                    Section { Label(error, systemImage: "exclamationmark.triangle.fill").foregroundStyle(Theme.bad) }
                }
                Section {
                    LookPicker(look: $draft.look)
                }
                Section {
                    TextField(tr("Name"), text: Binding(get: { draft.name }, set: { draft.setName($0) }), prompt: Text(verbatim: "Ada"))
                        .textInputAutocapitalization(.words)
                        .autocorrectionDisabled()
                        .accessibilityIdentifier("agent-name")
                } footer: {
                    Text(tr("A short handle; mention it with @."))
                }
                Section(tr("Instructions")) {
                    TextField(tr("Instructions"), text: $draft.instructions, prompt: Text(tr("You fix failing tests.")), axis: .vertical)
                        .lineLimit(3...10)
                        .accessibilityIdentifier("agent-instructions")
                }
                Section {
                    Picker(tr("Provider"), selection: Binding(get: { draft.kind }, set: { draft.setKind($0) })) {
                        ForEach(draft.kinds, id: \.self) { Text(providerName($0)).tag($0) }
                    }
                    .accessibilityIdentifier("agent-provider")
                    if draft.picksModel { model }
                } footer: {
                    Text(tr("It runs on this server, on the plans signed in here."))
                }
                Section {
                    TextField(tr("Folder"), text: Binding(get: { draft.folder }, set: { draft.setFolder($0) }))
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .font(Theme.mono)
                        .accessibilityIdentifier("agent-folder")
                } header: {
                    Text(tr("Folder"))
                } footer: {
                    Text(tr("A full path on the server, where it works."))
                }
                Section {
                    Toggle(tr("Work on a branch of its own"), isOn: $draft.isolated)
                } footer: {
                    Text(tr("When the folder is in a git repository, the agent works on its own branch, in a copy of its own, so agents never touch each other's files. You merge its work when it's ready."))
                }
                Section {
                    Toggle(tr("Plan before acting"), isOn: $draft.planFirst)
                } footer: {
                    Text(tr("What people ask, it first answers with a plan, and changes nothing until someone approves it."))
                }
                access
                compacting
                if draft.picksModel {
                    Section {
                        Toggle(tr("Can use the browser"), isOn: $draft.browser)
                            .accessibilityIdentifier("agent-browser")
                        if draft.browser {
                            Toggle(tr("Use my Chrome through Browse"), isOn: $draft.browse)
                                .accessibilityIdentifier("agent-browse")
                        }
                    } footer: {
                        Text(draft.browse
                            ? tr("Instead of the browser beside the chat: your own Chrome, Edge, Brave or Arc, with your sign-ins, through Browse and its browser extension. Each step asks first until you allow it.")
                            : tr("It opens pages in the browser beside the chat, reads them, clicks and types, to check what it builds: you see it there. Pages on this computer open at once; another site asks you first."))
                    }
                }
            }
            .navigationTitle(draft.agent == nil ? tr("New agent") : trf("Edit {name}", ["name": draft.name]))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button(tr("Cancel")) { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button(draft.agent == nil ? tr("Create") : tr("Save")) { save() }
                        .disabled(saving || draft.name.trimmingCharacters(in: .whitespaces).isEmpty)
                        .accessibilityIdentifier("agent-save")
                }
            }
        }
    }

    /// What it may do without asking, and (on a server) who may ask it, as the desktop's editor.
    /// Chat-only providers take no tools, so there's nothing to allow.
    @ViewBuilder private var access: some View {
        Section {
            Picker(tr("What it may do"), selection: $draft.access) {
                Text(tr("Ask first")).tag("ask_first").accessibilityIdentifier("agent-access-ask")
                Text(tr("Workspace only")).tag("workspace_only").accessibilityIdentifier("agent-access-workspace")
                Text(tr("Full access")).tag("full_access").accessibilityIdentifier("agent-access-full")
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .disabled(!draft.takesTools)
            .accessibilityIdentifier("agent-access")
        } header: {
            Text(tr("What it may do"))
        } footer: {
            if draft.takesTools {
                VStack(alignment: .leading, spacing: 4) {
                    Text(AgentDraft.accessLine(draft.access, kind: draft.kind))
                        .foregroundStyle(draft.access == "full_access" ? Theme.warn : Theme.muted)
                    Text(tr("Planning and questions on the side stay read-only."))
                }
            } else {
                Text(tr("Chat-only models don't use tools."))
            }
        }
        if store.snapshot?.desktop != true {
            Section {
                Picker(tr("Who may ask it"), selection: $draft.askedBy) {
                    Text(tr("Everyone here")).tag("everyone").accessibilityIdentifier("agent-asked-by-everyone")
                    Text(tr("Owners only")).tag("owners").accessibilityIdentifier("agent-asked-by-owners")
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .accessibilityIdentifier("agent-asked-by")
            } header: {
                Text(tr("Who may ask it"))
            } footer: {
                Text(tr("Owners only: members can read its chats but not ask it anything, start its threads or run workflows with it. Do this for agents that hold secrets."))
            }
        }
    }

    /// When Rtveli compacts its context by itself: at a percent of its window, or never.
    private var compacting: some View {
        // A choice of two, as the desktop's editor: at a percent, stepped by 5 (stepping picks
        // it), or never by itself.
        Section {
            Picker(tr("Compact its context"), selection: $draft.compactNever) {
                Text(trf("When it's {n}% full", ["n": String(draft.compactPercent)])).tag(false)
                    .accessibilityIdentifier("agent-compact-at")
                Text(tr("Never by itself")).tag(true)
                    .accessibilityIdentifier("agent-compact-never")
            }
            .pickerStyle(.inline)
            .labelsHidden()
            HStack {
                Spacer()
                Button { draft.stepCompact(more: false) } label: { Image(systemName: "minus") }
                    .disabled(draft.compactPercent <= (AgentSpec.compactAtChoices.first ?? 10))
                    .accessibilityLabel(tr("Less full"))
                    .accessibilityIdentifier("agent-compact-at-less")
                Button { draft.stepCompact(more: true) } label: { Image(systemName: "plus") }
                    .disabled(draft.compactPercent >= (AgentSpec.compactAtChoices.last ?? 95))
                    .accessibilityLabel(tr("Fuller"))
                    .accessibilityIdentifier("agent-compact-at-more")
            }
            .buttonStyle(.bordered)
        } header: {
            Text(tr("Compact its context"))
        } footer: {
            Text(tr("Long conversations get slow and costly. Rtveli shortens the agent's context between turns, with the provider's own compact where it has one, or by having the agent write notes and start afresh."))
        }
        .accessibilityIdentifier("agent-compact")
    }

    /// The model: one of those the provider offered, or typed when it hasn't said.
    @ViewBuilder private var model: some View {
        let offered = store.snapshot?.models.first { $0.kind == draft.kind }?.models.filter { $0.id != "default" } ?? []
        if offered.isEmpty {
            TextField(tr("Model"), text: $draft.model, prompt: Text(tr("The provider's default")))
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .accessibilityIdentifier("agent-model")
        } else {
            Picker(tr("Model"), selection: $draft.model) {
                Text(tr("The provider's default")).tag("")
                ForEach(offered) { Text($0.name).tag($0.id) }
                if !draft.model.isEmpty, !offered.contains(where: { $0.id == draft.model }) {
                    Text(draft.model).tag(draft.model)
                }
            }
            .accessibilityIdentifier("agent-model")
        }
    }

    private func save() {
        saving = true
        Task {
            if await store.run(draft.command) != nil {
                dismiss()
            } else {
                error = store.banner
                store.dismissBanner()
            }
            saving = false
        }
    }
}

/// An agent's look: its face, then the colours and the shapes to choose from.
private struct LookPicker: View {
    @Binding var look: Look

    var body: some View {
        VStack(spacing: 14) {
            AgentFace(look: look, size: 64, blinksOnTap: true).accessibilityHidden(true)
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 6), count: 9), spacing: 8) {
                ForEach(Avatar.swatchOrder, id: \.self) { color in
                    Button { look.color = color } label: {
                        Circle().fill(Color(Avatar.color(swatch: color))).frame(width: 26, height: 26)
                            .overlay { if look.color == color { Circle().strokeBorder(Theme.ink, lineWidth: 2).padding(-4) } }
                    }
                    .buttonStyle(.borderless)
                    .accessibilityLabel(tr(color))
                    .accessibilityAddTraits(look.color == color ? .isSelected : [])
                }
            }
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 6), count: 6), spacing: 8) {
                ForEach(Avatar.shapeOrder, id: \.self) { shape in
                    Button { look.shape = shape } label: {
                        AgentFace(look: Look(shape: shape, color: look.color), size: 30)
                            .padding(5)
                            .background(look.shape == shape ? Theme.selected : .clear, in: RoundedRectangle(cornerRadius: Theme.rowRadius))
                    }
                    .buttonStyle(.borderless)
                    .accessibilityLabel(tr(shape))
                    .accessibilityAddTraits(look.shape == shape ? .isSelected : [])
                }
            }
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 6)
    }
}

/// A group channel's form: its name, topic, agents and lead.
struct ChannelForm: View {
    @Environment(WorkspaceStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State var draft: ChannelDraft
    @State private var saving = false
    @State private var error: String?

    var body: some View {
        let agents = store.snapshot?.agents ?? []
        NavigationStack {
            Form {
                if let error {
                    Section { Label(error, systemImage: "exclamationmark.triangle.fill").foregroundStyle(Theme.bad) }
                }
                Section {
                    TextField(tr("Name"), text: $draft.name, prompt: Text(verbatim: "launch"))
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .accessibilityIdentifier("channel-name")
                    TextField(tr("Topic"), text: $draft.topic, prompt: Text(tr("Ship v2 by Friday")), axis: .vertical)
                        .lineLimit(1...4)
                        .accessibilityIdentifier("channel-topic")
                }
                Section {
                    ForEach(agents) { agent in
                        Button { draft.toggle(agent.id) } label: {
                            HStack(spacing: 10) {
                                AgentFace(look: agent.face, size: 26)
                                Text(agent.name).foregroundStyle(Theme.ink)
                                Spacer(minLength: 4)
                                if draft.members.contains(agent.id) { Image(systemName: "checkmark").foregroundStyle(.tint) }
                            }
                        }
                        .accessibilityAddTraits(draft.members.contains(agent.id) ? .isSelected : [])
                        .accessibilityIdentifier("channel-member-\(agent.name)")
                    }
                } header: {
                    Text(tr("Agents"))
                } footer: {
                    Text(tr("Agents taken out stop working here; what they said stays."))
                }
                Section {
                    Picker(tr("Lead"), selection: $draft.lead) {
                        Text(tr("Nobody")).tag(AgentID?.none)
                        ForEach(agents.filter { draft.members.contains($0.id) }) { Text($0.name).tag(AgentID?.some($0.id)) }
                    }
                    .accessibilityIdentifier("channel-lead")
                } footer: {
                    Text(tr("Messages that mention nobody go to the lead, who splits bigger work into tasks for the others. It must be one of the agents above."))
                }
            }
            .navigationTitle(trf("Edit #{name}", ["name": draft.name]))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button(tr("Cancel")) { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button(tr("Save")) { save() }
                        .disabled(saving || draft.name.trimmingCharacters(in: .whitespaces).isEmpty)
                        .accessibilityIdentifier("channel-save")
                }
            }
        }
    }

    private func save() {
        saving = true
        Task {
            if await store.run(draft.command) != nil {
                dismiss()
            } else {
                error = store.banner
                store.dismissBanner()
            }
            saving = false
        }
    }
}

/// What can be done with an agent, held down in the list or among a channel's members: as the
/// desktop's right-click menu (`ui/context.rs`). Owners' items show only to owners.
struct AgentMenu: View {
    @Environment(WorkspaceStore.self) private var store
    let agent: AgentState
    /// The chat whose session "Compact its context" acts on; nil: the agent's own chat.
    var channel: ChannelID? = nil
    /// Its chat was opened: a sheet over the chats closes.
    var opened: () -> Void = {}
    let edit: (AgentDraft) -> Void

    var body: some View {
        let owner = store.snapshot?.isOwner == true
        if let direct = agent.directChannel {
            Button {
                store.open(direct)
                opened()
            } label: {
                Label(tr("Open chat"), systemImage: "bubble.left")
            }
        }
        // In the open chat if it's there, otherwise in its own.
        Button {
            store.openAside(agent.id)
            opened()
        } label: {
            Label(tr("Ask on the side…"), systemImage: "questionmark.bubble")
        }
        .accessibilityIdentifier("menu-aside")
        // Its direct chat is what's pinned, so the words say so.
        if let direct = agent.directChannel {
            let pinned = store.snapshot?.isPinned(direct) == true
            Button { Task { await store.pin(direct, !pinned) } } label: {
                Label(pinned ? tr("Unpin chat") : tr("Pin chat"), systemImage: pinned ? "pin.slash" : "pin")
            }
            .accessibilityIdentifier("menu-pin")
        }
        if owner {
            if let spec = agent.spec {
                Button { edit(AgentDraft(agent: agent.id, spec: spec, face: agent.face)) } label: {
                    Label(tr("Edit agent…"), systemImage: "pencil")
                }
            }
            Button {
                Task { await store.run(.pauseAgent(agent: agent.id, paused: !agent.paused)) }
            } label: {
                if agent.paused {
                    Label(tr("Resume"), systemImage: "play")
                } else {
                    Label(tr("Pause"), systemImage: "pause")
                }
            }
            if let chat = channel ?? agent.directChannel {
                // Held while it works or compacts, saying why in a few words, as the desktop's menu.
                let held = compactHeld(name: agent.name, session: store.snapshot?.channel(chat)?.sessions.first { $0.agent == agent.id }, briefly: true)
                Button {
                    Task { await store.run(.compactAgent(channel: chat, agent: agent.id)) }
                } label: {
                    Label(tr("Compact its context"), systemImage: "arrow.down.right.and.arrow.up.left")
                    if let held { Text(held) }
                }
                .disabled(held != nil)
                .accessibilityIdentifier("menu-compact")
            }
        }
    }
}

/// A file made to be shared.
struct ExportedFile: Identifiable {
    let url: URL
    var id: URL { url }
}

/// The system's share sheet, for a file the app made.
struct ShareSheet: UIViewControllerRepresentable {
    let items: [Any]

    func makeUIViewController(context: Context) -> UIActivityViewController {
        UIActivityViewController(activityItems: items, applicationActivities: nil)
    }

    func updateUIViewController(_ controller: UIActivityViewController, context: Context) {}
}
