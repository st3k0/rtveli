import RtveliKit
import SwiftUI

// The secrets vault on the phone: the list in Settings (owners), adding one and setting one
// again, and the card an agent's ask for one shows in the chat. A value lives only in the field
// it's typed in, until it's sent: then the field is emptied, and no value is ever shown again.
// Renaming a secret and changing who can use it are on the desktop app and the web client.

/// The one field a secret's value is typed in: masked, with an eye that shows it while typing.
/// It's masked again when the phone leaves the app or the field goes away.
struct SecretField: View {
    let placeholder: String
    @Binding var value: String
    let id: String
    var submit: () -> Void = {}
    @State private var shown = false
    @Environment(\.scenePhase) private var phase

    var body: some View {
        HStack(spacing: 8) {
            Group {
                if shown {
                    TextField(placeholder, text: $value)
                } else {
                    SecureField(placeholder, text: $value)
                }
            }
            .font(Theme.mono)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .privacySensitive()
            .onSubmit(submit)
            .accessibilityIdentifier(id)
            Button {
                shown.toggle()
            } label: {
                Image(systemName: shown ? "eye.slash" : "eye")
                    .frame(minWidth: 28, minHeight: 28)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.borderless)
            .foregroundStyle(Theme.muted)
            .accessibilityLabel(shown ? tr("Hide") : tr("Show"))
            .accessibilityIdentifier("\(id)-show")
        }
        .onChange(of: phase) { _, now in if now != .active { shown = false } }
        .onDisappear { shown = false }
    }
}

/// Settings → Secrets (owners): every secret by name, those needing setting again first. Tap one
/// to set its value again; swipe to delete it.
struct SecretsView: View {
    @Environment(WorkspaceStore.self) private var store
    @State private var editing: Shown<SecretEditor.Mode>?
    @State private var deleting: Secret?
    @State private var done: String?

    var body: some View {
        let snapshot = store.snapshot
        let secrets = Secrets.sorted(snapshot?.secrets ?? [])
        let unreadable = secrets.filter(\.unreadable).count
        List {
            Section {
                EmptyView()
            } footer: {
                VStack(alignment: .leading, spacing: 4) {
                    Text(tr("Keys and tokens your agents use. Rtveli keeps them encrypted on the server and never shows a value again after you save it."))
                    Text(tr("An agent gets the ones it may use, and so do its MCP servers, the next time it starts. Backups leave them out."))
                }
                .accessibilityIdentifier("secrets-intro")
            }
            if unreadable > 0 {
                Section {
                    Label(
                        trn(
                            unreadable, "{count} secret needs setting again. Agents that use it start without it.",
                            "{count} secrets need setting again. Agents that use them start without them.", ["count": String(unreadable)]),
                        systemImage: "exclamationmark.circle"
                    )
                    .font(Theme.text).foregroundStyle(Theme.warn)
                    .accessibilityIdentifier("secrets-unreadable")
                }
            }
            if !secrets.isEmpty, let snapshot {
                Section {
                    ForEach(secrets) { secret in row(secret, snapshot) }
                } header: {
                    Text(tr("Secrets"))
                } footer: {
                    if let done {
                        Text(done).foregroundStyle(Theme.ok).accessibilityIdentifier("secret-done")
                    }
                }
            }
        }
        .listStyle(.insetGrouped)
        .overlay {
            if secrets.isEmpty {
                ContentUnavailableView {
                    Label(tr("No secrets yet"), systemImage: "key")
                } description: {
                    Text(tr("Add the API keys and tokens your agents and apps need, instead of setting environment variables."))
                } actions: {
                    Button(tr("Add a secret")) { add() }.buttonStyle(.borderedProminent)
                }
                .accessibilityIdentifier("secrets-nothing")
            }
        }
        .navigationTitle(tr("Secrets"))
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Button { add() } label: { Image(systemName: "plus") }
                    .accessibilityLabel(tr("Add a secret"))
                    .accessibilityIdentifier("secret-new")
            }
        }
        .sheet(item: $editing) { shown in SecretEditor(mode: shown.value) { done = $0 } }
        .confirmationDialog(
            trf("Delete {name}?", ["name": deleting?.name ?? ""]),
            isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }),
            titleVisibility: .visible, presenting: deleting
        ) { secret in
            Button(tr("Delete"), role: .destructive) {
                done = nil
                Task { await store.run(.deleteSecret(secret: secret.id)) }
            }
            .accessibilityIdentifier("secret-delete-\(secret.name)")
        } message: { _ in
            Text(tr("Agents lose it from their next start."))
        }
    }

    private func add() {
        done = nil
        editing = Shown(value: .add)
    }

    private func row(_ secret: Secret, _ snapshot: Snapshot) -> some View {
        Button {
            done = nil
            editing = Shown(value: .replace(secret))
        } label: {
            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 3) {
                    Text(secret.name).font(Theme.mono).foregroundStyle(Theme.ink).lineLimit(1).truncationMode(.middle)
                    if secret.unreadable {
                        Label(tr("Its value can't be read here. Set it again."), systemImage: "exclamationmark.circle")
                            .font(Theme.small).foregroundStyle(Theme.warn)
                    } else {
                        let scope = Secrets.scope(secret.scope, in: snapshot)
                        Text(Secrets.meta(secret, in: snapshot))
                            .font(Theme.small).foregroundStyle(scope.nobody ? Theme.warn : Theme.muted).lineLimit(2)
                    }
                }
                Spacer(minLength: 4)
                if secret.unreadable {
                    Text(tr("Set it again")).font(Theme.small).foregroundStyle(.tint)
                }
            }
        }
        .swipeActions {
            Button { deleting = secret } label: { Label(tr("Delete"), systemImage: "trash") }
                .tint(Theme.bad)
        }
        .accessibilityIdentifier("secret-\(secret.name)")
    }
}

/// Adding a secret (its name, value and who can use it), or setting one's value again.
struct SecretEditor: View {
    enum Mode {
        case add
        case replace(Secret)
    }

    @Environment(WorkspaceStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    let mode: Mode
    var saved: (String) -> Void
    @State private var name = ""
    @State private var value = ""
    @State private var every = true
    @State private var picked: Set<AgentID> = []
    @State private var saving = false
    @State private var error: String?

    private var replacing: Secret? {
        if case .replace(let secret) = mode { secret } else { nil }
    }

    private var kept: String { replacing?.name ?? Secret.normalize(name) }
    private var problem: Secret.NameProblem? {
        replacing == nil ? Secret.problem(with: kept, taken: store.snapshot?.secrets.map(\.name) ?? []) : nil
    }
    private var canSave: Bool {
        guard !saving, !value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return false }
        if replacing != nil { return true }
        return !name.trimmingCharacters(in: .whitespaces).isEmpty && (every || !picked.isEmpty)
    }

    var body: some View {
        let agents = store.snapshot?.agents ?? []
        NavigationStack {
            Form {
                if let error {
                    Section {
                        Label(error, systemImage: "exclamationmark.triangle.fill").foregroundStyle(Theme.bad)
                            .accessibilityIdentifier("secret-error")
                    }
                }
                if let replacing {
                    Section {
                        LabeledContent(tr("Name")) { Text(replacing.name).font(Theme.mono) }
                    }
                } else {
                    Section {
                        TextField(tr("Name"), text: $name, prompt: Text(verbatim: "OPENAI_API_KEY"))
                            .font(Theme.mono)
                            .textInputAutocapitalization(.characters)
                            .autocorrectionDisabled()
                            .accessibilityIdentifier("secret-name")
                    } header: {
                        Text(tr("Name"))
                    } footer: {
                        nameHelp
                    }
                }
                Section {
                    SecretField(placeholder: placeholder, value: $value, id: "secret-value") { if canSave { save() } }
                } header: {
                    Text(tr("Value"))
                } footer: {
                    Text(
                        replacing == nil
                            ? tr("Shown only while you type. After you save, Rtveli shows its last four characters.")
                            : tr("Type a new value to replace it."))
                }
                if replacing == nil {
                    Section {
                        Picker(tr("Who can use it"), selection: $every) {
                            Text(tr("Every agent")).tag(true)
                            Text(tr("Chosen agents")).tag(false)
                        }
                        .pickerStyle(.segmented)
                        .disabled(agents.isEmpty)
                        .accessibilityIdentifier("secret-scope")
                        if !every {
                            ForEach(agents) { agent in
                                let on = picked.contains(agent.id)
                                Button {
                                    if on { picked.remove(agent.id) } else { picked.insert(agent.id) }
                                } label: {
                                    HStack(spacing: 10) {
                                        AgentFace(look: agent.face, size: 24)
                                        Text(agent.name).foregroundStyle(Theme.ink)
                                        Spacer(minLength: 4)
                                        if on { Image(systemName: "checkmark").foregroundStyle(.tint) }
                                    }
                                }
                                .accessibilityAddTraits(on ? .isSelected : [])
                                .accessibilityIdentifier("secret-agent-\(agent.id)")
                            }
                        }
                    } header: {
                        Text(tr("Who can use it"))
                    } footer: {
                        if agents.isEmpty {
                            Text(tr("Make an agent first."))
                        } else if every {
                            Text(tr("Including agents you make later."))
                        } else if picked.isEmpty {
                            Text(tr("Pick at least one agent.")).foregroundStyle(Theme.warn)
                        }
                    }
                }
            }
            .navigationTitle(replacing.map { trf("Edit {name}", ["name": $0.name]) } ?? tr("Add a secret"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(tr("Cancel")) {
                        value = ""
                        dismiss()
                    }
                    .accessibilityIdentifier("secret-cancel")
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(saving ? tr("Saving…") : replacing == nil ? tr("Add") : tr("Save")) { save() }
                        .disabled(!canSave)
                        .accessibilityIdentifier("secret-save")
                }
            }
        }
        .interactiveDismissDisabled(!value.isEmpty)
    }

    private var placeholder: String {
        guard let replacing else { return tr("Paste the key or token") }
        return replacing.unreadable ? tr("Paste it again") : tr("Paste the new value")
    }

    @ViewBuilder private var nameHelp: some View {
        let typed = name.trimmingCharacters(in: .whitespaces)
        if !typed.isEmpty, let problem {
            Text(Secrets.words(for: problem, name: kept)).foregroundStyle(Theme.bad).accessibilityIdentifier("secret-name-error")
        } else if !typed.isEmpty, typed != kept {
            Text(trf("Saved as {name}.", ["name": kept]))
        } else {
            Text(tr("What programs ask for, in capitals: OPENAI_API_KEY."))
        }
    }

    private func save() {
        let name = kept
        if let problem {
            error = Secrets.words(for: problem, name: name)
            return
        }
        let typed = value.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !typed.isEmpty else { return }
        let scope: SecretScope = replacing?.scope ?? (every ? .all : .agents(picked.sorted()))
        // Out of the field as soon as it's on its way: a refusal asks for it again.
        value = ""
        saving = true
        error = nil
        Task {
            if await store.run(.setSecret(name: name, value: typed, scope: scope)) != nil {
                saved(trf("{name} is saved. Agents get it the next time they start.", ["name": name]))
                dismiss()
            } else {
                error = store.banner
                store.dismissBanner()
            }
            saving = false
        }
    }
}

/// An agent asking an owner for a secret: set it (or replace the one by that name), or say no.
/// Members see it without controls. Once answered, one line says what was done, never the value.
struct SecretAskCard: View {
    @Environment(WorkspaceStore.self) private var store
    let message: Message
    let name: String
    let why: String
    let answer: SecretAnswer?
    @State private var value = ""
    @State private var replacing = false
    @State private var every = false

    private var agent: String {
        if case .agent(_, let name) = message.author { name } else { tr("An agent") }
    }

    var body: some View {
        let snapshot = store.snapshot
        if let answer {
            Label(Secrets.answered(answer, secret: name, agent: agent, me: snapshot?.me?.name), systemImage: "key")
                .font(Theme.small).foregroundStyle(.secondary)
                .accessibilityIdentifier("secret-ask-\(message.id)-answered")
        } else {
            Card(waiting: true) {
                heading.font(Theme.strong)
                MarkdownView(text: why, streaming: false).font(Theme.text)
                if snapshot?.isOwner == true {
                    controls(saved: snapshot?.secret(named: name), snapshot: snapshot)
                } else {
                    Text(tr("Waiting for an owner.")).font(Theme.small).foregroundStyle(.secondary)
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("secret-ask-\(message.id)")
        }
    }

    /// "Rusa asks for GITHUB_TOKEN", the name set apart in mono.
    private var heading: Text {
        let words = tr("{agent} asks for {secret}").replacingOccurrences(of: "{agent}", with: agent)
        let parts = words.components(separatedBy: "{secret}")
        guard parts.count == 2 else { return Text(words) }
        return Text(parts[0]) + Text(name).font(Theme.mono) + Text(parts[1])
    }

    @ViewBuilder private func controls(saved: Secret?, snapshot: Snapshot?) -> some View {
        let readable = saved.map { !$0.unreadable } ?? false
        let id = "need-secret-\(message.id)"
        if readable, !replacing, let saved {
            // Keeping it for an agent outside its scope widens who has it: the button says so,
            // and isn't the prominent one.
            let left = message.author.agentID.map { !saved.scope.allows($0) } ?? false
            Text(trf("{secret} is already set ({hint}).", ["secret": name, "hint": saved.hint])).font(Theme.text)
            if let snapshot, left {
                Text(trf("It's kept for {names}. Keep lets {agent} use it too.", ["names": Secrets.scope(saved.scope, in: snapshot).words, "agent": agent]))
                    .font(Theme.small).foregroundStyle(.secondary)
            }
            FlowButtons {
                Group {
                    if left {
                        Button(trf("Keep, and let {agent} use it", ["agent": agent])) { send(.keep) }.buttonStyle(.bordered)
                    } else {
                        Button(tr("Keep")) { send(.keep) }.buttonStyle(.borderedProminent)
                    }
                }
                .accessibilityIdentifier("\(id)-keep")
                Button(tr("Replace")) { replacing = true }.buttonStyle(.bordered)
                    .accessibilityIdentifier("\(id)-replace")
                Button(tr("No")) { send(.no) }.buttonStyle(.borderless)
                    .accessibilityIdentifier("\(id)-no")
            }
            .controlSize(.small)
        } else {
            if saved?.unreadable == true {
                Text(tr("Its saved value can't be read here. Paste it again.")).font(Theme.small).foregroundStyle(Theme.warn)
            }
            SecretField(placeholder: trf("Paste {secret}", ["secret": name]), value: $value, id: "\(id)-value") { set(saved) }
                .padding(.horizontal, 10).padding(.vertical, 4)
                .boxed()
            // A new value for one by that name reaches everyone in its scope, and the agent that asked.
            if let saved, let snapshot {
                Text(saved.scope == .all ? tr("Every agent gets the new value.")
                    : trf("Agents in its scope ({names}) get the new value too.", ["names": Secrets.scope(saved.scope, in: snapshot).words]))
                    .font(Theme.small).foregroundStyle(.secondary)
            }
            if saved == nil {
                Text(trf("Saved encrypted on the server, for {agent} only. {agent} gets it the next time it starts.", ["agent": agent]))
                    .font(Theme.small).foregroundStyle(.secondary)
                Toggle(tr("Let every agent use it"), isOn: $every)
                    .font(Theme.small)
                    .accessibilityIdentifier("\(id)-every")
            }
            FlowButtons {
                Button(tr("Set")) { set(saved) }.buttonStyle(.borderedProminent)
                    .disabled(value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    .accessibilityIdentifier("\(id)-set")
                if replacing {
                    Button(tr("Cancel")) {
                        value = ""
                        replacing = false
                    }
                    .buttonStyle(.borderless)
                }
                Button(tr("No")) { send(.no) }.buttonStyle(.borderless)
                    .accessibilityIdentifier("\(id)-no")
            }
            .controlSize(.small)
        }
    }

    private func set(_ saved: Secret?) {
        let typed = value.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !typed.isEmpty else { return }
        // One by that name is replaced only when asked: choosing Replace, or one that can't be read.
        send(.set(value: typed, every: saved == nil && every, replace: saved != nil))
    }

    private func send(_ answer: SecretReply) {
        value = ""
        replacing = false
        every = false
        Task { await store.run(.answerSecretAsk(channel: message.channel, message: message.id, answer: answer)) }
    }
}
