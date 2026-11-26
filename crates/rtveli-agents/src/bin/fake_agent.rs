//! The scripted test agent ([`rtveli_agents::scripted`], echo persona). It echoes the prompt back
//! in chunks, and:
//! - a prompt mentioning "permission" runs a pretend command that needs approval first;
//! - a prompt mentioning "edit" reports an edit to `notes.txt`, with its diff;
//! - a line starting `mcp <tool> <json arguments>` (not indented) calls that tool on the session's
//!   first MCP server, after asking permission the way Claude Code does, and says what it answered;
//! - a line starting `answer <text>` (indented or not) makes the reply just that text, and nothing
//!   else happens; `[tool]` in the text puts a tool call between the parts around it;
//! - a prompt containing `[slow]` takes 300 ms longer to finish, and one containing `[hold]` runs
//!   until it's stopped;
//! - it offers the models `fake-1` (default) and `fake-2`; once one is chosen, replies end with
//!   `[model]`;
//! - started with `--limited`, every turn fails the way a plan out of credit does;
//! - started with `--resumable`, it picks up any session asked for (`session/resume`);
//! - started with `--steerable`, it takes words into a turn waiting for permission
//!   (`_session/steering`) and ends that reply with ` Steered: <words>`.
//!
//! `FAKE_AGENT_DELAY_MS=40` slows the chunks down so streaming is visible.

use std::io::{self, BufReader};
use std::time::Duration;

use rtveli_agents::scripted::{self, Options, Persona};

fn main() -> io::Result<()> {
    let delay = std::env::var("FAKE_AGENT_DELAY_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let options = Options {
        persona: Persona::Echo,
        delay: Duration::from_millis(delay),
        limited: std::env::args().any(|a| a == "--limited"),
        resumable: std::env::args().any(|a| a == "--resumable"),
        mcp_http: std::env::args().any(|a| a == "--mcp-http"),
        steerable: std::env::args().any(|a| a == "--steerable"),
    };
    eprintln!("fake agent ready");
    scripted::run(BufReader::new(io::stdin().lock()), io::stdout().lock(), &options)
}
