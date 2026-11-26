import RtveliKit
import SwiftUI

/// A side question, on a card over the composer: an agent answers something about the chat
/// without adding to it, and only the one who asked sees it. As the desktop's and the web's card:
/// the field to ask, the answer streaming in, then Copy and Quote; Stop while it comes; Close puts
/// it away, and the answer isn't kept. Other agents' cards are faces in its head.
struct AsideCard: View {
    @Environment(WorkspaceStore.self) private var store
    let channel: ChannelState
    let agent: AgentID

    @State private var text = ""
    @State private var copied = false
    @FocusState private var typing: Bool

    var body: some View {
        let snapshot = store.snapshot
        let name = snapshot?.agentName(agent) ?? ""
        let question = snapshot?.sideQuestions(in: channel.id).first { $0.agent == agent }
        let asking = question?.isAsking == true
        let busy = channel.sessions.first { $0.agent == agent }?.status.isBusy == true
        VStack(alignment: .leading, spacing: 8) {
            head(name: name, asking: asking)
            Text(tr("Only you see this, and it isn't kept in the chat.") + (busy ? " " + trf("{name} keeps working meanwhile.", ["name": name]) : ""))
                .font(Theme.small).foregroundStyle(Theme.faint)
                .fixedSize(horizontal: false, vertical: true)
            if question != nil || store.asideRefused[agent] != nil {
                ScrollViewReader { reader in
                    ScrollView {
                        answer(question, name: name)
                            .frame(maxWidth: .infinity, alignment: .leading)
                        Color.clear.frame(height: 1).id("end")
                    }
                    .frame(maxHeight: 260)
                    .fixedSize(horizontal: false, vertical: true)
                    .onChange(of: question?.answer) { _, _ in reader.scrollTo("end", anchor: .bottom) }
                }
            }
            if !asking { field(answered: question != nil) }
        }
        .padding(12)
        .boxed(Theme.cardRadius, fill: Theme.card)
        .shadow(color: .black.opacity(0.12), radius: 10, y: 3)
        .padding(.horizontal, 12).padding(.top, 8)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("aside-\(agent)")
        .onAppear { if question == nil { typing = true } }
    }

    private func head(name: String, asking: Bool) -> some View {
        let others = store.asideAgents(in: channel.id).filter { $0 != agent }
        let answering = Set(store.snapshot?.sideQuestions(in: channel.id).filter(\.isAsking).map(\.agent) ?? [])
        return HStack(spacing: 8) {
            agentFace(agent, in: store.snapshot, size: 20)
            Text(trf("Asking {name} on the side", ["name": name])).font(Theme.smallStrong).lineLimit(1)
            ForEach(others, id: \.self) { other in
                Button {
                    store.frontAside(other, in: channel.id)
                } label: {
                    agentFace(other, in: store.snapshot, size: 18, busy: answering.contains(other)).opacity(0.75)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(trf("Asking {name} on the side", ["name": store.snapshot?.agentName(other) ?? ""]))
                .accessibilityIdentifier("aside-tab-\(other)")
            }
            Spacer(minLength: 4)
            if asking {
                Button(tr("Stop")) { Task { await store.stopAside(agent) } }
                    .font(Theme.text).foregroundStyle(Theme.muted)
                    .buttonStyle(.borderless)
                    .accessibilityIdentifier("aside-\(agent)-stop")
            }
            Button {
                Task { await store.closeAside(agent, in: channel.id) }
            } label: {
                Image(systemName: "xmark").font(.system(size: 13, weight: .semibold)).foregroundStyle(Theme.muted)
                    .frame(width: 28, height: 28)
            }
            .buttonStyle(.borderless)
            .accessibilityLabel(tr("Close"))
            .accessibilityHint(tr("The answer isn't kept."))
            .accessibilityIdentifier("aside-\(agent)-close")
        }
        .accessibilityIdentifier("aside-\(agent)-head")
    }

    /// What was asked, the answer as far as it's come, and where it stands.
    @ViewBuilder private func answer(_ question: SideQuestion?, name: String) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            if let question {
                Text(trf("You asked: {question}", ["question": question.question]))
                    .font(Theme.small).foregroundStyle(Theme.muted).lineLimit(1)
                if question.isAsking, question.answer.isEmpty {
                    HStack(spacing: 6) {
                        ProgressView().controlSize(.mini)
                        Text(tr("Reading the chat…"))
                    }
                    .font(Theme.small).foregroundStyle(Theme.muted)
                    .accessibilityIdentifier("aside-\(agent)-state")
                }
                if !question.answer.isEmpty {
                    MarkdownView(text: question.answer, streaming: question.isAsking).font(Theme.text).lineSpacing(Theme.reading)
                        .textSelection(.enabled)
                        .accessibilityIdentifier("aside-\(agent)-answer")
                }
                switch question.state {
                case "answered":
                    HStack(spacing: 4) {
                        Button {
                            UIPasteboard.general.string = question.answer
                            copied = true
                            Task {
                                try? await Task.sleep(for: .seconds(1.5))
                                copied = false
                            }
                        } label: {
                            Label(copied ? tr("Copied") : tr("Copy"), systemImage: copied ? "checkmark" : "doc.on.doc")
                        }
                        .accessibilityIdentifier("aside-\(agent)-copy")
                        Button {
                            quote(question.answer)
                        } label: {
                            Label(tr("Quote"), systemImage: "quote.opening")
                        }
                        .accessibilityIdentifier("aside-\(agent)-quote")
                    }
                    .labelStyle(.iconOnly)
                    .font(Theme.text).foregroundStyle(Theme.muted)
                    .buttonStyle(.borderless)
                case "stopped":
                    // Why, when Rtveli stopped it: it tried to change something.
                    Text([tr("Stopped."), question.error].compactMap { $0 }.joined(separator: " "))
                        .font(Theme.small).foregroundStyle(Theme.faint)
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityIdentifier("aside-\(agent)-state")
                case "failed":
                    HStack(spacing: 8) {
                        Text(trf("The answer stopped: {reason}", ["reason": question.error ?? tr("it couldn't answer.")]))
                            .fixedSize(horizontal: false, vertical: true)
                        Button(tr("Try again")) {
                            Task { await store.askAside(agent, in: channel.id, text: question.question) }
                        }
                        .buttonStyle(.bordered).controlSize(.mini)
                        .accessibilityIdentifier("aside-\(agent)-retry")
                    }
                    .font(Theme.small).foregroundStyle(Theme.bad)
                    .accessibilityIdentifier("aside-\(agent)-state")
                default:
                    EmptyView()
                }
            }
            if let refused = store.asideRefused[agent] {
                Text(trf("{name} can't answer on the side right now: {reason}", ["name": name, "reason": refused]))
                    .font(Theme.small).foregroundStyle(Theme.bad)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    /// The field, whenever no answer is coming: Return, or Ask, asks.
    private func field(answered: Bool) -> some View {
        let empty = text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        return HStack(alignment: .bottom, spacing: 8) {
            TextField(answered ? tr("Ask something else") : tr("Ask about this chat"), text: $text, axis: .vertical)
                .font(Theme.text)
                .lineLimit(1...4)
                .focused($typing)
                .onSubmit(ask)
                .submitLabel(.send)
                .padding(.horizontal, 10).padding(.vertical, 7)
                .boxed(Theme.rowRadius)
                .accessibilityIdentifier("aside-\(agent)-text")
            Button(tr("Ask"), action: ask)
                .buttonStyle(.borderedProminent).controlSize(.small)
                .tint(Theme.accentFill)
                .disabled(empty)
                .accessibilityIdentifier("aside-\(agent)-ask")
        }
    }

    private func ask() {
        let words = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !words.isEmpty else { return }
        text = ""
        Task { await store.askAside(agent, in: channel.id, text: words) }
    }

    /// The answer, quoted, at the start of the message being written.
    private func quote(_ answer: String) {
        let quoted = answer.trimmingCharacters(in: .whitespacesAndNewlines).split(separator: "\n", omittingEmptySubsequences: false)
            .map { "> " + $0 }.joined(separator: "\n")
        let rest = (store.drafts[channel.id]?.text ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        store.drafts[channel.id, default: .init()].text = rest.isEmpty ? quoted + "\n\n" : quoted + "\n\n" + rest
    }
}
