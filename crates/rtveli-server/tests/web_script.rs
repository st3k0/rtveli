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

/// app.js from `start` up to the line `end`, which must follow it.
fn app_js_between(start: &str, end: &str) -> String {
    let script = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/web/app.js")).unwrap();
    let from = script.find(start).unwrap_or_else(|| panic!("app.js has {start:?}"));
    let to = from + script[from..].find(end).unwrap_or_else(|| panic!("app.js has {end:?} after {start:?}"));
    script[from..to].to_string()
}

/// What `markdown()` made of a source: inline maths as written, display maths and diagrams, and
/// the text shown.
type Shown = (Vec<String>, Vec<String>, String);

/// What the web client's `markdown()` makes of each source, run in Node with a stand-in DOM: the
/// inline maths it found (as written), its display maths (as TeX) and diagrams, and the text it
/// shows while nothing is drawn. `None` where Node isn't installed.
fn web_maths(sources: &[&str]) -> Option<Vec<Shown>> {
    web_maths_as(sources, false)
}

/// `web_maths`, for replies still `streaming`.
fn web_maths_as(sources: &[&str], streaming: bool) -> Option<Vec<Shown>> {
    let rules = app_js_between("function markdown(", "// End of the maths rules.");
    let program = format!(
        "function el(tag, props = {{}}, ...children) {{ return {{ tag, children: children.flat(), append(...c) {{ this.children.push(...c); }}, addEventListener() {{}} }}; }}\n\
         const icon = () => null, tr = (s) => s, copyText = () => {{}}, state = {{ data: null }};\n\
         let found = [], blocks = [];\n\
         function mathNode(source, tex, display, block) {{ if (block) blocks.push(tex); else found.push(source); return source; }}\n\
         function diagramNode(source) {{ blocks.push(`diagram:${{source}}`); return source; }}\n\
         const text = (n) => n == null ? \"\" : typeof n === \"string\" ? n : n.tag === \"br\" ? \"\\n\" : n.children.map(text).join(\"\");\n\
         {rules}\n\
         const sources = JSON.parse(require(\"fs\").readFileSync(0, \"utf8\"));\n\
         console.log(JSON.stringify(sources.map((s) => {{ found = []; blocks = []; const t = text(markdown(s, {streaming})); return [found, blocks, t]; }})));"
    );
    let mut child = Command::new("node")
        .arg("-e")
        .arg(program)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .ok()?;
    use std::io::Write;
    child.stdin.take().unwrap().write_all(serde_json::to_string(sources).unwrap().as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    Some(serde_json::from_slice(&out.stdout).unwrap())
}

/// The inline maths the web client finds in `source`, or `None` where Node isn't installed.
fn web_inline_maths(sources: &[&str]) -> Option<Vec<Vec<String>>> {
    Some(web_maths(sources)?.into_iter().map(|(found, _, _)| found).collect())
}

// The cases below are rune-kit's (`markdown/parser/math_tests.rs` at the pinned commit), which the
// desktop draws by, so the clients find the same maths, and emphasis's edges as the desktop does.

#[test]
fn web_maths_dollars_around_tex_are_maths_and_keep_their_source() {
    let cases: &[(&str, &[&str])] = &[
        ("so $e^x$ grows", &["$e^x$"]),
        (r"where $e \approx 2.71828$ holds", &[r"$e \approx 2.71828$"]),
        (r"paren \(a+b\) and display $$x^2$$ inline", &[r"\(a+b\)", "$$x^2$$"]),
        (r"$a\$b$ ok", &[r"$a\$b$"]),
        ("$HOME/$USER and $x$", &["$x$"]),
        // A bare web address is text, as on the desktop: maths in it is maths.
        ("see https://x.com/?q=$x$ now", &["$x$"]),
    ];
    let sources: Vec<&str> = cases.iter().map(|c| c.0).collect();
    let Some(got) = web_maths(&sources) else {
        eprintln!("node isn't installed: not checked");
        return;
    };
    for ((source, want), (found, _, text)) in cases.iter().zip(got) {
        assert_eq!(found, *want, "{source:?}");
        // The source shows as written, backslashes and all, until the maths is drawn.
        assert_eq!(text, *source);
    }
    let shown = web_maths(&[r"paren \(a_1\) here", "$5.00/$6.00", "$a$ **b**", "$a*b*c$ d", "Using $e^x"]).unwrap();
    let shown: Vec<String> = shown.into_iter().map(|(_, _, text)| text).collect();
    assert_eq!(shown, [r"paren \(a_1\) here", "$5.00/$6.00", "$a$ b", "$a*b*c$ d", "Using $e^x"]);
}

#[test]
fn web_maths_the_synthetic_paragraph_finds_its_four_equations_and_no_prices() {
    let src = r"Using math.exp(x) computes $e^x$, where $e \approx 2.71828$ (Euler's number). For logits $z_i$, softmax is $\frac{e^{z_i}}{\sum_j e^{z_j}}$, and costs stay at $0.60 to $12.50 with $HOME unchanged.";
    let Some(got) = web_maths(&[src]) else {
        eprintln!("node isn't installed: not checked");
        return;
    };
    assert_eq!(got[0].0, ["$e^x$", r"$e \approx 2.71828$", "$z_i$", r"$\frac{e^{z_i}}{\sum_j e^{z_j}}$"]);
    assert_eq!(got[0].2, src);
}

#[test]
fn web_maths_prices_shell_variables_and_lone_dollars_stay_text() {
    let sources = [
        "$0.60",
        "$11,884.62",
        "$10 to $20",
        "costs $5 and $6.",
        "$HOME",
        "$1",
        "$5.00/$6.00",
        "$HOME/$USER",
        "a$x$ b",
        "$x$y",
        "$ x$",
        "$x $",
        "$$",
        "$$$x$$$",
        r"\$x$ and \$y\$",
    ];
    let Some(got) = web_inline_maths(&sources) else {
        eprintln!("node isn't installed: not checked");
        return;
    };
    for (source, found) in sources.iter().zip(got) {
        assert!(found.is_empty(), "{source:?}: {found:?}");
    }
}

#[test]
fn web_maths_code_spans_and_fences_hold_none() {
    let Some(got) = web_maths(&["run `$x$` now", "`$a` then $b$", "$a `b$`", "```\n$x$\n```\n"]) else {
        eprintln!("node isn't installed: not checked");
        return;
    };
    assert!(got[0].0.is_empty());
    assert_eq!(got[1].0, ["$b$"]);
    // A span can't reach into code either.
    assert!(got[2].0.is_empty());
    assert!(got[3].0.is_empty() && got[3].1.is_empty());
}

#[test]
fn web_maths_still_arriving_stays_text() {
    let Some(got) = web_inline_maths(&["Using $e^x", r"so \(a+b", "so $$x^2", "so *a $e^x", "so $e^x$ and *b"]) else {
        eprintln!("node isn't installed: not checked");
        return;
    };
    assert!(got[..4].iter().all(Vec::is_empty), "{got:?}");
    assert_eq!(got[4], ["$e^x$"]);
}

#[test]
fn web_maths_several_in_a_line_and_around_emphasis_and_links() {
    let cases: &[(&str, &[&str])] = &[
        (r"$a$ and $b$, then \(c\)", &["$a$", "$b$", r"\(c\)"]),
        ("*$a$* and **b $c$**", &["$a$", "$c$"]),
        ("[$x$](https://a.b)", &["$x$"]),
        // Never across an emphasis's edge.
        ("*x $a* b$", &[]),
        ("_x $a_ b$", &[]),
        // Emphasis markers inside maths are TeX.
        ("$a*b*c$ d", &["$a*b*c$"]),
        ("$a_1 + b_2$ x", &["$a_1 + b_2$"]),
        ("$a_1$ and $b_2$", &["$a_1$", "$b_2$"]),
    ];
    let sources: Vec<&str> = cases.iter().map(|c| c.0).collect();
    let Some(got) = web_inline_maths(&sources) else {
        eprintln!("node isn't installed: not checked");
        return;
    };
    for ((source, want), found) in cases.iter().zip(got) {
        assert_eq!(found, *want, "{source:?}");
    }
    // Bold and links holding maths still show their words.
    let shown = web_maths(&["**b $c$** and [$x$](https://a.b)"]).unwrap();
    assert_eq!(shown[0].2, "b $c$ and $x$");
}

#[test]
fn web_maths_headings_lists_quotes_and_tables_find_maths() {
    let cases: &[(&str, &[&str])] = &[
        ("# Euler $e^{i\\pi}$", &[r"$e^{i\pi}$"]),
        ("- one $a$\n- two $b$\n", &["$a$", "$b$"]),
        ("> quoted $q$\n", &["$q$"]),
        ("| a | b |\n|---|---|\n| $x$ | $y$ |\n", &["$x$", "$y$"]),
    ];
    let sources: Vec<&str> = cases.iter().map(|c| c.0).collect();
    let Some(got) = web_inline_maths(&sources) else {
        eprintln!("node isn't installed: not checked");
        return;
    };
    for ((source, want), found) in cases.iter().zip(got) {
        assert_eq!(found, *want, "{source:?}");
    }
}

/// What the web client's `markdown()` builds from each source, as compact HTML (classes, `start`
/// and labels kept; maths and diagrams as their source), or `None` where Node isn't installed.
fn web_markdown(sources: &[&str], streaming: bool) -> Option<Vec<String>> {
    let rules = app_js_between("function markdown(", "// End of the maths rules.");
    let program = format!(
        "function el(tag, props = {{}}, ...children) {{ return {{ tag, props, children: children.flat().filter((c) => c != null && c !== false), append(...c) {{ this.children.push(...c); }}, addEventListener() {{}} }}; }}\n\
         const icon = (name) => el(\"svg\", {{ class: name }}), tr = (s) => s, copyText = () => {{}}, state = {{ data: null }};\n\
         function mathNode(source) {{ return source; }}\n\
         function diagramNode(source) {{ return source; }}\n\
         const KEPT = [\"class\", \"start\", \"aria-label\"];\n\
         const html = (n) => typeof n === \"string\" ? n : n.tag === \"br\" ? \"<br>\" : `<${{n.tag}}${{KEPT.filter((k) => n.props?.[k] != null).map((k) => ` ${{k}}=${{n.props[k]}}`).join(\"\")}}>${{n.children.map(html).join(\"\")}}</${{n.tag}}>`;\n\
         {rules}\n\
         const sources = JSON.parse(require(\"fs\").readFileSync(0, \"utf8\"));\n\
         console.log(JSON.stringify(sources.map((s) => markdown(s, {streaming}).children.map(html).join(\"\"))));"
    );
    let mut child = Command::new("node")
        .arg("-e")
        .arg(program)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .ok()?;
    use std::io::Write;
    child.stdin.take().unwrap().write_all(serde_json::to_string(sources).unwrap().as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    Some(serde_json::from_slice(&out.stdout).unwrap())
}

/// Checks each source's HTML from `markdown()`, done or `streaming`.
fn assert_markdown(cases: &[(&str, &str)], streaming: bool) {
    let sources: Vec<&str> = cases.iter().map(|c| c.0).collect();
    let Some(got) = web_markdown(&sources, streaming) else {
        eprintln!("node isn't installed: not checked");
        return;
    };
    for ((source, want), html) in cases.iter().zip(got) {
        assert_eq!(html, *want, "{source:?}");
    }
}

#[test]
fn web_markdown_tables_align_their_columns_and_hold_inline_markdown() {
    assert_markdown(
        &[
            (
                "| Cellar | Seats | Note |\n|---|---:|:-:|\n| **Tsinandali** | 24 | $r$ |\n| Kvareli | 9 |",
                "<div class=table-wrap><table><thead><tr><th>Cellar</th><th class=align-right>Seats</th><th class=align-center>Note</th></tr></thead>\
                 <tbody><tr><td><strong>Tsinandali</strong></td><td class=align-right>24</td><td class=align-center>$r$</td></tr>\
                 <tr><td>Kvareli</td><td class=align-right>9</td><td class=align-center></td></tr></tbody></table></div>",
            ),
            // Outer bars are optional, `\|` is a bar in a cell, and text before the header is a paragraph.
            (
                "Seats:\na | b\n--|--\n`x \\| y` | z",
                "<p>Seats:</p><div class=table-wrap><table><thead><tr><th>a</th><th>b</th></tr></thead>\
                 <tbody><tr><td><code>x | y</code></td><td>z</td></tr></tbody></table></div>",
            ),
            // A rule with a different number of cells makes no table.
            ("| a | b |\n|---|\n", "<p>| a | b |<br>|---|</p>"),
        ],
        false,
    );
}

#[test]
fn web_markdown_a_table_still_arriving_shows_its_header() {
    assert_markdown(
        &[
            (
                "| Cellar | Seats |",
                "<div class=table-wrap><table><thead><tr><th>Cellar</th><th>Seats</th></tr></thead></table></div>",
            ),
            (
                "| Cellar | Seats |\n|---|--",
                "<div class=table-wrap><table><thead><tr><th>Cellar</th><th>Seats</th></tr></thead></table></div>",
            ),
            ("| Cellar", "<p>| Cellar</p>"),
        ],
        true,
    );
    // Done, a lone row is text.
    assert_markdown(&[("| Cellar | Seats |", "<p>| Cellar | Seats |</p>")], false);
}

#[test]
fn web_markdown_task_lists_show_a_box_that_is_ticked_or_not() {
    assert_markdown(
        &[(
            "- [x] The last slot can be booked\n- [ ] Deposits for *groups*\n- [y] not a task",
            "<ul><li class=task><span class=task-box done aria-label=Checked><svg class=check></svg></span>The last slot can be booked</li>\
             <li class=task><span class=task-box aria-label=Not checked></span>Deposits for <em>groups</em></li><li>[y] not a task</li></ul>",
        )],
        false,
    );
}

#[test]
fn web_markdown_quotes_hold_consecutive_lines_and_their_own_markdown() {
    assert_markdown(
        &[
            (
                "> Wine is *bottled* poetry.\n> (Stevenson)\ncarried on\n\nafter",
                "<blockquote><p>Wine is <em>bottled</em> poetry.<br>(Stevenson)<br>carried on</p></blockquote><p>after</p>",
            ),
            ("> one\n>\n> - two $x$", "<blockquote><p>one</p><ul><li>two $x$</li></ul></blockquote>"),
            ("text\n> quoted", "<p>text</p><blockquote><p>quoted</p></blockquote>"),
        ],
        false,
    );
}

#[test]
fn web_markdown_numbered_lists_keep_their_first_number_and_nest() {
    assert_markdown(
        &[
            ("1. one\n2. two", "<ol><li>one</li><li>two</li></ol>"),
            ("3. three\n4. four", "<ol start=3><li>three</li><li>four</li></ol>"),
            (
                "1. step\n   - detail\n     wrapped\n2. next",
                "<ol><li>step<ul><li>detail wrapped</li></ul></li><li>next</li></ol>",
            ),
            // Bullets and numbers side by side are two lists; a list may follow a line of text.
            ("Do:\n- a\n1) b", "<p>Do:</p><ul><li>a</li></ul><ol><li>b</li></ol>"),
            // Only a list from 1 interrupts a paragraph.
            ("In\n2024. it rained", "<p>In<br>2024. it rained</p>"),
        ],
        false,
    );
}

#[test]
fn web_markdown_single_asterisks_are_italics_but_not_bold_bullets_or_maths() {
    assert_markdown(
        &[
            ("**Bold**, *italic*, _too_", "<p><strong>Bold</strong>, <em>italic</em>, <em>too</em></p>"),
            ("* a bullet *with* italics", "<ul><li>a bullet <em>with</em> italics</li></ul>"),
            ("2 * 3 * 4 and $a*b*c$", "<p>2 * 3 * 4 and $a*b*c$</p>"),
            ("*$x$ holds*", "<p><em>$x$ holds</em></p>"),
        ],
        false,
    );
}

#[test]
fn web_maths_ending_a_reply_still_streaming_waits_for_what_comes_next() {
    // `$x$` cut there could still become `$x$y`, and `$$x$$` the start of a sentence.
    let sources =
        ["so $a$ and $x$", "so $a$ and $x$ ", "# so $x$", "- one $a$\n- two $x$", "$$x^2$$", "$$x^2$$\n\nnext"];
    let Some(got) = web_maths_as(&sources, true) else {
        eprintln!("node isn't installed: not checked");
        return;
    };
    let found: Vec<(&Vec<String>, &Vec<String>)> = got.iter().map(|(found, blocks, _)| (found, blocks)).collect();
    assert_eq!(found[0].0, &["$a$"]);
    assert_eq!(found[1].0, &["$a$", "$x$"]);
    assert!(found[2].0.is_empty());
    assert_eq!(found[3].0, &["$a$"]);
    assert!(found[4].1.is_empty());
    assert_eq!(found[5].1, &["x^2"]);
    // Once it's done, all of it is drawn.
    let done = web_maths(&sources[..1]).unwrap();
    assert_eq!(done[0].0, ["$a$", "$x$"]);
}

#[test]
fn web_maths_a_paragraph_that_is_one_equation_and_fences_are_drawn_as_blocks() {
    let cases: &[(&str, &[&str])] = &[
        ("$$\nx^2 + y^2\n$$\n", &["x^2 + y^2"]),
        ("before\n\n$$\na\nb\n$$\n\nafter", &["a\nb"]),
        ("\\[\n\\int_0^1 x\\,dx\n\\]\n", &[r"\int_0^1 x\,dx"]),
        ("$$x^2$$\n", &["x^2"]),
        ("```math\n\\frac{a}{b}\n```\n", &[r"\frac{a}{b}"]),
        ("```latex\nE = mc^2\n```\n", &["E = mc^2"]),
        ("```mermaid\ngraph TD\n  A --> B\n```\n", &["diagram:graph TD\n  A --> B"]),
        // Not closed, or with words around it: text.
        ("$$\nx^2\n", &[]),
        ("so $$x^2$$ here", &[]),
        ("$$\nx\n$$ more", &[]),
        // A diagram still arriving is code.
        ("```mermaid\ngraph TD\n  A -->", &[]),
    ];
    let sources: Vec<&str> = cases.iter().map(|c| c.0).collect();
    let Some(got) = web_maths(&sources) else {
        eprintln!("node isn't installed: not checked");
        return;
    };
    for ((source, want), (found, blocks, _)) in cases.iter().zip(got) {
        assert_eq!(blocks, *want, "{source:?}");
        // No inline maths left behind.
        if !want.is_empty() {
            assert!(found.is_empty(), "{source:?}: {found:?}");
        }
    }
}

#[test]
fn web_maths_many_code_spans_and_long_lines_keep_their_maths() {
    let mut many = String::from("Add it to your $PATH first.\n\n");
    for k in 0..1000 {
        many.push_str(&format!("- call `f_{k}($a$)` then \\(a_{k}\\) done.\n"));
    }
    // A line of `\(` that never closes, a line where only a later one closes, then a closed one.
    // (A paragraph's text starts after an escape's backslash, so its first `\(` opens nothing.)
    let parens = format!("{}\n\n\\( \\( b \\) and \\( \\)\n\nthen \\(x\\) here", "\\( ".repeat(1000));
    let mut spans = String::from("Set $HOME first.\n\n");
    let mut k = 0;
    while spans.len() < 1 << 20 {
        spans.push_str(&format!("- item {k}: call `fn_{k}(arg)` and keep going with prose here.\n"));
        k += 1;
    }
    let mebibyte = "\\( ".repeat((1 << 20) / 3);
    let sources = [
        "It costs $5 today, `x` and $7 tomorrow, `$y$` is code, $12 later; $x^2$ is math.",
        &many,
        &parens,
        &spans,
        &mebibyte,
    ];
    let started = std::time::Instant::now();
    let Some(got) = web_inline_maths(&sources) else {
        eprintln!("node isn't installed: not checked");
        return;
    };
    assert_eq!(got[0], ["$x^2$"]);
    let expected: Vec<String> = (0..1000).map(|k| format!("\\(a_{k}\\)")).collect();
    assert_eq!(got[1], expected);
    assert_eq!(got[2], ["\\( b \\)", "\\(x\\)"]);
    assert!(got[3].is_empty() && got[4].is_empty());
    assert!(started.elapsed() < std::time::Duration::from_secs(30), "{:?}", started.elapsed());
}

/// The web client's drawing of diagrams and maths, run in Node against a stand-in server whose
/// answers `scenario` sets in `answer(body)`, with a clock of its own (`fire()` runs the timers
/// due, moving the clock on) and a stand-in DOM. The JSON `scenario` prints, or `None` where Node
/// isn't installed.
fn web_drawing(scenario: &str) -> Option<serde_json::Value> {
    let rules = app_js_between("function markdown(", "// End of the maths rules.");
    let drawing = app_js_between("// Diagrams and maths, drawn by the server", "// Drafts: what's being written");
    let program = format!(
        "function el(tag, props = {{}}, ...children) {{\n\
           const node = {{ tag, props, style: {{}}, children: [], parent: null,\n\
             append(...c) {{ for (const x of c) {{ if (x && typeof x === \"object\") x.parent = node; node.children.push(x); }} }},\n\
             replaceChildren(...c) {{ node.children = []; node.append(...c); }},\n\
             replaceWith(x) {{ const p = node.parent; p.children[p.children.indexOf(node)] = x; x.parent = p; }},\n\
             addEventListener() {{}}, classList: {{ add(c) {{ node.props.class += ` ${{c}}`; }} }} }};\n\
           node.append(...children.flat().filter((c) => c != null && c !== false));\n\
           return node;\n\
         }}\n\
         const icon = () => null, tr = (s) => s, copyText = () => {{}}, state = {{ data: {{}}, token: \"t\" }};\n\
         const look = {{ theme: \"light\" }}, render = () => {{}};\n\
         globalThis.matchMedia = () => ({{ matches: false, addEventListener() {{}} }});\n\
         let clock = 1000000; Date.now = () => clock;\n\
         const timers = [];\n\
         globalThis.setTimeout = (f, ms) => timers.push([ms, f]);\n\
         const fire = () => {{ for (const [ms, f] of timers.splice(0)) {{ clock += ms; f(); }} }};\n\
         let urls = 0; const revoked = [];\n\
         URL.createObjectURL = () => `blob:${{++urls}}`; URL.revokeObjectURL = (u) => revoked.push(u);\n\
         globalThis.Image = class {{ set src(u) {{ this.naturalWidth = 80; this.naturalHeight = 20; Promise.resolve().then(() => this.onload()); }} }};\n\
         const asked = [];\n\
         let now = 0, most = 0, answer = () => [200, {{}}];\n\
         globalThis.fetch = async (path, options) => {{\n\
           const body = JSON.parse(options.body);\n\
           asked.push(`${{body.kind}}:${{body.source}}:${{body.dark ? \"dark\" : \"light\"}}`);\n\
           now++; most = Math.max(most, now);\n\
           await new Promise((r) => r());\n\
           now--;\n\
           const [status, headers] = answer(body);\n\
           return new Response(status === 200 ? \"<svg/>\" : \"{{}}\", {{ status, headers: {{ \"X-Baseline\": \"0.75\", ...headers }} }});\n\
         }};\n\
         {rules}\n{drawing}\n\
         const text = (n) => n == null ? \"\" : typeof n === \"string\" ? n : n.tag === \"img\" ? `[img ${{n.style.verticalAlign || \"\"}}]` : n.children.map(text).join(\"\");\n\
         const settle = async (timed, n = 300) => {{ for (let i = 0; i < n; i++) {{ if (timed) fire(); await new Promise((r) => r()); }} }};\n\
         (async () => {{\n{scenario}\n}})();"
    );
    let out = Command::new("node").arg("-e").arg(program).output().ok()?;
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    Some(serde_json::from_slice(&out.stdout).unwrap())
}

/// Maths drawn on the baseline, the source kept where nothing is drawn, failures kept and busy
/// answers asked again.
#[test]
fn web_drawings_show_the_source_until_drawn_and_when_they_cannot_be() {
    let Some(got) = web_drawing(
        r#"answer = (body) => [body.kind === "mermaid" ? 503 : body.source.includes("bad") ? 422 : 200, {}];
           const source = "so $x$ and $\\bad$ and $y$ and $z$\n\n```mermaid\ngraph TD\n```\n";
           const first = markdown(source);
           const loading = text(first);
           await settle(true);
           const shown = text(first);
           const asks = asked.length;
           const again = text(markdown(source));
           await settle(true);
           look.theme = "dark";
           markdown(source);
           await settle(true);
           console.log(JSON.stringify({ loading, shown, again, asks, asked, most }));"#,
    ) else {
        eprintln!("node isn't installed: not checked");
        return;
    };
    // While loading: the source, as written.
    assert_eq!(got["loading"], "so $x$ and $\\bad$ and $y$ and $z$graph TD");
    // Drawn maths sits on the baseline: a quarter of its 20 px below it, at 1.21/16 em a pixel.
    let em = format!("[img {}em]", -0.25 * 20.0 * 1.21 / 16.0);
    let shown = format!("so {em} and $\\bad$ and {em} and {em}graph TD");
    assert_eq!(got["shown"], shown.as_str(), "maths that doesn't draw and a busy server leave the source");
    // Drawn again, what's kept shows at once; what doesn't draw isn't asked again, and busy is.
    assert_eq!(got["again"], shown.as_str());
    let asked: Vec<&str> = got["asked"].as_array().unwrap().iter().map(|a| a.as_str().unwrap()).collect();
    let asks = got["asks"].as_u64().unwrap() as usize;
    assert_eq!(asked[..asks].iter().filter(|a| a.starts_with("mermaid")).count(), 4, "{asked:?}");
    assert_eq!(
        asked[asks..].iter().filter(|a| a.ends_with(":light")).copied().collect::<Vec<_>>(),
        ["mermaid:graph TD:light"; 4]
    );
    // Another theme is drawn again.
    assert!(asked.contains(&"math:x:dark") && asked.contains(&"mermaid:graph TD:dark"), "{asked:?}");
    assert!(got["most"].as_u64().unwrap() <= 2, "{}", got["most"]);
}

#[test]
fn web_drawings_wait_as_long_as_the_server_says_before_asking_again() {
    let Some(got) = web_drawing(
        r#"let refused = 0;
           answer = (body) => body.source === "x" && refused++ === 0 ? [429, { "Retry-After": "3" }] : [200, {}];
           const node = markdown("so $x$ and $y$");
           await settle(false);
           const before = [...asked];
           const waits = timers.map(([ms]) => ms);
           // Asked for meanwhile: it waits too.
           markdown("then $z$");
           await settle(false);
           const meanwhile = [...asked];
           fire();
           await settle(false);
           console.log(JSON.stringify({ before, waits, meanwhile, after: asked, shown: text(node) }));"#,
    ) else {
        eprintln!("node isn't installed: not checked");
        return;
    };
    assert_eq!(got["before"], serde_json::json!(["math:x:light", "math:y:light"]));
    assert_eq!(got["waits"], serde_json::json!([3000]));
    assert_eq!(got["meanwhile"], got["before"]);
    assert_eq!(got["after"], serde_json::json!(["math:x:light", "math:y:light", "math:x:light", "math:z:light"]));
    let em = format!("[img {}em]", -0.25 * 20.0 * 1.21 / 16.0);
    assert_eq!(got["shown"], format!("so {em} and {em}").as_str());
}

#[test]
fn web_drawings_keep_the_last_few_hundred_and_give_back_the_others() {
    let Some(got) = web_drawing(
        r#"const many = Array.from({ length: 301 }, (_, k) => `$x_{${k}}$`).join(" ");
           markdown(many);
           await settle(false, 20000);
           const kept = drawings.size, gone = [...revoked];
           markdown("$x_{0}$");
           await settle(false);
           console.log(JSON.stringify({ kept, gone, asked: asked.length }));"#,
    ) else {
        eprintln!("node isn't installed: not checked");
        return;
    };
    assert_eq!(got["kept"], 300);
    assert_eq!(got["gone"], serde_json::json!(["blob:1"]));
    // The one let go is fetched again when it shows again.
    assert_eq!(got["asked"], 302);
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

/// The Usage page's sums (app.js, from `niceCeiling` to the page itself), run in Node in a time
/// zone behind UTC, with British dates: what `expression` comes to, as JSON. `None` where Node
/// isn't installed.
fn usage_sums(expression: &str) -> Option<serde_json::Value> {
    let program = format!(
        "const dateLocale = () => \"en-GB\";\n{}\nconsole.log(JSON.stringify({expression}));",
        app_js_between("function niceCeiling(", "// Usage, from the rail")
    );
    let out = Command::new("node").arg("-e").arg(program).env("TZ", "America/Los_Angeles").output().ok()?;
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    Some(serde_json::from_slice(&out.stdout).unwrap())
}

#[test]
fn the_usage_chart_tops_out_at_a_round_number_and_names_its_lines() {
    let Some(tops) = usage_sums("[0, 1, 3, 950, 1000, 2400001, 2500000, 7300000, 61000000].map(niceCeiling)") else {
        eprintln!("node isn't installed: not checked");
        return;
    };
    assert_eq!(tops, serde_json::json!([1, 1, 3, 1000, 1000, 2500000, 2500000, 8000000, 80000000]));
    // Tokens, then money (in millionths of a dollar): a half step keeps its digits.
    let lines = usage_sums(
        "[[5e6, 0], [2.5e6, 0], [1.25e6, 0], [12500, 0], [500, 0], [0, 0], [5e6, 1], [2.5e6, 1], [125000, 1], [0, 1]].map(([v, cost]) => axisLabel(v, cost))",
    )
    .unwrap();
    assert_eq!(lines, serde_json::json!(["5M", "2.5M", "1.25M", "12.5k", "500", "0", "$5", "$2.50", "$0.125", "$0"]));
}

#[test]
fn usage_shares_are_whole_percents_and_a_period_is_compared_with_the_one_before() {
    let Some(percents) = usage_sums(
        "[[0, 100], [1, 1000], [1, 100], [374, 1000], [375, 1000], [1000, 1000], [5, 0]].map(([part, whole]) => percentOf(part, whole))",
    ) else {
        eprintln!("node isn't installed: not checked");
        return;
    };
    assert_eq!(percents, serde_json::json!(["0", "<1", "1", "37", "38", "100", "0"]));
    let changes = usage_sums(
        "[[500, null], [500, undefined], [500, 0], [1000, 1000], [1010, 1000], [990, 1000], [1011, 1000], [1240, 1000], [600, 1000], [0, 1000]].map(([now, before]) => usageChange(now, before))",
    )
    .unwrap();
    assert_eq!(
        changes,
        serde_json::json!([
            // An older server doesn't say what came before: no sentence.
            null,
            null,
            { "kind": "none" },
            { "kind": "same" },
            { "kind": "same" },
            { "kind": "same" },
            { "kind": "more", "percent": 1 },
            { "kind": "more", "percent": 24 },
            { "kind": "fewer", "percent": 40 },
            { "kind": "fewer", "percent": 100 },
        ])
    );
}

#[test]
fn usage_days_keep_their_date_west_of_utc_and_tick_back_from_today() {
    // Midnight UTC on the 8th is still the 7th in Los Angeles, where this runs: the day is worded
    // as the workspace's date all the same.
    let Some(days) = usage_sums(
        "[civilWords(civilDate(\"2026-11-08\"), { day: \"numeric\", month: \"short\" }), civilWords(civilDate(\"2026-03-01\"), { weekday: \"short\" }), civilDate(\"\"), civilDate(\"Nov 8\"), civilDate(undefined)]",
    ) else {
        eprintln!("node isn't installed: not checked");
        return;
    };
    assert_eq!(days, serde_json::json!(["8 Nov", "Sun", null, null, null]));
    let ticks = usage_sums("[7, 30, 90].map(usageTicks)").unwrap();
    assert_eq!(ticks, serde_json::json!([[0, 1, 2, 3, 4, 5, 6], [1, 8, 15, 22, 29], [5, 19, 33, 47, 61, 75, 89]]));
}

#[test]
fn a_plan_window_resets_in_minutes_then_hours_then_at_a_time() {
    let Some(resets) =
        usage_sums("[-5, 0, 20000, 1500000, 3599000, 3600000, 9000000, 86399000, 86400000].map(resetsIn)")
    else {
        eprintln!("node isn't installed: not checked");
        return;
    };
    assert_eq!(
        resets,
        serde_json::json!([
            null,
            null,
            { "unit": "min", "n": 1 },
            { "unit": "min", "n": 25 },
            { "unit": "min", "n": 59 },
            { "unit": "h", "n": 1 },
            { "unit": "h", "n": 3 },
            { "unit": "h", "n": 23 },
            { "unit": "time" },
        ])
    );
}

#[test]
fn usage_leads_with_money_only_when_something_cost_some() {
    // Ollama's turns are recorded with a cost of zero: they read as their tokens, as unpriced ones do.
    let Some(leads) =
        usage_sums("[{ cost_micros: 1 }, { cost_micros: 0 }, { cost_micros: null }, {}, null, undefined].map(hasCost)")
    else {
        eprintln!("node isn't installed: not checked");
        return;
    };
    assert_eq!(leads, serde_json::json!([true, false, false, false, false, false]));
}

#[test]
fn a_model_under_two_providers_gets_its_provider_in_its_ids() {
    let Some(keys) = usage_sums(
        "modelKeys([{ provider: \"codex\", model: \"gpt-5\" }, { provider: \"claude_code\", model: \"claude_code/default\" },\n\
         { provider: \"opencode\", model: \"gpt-5\" }, { provider: \"\", model: \"old/model\" }])",
    ) else {
        eprintln!("node isn't installed: not checked");
        return;
    };
    assert_eq!(keys, serde_json::json!(["codex-gpt-5", "claude_code-default", "opencode-gpt-5", "old-model"]));
}

#[test]
fn the_usage_switch_says_the_period_of_the_report_on_the_page() {
    let Some(ranges) = usage_sums(
        "[usageRange({ days: new Array(90) }, 90), usageRange({ days: new Array(30) }, 7), usageRange(null, 7), usageRange({ days: new Array(12) }, 90)]",
    ) else {
        eprintln!("node isn't installed: not checked");
        return;
    };
    // Asked and answered; an older server's 30 days, or the report kept after a load failed; no
    // report yet; a length that is no period.
    assert_eq!(ranges, serde_json::json!([90, 30, 7, 90]));
}
