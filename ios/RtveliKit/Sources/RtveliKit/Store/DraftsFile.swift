import Foundation

/// What's being written in each chat, kept on this phone between launches and never sent
/// anywhere: one JSON file in Application Support, by workspace (the server's address and your
/// person) and then by chat, as the desktop keeps `drafts.json` and the web client its browser
/// storage. Only the words, what they answer and the files go in: a model, Plan first and Ask
/// several are for one send.
public struct DraftsFile: Sendable {
    let file: URL?

    public init(folder: URL? = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first) {
        file = folder?.appending(path: "drafts.json")
    }

    /// The name a workspace's drafts are kept under: two servers' chat 3 are different chats.
    public static func workspace(server: String, person: PersonID) -> String {
        server + " " + String(person)
    }

    private struct Kept: Codable {
        var text: String
        var reply: Reply?
        var files: [File]

        struct Reply: Codable {
            var message: MessageID
            var author: String
            var text: String
            var agent: AgentID?
        }

        struct File: Codable {
            var id: AttachmentID
            var name: String
            var size: Int64
        }
    }

    /// Workspace, then chat (JSON keys are strings).
    private typealias All = [String: [String: Kept]]

    private func all() -> All {
        guard let file, let data = try? Data(contentsOf: file) else { return [:] }
        return (try? JSONDecoder().decode(All.self, from: data)) ?? [:]
    }

    public func load(workspace: String) -> [ChannelID: WorkspaceStore.Draft] {
        var out: [ChannelID: WorkspaceStore.Draft] = [:]
        for (key, kept) in all()[workspace] ?? [:] {
            guard let channel = ChannelID(key) else { continue }
            var draft = WorkspaceStore.Draft()
            draft.text = kept.text
            draft.replyingTo = kept.reply.map { .init(message: $0.message, author: $0.author, text: $0.text, agent: $0.agent) }
            draft.attachments = kept.files.map { Attachment(id: $0.id, name: $0.name, size: $0.size) }
            if !draft.isEmpty { out[channel] = draft }
        }
        return out
    }

    /// Keep a workspace's drafts in place of those kept before; whitespace alone is no draft.
    public func save(_ drafts: [ChannelID: WorkspaceStore.Draft], workspace: String) {
        guard let file else { return }
        var all = all()
        var kept: [String: Kept] = [:]
        for (channel, draft) in drafts where !draft.isEmpty {
            kept[String(channel)] = Kept(
                text: draft.text,
                reply: draft.replyingTo.map { .init(message: $0.message, author: $0.author, text: $0.text, agent: $0.agent) },
                files: draft.attachments.map { .init(id: $0.id, name: $0.name, size: $0.size) })
        }
        all[workspace] = kept.isEmpty ? nil : kept
        try? FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        if all.isEmpty {
            try? FileManager.default.removeItem(at: file)
        } else if let data = try? JSONEncoder().encode(all) {
            try? data.write(to: file, options: .atomic)
        }
    }
}
