import Foundation

/// Something to tell the person about while they aren't looking.
public struct Alert: Equatable, Sendable {
    public var channel: ChannelID
    public var title: String
    public var body: String
    /// The thread it's about, to open over its chat.
    public var thread: ThreadID? = nil
}

/// What changed between one state and the next that's worth telling: an agent asking before it
/// does something or waiting for the person in their browser, a workflow waiting for approval, and news in a chat once its turn is over
/// (not each time an agent pauses). As the web client's `watch` in `app.js`.
public struct NotificationWatch: Sendable {
    private var primed = false
    private var asked: Set<String> = []
    /// Each approval waiting, by run and step: lines running at once can wait at more than one.
    private var approvals: Set<String> = []
    private var unread: [ChannelID: Int] = [:]
    private var pending: Set<ChannelID> = []
    private var threadUnread: [ThreadID: Int] = [:]
    private var threadPending: Set<ThreadID> = []

    public init() {}

    /// The alerts `snapshot` brings. The first state only notes what's there.
    public mutating func alerts(for snapshot: Snapshot) -> [Alert] {
        var alerts: [Alert] = []
        var asking: Set<String> = []
        for channel in snapshot.channels {
            // Only owners may answer an agent only owners may ask, so only they hear of its
            // questions, as on the desktop.
            for ask in channel.permissions where !snapshot.ownersOnly(ask.agent) {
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
            // Only an owner can set a secret, so only an owner is told.
            for ask in snapshot.secretAsks where ask.channel == channel.id && snapshot.isOwner {
                let key = "\(channel.id):secret:\(ask.message)"
                if !asked.contains(key) {
                    alerts.append(
                        Alert(
                            channel: channel.id,
                            title: trf("{agent} asks for {secret}", ["agent": snapshot.agentName(ask.agent), "secret": ask.name]),
                            body: ask.why, thread: ask.thread))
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
        // Threads: an agent asking in one, and news once its turn there is over. The chat's own
        // alert for the same news, if any, is replaced by the thread's, which opens it.
        for thread in snapshot.threads {
            let place = snapshot.channel(thread.channel).map { $0.kind == .direct ? $0.name : "#" + $0.name } ?? ""
            let name = snapshot.agentName(thread.agent)
            let title = trf("{name} in {place} › {title}", ["name": name, "place": place, "title": thread.title])
            for ask in thread.permissions where !snapshot.ownersOnly(ask.agent) {
                let key = "thread \(thread.id):\(ask.agent):\(ask.request.title)"
                if !asked.contains(key) {
                    alerts.append(Alert(channel: thread.channel, title: title, body: ask.request.title, thread: thread.id))
                }
                asking.insert(key)
            }
            if thread.unread > threadUnread[thread.id] ?? 0 {
                threadPending.insert(thread.id)
            } else if thread.unread == 0 {
                threadPending.remove(thread.id)
            }
            threadUnread[thread.id] = thread.unread
            if threadPending.contains(thread.id), !thread.sessions.contains(where: { $0.status.isBusy }) {
                threadPending.remove(thread.id)
                alerts.append(Alert(channel: thread.channel, title: title, body: thread.summary ?? "", thread: thread.id))
            }
        }
        var waiting: Set<String> = []
        for workflow in snapshot.workflows {
            guard let run = workflow.run else { continue }
            // A run from an older server, waiting, says no step: it's one approval.
            let steps: [StepID?] = run.approvalSteps.isEmpty && run.awaitsApproval ? [nil] : run.approvalSteps
            for step in steps {
                let key = "\(run.id):\(step.map(String.init) ?? "")"
                if !approvals.contains(key) {
                    let body =
                        snapshot.channel(workflow.channel).map { trf("Approve or reject it in #{channel}.", ["channel": $0.name]) }
                        ?? tr("Approve or reject it.")
                    alerts.append(
                        Alert(channel: workflow.channel, title: trf("{name} needs your approval", ["name": workflow.name]), body: body))
                }
                waiting.insert(key)
            }
        }
        asked = asking
        approvals = waiting
        if !primed {
            primed = true
            pending.removeAll()
            threadPending.removeAll()
            return []
        }
        return alerts
    }
}
