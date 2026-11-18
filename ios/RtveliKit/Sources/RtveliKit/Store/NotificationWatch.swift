import Foundation

/// Something to tell the person about while they aren't looking.
public struct Alert: Equatable, Sendable {
    public var channel: ChannelID
    public var title: String
    public var body: String
}

/// What changed between one state and the next that's worth telling: an agent asking before it
/// does something or waiting for the person in their browser, a workflow waiting for approval, and news in a chat once its turn is over
/// (not each time an agent pauses). As the web client's `watch` in `app.js`.
public struct NotificationWatch: Sendable {
    private var primed = false
    private var asked: Set<String> = []
    private var approvals: Set<RunID> = []
    private var unread: [ChannelID: Int] = [:]
    private var pending: Set<ChannelID> = []

    public init() {}

    /// The alerts `snapshot` brings. The first state only notes what's there.
    public mutating func alerts(for snapshot: Snapshot) -> [Alert] {
        var alerts: [Alert] = []
        var asking: Set<String> = []
        for channel in snapshot.channels {
            for ask in channel.permissions {
                let key = "\(channel.id):\(ask.agent):\(ask.request.title)"
                if !asked.contains(key) {
                    alerts.append(
                        Alert(
                            channel: channel.id, title: trf("{name} asks to", ["name": snapshot.agentName(ask.agent)]),
                            body: ask.request.title))
                }
                asking.insert(key)
            }
            for ask in snapshot.pageSites(in: channel.id) {
                let key = "\(channel.id):\(ask.agent):site: \(ask.site)"
                if !asked.contains(key) {
                    alerts.append(
                        Alert(
                            channel: channel.id,
                            title: trf("{name} asks to open pages on {site}", ["name": snapshot.agentName(ask.agent), "site": ask.site]),
                            body: tr("In the browser panel, beside the chat. You can see what it does there.")))
                }
                asking.insert(key)
            }
            for wait in snapshot.browserWaits(in: channel.id) {
                let key = "\(channel.id):\(wait.agent):browser: \(wait.text)"
                if !asked.contains(key) {
                    alerts.append(
                        Alert(
                            channel: channel.id,
                            title: trf("{name} is waiting for you in the browser", ["name": snapshot.agentName(wait.agent)]),
                            body: wait.text.isEmpty ? tr("Finish there, then press Continue on the page.") : wait.text))
                }
                asking.insert(key)
            }
            if channel.unread > unread[channel.id] ?? 0 {
                pending.insert(channel.id)
            } else if channel.unread == 0 {
                pending.remove(channel.id)
            }
            unread[channel.id] = channel.unread
            if pending.contains(channel.id), channel.busySessions.isEmpty {
                pending.remove(channel.id)
                let who: String =
                    switch channel.preview?.author {
                    case .agent(_, let name), .person(_, let name): name
                    default: "Rtveli"
                    }
                let from = channel.kind == .group ? trf("{name} in #{channel}", ["name": who, "channel": channel.name]) : who
                let title = channel.unread > 1 ? "\(from) · \(trn(channel.unread, "{n} new", "{n} new"))" : from
                alerts.append(Alert(channel: channel.id, title: title, body: channel.preview?.text ?? ""))
            }
        }
        var waiting: Set<RunID> = []
        for workflow in snapshot.workflows {
            guard let run = workflow.run, run.awaitsApproval else { continue }
            if !approvals.contains(run.id) {
                let body =
                    snapshot.channel(workflow.channel).map { trf("Approve or reject it in #{channel}.", ["channel": $0.name]) }
                    ?? tr("Approve or reject it.")
                alerts.append(
                    Alert(channel: workflow.channel, title: trf("{name} needs your approval", ["name": workflow.name]), body: body))
            }
            waiting.insert(run.id)
        }
        asked = asking
        approvals = waiting
        if !primed {
            primed = true
            pending.removeAll()
            return []
        }
        return alerts
    }
}
