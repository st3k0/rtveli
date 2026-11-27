//! An agent program on the other end of a JSON-RPC pipe: start it, log its stderr (keeping the
//! tail to explain a crash), read its stdout, and report its exit. The protocol on top (ACP,
//! Codex's app server) is the caller's.
//!
//! Agent programs start helpers of their own (`npx` starts node, which starts the agent), so each
//! runs in its own process group, and stopping it stops the whole group. Otherwise a stopped
//! agent's helpers could keep working, changing files and spending the user's plan.

use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use serde_json::Value;

use crate::SessionEvent;
use crate::rpc::Conn;
use crate::session::Emit;

/// How many of the program's last stderr lines to keep for explaining a crash.
const STDERR_TAIL: usize = 20;
/// How long a crash waits for the rest of the program's stderr.
const STDERR_DRAIN: std::time::Duration = std::time::Duration::from_millis(500);

/// A running agent program.
pub(crate) struct Program {
    pub(crate) conn: Arc<Conn>,
    child: Arc<Mutex<Child>>,
    /// Its working directory, made absolute.
    pub(crate) cwd: PathBuf,
}

impl Program {
    /// Start `program args…` in `cwd`, with `env` added to its environment. Every JSON line it
    /// prints goes to `dispatch`; when it exits, waiting requests fail and
    /// [`SessionEvent::Exited`] is emitted. What it says on stderr is kept and logged with
    /// `env`'s values hidden.
    pub(crate) fn start(
        program: &str,
        args: &[String],
        cwd: &Path,
        env: &crate::Env,
        emit: &Emit,
        dispatch: impl Fn(&Conn, &Emit, &Value) + Send + 'static,
    ) -> io::Result<Program> {
        let cwd = cwd
            .canonicalize()
            .map_err(|e| io::Error::new(e.kind(), format!("the folder {} is not usable: {e}", cwd.display())))?;
        let mut command = Command::new(program);
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        env.apply(&mut command);
        let mut child = command
            .args(args)
            .current_dir(&cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| io::Error::new(e.kind(), format!("could not start `{program}`: {e}")))?;
        let stdin = child.stdin.take().ok_or_else(|| io::Error::other("agent has no stdin"))?;
        let stdout = child.stdout.take().ok_or_else(|| io::Error::other("agent has no stdout"))?;
        let stderr = child.stderr.take().ok_or_else(|| io::Error::other("agent has no stderr"))?;
        tracing::info!(program, cwd = %cwd.display(), "agent started");
        let child = Arc::new(Mutex::new(child));
        let conn = Arc::new(Conn::new(stdin));
        let tail = Arc::new(Mutex::new(VecDeque::with_capacity(STDERR_TAIL)));
        // Says when stderr has closed, so a crash's last words are in the tail before it's read.
        let (stderr_done, stderr_closed) = std::sync::mpsc::channel::<()>();

        {
            let tail = tail.clone();
            let redactor = env.redactor();
            thread::Builder::new().name("agent-stderr".into()).spawn(move || {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    let line = redactor.redact(&line).into_owned();
                    tracing::debug!(target: "rtveli_agents::agent_stderr", "{line}");
                    let mut tail = lock(&tail);
                    if tail.len() == STDERR_TAIL {
                        tail.pop_front();
                    }
                    tail.push_back(line);
                }
                let _ = stderr_done.send(());
            })?;
        }
        {
            let (conn, emit, child) = (conn.clone(), emit.clone(), child.clone());
            thread::Builder::new().name("agent-reader".into()).spawn(move || {
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    // Programs may print non-JSON noise; only JSON lines are protocol messages.
                    if let Ok(msg) = serde_json::from_str::<Value>(line.trim()) {
                        dispatch(&conn, &emit, &msg);
                    }
                }
                conn.fail_pending(crate::rpc::PROGRAM_STOPPED);
                let code = exit_code(&child);
                tracing::info!(?code, "agent exited");
                if code != Some(0) {
                    // Its last lines may still be on their way; a child it left running can keep
                    // stderr open, so not for long.
                    let _ = stderr_closed.recv_timeout(STDERR_DRAIN);
                    let tail: Vec<String> = lock(&tail).iter().cloned().collect();
                    if !tail.is_empty() {
                        emit.send(SessionEvent::Error(tail.join("\n")));
                    }
                }
                emit.send(SessionEvent::Exited(code));
            })?;
        }
        Ok(Program { conn, child, cwd })
    }

    /// Something that stops the program and everything it started, when called (for
    /// [`crate::Session`]'s drop). It returns at once; the program gets a moment to exit cleanly.
    pub(crate) fn killer(&self) -> impl FnOnce() + Send + 'static {
        let child = self.child.clone();
        move || {
            let pid = lock(&child).id();
            signal_group(pid, "TERM");
            let _ = thread::Builder::new().name("agent-stop".into()).spawn(move || {
                for _ in 0..20 {
                    if matches!(lock(&child).try_wait(), Ok(Some(_)) | Err(_)) {
                        break;
                    }
                    thread::sleep(Duration::from_millis(100));
                }
                // Whatever is still running in the group (helpers outlive their parent) goes now.
                signal_group(pid, "KILL");
                let _ = lock(&child).kill();
                let _ = lock(&child).wait();
            });
        }
    }
}

/// Send `signal` to the process group led by `pid` (the program and everything it started).
#[cfg(unix)]
fn signal_group(pid: u32, signal: &str) {
    let _ = Command::new("kill")
        .args([format!("-{signal}"), "--".to_string(), format!("-{pid}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Windows has no process groups to signal; end the program's process tree instead.
#[cfg(windows)]
fn signal_group(pid: u32, _signal: &str) {
    let _ = Command::new("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"]).status();
}

/// The child's exit code once stdout closed; gives up after about two seconds.
fn exit_code(child: &Mutex<Child>) -> Option<i32> {
    for _ in 0..40 {
        match lock(child).try_wait() {
            Ok(Some(status)) => return status.code(),
            Ok(None) => thread::sleep(Duration::from_millis(50)),
            Err(_) => return None,
        }
    }
    None
}

/// Lock a mutex even if a thread panicked while holding it: the data here stays consistent.
pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(all(test, unix))]
mod tests {
    use std::sync::Arc;
    use std::sync::mpsc;

    use super::*;

    fn alive(pid: &str) -> bool {
        Command::new("kill").args(["-0", pid]).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
    }

    #[test]
    fn stopping_a_program_stops_what_it_started() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("helper.pid");
        // A program that starts a long-running helper, as `npx` starts node.
        let script = format!("sleep 60 & echo $! > {}; wait", pid_file.display());
        let (tx, _events) = mpsc::channel();
        let emit = Emit::new(tx, Arc::new(|| {}));
        let program =
            Program::start("sh", &["-c".into(), script], dir.path(), &crate::Env::default(), &emit, |_, _, _| {})
                .unwrap();
        let start = std::time::Instant::now();
        while !pid_file.exists() {
            assert!(start.elapsed() < Duration::from_secs(5), "the helper never started");
            thread::sleep(Duration::from_millis(20));
        }
        let helper = std::fs::read_to_string(&pid_file).unwrap().trim().to_string();
        assert!(alive(&helper));

        program.killer()();
        let start = std::time::Instant::now();
        while alive(&helper) {
            assert!(start.elapsed() < Duration::from_secs(5), "the helper outlived its program");
            thread::sleep(Duration::from_millis(50));
        }
    }
}
