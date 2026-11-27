//! The scripted demo agent ([`rtveli_agents::scripted`], demo persona) on its own, for tests. The
//! app runs the same agent as `rtveli --demo-agent`.

use std::io::{self, BufReader};
use std::time::Duration;

use rtveli_agents::scripted::{self, Options, Persona};

fn main() -> io::Result<()> {
    let options = Options {
        persona: Persona::Demo,
        delay: Duration::ZERO,
        limited: false,
        resumable: false,
        mcp_http: false,
        steerable: false,
        compacts: scripted::Compacts::No,
    };
    scripted::run(BufReader::new(io::stdin().lock()), io::stdout().lock(), &options)
}
