//! `rtveli-mcp`: the MCP server that gives an agent Rtveli's team tools. Agents start it over
//! stdio; Rtveli sets `RTVELI_HUB_ADDR` and `RTVELI_HUB_TOKEN` for it. Not meant to be run by hand.

use std::io::{self, BufReader};
use std::process::ExitCode;

use rtveli_hub::{ENV_ADDR, ENV_TOKEN, shim};

fn main() -> ExitCode {
    let (Ok(addr), Ok(token)) = (std::env::var(ENV_ADDR), std::env::var(ENV_TOKEN)) else {
        eprintln!("rtveli-mcp is started by Rtveli's agents; {ENV_ADDR} and {ENV_TOKEN} are not set.");
        return ExitCode::FAILURE;
    };
    match shim::run(
        BufReader::new(io::stdin().lock()),
        io::stdout().lock(),
        &addr,
        &token,
        rtveli_hub::pages_from_env(),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("rtveli-mcp: {e}");
            ExitCode::FAILURE
        }
    }
}
