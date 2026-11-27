//! Right-click menus: on a message, a chat, an agent, a workflow, a task, a provider or a file,
//! the things that can be done with it. Each item does what a button elsewhere does, through the
//! same `App` action, so it works on a server too; owners' items show only to owners.

use rtveli_core::model::{AgentId, ChannelId, ProviderKind, TaskId, TaskStatus, WorkflowId};
use rtveli_i18n::tr;
use rune::{El, PointerPress};
use rune_kit::{Kit, MenuItem, context_menu};

use super::icons;
use crate::app::{App, MenuTarget, Said, SettingsTab, ThreadItem};

/// The open menu, if a right-click opened one.
pub fn overlays(app: &App, k: &Kit) -> Vec<El> {
    let Some(menu) = &app.menu else { return Vec::new() };
    let manage = app.core.place().can_manage();
    let at = menu.at;
    let items = match &menu.target {
        MenuTarget::Message(said) => return message(said, at, manage, k),
        MenuTarget::Chat(channel) => chat_items(app, *channel, manage),
        MenuTarget::Agent(agent) => agent_items(app, *agent, manage),
        MenuTarget::Workflow(workflow) => workflow_items(*workflow, manage),
        MenuTarget::WorkflowStep(serial) => step_items(app, *serial),
        MenuTarget::Task(task) => task_items(app, *task),
        MenuTarget::Provider(kind) => provider_items(*kind, manage),
        MenuTarget::File(path) => file_items(path),
    };
    let mut m = context_menu("context-menu", rune::el(), Some(at)).on_close(App::close_menu);
    // Wide enough for "Compact its context" and the few words under it when it's off.
    if matches!(menu.target, MenuTarget::Agent(_)) {
        m = m.min_width(super::style::MENU);
    }
    for item in items {
        m = m.item(item);
    }
    super::style::menu_layer(m, rune_kit::Placement::BottomStart, k)
}

/// A chat in the list: open it, mark it read, pin it, edit or export it.
fn chat_items(app: &App, channel: ChannelId, manage: bool) -> Vec<MenuItem> {
    let mut items = vec![
        MenuItem::new(tr("Open")).icon(&icons::MESSAGE_SQUARE).on_select(move |s: &mut App| s.in_chat(channel, |_| {})),
    ];
    if app.core.unread(channel) > 0 {
        items.push(
            MenuItem::new(tr("Mark as read"))
                .icon(&icons::CHECK)
                .on_select(move |s: &mut App| s.mark_chat_read(channel)),
        );
    }
    items.push(pin_item(app, channel, tr("Pin"), tr("Unpin")));
    let group = app.core.channel(channel).is_some_and(|c| c.kind == rtveli_core::model::ChannelKind::Group);
    if manage && group {
        items.push(
            MenuItem::new(tr("Edit channel…"))
                .icon(&icons::PENCIL)
                .on_select(move |s: &mut App| s.in_chat(channel, App::edit_channel)),
        );
    }
    items.push(MenuItem::new(tr("Export chat…")).icon(&icons::FILE).on_select_tx(move |s: &mut App, tx| {
        s.in_chat(channel, |s| s.export_chat(tx));
    }));
    items
}

/// Pin or unpin a chat: `pin` and `unpin` say which, where it's said.
fn pin_item(app: &App, channel: ChannelId, pin: String, unpin: String) -> MenuItem {
    let pinned = app.is_pinned(channel);
    let (words, key, icon) =
        if pinned { (unpin, "menu-unpin", &icons::PIN_OFF) } else { (pin, "menu-pin", &icons::PIN) };
    MenuItem::new(words).key(key).icon(icon).on_select(move |s: &mut App| s.pin_chat(channel, !pinned))
}

/// An agent (in the list, or a channel's member): its chat, pinning that, its settings, pausing
/// it, its branch.
fn agent_items(app: &App, agent: AgentId, manage: bool) -> Vec<MenuItem> {
    let mut items = vec![MenuItem::new(tr("Open chat")).icon(&icons::MESSAGE_SQUARE).on_select(move |s: &mut App| {
        s.close_menu();
        s.open_agent(agent);
    })];
    items.push(
        MenuItem::new(tr("Ask on the side…"))
            .key("menu-aside")
            .icon(&icons::MESSAGE_CIRCLE_QUESTION)
            .on_select(move |s: &mut App| s.ask_on_the_side(agent)),
    );
    // Its direct chat is what's pinned, so the item says so.
    if let Some(channel) = app.core.direct_channel(agent) {
        items.push(pin_item(app, channel, tr("Pin chat"), tr("Unpin chat")));
    }
    if manage {
        items.push(MenuItem::new(tr("Edit agent…")).icon(&icons::PENCIL).on_select(move |s: &mut App| {
            s.close_menu();
            s.edit_agent(agent);
        }));
        let paused = app.core.is_paused(agent);
        items.push(MenuItem::new(if paused { tr("Resume") } else { tr("Pause") }).on_select(move |s: &mut App| {
            s.close_menu();
            s.pause_agent(agent, !paused);
        }));
        // In the open thread when it works there, else in the chat; off, saying why, while it can't.
        if let Some(session) = app.compact_session(agent) {
            let blocked = app.compact_blocked_briefly(&session);
            let (channel, thread) = (session.channel, session.thread);
            let mut item = MenuItem::new(tr("Compact its context"))
                .key("menu-compact")
                .icon(&icons::BRAIN)
                .disabled(blocked.is_some())
                .on_select(move |s: &mut App| s.compact_now(agent, channel, thread));
            if let Some(why) = blocked {
                item = item.description(why);
            }
            items.push(item);
        }
    }
    if app.core.branch_of(agent).is_some() {
        items.push(MenuItem::new(tr("Review changes")).icon(&icons::GIT_BRANCH).on_select(move |s: &mut App| {
            s.close_menu();
            s.open_changes(agent);
        }));
    }
    items
}

/// A workflow in the list: run it now, or edit it.
fn workflow_items(workflow: WorkflowId, manage: bool) -> Vec<MenuItem> {
    let mut items = Vec::new();
    if manage {
        items.push(
            MenuItem::new(tr("Run now"))
                .icon(&icons::WORKFLOW)
                .on_select(move |s: &mut App| s.run_workflow_now(workflow)),
        );
    }
    items.push(MenuItem::new(if manage { tr("Edit workflow…") } else { tr("Open") }).icon(&icons::PENCIL).on_select(
        move |s: &mut App| {
            s.close_menu();
            s.edit_workflow(workflow);
        },
    ));
    // Owners only, as the server's download is.
    if manage {
        items.push(
            MenuItem::new(tr("Export…"))
                .key("workflow-menu-export")
                .icon(&icons::DOWNLOAD)
                .on_select_tx(move |s: &mut App, tx| s.export_workflow(workflow, tx)),
        );
    }
    items
}

/// A step's card in the open workflow, for an owner (only owners get its menu): run from it, when
/// it can run now (the step panel says why when it can't), duplicate it, or remove it. A Run at
/// once or a Wait for all isn't duplicated alone: a copy without its partner can't be connected.
fn step_items(app: &App, serial: u32) -> Vec<MenuItem> {
    let Some(step) = app.workflow_editor.steps.iter().position(|s| s.serial == serial) else { return Vec::new() };
    let index = move |s: &App| s.workflow_editor.steps.iter().position(|st| st.serial == serial);
    let mut items = Vec::new();
    if app.offers_run_from(step) && app.run_from_why().is_none() {
        items.push(MenuItem::new(tr("Run from this step")).key("workflow-step-menu-run").icon(&icons::PLAY).on_select(
            move |s: &mut App| {
                if let Some(i) = index(s) {
                    s.run_from_step(i);
                }
            },
        ));
    }
    if !app.workflow_editor.alone_of_pair(step, &[step]) {
        items.push(
            MenuItem::new(tr("Duplicate step")).key("workflow-step-menu-duplicate").icon(&icons::COPY).on_select(
                |s: &mut App| {
                    s.close_menu();
                    s.duplicate_steps();
                },
            ),
        );
    }
    items.push(MenuItem::new(tr("Remove step")).key("workflow-step-menu-remove").icon(&icons::TRASH_2).on_select(
        move |s: &mut App| {
            s.close_menu();
            if let Some(i) = index(s) {
                s.remove_canvas_step(i);
            }
        },
    ));
    items
}

/// A task: its chat, its form, and where it stands.
fn task_items(app: &App, task: TaskId) -> Vec<MenuItem> {
    let Some(t) = app.core.tasks().iter().find(|t| t.id == task) else { return Vec::new() };
    let mut items = Vec::new();
    if let Some(channel) = t.spec.channel {
        items.push(
            MenuItem::new(tr("Open chat"))
                .icon(&icons::MESSAGE_SQUARE)
                .on_select(move |s: &mut App| s.in_chat(channel, |_| {})),
        );
    }
    items.push(MenuItem::new(tr("Edit task…")).icon(&icons::PENCIL).on_select(move |s: &mut App| {
        s.close_menu();
        s.edit_task(task);
    }));
    for status in TaskStatus::ALL.into_iter().filter(|&st| st != t.status) {
        let word = rtveli_i18n::trf("Move to {status}", &[("status", &super::plan::status_word(status))]);
        items.push(MenuItem::new(word).on_select(move |s: &mut App| {
            s.close_menu();
            s.move_task(task, status);
        }));
    }
    items
}

/// A provider on the rail: check it, list its models, or its settings.
fn provider_items(kind: ProviderKind, manage: bool) -> Vec<MenuItem> {
    let mut items = Vec::new();
    if manage && kind.is_program() {
        items.push(MenuItem::new(tr("Check sign-in")).icon(&icons::SHIELD_CHECK).on_select(move |s: &mut App| {
            s.close_menu();
            s.check_provider(kind);
        }));
        items.push(MenuItem::new(tr("List models")).icon(&icons::SPARKLES).on_select(move |s: &mut App| {
            s.close_menu();
            s.load_models(kind);
        }));
    }
    items.push(MenuItem::new(tr("Provider settings")).icon(&icons::SETTINGS).on_select(|s: &mut App| {
        s.close_menu();
        s.open_settings_tab(SettingsTab::Providers);
    }));
    items
}

/// A file: open it, or copy where it is.
fn file_items(path: &std::path::Path) -> Vec<MenuItem> {
    let open = path.to_path_buf();
    let copied = path.display().to_string();
    vec![
        MenuItem::new(tr("Open")).icon(&icons::EXTERNAL_LINK).on_select_tx(move |s: &mut App, tx| {
            s.close_menu();
            s.open_path(&open, tx);
        }),
        MenuItem::new(tr("Copy path")).icon(&icons::COPY).on_select_tx(move |s: &mut App, tx| {
            s.copy("copy-path".into(), &copied, tx);
        }),
    ]
}

/// A message's menu, while a right-click has it open: the same actions as its hover strip.
fn message(said: &Said, at: PointerPress, can_manage: bool, k: &Kit) -> Vec<El> {
    let said = said.clone();
    let anchor = said.anchor;
    let mut m = rune_kit::context_menu("message-menu", rune::el(), Some(at)).on_close(App::close_menu);
    if !said.text.is_empty() {
        let text = said.text.clone();
        let key = format!("copy-{}", anchor.0);
        m = m.item(
            rune_kit::MenuItem::new(tr("Copy"))
                .icon(&icons::COPY)
                .on_select_tx(move |s: &mut App, tx| s.copy(key.clone(), &text, tx)),
        );
        let quoted = said.text.clone();
        m = m.item(
            rune_kit::MenuItem::new(tr("Quote")).icon(&icons::QUOTE).on_select(move |s: &mut App| s.quote(&quoted)),
        );
    }
    if let Some(message) = said.reply {
        m = m.item(
            rune_kit::MenuItem::new(tr("Reply")).icon(&icons::REPLY).on_select(move |s: &mut App| s.reply_to(message)),
        );
    }
    if let Some(item) = said.thread.clone() {
        let (label, help) = super::message::thread_words(&item);
        let mut entry = rune_kit::MenuItem::new(label).key("menu-thread").icon(&icons::MESSAGES_SQUARE);
        entry = if item == ThreadItem::Nobody {
            entry.disabled(true).description(help)
        } else {
            entry.on_select(move |s: &mut App| s.reply_in_thread(item.clone()))
        };
        m = m.item(entry);
    }
    if let Some(again) = said.retry.clone() {
        m = m.item(
            rune_kit::MenuItem::new(tr("Ask again"))
                .icon(&icons::ROTATE_CCW)
                .on_select(move |s: &mut App| s.retry(again.clone())),
        );
    }
    if let Some(mine) = said.edit.clone() {
        m = m.item(
            rune_kit::MenuItem::new(tr("Edit"))
                .icon(&icons::PENCIL)
                .on_select(move |s: &mut App| s.begin_edit(anchor, &mine)),
        );
    }
    if can_manage && said.thread.is_some() {
        let last = said.last;
        m = m.item(
            rune_kit::MenuItem::new(tr("Fork from here"))
                .icon(&icons::GIT_BRANCH)
                .on_select(move |s: &mut App| s.fork_from(last)),
        );
    }
    super::style::menu_layer(m, rune_kit::Placement::BottomStart, k)
}
