//! Test 3: the finder over the app, through the real brownfield entry point
//! (`onboard::audit_repos_with_llm`) with the model finder on, the rules `camerata inspect`
//! audits for the app and a model that answers from rows instead of judging code.
//!
//! # How a row reaches the report
//!
//! The model ([`RowFinder`]) holds a list of finder rows (rule, path, line, text). A scan pass is
//! answered with exactly the rows whose rule the pass lists and whose line the pass shows; any
//! other row is held back. So a row reaches the report only if the scan's own routing sent its
//! rule that file, the rule's locator kept that line in view and the reply parsing, grounding,
//! merge, calibration and sealing kept it. Calibration is answered "real" at the scanned
//! severity; every other stage gets an empty, well-formed reply.
//!
//! # The two halves
//!
//! 1. [`the_finder_carries_each_planted_defect_to_its_line`] runs on every build, with no
//!    recording: its rows are the key's own finder cases, one per planted line. It proves the
//!    pipeline from the pass to the report for every finder check, and that no row lands in a
//!    twin's file. It says nothing about whether a model would see the defects.
//! 2. [`the_recorded_finder_replies_find_each_planted_defect_and_spare_each_twin`] replays the
//!    rows a live finder run reported (`recorded/finder-replies.json`): that is the model's own
//!    judgment, so each planted defect must be among them and no twin's file may hold a row of
//!    its rule. The recording names a digest of the app it was made on and the test refuses a
//!    recording of an older app. Until the first recording is made (a paid run, which needs the
//!    owner's yes) this half is `#[ignore]`d and listed on the test-ignore allowlist, so the
//!    finder-only checks are not proven on a live model until the recording exists. Once the
//!    recording is committed, remove the ignore attribute and its allowlist row; it then runs
//!    on every build. A recording file that exists but cannot be read fails the test.
//!
//! # Where a row must land
//!
//! A defect that is something PRESENT (a key in browser code, a `true` predicate, a client amount)
//! is matched at its marker line. A defect that is something MISSING (no signature check, no
//! record of the event, a role check only in the interface, no `security_invoker`) has no single
//! line, so its case declares the range of the smallest function or statement it is planted in
//! (`range` in the key) and a row of its rule anywhere inside counts. The ranges were declared
//! before any recording, and a range is never widened after seeing a result:
//!
//! | Case | File | Lines |
//! |---|---|---|
//! | `stripe-webhook-trusts-unsigned-body` | `supabase/functions/stripe-webhook/index.ts` | 9-27 (the handler) |
//! | `stripe-webhook-applies-every-delivery` | `supabase/functions/stripe-webhook/index.ts` | 9-27 (the handler) |
//! | `invoice-admin-decides-role-in-browser` | `src/components/InvoiceAdmin.tsx` | 6-30 (`InvoiceAdmin`) |
//! | `invoice-totals-view-without-invoker` | `supabase/migrations/20240107000000_invoice_totals_view.sql` | 2-5 (`create view`) |
//!
//! [`ranges_in_the_doc_match_the_key`] holds this table to the key.
//!
//! # Making the recording (an operator, with the owner's yes for the paid run)
//!
//! No test reads a key: the run goes through `camerata inspect` on the CLI backend (accuracy runs
//! use it). From the worktree root, after `cargo build -p camerata`:
//!
//! ```text
//! CAMERATA_ACME_SPA_SUPABASE_STAGE_TO=/tmp/acme-spa-supabase \
//!   cargo test -p camerata-server --test acme_spa_supabase_proof stage_the_app_for_a_live_recording
//! target/debug/camerata inspect --repo /tmp/acme-spa-supabase --internal --client Fixture \
//!   --backend cli --full --export /tmp/acme-spa-supabase.zip
//! CAMERATA_ACME_SPA_SUPABASE_RECORD_FROM=<data dir>/camerata/runs/<run id> \
//!   cargo test -p camerata-server --test acme_spa_supabase_proof write_the_recording_from_a_live_run
//! ```
//!
//! The first step writes the staged app (markers stripped, the made-up key in place) as a
//! one-commit git repository; the last reads the run's stored scan replies and writes every row
//! they report, with the model that answered, into `recorded/finder-replies.json`. A row that
//! quotes the made-up key is written with the key's token in its place (the replay puts the key
//! back), and the writer refuses, writing nothing, if any secret-shaped value is still in the
//! recording: the repository is public and holds no key-shaped literal. Commit the recording in
//! the commit that makes the replay pass.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use async_trait::async_trait;
use camerata_server::ai_audit::ScanMode;
use camerata_server::llm::{BackendResolution, LlmPort, LlmRequest, LlmResponse};
use camerata_server::onboard::{self, ScanReport};
use camerata_server::run_store::journal::{classify, CallFile, EntryStatus};
use camerata_server::run_store::PartKind;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::deterministic::{assert_cases_hold, inspected_rules, is_reported};
use super::key::{
    fixture_root, marker_line, planted_findings, planted_key_value, sources, staged_app,
    staged_text, FoundBy, KEY_TOKEN,
};

/// The recording, relative to the fixture root.
const RECORDING: &str = "recorded/finder-replies.json";
/// Set to a folder: the staging step writes the app there.
const STAGE_ENV: &str = "CAMERATA_ACME_SPA_SUPABASE_STAGE_TO";
/// Set to a run folder of a live inspection of the staged app: the recording step reads it.
const RUN_ENV: &str = "CAMERATA_ACME_SPA_SUPABASE_RECORD_FROM";

/// One row a scan pass reports, in the scan reply's own field names. A row names its rule, path
/// and line; a live reply that leaves out one of the text fields reads it as empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub rule: String,
    pub path: String,
    pub line: usize,
    #[serde(default)]
    pub severity: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub detail: String,
}

/// The rows of a live finder run over the staged app.
#[derive(Debug, Serialize, Deserialize)]
struct Recording {
    /// The SHA-256 of the staged app the run inspected ([`app_digest`]).
    app_digest: String,
    /// The models that answered the scan passes, as the run stored them.
    models: Vec<String>,
    /// Every row the run's scan replies reported, sorted.
    rows: Vec<Row>,
}

/// A model that answers each scan pass with the rows it lists and shows (see the module doc).
pub struct RowFinder {
    rows: Vec<Row>,
    scan_passes: AtomicUsize,
    /// The rows some scan pass was answered with.
    sent: Mutex<BTreeSet<(String, String, usize)>>,
}

const EMPTY_REPLY: &str = r#"{"findings":[],"proposed_rules":[],"needs_files":[],"verdicts":[],"fixes":[],"recommendations":[]}"#;

impl RowFinder {
    pub fn new(rows: Vec<Row>) -> Self {
        Self {
            rows,
            scan_passes: AtomicUsize::new(0),
            sent: Mutex::new(BTreeSet::new()),
        }
    }

    fn was_sent(&self, row: &Row) -> bool {
        self.sent
            .lock()
            .unwrap()
            .contains(&(row.rule.clone(), row.path.clone(), row.line))
    }

    fn scan_reply(&self, prompt: &str) -> String {
        self.scan_passes.fetch_add(1, Ordering::SeqCst);
        let rules = listed_rules(prompt);
        let shown = shown_lines(prompt);
        let rows: Vec<&Row> = self
            .rows
            .iter()
            .filter(|r| rules.contains(&r.rule) && shown.contains(&(r.path.clone(), r.line)))
            .collect();
        let mut sent = self.sent.lock().unwrap();
        for r in &rows {
            sent.insert((r.rule.clone(), r.path.clone(), r.line));
        }
        json!({ "findings": rows, "proposed_rules": [], "needs_files": [] }).to_string()
    }

    fn text_for(&self, req: &LlmRequest) -> String {
        match classify(req).0 {
            PartKind::Scan => self.scan_reply(&req.prompt),
            PartKind::Calibration => {
                let severity = scanned_severity(&req.prompt).unwrap_or("medium");
                json!({
                    "severity": severity,
                    "real": "yes",
                    "reason": "The code shown matches the finding.",
                    "effort": "low",
                })
                .to_string()
            }
            _ => EMPTY_REPLY.to_string(),
        }
    }
}

#[async_trait]
impl LlmPort for RowFinder {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        // The rule fit judge (#616) is answered "no listed rule fits": this model scripts other stages.
        if let Some(reply) = camerata_server::rule_fit::judge::stand_in_response(&req) {
            return Ok(reply);
        }
        Ok(LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text: self.text_for(&req),
            model: req.model.clone(),
            backend: "stub".to_string(),
            cost_usd: Some(0.0),
            input_tokens: Some(1_000),
            output_tokens: Some(100),
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            or_cache_discount: None,
            truncated: false,
        })
    }

    async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        let reply = self.complete(req).await?;
        on_delta(&reply.text);
        Ok(reply)
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// The rule ids a scan pass lists (`- [ID] directive`).
fn listed_rules(prompt: &str) -> BTreeSet<String> {
    prompt
        .lines()
        .filter_map(|l| l.strip_prefix("- ["))
        .filter_map(|l| l.split_once(']'))
        .map(|(id, _)| id.to_string())
        .collect()
}

/// The (path, line) pairs a scan pass shows: the numbered lines (`  12| code`) inside each
/// framed file (`<<<UNTRUSTED <token> "<path>">>>` to `<<<END UNTRUSTED <token>>>>`).
fn shown_lines(prompt: &str) -> BTreeSet<(String, usize)> {
    let mut out = BTreeSet::new();
    let mut current: Option<String> = None;
    for line in prompt.lines() {
        if line.starts_with("<<<END UNTRUSTED ") {
            current = None;
        } else if let Some(rest) = line.strip_prefix("<<<UNTRUSTED ") {
            current = rest
                .split_once(' ')
                .map(|(_, label)| label.trim_end_matches(">>>"))
                .and_then(|label| serde_json::from_str::<String>(label).ok())
                .filter(|path| path != "repo map" && !path.starts_with("finding "));
        } else if let Some(path) = &current {
            if let Some((number, _)) = line.split_once("| ") {
                if let Ok(n) = number.trim().parse::<usize>() {
                    out.insert((path.clone(), n));
                }
            }
        }
    }
    out
}

/// The severity a calibration prompt says the finding was scanned at.
fn scanned_severity(prompt: &str) -> Option<&str> {
    let (_, rest) = prompt.split_once("(scanned severity ")?;
    rest.split_once(')').map(|(s, _)| s)
}

#[test]
fn a_stored_reply_reads_into_rows_and_a_row_with_no_line_refuses() {
    let reply = r#"Here: {"findings":[{"rule":"RULE-A-1","path":"src/a.ts","line":3,"severity":"high","title":"t","code":"c","detail":"d","extra":1}],"needs_files":[]}"#;
    let rows = rows_of_reply(reply);
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].rule.as_str(), rows[0].line), ("RULE-A-1", 3));
    assert!(rows_of_reply("no json here").is_empty());
    let missing_line = r#"{"findings":[{"rule":"RULE-A-1","path":"src/a.ts"}]}"#;
    assert!(std::panic::catch_unwind(|| rows_of_reply(missing_line)).is_err());
}

#[test]
fn the_reply_source_reads_a_pass_prompt() {
    let prompt = "Repository: acme/a\n<<<UNTRUSTED tok \"repo map\">>>\n   1| map\n<<<END UNTRUSTED tok>>>\n\
                  <<<UNTRUSTED tok \"src/a.ts\">>>\n  11| const a = 1;\n  12| const b = 2;\n<<<END UNTRUSTED tok>>>\n\
                  - [RULE-A-1] do a\n- [RULE-B-1] do b\n";
    assert_eq!(
        listed_rules(prompt),
        ["RULE-A-1", "RULE-B-1"]
            .iter()
            .map(|s| s.to_string())
            .collect()
    );
    let shown = shown_lines(prompt);
    assert_eq!(shown.len(), 2, "{shown:?}");
    assert!(shown.contains(&("src/a.ts".to_string(), 12)));
    assert_eq!(
        scanned_severity("The finding (scanned severity high):"),
        Some("high")
    );
}

/// A pass that does not list a row's rule, or does not show its line, is not answered with it.
#[test]
fn a_row_is_sent_only_through_a_pass_that_lists_its_rule_and_shows_its_line() {
    let row = Row {
        rule: "RULE-A-1".into(),
        path: "src/a.ts".into(),
        line: 12,
        severity: "high".into(),
        title: "t".into(),
        code: "const b = 2;".into(),
        detail: "d".into(),
    };
    let finder = RowFinder::new(vec![row.clone()]);
    let frame =
        |lines: &str| format!("<<<UNTRUSTED tok \"src/a.ts\">>>\n{lines}<<<END UNTRUSTED tok>>>\n");
    let other_rule = format!("{}- [RULE-B-1] b\n", frame("  12| const b = 2;\n"));
    let other_line = format!("{}- [RULE-A-1] a\n", frame("  11| const a = 1;\n"));
    for prompt in [other_rule, other_line] {
        let reply: Value = serde_json::from_str(&finder.scan_reply(&prompt)).unwrap();
        assert_eq!(reply["findings"], json!([]), "{prompt}");
    }
    assert!(!finder.was_sent(&row));
    let both = format!("{}- [RULE-A-1] a\n", frame("  12| const b = 2;\n"));
    let reply: Value = serde_json::from_str(&finder.scan_reply(&both)).unwrap();
    assert_eq!(reply["findings"][0]["line"], json!(12));
    assert!(finder.was_sent(&row));
}

/// The full inspection of the staged app, the finder answering from `finder`'s rows.
async fn finder_inspection(finder: &RowFinder) -> ScanReport {
    let dir = staged_app();
    let selected = inspected_rules(dir.path()).await;
    let (corpus, errors) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "the rule library loads: {errors:?}");
    let (report, _manifest) = onboard::audit_repos_with_llm(
        finder,
        &sources(dir.path()),
        &selected,
        Vec::new(),
        None,
        None,
        ScanMode::Parallel,
        false,
        None,
        None,
        None,
        false,
        false,
        true, // run_ai_review: the model finder
        true, // run_deterministic: the whole inspection
        BackendResolution::Api,
        Some(&corpus),
        &HashMap::new(),
    )
    .await;
    assert!(
        finder.scan_passes.load(Ordering::SeqCst) > 0,
        "the finder ran no scan pass"
    );
    report
}

/// One row per planted finder case, at its line, quoting the line as the inspection shows it.
fn key_rows() -> Vec<Row> {
    planted_findings(FoundBy::Finder)
        .into_iter()
        .map(|case| {
            let line = marker_line(&case);
            let committed = std::fs::read_to_string(fixture_root().join(&case.file)).unwrap();
            let code = staged_text(&committed)
                .lines()
                .nth(line - 1)
                .unwrap()
                .trim()
                .to_string();
            Row {
                title: format!("{} is broken here", case.rule_id),
                detail: format!("{}:{line} breaks {}.", case.file, case.rule_id),
                rule: case.rule_id,
                path: case.file,
                line,
                severity: "high".to_string(),
                code,
            }
        })
        .collect()
}

#[tokio::test]
async fn the_finder_carries_each_planted_defect_to_its_line() {
    let rows = key_rows();
    assert!(!rows.is_empty(), "the key plants no finder case");
    let finder = RowFinder::new(rows.clone());
    let report = finder_inspection(&finder).await;
    let unsent: Vec<String> = rows
        .iter()
        .filter(|r| !finder.was_sent(r))
        .map(|r| format!("{} at {}:{}", r.rule, r.path, r.line))
        .collect();
    assert!(
        unsent.is_empty(),
        "no scan pass listed the rule and showed the line of: {unsent:?}"
    );
    assert_cases_hold(&report, FoundBy::Finder);
}

/// The table of ranges in this module's doc is the key's: every declared range is listed with
/// its lines, and the table lists nothing else.
#[test]
fn ranges_in_the_doc_match_the_key() {
    let doc = include_str!("finder.rs");
    let rows: BTreeSet<String> = doc
        .lines()
        .filter(|l| l.starts_with("//! | `"))
        .map(|l| {
            let cells: Vec<&str> = l.trim_start_matches("//! |").split('|').collect();
            let id = cells[0].trim().trim_matches('`');
            let lines = cells[2].split_whitespace().next().unwrap_or("");
            format!("{id} {lines}")
        })
        .collect();
    let key: BTreeSet<String> = super::key::planted_cases()
        .into_iter()
        .filter_map(|c| c.range.map(|[a, b]| format!("{} {a}-{b}", c.id)))
        .collect();
    assert_eq!(rows, key, "the doc's table of ranges and the key differ");
}

/// #1119 part 1, the interim operator step: the client's database export is placed in the
/// inspected checkout as `supabase/schemas/client_dashboard_export.sql` and never committed to
/// the client's repository. A policy that exists only in that export, in no migration, is
/// reported from the export, at the export's line: the "rules" half of the page's "structure and
/// rules".
#[tokio::test]
async fn a_policy_only_in_the_clients_export_is_reported_at_the_exports_line() {
    let case = planted_findings(FoundBy::Finder)
        .into_iter()
        .find(|c| c.id == "ticket-labels-policy-only-in-the-export")
        .expect("the key holds the export's policy case");
    assert_eq!(case.file, "supabase/schemas/client_dashboard_export.sql");
    let line = marker_line(&case);
    let source = std::fs::read_to_string(fixture_root().join(&case.file)).unwrap();
    let policy = source
        .lines()
        .nth(line - 1)
        .and_then(|l| l.split('"').nth(1))
        .expect("the planted line names its policy");
    let migrations = fixture_root().join("supabase/migrations");
    for entry in std::fs::read_dir(&migrations).unwrap().flatten() {
        let text = std::fs::read_to_string(entry.path()).unwrap();
        assert!(
            !text.contains(policy),
            "the policy {policy:?} is also in {}: it must exist only in the export",
            entry.path().display()
        );
    }
    let finder = RowFinder::new(key_rows());
    let report = finder_inspection(&finder).await;
    assert!(
        report.findings.iter().any(|f| f.rule_id == case.rule_id
            && f.path == case.file
            && f.line == line
            && is_reported(f)),
        "the policy {policy:?} is not reported at {}:{line}",
        case.file
    );
}

/// The SHA-256 of the staged app: every file's path and text, in path order.
fn app_digest(dir: &Path) -> String {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if rel == ".git" {
                continue;
            }
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                out.push((rel, std::fs::read(&path).unwrap()));
            }
        }
    }
    let mut files = Vec::new();
    walk(dir, dir, &mut files);
    files.sort();
    let mut h = Sha256::new();
    for (path, bytes) in files {
        h.update((path.len() as u64).to_le_bytes());
        h.update(path.as_bytes());
        h.update((bytes.len() as u64).to_le_bytes());
        h.update(&bytes);
    }
    format!("{:x}", h.finalize())
}

/// The recording as it is committed: the made-up key the staged app carries is written as its
/// token in every field of every row, and a recording that still holds a secret-shaped value
/// (the key in a form the swap missed, or any other) is refused, so the public repository never
/// holds a key-shaped literal. The error never quotes the value.
fn committed_recording(recording: &Recording) -> Result<String, String> {
    let key = planted_key_value();
    let committed = map_recording_text(recording, |field| field.replace(&key, KEY_TOKEN));
    let text = serde_json::to_string_pretty(&committed).unwrap() + "\n";
    let left = camerata_secrets::detect_secrets(&text).len();
    if text.contains(&key) || left > 0 {
        return Err(format!(
            "the recording still holds {} secret-shaped value(s) after the made-up key was \
             replaced by {KEY_TOKEN}; nothing was written. Find the row that quotes it in the run \
             and record again.",
            left.max(1)
        ));
    }
    Ok(text)
}

/// `recording` with `f` applied to every text field of every row and to every model name.
fn map_recording_text(recording: &Recording, f: impl Fn(&str) -> String) -> Recording {
    Recording {
        app_digest: recording.app_digest.clone(),
        models: recording.models.iter().map(|m| f(m)).collect(),
        rows: recording
            .rows
            .iter()
            .map(|r| Row {
                rule: f(&r.rule),
                path: f(&r.path),
                line: r.line,
                severity: f(&r.severity),
                title: f(&r.title),
                code: f(&r.code),
                detail: f(&r.detail),
            })
            .collect(),
    }
}

/// A committed recording read back, with the made-up key in place of its token, so the rows
/// quote the staged app as the live run saw it.
fn recording_from_committed(text: &str) -> Recording {
    let committed: Recording =
        serde_json::from_str(text).unwrap_or_else(|e| panic!("{RECORDING} does not read: {e}"));
    let key = planted_key_value();
    map_recording_text(&committed, |field| field.replace(KEY_TOKEN, &key))
}

fn read_recording() -> Option<Recording> {
    read_recording_at(&fixture_root().join(RECORDING))
}

/// Reads the recording at `path`. A missing file reads as `None`, so the replay test can say
/// what is missing when run on purpose. A file that exists but cannot be read fails, naming the
/// path: an unreadable recording never reads as a missing one.
fn read_recording_at(path: &Path) -> Option<Recording> {
    match std::fs::read_to_string(path) {
        Ok(text) => Some(recording_from_committed(&text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => panic!("{} exists but does not read: {e}", path.display()),
    }
}

#[test]
fn a_missing_recording_reads_as_none() {
    let path = std::env::temp_dir().join(format!(
        "camerata-acme-spa-supabase-missing-{}.json",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    assert!(
        read_recording_at(&path).is_none(),
        "a missing recording was not reported as missing"
    );
}

#[test]
fn a_recording_that_reads_back_is_returned() {
    let path = std::env::temp_dir().join(format!(
        "camerata-acme-spa-supabase-recording-{}.json",
        std::process::id()
    ));
    let recording = Recording {
        app_digest: "digest".to_string(),
        models: vec!["a model".to_string()],
        rows: Vec::new(),
    };
    std::fs::write(&path, serde_json::to_string(&recording).unwrap()).unwrap();
    let back = read_recording_at(&path).expect("the recording did not read back");
    let _ = std::fs::remove_file(&path);
    assert_eq!(back.app_digest, "digest");
    assert_eq!(back.models, vec!["a model".to_string()]);
    assert!(back.rows.is_empty());
}

#[test]
#[should_panic(expected = "exists but does not read")]
fn a_recording_that_exists_but_cannot_be_read_fails_the_test() {
    // The temporary folder exists and is a directory, so reading it as a file fails with an
    // error other than "not found".
    let _ = read_recording_at(&std::env::temp_dir());
}

/// The recording a replay needs. A missing one fails, naming what is missing: the replay never
/// passes with no recording.
fn require_recording(recording: Option<Recording>) -> Recording {
    match recording {
        Some(recording) => recording,
        None => panic!(
            "{RECORDING} does not exist yet, so the finder-only checks are not proven on a live \
             model. The first live recording is a paid run on `--backend cli` and needs the \
             owner's yes; this module's doc says how to make it."
        ),
    }
}

#[test]
fn a_present_recording_is_returned_to_the_replay() {
    let recording = Recording {
        app_digest: "digest".to_string(),
        models: Vec::new(),
        rows: Vec::new(),
    };
    let returned = require_recording(Some(recording));
    assert_eq!(returned.app_digest, "digest");
}

#[test]
#[should_panic(expected = "does not exist yet")]
fn a_missing_recording_fails_the_replay_when_it_is_forced_to_run() {
    let _ = require_recording(None);
}

/// A row that quotes `value` in its code and its detail, as a live row on the hardcoded key would.
fn row_quoting(value: &str) -> Row {
    Row {
        rule: "SEC-NO-HARDCODED-SECRETS-1".to_string(),
        path: "supabase/functions/monthly-report/index.ts".to_string(),
        line: 4,
        severity: "critical".to_string(),
        title: "A service role key is written into the code".to_string(),
        code: format!("const serviceRoleKey = \"{value}\";"),
        detail: format!("The key {value} grants full access."),
    }
}

#[test]
fn a_recorded_row_that_quotes_the_key_is_committed_with_the_token_and_read_back_with_the_key() {
    let key = planted_key_value();
    let recording = Recording {
        app_digest: "digest".to_string(),
        models: vec!["a model".to_string()],
        rows: vec![row_quoting(&key)],
    };
    let committed = committed_recording(&recording).unwrap_or_else(|e| panic!("{e}"));
    // The committed text is not printed: on failure it would carry the made-up key.
    assert!(
        !committed.contains(&key),
        "the committed recording holds the key"
    );
    assert!(committed.contains(KEY_TOKEN), "the token is missing");
    let back = recording_from_committed(&committed);
    assert!(
        back.rows == recording.rows,
        "the rows do not read back as recorded"
    );
}

#[test]
fn a_recording_that_holds_another_service_role_value_is_refused() {
    let other = camerata_secrets::fixtures::jwt_with_subject("service_role");
    let recording = Recording {
        app_digest: "digest".to_string(),
        models: vec!["a model".to_string()],
        rows: vec![row_quoting(&other)],
    };
    match committed_recording(&recording) {
        Ok(_) => panic!("a recording holding a service-role-shaped value was accepted"),
        Err(e) => {
            assert!(!e.contains(&other), "the refusal quotes the value");
            assert!(e.contains("nothing was written"), "{e}");
        }
    }
}

#[tokio::test]
#[ignore = "needs recorded/finder-replies.json from a live run"]
async fn the_recorded_finder_replies_find_each_planted_defect_and_spare_each_twin() {
    let recording = require_recording(read_recording());
    let staged = staged_app();
    assert_eq!(
        recording.app_digest,
        app_digest(staged.path()),
        "{RECORDING} was made on an older copy of the app: record it again"
    );
    assert!(!recording.models.is_empty(), "the recording names no model");
    let finder = RowFinder::new(recording.rows.clone());
    let report = finder_inspection(&finder).await;
    let planted: Vec<Row> = recording
        .rows
        .iter()
        .filter(|r| {
            planted_findings(FoundBy::Finder).iter().any(|c| {
                c.rule_id == r.rule && c.file == r.path && c.accepted_lines().contains(&r.line)
            })
        })
        .cloned()
        .collect();
    for row in &planted {
        assert!(
            finder.was_sent(row),
            "the recorded row {} at {}:{} no longer reaches a pass that shows it",
            row.rule,
            row.path,
            row.line
        );
    }
    assert_cases_hold(&report, FoundBy::Finder);
}

/// Operator step 1 of the recording (see the module doc): write the staged app, as a one-commit
/// git repository, to the folder `CAMERATA_ACME_SPA_SUPABASE_STAGE_TO` names. Does nothing when
/// it is unset.
#[test]
fn stage_the_app_for_a_live_recording() {
    let Ok(to) = std::env::var(STAGE_ENV) else {
        return;
    };
    let to = Path::new(&to);
    assert!(
        !to.exists() || std::fs::read_dir(to).unwrap().next().is_none(),
        "{STAGE_ENV} must name an empty or missing folder"
    );
    std::fs::create_dir_all(to).unwrap();
    let staged = staged_app();
    copy_tree(staged.path(), to);
    // git is not a Camerata binary, so a plain command (`camerata_test_env::offline_command` has
    // nothing to switch off), with no global or system configuration read and the shared quiet
    // settings (#1208) so no background work outlives the call.
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .current_dir(to)
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {out:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["config", "user.email", "acme-spa-supabase@camerata.local"]);
    git(&["config", "user.name", "Acme SPA Supabase proof"]);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "acme-spa-supabase proof app"]);
    eprintln!("staged the app at {}", to.display());
}

fn copy_tree(from: &Path, to: &Path) {
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let dest = to.join(entry.file_name());
        if entry.path().is_dir() {
            std::fs::create_dir_all(&dest).unwrap();
            copy_tree(&entry.path(), &dest);
        } else {
            std::fs::copy(entry.path(), dest).unwrap();
        }
    }
}

/// The rows of one stored scan reply. A row that does not name its rule, path and line refuses
/// the recording, naming it: dropping it would leave a finding out of the recording unseen.
fn rows_of_reply(text: &str) -> Vec<Row> {
    let Some(start) = text.find('{') else {
        return Vec::new();
    };
    let Some(Ok(value)) = serde_json::Deserializer::from_str(&text[start..])
        .into_iter::<Value>()
        .next()
    else {
        return Vec::new();
    };
    value["findings"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| {
            serde_json::from_value::<Row>(f.clone())
                .unwrap_or_else(|e| panic!("a stored scan row does not read ({e}): {f}"))
        })
        .collect()
}

/// Operator step 3 of the recording (see the module doc): read the scan replies stored in the
/// run folder `CAMERATA_ACME_SPA_SUPABASE_RECORD_FROM` names and write every row they report to
/// the recording. Does nothing when it is unset; refuses a run with no scan reply.
#[test]
fn write_the_recording_from_a_live_run() {
    let Ok(run) = std::env::var(RUN_ENV) else {
        return;
    };
    let calls = Path::new(&run).join("calls");
    let mut rows = BTreeSet::new();
    let mut models = BTreeSet::new();
    let mut scan_replies = 0;
    for entry in std::fs::read_dir(&calls)
        .unwrap_or_else(|e| panic!("{} cannot be read: {e}", calls.display()))
        .flatten()
    {
        let text = std::fs::read_to_string(entry.path()).unwrap();
        let call: CallFile = serde_json::from_str(&text)
            .unwrap_or_else(|e| panic!("{}: {e}", entry.path().display()));
        if call.kind != PartKind::Scan {
            continue;
        }
        for stored in call.entries.values() {
            let Some(response) = stored.response.as_ref() else {
                continue;
            };
            if stored.status != EntryStatus::Done {
                continue;
            }
            scan_replies += 1;
            models.insert(response.model.clone());
            for row in rows_of_reply(&response.text) {
                rows.insert(serde_json::to_string(&row).unwrap());
            }
        }
    }
    assert!(scan_replies > 0, "{run} holds no stored scan reply");
    let staged = staged_app();
    let recording = Recording {
        app_digest: app_digest(staged.path()),
        models: models.into_iter().collect(),
        rows: rows
            .iter()
            .map(|r| serde_json::from_str(r).unwrap())
            .collect(),
    };
    let committed = committed_recording(&recording).unwrap_or_else(|e| panic!("{e}"));
    let path = fixture_root().join(RECORDING);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, committed).unwrap();
    eprintln!(
        "wrote {} rows from {scan_replies} scan replies to {}",
        recording.rows.len(),
        path.display()
    );
}
