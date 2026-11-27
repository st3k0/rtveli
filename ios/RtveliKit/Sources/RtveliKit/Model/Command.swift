import Foundation

/// What the app asks the server to do: the core's own commands (`crates/rtveli-core/src/command.rs`),
/// tagged by `command`. Only those a phone sends are here.
public enum Command: Encodable, Equatable, Sendable {
    /// Post a message. In a direct channel it goes to the agent; in a group channel to the
    /// agents it mentions, or the lead. `model` answers it instead of the agent's own (it must go
    /// to one agent); with `plan`, the agents propose a plan and wait for approval before they act.
    case send(
        channel: ChannelID, text: String, attachments: [AttachmentID] = [], replyTo: MessageID? = nil, model: String? = nil,
        plan: Bool = false, thread: ThreadID? = nil)
    /// Post a message as steering, routed as `send` routes it: an agent at work takes it into the
    /// turn it's on and carries on with that work; one that isn't working gets an ordinary
    /// message. Refused while the turn is a workflow's step.
    case steer(channel: ChannelID, text: String, attachments: [AttachmentID] = [], replyTo: MessageID? = nil, thread: ThreadID? = nil)
    /// Ask an agent something about the chat without adding to it: only the one who asks sees
    /// the answer (`Snapshot.sideQuestions`), and it isn't kept.
    case askSideQuestion(channel: ChannelID, agent: AgentID, text: String, thread: ThreadID? = nil)
    /// Stop the side question to an agent, keeping the answer so far (`stopped`).
    case stopSideQuestion(agent: AgentID)
    /// Stop the side question to an agent, or put its answer away.
    case dismissSideQuestion(agent: AgentID)
    /// Ask two or three of the channel's agents the same thing at once, each on its own.
    case sendAttempts(channel: ChannelID, text: String, attachments: [AttachmentID] = [], agents: [AgentID])
    /// Keep one agent's attempt (owners); `merge` merges its branch too.
    case keepAttempt(channel: ChannelID, message: MessageID, agent: AgentID, merge: Bool)
    /// A new chat with this one's agents and its history up to `message` (owners).
    case forkChannel(channel: ChannelID, message: MessageID)
    case editMessage(channel: ChannelID, message: MessageID, text: String)
    /// The one who asks has read the channel up to `message`.
    case markRead(channel: ChannelID, message: MessageID, thread: ThreadID? = nil)
    /// Pin a chat for the one who asks, after their other pins (`pinned: false` unpins it).
    case pinChat(channel: ChannelID, pinned: Bool)
    /// Answer an agent's permission question: an option's id, or nil to dismiss it.
    case answerPermission(channel: ChannelID, agent: AgentID, optionID: String?, thread: ThreadID? = nil)
    /// Answer questions titled like `pattern` without asking, from now on (owners).
    case addPermissionRule(agent: AgentID?, pattern: String, allow: Bool)
    /// Let an agent open pages on `site` in the desktop app's browser panel, once or always, or not.
    case allowSite(channel: ChannelID, agent: AgentID, site: String, allow: Bool, always: Bool)
    /// Approve a waiting approval step, or reject it, with `note` saying what should change.
    /// `step` names the approval step answered, so an answer to one the run has moved past is
    /// refused rather than taken for the one it waits at now.
    case answerApproval(run: RunID, step: StepID? = nil, approve: Bool, note: String? = nil)
    case answerQuestion(channel: ChannelID, message: MessageID, answer: String)
    /// Stop every turn and workflow run in the channel.
    case cancel(channel: ChannelID)
    /// Take one waiting turn out of its agent's queue.
    case cancelQueued(channel: ChannelID, item: WorkID, thread: ThreadID? = nil)
    /// Move a waiting turn one place sooner (`up`) or later in its agent's queue.
    case moveQueued(channel: ChannelID, item: WorkID, up: Bool, thread: ThreadID? = nil)
    /// Run a waiting turn next, stopping the agent's running turn for it.
    case runQueuedNow(channel: ChannelID, item: WorkID, thread: ThreadID? = nil)
    /// Take a waiting message into the turn its agent is on, as steering.
    case steerQueued(channel: ChannelID, item: WorkID, thread: ThreadID? = nil)
    /// Pause an agent, or let it carry on (owners).
    case pauseAgent(agent: AgentID, paused: Bool)
    /// Compact the agent's context in the chat, or in `thread`, once its turn there is over (owners).
    case compactAgent(channel: ChannelID, agent: AgentID, thread: ThreadID? = nil)
    /// Answer an agent's plan: carry it out, change it (with what to change), or drop it.
    case answerPlan(channel: ChannelID, message: MessageID, answer: PlanAnswer)
    /// Start an agent that stopped again, with the work it kept.
    case restartAgent(agent: AgentID, channel: ChannelID, thread: ThreadID? = nil)
    /// Let an agent held by a budget start one more turn (owners).
    case continueOnce(agent: AgentID)
    /// Stop everything, everywhere (owners).
    case stopAll
    /// Start a thread with one agent: from a message in the main chat (`parent`), with `text` as
    /// the first message in the thread; or with no parent, `text` posted in the main chat as the
    /// message it starts from. The agent is `agent`, or the one the message goes to.
    case startThread(channel: ChannelID, parent: MessageID? = nil, agent: AgentID? = nil, text: String, attachments: [AttachmentID] = [])
    /// Stop the turns in a thread and drop what waits there.
    case stopThread(thread: ThreadID)
    case renameThread(thread: ThreadID, title: String)
    /// Put a thread away: it shows only in the chat's details.
    case archiveThread(thread: ThreadID)
    case restoreThread(thread: ThreadID)
    /// Delete a thread and its messages (owners). Its branch stays.
    case deleteThread(thread: ThreadID)
    /// Merge a thread's branch into its agent's (owners). The phone doesn't offer it; it's here
    /// so every command reads as the core writes it.
    case mergeThread(thread: ThreadID)
    /// Start a workflow now: at its first step, or at `fromStep` (the desktop and web canvases
    /// offer that; this app has no canvas to choose a step on).
    case runWorkflow(workflow: WorkflowID, fromStep: StepID? = nil)
    /// A new agent, with its own chat (owners).
    case createAgent(spec: AgentSpec)
    /// Change an agent's settings, sent whole (owners).
    case updateAgent(agent: AgentID, spec: AgentSpec)
    /// Rename a group channel, change its topic, members or lead (owners).
    case updateChannel(channel: ChannelID, spec: ChannelSpec)
    /// Add a skill to the workspace (owners).
    case createSkill(spec: SkillSpec)
    /// Keep a secret in the vault (owners): create it, or give the one by that name a new value
    /// and scope. Agents in its scope get it from their next start.
    case setSecret(name: String, value: String, scope: SecretScope)
    /// Change which agents get a secret (owners). The phone doesn't offer it yet.
    case scopeSecret(secret: SecretID, scope: SecretScope)
    /// Rename a secret (owners). The phone doesn't offer it yet.
    case renameSecret(secret: SecretID, name: String)
    case deleteSecret(secret: SecretID)
    /// Add an account to a provider (`id` nil), or change one (owners). An empty folder gets one
    /// of its own on the server. The phone doesn't offer it yet: the desktop app and the web
    /// client do.
    case saveAccount(id: AccountID? = nil, kind: String, name: String, signIn: SignIn)
    /// Remove an account (owners). Agents working on it carry on with the next.
    case removeAccount(id: AccountID)
    /// Move an account to place `to` among its provider's, from 0 (owners). The provider's own
    /// sign-in stays first.
    case moveAccount(id: AccountID, to: Int)
    /// Answer an agent's ask for a secret (owners): set it, keep the one by that name for the
    /// agent, or say no. The agent hears which, never the value.
    case answerSecretAsk(channel: ChannelID, message: MessageID, answer: SecretReply)
    /// Add a Marketplace app to agents, setting the variables it reads in `secrets` for them in
    /// the same step (owners).
    case addApp(app: String, agents: [AgentID], secrets: [String: String] = [:])

    enum CodingKeys: String, CodingKey {
        case command, channel, text, attachments, message, agent, pattern, allow, run, approve, answer, workflow
        case item, paused, kind, note, model, plan, agents, merge, up, spec, site, always, step, pinned, thread, parent, title
        case name, value, scope, secret, replace, app, secrets, every, id, to
        case signIn = "sign_in"
        case replyTo = "reply_to"
        case fromStep = "from_step"
        case optionID = "option_id"
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .send(let channel, let text, let attachments, let replyTo, let model, let plan, let thread):
            try c.encode("send", forKey: .command)
            try c.encode(channel, forKey: .channel)
            try c.encode(text, forKey: .text)
            if !attachments.isEmpty { try c.encode(attachments, forKey: .attachments) }
            try c.encodeIfPresent(replyTo, forKey: .replyTo)
            try c.encodeIfPresent(model, forKey: .model)
            if plan { try c.encode(plan, forKey: .plan) }
            try c.encodeIfPresent(thread, forKey: .thread)
        case .sendAttempts(let channel, let text, let attachments, let agents):
            try c.encode("send_attempts", forKey: .command)
            try c.encode(channel, forKey: .channel)
            try c.encode(text, forKey: .text)
            if !attachments.isEmpty { try c.encode(attachments, forKey: .attachments) }
            try c.encode(agents, forKey: .agents)
        case .keepAttempt(let channel, let message, let agent, let merge):
            try c.encode("keep_attempt", forKey: .command)
            try c.encode(channel, forKey: .channel)
            try c.encode(message, forKey: .message)
            try c.encode(agent, forKey: .agent)
            if merge { try c.encode(merge, forKey: .merge) }
        case .forkChannel(let channel, let message):
            try c.encode("fork_channel", forKey: .command)
            try c.encode(channel, forKey: .channel)
            try c.encode(message, forKey: .message)
        case .editMessage(let channel, let message, let text):
            try c.encode("edit_message", forKey: .command)
            try c.encode(channel, forKey: .channel)
            try c.encode(message, forKey: .message)
            try c.encode(text, forKey: .text)
        case .markRead(let channel, let message, let thread):
            try c.encode("mark_read", forKey: .command)
            try c.encode(channel, forKey: .channel)
            try c.encode(message, forKey: .message)
            try c.encodeIfPresent(thread, forKey: .thread)
        case .pinChat(let channel, let pinned):
            try c.encode("pin_chat", forKey: .command)
            try c.encode(channel, forKey: .channel)
            try c.encode(pinned, forKey: .pinned)
        case .answerPermission(let channel, let agent, let optionID, let thread):
            try c.encode("answer_permission", forKey: .command)
            try c.encode(channel, forKey: .channel)
            try c.encode(agent, forKey: .agent)
            // The core wants the field there, null to dismiss.
            try c.encode(optionID, forKey: .optionID)
            try c.encodeIfPresent(thread, forKey: .thread)
        case .addPermissionRule(let agent, let pattern, let allow):
            try c.encode("add_permission_rule", forKey: .command)
            try c.encode(agent, forKey: .agent)
            try c.encode(pattern, forKey: .pattern)
            try c.encode(allow, forKey: .allow)
        case .allowSite(let channel, let agent, let site, let allow, let always):
            try c.encode("allow_site", forKey: .command)
            try c.encode(channel, forKey: .channel)
            try c.encode(agent, forKey: .agent)
            try c.encode(site, forKey: .site)
            try c.encode(allow, forKey: .allow)
            try c.encode(always, forKey: .always)
        case .answerApproval(let run, let step, let approve, let note):
            try c.encode("answer_approval", forKey: .command)
            try c.encode(run, forKey: .run)
            try c.encodeIfPresent(step, forKey: .step)
            try c.encode(approve, forKey: .approve)
            try c.encodeIfPresent(note, forKey: .note)
        case .answerQuestion(let channel, let message, let answer):
            try c.encode("answer_question", forKey: .command)
            try c.encode(channel, forKey: .channel)
            try c.encode(message, forKey: .message)
            try c.encode(answer, forKey: .answer)
        case .cancel(let channel):
            try c.encode("cancel", forKey: .command)
            try c.encode(channel, forKey: .channel)
        case .cancelQueued(let channel, let item, let thread):
            try c.encode("cancel_queued", forKey: .command)
            try c.encode(channel, forKey: .channel)
            try c.encode(item, forKey: .item)
            try c.encodeIfPresent(thread, forKey: .thread)
        case .moveQueued(let channel, let item, let up, let thread):
            try c.encode("move_queued", forKey: .command)
            try c.encode(channel, forKey: .channel)
            try c.encode(item, forKey: .item)
            try c.encode(up, forKey: .up)
            try c.encodeIfPresent(thread, forKey: .thread)
        case .runQueuedNow(let channel, let item, let thread):
            try c.encode("run_queued_now", forKey: .command)
            try c.encode(channel, forKey: .channel)
            try c.encode(item, forKey: .item)
            try c.encodeIfPresent(thread, forKey: .thread)
        case .steerQueued(let channel, let item, let thread):
            try c.encode("steer_queued", forKey: .command)
            try c.encode(channel, forKey: .channel)
            try c.encode(item, forKey: .item)
            try c.encodeIfPresent(thread, forKey: .thread)
        case .steer(let channel, let text, let attachments, let replyTo, let thread):
            try c.encode("steer", forKey: .command)
            try c.encode(channel, forKey: .channel)
            try c.encode(text, forKey: .text)
            if !attachments.isEmpty { try c.encode(attachments, forKey: .attachments) }
            try c.encodeIfPresent(replyTo, forKey: .replyTo)
            try c.encodeIfPresent(thread, forKey: .thread)
        case .askSideQuestion(let channel, let agent, let text, let thread):
            try c.encode("ask_side_question", forKey: .command)
            try c.encode(channel, forKey: .channel)
            try c.encode(agent, forKey: .agent)
            try c.encode(text, forKey: .text)
            try c.encodeIfPresent(thread, forKey: .thread)
        case .stopSideQuestion(let agent):
            try c.encode("stop_side_question", forKey: .command)
            try c.encode(agent, forKey: .agent)
        case .dismissSideQuestion(let agent):
            try c.encode("dismiss_side_question", forKey: .command)
            try c.encode(agent, forKey: .agent)
        case .pauseAgent(let agent, let paused):
            try c.encode("pause_agent", forKey: .command)
            try c.encode(agent, forKey: .agent)
            try c.encode(paused, forKey: .paused)
        case .compactAgent(let channel, let agent, let thread):
            try c.encode("compact_agent", forKey: .command)
            try c.encode(channel, forKey: .channel)
            try c.encode(agent, forKey: .agent)
            try c.encodeIfPresent(thread, forKey: .thread)
        case .answerPlan(let channel, let message, let answer):
            try c.encode("answer_plan", forKey: .command)
            try c.encode(channel, forKey: .channel)
            try c.encode(message, forKey: .message)
            var nested = c.nestedContainer(keyedBy: CodingKeys.self, forKey: .answer)
            switch answer {
            case .approve: try nested.encode("approve", forKey: .kind)
            case .discard: try nested.encode("discard", forKey: .kind)
            case .edit(let note):
                try nested.encode("edit", forKey: .kind)
                try nested.encode(note, forKey: .note)
            }
        case .restartAgent(let agent, let channel, let thread):
            try c.encode("restart_agent", forKey: .command)
            try c.encode(agent, forKey: .agent)
            try c.encode(channel, forKey: .channel)
            try c.encodeIfPresent(thread, forKey: .thread)
        case .continueOnce(let agent):
            try c.encode("continue_once", forKey: .command)
            try c.encode(agent, forKey: .agent)
        case .stopAll:
            try c.encode("stop_all", forKey: .command)
        case .startThread(let channel, let parent, let agent, let text, let attachments):
            try c.encode("start_thread", forKey: .command)
            try c.encode(channel, forKey: .channel)
            try c.encodeIfPresent(parent, forKey: .parent)
            try c.encodeIfPresent(agent, forKey: .agent)
            try c.encode(text, forKey: .text)
            if !attachments.isEmpty { try c.encode(attachments, forKey: .attachments) }
        case .stopThread(let thread):
            try c.encode("stop_thread", forKey: .command)
            try c.encode(thread, forKey: .thread)
        case .renameThread(let thread, let title):
            try c.encode("rename_thread", forKey: .command)
            try c.encode(thread, forKey: .thread)
            try c.encode(title, forKey: .title)
        case .archiveThread(let thread):
            try c.encode("archive_thread", forKey: .command)
            try c.encode(thread, forKey: .thread)
        case .restoreThread(let thread):
            try c.encode("restore_thread", forKey: .command)
            try c.encode(thread, forKey: .thread)
        case .deleteThread(let thread):
            try c.encode("delete_thread", forKey: .command)
            try c.encode(thread, forKey: .thread)
        case .mergeThread(let thread):
            try c.encode("merge_thread", forKey: .command)
            try c.encode(thread, forKey: .thread)
        case .runWorkflow(let workflow, let fromStep):
            try c.encode("run_workflow", forKey: .command)
            try c.encode(workflow, forKey: .workflow)
            try c.encodeIfPresent(fromStep, forKey: .fromStep)
        case .createAgent(let spec):
            try c.encode("create_agent", forKey: .command)
            try c.encode(spec, forKey: .spec)
        case .updateAgent(let agent, let spec):
            try c.encode("update_agent", forKey: .command)
            try c.encode(agent, forKey: .agent)
            try c.encode(spec, forKey: .spec)
        case .updateChannel(let channel, let spec):
            try c.encode("update_channel", forKey: .command)
            try c.encode(channel, forKey: .channel)
            try c.encode(spec, forKey: .spec)
        case .createSkill(let spec):
            try c.encode("create_skill", forKey: .command)
            try c.encode(spec, forKey: .spec)
        case .setSecret(let name, let value, let scope):
            try c.encode("set_secret", forKey: .command)
            try c.encode(name, forKey: .name)
            try c.encode(value, forKey: .value)
            try c.encode(scope, forKey: .scope)
        case .scopeSecret(let secret, let scope):
            try c.encode("scope_secret", forKey: .command)
            try c.encode(secret, forKey: .secret)
            try c.encode(scope, forKey: .scope)
        case .renameSecret(let secret, let name):
            try c.encode("rename_secret", forKey: .command)
            try c.encode(secret, forKey: .secret)
            try c.encode(name, forKey: .name)
        case .deleteSecret(let secret):
            try c.encode("delete_secret", forKey: .command)
            try c.encode(secret, forKey: .secret)
        case .saveAccount(let id, let kind, let name, let signIn):
            try c.encode("save_account", forKey: .command)
            try c.encodeIfPresent(id, forKey: .id)
            try c.encode(kind, forKey: .kind)
            try c.encode(name, forKey: .name)
            try c.encode(signIn, forKey: .signIn)
        case .removeAccount(let id):
            try c.encode("remove_account", forKey: .command)
            try c.encode(id, forKey: .id)
        case .moveAccount(let id, let to):
            try c.encode("move_account", forKey: .command)
            try c.encode(id, forKey: .id)
            try c.encode(to, forKey: .to)
        case .answerSecretAsk(let channel, let message, let answer):
            try c.encode("answer_secret_ask", forKey: .command)
            try c.encode(channel, forKey: .channel)
            try c.encode(message, forKey: .message)
            var nested = c.nestedContainer(keyedBy: CodingKeys.self, forKey: .answer)
            switch answer {
            case .set(let value, let every, let replace):
                try nested.encode("set", forKey: .kind)
                try nested.encode(value, forKey: .value)
                if every { try nested.encode(every, forKey: .every) }
                if replace { try nested.encode(replace, forKey: .replace) }
            case .keep: try nested.encode("keep", forKey: .kind)
            case .no: try nested.encode("no", forKey: .kind)
            }
        case .addApp(let app, let agents, let secrets):
            try c.encode("add_app", forKey: .command)
            try c.encode(app, forKey: .app)
            try c.encode(agents, forKey: .agents)
            if !secrets.isEmpty { try c.encode(secrets, forKey: .secrets) }
        }
    }
}

/// An answer to an agent's plan.
/// An answer to an agent's ask for a secret.
public enum SecretReply: Equatable, Sendable {
    /// Set it to `value`: for that agent (joining the scope of one already there), or with
    /// `every`, for every agent. One by that name is replaced only with `replace`.
    case set(value: String, every: Bool = false, replace: Bool = false)
    /// Let the agent use the readable one by that name as it is, joining its scope if left out.
    case keep
    case no
}

public enum PlanAnswer: Equatable, Sendable {
    case approve
    case edit(note: String)
    case discard
}

/// What a command produced, beyond the state change: `"Done"`, or `{"Sent": {"to": […]}}`.
public enum Outcome: Decodable, Equatable, Sendable {
    case done
    /// A chat was made (a fork): the one to open.
    case channelCreated(ChannelID)
    /// The message was posted and went to these agents (none: it only sits in the channel).
    case sent(to: [AgentID])
    /// A workflow's webhook address was made; its token, in `/api/workflows/{workflow}/hook/{token}`,
    /// is shown once.
    case workflowHook(workflow: WorkflowID, token: String)
    /// A thread was started: the one to open.
    case threadStarted(ThreadID)
    /// An account was added or changed: its id.
    case accountSaved(AccountID)
    /// One this app has no use for (or doesn't know yet), by its name.
    case other(String)

    private struct Name: CodingKey {
        var stringValue: String
        var intValue: Int? { nil }
        init(stringValue: String) { self.stringValue = stringValue }
        init?(intValue: Int) { nil }
    }

    private struct Sent: Decodable {
        var to: [AgentID]
    }

    private struct Hook: Decodable {
        var workflow: WorkflowID
        var token: String
    }

    public init(from decoder: Decoder) throws {
        if let name = try? decoder.singleValueContainer().decode(String.self) {
            self = name == "Done" ? .done : .other(name)
            return
        }
        let c = try decoder.container(keyedBy: Name.self)
        guard let name = c.allKeys.first else {
            self = .other("")
            return
        }
        if name.stringValue == "Sent", let sent = try? c.decode(Sent.self, forKey: name) {
            self = .sent(to: sent.to)
        } else if name.stringValue == "ChannelCreated", let id = try? c.decode(ChannelID.self, forKey: name) {
            self = .channelCreated(id)
        } else if name.stringValue == "ThreadStarted", let id = try? c.decode(ThreadID.self, forKey: name) {
            self = .threadStarted(id)
        } else if name.stringValue == "AccountSaved", let id = try? c.decode(AccountID.self, forKey: name) {
            self = .accountSaved(id)
        } else if name.stringValue == "WorkflowHook", let hook = try? c.decode(Hook.self, forKey: name) {
            self = .workflowHook(workflow: hook.workflow, token: hook.token)
        } else {
            self = .other(name.stringValue)
        }
    }
}
