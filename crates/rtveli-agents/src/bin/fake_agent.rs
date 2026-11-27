//! The scripted test agent ([`rtveli_agents::scripted`], echo persona). It echoes the prompt back
//! in chunks, and:
//! - a prompt mentioning "permission" runs a pretend command that needs approval first;
//! - a prompt mentioning "edit" reports an edit to `notes.txt`, with its diff;
//! - a line starting `ask-change <path>` asks before changing that file (an `edit` tool call with
//!   the path in its `locations`) and says ` Changed <path>.` or ` Skipped <path>.`;
//! - it offers Claude Code's session modes (`default`, `acceptEdits`, `plan`,
//!   `bypassPermissions`) and asks the same in each; replies end with ` (plan mode)` or
//!   ` (mode <id>)` in any but `default`; `[switch-mode <id>]` makes it switch by itself and
//!   say so (`current_mode_update`);
//! - a line starting `mcp <tool> <json arguments>` (not indented) calls that tool on the session's
//!   first MCP server, after asking permission the way Claude Code does, and says what it answered;
//! - a line starting `answer <text>` (indented or not) makes the reply just that text, and nothing
//!   else happens; `[tool]` in the text puts a tool call between the parts around it;
//! - a prompt containing `[slow]` takes 300 ms longer to finish, and one containing `[hold]` runs
//!   until it's stopped;
//! - it offers the models `fake-1` (default) and `fake-2`; once one is chosen, replies end with
//!   `[model]`;
//! - started with `--limited`, every turn fails the way a plan out of credit does; with
//!   `--limited-unless <VAR>`, only when the environment variable `VAR` isn't set (an account's
//!   token, which Rtveli puts there);
//! - started with `--resumable`, it picks up any session asked for (`session/resume`);
//! - started with `--steerable`, it takes words into a turn waiting for permission
//!   (`_session/steering`) and ends that reply with ` Steered: <words>`;
//! - started with `--compacts`, it lists a `compact` command and runs `/compact` as Claude Code
//!   does; with `--compact-holds` it runs until stopped, `--compact-crashes` falls over,
//!   `--compact-limited` hits a plan limit, and `--compact-noop` ends having done nothing;
//! - `[context N/S]` makes it report N of S tokens of context in use when the turn ends, and
//!   `[autocompact]` compacts its context by itself mid-turn.
//!
//! `FAKE_AGENT_DELAY_MS=40` slows the chunks down so streaming is visible.

use std::io::{self, BufReader};
use std::time::Duration;

use rtveli_agents::scripted::{self, Compacts, Options, Persona};

fn main() -> io::Result<()> {
    let delay = std::env::var("FAKE_AGENT_DELAY_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let options = Options {
        persona: Persona::Echo,
        delay: Duration::from_millis(delay),
        limited: std::env::args().any(|a| a == "--limited") || limited_unless(),
        resumable: std::env::args().any(|a| a == "--resumable"),
        mcp_http: std::env::args().any(|a| a == "--mcp-http"),
        steerable: std::env::args().any(|a| a == "--steerable"),
        compacts: compacts(),
    };
    eprintln!("fake agent ready");
    scripted::run(BufReader::new(io::stdin().lock()), io::stdout().lock(), &options)
}

/// `--limited-unless <VAR>` without `VAR` set: this sign-in is out of credit.
fn limited_unless() -> bool {
    let args: Vec<String> = std::env::args().collect();
    args.windows(2)
        .find(|pair| pair[0] == "--limited-unless")
        .is_some_and(|pair| !std::env::var(&pair[1]).is_ok_and(|v| !v.is_empty()))
}

/// What `/compact` does, from the arguments.
fn compacts() -> Compacts {
    let flags = [
        ("--compacts", Compacts::Yes),
        ("--compact-holds", Compacts::Holds),
        ("--compact-crashes", Compacts::Crashes),
        ("--compact-limited", Compacts::HitsLimit),
        ("--compact-noop", Compacts::DoesNothing),
    ];
    std::env::args().find_map(|a| flags.iter().find(|(flag, _)| *flag == a).map(|(_, c)| *c)).unwrap_or_default()
}
