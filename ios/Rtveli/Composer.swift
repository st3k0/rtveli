import PhotosUI
import RtveliKit
import SwiftUI
import UniformTypeIdentifiers

/// The box a message is written in: what it answers and the files on it above, suggestions
/// after an `@` (or a `/` that starts the message), and under it how it goes: a plan first, to
/// several agents at once, on another model, and where.
struct Composer: View {
    @Environment(WorkspaceStore.self) private var store
    let channel: ChannelState

    @State private var selection: TextSelection?
    /// The mention whose suggestions were let go.
    @State private var dismissed: String.Index?
    @State private var choosingPhotos = false
    @State private var photos: [PhotosPickerItem] = []
    @State private var choosingFiles = false
    @State private var dictator = Dictator()
    @FocusState private var typing: Bool

    private var draft: WorkspaceStore.Draft { store.drafts[channel.id] ?? .init() }

    private var text: Binding<String> {
        Binding(get: { store.drafts[channel.id]?.text ?? "" }, set: { store.drafts[channel.id, default: .init()].text = $0 })
    }

    /// Where the caret is, for the text field: only while it still points into the text. The box
    /// is cleared from outside when a message goes, and a selection left over from the words
    /// that were there would point past the end of the new ones (which iOS 18 doesn't forgive).
    private var caret: Binding<TextSelection?> {
        Binding(
            get: {
                guard let selection, case .selection(let range) = selection.indices else { return nil }
                let text = store.drafts[channel.id]?.text ?? ""
                return range.upperBound <= text.endIndex ? selection : nil
            },
            set: { selection = $0 })
    }

    /// The mention being typed where the caret is.
    private var query: MentionQuery? {
        let text = draft.text
        var caret = text.endIndex
        if case .selection(let range)? = selection?.indices, range.upperBound <= text.endIndex { caret = range.upperBound }
        guard let query = mentionQuery(in: text, caret: caret), query.range.lowerBound != dismissed else { return nil }
        return query
    }

    var body: some View {
        let draft = draft
        // For a member, an agent only owners may ask: its direct chat takes no words, and
        // elsewhere Send waits until the message goes to someone else.
        let locked = store.snapshot?.ownersOnly(in: channel, draft: draft)
        let shut = locked != nil && channel.kind == .direct
        let sendable = draft.canSend && store.uploading == 0 && locked == nil
        let query = query
        let offered = query.flatMap { query in
            store.snapshot.map { suggestions(for: query, in: channel, snapshot: $0, files: store.files[channel.id] ?? []) }
        } ?? []
        VStack(alignment: .leading, spacing: 6) {
            if let query, !offered.isEmpty {
                SuggestionList(offered: offered) { suggestion in
                    let (now, caret) = accept(suggestion, for: query, in: draft.text)
                    text.wrappedValue = now
                    selection = TextSelection(insertionPoint: caret)
                }
            }
            if let reply = draft.replyingTo {
                HStack(spacing: 6) {
                    Image(systemName: "arrowshape.turn.up.left").imageScale(.small)
                    (Text(trf("Replying to {name}", ["name": reply.author])).fontWeight(.semibold) + Text(verbatim: " ") + Text(reply.text))
                        .lineLimit(1)
                    Spacer(minLength: 4)
                    Button {
                        store.drafts[channel.id]?.replyingTo = nil
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                    }
                    .accessibilityLabel(tr("Don't reply"))
                }
                .font(Theme.small).foregroundStyle(.secondary)
            }
            if !draft.attachments.isEmpty || store.uploading > 0 {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 6) {
                        ForEach(draft.attachments) { attachment in
                            FileChip(attachment: attachment) {
                                store.drafts[channel.id]?.attachments.removeAll { $0.id == attachment.id }
                            }
                        }
                        if store.uploading > 0 { ProgressView().controlSize(.small) }
                    }
                }
            }
            if let several = draft.several {
                SeveralPicker(channel: channel, picked: several)
            }
            // The box: the words, then a bar with attaching, how it goes, Stop and Send, as the
            // desktop's and the web's.
            VStack(alignment: .leading, spacing: 8) {
                TextField(tr("Message"), text: text, selection: caret, prompt: locked.flatMap { shut ? Text(ownersOnlyLine($0)) : nil } ?? (dictator.state.isListening ? Text(tr("Listening…")) : nil), axis: .vertical)
                    .font(Theme.text)
                    .disabled(shut)
                    .lineLimit(1...6)
                    .focused($typing)
                    // With a keyboard attached, Return sends and Shift-Return breaks the line.
                    .onKeyPress(.return, phases: .down) { press in
                        guard !press.modifiers.contains(.shift) else { return .ignored }
                        // ⌘Return steers, ⌥Return asks on the side, as on the desktop.
                        if press.modifiers.contains(.command) {
                            steer()
                        } else if press.modifiers.contains(.option) {
                            askAside()
                        } else {
                            send()
                        }
                        return .handled
                    }
                    .accessibilityIdentifier("composer-text")
                HStack(spacing: 6) {
                    Menu {
                        Button { choosingPhotos = true } label: { Label(tr("Photo library"), systemImage: "photo.on.rectangle") }
                        Button { choosingFiles = true } label: { Label(tr("Choose files"), systemImage: "folder") }
                        if locked == nil, let one = askable, let name = store.snapshot?.agentName(one) {
                            Divider()
                            Button(action: askAside) {
                                Label {
                                    Text(tr("Ask on the side"))
                                    Text(trf("Ask {name} on the side: only you see the answer", ["name": name]))
                                } icon: {
                                    Image(systemName: "questionmark.bubble")
                                }
                            }
                            .accessibilityIdentifier("aside-send")
                        }
                    } label: {
                        Image(systemName: "paperclip").font(.system(size: 15)).foregroundStyle(Theme.muted).frame(width: 30, height: 30)
                    }
                    .accessibilityLabel(tr("Attach a file"))
                    .disabled(shut)
                    ComposerChips(channel: channel)
                    Spacer(minLength: 0)
                    if !channel.busySessions.isEmpty {
                        Button(tr("Stop")) { Task { await store.run(.cancel(channel: channel.id)) } }
                            .font(Theme.text).foregroundStyle(Theme.muted)
                            .buttonStyle(.borderless)
                            .accessibilityIdentifier("stop")
                    }
                    if let steering, let snapshot = store.snapshot {
                        // While the one agent it goes to works: add it to that work. Dimmed when
                        // it can't, and pressing it says why, as the desktop's help does.
                        let why = steering.why(snapshot)
                        let ready = why == nil && sendable
                        Button(action: steer) {
                            Label(tr("Steer"), systemImage: "arrow.turn.down.right")
                                .font(Theme.text).foregroundStyle(Theme.accentInk)
                                .opacity(ready ? 1 : 0.45)
                        }
                        .buttonStyle(.borderless)
                        .disabled(!sendable)
                        .accessibilityHint(why ?? trf("Add this to what {name} is doing now, without stopping it", ["name": snapshot.agentName(steering.agent)]))
                        .accessibilityIdentifier("steer-send")
                    }
                    if !shut {
                        DictateButton(dictator: dictator, box: text, caret: caret)
                            .accessibilityIdentifier("composer-dictate")
                    }
                    Button(action: send) {
                        Image(systemName: "arrow.up").font(.system(size: 14, weight: .semibold)).foregroundStyle(.white)
                            .frame(width: 30, height: 30)
                            .background(Theme.accentFill, in: Circle())
                            .opacity(sendable ? 1 : 0.45)
                    }
                    .disabled(!sendable)
                    // Held: the other ways to send it.
                    .contextMenu {
                        if steering != nil {
                            Button(action: steer) { Label(tr("Steer"), systemImage: "arrow.turn.down.right") }
                        }
                        if locked == nil, askable != nil {
                            Button(action: askAside) { Label(tr("Ask on the side"), systemImage: "questionmark.bubble") }
                        }
                    }
                    .accessibilityLabel(tr("Send"))
                    .accessibilityIdentifier("composer-send")
                }
            }
            .padding(.leading, 14).padding(.trailing, 8).padding(.top, 12).padding(.bottom, 8)
            .boxed(Theme.cardRadius)
            .contentShape(Rectangle())
            .onTapGesture { typing = true }
            DictationHint(dictator: dictator)
            // Who the message goes to, under the box where it has the whole width.
            if !note.isEmpty {
                Text(note).font(Theme.small).foregroundStyle(store.hint?.channel == channel.id ? Theme.warn : Theme.faint)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.horizontal, 4)
                    .accessibilityIdentifier("composer-note")
            }
        }
        .padding(.horizontal, 12).padding(.top, 8).padding(.bottom, 8)
        .photosPicker(isPresented: $choosingPhotos, selection: $photos, maxSelectionCount: 6, matching: .images)
        .onChange(of: photos) { _, chosen in
            guard !chosen.isEmpty else { return }
            photos = []
            Task { await attach(photos: chosen) }
        }
        .fileImporter(isPresented: $choosingFiles, allowedContentTypes: [.item], allowsMultipleSelection: true) { result in
            if case .success(let urls) = result { Task { await attach(files: urls) } }
        }
        // Words still being heard belong to the chat they were said in.
        .onChange(of: channel.id) { dictator.abort() }
        .onDisappear { dictator.abort() }
        .onChange(of: query?.range.lowerBound) { _, at in
            // A new `@`: the files it can name are asked for again, and its list may show.
            if at != nil, query?.isSkill == false { Task { await store.loadFiles(channel.id) } }
            if at == nil { dismissed = nil }
        }
    }

    /// Under the box: that nobody was mentioned, or where the message goes.
    private var note: String {
        if let hint = store.hint, hint.channel == channel.id { return hint.text }
        guard let snapshot = store.snapshot else { return "" }
        if let locked = snapshot.ownersOnly(in: channel, draft: draft) { return ownersOnlyLine(locked) }
        switch steering {
        case .step(let agent, let workflow):
            return trf("{name} is on a step of “{workflow}”, so this waits its turn.", ["name": snapshot.agentName(agent), "workflow": workflow])
        case .ready(let agent):
            return trf("{name} is working: Send puts this in the queue, Steer adds it to the work under way.", ["name": snapshot.agentName(agent)])
        case .off, nil:
            return snapshot.routeText(channel, replyingTo: draft.replyingTo)
        }
    }

    /// Whether what's written can steer: it goes to one agent, working here.
    private var steering: Steering? {
        store.snapshot?.steering(in: channel, draft: draft)
    }

    /// The one agent what's written goes to, to ask on the side.
    private var askable: AgentID? {
        guard draft.several == nil, let snapshot = store.snapshot else { return nil }
        return chipAgent(in: channel, text: draft.text, replyingTo: draft.replyingTo, snapshot: snapshot)
    }

    private func send() {
        guard draft.canSend, store.uploading == 0 else { return }
        selection = nil
        Task { await store.send(in: channel.id) }
    }

    private func steer() {
        guard draft.canSend, store.uploading == 0 else { return }
        selection = nil
        Task { await store.steer(in: channel.id) }
    }

    private func askAside() {
        selection = nil
        typing = false
        Task { await store.askAsideFromComposer(in: channel.id) }
    }

    /// Photos go as JPEG or PNG: HEIC, the phone's own format, isn't one agents' tools read.
    private func attach(photos: [PhotosPickerItem]) async {
        for (index, photo) in photos.enumerated() {
            guard let data = try? await photo.loadTransferable(type: Data.self) else { continue }
            let type = photo.supportedContentTypes.first
            let stamp = Int(Date.now.timeIntervalSince1970)
            if let type, type.conforms(to: .png) || type.conforms(to: .gif) || type.conforms(to: .jpeg) || type.conforms(to: .webP) {
                let ending = type.preferredFilenameExtension ?? "png"
                await store.attach(name: "photo-\(stamp)-\(index + 1).\(ending)", data: data, to: channel.id)
            } else if let jpeg = UIImage(data: data)?.jpegData(compressionQuality: 0.9) {
                await store.attach(name: "photo-\(stamp)-\(index + 1).jpg", data: jpeg, to: channel.id)
            }
        }
    }

    private func attach(files: [URL]) async {
        for url in files {
            let allowed = url.startAccessingSecurityScopedResource()
            defer { if allowed { url.stopAccessingSecurityScopedResource() } }
            guard let data = try? Data(contentsOf: url, options: .mappedIfSafe) else { continue }
            await store.attach(name: url.lastPathComponent, data: data, to: channel.id)
        }
    }
}

/// How the message goes: whether it asks for a plan first, whether it goes to several agents at
/// once, and (while it goes to one) the model that answers it. As the desktop app's chips.
private struct ComposerChips: View {
    @Environment(WorkspaceStore.self) private var store
    let channel: ChannelState

    var body: some View {
        let draft = store.drafts[channel.id] ?? .init()
        let snapshot = store.snapshot
        let group = channel.kind == .group && channel.members.count >= 2
        let one = snapshot.flatMap { chipAgent(in: channel, text: draft.text, replyingTo: draft.replyingTo, snapshot: $0) }
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                Button {
                    store.togglePlan(in: channel.id)
                } label: {
                    ToggleChip(on: draft.plan, systemImage: "checklist") { Text(tr("Plan first")) }
                }
                .accessibilityHint(tr("The agents propose a plan and wait for your approval before they change anything"))
                .accessibilityAddTraits(draft.plan ? .isSelected : [])
                .accessibilityIdentifier("plan-chip")
                if group {
                    Button {
                        store.toggleSeveral(in: channel.id)
                    } label: {
                        ToggleChip(on: draft.several != nil, systemImage: "person.2") { Text(tr("Ask several")) }
                    }
                    .accessibilityHint(tr("Ask two or three agents at once, each on its own, and keep the best"))
                    .accessibilityAddTraits(draft.several != nil ? .isSelected : [])
                    .accessibilityIdentifier("several-chip")
                }
                if draft.several == nil, let one, let agent = snapshot?.agent(one) {
                    ModelMenu(channel: channel, agent: agent, models: snapshot?.models(for: one) ?? [], picked: draft.model)
                }
            }
        }
        .buttonStyle(.plain)
    }
}

/// Which model answers the message being written: the agent's own, or one picked for this
/// message alone from those its provider offers.
private struct ModelMenu: View {
    @Environment(WorkspaceStore.self) private var store
    let channel: ChannelState
    let agent: AgentState
    let models: [ModelOption]
    let picked: String?

    var body: some View {
        let label = picked ?? tr("Its own model")
        Menu {
            Section {
                Button {
                    store.pickModel(nil, in: channel.id)
                } label: {
                    let own = agent.providerModel.map { trf("Its own ({model})", ["model": $0]) } ?? tr("Its own")
                    if picked == nil { Label(own, systemImage: "checkmark") } else { Text(own) }
                }
                if models.isEmpty {
                    Text(tr("Its models show once it has started here."))
                }
                ForEach(models) { model in
                    Button {
                        store.pickModel(model.id, in: channel.id)
                    } label: {
                        let name = model.name == model.id ? model.id : "\(model.name) (\(model.id))"
                        if picked == model.id { Label(name, systemImage: "checkmark") } else { Text(name) }
                    }
                }
            } header: {
                Text(tr("Model for this message"))
            }
            // A menu shows no section footers: the note is a line of its own.
            Text(trf("{name} goes back to its own after it.", ["name": agent.name]))
        } label: {
            ToggleChip(on: picked != nil, systemImage: "sparkles") { Text(label) }
        }
        .accessibilityLabel(trf("Model: {model}", ["model": label]))
        .accessibilityIdentifier("model-chip")
    }
}

/// Who the message goes to at once while asking several: each of the channel's agents, picked
/// or not.
private struct SeveralPicker: View {
    @Environment(WorkspaceStore.self) private var store
    let channel: ChannelState
    let picked: [AgentID]

    var body: some View {
        let snapshot = store.snapshot
        FlowButtons(spacing: 6) {
            Text(tr("Ask at once:")).font(Theme.small).foregroundStyle(.secondary)
            ForEach(channel.members, id: \.self) { id in
                if let agent = snapshot?.agent(id) {
                    let on = picked.contains(id)
                    Button {
                        store.toggleAsked(id, in: channel.id)
                    } label: {
                        ToggleChip(on: on) {
                            HStack(spacing: 5) {
                                AgentFace(look: agent.face, size: 16)
                                Text(agent.name)
                            }
                        }
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(on ? .isSelected : [])
                    .accessibilityIdentifier("several-\(id)")
                }
            }
            Text(picked.count < 2 ? tr("Pick two or three.") : trn(picked.count, "Each of the {n} tries on its own.", "Each of the {n} tries on its own."))
                .font(Theme.small).foregroundStyle(.tertiary)
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("several-pick")
    }
}

/// What can go in after an `@` or a `/`: pressing one puts it in.
private struct SuggestionList: View {
    @Environment(WorkspaceStore.self) private var store
    let offered: [Suggestion]
    let choose: (Suggestion) -> Void

    var body: some View {
        VStack(spacing: 0) {
            ForEach(offered) { suggestion in
                Button {
                    choose(suggestion)
                } label: {
                    HStack(spacing: 8) {
                        glyph(suggestion)
                        Text(suggestion.kind == .skill ? "/" + suggestion.text : suggestion.text).lineLimit(1).truncationMode(.head)
                        Spacer(minLength: 4)
                        Text(suggestion.detail).font(Theme.small).foregroundStyle(.secondary).lineLimit(1)
                    }
                    .padding(.horizontal, 10).padding(.vertical, 7)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("suggestion-\(suggestion.text)")
                if suggestion.id != offered.last?.id { Divider() }
            }
        }
        .font(Theme.text)
        .boxed(Theme.cardRadius, fill: Theme.card)
        .shadow(color: .black.opacity(0.12), radius: 8, y: 2)
    }

    @ViewBuilder private func glyph(_ suggestion: Suggestion) -> some View {
        switch suggestion.kind {
        case .agent(let id): agentFace(id, in: store.snapshot, size: 20)
        case .everyone: Image(systemName: "at").frame(width: 20)
        case .file: Image(systemName: "doc.text").frame(width: 20)
        case .skill: Image(systemName: "sparkles").frame(width: 20)
        }
    }
}
