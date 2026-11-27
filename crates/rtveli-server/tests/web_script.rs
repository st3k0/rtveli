//! The web client's scripts parse: a syntax error stops the whole client from loading, and nothing
//! else here would notice. Skipped where Node isn't installed.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::process::Command;

#[test]
fn the_web_client_parses() {
    for file in [
        "app.js",
        "workflow.js",
        "workflow_panel.js",
        "workflow_runs.js",
        "workflow_pointer.js",
        "workflow_undo.js",
        "workflow_select.js",
        "workflow_kinds.js",
        "workflow_split.js",
        "workflow_start.js",
        "workflow_tools.js",
        "threads.js",
    ] {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/web").join(file);
        let Ok(out) = Command::new("node").arg("--check").arg(&script).output() else {
            eprintln!("node isn't installed: not checked");
            return;
        };
        assert!(out.status.success(), "{file} doesn't parse:\n{}", String::from_utf8_lossy(&out.stderr));
    }
}

/// The web client's `blocks()`, run in Node on `messages` (JSON); the kinds of block it makes, or
/// `None` where Node isn't installed.
fn web_blocks(messages: &str) -> Option<String> {
    let script = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/web/app.js")).unwrap();
    let start = script.find("function blocks(messages) {").expect("app.js has blocks()");
    let end = start + script[start..].find("\n}\n").expect("blocks() ends") + 2;
    let program = format!(
        "const EVENTS = [\"handoff\", \"workflow_step\", \"approval\"]; const TURN_GAP = 600000;\n\
         const sameDay = (a, b) => Math.floor(a / 100) === Math.floor(b / 100); const dayLabel = () => \"Today\"; const isMine = (m) => m.author.kind === \"person\";\n\
         {}\n\
         console.log(blocks({messages}).map((b) => b.type + (b.items ? b.items.length : \"\")).join(\" \"));",
        &script[start..end]
    );
    let out = Command::new("node").arg("-e").arg(program).output().ok()?;
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[test]
fn reports_in_a_row_fold_and_a_message_between_splits_them() {
    let report = |id: i64, agent: i64| {
        format!(
            r#"{{"id":{id},"at":{id},"author":{{"kind":"agent","id":{agent},"name":"A{agent}"}},"body":{{"type":"thread_report","thread":{id},"title":"T","summary":"","outcome":"done"}}}}"#
        )
    };
    let said =
        r#"{"id":3,"at":3,"author":{"kind":"person","id":1,"name":"Mirian"},"body":{"type":"user","text":"ok"}}"#;
    let Some(folded) = web_blocks(&format!("[{},{}]", report(1, 1), report(2, 2))) else {
        eprintln!("node isn't installed: not checked");
        return;
    };
    assert_eq!(folded, "day reports2");
    let split = web_blocks(&format!("[{},{said},{}]", report(1, 1), report(4, 1))).unwrap();
    assert_eq!(split, "day reports1 mine reports1");
    // A day line between two reports splits them too (a day here is 100 of `at`).
    let overnight = web_blocks(&format!("[{},{}]", report(1, 1), report(150, 1))).unwrap();
    assert_eq!(overnight, "day reports1 day reports1");
}

#[test]
fn saving_the_agent_form_keeps_the_fields_it_does_not_show() {
    let script = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/web/app.js")).unwrap();
    let start = script.find("const AGENT_STATE_ONLY").expect("app.js has AGENT_STATE_ONLY");
    let end = start + script[start..].find("\n}\n").expect("agentSpecOf() ends") + 2;
    let program = format!(
        "{}\n\
         const agent = {{ id: 1, name: \"Rusa\", access: \"full_access\", asked_by: \"owners\", later: 7, role: \"r\", runs_on: \"x\", face: {{}}, status: \"Idle\" }};\n\
         console.log(JSON.stringify(agentSpecOf(agent)));",
        &script[start..end]
    );
    let Ok(out) = Command::new("node").arg("-e").arg(program).output() else {
        eprintln!("node isn't installed: not checked");
        return;
    };
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        r#"{"name":"Rusa","access":"full_access","asked_by":"owners","later":7}"#
    );
}

#[test]
fn dictated_words_go_in_at_the_caret_with_a_space_either_side() {
    let script = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/web/app.js")).unwrap();
    let start = script.find("function dictated(").expect("app.js has dictated()");
    let end = start + script[start..].find("\n}\n").expect("dictated() ends") + 2;
    let program = format!(
        "{}\n\
         const show = (r) => r.text.slice(0, r.caret) + \"|\" + r.text.slice(r.caret);\n\
         console.log([\n\
           show(dictated(\"\", \" fix the test \", \"\")),\n\
           show(dictated(\"@Rusa\", \"fix the test\", \"\")),\n\
           show(dictated(\"@Rusa \", \"fix\", \"please\")),\n\
           show(dictated(\"Ask\", \"Rusa\", \".\")),\n\
           show(dictated(\"a \", \"  \", \"b\")),\n\
         ].join(\"\\n\"));",
        &script[start..end]
    );
    let Ok(out) = Command::new("node").arg("-e").arg(program).output() else {
        eprintln!("node isn't installed: not checked");
        return;
    };
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "fix the test|\n@Rusa fix the test|\n@Rusa fix| please\nAsk Rusa|.\na |b"
    );
}

#[test]
fn dictation_listens_in_the_browsers_region_of_the_pages_language() {
    let script = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/web/app.js")).unwrap();
    let start = script.find("function dictationLang(").expect("app.js has dictationLang()");
    let end = start + script[start..].find("\n}\n").expect("dictationLang() ends") + 2;
    let program = format!(
        "{}\n\
         console.log([dictationLang(\"en\", \"en-GB\"), dictationLang(\"en\", \"en\"), dictationLang(\"ka\", \"en-US\"),\n\
           dictationLang(\"en\", \"eng-XX\"), dictationLang(\"\", \"de-DE\")].join(\" \"));",
        &script[start..end]
    );
    let Ok(out) = Command::new("node").arg("-e").arg(program).output() else {
        eprintln!("node isn't installed: not checked");
        return;
    };
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "en-GB en ka en de-DE");
}

#[test]
fn accounts_show_for_providers_agents_use_or_that_have_some() {
    let script = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/web/app.js")).unwrap();
    let start = script.find("function accountKinds(").expect("app.js has accountKinds()");
    let end = start + script[start..].find("\n}\n").expect("accountKinds() ends") + 2;
    let program = format!(
        "const ACCOUNT_KINDS = [\"claude_code\", \"codex\", \"gemini\", \"custom\"];\n\
         {}\n\
         const own = ACCOUNT_KINDS.map((kind) => ({{ kind, in_use: true }}));\n\
         const data = {{ own_sign_ins: own, accounts: [{{ account: {{ id: 1, kind: \"gemini\", name: \"Work\" }} }}],\n\
           agents: [{{ provider: {{ kind: \"claude_code\" }} }}, {{ provider: {{ kind: \"cursor\" }}, fallback: {{ kind: \"codex\" }} }}] }};\n\
         console.log(accountKinds(data).join(\" \"));\n\
         console.log(accountKinds({{ agents: data.agents }}).length);",
        &script[start..end]
    );
    let Ok(out) = Command::new("node").arg("-e").arg(program).output() else {
        eprintln!("node isn't installed: not checked");
        return;
    };
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    // An older server says nothing about accounts, so none show.
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "claude_code codex gemini\n0");
}
