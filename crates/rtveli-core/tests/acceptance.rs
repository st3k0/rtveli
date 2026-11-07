//! M1 acceptance, against real Claude Code: Ada fixes a real bug in a test repo, and the history
//! (with the edit's diff) survives reopening the database.
//!
//! Ignored by default: it needs Node.js, a signed-in `claude`, and uses your Claude plan.
//! `cargo test -p rtveli-core --test acceptance -- --ignored --nocapture`

use std::path::Path;
use std::process::Command as Process;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rtveli_core::model::{AgentSpec, MessageBody, Provider};
use rtveli_core::{Command, Core, Outcome, Status};

const CALC: &str = "def average(numbers):\n    \"\"\"The mean of a non-empty list.\"\"\"\n    return sum(numbers) / len(numbers) - 1\n";
const TEST: &str = "import unittest\nfrom calc import average\n\n\nclass AverageTest(unittest.TestCase):\n    def test_average(self):\n        self.assertEqual(average([2, 4, 6]), 4)\n\n\nif __name__ == \"__main__\":\n    unittest.main()\n";

fn tests_pass(repo: &Path) -> bool {
    Process::new("python3").args(["-m", "unittest", "-q"]).current_dir(repo).output().is_ok_and(|o| o.status.success())
}

#[test]
#[ignore = "needs a signed-in Claude Code and uses your plan"]
fn ada_fixes_a_real_bug_and_the_history_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("calc");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::write(repo.join("calc.py"), CALC).unwrap();
    std::fs::write(repo.join("test_calc.py"), TEST).unwrap();
    assert!(!tests_pass(&repo), "the test repo starts broken");
    let db = dir.path().join("rtveli.db");

    let ada = {
        let mut core = Core::open(&db, Arc::new(|| {})).unwrap();
        let spec = AgentSpec {
            name: "Ada".into(),
            // Asking for the edit tool (not `sed`) makes the change arrive as a diff, which this checks.
            instructions: "You fix failing tests. Change the code, never the tests. Change files with your file \
                           editing tool, not shell commands. Be brief."
                .into(),
            provider: Provider::ClaudeCode,
            folder: repo.clone(),
        };
        let Ok(Outcome::AgentCreated(ada)) = core.execute(Command::CreateAgent { spec }) else { panic!("create") };
        let text = "The test in test_calc.py fails. Find the bug and fix it, then run the tests to check.";
        core.execute(Command::Send { agent: ada, text: text.into() }).unwrap();

        let start = Instant::now();
        while core.status(ada) != Status::Ready || start.elapsed() < Duration::from_secs(1) {
            assert!(start.elapsed() < Duration::from_secs(600), "no fix within 10 minutes");
            assert_ne!(core.status(ada), Status::Stopped, "Ada stopped: {:?}", core.messages(ada).last());
            core.poll();
            // Approve what Ada asks, as a user watching would.
            if let Some(request) = core.permission(ada) {
                let allow = request.options.iter().find(|o| o.kind.allows()).map(|o| o.id.clone());
                eprintln!("approving: {}", request.title);
                core.execute(Command::AnswerPermission { agent: ada, option_id: allow }).unwrap();
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        for message in core.messages(ada) {
            eprintln!(
                "{:>8} {}",
                message.body.kind(),
                message.body.text().unwrap_or_else(|| match &message.body {
                    MessageBody::Tool(call) => &call.title,
                    _ => "",
                })
            );
        }
        ada
    };

    assert!(tests_pass(&repo), "the bug is fixed");
    assert_eq!(std::fs::read_to_string(repo.join("test_calc.py")).unwrap(), TEST, "the test is untouched");

    let core = Core::open(&db, Arc::new(|| {})).unwrap();
    let messages = core.messages(ada);
    assert!(matches!(&messages[0].body, MessageBody::User { text } if text.contains("test_calc.py")));
    let edit = messages.iter().find_map(|m| match &m.body {
        MessageBody::Tool(call) => call.edits.iter().find(|e| e.path.ends_with("calc.py")),
        _ => None,
    });
    let edit = edit.unwrap_or_else(|| panic!("no stored edit of calc.py among {} messages", messages.len()));
    assert!(edit.new_text.contains("len(numbers)") && !edit.new_text.contains("- 1"), "{edit:?}");
    assert!(messages.iter().any(|m| matches!(m.body, MessageBody::Agent { .. })), "Ada replied");
}
