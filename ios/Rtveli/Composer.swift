import PhotosUI
import RtveliKit
import SwiftUI
import UniformTypeIdentifiers

/// The box a message is written in: what it answers and the files on it above, suggestions
/// after an `@` (or a `/` that starts the message), and where it will go.
struct Composer: View {
    @Environment(WorkspaceStore.self) private var store
    let channel: ChannelState

    @State private var selection: TextSelection?
    /// The mention whose suggestions were let go.
    @State private var dismissed: String.Index?
    @State private var choosingPhotos = false
    @State private var photos: [PhotosPickerItem] = []
    @State private var choosingFiles = false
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
                .font(.footnote).foregroundStyle(.secondary)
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
            HStack(alignment: .bottom, spacing: 8) {
                Menu {
                    Button { choosingPhotos = true } label: { Label(tr("Photo library"), systemImage: "photo.on.rectangle") }
                    Button { choosingFiles = true } label: { Label(tr("Choose files"), systemImage: "folder") }
                } label: {
                    Image(systemName: "paperclip").font(.title3).frame(width: 34, height: 34)
                }
                .accessibilityLabel(tr("Attach a file"))

                TextField(tr("Message"), text: text, selection: caret, axis: .vertical)
                    .lineLimit(1...6)
                    .focused($typing)
                    .padding(.horizontal, 12).padding(.vertical, 8)
                    .background(Color(uiColor: .systemBackground), in: RoundedRectangle(cornerRadius: 18))
                    .overlay(RoundedRectangle(cornerRadius: 18).stroke(Theme.border, lineWidth: 0.5))
                    // With a keyboard attached, Return sends and Shift-Return breaks the line.
                    .onKeyPress(.return, phases: .down) { press in
                        guard !press.modifiers.contains(.shift) else { return .ignored }
                        send()
                        return .handled
                    }
                    .accessibilityIdentifier("composer-text")

                Button(action: send) {
                    Image(systemName: "arrow.up.circle.fill").font(.system(size: 30))
                }
                .disabled(!draft.canSend || store.uploading > 0)
                .accessibilityLabel(tr("Send"))
                .accessibilityIdentifier("composer-send")
            }
            Text(note).font(.caption2).foregroundStyle(.secondary).lineLimit(2)
                .accessibilityIdentifier("composer-note")
        }
        .padding(.horizontal, 12).padding(.top, 8).padding(.bottom, 6)
        .overlay(alignment: .top) { Divider() }
        .photosPicker(isPresented: $choosingPhotos, selection: $photos, maxSelectionCount: 6, matching: .images)
        .onChange(of: photos) { _, chosen in
            guard !chosen.isEmpty else { return }
            photos = []
            Task { await attach(photos: chosen) }
        }
        .fileImporter(isPresented: $choosingFiles, allowedContentTypes: [.item], allowsMultipleSelection: true) { result in
            if case .success(let urls) = result { Task { await attach(files: urls) } }
        }
        .onChange(of: query?.range.lowerBound) { _, at in
            // A new `@`: the files it can name are asked for again, and its list may show.
            if at != nil, query?.isSkill == false { Task { await store.loadFiles(channel.id) } }
            if at == nil { dismissed = nil }
        }
    }

    /// Under the box: that nobody was mentioned, or where the message goes.
    private var note: String {
        if let hint = store.hint, hint.channel == channel.id { return hint.text }
        return store.snapshot?.routeText(channel, replyingTo: draft.replyingTo) ?? ""
    }

    private func send() {
        guard draft.canSend, store.uploading == 0 else { return }
        selection = nil
        Task { await store.send(in: channel.id) }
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
                        Text(suggestion.detail).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                    .padding(.horizontal, 10).padding(.vertical, 7)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("suggestion-\(suggestion.text)")
                if suggestion.id != offered.last?.id { Divider() }
            }
        }
        .font(.callout)
        .background(Color(uiColor: .systemBackground), in: RoundedRectangle(cornerRadius: 12))
        .overlay(RoundedRectangle(cornerRadius: 12).stroke(Theme.border, lineWidth: 0.5))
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
