#![allow(clippy::unwrap_used)]
//! Run to completion, builder B: a run is saved part by part and a resume runs only what remains.
//! Zach, 2026-10-28: "if a true failure happens (the AI service is down), he must be able to
//! re-trigger only that portion later", and "any interruption should cost minutes, never the
//! run".
//!
//! Over the fixture repo with a SCRIPTED model (no network, no spend). The model's answer to a
//! request depends only on the request, so a run that is interrupted by a failure and then
//! resumed must give the very export an uninterrupted run gives (the key test of item 3).

mod workbook_cells;

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use async_trait::async_trait;
use camerata::inspect_cmd::{
    resume_inspect, run_inspect_pipeline_with, InspectArgs, InspectError, InspectOutcome, Seams,
    EXIT_INCOMPLETE_RUN, EXIT_RELEASE_BLOCKED,
};
use camerata_server::llm::{LlmPort, LlmRequest, LlmResponse, ProjectBackend};
use camerata_server::run_store::journal::classify;
use camerata_server::run_store::PartKind;

/// What the scripted model refuses to answer while `down` is set.
#[derive(Clone, Copy, Default)]
struct Outage {
    /// Every fix-text call fails like an unreachable provider.
    fix_stage: bool,
    /// Every group review call fails like an unreachable provider.
    group_review: bool,
    /// Every scan call whose prompt frames this file fails.
    scan_of: Option<&'static str>,
    /// Every scan call whose prompt frames this file gets an answer that holds no JSON.
    malformed_scan_of: Option<&'static str>,
    /// Every scan answer quotes a line that is in no file.
    fabricate_quotes: bool,
}

struct Scripted {
    down: Mutex<Outage>,
    calls: AtomicUsize,
    /// The kind and the requested model of every request sent, in order.
    sent: Mutex<Vec<(PartKind, String)>>,
}

impl Scripted {
    fn new(down: Outage) -> Self {
        Self {
            down: Mutex::new(down),
            calls: AtomicUsize::new(0),
            sent: Mutex::new(Vec::new()),
        }
    }
    fn set(&self, down: Outage) {
        *self.down.lock().unwrap() = down;
    }
    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
    fn sent_of(&self, kind: PartKind) -> usize {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter(|(k, _)| *k == kind)
            .count()
    }

    /// The model each request of `kind` was sent to, in order.
    fn models_of(&self, kind: PartKind) -> Vec<String> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter(|(k, _)| *k == kind)
            .map(|(_, m)| m.clone())
            .collect()
    }

    fn answer(&self, req: &LlmRequest) -> anyhow::Result<LlmResponse> {
        // The rule fit judge (#616) is answered "no listed rule fits", on the batch path too.
        if let Some(reply) = camerata_server::rule_fit::judge::stand_in_response(req) {
            return Ok(reply);
        }
        let (kind, _repo, files) = classify(req);
        let down = *self.down.lock().unwrap();
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.sent.lock().unwrap().push((kind, req.model.clone()));
        let unreachable = (kind == PartKind::Fix && down.fix_stage)
            || (kind == PartKind::GroupReview && down.group_review)
            || (kind == PartKind::Scan
                && down
                    .scan_of
                    .is_some_and(|f| files.iter().any(|p| p.ends_with(f))));
        if unreachable {
            return Err(anyhow::Error::new(
                camerata_server::failure::LlmCallFailure::new(
                    camerata_server::failure::FailureClass::Transport,
                    "Anthropic API HTTP 529: overloaded",
                ),
            ));
        }
        let malformed = kind == PartKind::Scan
            && down
                .malformed_scan_of
                .is_some_and(|f| files.iter().any(|p| p.ends_with(f)));
        let text = match kind {
            _ if malformed => "I could not produce a JSON answer for these files.".to_string(),
            PartKind::Scan => {
                // Each finding quotes the real first line of the file the request frames: the
                // engine checks that quoted evidence exists, so a made-up quote is held.
                let first_lines = first_lines_of_framed_files(&req.prompt);
                let findings: Vec<serde_json::Value> = files
                    .iter()
                    .map(|path| {
                        let (line, code) = first_lines
                            .get(path)
                            .cloned()
                            .unwrap_or((1, "// FIXTURE".to_string()));
                        let code = if down.fabricate_quotes {
                            "this line is in no file".to_string()
                        } else {
                            code
                        };
                        serde_json::json!({
                            "path": path, "line": line, "severity": "medium",
                            "rule": "unchecked-input",
                            "title": format!("Input is not checked in {path}"),
                            "code": code,
                            "detail": format!("{path} passes input on without checking it."),
                        })
                    })
                    .collect();
                serde_json::json!({"findings": findings, "proposed_rules": [], "needs_files": []})
                    .to_string()
            }
            PartKind::Calibration => {
                // Every site is its own call: one verdict per request.
                serde_json::json!({
                    "severity": "medium", "real": "yes", "reason": "checked", "effort": "low",
                })
                .to_string()
            }
            PartKind::Fix => {
                // A fix is addressed by the opaque id its block opens with, which is also the label
                // of the block's frame: `<<<UNTRUSTED token "finding a1b2c3">>>`.
                let ids: Vec<&str> = req
                    .prompt
                    .lines()
                    .filter(|l| l.starts_with("<<<UNTRUSTED "))
                    .filter_map(|l| l.split("\"finding ").nth(1))
                    .filter_map(|rest| rest.split('"').next())
                    .collect();
                let fixes: Vec<serde_json::Value> = ids
                    .iter()
                    .map(|id| serde_json::json!({"id": id, "fix": "Check the input before it is used."}))
                    .collect();
                serde_json::json!({ "fixes": fixes }).to_string()
            }
            PartKind::GroupReview => camerata_server::ai_audit::group_review::stand_in_reply(
                req.system.as_deref(),
                &req.prompt,
            )
            .unwrap_or_default(),
            _ => r#"{"findings":[],"proposed_rules":[],"needs_files":[],"verdicts":[],"fixes":[],"recommendations":[]}"#.to_string(),
        };
        Ok(LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text,
            model: req.model.clone(),
            // The inspection runs on the API backend, so a live answer comes back as the API
            // client labels it (#661: the run records each stage's effort from that label).
            backend: "api".to_string(),
            cost_usd: Some(0.01),
            input_tokens: Some(1_000),
            output_tokens: Some(100),
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            or_cache_discount: None,
            truncated: false,
        })
    }
}

/// The first non-blank line of each file a request frames, with its line number: the request
/// shows a file as `<<<UNTRUSTED token "path">>>`, then its lines as `   N| text`.
fn first_lines_of_framed_files(prompt: &str) -> BTreeMap<String, (usize, String)> {
    let mut out = BTreeMap::new();
    let mut current: Option<String> = None;
    for line in prompt.lines() {
        if let Some(rest) = line.strip_prefix("<<<UNTRUSTED ") {
            current = rest
                .split_once(' ')
                .map(|(_, label)| label.trim_end_matches(">>>"))
                .and_then(|label| serde_json::from_str::<String>(label).ok());
            continue;
        }
        if line.starts_with("<<<END UNTRUSTED") {
            current = None;
            continue;
        }
        let Some(path) = &current else { continue };
        if out.contains_key(path) {
            continue;
        }
        if let Some((number, text)) = line.split_once("| ") {
            if let Ok(n) = number.trim().parse::<usize>() {
                if !text.trim().is_empty() {
                    out.insert(path.clone(), (n, text.trim().to_string()));
                }
            }
        }
    }
    out
}

#[async_trait]
impl LlmPort for Scripted {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        // The rule fit judge (#616) is answered "no listed rule fits": this model scripts other stages.
        if let Some(reply) = camerata_server::rule_fit::judge::stand_in_response(&req) {
            return Ok(reply);
        }
        self.answer(&req)
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        if let Some(reply) = camerata_server::rule_fit::judge::stand_in_response(&req) {
            on_delta(&reply.text);
            return Ok(reply);
        }
        let r = self.answer(&req)?;
        on_delta(&r.text);
        Ok(r)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

fn typst_available(test: &str) -> bool {
    camerata_test_env::typst_on_path_for(test)
}

/// The fixture repo with its deliberate plants (a secret, a secret in a URL, a SQL concatenation)
/// made harmless: these tests are about resume mechanics, and a planted critical problem has no
/// reviewer decision, which the release gate rightly refuses for a client package. The files keep
/// their names and first lines.
fn stage_fixture(dest: &Path) {
    stage_fixture_planted(dest);
    for (file, text) in [
        ("src/config.rs", "pub const RETRIES: u32 = 3;\n"),
        (
            "src/client.rs",
            "pub fn base_url() -> &'static str {\n    \"https://example.com/\"\n}\n",
        ),
        (
            "src/db.rs",
            "pub fn table_name() -> &'static str {\n    \"users\"\n}\n",
        ),
    ] {
        std::fs::write(dest.join(file), text).unwrap();
    }
    let g = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .current_dir(dest)
            .args(args)
            .env("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z")
            .env("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z")
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    };
    g(&["add", "."]);
    g(&["commit", "-q", "-m", "harmless"]);
}

fn stage_fixture_planted(dest: &Path) {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../server/tests/fixtures/e2e_report_repo");
    fn copy(src: &Path, dest: &Path) {
        std::fs::create_dir_all(dest).unwrap();
        for entry in std::fs::read_dir(src).unwrap() {
            let entry = entry.unwrap();
            let to = dest.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy(&entry.path(), &to);
            } else {
                std::fs::copy(entry.path(), to).unwrap();
            }
        }
    }
    copy(&root, dest);
    let g = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .current_dir(dest)
            .args(args)
            // A fixed commit time: the commit is a function of the content alone, so every
            // staging of the fixture is the same commit (see the test below).
            .env("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z")
            .env("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z")
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    };
    g(&["init", "-q", "-b", "main"]);
    g(&["config", "user.email", "resume-e2e@camerata.local"]);
    g(&["config", "user.name", "Resume E2E"]);
    g(&["add", "."]);
    g(&["commit", "-q", "-m", "fixture"]);
}

/// The cause of the flake in the two-repo resume test: the export's spreadsheet stores each
/// distinct string once, and the provenance sheet lists every repo's commit. The fixture repos
/// were committed with the wall clock, so two repos staged in the same second got the same commit
/// (one stored string) and two staged a second apart got different ones (two stored strings);
/// which of the two the baseline pair and the resumed pair fell into was a matter of timing, and
/// the sheets then differed by one string. A fixture commit is a function of its content alone.
/// It holds the key because `elsewhere_folders` moves `TMPDIR`, where these folders are made.
#[test]
#[serial_test::serial(process_env)]
fn fixture_repos_have_the_same_commit_whenever_they_are_staged() {
    let (first, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    stage_fixture(first.path());
    std::thread::sleep(std::time::Duration::from_millis(2100));
    stage_fixture(second.path());
    let head = |dir: &Path| {
        let out = std::process::Command::new("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .current_dir(dir)
            .args(["rev-parse", "HEAD"])
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap()
    };
    assert_eq!(
        head(first.path()),
        head(second.path()),
        "the same fixture is the same commit, whenever it is staged"
    );
}

fn args(repos: &[&Path], names: &[&str], export: &Path) -> InspectArgs {
    InspectArgs {
        repo: repos[0].to_path_buf(),
        also_repos: repos[1..].iter().map(|p| p.to_path_buf()).collect(),
        repo_names: names.iter().map(|n| (*n).to_string()).collect(),
        export: export.to_path_buf(),
        backend: ProjectBackend::Api,
        batch: false,
        realtime: true,
        model: None,
        calibration_model: None,
        fix_model: None,
        clone_judge_model: None,
        group_review_model: None,
        dup_check_model: None,
        rule_fit_model: None,
        escalation_rate: None,
        escalation_floor: None,
        full: true,
        verbose: false,
        max_cost_usd: None,
        efficiency: vec![
            "warm_schedule=off".to_string(),
            "terse_output=off".to_string(),
        ],
        client: "Example Client Ltd".to_string(),
        client_engagement: true,
        run_client_tooling: false,
        consensus: false,
        finder: Default::default(),
        exclude: Vec::new(),
    }
}

fn seams<'a>(llm: &'a Scripted, sink: &'a Mutex<Vec<String>>) -> Seams<'a> {
    Seams {
        resume: None,
        llm: Some(llm),
        preflight_sink: Box::leak(Box::new(move |text: &str| {
            sink.lock().unwrap().push(text.to_string());
        })),
        tools: None,
    }
}

fn store() -> camerata_server::credentials::MemoryCredentialStore {
    instant_network_waits();
    camerata_server::credentials::MemoryCredentialStore::new()
}

/// Every wait of the run's long network wait (#582) returns at once in this file: its scripted
/// outages decide which part does not run, and a real wait would only make the test take minutes.
fn instant_network_waits() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| std::mem::forget(camerata_server::network_wait::InstantWaits::install()));
}

/// The decompressed entries of a zip by name.
fn entries(path: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut out = BTreeMap::new();
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).unwrap();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        out.insert(file.name().unwrap().to_string(), bytes);
    }
    out
}

/// The rewrite advisory written next to `ledger`, parsed.
fn advisory_beside(ledger: &Path) -> camerata_server::rewrite_advisory::RewriteAdvisory {
    let (json, md, _history) = camerata_server::rewrite_advisory::paths_next_to(ledger);
    assert!(
        md.exists(),
        "the readable note is beside the ledger: {}",
        md.display()
    );
    let doc: camerata_server::rewrite_advisory::AdvisoryDocument =
        serde_json::from_slice(&std::fs::read(&json).unwrap()).unwrap();
    doc.rewrite_advisory
}

/// No member of the zip at `path` is the advisory or names one of its deny-listed terms (the
/// workbook's own parts included).
fn assert_no_advisory_in(path: &Path) {
    use camerata_api_types::rewrite_advisory::terms_in;
    fn scan(name: &str, bytes: &[u8]) {
        assert!(terms_in(name).is_empty(), "member name {name}");
        if name.ends_with(".xlsx") {
            let mut book = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
            for i in 0..book.len() {
                let mut part = book.by_index(i).unwrap();
                let mut inner = Vec::new();
                part.read_to_end(&mut inner).unwrap();
                let found = terms_in(&String::from_utf8_lossy(&inner));
                let part_name = part.name().map(|n| n.to_string()).unwrap_or_default();
                assert!(found.is_empty(), "{name} > {part_name}: {found:?}");
            }
        } else {
            let found = terms_in(&String::from_utf8_lossy(bytes));
            assert!(found.is_empty(), "{name}: {found:?}");
        }
    }
    for (name, bytes) in entries(path) {
        scan(&name, &bytes);
    }
}

/// Keys that describe the run, not the findings: when it ran, what it cost, which attempt.
const RUN_METADATA: &[&str] = &[
    "generated_at",
    // The report version's dates (#720): version 1 is dated its inspection date, a run time.
    "version_dated",
    "report_version_dated",
    "inspection_date",
    "package_made_on",
    "sha256",
    "short_sha",
    "size_bytes",
    "bytes",
    "commit",
    "sha",
    "head",
    "branch",
    "dir",
    "scanned_at",
    "created_at",
    "started_at",
    "finished_at",
    "completed_at",
    "timestamp",
    "model_sessions",
    "actual_usage",
    "usage",
    "cost_usd",
    "cost",
    "duration_ms",
    "elapsed_ms",
    "stage_telemetry",
    "input_tokens",
    "output_tokens",
    "cache_read_input_tokens",
    "cache_creation_input_tokens",
    "calls",
];

fn strip_run_metadata(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::Object(map) => {
            map.retain(|k, _| !RUN_METADATA.contains(&k.as_str()));
            map.values_mut().for_each(strip_run_metadata);
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(strip_run_metadata),
        _ => {}
    }
}

/// What two exports must agree on: the findings, the manifest's content, the README and the
/// workbook's sheets, with the run's own metadata left out. (The PDF is compiled from the same
/// data; its bytes carry the clock, so the data is what is compared.)
fn comparable(path: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let short_commit = regex::Regex::new(r"-[0-9a-f]{7}-").unwrap();
    let named_json = regex::Regex::new(r"acme-one-[0-9a-f]{7}([.-])").unwrap();
    let xlsx_time = regex::Regex::new(r"\d{4}-\d{2}-\d{2} \d{2}:\d{2} UTC").unwrap();
    let on_main = regex::Regex::new(r"\b[0-9a-f]{7} on main").unwrap();
    let any_time =
        regex::Regex::new(r"\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}(:\d{2})?Z?( UTC)?").unwrap();
    let hash40 = regex::Regex::new(r"[0-9a-f]{40}").unwrap();
    let named_text = regex::Regex::new(r"-[0-9a-f]{7}([.-])").unwrap();
    for (name, bytes) in entries(path) {
        // The file names carry the short commit, which differs between two checkouts.
        let name = short_commit.replace(&name, "-<commit>-").into_owned();
        if name.ends_with(".pdf") {
            continue;
        }
        if name.ends_with(".json") {
            let mut v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            strip_run_metadata(&mut v);
            let text = serde_json::to_string_pretty(&v).unwrap();
            out.insert(
                name,
                named_json
                    .replace_all(&text, "acme-one-<commit>$1")
                    .into_owned(),
            );
        } else if name.ends_with(".xlsx") {
            let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
            let mut parts = BTreeMap::new();
            for i in 0..archive.len() {
                let mut file = archive.by_index(i).unwrap();
                let inner = file.name().unwrap().to_string();
                if inner.starts_with("docProps") {
                    continue;
                }
                let mut text = String::new();
                let _ = file.read_to_string(&mut text);
                let text = xlsx_time.replace_all(&text, "<time>").into_owned();
                parts.insert(
                    inner,
                    on_main.replace_all(&text, "<commit> on main").into_owned(),
                );
            }
            for (inner, text) in workbook_cells::with_texts_in_place(parts) {
                out.insert(format!("{name}!{inner}"), text);
            }
        } else {
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let text = any_time.replace_all(&text, "<time>").into_owned();
            let text = hash40.replace_all(&text, "<commit>").into_owned();
            out.insert(
                name,
                named_text.replace_all(&text, "-<commit>$1").into_owned(),
            );
        }
    }
    out
}

/// Where two texts differ, in a form that explains itself: the changed middle of each, with a
/// little of the text around it, and (for a spreadsheet's shared strings) the strings only one of
/// them holds. A text that is one long line is common here, so lines are not the unit.
fn describe_difference(resumed: &str, uninterrupted: &str) -> String {
    let (a, b) = (resumed.as_bytes(), uninterrupted.as_bytes());
    let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let window = |text: &str, bytes: &[u8]| -> String {
        let mut from = prefix.saturating_sub(60);
        while !text.is_char_boundary(from) {
            from -= 1;
        }
        let mut to = (bytes.len() - suffix + 60).min(bytes.len());
        while !text.is_char_boundary(to) {
            to += 1;
        }
        text[from..to].to_string()
    };
    let strings = |text: &str| -> std::collections::BTreeSet<String> {
        text.split("<t>")
            .skip(1)
            .filter_map(|s| s.split("</t>").next())
            .map(str::to_string)
            .collect()
    };
    let (sa, sb) = (strings(resumed), strings(uninterrupted));
    format!(
        "first difference at byte {prefix}\n  resumed:       ...{}...\n  uninterrupted: ...{}...\n  \
         strings only in the resumed run: {:?}\n  strings only in the uninterrupted run: {:?}",
        window(resumed, a),
        window(uninterrupted, b),
        sa.difference(&sb).collect::<Vec<_>>(),
        sb.difference(&sa).collect::<Vec<_>>(),
    )
}

fn assert_same_exports(resumed: &Path, uninterrupted: &Path) {
    let a = comparable(resumed);
    let b = comparable(uninterrupted);
    assert_eq!(
        a.keys().collect::<Vec<_>>(),
        b.keys().collect::<Vec<_>>(),
        "the same files in the resumed export and the uninterrupted one"
    );
    for (name, text) in &a {
        if text != &b[name] {
            let other = &b[name];
            panic!(
                "{name} differs between the resumed and the uninterrupted run; lengths {} and \
                 {}\n{}",
                text.len(),
                other.len(),
                describe_difference(text, other)
            );
        }
    }
}

struct Env {
    _state: tempfile::TempDir,
    _g1: camerata_test_env::EnvGuard,
    _g2: camerata_test_env::EnvGuard,
    /// Semgrep is not run, on every machine and in every run of a test (#637). Without this the
    /// tests read semgrep from the shared per-user tooling folder, which another process can
    /// provision while a test runs. In CI a spawned binary did (before #587 made spawned binaries
    /// offline): the uninterrupted run disclosed semgrep as not run and the resume, a few seconds
    /// later, ran it, so the two exports differed. A developer's own folder or any later process
    /// can do the same. The switch keeps the real "did not run" disclosure path, the same in every
    /// run of a test.
    _semgrep: camerata_test_env::EnvGuard,
    /// The fixture has Rust code whose withheld `cargo clippy` is one of the gaps these tests
    /// follow, so the Rust rules, off as shipped (#1787), are on.
    _rust: camerata_test_env::EnvGuard,
    /// The scripted provider fails instantly, so the outage stop's 120 s span could never pass:
    /// these tests are about resuming after a stop, not about how long it takes to trip (the
    /// span has its own tests in `run_health`).
    _span: camerata_server::run_health::OutageSpanGuard,
}

fn env() -> Env {
    let state = tempfile::tempdir().unwrap();
    let g1 = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let g2 = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    Env {
        _state: state,
        _g1: g1,
        _g2: g2,
        _semgrep: camerata_test_env::EnvGuard::set(
            camerata_server::scan_tools::DISABLE_SEMGREP_ENV_VAR,
            "1",
        ),
        _rust: camerata_test_env::EnvGuard::set("CAMERATA_FEATURE_PARKED_LANGUAGES_RUST", "true"),
        _span: camerata_server::run_health::OutageSpanGuard::set(std::time::Duration::ZERO),
    }
}

async fn run(
    llm: &Scripted,
    repos: &[&Path],
    names: &[&str],
    export: &Path,
) -> Result<InspectOutcome, InspectError> {
    let sink = Mutex::new(Vec::new());
    run_inspect_pipeline_with(
        args(repos, names, export),
        true,
        &store(),
        seams(llm, &sink),
    )
    .await
}

async fn resume(
    llm: &Scripted,
    run_id: &str,
    export: Option<PathBuf>,
) -> Result<InspectOutcome, InspectError> {
    let sink = Mutex::new(Vec::new());
    resume_inspect(run_id, &[], export, None, true, &store(), seams(llm, &sink)).await
}

fn the_run_id(err: &InspectError) -> String {
    match err {
        InspectError::IncompleteRun(run) => run.run_id.clone().expect("the run was saved"),
        other => panic!("expected a refused export, got {other}"),
    }
}

/// The model quotes lines that are in no file. The run itself completes (every stage ran), and
/// only the release is refused: exit 3, the gate names each row, and no zip is written.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_fabricated_quote_refuses_the_release_with_exit_3_and_names_the_row() {
    if !typst_available("a_fabricated_quote_refuses_the_release") {
        return;
    }
    let _env = env();
    let repo = tempfile::tempdir().unwrap();
    stage_fixture(repo.path());
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("blocked.zip");
    let model = Scripted::new(Outage {
        fabricate_quotes: true,
        ..Outage::default()
    });
    let err = run(&model, &[repo.path()], &["acme/one"], &export)
        .await
        .expect_err("a row quoting a line that does not exist is not released");
    assert_eq!(err.exit_code(), EXIT_RELEASE_BLOCKED);
    match &err {
        InspectError::ReleaseBlocked(failure) => {
            let text = failure.to_string();
            assert!(text.contains("Cargo.toml line 1"), "{text}");
            assert!(text.contains("src/lib.rs line 1"), "{text}");
            assert!(text.contains("AI-UNCHECKED-INPUT"), "{text}");
            assert!(text.contains("no reviewer decision"), "{text}");
        }
        other => panic!("expected the release to be blocked, got {other}"),
    }
    assert!(!export.exists(), "no zip is written");
    // The run itself completed: the scan, calibration and fix stages all ran.
    assert!(model.sent_of(PartKind::Scan) > 0);
    assert!(model.sent_of(PartKind::Calibration) > 0);
    assert!(model.sent_of(PartKind::Fix) > 0);
}

/// The gate is pinned on the resume path: a client resume export of a run whose fixture carries
/// planted critical problems with no reviewer decision is refused with the gate's sentence.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_client_resume_export_with_an_undecided_critical_is_refused_by_the_gate() {
    if !typst_available("a_client_resume_export_with_an_undecided_critical") {
        return;
    }
    let _env = env();
    let repo = tempfile::tempdir().unwrap();
    stage_fixture_planted(repo.path());
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("resumed.zip");
    let model = Scripted::new(Outage {
        fix_stage: true,
        ..Outage::default()
    });
    let err = run(&model, &[repo.path()], &["acme/one"], &export)
        .await
        .expect_err("a run with a failed part is refused");
    let run_id = the_run_id(&err);
    model.set(Outage::default());
    let err = resume(&model, &run_id, Some(export.clone()))
        .await
        .expect_err("the undecided critical problems refuse the resumed client export");
    assert_eq!(err.exit_code(), EXIT_RELEASE_BLOCKED);
    let text = err.to_string();
    assert!(
        text.contains("shown at critical severity") && text.contains("no reviewer decision"),
        "{text}"
    );
    assert!(!export.exists(), "no zip is written");
}

/// No calibration pick: calibration still asks a model, the built-in stage 1 default, so the
/// export names that model as the calibration model, in the provenance and in the manifest's list
/// of models, as the app's export does. It named none before (#568: the app and command line
/// rehearsals' exports differed on exactly this).
#[tokio::test]
#[serial_test::serial(process_env)]
async fn with_no_calibration_pick_the_export_names_the_default_model_calibration_ran_on() {
    if !typst_available("with_no_calibration_pick_the_export_names") {
        return;
    }
    let _env = env();
    let repo = tempfile::tempdir().unwrap();
    stage_fixture(repo.path());
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("inspection.zip");
    let model = Scripted::new(Outage::default());
    let outcome = run(&model, &[repo.path()], &["acme/one"], &export)
        .await
        .expect("the run completes");
    assert!(
        outcome.incomplete_reasons.is_empty(),
        "{:?}",
        outcome.incomplete_reasons
    );
    assert!(
        model.sent_of(PartKind::Calibration) > 0,
        "calibration asked a model"
    );
    let default = camerata_api_types::project::STAGE1_DEFAULT_MODEL;
    let entries = entries(&export);
    let inspection: serde_json::Value =
        serde_json::from_slice(&entries["json/inspection.json"]).unwrap();
    assert_eq!(
        inspection["provenance"]["calibration_model"], default,
        "the provenance names the model calibration ran on: {}",
        inspection["provenance"]
    );
    let manifest: serde_json::Value = serde_json::from_slice(&entries["manifest.json"]).unwrap();
    let models = manifest["inspection"]["models"].as_array().unwrap();
    assert!(
        models
            .iter()
            .any(|m| m["role"] == "calibration" && m["model"] == default),
        "the manifest lists the calibration model: {models:?}"
    );
}

/// A calibration pick: calibration asks the picked model, and the export names that pick as the
/// calibration model in the provenance, the manifest's list of models and the README (#568).
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_calibration_pick_that_ran_is_named_by_the_provenance_the_manifest_and_the_readme() {
    if !typst_available("a_calibration_pick_that_ran_is_named") {
        return;
    }
    let _env = env();
    let repo = tempfile::tempdir().unwrap();
    stage_fixture(repo.path());
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("inspection.zip");
    let model = Scripted::new(Outage::default());
    let pick = "claude-haiku-5-5";
    let mut picked = args(&[repo.path()], &["acme/one"], &export);
    picked.calibration_model = Some(pick.to_string());
    // The maintainer's own package: its README carries the inspection's facts, the models among
    // them (a client's README lists the files only).
    picked.client_engagement = false;
    let sink = Mutex::new(Vec::new());
    let outcome = run_inspect_pipeline_with(picked, true, &store(), seams(&model, &sink))
        .await
        .expect("the run completes");
    assert!(
        outcome.incomplete_reasons.is_empty(),
        "{:?}",
        outcome.incomplete_reasons
    );
    assert!(
        model.sent_of(PartKind::Calibration) > 0,
        "calibration asked a model"
    );
    let entries = entries(&export);
    let inspection: serde_json::Value =
        serde_json::from_slice(&entries["json/inspection.json"]).unwrap();
    assert_eq!(
        inspection["provenance"]["calibration_model"], pick,
        "the provenance names the pick calibration ran on: {}",
        inspection["provenance"]
    );
    let manifest: serde_json::Value = serde_json::from_slice(&entries["manifest.json"]).unwrap();
    let models = manifest["inspection"]["models"].as_array().unwrap();
    assert!(
        models
            .iter()
            .any(|m| m["role"] == "calibration" && m["model"] == pick),
        "the manifest lists the calibration pick: {models:?}"
    );
    let readme = String::from_utf8_lossy(&entries["README.txt"]);
    assert!(
        readme.contains(&format!("Model (calibration): {pick}")),
        "the README names the calibration pick:\n{readme}"
    );
}

/// One repo, the fix stage down: the export is refused, nothing is written; after the provider is
/// back the resume sends only the fix calls and the export is the uninterrupted run's.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_resume_after_a_failed_sub_pass_equals_the_uninterrupted_run() {
    if !typst_available("a_resume_after_a_failed_sub_pass") {
        return;
    }
    let _env = env();
    let repo = tempfile::tempdir().unwrap();
    stage_fixture(repo.path());
    let out = tempfile::tempdir().unwrap();

    // The uninterrupted run, in its own state.
    let baseline_export = out.path().join("baseline.zip");
    let baseline_repo = tempfile::tempdir().unwrap();
    stage_fixture(baseline_repo.path());
    let healthy = Scripted::new(Outage::default());
    let baseline = run(
        &healthy,
        &[baseline_repo.path()],
        &["acme/one"],
        &baseline_export,
    )
    .await
    .expect("the uninterrupted run completes");
    assert!(
        baseline.incomplete_reasons.is_empty(),
        "{:?}",
        baseline.incomplete_reasons
    );
    assert!(
        healthy.sent_of(PartKind::Fix) > 0,
        "the fixture reaches the fix stage"
    );
    let healthy_calls = healthy.calls();

    // The interrupted run: the fix stage is down.
    let export = out.path().join("resumed.zip");
    let flaky = Scripted::new(Outage {
        fix_stage: true,
        ..Outage::default()
    });
    let err = run(&flaky, &[repo.path()], &["acme/one"], &export)
        .await
        .expect_err("a client export of a run with a failed part is refused");
    // The fix calls fail like an unreachable provider, three in a row: the outage stop.
    assert_eq!(err.exit_code(), EXIT_INCOMPLETE_RUN);
    assert!(!export.exists(), "no zip is written for a client");
    let run_id = the_run_id(&err);
    let record = camerata_server::run_store::read_record(&run_id).unwrap();
    assert_eq!(
        record.status,
        camerata_server::run_store::RunStatus::Incomplete
    );
    // `camerata inspect` records the wall-clock segment of its session (run figures), even for
    // a run that ended on an error.
    let first_segments = record.segments.clone();
    assert_eq!(first_segments.len(), 1, "{first_segments:?}");
    assert!(first_segments[0].finished_unix_ms >= first_segments[0].started_unix_ms);
    let remaining: Vec<PartKind> = record.remaining_parts().iter().map(|p| p.kind).collect();
    assert!(remaining.contains(&PartKind::Fix), "{remaining:?}");
    assert!(!remaining.contains(&PartKind::Scan), "{remaining:?}");
    let sent_before = flaky.calls();
    // An incomplete run leaves no baseline behind: the incremental cache is written only when the
    // run is complete.
    let manifest = camerata_server::scan_cache::state_dir::manifest_cache_path(repo.path());
    assert!(
        !manifest.exists(),
        "an incomplete run is not a reusable baseline"
    );
    let ledger = camerata_server::scan_cache::state_dir::ledger_path(repo.path());
    let (failures_json, _md) = camerata_server::failure_report::paths_next_to(&ledger);
    let before: camerata_server::failure_report::FailureReport =
        serde_json::from_slice(&std::fs::read(&failures_json).unwrap()).unwrap();
    assert!(before.unresolved().count() >= 1, "the failure is on record");
    // The operator's rewrite advisory sits beside the failure report, even for a refused run, and
    // says the run did not complete.
    let interrupted_note = advisory_beside(&ledger);
    assert!(
        interrupted_note
            .guards
            .iter()
            .any(|g| g.reason == camerata_server::rewrite_advisory::GuardReason::IncompleteRun),
        "{:?}",
        interrupted_note.guards
    );

    // The provider is back; resume.
    flaky.set(Outage::default());
    let outcome = resume(&flaky, &run_id, Some(export.clone()))
        .await
        .expect("the resume completes");
    assert!(
        outcome.incomplete_reasons.is_empty(),
        "{:?}",
        outcome.incomplete_reasons
    );
    assert!(
        export.exists(),
        "the export unlocks once everything is complete"
    );
    // Only the fix stage (and nothing it feeds) was sent again: no scan, calibration or
    // alternatives call.
    let resumed_calls = flaky.calls() - sent_before;
    assert!(
        resumed_calls < healthy_calls,
        "a resume sends less than a whole run ({resumed_calls} against {healthy_calls})"
    );
    assert_eq!(
        flaky.sent_of(PartKind::Scan),
        healthy.sent_of(PartKind::Scan),
        "no scan call was sent a second time"
    );
    assert_eq!(
        flaky.sent_of(PartKind::Calibration),
        healthy.sent_of(PartKind::Calibration),
        "no calibration call was sent a second time"
    );
    assert!(
        manifest.exists(),
        "a complete run becomes the reusable baseline"
    );
    let after: camerata_server::failure_report::FailureReport =
        serde_json::from_slice(&std::fs::read(&failures_json).unwrap()).unwrap();
    assert_eq!(after.unresolved().count(), 0, "nothing fails any more");
    assert!(
        after.entries.iter().all(|e| e.resolved_at.is_some()) && !after.entries.is_empty(),
        "the failures stay as history with the time they were resolved"
    );
    // The attempt history is kept: each resolved entry holds the very attempts the interrupted
    // run recorded. (An exhausted network wait now stops the run at its first failed call, #582,
    // so the end-of-run second try that used to add a second attempt never runs.)
    assert!(
        after.entries.iter().any(|e| !e.attempts.is_empty()),
        "the attempt history is kept"
    );
    for e in &after.entries {
        let earlier = before
            .entries
            .iter()
            .find(|b| b.repo == e.repo && b.part == e.part && b.class == e.class)
            .unwrap_or_else(|| panic!("{e:?} was on record before the resume"));
        assert_eq!(
            e.attempts.len(),
            earlier.attempts.len(),
            "the attempt history is kept: {e:?}"
        );
        assert_eq!(e.first_at, earlier.first_at, "{e:?}");
    }
    let done = camerata_server::run_store::read_record(&run_id).unwrap();
    assert_eq!(done.status, camerata_server::run_store::RunStatus::Complete);
    assert!(done.attempt >= 2);
    assert_eq!(done.segments.len(), 2, "the resume appended a segment");
    assert_eq!(
        done.segments[0], first_segments[0],
        "the first is kept as it was"
    );
    assert_same_exports(&export, &baseline_export);
    // Equal, and the gap is there to be equal (#637): semgrep did not run, and the resume says so.
    coverage_notes::assert_discloses_each_tool_gap_once(&export).await;
    // The resume rewrote the note for the completed run, and the released zip carries none of it.
    let resumed_note = advisory_beside(&ledger);
    assert_eq!(resumed_note.run_id, run_id);
    assert!(
        !resumed_note
            .guards
            .iter()
            .any(|g| g.reason == camerata_server::rewrite_advisory::GuardReason::IncompleteRun),
        "{:?}",
        resumed_note.guards
    );
    assert_no_advisory_in(&export);

    // A complete run resumed again is a no-op that says so.
    let again = resume(&flaky, &run_id, None)
        .await
        .expect_err("nothing to resume");
    assert!(matches!(again, InspectError::AlreadyComplete(_)), "{again}");
    assert_eq!(again.exit_code(), 0);
    assert!(again.to_string().contains("nothing to resume"), "{again}");
}

/// A scan pass down: the resume asks the model for that pass only.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_resume_after_a_failed_scan_pass_equals_the_uninterrupted_run() {
    if !typst_available("a_resume_after_a_failed_scan_pass") {
        return;
    }
    let _env = env();
    let repo = tempfile::tempdir().unwrap();
    stage_fixture(repo.path());
    let out = tempfile::tempdir().unwrap();
    let baseline_export = out.path().join("baseline.zip");
    let baseline_repo = tempfile::tempdir().unwrap();
    stage_fixture(baseline_repo.path());
    let healthy = Scripted::new(Outage::default());
    run(
        &healthy,
        &[baseline_repo.path()],
        &["acme/one"],
        &baseline_export,
    )
    .await
    .expect("the uninterrupted run completes");

    let export = out.path().join("resumed.zip");
    let flaky = Scripted::new(Outage {
        scan_of: Some("src/db.rs"),
        ..Outage::default()
    });
    let err = run(&flaky, &[repo.path()], &["acme/one"], &export)
        .await
        .expect_err("refused");
    assert_eq!(err.exit_code(), EXIT_INCOMPLETE_RUN);
    assert!(!export.exists());
    let run_id = the_run_id(&err);
    flaky.set(Outage::default());
    let outcome = resume(&flaky, &run_id, Some(export.clone()))
        .await
        .expect("the resume completes");
    assert!(
        outcome.incomplete_reasons.is_empty(),
        "{:?}",
        outcome.incomplete_reasons
    );
    assert_same_exports(&export, &baseline_export);
}

/// Two repos, a different part down in each: one resume finishes both.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_resume_of_two_repos_with_a_failure_in_each_equals_the_uninterrupted_run() {
    if !typst_available("a_resume_of_two_repos") {
        return;
    }
    let _env = env();
    let out = tempfile::tempdir().unwrap();
    let names = ["acme/one", "acme/two"];
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (c, d) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    for dir in [&a, &b, &c, &d] {
        stage_fixture(dir.path());
    }
    let baseline_export = out.path().join("baseline.zip");
    let healthy = Scripted::new(Outage::default());
    run(&healthy, &[a.path(), b.path()], &names, &baseline_export)
        .await
        .expect("the uninterrupted run completes");

    let export = out.path().join("resumed.zip");
    let flaky = Scripted::new(Outage {
        fix_stage: true,
        scan_of: Some("src/client.rs"),
        ..Outage::default()
    });
    let err = run(&flaky, &[c.path(), d.path()], &names, &export)
        .await
        .expect_err("refused");
    assert_eq!(err.exit_code(), EXIT_INCOMPLETE_RUN);
    let run_id = the_run_id(&err);
    flaky.set(Outage::default());
    let outcome = resume(&flaky, &run_id, Some(export.clone()))
        .await
        .expect("the resume completes");
    assert!(
        outcome.incomplete_reasons.is_empty(),
        "{:?}",
        outcome.incomplete_reasons
    );
    assert_same_exports(&export, &baseline_export);
}

/// A resume is refused in plain words when the repo moved on.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_resume_is_refused_when_the_repo_is_not_as_it_was() {
    if !typst_available("a_resume_is_refused") {
        return;
    }
    let _env = env();
    let repo = tempfile::tempdir().unwrap();
    stage_fixture(repo.path());
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("x.zip");
    let flaky = Scripted::new(Outage {
        fix_stage: true,
        ..Outage::default()
    });
    let err = run(&flaky, &[repo.path()], &["acme/one"], &export)
        .await
        .expect_err("refused");
    let run_id = the_run_id(&err);
    flaky.set(Outage::default());
    std::fs::write(repo.path().join("src/new.rs"), "pub fn x() {}\n").unwrap();
    let refused = resume(&flaky, &run_id, Some(export.clone()))
        .await
        .expect_err("a changed tree is refused");
    let text = refused.to_string();
    assert!(text.contains("changes that were not there"), "{text}");
    assert_eq!(flaky.calls(), flaky.sent.lock().unwrap().len());
    assert!(!export.exists());
}

/// One scan pass answers with something that is not JSON: a content failure, not an outage. The
/// run goes on and finishes everything else; the export is refused (exit 6); the resume asks the
/// model for that pass again and for nothing else.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_malformed_answer_is_a_failed_part_and_the_resume_asks_for_that_part_only() {
    if !typst_available("a_malformed_answer_is_a_failed_part") {
        return;
    }
    let _env = env();
    let repo = tempfile::tempdir().unwrap();
    stage_fixture(repo.path());
    let out = tempfile::tempdir().unwrap();
    let baseline_export = out.path().join("baseline.zip");
    let baseline_repo = tempfile::tempdir().unwrap();
    stage_fixture(baseline_repo.path());
    let healthy = Scripted::new(Outage::default());
    run(
        &healthy,
        &[baseline_repo.path()],
        &["acme/one"],
        &baseline_export,
    )
    .await
    .expect("the uninterrupted run completes");

    let export = out.path().join("resumed.zip");
    let flaky = Scripted::new(Outage {
        malformed_scan_of: Some("src/db.rs"),
        ..Outage::default()
    });
    let err = run(&flaky, &[repo.path()], &["acme/one"], &export)
        .await
        .expect_err("refused");
    assert_eq!(err.exit_code(), EXIT_INCOMPLETE_RUN);
    assert!(!export.exists());
    let run_id = the_run_id(&err);
    let scan_calls_before = flaky.sent_of(PartKind::Scan);
    flaky.set(Outage::default());
    let before = flaky.calls();
    let outcome = resume(&flaky, &run_id, Some(export.clone()))
        .await
        .expect("the resume completes");
    assert!(
        outcome.incomplete_reasons.is_empty(),
        "{:?}",
        outcome.incomplete_reasons
    );
    assert!(
        flaky.sent_of(PartKind::Scan) > scan_calls_before,
        "the failed scan pass was asked again"
    );
    assert!(
        flaky.calls() - before < healthy.calls(),
        "the resume sent less than a whole run"
    );
    assert_same_exports(&export, &baseline_export);
}

mod batch {
    use std::collections::HashMap;
    use std::sync::atomic::AtomicBool;

    use camerata_server::ai_audit::{BatchApi, BatchSeam};
    use camerata_server::llm::{
        BatchItem, BatchRequestCounts, BatchResultRow, BatchStatus, CacheTtl,
    };

    use super::*;

    /// A Message Batches API over the scripted model: each item is answered as the model would
    /// answer the same request. While `poll_down`, the batch is accepted but its status cannot
    /// be read, like a process that died after the submit.
    pub struct FakeBatchApi {
        pub model: Scripted,
        pub submits: AtomicUsize,
        /// Requests across every batch submitted.
        pub submitted_items: AtomicUsize,
        /// Each submitted request as its custom id and a hash of its content.
        pub submitted_ids: Mutex<Vec<String>>,
        pub fetches: AtomicUsize,
        pub poll_down: AtomicBool,
        items: Mutex<HashMap<String, Vec<BatchItem>>>,
    }

    impl FakeBatchApi {
        pub fn new() -> Self {
            Self {
                model: Scripted::new(Outage::default()),
                submits: AtomicUsize::new(0),
                submitted_items: AtomicUsize::new(0),
                submitted_ids: Mutex::new(Vec::new()),
                fetches: AtomicUsize::new(0),
                poll_down: AtomicBool::new(false),
                items: Mutex::new(HashMap::new()),
            }
        }
    }

    pub struct Shared(pub std::sync::Arc<FakeBatchApi>);

    fn request_of(item: &BatchItem) -> LlmRequest {
        let text = match item.params.messages[0].content.as_str() {
            Some(t) => t.to_string(),
            None => item.params.messages[0]
                .content
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|b| b["text"].as_str())
                .collect::<String>(),
        };
        let mut req = LlmRequest::new(text);
        req.system.clone_from(&item.params.system);
        req
    }

    #[async_trait]
    impl BatchApi for Shared {
        fn has_api_key(&self) -> bool {
            true
        }
        fn realtime(&self) -> &dyn LlmPort {
            &self.0.model
        }
        async fn count_input_tokens(&self, _req: &LlmRequest, _model: &str) -> Option<u64> {
            Some(1_000)
        }
        async fn submit(&self, items: Vec<BatchItem>) -> anyhow::Result<String> {
            let n = self.0.submits.fetch_add(1, Ordering::SeqCst);
            let id = format!("msgbatch_{n}");
            self.0
                .submitted_items
                .fetch_add(items.len(), Ordering::SeqCst);
            {
                use std::hash::{Hash, Hasher};
                let mut ids = self.0.submitted_ids.lock().unwrap();
                for item in &items {
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    request_of(item).prompt.hash(&mut h);
                    item.params.system.hash(&mut h);
                    ids.push(format!("{}#{:x}", item.custom_id, h.finish()));
                }
            }
            self.0.items.lock().unwrap().insert(id.clone(), items);
            Ok(id)
        }
        async fn poll(&self, _id: &str) -> anyhow::Result<BatchStatus> {
            if self.0.poll_down.load(Ordering::SeqCst) {
                anyhow::bail!("Message Batches API HTTP 503: try later");
            }
            Ok(BatchStatus {
                processing_status: "ended".to_string(),
                request_counts: BatchRequestCounts::default(),
            })
        }
        async fn fetch(&self, id: &str, _ttl: CacheTtl) -> anyhow::Result<Vec<BatchResultRow>> {
            self.0.fetches.fetch_add(1, Ordering::SeqCst);
            let items = self
                .0
                .items
                .lock()
                .unwrap()
                .get(id)
                .cloned()
                .unwrap_or_default();
            items
                .iter()
                .map(|item| {
                    // A row as the Message Batches client parses it: the batch backend, and the
                    // model that answered (the one the item asked for).
                    let mut response = self.0.model.answer(&request_of(item))?;
                    response.model.clone_from(&item.params.model);
                    response.backend = "api/batch".to_string();
                    Ok(BatchResultRow {
                        custom_id: item.custom_id.clone(),
                        response: Some(response),
                        error: None,
                        billed: None,
                    })
                })
                .collect()
        }
    }

    fn batch_args(repo: &Path, export: &Path) -> InspectArgs {
        let mut a = args(&[repo], &["acme/one"], export);
        a.realtime = false;
        a.batch = true;
        a
    }

    async fn run_batch(
        api: &std::sync::Arc<FakeBatchApi>,
        repo: &Path,
        export: &Path,
    ) -> Result<InspectOutcome, InspectError> {
        let seam = BatchSeam::new(std::sync::Arc::new(Shared(api.clone())));
        let sink = Mutex::new(Vec::new());
        run_inspect_pipeline_with(
            batch_args(repo, export),
            true,
            &store(),
            Seams {
                resume: None,
                llm: Some(&seam),
                preflight_sink: Box::leak(Box::new(|text: &str| {
                    sink.lock().unwrap().push(text.to_string());
                })),
                tools: None,
            },
        )
        .await
    }

    /// The process dies after a batch is submitted (modelled by a status that cannot be read,
    /// with the process ending its attempt): the resume polls and fetches the same batch and
    /// submits nothing new, and the export is the uninterrupted run's.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn a_batch_submitted_before_the_interruption_is_fetched_not_submitted_again() {
        if !typst_available("a_batch_submitted_before_the_interruption") {
            return;
        }
        let _env = env();
        let _poll = camerata_test_env::EnvGuard::set("CAMERATA_BATCH_POLL_SECS", "1");
        let out = tempfile::tempdir().unwrap();

        let baseline_repo = tempfile::tempdir().unwrap();
        stage_fixture(baseline_repo.path());
        let baseline_export = out.path().join("baseline.zip");
        let healthy = std::sync::Arc::new(FakeBatchApi::new());
        run_batch(&healthy, baseline_repo.path(), &baseline_export)
            .await
            .expect("the uninterrupted batch run completes");

        let repo = tempfile::tempdir().unwrap();
        stage_fixture(repo.path());
        let export = out.path().join("resumed.zip");
        let api = std::sync::Arc::new(FakeBatchApi::new());
        api.poll_down.store(true, Ordering::SeqCst);
        let err = run_batch(&api, repo.path(), &export)
            .await
            .expect_err("a batch whose status cannot be read leaves the run incomplete");
        assert_ne!(err.exit_code(), 0);
        assert!(!export.exists());
        let submitted = api.submits.load(Ordering::SeqCst);
        assert!(submitted >= 1, "the batch was submitted");
        let run_id = the_run_id(&err);
        assert!(
            std::fs::read_dir(
                camerata_server::run_store::runs_dir()
                    .join(&run_id)
                    .join("batches")
            )
            .unwrap()
            .count()
                >= 1,
            "the batch id is on disk"
        );

        api.poll_down.store(false, Ordering::SeqCst);
        let seam = BatchSeam::new(std::sync::Arc::new(Shared(api.clone())));
        let sink = Mutex::new(Vec::new());
        let outcome = resume_inspect(
            &run_id,
            &[],
            Some(export.clone()),
            None,
            true,
            &store(),
            Seams {
                resume: None,
                llm: Some(&seam),
                preflight_sink: Box::leak(Box::new(|text: &str| {
                    sink.lock().unwrap().push(text.to_string());
                })),
                tools: None,
            },
        )
        .await
        .expect("the resume completes");
        assert!(
            outcome.incomplete_reasons.is_empty(),
            "{:?}",
            outcome.incomplete_reasons
        );
        // Nothing submitted before the interruption was submitted a second time: across both
        // attempts the requests sent are exactly those an uninterrupted run sends. They are
        // counted as requests, not batches: the group review reads the report as it stands, so
        // the interrupted attempt sent its one rule group in a batch of its own and the resume
        // sent the other, where the uninterrupted run sent both in one.
        // Every request, batched or sent in real time, is answered by the model once, so the
        // model's call count is the requests an attempt sent. With warming on, the uninterrupted
        // run sends both rule groups in one submission and warms one of them in real time; the
        // interrupted and resumed attempts each send one group alone and never warm. So the
        // batch items differ by one between the runs and the totals do not.
        assert_eq!(
            api.model.calls(),
            healthy.model.calls(),
            "the requests submitted before the interruption were not submitted again"
        );
        let ids = api.submitted_ids.lock().unwrap().clone();
        let distinct: std::collections::BTreeSet<&String> = ids.iter().collect();
        assert_eq!(
            distinct.len(),
            ids.len(),
            "no request (custom id and content) was submitted twice across the attempts: {ids:?}"
        );
        assert!(
            api.fetches.load(Ordering::SeqCst) >= 1,
            "it fetched the batch"
        );
        assert_same_exports(&export, &baseline_export);
    }
}

/// A run another process is working on refuses a second worker.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_run_being_worked_on_refuses_a_second_worker() {
    if !typst_available("a_run_being_worked_on_refuses_a_second_worker") {
        return;
    }
    let _env = env();
    let repo = tempfile::tempdir().unwrap();
    stage_fixture(repo.path());
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("x.zip");
    let flaky = Scripted::new(Outage {
        fix_stage: true,
        ..Outage::default()
    });
    let err = run(&flaky, &[repo.path()], &["acme/one"], &export)
        .await
        .expect_err("refused");
    let run_id = the_run_id(&err);
    // Another process takes the run and is working on it.
    let busy = camerata_server::run_store::RunStore::open(&run_id).unwrap();
    flaky.set(Outage::default());
    let refused = resume(&flaky, &run_id, Some(export.clone()))
        .await
        .expect_err("a run in use is not resumed");
    assert!(
        refused.to_string().contains("being worked on right now"),
        "{refused}"
    );
    drop(busy);
}

/// A run the cockpit started is resumed in the cockpit: `camerata inspect --resume <id>` (and
/// `latest`) refuses in plain words that name the cockpit, sends nothing to the model and leaves
/// the run as it was.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_cockpit_run_is_refused_by_the_command_line_with_words_naming_the_cockpit() {
    use camerata_server::run_store as rs;
    let _env = env();
    let repo = tempfile::tempdir().unwrap();
    stage_fixture(repo.path());
    let run_id = {
        let store = rs::RunStore::create(rs::NewRun {
            pin: camerata_server::run_store::engine_pin::EnginePin::for_run(
                None,
                &Default::default(),
            ),
            rules: None,
            project_key: camerata_server::scan_cache::state_dir::repo_state_key(repo.path()),
            repos: vec![("acme/one".to_string(), repo.path().to_path_buf())],
            models: rs::ModelsRecord {
                audit: "m".to_string(),
                calibration: "m".to_string(),
                fix: String::new(),
                backend: "cli".to_string(),
                mode: "parallel".to_string(),
                resolved: true,
                group_review: String::new(),
                finder: String::new(),
                finder_model: String::new(),
                scan_exclusions: Vec::new(),
                finder_rule_index: false,
                compare_app_and_server: false,
                app_and_server_nothing_to_compare: false,
                compare_app_and_database: false,
                trace_open_questions: false,
            },
            ai_scan_key: camerata_server::scan_cache::AiScanKey::new("m", Some("m"), &[]),
            // The cockpit's scan request, not the command line's flags.
            args: serde_json::json!({
                "repos": ["acme/one"],
                "rules": [{"id": "unchecked-input", "directive": "Check inputs."}],
                "mode": "parallel",
            }),
            estimate_usd: None,
            include_alternatives: false,
            origin: rs::RunOrigin::Cockpit,
            restarted_from: None,
            project_id: None,
        })
        .unwrap();
        store.run_id()
        // Dropped here: the process that started it is gone, so the run is Interrupted.
    };
    let before = std::fs::read(rs::runs_dir().join(&run_id).join("run.json")).unwrap();

    let llm = Scripted::new(Outage::default());
    for target in [run_id.as_str(), "latest"] {
        let sink = Mutex::new(Vec::new());
        let err = resume_inspect(
            target,
            &[repo.path().to_path_buf()],
            None,
            None,
            true,
            &store(),
            seams(&llm, &sink),
        )
        .await
        .expect_err("a cockpit run is not resumed by the command line");
        let InspectError::Failed(why) = &err else {
            panic!("expected a plain refusal, got {err}");
        };
        assert!(why.contains("cockpit"), "{why}");
        if target == "latest" {
            // `latest` skips runs it cannot resume, and says where the one it found belongs.
            assert!(why.contains("started from the command line"), "{why}");
            assert!(
                why.contains("is resumed in the place that started it"),
                "{why}"
            );
        } else {
            assert!(why.contains(&run_id), "{why}");
            assert!(why.contains("Run what remains"), "{why}");
        }
        assert!(!why.contains('\u{2014}'), "{why}");
        assert_ne!(err.exit_code(), 0);
    }
    assert_eq!(llm.calls(), 0, "nothing was sent to the model");
    let after = std::fs::read(rs::runs_dir().join(&run_id).join("run.json")).unwrap();
    assert_eq!(before, after, "the refusal leaves the saved run untouched");
}

/// Rewrite the saved record of `run_id` the way an earlier build, or a hand edit, could have
/// left it.
fn patch_saved_run(run_id: &str, patch: impl FnOnce(&mut serde_json::Value)) {
    let path = camerata_server::run_store::runs_dir()
        .join(run_id)
        .join("run.json");
    let mut value: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).expect("the record is JSON");
    patch(&mut value);
    std::fs::write(&path, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
}

/// A run with the stages `down` unreachable, saved and incomplete, plus the scripted model that
/// is back up.
async fn interrupted_run(repo: &Path, export: &Path, down: Outage) -> (Scripted, String) {
    let llm = Scripted::new(down);
    let err = run(&llm, &[repo], &["acme/one"], export)
        .await
        .expect_err("the run with a failed part is not exported");
    let run_id = the_run_id(&err);
    llm.set(Outage::default());
    (llm, run_id)
}

/// A client engagement checks the group review model the resume keeps, not only the pick it was
/// handed. A record naming `vendor/x` (a run started with `--internal`) resumed as a client
/// engagement is refused before any model call.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_kept_group_review_model_that_the_client_lock_refuses_refuses_the_resume() {
    if !typst_available("a_kept_group_review_model_that_the_client_lock_refuses") {
        return;
    }
    let _env = env();
    let repo = tempfile::tempdir().unwrap();
    stage_fixture(repo.path());
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("resumed.zip");
    let down = Outage {
        fix_stage: true,
        ..Outage::default()
    };
    let (llm, run_id) = interrupted_run(repo.path(), &export, down).await;
    patch_saved_run(&run_id, |v| {
        v["models"]["group_review"] = serde_json::json!("vendor/x");
    });
    let calls_before = llm.calls();
    let result = resume(&llm, &run_id, Some(export.clone())).await;
    let Err(err) = result else {
        panic!("a client engagement must not send client code to the kept model");
    };
    let InspectError::Failed(why) = &err else {
        panic!("expected a plain refusal, got {err}");
    };
    assert!(why.contains("client engagement"), "{why}");
    assert!(why.contains("vendor/x"), "{why}");
    assert_eq!(llm.calls(), calls_before, "no model call was made");
    assert!(!export.exists());
}

/// `resume`, with the pre-flight text a resume prints returned beside the outcome.
async fn resume_with_preflight(
    llm: &Scripted,
    run_id: &str,
    export: PathBuf,
) -> (Result<InspectOutcome, InspectError>, String) {
    let sink = Mutex::new(Vec::new());
    let result = resume_inspect(
        run_id,
        &[],
        Some(export),
        None,
        true,
        &store(),
        seams(llm, &sink),
    )
    .await;
    let text = sink.lock().unwrap().join("");
    (result, text)
}

/// A run that started on Fable 5.1 and is resumed with no model flag (the built-in default is
/// Opus 5.5 now) asks Fable 5.1 for its remaining group review, and the resume pre-flight says so
/// in one line.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_resume_with_no_group_review_flag_stays_on_the_recorded_model_and_says_so() {
    if !typst_available("a_resume_with_no_group_review_flag_stays_on_the_recorded_model") {
        return;
    }
    let _env = env();
    let repo = tempfile::tempdir().unwrap();
    stage_fixture(repo.path());
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("resumed.zip");
    let down = Outage {
        group_review: true,
        ..Outage::default()
    };
    let (llm, run_id) = interrupted_run(repo.path(), &export, down).await;
    patch_saved_run(&run_id, |v| {
        v["models"]["group_review"] = serde_json::json!("claude-fable-5-1");
    });
    let asked_before = llm.models_of(PartKind::GroupReview).len();
    let (result, preflight) = resume_with_preflight(&llm, &run_id, export.clone()).await;
    result.expect("the resume completes");
    let resumed_calls = llm.models_of(PartKind::GroupReview);
    assert!(
        resumed_calls.len() > asked_before,
        "the resume asked the group reviewer"
    );
    for model in &resumed_calls[asked_before..] {
        assert_eq!(
            model, "claude-fable-5-1",
            "every resumed call keeps the model"
        );
    }
    let notice = "Group review stays on claude-fable-5-1, the model this run started with.";
    assert_eq!(
        preflight.matches(notice).count(),
        1,
        "the pre-flight says it once: {preflight}"
    );
}

/// An explicit group review model that differs from the one the run started on is refused, as the
/// scan, calibration and fix models are, before any model call.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_resume_with_a_different_explicit_group_review_model_is_refused() {
    if !typst_available("a_resume_with_a_different_explicit_group_review_model") {
        return;
    }
    let _env = env();
    let repo = tempfile::tempdir().unwrap();
    stage_fixture(repo.path());
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("resumed.zip");
    let down = Outage {
        group_review: true,
        ..Outage::default()
    };
    let (llm, run_id) = interrupted_run(repo.path(), &export, down).await;
    patch_saved_run(&run_id, |v| {
        v["models"]["group_review"] = serde_json::json!("claude-fable-5-1");
        v["args"]["group_review_model"] = serde_json::json!("claude-opus-5-5");
    });
    let calls_before = llm.calls();
    let (result, _) = resume_with_preflight(&llm, &run_id, export.clone()).await;
    let Err(err) = result else {
        panic!("an explicit different group review model must be refused");
    };
    let InspectError::Failed(why) = &err else {
        panic!("expected a plain refusal, got {err}");
    };
    assert!(
        why.contains("claude-fable-5-1") && why.contains("claude-opus-5-5"),
        "{why}"
    );
    assert_eq!(llm.calls(), calls_before, "no model call was made");
    assert!(!export.exists());

    // The same explicit pick as the one the run started on is not a different pick.
    patch_saved_run(&run_id, |v| {
        v["args"]["group_review_model"] = serde_json::json!("claude-fable-5-1");
    });
    let (result, _) = resume_with_preflight(&llm, &run_id, export.clone()).await;
    result.expect("the same model is accepted");
}

// ── The engine pin (V1 item 39): the build that starts an inspection finishes it ─────────────

/// The refusal a resume gives for a saved record patched by `patch`: the plain text, with no
/// model call made and no export written.
async fn refused_resume_after(
    test: &str,
    patch: impl FnOnce(&mut serde_json::Value),
) -> Option<String> {
    if !typst_available(test) {
        return None;
    }
    let _env = env();
    let repo = tempfile::tempdir().unwrap();
    stage_fixture(repo.path());
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("resumed.zip");
    let down = Outage {
        group_review: true,
        ..Outage::default()
    };
    let (llm, run_id) = interrupted_run(repo.path(), &export, down).await;
    patch_saved_run(&run_id, patch);
    let calls_before = llm.calls();
    let (result, _) = resume_with_preflight(&llm, &run_id, export.clone()).await;
    let Err(InspectError::Failed(why)) = result else {
        panic!("this resume must be refused in plain words");
    };
    assert_eq!(llm.calls(), calls_before, "no model call was made");
    assert!(!export.exists());
    Some(why)
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_resume_on_another_build_is_refused_with_no_model_call() {
    let patch = |v: &mut serde_json::Value| {
        v["pin"]["build"]["commit"] = serde_json::json!("1234567890abcdef1234567890abcdef12345678");
    };
    let Some(why) = refused_resume_after("a_resume_on_another_build", patch).await else {
        return;
    };
    assert!(why.contains("started on build 1234567890ab"), "{why}");
    assert!(why.contains("must finish it"), "{why}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_saved_run_with_no_pin_is_refused_at_resume() {
    let Some(why) = refused_resume_after("a_saved_run_with_no_pin", |v| {
        v["pin"] = serde_json::Value::Null;
    })
    .await
    else {
        return;
    };
    assert!(
        why.contains("before Camerata recorded which build ran it"),
        "{why}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_resume_after_the_rule_library_changed_is_refused() {
    let Some(why) = refused_resume_after("a_resume_after_the_rule_library_changed", |v| {
        v["pin"]["corpus_version"] = serde_json::json!("sha256:not-this-library");
    })
    .await
    else {
        return;
    };
    assert!(why.contains("rule library changed"), "{why}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_resume_after_the_prompt_schema_changed_is_refused() {
    let Some(why) = refused_resume_after("a_resume_after_the_prompt_schema_changed", |v| {
        v["pin"]["build"]["prompt_schema"] = serde_json::json!(9999);
    })
    .await
    else {
        return;
    };
    assert!(
        why.contains("questions Camerata asks the model changed"),
        "{why}"
    );
}

/// A resume that names another clone judge than the run started on stays on the saved one, and
/// the pre-flight says so.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_resume_naming_another_clone_judge_than_the_run_started_on_keeps_the_saved_one() {
    if !typst_available("a_resume_naming_another_clone_judge") {
        return;
    }
    let _env = env();
    let repo = tempfile::tempdir().unwrap();
    stage_fixture(repo.path());
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("resumed.zip");
    let down = Outage {
        group_review: true,
        ..Outage::default()
    };
    let (llm, run_id) = interrupted_run(repo.path(), &export, down).await;
    patch_saved_run(&run_id, |v| {
        v["pin"]["clone_judge_model"] = serde_json::json!("claude-haiku-5-5");
        v["args"]["clone_judge_model"] = serde_json::json!("claude-sonnet-5-5");
    });
    let (result, text) = resume_with_preflight(&llm, &run_id, export.clone()).await;
    result.expect("the resume goes on, on the saved clone judge");
    assert!(
        text.contains("The clone check stays on claude-haiku-5-5"),
        "{text}"
    );
}

/// The command line saves the limit a resume ran under (#746): `--max-cost-usd` on one resume
/// that stops again is the run's limit for the next resume, which names none.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_limit_given_on_a_resume_is_the_limit_of_the_next_resume() {
    if !typst_available("a_limit_given_on_a_resume_is_the_limit_of_the_next") {
        return;
    }
    let _env = env();
    let repo = tempfile::tempdir().unwrap();
    stage_fixture(repo.path());
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("resumed.zip");
    let down = Outage {
        group_review: true,
        ..Outage::default()
    };
    let (llm, run_id) = interrupted_run(repo.path(), &export, down).await;
    let saved_limit = || {
        camerata_server::run_store::read_record(&run_id)
            .unwrap()
            .args["max_cost_usd"]
            .as_f64()
    };
    assert_eq!(saved_limit(), None, "the run was started with no limit");
    // A resume under a new limit, the model still down: the run stops again.
    llm.set(down);
    let sink = Mutex::new(Vec::new());
    let _ = resume_inspect(
        &run_id,
        &[],
        Some(export.clone()),
        Some(250.0),
        true,
        &store(),
        seams(&llm, &sink),
    )
    .await;
    assert_eq!(
        saved_limit(),
        Some(250.0),
        "the resume's limit is the run's"
    );
    // A later resume that names no limit keeps it.
    llm.set(Outage::default());
    let _ = resume(&llm, &run_id, Some(export)).await;
    assert_eq!(saved_limit(), Some(250.0), "a plain resume keeps the limit");
}

/// A resume the command line refuses after the run is opened (the client lock, on a kept model
/// it does not allow) saves no limit (#746).
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_refused_resume_does_not_save_the_limit_it_was_given() {
    if !typst_available("a_refused_resume_does_not_save_the_limit") {
        return;
    }
    let _env = env();
    let repo = tempfile::tempdir().unwrap();
    stage_fixture(repo.path());
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("resumed.zip");
    let down = Outage {
        fix_stage: true,
        ..Outage::default()
    };
    let (llm, run_id) = interrupted_run(repo.path(), &export, down).await;
    patch_saved_run(&run_id, |v| {
        v["models"]["group_review"] = serde_json::json!("vendor/x");
    });
    let sink = Mutex::new(Vec::new());
    let result = resume_inspect(
        &run_id,
        &[],
        Some(export),
        Some(250.0),
        true,
        &store(),
        seams(&llm, &sink),
    )
    .await;
    assert!(result.is_err(), "the client lock refuses the resume");
    let saved = camerata_server::run_store::read_record(&run_id).unwrap();
    assert_eq!(
        saved.args["max_cost_usd"].as_f64(),
        None,
        "a refused resume leaves the saved limit"
    );
}

/// The start check, directly: dirty and commit-less builds are refused for a client inspection,
/// an internal one is not, a clean build is not.
#[test]
fn the_client_start_check_refuses_a_dirty_or_commitless_build_and_never_an_internal_run() {
    use camerata::inspect_cmd::refuse_unfit_build_for_client as check;
    use camerata_server::run_store::engine_pin::BuildId;
    let build = |commit: Option<&str>, dirty: bool| BuildId {
        version: "0".to_string(),
        commit: commit.map(str::to_string),
        dirty,
        prompt_schema: 1,
        clone_prompt_schema: 1,
        built_from: None,
    };
    let sha = "a".repeat(40);
    assert!(check(true, &build(Some(&sha), false)).is_ok());
    let dirty = check(true, &build(Some(&sha), true))
        .unwrap_err()
        .to_string();
    assert!(dirty.contains("changes that are not committed"), "{dirty}");
    let none = check(true, &build(None, false)).unwrap_err().to_string();
    assert!(none.contains("does not know which build it is"), "{none}");
    assert!(check(false, &build(Some(&sha), true)).is_ok());
    assert!(check(false, &build(None, false)).is_ok());
}

/// A client inspection started through the production entry is refused at once on a build that
/// has uncommitted changes or no commit, before any key lookup or model call; on a clean build it
/// goes on, so this only asserts the refusal when the running build is one of those.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_client_inspection_is_refused_at_start_on_a_dirty_or_commitless_build() {
    let _env = env();
    let repo = tempfile::tempdir().unwrap();
    stage_fixture(repo.path());
    let out = tempfile::tempdir().unwrap();
    if camerata_server::ENGINE_COMMIT.is_some() && !camerata_server::ENGINE_DIRTY {
        return;
    }
    // A made-up key, so the key check (which comes first) passes and the build check is reached.
    let _key = camerata_test_env::EnvGuard::set("ANTHROPIC_API_KEY", "sk-ant-test-not-a-real-key");
    // The API is a local address that refuses every call at once, naming it (#887).
    let _dead_api = camerata_server::api_base::DeadApiGuard::set();
    let err = camerata::inspect_cmd::run_inspect_with_store(
        args(&[repo.path()], &["acme/one"], &out.path().join("x.zip")),
        &store(),
    )
    .await
    .expect_err("refused");
    assert!(
        err.to_string()
            .contains("cannot start an inspection for a client"),
        "{err}"
    );
}

// ---- the operator's clone folder never reaches a client export (#557) -----------------------

/// Moves every folder the gate knows by itself (the home directory, the data folder, the temp
/// folder) away from where the fixture repo lives, so the only thing that can tell the gate about
/// the repo's clone folder is the export being handed the run's repo folders. Hold it for the
/// whole test.
struct ElsewhereFolders {
    _root: tempfile::TempDir,
    _guards: Vec<camerata_test_env::EnvGuard>,
}

fn elsewhere_folders() -> ElsewhereFolders {
    let root = tempfile::tempdir().unwrap();
    for sub in ["home", "tmp", "data"] {
        std::fs::create_dir_all(root.path().join(sub)).unwrap();
    }
    let guards = vec![
        camerata_test_env::EnvGuard::set("HOME", root.path().join("home")),
        camerata_test_env::EnvGuard::set("TMPDIR", root.path().join("tmp")),
        camerata_test_env::EnvGuard::set("CAMERATA_DATA_DIR", root.path().join("data")),
    ];
    ElsewhereFolders {
        _root: root,
        _guards: guards,
    }
}

/// The harmless fixture, with the clone folder written on the first line of a source file: the
/// scripted model quotes the first line of each file it reviews, so the folder reaches client
/// text the way a client's own code, a tool's words or a copied error would.
fn stage_fixture_naming_its_clone_folder(dest: &Path) -> String {
    stage_fixture(dest);
    let folder = dest.to_string_lossy().into_owned();
    std::fs::write(
        dest.join("src/config.rs"),
        format!("// built at {folder}\npub const RETRIES: u32 = 3;\n"),
    )
    .unwrap();
    let g = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .current_dir(dest)
            .args(args)
            .env("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z")
            .env("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z")
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    };
    g(&["add", "."]);
    g(&["commit", "-q", "-m", "names its folder"]);
    folder
}

fn assert_refused_for_the_clone_folder(err: &InspectError, folder: &str, export: &Path) {
    assert_eq!(err.exit_code(), EXIT_RELEASE_BLOCKED, "{err}");
    match err {
        InspectError::ReleaseBlocked(failure) => {
            let text = failure.to_string();
            assert!(text.contains("operator paths kept out"), "{text}");
            assert!(text.contains(folder), "{text}");
        }
        other => panic!("expected the release to be blocked, got {other}"),
    }
    assert!(!export.exists(), "no zip is written");
}

/// A new client run: the export is handed the run's repo folders, so a client file that names the
/// repo's clone folder is refused, and the refusal names the folder.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_client_export_naming_the_repos_clone_folder_is_refused() {
    if !typst_available("a_client_export_naming_the_repos_clone_folder") {
        return;
    }
    let _env = env();
    let repo = tempfile::tempdir().unwrap();
    let folder = stage_fixture_naming_its_clone_folder(repo.path());
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("named.zip");
    let _elsewhere = elsewhere_folders();
    let model = Scripted::new(Outage::default());
    let err = run(&model, &[repo.path()], &["acme/one"], &export)
        .await
        .expect_err("a client file naming the clone folder is not released");
    assert_refused_for_the_clone_folder(&err, &folder, &export);
}

/// The same on a resume: the saved run's repo folders are what the resumed export hands the gate.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_resumed_client_export_naming_the_repos_clone_folder_is_refused() {
    if !typst_available("a_resumed_client_export_naming_the_repos_clone_folder") {
        return;
    }
    let _env = env();
    let repo = tempfile::tempdir().unwrap();
    let folder = stage_fixture_naming_its_clone_folder(repo.path());
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("named-resumed.zip");
    let _elsewhere = elsewhere_folders();
    let (model, run_id) = interrupted_run(
        repo.path(),
        &export,
        Outage {
            fix_stage: true,
            ..Outage::default()
        },
    )
    .await;
    let err = resume(&model, &run_id, Some(export.clone()))
        .await
        .expect_err("a resumed client file naming the clone folder is not released");
    assert_refused_for_the_clone_folder(&err, &folder, &export);
}

/// The sealed report the command line saves in the run folder (#561).
#[path = "inspect_resume_e2e/saved_report.rs"]
mod saved_report;

/// A resumed run carries every pass that did not run into its report, once (#637).
#[path = "inspect_resume_e2e/coverage_notes.rs"]
mod coverage_notes;
