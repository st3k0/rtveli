//! A desktop client on a real server: the demo team, over HTTP and the events WebSocket.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use rtveli_core::model::{Author, ChannelId, MessageBody, Role};
use rtveli_core::{Command, Outcome, Place, Posted, Workspace};
use rtveli_remote::{Link, Remote, RemoteError};
use rtveli_server::test_support::{TestServer, demo_server};

fn connect(server: &TestServer, token: &str) -> (Remote, Arc<AtomicUsize>) {
    let wakes = Arc::new(AtomicUsize::new(0));
    let counter = wakes.clone();
    let link = Link::parse(&server.link(token)).unwrap();
    let remote = Remote::connect(
        link,
        Arc::new(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        }),
    )
    .unwrap();
    (remote, wakes)
}

/// Poll as a window would, until `done` holds.
fn wait(remote: &mut Remote, what: &str, done: impl Fn(&Remote) -> bool) {
    let start = Instant::now();
    while !done(remote) {
        assert!(start.elapsed() < Duration::from_secs(20), "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
        remote.poll();
    }
}

fn channel(remote: &Remote, name: &str) -> ChannelId {
    remote.channels().iter().find(|c| c.name() == name).unwrap().id
}

#[test]
fn a_member_works_with_the_team_from_another_computer() {
    let server = demo_server();
    let (mut remote, wakes) = connect(&server, &server.member);
    let Place::Server { address, me, problem } = remote.place() else { panic!("not a server") };
    assert_eq!((me.name.as_str(), me.role, problem), ("Lela", Role::Member, None));
    assert!(address.starts_with("127.0.0.1:"));
    assert!(!remote.place().can_manage());
    let names: Vec<&str> = remote.agents().iter().map(|a| a.name()).collect();
    assert_eq!(names, ["Nino", "Giorgi", "Tamar", "Levan", "Mariam", "Sopo"]);

    // The window shows #booking-app: its messages come, and a message gets an agent's answer.
    let booking = channel(&remote, "booking-app");
    remote.show(Some(booking));
    // The demo's history comes first.
    let before = remote.messages(booking).len();
    let giorgi = remote.agents().iter().find(|a| a.name() == "Giorgi").unwrap().id;
    let outcome = remote.execute(Command::send(booking, "@Giorgi fix the failing booking test"));
    assert_eq!(outcome.unwrap(), Outcome::Sent { to: vec![giorgi] });
    let mine = remote.messages(booking).iter().any(|m| matches!(&m.author, Author::Person(p) if p.name == "Lela"));
    assert!(mine, "the message shows at once, without waiting for the events");

    wait(&mut remote, "Giorgi's answer", |r| {
        r.messages(booking)[before..]
            .iter()
            .any(|m| m.author.agent() == Some(giorgi) && matches!(m.body, MessageBody::Agent { .. }))
            && !r.any_busy()
    });
    assert!(wakes.load(Ordering::SeqCst) > 0, "the events woke the window");

    // Members can't change what runs on the server; the server's reason comes back.
    let error = remote.execute(Command::DeleteAgent { agent: giorgi }).unwrap_err();
    assert_eq!(error.to_string(), "Only the workspace's owner can do that.");
}

#[test]
fn the_owner_manages_and_other_channels_load_when_shown() {
    let server = demo_server();
    let (mut remote, _) = connect(&server, &server.owner);
    assert!(remote.place().can_manage());
    let (booking, docs) = (channel(&remote, "booking-app"), channel(&remote, "docs"));
    remote.show(Some(booking));
    let before = remote.messages(booking).len();
    remote.execute(Command::send(booking, "Morning, team.")).unwrap();
    assert_eq!(remote.messages(booking).len(), before + 1);
    // Another channel: its messages load, and only the shown channel's are kept.
    remote.execute(Command::send(docs, "Docs day.")).unwrap();
    remote.show(Some(docs));
    assert!(remote.messages(booking).is_empty());
    assert!(
        remote.messages(docs).iter().any(|m| matches!(&m.body, MessageBody::User { text, .. } if text == "Docs day."))
    );

    let spec = rtveli_core::model::ChannelSpec {
        name: "on-call".into(),
        topic: "On call".into(),
        members: vec![],
        lead: None,
    };
    let Outcome::ChannelCreated(on_call) = remote.execute(Command::CreateChannel { spec }).unwrap() else { panic!() };
    assert_eq!(remote.channel(on_call).unwrap().spec.topic, "On call", "reads answer with the command's effect");
    assert!(remote.agents_folder().is_absolute());
}

/// The usage report comes from the server for the stretch asked for, with the one before it.
#[test]
fn the_usage_report_covers_the_days_asked_of_the_server() {
    use rtveli_core::model::UsageRange;
    let server = demo_server();
    let (mut remote, _) = connect(&server, &server.member);
    for (range, days) in [(UsageRange::Week, 7), (UsageRange::Month, 30), (UsageRange::Quarter, 90)] {
        let report = remote.usage_report(range).unwrap();
        assert_eq!(report.days.len(), days, "{range:?}");
        assert!(report.days.iter().all(|day| day.date.len() == 10), "each day has its date");
        assert!(report.previous.is_some(), "the server says what the stretch before spent");
    }
}

/// An owner invites someone, whose link then signs them in, and removes them, which stops it.
/// Members see the team but can't change it.
#[test]
fn owners_invite_and_remove_people() {
    let server = demo_server();
    let (mut owner, _) = connect(&server, &server.owner);
    let names = |r: &mut Remote| r.team().iter().map(|p| p.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&mut owner).len(), 2);

    let (gio, link) = owner.invite_member("Gio").unwrap();
    assert_eq!((gio.name.as_str(), gio.role), ("Gio", Role::Member));
    assert!(link.starts_with(&format!("{}/#token=", server.url)), "{link}");
    assert!(names(&mut owner).contains(&"Gio".to_string()));
    let joined = Remote::connect(Link::parse(&link).unwrap(), Arc::new(|| {})).unwrap();
    assert_eq!(joined.place().me().map(|p| p.name.as_str()), Some("Gio"));

    let (mut member, _) = connect(&server, &server.member);
    assert!(names(&mut member).contains(&"Gio".to_string()), "members see who's here");
    assert!(member.invite_member("Mariam").is_err());
    assert!(member.remove_member(gio.id).is_err());

    owner.remove_member(gio.id).unwrap();
    assert!(!names(&mut owner).contains(&"Gio".to_string()));
    wait(&mut member, "the member's list to follow", |r| r.team().iter().all(|p| p.name != "Gio"));
    assert!(Remote::connect(Link::parse(&link).unwrap(), Arc::new(|| {})).is_err(), "their link stops working");
    assert!(owner.invite_member("  ").is_err(), "a name is needed");
}

#[test]
fn bad_links_and_old_tokens_are_refused() {
    let server = demo_server();
    let link = Link::parse(&server.link("0123abcd")).unwrap();
    match Remote::connect(link, Arc::new(|| {})) {
        Err(RemoteError::Refused(reason)) => assert!(reason.contains("no longer works"), "{reason}"),
        other => panic!("expected a refusal, got {:?}", other.err()),
    }
    let nowhere = Link::parse("http://127.0.0.1:1/#token=ab").unwrap();
    assert!(matches!(Remote::connect(nowhere, Arc::new(|| {})), Err(RemoteError::Unreachable { .. })));
}

#[test]
fn posted_messages_show_at_once_and_merged_changes_match_the_server() {
    let server = demo_server();
    let (mut remote, _) = connect(&server, &server.member);
    let booking = channel(&remote, "booking-app");
    remote.show(Some(booking));
    let before = remote.messages(booking).len();
    let giorgi = remote.agents().iter().find(|a| a.name() == "Giorgi").unwrap().id;

    let text = "@Giorgi fix the failing booking test";
    let Posted::Pending(ticket) = remote.post(Command::send(booking, text)) else {
        panic!("a server's commands don't block")
    };
    let mine = |r: &Remote| {
        r.messages(booking).iter().filter(|m| matches!(&m.body, MessageBody::User { text: t, .. } if t == text)).count()
    };
    assert_eq!(mine(&remote), 1, "it shows before the server answers");

    let mut answered = None;
    wait(&mut remote, "the answer and Giorgi's reply", |r| {
        r.messages(booking)[before..]
            .iter()
            .any(|m| m.author.agent() == Some(giorgi) && matches!(m.body, MessageBody::Agent { .. }))
            && !r.any_busy()
    });
    for (t, answer) in remote.answers() {
        if t == ticket {
            answered = Some(answer);
        }
    }
    assert_eq!(answered.unwrap().unwrap(), Outcome::Sent { to: vec![giorgi] });
    assert_eq!(mine(&remote), 1, "the server's copy replaced the one shown while sending");

    // What came in as changes adds up to what the server has.
    let http = ureq::Agent::config_builder().http_status_as_error(false).build();
    let http: ureq::Agent = http.into();
    let full: rtveli_core::ChannelMessages = http
        .get(format!("{}/api/channels/{}", server.url, booking.0))
        .header("Authorization", format!("Bearer {}", server.member))
        .call()
        .unwrap()
        .body_mut()
        .read_json()
        .unwrap();
    assert_eq!(remote.messages(booking), full.messages.as_slice());
}

/// A channel longer than what's sent at first: its older messages come a page at a time, in
/// front, and stay while new ones arrive.
#[test]
fn older_messages_load_a_page_at_a_time() {
    // It sends hundreds of messages at once, on purpose.
    let server = rtveli_server::test_support::demo_server_with(rtveli_server::limits::Rates::unlimited());
    let (mut remote, _) = connect(&server, &server.owner);
    // A channel of its own, which starts empty, unlike the demo's.
    let booking = channel(&remote, "booking-app");
    let spec =
        rtveli_core::model::ChannelSpec { name: "notes".into(), topic: String::new(), members: vec![], lead: None };
    let Outcome::ChannelCreated(notes) = remote.execute(Command::CreateChannel { spec }).unwrap() else { panic!() };
    for i in 0..420 {
        remote.execute(Command::send(notes, format!("note {i}"))).unwrap();
    }
    remote.show(Some(booking));
    remote.show(Some(notes));
    let first = |r: &Remote| r.messages(notes).first().and_then(|m| m.body.text()).unwrap_or_default().to_string();
    assert_eq!(remote.messages(notes).len(), 300);
    assert_eq!(first(&remote), "note 120");
    assert!(remote.has_earlier(notes));

    assert_eq!(remote.load_earlier(notes).unwrap(), 100);
    assert_eq!((remote.messages(notes).len(), first(&remote)), (400, "note 20".to_string()));
    assert_eq!(remote.load_earlier(notes).unwrap(), 20);
    assert_eq!(first(&remote), "note 0");
    assert!(!remote.has_earlier(notes));

    remote.execute(Command::send(notes, "one more")).unwrap();
    wait(&mut remote, "the new message", |r| r.messages(notes).iter().any(|m| m.body.text() == Some("one more")));
    assert_eq!(first(&remote), "note 0", "what was loaded stays");
    assert!(!remote.has_earlier(booking), "only the shown channel pages");
}

/// Attachments come to this computer: a picture in the background (waking the window), a file
/// on demand. The server's own path for them is never used, even with the server on this Mac.
#[test]
fn attachments_are_brought_here_to_show_and_open() {
    let server = demo_server();
    let (mut owner, _) = connect(&server, &server.owner);
    let (mut member, wakes) = connect(&server, &server.member);
    let picture = owner.attach("shot.png", b"\x89PNG not really").unwrap();
    let notes = owner.attach("notes.txt", b"ship it on Friday").unwrap();
    assert!(picture.path.is_file(), "the server keeps it (here, on this Mac)");

    assert_eq!(member.attachment_local(&picture), None, "not the server's path");
    let before = wakes.load(Ordering::SeqCst);
    member.fetch_attachment(&picture);
    wait(&mut member, "the picture to come", |r| r.attachment_local(&picture).is_some());
    let local = member.attachment_local(&picture).unwrap();
    assert_ne!(local, picture.path);
    assert_eq!(std::fs::read(&local).unwrap(), b"\x89PNG not really");
    assert!(local.ends_with("shot.png"), "{local:?}");
    assert!(wakes.load(Ordering::SeqCst) > before, "the window was woken");

    let file = member.attachment_file(&notes).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "ship it on Friday");

    let gone = rtveli_core::model::Attachment { id: rtveli_core::model::AttachmentId(9_999), ..notes };
    assert!(member.attachment_file(&gone).is_err());
}

#[test]
fn a_threads_messages_come_off_the_window_thread_and_its_sends_show_in_it() {
    let server = demo_server();
    let (mut remote, _) = connect(&server, &server.member);
    let giorgi = remote.agents().iter().find(|a| a.name() == "Giorgi").unwrap().id;
    let direct = remote.direct_channel(giorgi).unwrap();
    remote.show(Some(direct));
    let start = Command::StartThread {
        channel: direct,
        parent: None,
        agent: None,
        text: "Look at the bookings".into(),
        attachments: Vec::new(),
    };
    let Outcome::ThreadStarted(thread) = remote.execute(start).unwrap() else { panic!("no thread") };
    wait(&mut remote, "the thread to settle", |r| {
        r.thread(thread).is_some_and(|t| t.state == rtveli_core::model::ThreadState::Done)
    });

    // Showing it asks the fetcher; nothing is fetched on the window's thread.
    remote.show_thread(Some(thread));
    assert!(remote.thread_messages(thread).is_empty(), "nothing yet: it comes with a wake");
    wait(&mut remote, "the thread's messages", |r| {
        r.thread_messages(thread).iter().any(|m| matches!(m.body, MessageBody::Agent { .. }))
    });
    let before = remote.thread_messages(thread).len();

    // A message sent in the thread shows there at once, never in the chat, and once only.
    let send = Command::Send {
        channel: direct,
        text: "And the cellar ones".into(),
        attachments: Vec::new(),
        reply_to: None,
        model: None,
        plan: false,
        thread: Some(thread),
    };
    assert!(matches!(remote.post(send), Posted::Pending(_)));
    let is_mine = |m: &rtveli_core::model::Message| m.body.text() == Some("And the cellar ones");
    assert!(remote.thread_messages(thread).iter().any(is_mine));
    assert!(!remote.messages(direct).iter().any(is_mine));
    wait(&mut remote, "the server's copy", |r| {
        let copies: Vec<_> = r.thread_messages(thread).iter().filter(|m| is_mine(m)).collect();
        copies.len() == 1 && copies[0].id.0 < i64::MAX / 2 && !r.any_busy()
    });
    assert!(remote.thread_messages(thread).len() > before, "merged by id onto what was held");
    assert!(!remote.messages(direct).iter().any(is_mine));
}

#[test]
fn a_thread_deleted_while_shown_closes_and_the_state_keeps_coming() {
    let server = demo_server();
    let (mut remote, _) = connect(&server, &server.owner);
    let giorgi = remote.agents().iter().find(|a| a.name() == "Giorgi").unwrap().id;
    let direct = remote.direct_channel(giorgi).unwrap();
    remote.show(Some(direct));
    let start = Command::StartThread {
        channel: direct,
        parent: None,
        agent: None,
        text: "Look at the bookings".into(),
        attachments: Vec::new(),
    };
    let Outcome::ThreadStarted(thread) = remote.execute(start).unwrap() else { panic!("no thread") };
    remote.show_thread(Some(thread));
    wait(&mut remote, "the thread to settle", |r| {
        r.thread(thread).is_some_and(|t| t.state == rtveli_core::model::ThreadState::Done)
            && !r.thread_messages(thread).is_empty()
    });

    remote.execute(Command::DeleteThread { thread }).unwrap();
    wait(&mut remote, "the thread to go", |r| r.thread(thread).is_none() && r.thread_messages(thread).is_empty());
    // The state goes on updating: a new message in the chat gets its answer.
    let said = |r: &Remote| {
        r.messages(direct)
            .iter()
            .filter(|m| m.author.agent() == Some(giorgi) && matches!(m.body, MessageBody::Agent { .. }))
            .count()
    };
    let before = said(&remote);
    remote.execute(Command::send(direct, "Thanks")).unwrap();
    wait(&mut remote, "the answer", |r| said(r) > before && !r.any_busy());
    assert!(matches!(remote.place(), Place::Server { problem: None, .. }));
}
