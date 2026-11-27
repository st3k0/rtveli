//! Scenes with threads: lines under the message they started from, reports folded into one
//! card, the thread pane, the strip with an agent in several threads, and a narrow window.

use rtveli_core::model::{AgentId, ChannelId, ChannelSpec, MessageId, ThreadId, ToolStatus};
use rtveli_core::{Command, Outcome, SessionEvent};

use super::{core, event, say, team_of_two, tool};
use crate::app::App;

/// #harvest, where Rusa split the work: two threads done (their reports fold into one card),
/// one at work, and one waiting its turn under a later message of yours.
pub fn threads(app: &mut App) {
    let Some((harvest, rusa, _)) = split_work(app) else { return };
    // The thread line and the strip show what's under way; the chat's own message box is empty.
    app.open_channel(harvest);
    let _ = rusa;
}

/// The thread at work, open beside the chat.
pub fn thread_pane(app: &mut App) {
    let Some((_, _, working)) = split_work(app) else { return };
    app.show_thread(working);
    app.thread.composer = rune::TextEdit::new("Keep the old test names");
}

/// The same thread in a narrow window, where it takes the chat's place.
pub fn thread_narrow(app: &mut App) {
    thread_pane(app);
}

/// The work split into threads: (#harvest, Rusa, the thread at work).
fn split_work(app: &mut App) -> Option<(ChannelId, AgentId, ThreadId)> {
    let (rusa, dato) = team_of_two(app);
    let spec = ChannelSpec {
        name: "harvest".into(),
        topic: "Open the autumn bookings by Friday".into(),
        members: vec![rusa, dato],
        lead: Some(rusa),
    };
    let Ok(Outcome::ChannelCreated(harvest)) = app.core.execute(Command::CreateChannel { spec }) else {
        panic!("preview channel")
    };
    app.open_channel(harvest);
    // Preview sessions first, so messages don't start real ones.
    event(app, rusa, harvest, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
    event(app, dato, harvest, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
    say(app, harvest, "Ship the autumn bookings: fix the CSV export, update the docs and add a test.");
    let plan = "Three pieces that don't touch each other, so they run side by side in threads.";
    event(app, rusa, harvest, SessionEvent::MessageChunk(plan.into()));
    event(app, rusa, harvest, SessionEvent::TurnEnded { stop_reason: "end_turn".into() });
    let parent = app.core.messages(harvest).iter().rev().find(|m| m.author.agent() == Some(rusa)).map(|m| m.id)?;

    let csv = start(app, harvest, parent, rusa, "Fix the CSV export");
    answer(app, rusa, csv, "Export now quotes fields with commas, and a test covers it.");
    let docs = start(app, harvest, parent, dato, "Update the docs for the new export");
    answer(app, dato, docs, "The export page shows quoted fields now, with an example.");
    let test = start(app, harvest, parent, rusa, "Add a test for the last slot of the day");
    thread_event(app, rusa, test, SessionEvent::MessageChunk("The boundary first: 18:00 is the last slot.".into()));
    thread_event(app, rusa, test, tool("t1", "Run `cargo test booking`", "execute", ToolStatus::InProgress, vec![]));

    say(app, harvest, "@Rusa then check the group bookings page on a phone.");
    let later = app.core.messages(harvest).iter().rev().find(|m| m.author.agent().is_none()).map(|m| m.id)?;
    start(app, harvest, later, rusa, "Check the group bookings page on a phone");
    Some((harvest, rusa, test))
}

/// A thread on a preview session, so no agent program starts.
fn start(app: &mut App, channel: ChannelId, parent: MessageId, agent: AgentId, text: &str) -> ThreadId {
    match core(app).start_preview_thread(channel, parent, agent, text) {
        Ok(thread) => thread,
        Err(e) => panic!("preview thread: {e}"),
    }
}

/// The agent answers in the thread and its run ends: it reports back to the chat.
fn answer(app: &mut App, agent: AgentId, thread: ThreadId, said: &str) {
    thread_event(app, agent, thread, SessionEvent::MessageChunk(said.into()));
    thread_event(app, agent, thread, SessionEvent::TurnEnded { stop_reason: "end_turn".into() });
}

fn thread_event(app: &mut App, agent: AgentId, thread: ThreadId, event: SessionEvent) {
    if let Err(e) = core(app).apply_thread_event(agent, thread, event) {
        panic!("preview thread event: {e}");
    }
}
