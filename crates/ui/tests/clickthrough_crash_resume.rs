#![allow(clippy::unwrap_used, clippy::expect_used)]
//! #1188 (Inspection ready A7): after a crash mid-inspection, or after a normal Stop, opening the
//! app again returns where you were, offers **Run what remains**, and running it finishes the
//! inspection with no finding lost or doubled, without asking the model again for work that was
//! already stored.
//!
//! Each test drives the whole app on the harness of #757 the way the operator does: open the
//! project, browse to the repository, **Propose rules**, **Inspect code against selected rules**,
//! read the pre-flight and press **Start inspection**. The repository is large enough for the
//! finder to cut it into several pieces. The harness lets the first two pieces run and stores
//! them, and holds the rest, so the run is still working when it is cut short:
//!
//! * the crash test sends SIGKILL to the app's server process (`Stack::crash`; the server is the
//!   test binary started again, `clickthrough/app_process.rs`). No destructor runs: the run keeps
//!   its lock file, its open segment and its status as the kill left them, and the test reads that
//!   from disk before the app is opened again;
//! * the Stop test presses **Stop inspection**, then closes the app (`Stack::close`).
//!
//! Then the test opens the app again over the same folders, opens the project (the saved draft
//! asks to **Continue where you left off**), reads that the screen shows the interrupted
//! inspection with **Run what remains** on it (the restored draft is open, which is where the offer
//! used to be hidden), runs it, and compares what the screen shows with an uninterrupted run of the
//! same seed: the same counts of findings and queue rows, the same end state, one saved inspection
//! and the same exported rows. The reopened server must also have sent fewer pieces to the finder
//! than a whole run does: what was stored was reused.
//!
//! Its own test binary, so this story adds its file here and never edits `clickthrough.rs`. Run it
//! with `cargo test -p camerata-ui --features liveview-review --test clickthrough_crash_resume`,
//! or one test with `scripts/clickthrough.sh a_crash_mid_inspection`: the script passes its
//! argument to cargo as a test NAME filter, so the name of this binary matches no test.

// The shared harness: this binary uses part of it, the other lanes use the rest.
#[allow(dead_code)]
#[path = "clickthrough/support.rs"]
mod support;

/// The whole-app server: the router in this process, with the recorded judgments in scope. The
/// server of this binary's tests is this same code in a process of its own.
#[allow(dead_code)]
#[path = "clickthrough/app_server.rs"]
mod app_server;

/// The command line's zero-token rehearsal kit (#568), shared, not copied.
#[path = "../../cli/tests/rehearsal/mod.rs"]
mod rehearsal;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use camerata_server::run_store::{liveness_of, Liveness};
use serde_json::{json, Value};

use support::{get_json, Seed, Stack, INSPECTION};

/// How many finder pieces run, and are stored, before the cut.
const PIECES_BEFORE_THE_CUT: usize = 2;

/// How the first run is cut short.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cut {
    /// The app's server process is killed (SIGKILL) with the run still working.
    Crash,
    /// The operator presses **Stop inspection**, then closes the app.
    Stop,
}

// ── The seed ──────────────────────────────────────────────────────────────────────────────

/// The base project with a repository of about 1.2 MB of Python in six folders: the finder cuts
/// it into several pieces (it aims for 240 KB a piece), so a run can be cut with some pieces
/// stored and some not yet sent.
const SEVERAL_PIECES: Seed = Seed::variant("base").then(a_repository_of_several_pieces);

fn a_repository_of_several_pieces(project: &support::SeededProject) {
    support::ready_to_inspect(project);
    let unit = "def handler_{n}(request, store):\n    value = store.read(request.key_{n})\n    \
                return value\n\n";
    for folder in 0..6 {
        let dir = project.clone.join(format!("service_{folder}"));
        std::fs::create_dir_all(&dir).expect("a folder");
        for file in 0..10 {
            let mut text = String::new();
            let mut n = 0;
            while text.len() < 20_000 {
                text.push_str(&unit.replace("{n}", &format!("{folder}_{file}_{n}")));
                n += 1;
            }
            std::fs::write(dir.join(format!("module_{file}.py")), text).expect("a file");
        }
    }
    for args in [
        vec!["add", "-A"],
        vec![
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "-q",
            "-m",
            "more code",
        ],
    ] {
        let out = std::process::Command::new("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .args(&args)
            .current_dir(project.clone)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .output()
            .expect("git runs");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

// ── The clicks ────────────────────────────────────────────────────────────────────────────

/// Browse to the seeded repository, propose rules, inspect and read the pre-flight, up to the
/// point where **Start inspection** is on. The same clicks as the live scan view's click-through.
fn up_to_start(stack: &Stack) {
    stack.propose_rules();
    stack.press_inspect_button();
    stack.wait_for_start_on();
}

/// The id of the newest job the page has followed, from the request log.
fn job_the_page_follows(stack: &Stack) -> Option<String> {
    stack.requests().iter().rev().find_map(|r| {
        r.path()
            .strip_prefix("/api/onboard/audit/job/")
            .filter(|id| !id.contains('/'))
            .map(str::to_string)
    })
}

/// Wait until the server's job the page follows has ended, and return how many findings its report
/// has.
fn wait_for_the_job_to_end(stack: &Stack) -> usize {
    let started = Instant::now();
    loop {
        let job = job_the_page_follows(stack)
            .map(|job| get_json(&format!("{}/api/onboard/audit/job/{job}", stack.server)));
        if let Some(job) = job.filter(|j| j["job"]["status"] == "done") {
            return job["job"]["report"]["findings"]
                .as_array()
                .expect("a finished job has its report")
                .len();
        }
        assert!(
            started.elapsed() < Duration::from_secs(180),
            "the inspection's job did not end"
        );
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Wait for the finished inspection's results: first the server's job the page follows (a screen
/// that already shows an earlier run's cost would pass a wait on the label alone), then the actual
/// cost the run's own meter recorded, on the screen that draws this job's report and no longer the
/// one of the run that was cut short.
fn wait_for_results(stack: &Stack) {
    let findings = wait_for_the_job_to_end(stack);
    stack.wait_for(
        "the finished job's own report",
        &format!("{FINDINGS_ON_SCREEN} === {findings}"),
    );
    stack.wait_for(
        "the finished inspection's results",
        "[...document.querySelectorAll('.audit-cost-label')].some(e => \
         e.textContent.trim() === 'Actual cost')",
    );
}

/// The number in the report's "N findings" line; not a number while there is no such line.
const FINDINGS_ON_SCREEN: &str = r"parseInt(((document.querySelector('.onboard').innerText
     .match(/^\s*([\d,]+) findings\s*$/m) || [])[1] || '').replace(/,/g, ''), 10)";

/// How many of the inspection settings' controls are locked (a run is in flight).
const LOCKED_SETTINGS: &str = "document.querySelectorAll('.onboard-inspection-settings \
     select:disabled, .onboard-inspection-settings input:disabled, \
     .onboard-inspection-settings button:disabled').length";

/// Wait until the first element matching `selector` has held the same place on the page for three
/// looks in a row, so a press on it lands where it was read. A restored draft draws in steps (the
/// rules, then the report of the run, then the tables), and each step can move what is below it.
fn wait_until_still(stack: &Stack, selector: &str) {
    let started = Instant::now();
    let mut last = String::new();
    let mut same = 0;
    while same < 3 {
        let place = stack.js_string(&format!(
            "(() => {{ const e = document.querySelector('{selector}'); if (!e) return ''; \
             const r = e.getBoundingClientRect(); return [r.top, r.left, r.width, r.height, \
             window.scrollY].join(','); }})()"
        ));
        if !place.is_empty() && place == last {
            same += 1;
        } else {
            same = 0;
            last = place;
        }
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "{selector} kept moving on the page"
        );
        std::thread::sleep(Duration::from_millis(300));
    }
}

// ── What the screen shows ─────────────────────────────────────────────────────────────────

/// The counts the results screen draws, read from its text: how many findings it says there are,
/// how many rows the Queue holds, and the banner of the parts that did not run.
#[derive(Debug, Clone, PartialEq, Eq)]
struct OnScreen {
    findings: u32,
    high_severity: u32,
    enforced: u32,
    suppressed: u32,
    files_scanned: u32,
    queue_rows: u32,
    not_assessed: u32,
    /// "Incomplete: N pass(es) or stage(s) did not run", 0 when the banner is not there.
    parts_that_did_not_run: u32,
}

/// What the screen shows once it has stopped changing: the same three times, a second apart. The
/// results follow the job by polling, so the poll after the job ended is what draws its report.
fn settled_on_screen(stack: &Stack) -> OnScreen {
    // The Queue's number is that of the table, which can be behind the report for longer than the
    // wait below.
    every_row_read(stack);
    let started = Instant::now();
    let mut last = on_screen(stack);
    let mut same = 0;
    while same < 3 {
        std::thread::sleep(Duration::from_secs(1));
        let now = on_screen(stack);
        if now == last {
            same += 1;
        } else {
            same = 0;
            last = now;
        }
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "the results kept changing: {last:?}"
        );
    }
    last
}

fn on_screen(stack: &Stack) -> OnScreen {
    let text = stack.js_string("document.querySelector('.onboard').innerText");
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let number_before = |suffix: &str| -> u32 {
        lines
            .iter()
            .find_map(|l| l.strip_suffix(suffix).and_then(|n| n.trim().parse().ok()))
            .unwrap_or_else(|| panic!("the screen has no line ending '{suffix}': {text}"))
    };
    let number_after = |label: &str| -> u32 {
        let at = lines
            .iter()
            .position(|l| *l == label)
            .unwrap_or_else(|| panic!("the screen has no '{label}' line: {text}"));
        lines[at + 1]
            .parse()
            .unwrap_or_else(|_| panic!("a number after '{label}': {text}"))
    };
    let not_run = lines
        .iter()
        .find_map(|l| {
            l.strip_prefix("Incomplete: ")
                .and_then(|rest| rest.split_whitespace().next())
                .and_then(|n| n.parse().ok())
        })
        .unwrap_or(0);
    OnScreen {
        findings: number_before(" findings"),
        high_severity: number_before(" high severity findings"),
        enforced: number_before(" enforced (new)"),
        suppressed: number_before(" suppressed (debt/waived)"),
        files_scanned: number_before(" files scanned"),
        queue_rows: number_after("Queue"),
        not_assessed: number_after("Not assessed"),
        parts_that_did_not_run: not_run,
    }
}

/// Wait until the table holds every row of the report on the screen. After a resume the page draws
/// the new report beside the table of the run that was cut short, which is whole in itself ("41 of
/// 41 rows shown") until the new rows are read. The two agree once the numbers on the buttons add
/// up to the report's findings.
fn every_row_read(stack: &Stack) {
    stack.wait_for(
        "every row of the report read into the table",
        &r#"T.count('.review-shown') === 1
         && T.count('[data-control="review-feed-progress"]') === 0
         && T.count('[data-control="review-unread"]') === 0
         && [...document.querySelectorAll('.kind-tab')]
              .map(e => e.textContent.trim().match(/^(?:Queue|Conventions|No convention|Not assessed)\s*([\d,]+)$/))
              .reduce((sum, m) => sum + (m ? parseInt(m[1].replace(/,/g, ''), 10) : 0), 0)
            === FINDINGS"#
            .replace("FINDINGS", FINDINGS_ON_SCREEN),
    );
}

/// Press the one table's **Export CSV** and read the file the app saved: its rows, sorted.
/// (The proposed-rules table has an Export CSV of its own, above it.)
fn exported_rows(stack: &Stack, file: &Path) -> Vec<String> {
    // The file holds the rows read so far, so every one of them is read first.
    every_row_read(stack);
    assert!(
        stack.mark_findings_export("export-findings-csv"),
        "the findings table has an Export CSV"
    );
    let before = stack.platform_calls().len();
    stack.script_platform(&json!({ "saves": [file] }));
    stack.click("[data-test='export-findings-csv']", "Export CSV");
    let save = stack.wait_for_platform_call("the save dialog to be asked", before, "save_file");
    assert_eq!(save["outcome"], "Saved", "{save}");
    let text = std::fs::read_to_string(file)
        .unwrap_or_else(|e| panic!("the export saved nothing at {}: {e}", file.display()));
    let mut rows: Vec<String> = text.lines().skip(1).map(str::to_string).collect();
    rows.sort();
    rows
}

/// The project's saved inspections, as the server lists them.
fn saved_inspections(stack: &Stack) -> Vec<Value> {
    get_json(&format!("{}/api/inspections", stack.server))["inspections"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

// ── What is on disk ───────────────────────────────────────────────────────────────────────

/// The one run folder under the state folder.
fn the_run_dir(state: &Path) -> PathBuf {
    let runs = state.join("camerata/runs");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&runs)
        .unwrap_or_else(|e| panic!("no runs folder at {}: {e}", runs.display()))
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    assert_eq!(dirs.len(), 1, "one saved run: {dirs:?}");
    dirs.remove(0)
}

/// How many finder pieces are stored: the lines of the finder's checkpoint, one per piece.
fn stored_pieces(state: &Path) -> usize {
    let checkpoints = the_run_dir(state).join("checkpoints");
    let Ok(read) = std::fs::read_dir(&checkpoints) else {
        return 0;
    };
    read.flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.starts_with("finder_") && name.ends_with(".jsonl")
        })
        .map(|e| {
            std::fs::read_to_string(e.path())
                .unwrap_or_default()
                .lines()
                .filter(|l| !l.trim().is_empty())
                .count()
        })
        .sum()
}

fn run_record(state: &Path) -> Value {
    let path = the_run_dir(state).join("run.json");
    serde_json::from_str(&std::fs::read_to_string(&path).expect("the run record"))
        .expect("the run record is JSON")
}

fn unix_ms() -> u64 {
    let since = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("a clock");
    u64::try_from(since.as_millis()).expect("a time in range")
}

/// What a SIGKILL leaves, and what a destructor would have tidied: the run still says it is
/// running, its lock file still names the process that is gone (nobody holds it), its open segment
/// ends at the last save, long before the kill, and no scan mirror of client source is left.
fn assert_what_a_crash_leaves(state: &Path, killed_at_ms: u64) {
    let dir = the_run_dir(state);
    let record = run_record(state);
    assert_eq!(
        record["status"], "running",
        "a killed run still says it is running; a closing run would have said otherwise: {record}"
    );
    let lock = std::fs::read_to_string(dir.join("lock.json")).expect("the lock file is kept");
    assert!(
        lock.contains("\"pid\""),
        "the lock file still names its holder: {lock:?}"
    );
    assert_eq!(
        liveness_of(&dir),
        Liveness::Stale,
        "a lock whose holder is gone reads as stale"
    );
    let segment = record["segments"]
        .as_array()
        .and_then(|s| s.last())
        .cloned()
        .expect("the run has a segment");
    let ended = segment["finished_unix_ms"].as_u64().expect("a segment end");
    // The run saves its segment's end as it goes and closes it only when it ends. The test waited
    // 3 s after the last piece and before the kill, so a segment closed by the kill's own cleanup
    // would end at the kill, while one left by a real crash ends at the last save, seconds
    // earlier. 2 s is the margin under that wait.
    assert!(
        ended + 2_000 <= killed_at_ms,
        "the open segment ends at the last save ({ended}), not at the kill ({killed_at_ms}): \
         {segment}"
    );
    assert_no_mirror_left(state);
}

/// What a closed app leaves after a Stop: the run says it did not finish, the lock is let go and
/// the segment is closed. (A crash leaves the opposite of each.)
fn assert_what_a_stop_leaves(state: &Path) {
    let dir = the_run_dir(state);
    let record = run_record(state);
    assert_ne!(
        record["status"], "running",
        "a stopped run is no longer running: {record}"
    );
    assert_eq!(liveness_of(&dir), Liveness::None, "the lock was let go");
    assert_no_mirror_left(state);
}

/// No copy of client source is left under the state folder's scan mirrors. (The cut lands in the
/// finder, after the deterministic tools: a mirror only exists while those run.)
fn assert_no_mirror_left(state: &Path) {
    let mirrors = state.join("camerata/scan-mirrors");
    let left: Vec<String> = std::fs::read_dir(&mirrors)
        .map(|r| {
            r.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with("scan-"))
                .collect()
        })
        .unwrap_or_default();
    assert!(left.is_empty(), "a scan mirror was left behind: {left:?}");
}

// ── The uninterrupted run, and the comparison ─────────────────────────────────────────────

/// What a whole inspection of the seed, with nothing cut short, shows and sends.
struct Whole {
    screen: OnScreen,
    rows: Vec<String>,
    /// How many finder pieces a whole run sends.
    pieces: usize,
    /// The saved inspection's end state.
    status: String,
    /// What the listing says of the finished run: the parts that remain and why it is not
    /// resumable. A resumed run must end the same.
    remaining_parts: u64,
    reasons: Value,
}

/// The uninterrupted inspection of the seed, run once for the tests of this binary.
fn whole() -> &'static Whole {
    static WHOLE: OnceLock<Whole> = OnceLock::new();
    WHOLE.get_or_init(|| {
        let stack = Stack::open_app_process(SEVERAL_PIECES);
        stack.open_project("Acme Portal", &INSPECTION);
        up_to_start(&stack);
        stack.press_start();
        wait_for_results(&stack);
        let screen = settled_on_screen(&stack);
        assert!(
            screen.findings > 0 && screen.queue_rows > 0,
            "the seed's inspection finds something, or the comparison proves nothing: {screen:?}"
        );
        let rows = exported_rows(&stack, &stack.data.path().join("whole.csv"));
        assert!(!rows.is_empty(), "the export holds the findings");
        let listed = saved_inspections(&stack);
        assert_eq!(listed.len(), 1, "one saved inspection: {listed:?}");
        let pieces = stack.app_process().piece_runs();
        assert!(
            pieces > PIECES_BEFORE_THE_CUT + 1,
            "the seed is cut into more pieces than the cut lets through ({pieces}), or the \
             resume has nothing left to send and the comparison proves nothing"
        );
        stack.assert_no_model_calls();
        Whole {
            screen,
            rows,
            pieces,
            status: listed[0]["status"].as_str().unwrap_or_default().to_string(),
            remaining_parts: listed[0]["remaining_parts"].as_u64().expect("a count"),
            reasons: listed[0]["reasons"].clone(),
        }
    })
}

// ── The flow ──────────────────────────────────────────────────────────────────────────────

/// Cut the first run short as `cut` says, open the app again, finish the inspection from the
/// offer and check it against the uninterrupted run. With `propose_fails_once`, the Propose rules
/// the resume makes fails once first (the screen must say why and offer Retry).
fn cut_short_then_finish(cut: Cut, propose_fails_once: bool) {
    let whole = whole();
    let first = Stack::open_app_process(SEVERAL_PIECES);
    first.open_project("Acme Portal", &INSPECTION);
    up_to_start(&first);
    // The finder starts the first pieces and holds the rest, so those are stored and the run is
    // still working.
    first.app_process().hold_after(PIECES_BEFORE_THE_CUT);
    first.press_start();
    first.wait_for(
        "the running inspection",
        "!!document.querySelector('.det-tool') && !!document.querySelector('.det-progress-count')",
    );
    let state = first.data.path().join("state");
    let started = Instant::now();
    while first.app_process().piece_runs() < PIECES_BEFORE_THE_CUT
        || stored_pieces(&state) < PIECES_BEFORE_THE_CUT
    {
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "{PIECES_BEFORE_THE_CUT} pieces were not stored: {} sent, {} stored",
            first.app_process().piece_runs(),
            stored_pieces(&state)
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    let ended = match cut {
        Cut::Crash => {
            // The run goes on for a while with nothing to save, so the open segment's end (the
            // last save) is far enough behind the kill to be told from it.
            std::thread::sleep(Duration::from_secs(3));
            let at = unix_ms();
            let ended = first.crash();
            assert_what_a_crash_leaves(&state, at);
            ended
        }
        Cut::Stop => {
            first.click(".audit-thinking .btn-stop", "Stop inspection");
            // The server marks the job stopped at once; the worker winds down once the held
            // pieces are let go, and only then does it let go of the run's lock. The test waits
            // for the job, lets the pieces go and then reads the screen (the in-session offer).
            let job = job_the_page_follows(&first).expect("the page followed a job");
            let started = Instant::now();
            while get_json(&format!("{}/api/onboard/audit/job/{job}", first.server))["job"]
                ["status"]
                != "cancelled"
            {
                assert!(
                    started.elapsed() < Duration::from_secs(60),
                    "the job was not marked stopped"
                );
                std::thread::sleep(Duration::from_millis(200));
            }
            first.app_process().open_gate();
            // The same session offers Run what remains, with no restart: the worker is still
            // winding down and holds the run's lock when the job is marked stopped, so the list
            // read at that moment lists the run as live; the screen reads it again until it does
            // not, and the offer is drawn once.
            first.wait_for(
                "the offer to Run what remains in the same session after the Stop",
                "T.has('.scan-run-what-remains', 'Run what remains')",
            );
            assert!(
                first.js_bool("T.count('.scan-run-what-remains') === 1"),
                "one Run what remains on screen after the Stop"
            );
            let the_run = the_run_dir(&state);
            let started = Instant::now();
            while liveness_of(&the_run) != Liveness::None {
                assert!(
                    started.elapsed() < Duration::from_secs(120),
                    "the stopped run still holds its lock"
                );
                std::thread::sleep(Duration::from_millis(200));
            }
            let ended = first.close();
            assert_what_a_stop_leaves(&state);
            ended
        }
    };
    let stored = stored_pieces(&state);
    match cut {
        Cut::Crash => assert_eq!(
            stored, PIECES_BEFORE_THE_CUT,
            "the pieces that finished before the kill are stored, and no other"
        ),
        Cut::Stop => assert!(
            stored >= PIECES_BEFORE_THE_CUT,
            "the pieces that finished before the Stop are stored ({stored})"
        ),
    }
    assert!(
        stored < whole.pieces,
        "the cut leaves pieces to run ({stored} of {} stored)",
        whole.pieces
    );

    // The app is opened again over what the end left.
    let stack = ended.reopen();
    let listed = saved_inspections(&stack);
    assert_eq!(listed.len(), 1, "one saved inspection: {listed:?}");
    assert!(
        listed[0]["resumable_here"] == true
            && listed[0]["remaining_parts"].as_u64().unwrap_or(0) > 0
            && listed[0]["status"] != "complete",
        "the server lists the inspection as one to finish: {listed:?}"
    );
    assert_eq!(
        stored_pieces(&state),
        stored,
        "opening the app again changed no stored piece"
    );

    // Back where you were: the Projects home, the project, its saved draft.
    stack.click_in(".pg-card", "Acme Portal", "[data-test='open-project']");
    stack.wait_text(".rule-modal-head", "This project has an inspection");
    stack.click(
        "[data-test='continue-onboarding']",
        "Continue where you left off",
    );
    stack.wait_for_screen(&INSPECTION);
    stack.wait_text(".onboard-repo-chip-name", "acme/portal");

    // The offer is on screen, with the restored draft open: visible, not only in the page.
    stack.wait_for(
        "the offer to Run what remains",
        "T.has('.scan-run-what-remains', 'Run what remains')",
    );
    assert!(
        stack.js_bool(
            "(() => { const b = [...document.querySelectorAll('.scan-run-what-remains')]\
             .find(e => e.textContent.includes('Run what remains')); \
             if (!b) return false; const r = b.getBoundingClientRect(); \
             return r.width > 0 && r.height > 0 && b.offsetParent !== null; })()"
        ),
        "Run what remains is on screen, not hidden"
    );
    // One offer, not two: the screen holds no result of its own, so no second button is drawn.
    assert!(
        stack.js_bool("T.count('.scan-run-what-remains') === 1"),
        "one Run what remains on screen"
    );
    wait_until_still(&stack, ".scan-run-what-remains");
    stack.click(".scan-run-what-remains", "Run what remains");
    stack.wait_for(
        "the plan's Start",
        "!!document.querySelector('.scan-resume-confirm')",
    );
    if propose_fails_once {
        // The rules the results are drawn over are proposed again on the way back in, and that
        // request fails once: the operator must be told why and offered Retry (A4 on the resume
        // path), and Retry must bring the results. The finder's pieces are held, so the job is
        // still running when the notice shows.
        stack.app_process().hold_after(0);
        stack.app_process().fail_next_propose(503);
    }
    stack.click(".scan-resume-confirm", "");
    if propose_fails_once {
        stack.wait_text(
            ".propose-failure .propose-failure-text",
            "could not be reached",
        );
        assert_eq!(
            stack
                .js_string("document.querySelector('.propose-failure').getAttribute('data-cause')"),
            "network"
        );
        // While the job runs the inspection settings are locked. Once it has ended, with the
        // notice still up and Retry not pressed, the screen lets go of it: they are free again.
        let locked: usize = stack
            .js_string(&format!("String({LOCKED_SETTINGS})"))
            .parse()
            .unwrap();
        assert!(locked > 0, "the settings are locked while the job runs");
        stack.app_process().open_gate();
        wait_for_the_job_to_end(&stack);
        stack.wait_for(
            "the screen to let go of the finished job (the settings unlock)",
            &format!("{LOCKED_SETTINGS} < {locked}"),
        );
        assert!(
            stack.js_bool("T.count('.propose-failure') === 1"),
            "the notice is still up: nothing pressed Retry"
        );
        stack.click(".propose-failure .propose-retry", "Retry");
        stack.wait_for(
            "the notice to go once the rules are proposed",
            "T.count('.propose-failure') === 0",
        );
    }
    wait_for_results(&stack);

    // The finished inspection is the uninterrupted one: the same screen, one saved inspection in
    // the same end state, the same exported rows.
    assert_eq!(
        settled_on_screen(&stack),
        whole.screen,
        "the resumed inspection shows what an uninterrupted one does"
    );
    let listed = saved_inspections(&stack);
    assert_eq!(listed.len(), 1, "still one saved inspection: {listed:?}");
    assert_eq!(
        listed[0]["status"].as_str().unwrap_or_default(),
        whole.status,
        "the same end state as an uninterrupted run: {listed:?}"
    );
    assert_eq!(
        listed[0]["remaining_parts"].as_u64(),
        Some(whole.remaining_parts),
        "the same parts remain as after an uninterrupted run: {listed:?}"
    );
    assert_eq!(
        listed[0]["reasons"], whole.reasons,
        "the same reasons as after an uninterrupted run: {listed:?}"
    );
    assert_eq!(
        exported_rows(&stack, &stack.data.path().join("resumed.csv")),
        whole.rows,
        "the export holds the same rows as an uninterrupted run's: none lost, none doubled"
    );
    // What was stored was reused: the reopened server sent the finder only the pieces that were
    // not stored, fewer than a whole run's.
    let sent = stack.app_process().piece_runs();
    assert!(
        sent < whole.pieces,
        "the resume sent {sent} pieces to the finder, a whole run sends {}: it ran everything \
         again",
        whole.pieces
    );
    assert_eq!(
        sent,
        whole.pieces - stored,
        "the resume sent exactly the pieces that were not stored"
    );
    stack.assert_no_model_calls();
}

#[test]
fn a_crash_mid_inspection_reopens_to_run_what_remains_and_finishes_with_every_finding() {
    cut_short_then_finish(Cut::Crash, false);
}

#[test]
fn a_normal_stop_reopens_to_run_what_remains_and_finishes_with_every_finding() {
    cut_short_then_finish(Cut::Stop, false);
}

#[test]
fn a_failed_propose_rules_on_the_resume_path_says_why_and_retry_finishes_the_inspection() {
    cut_short_then_finish(Cut::Crash, true);
}

/// The server process of this lane: the test binary started again by `Stack::open_app_process`,
/// which serves the app until it is killed. Run on its own it checks that harness piece: the
/// process comes up, answers, holds the finder's pieces on request and ends by SIGKILL, with no
/// destructor run.
#[test]
fn serve_the_app_as_a_process() {
    if support::app_process::serve_if_asked() {
        unreachable!("the server process serves until it is killed");
    }
    let _harness = support::serial();
    let dirs = tempfile::tempdir().expect("a temp folder");
    for dir in ["seed", "state"] {
        std::fs::create_dir_all(dirs.path().join(dir)).expect("a folder");
    }
    let logs = tempfile::tempdir().expect("a log folder");
    let server = support::app_process::ProcessServer::start(
        dirs.path(),
        logs.path(),
        support::app_process::ENTRY,
    );
    let health = get_json(&format!("http://127.0.0.1:{}/api/health", server.port));
    assert!(health.is_object() || health.is_string(), "{health}");
    assert_eq!(server.piece_runs(), 0, "no piece has run yet");
    server.hold_after(2);
    server.open_gate();
    server.sigkill();
}
