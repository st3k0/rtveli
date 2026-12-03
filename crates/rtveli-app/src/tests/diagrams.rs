//! Diagrams and maths in agents' replies: a Mermaid fence draws as a diagram in place of its
//! source, Copy on it gives the source, one that can't be drawn shows as its code, and prices
//! stay text.

use rtveli_core::SessionEvent;
use rtveli_core::model::{MessageBody, MessageId};
use rune::Runtime;

use super::{preview, set};
use crate::app::App;
use crate::scenes;

/// Rusa's last reply.
fn reply(rt: &Runtime<App>) -> MessageId {
    let channel = rt.state.selected.unwrap_or_else(|| panic!("no chat open"));
    rt.state
        .core
        .messages(channel)
        .iter()
        .rfind(|m| matches!(m.body, MessageBody::Agent { .. }))
        .map(|m| m.id)
        .unwrap_or_else(|| panic!("no reply"))
}

/// Every text the reply shows, without the marks that keep numbers' direction (`$5` is set
/// apart as `\u{2066}$5\u{2069}`).
fn texts(rt: &Runtime<App>, id: MessageId) -> Vec<String> {
    let reply = format!("message-{}", id.0);
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.split('/').any(|part| part == reply))
        .filter_map(|e| e.text)
        .map(|t| t.replace(['\u{2066}', '\u{2069}'], ""))
        .collect()
}

/// The fenced blocks of the reply that drew as diagrams, by their place among its fences.
fn diagrams(rt: &Runtime<App>, id: MessageId) -> Vec<usize> {
    (0..8).filter(|n| rt.find(&format!("code-{}-{n}-diagram", id.0)).is_some()).collect()
}

#[test]
fn a_mermaid_fence_draws_as_a_diagram_instead_of_its_source() {
    let rt = preview(scenes::diagrams);
    let id = reply(&rt);
    assert_eq!(diagrams(&rt, id), vec![0, 1, 2], "the flowchart, the sequence and the state diagram");
    let shown = texts(&rt, id);
    for source in ["flowchart LR", "A[Guest picks a slot]", "sequenceDiagram", "Page->>Server", "stateDiagram-v2"] {
        assert!(!shown.iter().any(|t| t.contains(source)), "`{source}` isn't shown as text");
    }
    assert!(shown.iter().any(|t| t == "Guest picks a slot"), "the flowchart's node shows its label");
}

#[test]
fn copy_on_a_diagram_gives_its_source() {
    let mut rt = preview(scenes::diagrams);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let id = reply(&rt);
    super::press(&mut rt, &format!("code-{}-1-copy", id.0));
    let copied = clipboard.text().map(|t| t.to_string()).unwrap_or_default();
    assert!(copied.starts_with("sequenceDiagram\n  participant Page"), "{copied}");
    assert!(copied.contains("Server-->>Page: confirmed"), "{copied}");
    assert_eq!(rt.state.copied.as_deref(), Some(format!("code-{}-1", id.0).as_str()), "the button says Copied");
}

#[test]
fn a_diagram_that_cannot_be_drawn_shows_as_its_code_and_prices_stay_text() {
    let rt = preview(scenes::diagrams);
    let id = reply(&rt);
    let shown = texts(&rt, id);
    assert!(shown.iter().any(|t| t.contains("flowchat LR")), "the misspelt diagram shows its source: {shown:?}");
    assert_eq!(diagrams(&rt, id).len(), 3, "and isn't drawn");
    assert!(shown.iter().any(|t| t.contains("The deposit is still $5 to $10 depending on the day.")), "{shown:?}");
}

/// Each frame of a scroll moves the words holding a diagram, and layout says so: only a new width
/// may redraw the window, or every scroll frame would build it all again.
#[test]
fn scrolling_past_a_diagram_redraws_nothing() {
    let mut rt = preview(scenes::chat);
    let channel = rt.state.selected.unwrap_or_else(|| panic!("no chat open"));
    let rusa = rt.state.core.agents()[0].id;
    set(&mut rt, |app| {
        let core = app.core.local().unwrap_or_else(|| panic!("a local core"));
        let reply =
            "The booking flow:\n\n```mermaid\nflowchart TD\n  A[Slot] --> B[Hold] --> C[Pay] --> D[Confirmed]\n```\n";
        for event in
            [SessionEvent::MessageChunk(reply.into()), SessionEvent::TurnEnded { stop_reason: "end_turn".into() }]
        {
            core.apply_event(rusa, channel, event).unwrap_or_else(|e| panic!("{e}"));
        }
    });
    let frames = |rt: &mut Runtime<App>| {
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
    };
    frames(&mut rt);
    let id = reply(&rt);
    assert_eq!(diagrams(&rt, id), vec![0]);
    let widths = rt.state.diagram_widths.clone();
    assert!(widths.contains_key(&format!("code-{}", id.0)), "its width was measured: {widths:?}");

    // Over the conversation's margin, so no message comes under the pointer as it scrolls.
    let [left, top, _, height] = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("conversation"))
        .map(|e| e.rect)
        .unwrap_or_else(|| panic!("no conversation"));
    let (x, y) = (left + 4.0, top + height / 2.0);
    rt.check_live_only(false);
    // Leaving the end of the chat is news of its own (the jump button shows): past it, nothing is.
    rt.wheel(x, y, 60.0);
    frames(&mut rt);
    super::take_no_news(&mut rt);
    let before = rt.stats.commits;
    for _ in 0..10 {
        rt.wheel(x, y, 30.0);
        rt.frame(1.0 / 60.0);
    }
    frames(&mut rt);
    assert_eq!(rt.scroll_at_bottom("conversation"), Some(false), "the wheel scrolled");
    assert_eq!(rt.stats.commits, before, "no frame of the scroll built the window again");
    assert_eq!(rt.state.diagram_widths, widths);

    // Another chat's replies are measured afresh: the widths kept don't pile up.
    let dato = rt.state.core.agents()[1].id;
    let other = rt.state.core.direct_channel(dato).unwrap_or_else(|| panic!("no chat with Dato"));
    set(&mut rt, |app| app.open_channel(other));
    assert!(rt.state.diagram_widths.is_empty(), "{:?}", rt.state.diagram_widths);
}
