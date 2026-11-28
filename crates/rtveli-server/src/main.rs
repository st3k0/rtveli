//! `rtveli-server`: Rtveli without a window, for a server everyone on a team reaches. It runs the
//! same core as the desktop app, serves an HTTP and WebSocket API, and a web client at `/`.
//!
//! ```sh
//! rtveli-server                          # listen on 127.0.0.1:7420, data in the usual place
//! rtveli-server --listen 0.0.0.0:7420    # reachable from other machines (put HTTPS in front)
//! rtveli-server --data /var/lib/rtveli   # data elsewhere (RTVELI_DATA_DIR works too)
//! rtveli-server --demo                   # a demo workspace with scripted agents
//! rtveli-server --owner Mirian           # the first start's owner, by name
//! rtveli-server invite Lela              # a link for a teammate
//! rtveli-server link Lela                # a new link for someone who lost theirs
//! ```
//!
//! The first start creates the owner and prints their link. Agents run on this machine, on the
//! plans signed in here (`claude`, `codex`).

use std::io::{self, BufReader};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;

use rtveli_core::model::Role;
use rtveli_core::{Core, demo, paths};
use tracing_subscriber::EnvFilter;

use rtveli_server::{Engine, api};

const DEFAULT_LISTEN: &str = "127.0.0.1:7420";
const MCP_FLAG: &str = "--mcp";

#[derive(Clone, Debug)]
struct Options {
    listen: SocketAddr,
    data: PathBuf,
    demo: bool,
    /// The address people use, for links (defaults to the listen address).
    public_url: Option<String>,
    /// The owner's name, on the first start.
    owner: String,
    task: Task,
}

/// What a start does: serve, or print a link and exit.
#[derive(Clone, Debug, PartialEq)]
enum Task {
    Serve,
    /// Add a member and print their link.
    Invite(String),
    /// Give an existing person a new link; their old one stops working.
    Link(String),
    /// Back the workspace up into a new folder; safe while the server runs.
    Backup(PathBuf),
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some(MCP_FLAG) => return serve_team_tools(),
        Some(demo::AGENT_FLAG) => return serve_demo_agent(),
        Some("--help" | "-h") => {
            println!("{}", include_str!("usage.txt"));
            return ExitCode::SUCCESS;
        }
        Some("--version" | "-V") => {
            println!("rtveli-server {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_env("RTVELI_LOG").unwrap_or_else(|_| EnvFilter::new("info")))
        .with_writer(std::io::stderr)
        .init();
    let options = match parse(&args) {
        Ok(options) => options,
        Err(e) => {
            eprintln!("{e}\n\n{}", include_str!("usage.txt"));
            return ExitCode::FAILURE;
        }
    };
    let result = match options.task.clone() {
        Task::Serve => serve(options),
        Task::Invite(name) => invite(&options, &name),
        Task::Link(name) => relink(&options, &name),
        Task::Backup(folder) => backup(&options, &folder),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("rtveli-server: {e}");
            ExitCode::FAILURE
        }
    }
}

fn parse(args: &[String]) -> Result<Options, String> {
    let mut options = Options {
        listen: DEFAULT_LISTEN.parse().map_err(|e| format!("{e}"))?,
        data: paths::data_dir(),
        demo: false,
        public_url: None,
        owner: "Owner".into(),
        task: Task::Serve,
    };
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--listen" => {
                let value = args.next().ok_or("--listen needs an address, like 0.0.0.0:7420")?;
                options.listen = value.parse().map_err(|e| format!("--listen {value}: {e}"))?;
            }
            "--data" => options.data = PathBuf::from(args.next().ok_or("--data needs a folder")?),
            "--public-url" => {
                options.public_url =
                    Some(args.next().ok_or("--public-url needs a URL")?.trim_end_matches('/').to_string())
            }
            "--demo" => options.demo = true,
            "--owner" => options.owner = args.next().ok_or("--owner needs a name")?.clone(),
            "invite" => {
                options.task =
                    Task::Invite(args.next().ok_or("invite needs a name: rtveli-server invite Lela")?.clone())
            }
            "backup" => {
                options.task = Task::Backup(PathBuf::from(
                    args.next().ok_or("backup needs a new folder: rtveli-server backup /backups/rtveli-2026-11-09")?,
                ))
            }
            "link" => {
                options.task = Task::Link(args.next().ok_or("link needs a name: rtveli-server link Lela")?.clone())
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    if options.demo {
        options.data = options.data.join("demo");
    }
    Ok(options)
}

/// Open the workspace: the database, the team tools, the demo team if asked for, and an owner
/// on the first start.
fn open(options: &Options, wake: rtveli_core::Wake) -> Result<(Core, Option<String>), String> {
    let mut core = Core::open(&options.data.join(paths::DATABASE_FILE), wake).map_err(|e| e.to_string())?;
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    core.enable_team_tools(program.clone(), vec![MCP_FLAG.into()]).map_err(|e| e.to_string())?;
    // The owner first, so the demo's history is written as theirs.
    let owner_token = if core.people().map_err(|e| e.to_string())?.is_empty() {
        // The server itself, at its first start: the log says so.
        let (_, token) = core
            .acting_as(rtveli_core::model::Author::System, |core| core.invite(&options.owner, Role::Owner))
            .map_err(|e| e.to_string())?;
        Some(token)
    } else {
        None
    };
    if options.demo {
        // The server's owner: the one made now, or at an earlier start.
        let owner = core.people().map_err(|e| e.to_string())?.into_iter().find(|p| p.role == Role::Owner);
        // The owner exists now, and their link is shown only once: a demo that didn't seed
        // mustn't lose it.
        if let Err(e) = demo::seed(&mut core, &program, &options.data.join("agents"), owner.map(|p| p.id)) {
            tracing::error!("could not set up the demo: {e}");
        }
    }
    Ok((core, owner_token))
}

fn link(options: &Options, token: &str) -> String {
    let base = options.public_url.clone().unwrap_or_else(|| format!("http://{}", options.listen));
    format!("{base}/#token={token}")
}

fn serve(options: Options) -> Result<(), String> {
    let (token_tx, token_rx) = std::sync::mpsc::channel();
    let open_options = options.clone();
    let engine = Engine::start(move |wake| {
        let (core, token) = open(&open_options, wake)?;
        let _ = token_tx.send(token);
        Ok(core)
    })?;
    if let Ok(Some(token)) = token_rx.recv() {
        println!(
            "Rtveli's first start: you are the owner. Your link (keep it private, it is shown once):\n\n  {}\n",
            link(&options, &token)
        );
        println!("Invite teammates from the web client, or with `rtveli-server invite NAME`.\n");
    }
    tracing::info!(listen = %options.listen, data = %options.data.display(), "serving");
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().map_err(|e| e.to_string())?;
    runtime.block_on(async move {
        let listener =
            tokio::net::TcpListener::bind(options.listen).await.map_err(|e| format!("{}: {e}", options.listen))?;
        let app = api::router(engine).layer(tower_http::trace::TraceLayer::new_for_http());
        println!("Rtveli is at http://{}", options.listen);
        axum::serve(listener, app.into_make_service_with_connect_info::<std::net::SocketAddr>())
            .with_graceful_shutdown(async {
                let _ = tokio::signal::ctrl_c().await;
            })
            .await
            .map_err(|e| e.to_string())
    })
}

/// Open the workspace for a one-off task, printing the owner's link if this is the first start.
fn open_once(options: &Options) -> Result<Core, String> {
    let (core, owner_token) = open(options, std::sync::Arc::new(|| {}))?;
    if let Some(token) = owner_token {
        println!("First start: the owner's link is\n\n  {}\n", link(options, &token));
    }
    Ok(core)
}

/// `rtveli-server invite NAME`: add a teammate and print their link.
fn invite(options: &Options, name: &str) -> Result<(), String> {
    let mut core = open_once(options)?;
    // From the command line: the log names Rtveli, as no one signed in asked.
    let (person, token) = core
        .acting_as(rtveli_core::model::Author::System, |core| core.invite(name, Role::Member))
        .map_err(|e| e.to_string())?;
    println!("{}'s link (it is shown once):\n\n  {}", person.name, link(options, &token));
    Ok(())
}

/// `rtveli-server link NAME`: a new link for someone who lost theirs. The old one stops working.
fn relink(options: &Options, name: &str) -> Result<(), String> {
    let mut core = open_once(options)?;
    let people = core.people().map_err(|e| e.to_string())?;
    let person = people.iter().find(|p| p.name.eq_ignore_ascii_case(name.trim())).ok_or_else(|| {
        let names: Vec<&str> = people.iter().map(|p| p.name.as_str()).collect();
        format!("nobody here is called “{name}”. People: {}", names.join(", "))
    })?;
    let token = core.renew_token(person.id).map_err(|e| e.to_string())?;
    println!("{}'s new link (the old one no longer works):\n\n  {}", person.name, link(options, &token));
    Ok(())
}

/// `rtveli-server backup FOLDER`: the database, copied consistently, and the attached files.
fn backup(options: &Options, folder: &std::path::Path) -> Result<(), String> {
    let made = rtveli_core::backup::backup_data(&options.data, folder).map_err(|e| e.to_string())?;
    println!("Backed up to {} ({} attached files).", made.folder.display(), made.files);
    Ok(())
}

/// `rtveli-server --mcp`: the team tools' MCP server, which agents start themselves.
fn serve_team_tools() -> ExitCode {
    let (Ok(addr), Ok(token)) = (std::env::var(rtveli_hub::ENV_ADDR), std::env::var(rtveli_hub::ENV_TOKEN)) else {
        eprintln!("rtveli-server --mcp is started by Rtveli's agents, not by hand.");
        return ExitCode::FAILURE;
    };
    match rtveli_hub::shim::run(
        BufReader::new(io::stdin().lock()),
        io::stdout().lock(),
        &addr,
        &token,
        rtveli_hub::pages_from_env(),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("rtveli-server --mcp: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `rtveli-server --demo-agent`: the demo workspace's scripted agent.
fn serve_demo_agent() -> ExitCode {
    use rtveli_agents::scripted::{self, Options as AgentOptions, Persona};
    let options = AgentOptions {
        persona: Persona::Demo,
        delay: std::time::Duration::from_millis(35),
        limited: false,
        resumable: false,
        mcp_http: false,
        steerable: false,
        compacts: scripted::Compacts::No,
    };
    match scripted::run(BufReader::new(io::stdin()), io::stdout().lock(), &options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("rtveli-server --demo-agent: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Task, parse};

    #[test]
    fn arguments_choose_what_a_start_does() {
        let args = |line: &str| parse(&line.split_whitespace().map(String::from).collect::<Vec<_>>());
        assert_eq!(args("").unwrap().task, Task::Serve);
        assert_eq!(args("--data /srv invite Lela").unwrap().task, Task::Invite("Lela".into()));
        assert_eq!(args("backup /tmp/b").unwrap().task, Task::Backup("/tmp/b".into()));
        assert_eq!(args("link Mirian --data /srv").unwrap().task, Task::Link("Mirian".into()));
        assert!(args("invite").unwrap_err().contains("needs a name"));
        let demo = args("--data /srv --demo --listen 0.0.0.0:80").unwrap();
        assert_eq!((demo.data, demo.listen.port()), (std::path::PathBuf::from("/srv/demo"), 80));
    }
}
