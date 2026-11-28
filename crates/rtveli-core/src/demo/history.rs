//! The demo's history: what each channel, thread and direct message already holds, put in at
//! times over the last three days so the day dividers show. No agent runs for any of it and no
//! session is made, so the agents' first real turns start fresh.
//!
//! What agents say here is their own writing, as the scripted agent's replies are, so it isn't
//! translated. Every diagram and formula in it must draw on the desktop and on the server: the
//! server's render tests draw each one.

use std::path::Path;

use rtveli_model::{
    AgentId, AgentRef, Answer, Author, ChannelId, ChatThread, FileEdit, MessageBody, MessageId, PlanState, PlanStep,
    Run, RunId, RunStatus, RunStep, RunTrigger, StepId, StepOutcome, ThreadId, ThreadOutcome, Timestamp, ToolCall,
    ToolStatus, WorkflowId,
};

use super::{Crew, Rooms};
use crate::{Core, CoreError};

const MINUTE: i64 = 60_000;
const DAY: i64 = 24 * 60 * MINUTE;
/// The local hour a past day's messages start at: working hours.
const WORKDAY_STARTS: i8 = 10;
/// Today's messages start this long before now, so they're all a few minutes old.
const TODAY_SPAN: i64 = 60 * MINUTE;
/// How many days back the history goes.
const DAYS: usize = 3;

/// When: (days ago, minutes into that day's stretch).
type When = (i64, i64);

/// Where: a main chat, or a thread in one.
#[derive(Clone, Copy)]
struct Place {
    channel: ChannelId,
    thread: Option<ThreadId>,
}

fn chat(channel: ChannelId) -> Place {
    Place { channel, thread: None }
}

struct History<'a> {
    core: &'a mut Core,
    /// Where each day's stretch starts, from today back.
    starts: [i64; DAYS],
    /// Who the person writing is: the server's owner, or the person at this computer.
    you: Author,
    /// Where the agents work, for the paths their edits name.
    folder: &'a Path,
}

impl History<'_> {
    fn at(&self, (day, minute): When) -> Timestamp {
        let start = usize::try_from(day).ok().and_then(|d| self.starts.get(d)).copied().unwrap_or_default();
        Timestamp(start + minute * MINUTE)
    }

    fn author(&self, agent: AgentId) -> Author {
        let name = self.core.agent(agent).map(|a| a.name().to_string()).unwrap_or_default();
        Author::Agent(AgentRef { id: agent, name })
    }

    fn put(&mut self, place: Place, when: When, author: Author, body: MessageBody) -> Result<MessageId, CoreError> {
        let at = self.at(when);
        self.core.seed_message(place.channel, place.thread, author, body, at)
    }

    fn user(&mut self, place: Place, when: When, text: &str) -> Result<MessageId, CoreError> {
        let you = self.you.clone();
        self.put(place, when, you, MessageBody::user(text))
    }

    fn says(&mut self, place: Place, when: When, agent: AgentId, text: &str) -> Result<MessageId, CoreError> {
        let author = self.author(agent);
        self.put(place, when, author, MessageBody::Agent { text: text.into() })
    }

    fn does(&mut self, place: Place, when: When, agent: AgentId, call: ToolCall) -> Result<MessageId, CoreError> {
        let author = self.author(agent);
        self.put(place, when, author, MessageBody::Tool(call))
    }

    fn by(&mut self, place: Place, when: When, agent: AgentId, body: MessageBody) -> Result<MessageId, CoreError> {
        let author = self.author(agent);
        self.put(place, when, author, body)
    }

    fn system(&mut self, place: Place, when: When, body: MessageBody) -> Result<MessageId, CoreError> {
        self.put(place, when, Author::System, body)
    }

    /// A file in `agent`'s folder, as agents name the files they change.
    fn path(&self, agent: &str, file: &str) -> String {
        self.folder.join(agent).join(file).to_string_lossy().into_owned()
    }

    /// The report a thread's first run puts in the main chat, from its last answer.
    fn report(&mut self, when: When, thread: ThreadId, agent: AgentId, last: &str) -> Result<MessageId, CoreError> {
        let t = self.core.thread(thread).cloned().ok_or(CoreError::NoSuchThread)?;
        let body = MessageBody::ThreadReport {
            thread,
            title: t.title,
            summary: ChatThread::summary_from(last),
            outcome: ThreadOutcome::Done,
        };
        self.by(chat(t.channel), when, agent, body)
    }
}

fn run(id: &str, command: &str, ok: bool, output: &str) -> ToolCall {
    ToolCall {
        call_id: id.into(),
        title: format!("Run `{command}`"),
        kind: "execute".into(),
        status: if ok { ToolStatus::Completed } else { ToolStatus::Failed },
        edits: Vec::new(),
        input: Some(command.into()),
        output: Some(output.into()),
    }
}

fn read(id: &str, what: &str) -> ToolCall {
    ToolCall {
        call_id: id.into(),
        title: format!("Read {what}"),
        kind: "read".into(),
        status: ToolStatus::Completed,
        ..ToolCall::default()
    }
}

fn edit(id: &str, file: &str, path: String, old: Option<&str>, new: &str) -> ToolCall {
    ToolCall {
        call_id: id.into(),
        title: format!("Edit {file}"),
        kind: "edit".into(),
        status: ToolStatus::Completed,
        edits: vec![FileEdit::texts(path, old, new)],
        ..ToolCall::default()
    }
}

/// [`WORKDAY_STARTS`] o'clock `day` days before `now`, in the computer's time zone.
fn working_hours(tz: &jiff::tz::TimeZone, now: i64, day: usize) -> Option<i64> {
    let today = jiff::Timestamp::from_millisecond(now).ok()?.to_zoned_datetime(tz.clone()).date();
    let date = today.checked_sub(jiff::Span::new().days(i64::try_from(day).ok()?)).ok()?;
    let time = date.at(WORKDAY_STARTS, 0, 0, 0);
    Some(tz.to_ambiguous_zoned_datetime(time).compatible().ok()?.timestamp().as_millisecond())
}

pub(super) fn write(
    core: &mut Core,
    crew: &Crew,
    rooms: &Rooms,
    release: WorkflowId,
    folder: &Path,
    you: Author,
) -> Result<(), CoreError> {
    let now = Timestamp::now().0;
    let starts = std::array::from_fn(|day| match day {
        0 => now - TODAY_SPAN,
        day => working_hours(core.time_zone(), now, day).unwrap_or(now - day as i64 * DAY - 4 * TODAY_SPAN),
    });
    let mut h = History { core, starts, you, folder };
    start_here(&mut h, crew, rooms)?;
    booking_app(&mut h, crew, rooms)?;
    analytics(&mut h, crew, rooms)?;
    docs(&mut h, crew, rooms)?;
    ops(&mut h, crew, rooms, release)?;
    direct(&mut h, crew)
}

pub(crate) const WELCOME: &str = "**Welcome to the demo.** We're all scripted agents: we answer like teammates, run \
tools, hand work on and ask before anything risky, but nothing leaves this computer and no plan is spent.

What's in each channel, and what to try there:

- **#booking-app**: a fix with its diff, a handoff, a review and two threads. Try: `@Giorgi fix the failing booking \
test, then get Tamar to review`, or approve my plan for group deposits.
- **#analytics**: weekly numbers with formulas and charts, and a forecast in a thread. Try: `@Levan draw a gantt chart`
- **#docs**: a guide with diagrams, and a question already answered. Try: `@Mariam ask me a question`
- **#ops**: a release that went through an approval and a deploy. Try: run the **Release** workflow and approve it.
- **Direct messages** with Levan and Mariam.

Any of us answers `diagram`, `formula`, `table`, `question` or `long` (a slower turn, to try Stop, steering and the \
queue). The **Workflows** page has one of each kind of step, the **Tasks** board has work in every column, and \
**Memory** has what we keep in mind.";

pub(crate) const SHOWCASE: &str = r#"## Everything a message can show

**Bold**, *italic*, `inline code`, and a [link to Mermaid's guide](https://mermaid.js.org/intro/).

```rust
fn fits(&self, tasting: &Tasting) -> bool {
    tasting.ends_at <= self.closes_at
}
```

| Cellar | Seats | Booked |
|---|---:|---:|
| Tsinandali | 24 | 21 |
| Kvareli | 16 | 9 |
| Sighnaghi | 12 | 12 |

- [x] The last slot of the day can be booked
- [ ] Deposits for groups of eight or more

> Wine is bottled poetry. (Robert Louis Stevenson)

A tasting fills at $r = \frac{b}{s}$ bookings per seat, and the week's average is

$$\bar{x} = \frac{1}{n} \sum_{i=1}^{n} x_i$$

```mermaid
flowchart LR
    A[Guest picks a slot] --> B{Seats left?}
    B -->|Yes| C[Booking confirmed]
    B -->|No| D[Waiting list]
```"#;

fn start_here(h: &mut History<'_>, crew: &Crew, rooms: &Rooms) -> Result<(), CoreError> {
    let here = chat(rooms.start);
    h.says(here, (2, 0), crew.nino, WELCOME)?;
    h.says(here, (2, 1), crew.nino, SHOWCASE)?;
    Ok(())
}

const FIXED: &str = "Fixed. The booking check used `<` where it needed `<=`, so a tasting ending exactly at closing \
time was refused. `cargo test booking` passes now.";
const REVIEW_TASK: &str =
    "Review the booking fix in `src/booking.rs` (`<` became `<=`). Run the tests and reply with your verdict.";
const FLAKY_DONE: &str = "Done: the test now checks that `closes_at` is 22:00 before booking the last slot, and 50 \
runs in a row pass.";

fn booking_app(h: &mut History<'_>, crew: &Crew, rooms: &Rooms) -> Result<(), CoreError> {
    let main = chat(rooms.booking);
    let booking_rs = h.path("Giorgi", "src/booking.rs");
    h.user(
        main,
        (2, 10),
        "@Giorgi the last tasting of the day can't be booked. Can you fix it, then get Tamar to review?",
    )?;
    h.does(
        main,
        (2, 11),
        crew.giorgi,
        run(
            "f1",
            "cargo test booking",
            false,
            "running 1 test\ntest booking::last_slot ... FAILED\n\nassertion failed: day.fits(&last_tasting)\n\n\
             test result: FAILED. 0 passed; 1 failed",
        ),
    )?;
    h.does(
        main,
        (2, 12),
        crew.giorgi,
        edit(
            "f2",
            "src/booking.rs",
            booking_rs,
            Some("fn fits(&self, tasting: &Tasting) -> bool {\n    tasting.ends_at < self.closes_at\n}\n"),
            "fn fits(&self, tasting: &Tasting) -> bool {\n    tasting.ends_at <= self.closes_at\n}\n",
        ),
    )?;
    h.does(
        main,
        (2, 13),
        crew.giorgi,
        run(
            "f3",
            "cargo test booking",
            true,
            "running 1 test\ntest booking::last_slot ... ok\n\ntest result: ok. 1 passed",
        ),
    )?;
    let fix = h.says(main, (2, 13), crew.giorgi, FIXED)?;
    let tamar = AgentRef { id: crew.tamar, name: "Tamar".into() };
    h.by(main, (2, 14), crew.giorgi, MessageBody::Handoff { to: tamar, task: REVIEW_TASK.into(), branch: None })?;
    h.does(main, (2, 15), crew.tamar, read("v1", "src/booking.rs"))?;
    h.does(
        main,
        (2, 15),
        crew.tamar,
        run("v2", "cargo test", true, "running 58 tests\n...\ntest result: ok. 58 passed; 0 failed"),
    )?;
    let approved = h.says(
        main,
        (2, 16),
        crew.tamar,
        "**Approved.** `fits` now uses `<=`, so a tasting that ends exactly at closing time is accepted, and the \
         tests pass.\n\nOne suggestion: add a test for the last slot of the day, so this can't come back.",
    )?;

    // Yesterday: a thread on the fix, about a test that fails now and then, settled and reported.
    let flaky = h.core.seed_thread(
        rooms.booking,
        fix,
        crew.giorgi,
        "The last-slot test fails now and then",
        Some(ThreadOutcome::Done),
    )?;
    let thread = Place { channel: rooms.booking, thread: Some(flaky) };
    h.user(thread, (1, 10), "@Giorgi `booking::last_slot` failed once on CI after this. Is it flaky?")?;
    h.says(
        thread,
        (1, 12),
        crew.giorgi,
        "Yes, and it's a race, not the fix: the test builds the day from the clock, so a run that crosses midnight \
         sees the next day's closing time. I'll pin the date in the test.",
    )?;
    let tests_rs = h.path("Giorgi", "tests/booking.rs");
    h.does(
        thread,
        (1, 13),
        crew.giorgi,
        edit(
            "t1",
            "tests/booking.rs",
            tests_rs,
            Some("    let day = Day::today();\n"),
            "    let day = Day::on(date(2026, 9, 14));\n",
        ),
    )?;
    h.does(thread, (1, 14), crew.giorgi, run("t2", "cargo test last_slot", true, "50 runs: 50 passed"))?;
    h.says(
        thread,
        (1, 16),
        crew.tamar,
        "Pinning the date is right. Could you also check the closing time itself, so a change to opening hours \
         fails loudly rather than now and then?",
    )?;
    h.says(thread, (1, 18), crew.giorgi, FLAKY_DONE)?;
    h.report((1, 19), flaky, crew.giorgi, FLAKY_DONE)?;

    // Today: Nino's plan for group deposits, waiting for a yes.
    h.user(main, (0, 30), "@Nino plan the deposits for group tastings")?;
    h.does(main, (0, 31), crew.nino, read("p1", "the booking code"))?;
    let steps = [
        "Add a deposit field to group bookings in `src/booking.rs`",
        "Charge it when a group of eight or more books",
        "Refund it when the cellar cancels",
        "Test all three, then hand the review to Tamar",
    ];
    h.by(
        main,
        (0, 32),
        crew.nino,
        MessageBody::Plan {
            text: "Take deposits for group tastings of eight or more".into(),
            steps: steps.into_iter().map(PlanStep::new).collect(),
            state: PlanState::Proposed,
            by: None,
        },
    )?;
    h.says(
        main,
        (0, 33),
        crew.nino,
        "Here's how I'd do it. I've put the plan up for approval, and I'll wait for a yes before changing anything.",
    )?;

    // A thread on Tamar's review that waits for an answer: open, with nothing running.
    let buffer = h.core.seed_thread(rooms.booking, approved, crew.tamar, "A buffer before closing time?", None)?;
    let thread = Place { channel: rooms.booking, thread: Some(buffer) };
    h.user(thread, (0, 40), "@Tamar should we also stop bookings that end just before closing?")?;
    h.by(
        thread,
        (0, 41),
        crew.tamar,
        MessageBody::Question {
            text: "Do the cellars want a buffer before closing time? If so, how long?".into(),
            options: vec!["No buffer".into(), "15 minutes".into(), "30 minutes".into()],
            answer: None,
        },
    )?;
    Ok(())
}

pub(crate) const WEEKLY_NUMBERS: &str = r#"## Week 37 in numbers

**312 bookings** across the three cellars, up from 268 the week before.

The mean party was $\bar{x} = 4.2$ guests, with a standard deviation of $s = 1.9$:

$$s = \sqrt{\frac{1}{n-1} \sum_{i=1}^{n} (x_i - \bar{x})^2}$$

Growth on the week before:

$$g = \frac{b_{37} - b_{36}}{b_{36}} = \frac{312 - 268}{268} \approx 16.4\%$$

The season so far, over $n = 9$ weeks: $\sum_{w=29}^{37} b_w = 2184$ bookings."#;

pub(crate) const PIE: &str = r#"Bookings by cellar:

```mermaid
pie
    title Bookings by cellar, week 37
    "Tsinandali" : 148
    "Kvareli" : 97
    "Sighnaghi" : 67
```"#;

pub(crate) const SEASON: &str = r#"The harvest season, as planned:

```mermaid
gantt
    title Harvest season
    dateFormat YYYY-MM-DD
    section Vineyard
    Picking :done, pick, 2026-09-01, 21d
    Pressing :active, press, after pick, 10d
    section Cellar
    Fermentation :ferm, after press, 14d
    Open tastings :taste, 2026-09-15, 30d
```

And how a booking goes through the app:

```mermaid
sequenceDiagram
    participant G as Guest
    participant A as Booking app
    participant C as Cellar
    G->>A: Pick a tasting slot
    A->>C: Seats left?
    C-->>A: Three seats
    A-->>G: Booking confirmed
```"#;

pub(crate) const FORECAST: &str = r#"About 328 bookings in week 38, from a straight line through the last nine weeks:

$$\hat{y} = \beta_0 + \beta_1 x$$

with $\beta_0 = 182$ and $\beta_1 = 14.6$ bookings a week, so week 38 ($x = 10$) comes out at $\hat{y} = 182 + 14.6 \times 10 \approx 328$.

How sure: the line explains most of the trend ($R^2 = 0.91$), and a 95% interval runs from about 300 to 356. An early frost would move it more than that."#;

fn analytics(h: &mut History<'_>, crew: &Crew, rooms: &Rooms) -> Result<(), CoreError> {
    let main = chat(rooms.analytics);
    h.user(main, (1, 0), "@Levan how did last week go?")?;
    h.does(main, (1, 1), crew.levan, read("n1", "bookings.csv"))?;
    let numbers = h.says(main, (1, 2), crew.levan, WEEKLY_NUMBERS)?;
    h.says(main, (1, 3), crew.levan, PIE)?;
    h.user(main, (1, 20), "@Levan lay out the harvest season, and how a booking goes through the app.")?;
    h.says(main, (1, 22), crew.levan, SEASON)?;

    let forecast = h.core.seed_thread(
        rooms.analytics,
        numbers,
        crew.levan,
        "Forecast for next week",
        Some(ThreadOutcome::Done),
    )?;
    let thread = Place { channel: rooms.analytics, thread: Some(forecast) };
    h.user(thread, (1, 30), "@Levan what do you expect next week?")?;
    h.does(
        thread,
        (1, 31),
        crew.levan,
        run("n2", "python fit.py --weeks 29-37", true, "intercept 182.0\nslope 14.6\nr2 0.91"),
    )?;
    h.says(thread, (1, 32), crew.levan, FORECAST)?;
    h.report((1, 33), forecast, crew.levan, FORECAST)?;
    Ok(())
}

pub(crate) const GUIDE: &str = r#"# How bookings work (draft)

A booking moves through a few states:

```mermaid
stateDiagram-v2
    [*] --> Held
    Held --> Released : timed out
    Held --> Confirmed : paid
    Confirmed --> Tasted
    Confirmed --> Cancelled : cancelled
```

And the data behind it:

```mermaid
erDiagram
    GUEST ||--o{ BOOKING : makes
    BOOKING }o--|| TASTING : reserves
    TASTING }o--|| CELLAR : at
```

It's in `docs/bookings.md`. One thing to settle first: the question below."#;

fn docs(h: &mut History<'_>, crew: &Crew, rooms: &Rooms) -> Result<(), CoreError> {
    let main = chat(rooms.docs);
    let guide = h.path("Mariam", "docs/bookings.md");
    h.user(main, (2, 40), "@Mariam draft a short guide to how bookings work, with diagrams.")?;
    h.does(
        main,
        (2, 41),
        crew.mariam,
        edit(
            "g1",
            "docs/bookings.md",
            guide.clone(),
            None,
            "# How bookings work\n\nA booking moves through a few states…\n",
        ),
    )?;
    h.says(main, (2, 42), crew.mariam, GUIDE)?;
    // As the core names who answered.
    let by = match &h.you {
        Author::Person(person) => person.name.clone(),
        _ => "The user".to_string(),
    };
    h.by(
        main,
        (2, 43),
        crew.mariam,
        MessageBody::Question {
            text: "Should the guide say “tasting” or “session” for a booked slot? The app says both.".into(),
            options: vec!["Tasting".into(), "Session".into()],
            answer: Some(Answer { text: "Tasting".into(), by }),
        },
    )?;
    h.does(main, (2, 50), crew.mariam, edit("g2", "docs/bookings.md", guide, Some("Each session"), "Each tasting"))?;
    h.says(main, (2, 51), crew.mariam, "Thanks. “Tasting” it is: I've changed the three places that said “session”.")?;
    Ok(())
}

/// Yesterday's run of the Release workflow: Giorgi's check, Tamar's review, an approval rejected
/// with a note that sent it back to the fix, then approved, and Sopo's deploy, which asked first.
fn ops(h: &mut History<'_>, crew: &Crew, rooms: &Rooms, release: WorkflowId) -> Result<(), CoreError> {
    let main = chat(rooms.ops);
    let note = "Add the link to the release notes in `CHANGELOG.md` first.";
    // Each time the run went through a step: the step, when it started and ended, how it went.
    let path = [
        (1, (1, 60), (1, 62), StepOutcome::Done),
        (2, (1, 62), (1, 64), StepOutcome::Done),
        (3, (1, 64), (1, 70), StepOutcome::Rejected { note: Some(note.into()) }),
        (1, (1, 70), (1, 72), StepOutcome::Done),
        (2, (1, 72), (1, 74), StepOutcome::Done),
        (3, (1, 74), (1, 80), StepOutcome::Approved),
        (4, (1, 80), (1, 83), StepOutcome::Done),
    ];
    let path: Vec<RunStep> = path
        .into_iter()
        .map(|(step, start, end, outcome)| RunStep {
            step: StepId(step),
            number: step as usize,
            started_at: h.at(start),
            finished_at: Some(h.at(end)),
            outcome,
            thread: 0,
        })
        .collect();
    let run_id = h.core.seed_run(Run {
        id: RunId(0),
        workflow: release,
        trigger: RunTrigger::Manual,
        status: RunStatus::Done,
        step: 3,
        step_id: StepId(4),
        started_at: h.at((1, 60)),
        finished_at: Some(h.at((1, 83))),
        resume_at: None,
        path,
        threads: Vec::new(),
        event: None,
        from_step: None,
    })?;
    let step = |agent: AgentId, name: &str, text: &str| MessageBody::WorkflowStep {
        workflow: "Release".into(),
        run: run_id,
        to: AgentRef { id: agent, name: name.into() },
        text: text.into(),
    };
    let approval = |approved: bool, note: Option<&str>| MessageBody::Approval {
        workflow: "Release".into(),
        run: run_id,
        step: Some(StepId(3)),
        text: "Ship v3.2.0 to production?".into(),
        approved: Some(approved),
        note: note.map(String::from),
    };
    h.system(main, (1, 60), step(crew.giorgi, "Giorgi", "Fix anything failing before the release."))?;
    h.does(
        main,
        (1, 61),
        crew.giorgi,
        run("r1", "cargo test", true, "running 58 tests\n...\ntest result: ok. 58 passed; 0 failed"),
    )?;
    h.says(main, (1, 62), crew.giorgi, "Nothing was failing: all 58 tests pass on `main`.")?;
    h.system(main, (1, 62), step(crew.tamar, "Tamar", "Review today's changes."))?;
    h.does(main, (1, 63), crew.tamar, read("r2", "the changes since v3.1.0"))?;
    h.says(
        main,
        (1, 64),
        crew.tamar,
        "**Approved.** Three changes since v3.1.0, each with tests: the last-slot fix, opening hours on group \
         bookings, and the setup guide.",
    )?;
    h.system(main, (1, 64), approval(false, Some(note)))?;
    h.system(main, (1, 70), step(crew.giorgi, "Giorgi", "Fix anything failing before the release."))?;
    let changelog = h.path("Giorgi", "CHANGELOG.md");
    h.does(
        main,
        (1, 71),
        crew.giorgi,
        edit(
            "r3",
            "CHANGELOG.md",
            changelog,
            Some("## v3.2.0\n"),
            "## v3.2.0\n\nRelease notes: docs/releases/3.2.0.md\n",
        ),
    )?;
    h.says(main, (1, 72), crew.giorgi, "Added the link to the release notes in `CHANGELOG.md`.")?;
    h.system(main, (1, 72), step(crew.tamar, "Tamar", "Review today's changes."))?;
    h.says(main, (1, 74), crew.tamar, "**Approved.** The changelog links the release notes now.")?;
    h.system(main, (1, 74), approval(true, None))?;
    h.system(main, (1, 80), step(crew.sopo, "Sopo", "Deploy v3.2.0."))?;
    h.says(main, (1, 80), crew.sopo, "I'll ship it. That runs the deploy script, so I'm asking first.")?;
    h.does(
        main,
        (1, 82),
        crew.sopo,
        run("d1", "./scripts/deploy.sh production", true, "Deploying v3.2.0…\nHealth checks: 3 of 3 green"),
    )?;
    h.says(main, (1, 83), crew.sopo, "Deployed **v3.2.0** to production. Health checks are green.")?;
    Ok(())
}

pub(crate) const OCCUPANCY: &str = r#"Occupancy is the seats booked over the seats offered:

$$o = \frac{\sum_{t} b_t}{\sum_{t} s_t}$$

Last week that was $o = 312 / 360 \approx 0.87$, so 87% of the seats were taken."#;

fn direct(h: &mut History<'_>, crew: &Crew) -> Result<(), CoreError> {
    let levan = h.core.direct_channel(crew.levan).ok_or(CoreError::NoSuchMessage)?;
    h.user(chat(levan), (1, 100), "What's the formula for the share of seats booked?")?;
    h.says(chat(levan), (1, 101), crew.levan, OCCUPANCY)?;
    let mariam = h.core.direct_channel(crew.mariam).ok_or(CoreError::NoSuchMessage)?;
    h.user(chat(mariam), (0, 50), "Can you keep the release notes to five lines?")?;
    h.says(
        chat(mariam),
        (0, 51),
        crew.mariam,
        "Yes: five lines, newest change first, and a link to the guide when something works differently. I've \
         noted it, so I'll keep to it.",
    )?;
    Ok(())
}
