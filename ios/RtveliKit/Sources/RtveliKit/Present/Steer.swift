import Foundation

/// Whether the message being written can steer, as the desktop app (`App::steering`) and the web
/// client (`steerTarget`, `steerBlock`) work it out: it goes to one agent, which is working here.
public enum Steering: Equatable, Sendable {
    /// It can: the words go into the turn the agent is on.
    case ready(AgentID)
    /// Not with a plan first or another model picked: steering joins the work under way.
    case off(AgentID)
    /// The agent is on a step of this workflow (its name), which can't be steered.
    case step(AgentID, String)

    public var agent: AgentID {
        switch self {
        case .ready(let agent), .off(let agent), .step(let agent, _): agent
        }
    }

    /// Why it can't steer now, in words; nil when it can.
    public func why(_ snapshot: Snapshot) -> String? {
        switch self {
        case .ready: nil
        case .off: tr("Steering joins the work under way, so it can't plan first or use another model.")
        case .step(let agent, let workflow):
            trf("{name} is on a step of “{workflow}”. Steering waits until it's done.", ["name": snapshot.agentName(agent), "workflow": workflow])
        }
    }
}

extension Snapshot {
    /// Whether what's being written in `channel` can steer; nil while it goes to several agents
    /// or none, or to one that isn't working there, when there's nothing to steer.
    public func steering(in channel: ChannelState, draft: WorkspaceStore.Draft) -> Steering? {
        guard draft.several == nil,
            let agent = chipAgent(in: channel, text: draft.text, replyingTo: draft.replyingTo, snapshot: self),
            channel.sessions.first(where: { $0.agent == agent })?.status.isBusy == true
        else { return nil }
        if let workflow = stepWorkflow(agent: agent, channel: channel.id) { return .step(agent, workflow) }
        // An agent that always plans first takes the message as a turn of its own, as Plan first does.
        if draft.plan || draft.model != nil || self.agent(agent)?.spec?.planFirst == true { return .off(agent) }
        return .ready(agent)
    }

    /// The name of the workflow whose step `agent` is on in `channel`, if it's on one: such a
    /// turn can't be steered.
    public func stepWorkflow(agent: AgentID, channel: ChannelID) -> String? {
        workflows.first { workflow in
            guard workflow.channel == channel, let run = workflow.run else { return false }
            let on: [StepID] =
                run.threads.isEmpty
                ? (run.status == "running" ? run.stepID.map { [$0] } ?? [] : [])
                : run.threads.filter { $0.status == "running" }.map(\.stepID)
            return on.contains { workflow.stepAgents[$0] == agent }
        }?.name
    }

    /// The agents a message steered, by name, as the desktop's label says them: "Rusa",
    /// "Rusa and Dato", "Rusa, Dato and Eka". Nil when it steered none.
    public func steeredNames(_ message: Message) -> String? {
        guard case .user(_, _, _, _, let steered) = message.body, !steered.isEmpty else { return nil }
        var names = steered.map { agent($0)?.name ?? tr("an agent") }
        let last = names.removeLast()
        return names.isEmpty ? last : trf("{names} and {last}", ["names": names.joined(separator: ", "), "last": last])
    }

    /// How many agents a message steered, for the plural of its label's help.
    public func steeredCount(_ message: Message) -> Int {
        guard case .user(_, _, _, _, let steered) = message.body else { return 0 }
        return steered.count
    }

    /// The side questions about `channel`, by agent.
    public func sideQuestions(in channel: ChannelID) -> [SideQuestion] {
        sideQuestions.filter { $0.channel == channel && $0.thread == nil }
    }

    /// The side questions asked about a thread.
    public func sideQuestions(inThread thread: ThreadID) -> [SideQuestion] {
        sideQuestions.filter { $0.thread == thread }
    }
}
