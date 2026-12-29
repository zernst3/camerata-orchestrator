#![allow(clippy::unwrap_used, clippy::expect_used)]
//! #195, #197 and #198, clicked through on the whole-app harness (#757): the live scan view tells
//! the truth while an inspection started by a click runs, and after it ends.
//!
//! Before **Start inspection** the test puts a watcher in the page that writes down every state
//! the live view shows: each row of the deterministic panel and its count, and whether the stall
//! warning ever came up. The inspection runs on the recorded judgments (the finder's turns over
//! the real API transport and its scripted wire, the other passes behind the fake batch API), so
//! no model is called. Then the test reads what was shown:
//!
//! * #198: no row ever shows the server's raw word `starting` (a tool not started says so);
//!   every row that reads "not checked" says why and shows no findings count; the count line
//!   names the tools that checked nothing whenever a row does.
//!   a check that waits for its turn says "not started yet", never "queued".
//! * Every check carries the name people read and says what it does, never the server's key.
//! * When the AI review works on its first part, every other tool is over: none waits for it.
//! * #195: the stall warning never came up over a run that was working.
//! * the progress line names the local checks before the AI review's parts are known and counts
//!   them from then on, never "0/0 passes"; Agent activity, open from the start, never tells the
//!   person to start a run.
//! * #197: the usage meter in the nav counts the finder's calls and the batch rows: before the fix
//!   it read zero calls after an inspection whose report shows what it spent.
//!
//! The finder's pieces are held (the harness's finder gate) until the page has shown the
//! deterministic panel of the running job: the recorded run is fast enough to end inside one of
//! the live view's polls, and then no poll would see it running.
//!
//! A second test (#948) has the finder's first send answered with a 429 asking for an eight second
//! wait, which the transport really waits out: the live view says the scan is waiting on the
//! provider's rate limit and when it retries, never warns of a stall, and drops the line once the
//! retry goes out while the run is still working.
//!
//! Run it with `scripts/clickthrough.sh`.

// The shared harness: this binary uses part of it, the other lanes use the rest.
#[allow(dead_code)]
#[path = "clickthrough/support.rs"]
mod support;

/// The whole-app server: the router in this process, with the recorded judgments in scope.
#[allow(dead_code)]
#[path = "clickthrough/app_server.rs"]
mod app_server;

/// The command line's zero-token rehearsal kit (#568), shared, not copied.
#[path = "../../cli/tests/rehearsal/mod.rs"]
mod rehearsal;

use std::sync::atomic::Ordering;

use serde_json::{json, Value};

use support::{get_json, js_str, Seed, Stack, INSPECTION, RULES};

/// The watcher: on every change to the page, it notes each deterministic row (name, state words,
/// reason, `data-status`), the panel's count line and whether the stall warning shows.
const WATCH: &str = r#"(() => {
  window.__liveView = { rows: [], counts: [], stall: false, progress: [], noAgents: [] };
  const seen = new Set();
  const look = () => {
    const v = window.__liveView;
    if (document.querySelector('.scan-stall-warning')) { v.stall = true; }
    const progress = document.querySelector('.job-progress-label');
    if (progress && !v.progress.includes(progress.textContent)) { v.progress.push(progress.textContent); }
    const noAgents = document.querySelector('.agent-drawer-empty');
    if (noAgents && !v.noAgents.includes(noAgents.textContent)) { v.noAgents.push(noAgents.textContent); }
    const drawer = document.querySelector('.agent-activity-toggle');
    if (drawer && !v.opened) { v.opened = true; setTimeout(() => drawer.click(), 0); }
    const count = document.querySelector('.det-progress-count');
    if (count && !v.counts.includes(count.textContent)) { v.counts.push(count.textContent); }
    for (const row of document.querySelectorAll('.det-tool')) {
      const name = (row.querySelector('.det-tool-name') || {}).textContent || '';
      const state = ((row.querySelector('.det-tool-state') || row.querySelector('.det-tool-findings') || {}).textContent) || '';
      const reason = ((row.querySelector('.det-tool-reason') || {}).textContent) || '';
      const status = row.getAttribute('data-status') || '';
      const key = [name, state, reason, status].join('|');
      if (!seen.has(key)) { seen.add(key); v.rows.push({ name, state, reason, status }); }
    }
  };
  new MutationObserver(look).observe(document.body, { subtree: true, childList: true, characterData: true, attributes: true });
  look();
  return true;
})()"#;

#[test]
#[serial_test::serial(process_env)]
fn the_live_scan_view_shows_true_tool_states_no_false_stall_and_the_finders_spend() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);

    // Start an inspection as a person does: browse to the seeded repository, propose rules,
    // inspect, read the pre-flight and press Start, with the watcher in place.
    stack.propose_rules();
    stack.press_inspect();
    stack.wait_for_start_on();
    assert_eq!(stack.js(WATCH), json!(true), "the watcher is in place");
    // The recorded run can end inside one of the live view's polls (every second and a half), so
    // the finder's pieces are held until the page has shown the deterministic panel of the
    // running job: the test then looks at the live view, not at a race with it.
    // The hold opens the gate when dropped, so a failed wait below never leaves the run stuck.
    let held = stack.app_server().finder_gate.hold();
    stack.press_start();
    stack.wait_for(
        "the deterministic panel of the running inspection",
        "!!document.querySelector('.det-tool') && !!document.querySelector('.det-progress-count')",
    );
    // The parts of the AI review are counted while they run.
    stack.wait_for(
        "the progress line to count the parts of the AI review",
        "/^0\\/[1-9][0-9]* passes/.test((document.querySelector('.job-progress-label') || \
         { textContent: '' }).textContent.trim())",
    );
    // The first model call has gone out and is held: every tool is over by now, and the page has
    // had the time of that count to say so.
    stack.wait_for(
        "every tool to be over while the AI review works on its first part",
        "[...document.querySelectorAll('.det-tool')].every(r => \
         ['done', 'not_checked'].includes(r.getAttribute('data-status')))",
    );
    let panel = stack.text(".det-progress");
    for text in [
        "Camerata's own checks",
        "Whole-project checks such as database access rules, unused code and imports across layers.",
        "Known problems in packages",
    ] {
        assert!(panel.contains(text), "{text}: {panel}");
    }
    for key in ["architectural", "dep-audit", "run after it"] {
        assert!(!panel.contains(key), "{key}: {panel}");
    }
    drop(held);

    // The run ends on its results, with the actual cost the run's own meter recorded. The
    // estimate before the run uses the same value class, so the wait reads the label: the
    // estimate is on screen from the start and would not wait for the run at all.
    stack.wait_for_within(
        "the run's actual cost on the results",
        "[...document.querySelectorAll('.audit-cost-label')].some(e => \
         e.textContent.trim() === 'Actual cost')",
        support::RUN_PATIENCE,
    );
    // The harness returns an object read by reference as null, so the notes come back as text.
    let shown: Value = serde_json::from_str(&stack.js_string("JSON.stringify(window.__liveView)"))
        .expect("the watcher's notes are JSON");
    let rows = shown["rows"].as_array().cloned().unwrap_or_default();
    let counts: Vec<String> = shown["counts"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|c| c.as_str().unwrap_or_default().to_string())
        .collect();

    // #198: the deterministic panel showed, and every state it showed was true.
    assert!(
        !rows.is_empty(),
        "the deterministic panel showed while the run worked: {shown}"
    );
    for row in &rows {
        let state = row["state"].as_str().unwrap_or_default();
        assert_ne!(
            state, "starting",
            "a tool not started says so, never the server's raw word: {row}"
        );
        assert_ne!(state, "queued", "{row}");
        if row["status"] == "starting" {
            assert_eq!(state, "not started yet", "{row}");
        }
        if row["status"] == "not_checked" {
            assert_eq!(state, "not checked", "{row}");
            assert!(
                !row["reason"].as_str().unwrap_or_default().trim().is_empty(),
                "a tool that checked nothing says why: {row}"
            );
        }
        if state.contains("finding") {
            assert_eq!(
                row["status"], "done",
                "only a tool that checked shows a findings count: {row}"
            );
        }
    }
    let any_not_checked = rows.iter().any(|r| r["status"] == "not_checked");
    if any_not_checked {
        assert!(
            counts.iter().any(|c| c.contains("not checked")),
            "the count line names the tools that checked nothing: {counts:?}"
        );
    }

    // The progress line and Agent activity said what went on.
    let all_of = |list: &str| -> Vec<String> {
        shown[list]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| t.as_str().map(str::to_string))
            .collect()
    };
    let progress = all_of("progress");
    assert!(
        !progress.iter().any(|p| p.contains("0/0")),
        "parts were running: {progress:?}"
    );
    for text in all_of("noAgents") {
        assert!(!text.contains("start a run"), "a run was going: {text}");
    }

    // #195: the run worked the whole time, so the stall warning never came up.
    assert_eq!(
        shown["stall"],
        json!(false),
        "the stall warning came up over a working run: {shown}"
    );

    // #197: the usage meter in the nav counts the finder's calls and the batch rows. Here the
    // other passes' real-time calls go to the rehearsal's model, which stands in for the shared
    // client that feeds the meter in the app, so the meter hears of exactly the finder's turns
    // and the batch rows here: one call more is a real one.
    let server = stack.app_server();
    let finder_turns = server.finder.turns.load(Ordering::SeqCst);
    let batch_rows = server
        .batches
        .accepted
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .len();
    assert!(
        finder_turns > 0,
        "the recorded finder answered: the run went elsewhere"
    );
    let usage = get_json(&format!("{}/api/usage", stack.server));
    let calls = usage["calls"].as_u64().unwrap_or_default() as usize;
    assert_eq!(
        calls,
        finder_turns + batch_rows,
        "the usage meter heard of {calls} calls; the finder made {finder_turns} and the batches \
         returned {batch_rows} rows, and nothing else may call a model: {usage}"
    );
    stack.wait_for(
        "the nav's usage meter to show the calls the server counted",
        &format!(
            "[...document.querySelectorAll('.usage-meter .usage-num')].map(e => \
             e.textContent.trim()).pop() === {}",
            support::js_str(&calls.to_string())
        ),
    );
    let nav = stack.text(".usage-meter");
    assert!(
        !nav.contains("$0.00"),
        "the usage meter shows what the run spent: {nav}"
    );
}

/// #1514: the run chip is on every screen of the project and on Projects while the run goes on, says
/// the same numbers as the Inspection, leads back to what the run does and goes when it has ended.
/// Going through the menu meanwhile (#1253) stops nothing.
#[test]
#[serial_test::serial(process_env)]
fn the_run_chip_is_on_every_screen_and_leads_back_to_the_run() {
    const CHIP: &str = "[data-control='run-status-chip']";
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.propose_rules();
    stack.press_inspect();
    stack.wait_for_start_on();
    let held = stack.app_server().finder_gate.hold();
    stack.press_start();
    stack.wait_for(
        "the parts of the AI review",
        "/^0\\/[1-9][0-9]* passes/.test(T.text('.job-progress-label').trim())",
    );
    let label = stack.text(".job-progress-label");
    let parts = label.trim().trim_start_matches("0/");
    let parts = parts.split(' ').next().unwrap_or_default();
    let word = if parts == "1" { "part" } else { "parts" };
    let says = format!("Inspection running: 0 of {parts} {word}");
    let chip_says = |words: &str| {
        let expr = format!("T.text({}).trim()", js_str(CHIP));
        stack.wait_reads("the run chip", &expr, words);
    };

    chip_says(&says);
    stack.go_to_menu();
    chip_says(&says);
    stack.open_screen_meanwhile(&RULES);
    chip_says(&says);
    stack.go_to_projects_meanwhile();
    chip_says(&format!("Acme Portal: {says}"));
    stack.click(CHIP, "");
    stack.wait_for_screen(&INSPECTION);
    stack.wait_reads("the keyboard", "document.activeElement?.id", "run-status");
    stack.wait_text("[data-control='stop-inspection']", "Stop inspection");
    chip_says(&says);

    stack.go_to_menu();
    drop(held);
    stack.wait_for(
        "the chip to go with the end of the run",
        &format!("T.count({}) === 0", js_str(CHIP)),
    );
    stack.open_screen(&INSPECTION);
    stack.wait_for(
        "the run's actual cost on the results",
        "[...document.querySelectorAll('.audit-cost-label')].some(e => \
         e.textContent.trim() === 'Actual cost')",
    );
}

/// The waiting line's watcher: every text the line showed, whether the stall warning ever came up,
/// and whether the line went away while the run was still working (the Stop button still there).
const WATCH_WAIT: &str = r#"(() => {
  window.__waitView = { lines: [], stall: false, goneWhileRunning: false };
  const look = () => {
    const v = window.__waitView;
    if (document.querySelector('.scan-stall-warning')) { v.stall = true; }
    const line = document.querySelector('.scan-provider-wait-text');
    if (line && !v.lines.includes(line.textContent)) { v.lines.push(line.textContent); }
    if (!line && v.lines.length > 0 && document.querySelector('.audit-thinking')) {
      v.goneWhileRunning = true;
    }
  };
  new MutationObserver(look).observe(document.body, { subtree: true, childList: true, characterData: true, attributes: true });
  look();
  return true;
})()"#;

/// How long the provider asks the finder to wait: past two polls of the live view, well inside
/// the harness's patience.
const RATE_LIMIT_SECS: u64 = 8;

#[test]
#[serial_test::serial(process_env)]
fn a_rate_limit_wait_shows_as_a_wait_with_its_retry_time_and_goes_when_the_retry_does() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    // The finder's first send is answered with a 429 asking for an eight second wait, waited out
    // for real; every send after it is answered well.
    let server = stack.app_server();
    server
        .finder
        .hiccup_wait_secs
        .store(RATE_LIMIT_SECS, Ordering::SeqCst);
    server.finder.hiccups_left.store(1, Ordering::SeqCst);

    stack.propose_rules();
    stack.press_inspect_button();
    stack.wait_for_start_on();
    assert_eq!(stack.js(WATCH_WAIT), json!(true), "the watcher is in place");
    stack.press_start();

    // The provider asked to wait: the live view says so, and when the retry goes out.
    stack.wait_for(
        "the waiting line of the running inspection",
        "!!document.querySelector('.scan-provider-wait-text')",
    );
    // Pieces not yet started wait at the gate from here, so the run is still working once the
    // retry has gone out; the hold opens the gate again when dropped.
    let held = server.finder_gate.hold();
    stack.wait_for(
        "the waiting line to go once the retry went out, the run still working",
        "window.__waitView.goneWhileRunning === true",
    );
    drop(held);
    stack.wait_for_within(
        "the run's actual cost on the results",
        "[...document.querySelectorAll('.audit-cost-label')].some(e => \
         e.textContent.trim() === 'Actual cost')",
        support::RUN_PATIENCE,
    );

    let shown: Value = serde_json::from_str(&stack.js_string("JSON.stringify(window.__waitView)"))
        .expect("the watcher's notes are JSON");
    let lines: Vec<String> = shown["lines"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|l| l.as_str().unwrap_or_default().to_string())
        .collect();
    assert!(!lines.is_empty(), "the waiting line showed: {shown}");
    for line in &lines {
        let left = line
            .strip_prefix("Waiting on the provider's rate limit, retrying ")
            .unwrap_or_else(|| panic!("the line names the rate limit: {line}"));
        let secs: Option<u64> = left
            .strip_prefix("in ")
            .and_then(|s| s.strip_suffix('s'))
            .and_then(|s| s.parse().ok());
        assert!(
            left == "now" || secs.is_some_and(|s| s <= RATE_LIMIT_SECS * 6 / 5),
            "the line says when the retry goes out, within the wait asked for: {line}"
        );
    }
    assert_eq!(
        shown["stall"],
        json!(false),
        "the stall warning came up over a wait the provider asked for: {shown}"
    );
    assert_eq!(
        server.finder.hiccups_played.load(Ordering::SeqCst),
        1,
        "the 429 was played"
    );
}
