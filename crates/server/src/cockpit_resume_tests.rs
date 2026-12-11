//! The cockpit's path to a saved run: the scan job saves the run, a job with a failed part leaves
//! the client export locked, `GET /api/inspections/:id/plan` says what remains, and
//! `POST /api/inspections/:id/resume` runs only what remains through the same resume the command line
//! uses, after which the lock lifts. A fake `claude` on PATH plays the model; no live calls.
//!
//! The fake answers the audit prompt with one finding per framed file and the fix prompt with
//! one fix per finding. Its calibration answer is malformed while a flag file exists, so the
//! first job ends with a failed calibration part; the flag is removed before the resume. While a
//! second flag file exists its calibration call hangs, so a test can end a job in the middle of
//! the run.

use super::*;
use axum::body::Body;
use axum::extract::Query;
use axum::http::Request;
use http_body_util::BodyExt;

pub(crate) const FAKE_CLAUDE: &str = r#"#!/usr/bin/env python3
import json, os, re, sys, time
args = sys.argv[1:]
# The run's pre-flight reads the Claude Code version before any model call; it is not a call.
if args == ["--version"]:
    print(os.environ.get("FAKE_VERSION", "2.1.321 (Claude Code)"))
    sys.exit(0)
# The system prompt is a private file named by --system-prompt-file (it is too big for argv).
system = ""
if "--system-prompt-file" in args:
    with open(args[args.index("--system-prompt-file") + 1]) as f:
        system = f.read()
if os.environ.get("CAMERATA_FAKE_WARM"):
    sys.exit(0)
# The prompt arrives on stdin (`claude -p` with no prompt argument). Read after the warm-up exit: a
# warm-up run has the test harness's stdin, which never ends.
prompt = sys.stdin.read() if "-p" in args else ""
def note(stage):
    drop = os.environ.get("FAKE_DROP_STAGE_FILE", "")
    if drop and os.path.exists(drop) and open(drop).read().strip() == stage:
        log = os.environ.get("FAKE_LOG")
        if log:
            with open(log, "a") as f:
                f.write("dropped " + stage + "\n")
        sys.stderr.write("API Error: Unable to connect to API (ECONNREFUSED): connection refused\\n")
        sys.exit(1)
    down = os.environ.get("FAKE_503_STAGE_FILE", "")
    if down and os.path.exists(down) and open(down).read().strip() == stage:
        sys.stderr.write("API Error: 503 Service Unavailable\\n")
        sys.exit(1)
    log = os.environ.get("FAKE_LOG")
    if log:
        with open(log, "a") as f:
            f.write(stage + "\n")
labels = re.findall(r'^<<<UNTRUSTED \S+ "([^"]*)">>>$', prompt, re.M)
if "CONFORMANCE audit" in system:
    note("audit")
    findings = [
        {"path": p, "line": 1, "severity": "medium", "rule": "unchecked-input",
         "title": "Input is not checked in " + p, "code": "// FIXTURE",
         "detail": p + " passes input on without checking it."}
        for p in labels if p != "repo map"
    ]
    out = json.dumps({"findings": findings, "proposed_rules": [], "needs_files": []})
elif "first reviewer of an automated audit" in system:
    note("calibration")
    hang = os.environ.get("FAKE_CALIBRATION_HANG", "")
    if hang and os.path.exists(hang):
        # The call never answers: the test ends the job while this is in flight.
        with open(hang + ".pid", "w") as f:
            f.write(str(os.getpid()))
        time.sleep(600)
    flag = os.environ.get("FAKE_CALIBRATION_DOWN", "")
    if flag and os.path.exists(flag):
        out = "I cannot calibrate these findings right now."
    else:
        out = json.dumps({"severity": "medium", "real": "yes", "reason": "checked",
                          "effort": "low"})
elif "architect's first reader of this rule group" in system:
    note("group_review")
    model_log = os.environ.get("FAKE_MODEL_LOG")
    if model_log:
        with open(model_log, "a") as f:
            f.write("group_review " + args[args.index("--model") + 1] + "\n")
    gr_flag = os.environ.get("FAKE_GROUP_REVIEW_DOWN", "")
    idx = [int(m) for m in re.findall(r'^(\d+): ', prompt, re.M)]
    if gr_flag and os.path.exists(gr_flag) and open(gr_flag).read().strip() == "unavailable":
        sys.stderr.write("API Error: 503 Service Unavailable\\n")
        sys.exit(1)
    elif gr_flag and os.path.exists(gr_flag) and open(gr_flag).read().strip() == "transport":
        sys.stderr.write("API Error: Unable to connect to API (ECONNREFUSED): connection refused\\n")
        sys.exit(1)
    elif gr_flag and os.path.exists(gr_flag):
        out = "I cannot review this group right now."
    else:
        out = json.dumps({"summary": "The fixture's sites share one cause.",
                          "subgroups": [{"label": "All", "cause": "one shared cause", "summary": "One cause.", "members": idx}],
                          "outliers": [], "escalations": [], "disagreements": []})
elif "ONE concrete, codebase-specific fix" in system:
    note("fix")
    out = json.dumps({"fixes": [{"id": l[len("finding "):], "fix": "Check the input before it is used."}
                                for l in labels if l.startswith("finding ")]})
else:
    note("other")
    out = json.dumps({"findings": [], "proposed_rules": [], "needs_files": [], "verdicts": [],
                      "fixes": [], "recommendations": []})
print(json.dumps({"type": "result", "is_error": False, "result": out,
                  "total_cost_usd": 0.01,
                  "usage": {"input_tokens": 1000, "output_tokens": 100}}))
"#;

fn stage_fixture(dest: &std::path::Path) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/e2e_report_repo");
    fn copy(src: &std::path::Path, dest: &std::path::Path) {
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
    std::fs::write(dest.join(".gitignore"), "target/\nCargo.lock\n").unwrap();
    let g = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .current_dir(dest)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    };
    g(&["init", "-q", "-b", "main"]);
    g(&["config", "user.email", "resume-test@camerata.local"]);
    g(&["config", "user.name", "Resume Test"]);
    g(&["add", "."]);
    g(&["commit", "-q", "-m", "fixture"]);
}

pub(crate) async fn body_json(resp: Response) -> serde_json::Value {
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

/// Wait for the audit job `id` to leave `running`; the job's final state.
pub(crate) async fn finished(state: &AppState, id: &str) -> crate::jobs::JobState {
    let started = std::time::Instant::now();
    loop {
        let job = state.jobs.get(id).expect("the job exists");
        if job.status != "running" {
            return job;
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(300),
            "the job did not finish in five minutes"
        );
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
}

/// The fake `claude` of these rigs plays the engine's scan passes, and a new project runs the
/// agent finder, so the engine rigs choose the engine finder explicitly.
fn use_engine_finder(state: &AppState, project_id: &str) {
    let project = state.projects.get(project_id).unwrap();
    state
        .projects
        .set_review_settings(
            project_id,
            camerata_api_types::project::ReviewSettings {
                finder: camerata_api_types::project::ProjectFinder::Engine,
                ..project.review
            },
        )
        .unwrap()
        .unwrap();
}

fn stage_calls(log: &std::path::Path) -> Vec<String> {
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

pub(crate) fn audit_request() -> AuditReq {
    serde_json::from_value(serde_json::json!({
        "repos": ["acme/one"],
        "rules": [{
            "id": "unchecked-input",
            "directive": "Every input must be checked before it is used.",
        }],
        "mode": "parallel",
        "incremental": false,
        "run_ai_review": true,
        "run_deterministic": false,
    }))
    .unwrap()
}

/// A cockpit scan whose calibration part fails is saved as a run that locks the client export;
/// the plan endpoint names the part; the resume endpoint runs only that part through the shared
/// resume, and the lock lifts. The resumed scan sends no audit call again. Once complete, both
/// endpoints say so instead of starting anything.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_cockpit_scan_with_a_failed_part_resumes_through_the_endpoint_and_the_lock_lifts() {
    if !camerata_test_env::python3_on_path_for(
        "a_cockpit_scan_with_a_failed_part_resumes_through_the_endpoint",
    ) {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let bin = root.path().join("bin");
    let state_dir = root.path().join("state");
    let repo = root.path().join("repo");
    for d in [&bin, &state_dir, &repo] {
        std::fs::create_dir_all(d).unwrap();
    }
    {
        use std::os::unix::fs::PermissionsExt;
        let claude = bin.join("claude");
        std::fs::write(&claude, FAKE_CLAUDE).unwrap();
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
        let _ = std::process::Command::new(&claude)
            .env("CAMERATA_FAKE_WARM", "1")
            .status();
    }
    stage_fixture(&repo);
    let log = root.path().join("calls.log");
    let calibration_down = root.path().join("calibration-down");
    std::fs::write(&calibration_down, "down").unwrap();
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let _path = camerata_test_env::EnvGuard::set("PATH", &path);
    let _state_dir = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", &state_dir);
    let _dep = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let _semgrep =
        camerata_test_env::EnvGuard::set(crate::scan_tools::DISABLE_SEMGREP_ENV_VAR, "1");
    let _log = camerata_test_env::EnvGuard::set("FAKE_LOG", &log);
    let _down = camerata_test_env::EnvGuard::set("FAKE_CALIBRATION_DOWN", &calibration_down);
    // As the kill tests run the command line: no warm-up calls and no detail regeneration step,
    // so the fake answers the audit, calibration and fix prompts only.
    let _efficiency = camerata_test_env::EnvGuard::set(
        crate::efficiency::EFFICIENCY_ENV,
        "terse_output=off,warm_schedule=off",
    );

    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = state
        .projects
        .create("Resume", vec!["acme/one".to_string()])
        .unwrap();
    use_engine_finder(&state, &project.id);
    state
        .projects
        .set_backend(&project.id, crate::project::ProjectBackend::Cli)
        .unwrap();
    state
        .projects
        .set_client_engagement(&project.id, false, false)
        .unwrap();
    state
        .settings
        .set_repo_path("acme/one", Some(repo.to_string_lossy().into_owned()));

    // ── The scan: the calibration answer is malformed, so that part fails ──────────────────
    let job_id = start_audit_job(&state, audit_request(), AuditJobOptions::default()).await;
    let job = finished(&state, &job_id).await;
    assert_eq!(job.status, "done", "{:?}", job.message);
    let first = state
        .get_last_scan(&project.id)
        .expect("the scan is the project's last scan");
    let run_id = first.run_id.clone().expect("the scan was saved as a run");
    assert!(
        !first.findings.is_empty(),
        "the fake audit answer gives one finding per file"
    );
    let failed: Vec<&crate::ai_audit::FailedPass> = first
        .failed_passes
        .iter()
        .filter(|f| !f.scope_note)
        .collect();
    assert!(
        failed.iter().any(|f| {
            (f.pass.contains("calibration") || f.pass.contains("estimation"))
                && f.class == crate::ai_audit::FailureClass::Content
        }),
        "the calibration part failed: {failed:?}"
    );
    let client = crate::report_export::ReportOptions {
        internal: false,
        ..Default::default()
    };
    assert!(
        crate::report_export::require_complete_run(&first, &client).is_err(),
        "a client export of the incomplete scan is refused"
    );
    let record = crate::run_store::read_record(&run_id).unwrap();
    assert_eq!(record.status, crate::run_store::RunStatus::Incomplete);
    assert_eq!(
        record.project_id.as_deref(),
        Some(project.id.as_str()),
        "a scan started from the cockpit records the project it was started in"
    );
    // The app's scan job records the wall-clock segment of its session (run figures).
    let first_segments = record.segments.clone();
    assert_eq!(first_segments.len(), 1, "{first_segments:?}");
    assert!(first_segments[0].finished_unix_ms >= first_segments[0].started_unix_ms);
    let audit_calls_before = stage_calls(&log).iter().filter(|s| *s == "audit").count();
    assert!(audit_calls_before > 0);

    // ── GET /api/inspections/:id/plan: what remains, and no refusal ───────────────────────────────
    let plan = run_resume_plan(State(state.clone()), Path(run_id.clone()))
        .await
        .into_response();
    assert_eq!(plan.status(), StatusCode::OK);
    let plan = body_json(plan).await;
    assert!(plan["refusal"].is_null(), "{plan}");
    assert_eq!(plan["state"], "incomplete", "{plan}");
    // The plan carries the limit the run was saved with (null when it had none), which the
    // confirmation prefills.
    assert!(plan.get("saved_limit_usd").is_some(), "{plan}");
    let remaining: Vec<String> = plan["estimate"]["remaining"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert!(
        remaining.iter().any(|r| r.contains("calibration")),
        "the calibration part (recorded under its pass name) is remaining: {remaining:?}"
    );
    assert!(
        !remaining.iter().any(|r| r.contains("AI scan")),
        "the audit part is done and is not remaining: {remaining:?}"
    );

    // A raised limit is honoured only for a run the spend limit stopped: this one failed a part.
    let refused = run_resume_start(
        State(state.clone()),
        Path(run_id.clone()),
        Query(ResumeQuery {
            max_cost_usd: Some(500.0),
        }),
    )
    .await
    .into_response();
    assert_eq!(refused.status(), StatusCode::CONFLICT);
    let why = body_json(refused).await["error"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(why.contains("spend limit"), "{why}");

    // ── POST /api/inspections/:id/resume: the provider is back; only the failed part runs ────────
    std::fs::remove_file(&calibration_down).unwrap();
    let resume = run_resume_start(
        State(state.clone()),
        Path(run_id.clone()),
        Query(ResumeQuery::default()),
    )
    .await
    .into_response();
    assert_eq!(resume.status(), StatusCode::OK);
    let resume_job = body_json(resume).await["job_id"]
        .as_str()
        .unwrap()
        .to_string();
    let job = finished(&state, &resume_job).await;
    assert_eq!(job.status, "done", "{:?}", job.message);
    let second = state.get_last_scan(&project.id).unwrap();
    assert_eq!(second.run_id.as_deref(), Some(run_id.as_str()));
    assert!(
        second.incomplete_reasons().is_empty(),
        "{:?}",
        second.incomplete_reasons()
    );
    assert!(
        crate::report_export::require_complete_run(&second, &client).is_ok(),
        "the client export lock lifts"
    );
    assert_eq!(
        second.findings.len(),
        first.findings.len(),
        "the resumed scan has the findings of the first (the audit replies were replayed)"
    );
    let audit_calls_after = stage_calls(&log).iter().filter(|s| *s == "audit").count();
    assert_eq!(
        audit_calls_after, audit_calls_before,
        "the resume sent no audit call again"
    );
    let record = crate::run_store::read_record(&run_id).unwrap();
    assert_eq!(record.status, crate::run_store::RunStatus::Complete);
    assert_eq!(record.segments.len(), 2, "the resume appended a segment");
    assert_eq!(
        record.segments[0], first_segments[0],
        "the first segment is kept as it was"
    );

    // ── A complete run: the plan says so and the resume endpoint starts nothing ───────────
    let plan = body_json(
        run_resume_plan(State(state.clone()), Path(run_id.clone()))
            .await
            .into_response(),
    )
    .await;
    assert_eq!(plan["state"], "complete", "{plan}");
    assert!(
        plan["refusal"]
            .as_str()
            .is_some_and(|r| r.contains("already complete")),
        "{plan}"
    );
    let again = run_resume_start(
        State(state.clone()),
        Path(run_id.clone()),
        Query(ResumeQuery::default()),
    )
    .await
    .into_response();
    let again_job = body_json(again).await["job_id"]
        .as_str()
        .unwrap()
        .to_string();
    let job = finished(&state, &again_job).await;
    assert_eq!(job.status, "failed", "{:?}", job.message);
    assert!(
        job.message
            .as_deref()
            .unwrap_or_default()
            .contains("already complete"),
        "{:?}",
        job.message
    );
}

/// The fake `claude` of [`FAKE_CLAUDE`] with the rule fit judge added: it answers "no listed rule
/// fits" for every item, or an unreadable reply while the flag file named by `FAKE_JUDGE_DOWN`
/// exists.
fn fake_claude_with_judge() -> String {
    // The finder names its problem with an id of its own making (an `AI-` name).
    let named = FAKE_CLAUDE.replace(
        "\"rule\": \"unchecked-input\"",
        "\"rule\": \"AI-UNCHECKED-INPUT\"",
    );
    named.replace(
        "elif \"ONE concrete, codebase-specific fix\" in system:",
        r#"elif "You sort findings from a code audit" in system:
    note("rule_fit")
    judge_down = os.environ.get("FAKE_JUDGE_DOWN", "")
    if judge_down and os.path.exists(judge_down):
        out = "I cannot sort these."
    else:
        out = json.dumps({"items": [{"n": int(n), "rule": None, "reason": "no listed rule fits"}
                                    for n in re.findall(r'^Item (\d+)$', prompt, re.M)]})
elif "ONE concrete, codebase-specific fix" in system:"#,
    )
}

/// #712: an app run held because the judge could not be asked names the resume (not the command
/// line's recheck, which refuses an app run), the resume shows its estimate first, asks the judge
/// again, and ends with the hold cleared and every id judged.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_resumed_app_run_held_for_ids_not_judged_ends_with_the_hold_cleared_and_every_id_judged()
{
    if !camerata_test_env::python3_on_path_for("a_resumed_app_run_held_for_ids_not_judged") {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let bin = root.path().join("bin");
    let state_dir = root.path().join("state");
    let repo = root.path().join("repo");
    for d in [&bin, &state_dir, &repo] {
        std::fs::create_dir_all(d).unwrap();
    }
    {
        use std::os::unix::fs::PermissionsExt;
        let claude = bin.join("claude");
        std::fs::write(&claude, fake_claude_with_judge()).unwrap();
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
        let _ = std::process::Command::new(&claude)
            .env("CAMERATA_FAKE_WARM", "1")
            .status();
    }
    stage_fixture(&repo);
    let log = root.path().join("calls.log");
    let judge_down = root.path().join("judge-down");
    std::fs::write(&judge_down, "down").unwrap();
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let _path = camerata_test_env::EnvGuard::set("PATH", &path);
    let _state_dir = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", &state_dir);
    let _dep = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let _semgrep =
        camerata_test_env::EnvGuard::set(crate::scan_tools::DISABLE_SEMGREP_ENV_VAR, "1");
    let _log = camerata_test_env::EnvGuard::set("FAKE_LOG", &log);
    let _down = camerata_test_env::EnvGuard::set("FAKE_JUDGE_DOWN", &judge_down);
    let _efficiency = camerata_test_env::EnvGuard::set(
        crate::efficiency::EFFICIENCY_ENV,
        "terse_output=off,warm_schedule=off",
    );

    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = state
        .projects
        .create("Resume", vec!["acme/one".to_string()])
        .unwrap();
    use_engine_finder(&state, &project.id);
    state
        .projects
        .set_backend(&project.id, crate::project::ProjectBackend::Cli)
        .unwrap();
    state
        .projects
        .set_client_engagement(&project.id, false, false)
        .unwrap();
    state
        .settings
        .set_repo_path("acme/one", Some(repo.to_string_lossy().into_owned()));

    // ── The scan: the judge cannot be asked, so its ids are not judged and the run is held ────
    let job_id = start_audit_job(&state, audit_request(), AuditJobOptions::default()).await;
    let job = finished(&state, &job_id).await;
    assert_eq!(job.status, "done", "{:?}", job.message);
    let first = state.get_last_scan(&project.id).unwrap();
    let run_id = first.run_id.clone().expect("the scan was saved as a run");
    let not_judged = crate::rule_fit::not_judged_ids(&first);
    assert!(
        !not_judged.is_empty(),
        "the finder's ids are not judged: {:?} {:?}",
        first
            .findings
            .iter()
            .map(|f| f.rule_id.clone())
            .collect::<Vec<_>>(),
        first.ledger.rule_fit()
    );
    let hold = first
        .incomplete_reasons()
        .into_iter()
        .find(|r| r.contains(crate::rule_fit::HOLD_REASON_WORDS))
        .expect("the ids not judged hold the run");
    assert!(
        hold.contains("resume this inspection from the app (Run what remains)")
            && hold.contains("asks the judge again")
            && hold.contains("estimate before it runs"),
        "{hold}"
    );
    assert!(
        !hold.contains("--recheck-saved"),
        "the command line's recheck refuses an app run: {hold}"
    );
    let record = crate::run_store::read_record(&run_id).unwrap();
    assert!(
        record.incomplete_reasons.contains(&hold),
        "{:?}",
        record.incomplete_reasons
    );

    // ── The plan the app shows before the resume runs: what remains and what it costs ──────────
    let plan = run_resume_plan(State(state.clone()), Path(run_id.clone()))
        .await
        .into_response();
    let plan = body_json(plan).await;
    assert!(plan["refusal"].is_null(), "{plan}");
    assert_eq!(plan["state"], "incomplete", "{plan}");
    assert!(plan["estimate"]["usd"].is_number(), "{plan}");
    let owed = plan["estimate"]["calls_to_send_again"]
        .as_u64()
        .unwrap_or(0);
    let remaining = plan["estimate"]["remaining"].as_array().map_or(0, Vec::len);
    assert!(
        owed >= 1 || remaining >= 1,
        "the plan names the judge's work still owed: {plan}"
    );

    // ── The resume: the judge is back and is asked again ───────────────────────────────────
    std::fs::remove_file(&judge_down).unwrap();
    let judge_calls_before = stage_calls(&log)
        .iter()
        .filter(|s| *s == "rule_fit")
        .count();
    let resume = run_resume_start(
        State(state.clone()),
        Path(run_id.clone()),
        Query(ResumeQuery::default()),
    )
    .await
    .into_response();
    assert_eq!(resume.status(), StatusCode::OK);
    let resume_job = body_json(resume).await["job_id"]
        .as_str()
        .unwrap()
        .to_string();
    let job = finished(&state, &resume_job).await;
    assert_eq!(job.status, "done", "{:?}", job.message);
    let second = state.get_last_scan(&project.id).unwrap();
    assert!(
        crate::rule_fit::not_judged_ids(&second).is_empty(),
        "every id is judged"
    );
    let block = second.ledger.rule_fit();
    for id in &not_judged {
        assert!(
            block.of(id).is_some_and(|d| d.is_settled()),
            "{id}: {block:?}"
        );
    }
    assert!(
        second.incomplete_reasons().is_empty(),
        "the hold is cleared: {:?}",
        second.incomplete_reasons()
    );
    assert!(
        stage_calls(&log)
            .iter()
            .filter(|s| *s == "rule_fit")
            .count()
            > judge_calls_before,
        "the resume asked the judge again"
    );
    let record = crate::run_store::read_record(&run_id).unwrap();
    assert_eq!(record.status, crate::run_store::RunStatus::Complete);
    assert!(
        record.incomplete_reasons.is_empty(),
        "{:?}",
        record.incomplete_reasons
    );
}

/// The two endpoints on a run that does not exist: a plain 404 with the reason, no job.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_run_endpoints_answer_404_for_an_unknown_run() {
    let state_dir = tempfile::tempdir().unwrap();
    let _state_dir = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state_dir.path());
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let plan = run_resume_plan(State(state.clone()), Path("no-such-run".to_string()))
        .await
        .into_response();
    assert_eq!(plan.status(), StatusCode::NOT_FOUND);
    assert!(body_json(plan).await["error"]
        .as_str()
        .unwrap()
        .contains("no saved run"));
    let resume = run_resume_start(
        State(state.clone()),
        Path("no-such-run".to_string()),
        Query(ResumeQuery::default()),
    )
    .await
    .into_response();
    assert_eq!(resume.status(), StatusCode::NOT_FOUND);
}

async fn get_json(app: axum::Router, uri: &str) -> (StatusCode, serde_json::Value) {
    use tower::ServiceExt;
    let resp = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(uri)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    (status, body_json(resp).await)
}

/// A cockpit run of `dir` named `name`, as the scan job would save it, not finished.
fn saved_cockpit_run(
    name: &str,
    dir: &std::path::Path,
    args: serde_json::Value,
) -> Arc<crate::run_store::RunStore> {
    use crate::run_store as rs;
    rs::RunStore::create(rs::NewRun {
        pin: crate::run_store::engine_pin::EnginePin::for_run(None, &Default::default()),
        rules: None,
        project_key: "listing-test".to_string(),
        repos: vec![(name.to_string(), dir.to_path_buf())],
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
        },
        ai_scan_key: crate::scan_cache::AiScanKey::new("m", Some("m"), &[]),
        args,
        estimate_usd: None,
        include_alternatives: false,
        origin: rs::RunOrigin::Cockpit,
        restarted_from: None,
        project_id: None,
    })
    .unwrap()
}

/// A cockpit run of the repos `repos` (name and folder), started in `project_id` (`None` = saved
/// before runs recorded their project), not finished.
fn saved_cockpit_run_in(
    project_id: Option<&str>,
    repos: &[(&str, &std::path::Path)],
) -> Arc<crate::run_store::RunStore> {
    use crate::run_store as rs;
    rs::RunStore::create(rs::NewRun {
        pin: crate::run_store::engine_pin::EnginePin::for_run(None, &Default::default()),
        rules: None,
        project_key: "listing-test".to_string(),
        repos: repos
            .iter()
            .map(|(name, dir)| (name.to_string(), dir.to_path_buf()))
            .collect(),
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
        },
        ai_scan_key: crate::scan_cache::AiScanKey::new("m", Some("m"), &[]),
        args: serde_json::to_value(audit_request()).unwrap(),
        estimate_usd: None,
        include_alternatives: false,
        origin: rs::RunOrigin::Cockpit,
        restarted_from: None,
        project_id: project_id.map(str::to_string),
    })
    .unwrap()
}

/// The ids `GET /api/inspections?project_id=` lists for `project_id`.
async fn listed_ids(app: &axum::Router, project_id: &str) -> Vec<String> {
    let (status, body) = get_json(
        app.clone(),
        &format!("/api/inspections?project_id={project_id}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    body["inspections"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_string())
        .collect()
}

/// A saved cockpit inspection belongs to the project it was started in. Project X holds
/// [acme/one] and project Y holds [acme/one, acme/two]: Y's scan of acme/one alone is listed in Y
/// and not in X (the repos alone would offer it to both), and resuming it from X is refused in
/// words naming both projects, with no job started. A cockpit run saved before runs recorded a
/// project is placed by its repos only when exactly one project holds them all, and otherwise
/// listed nowhere (and refused), with the reason in the run listing the command line shows.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_saved_cockpit_inspection_is_listed_and_resumed_only_in_the_project_that_started_it() {
    let root = tempfile::tempdir().unwrap();
    let state_dir = root.path().join("state");
    let one = root.path().join("one");
    let two = root.path().join("two");
    for d in [&state_dir, &one, &two] {
        std::fs::create_dir_all(d).unwrap();
    }
    stage_fixture(&one);
    stage_fixture(&two);
    let _state_dir = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", &state_dir);

    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let x = state
        .projects
        .create("Client X", vec!["acme/one".to_string()])
        .unwrap();
    let y = state
        .projects
        .create(
            "Client Y",
            vec!["acme/one".to_string(), "acme/two".to_string()],
        )
        .unwrap();
    state
        .settings
        .set_repo_path("acme/one", Some(one.to_string_lossy().into_owned()));
    state
        .settings
        .set_repo_path("acme/two", Some(two.to_string_lossy().into_owned()));
    let app = router(state.clone());

    // Y scanned acme/one alone; X never did.
    let y_run = saved_cockpit_run_in(Some(&y.id), &[("acme/one", one.as_path())]).run_id();
    assert_eq!(listed_ids(&app, &y.id).await, vec![y_run.clone()]);
    assert!(
        listed_ids(&app, &x.id).await.is_empty(),
        "Y's inspection is not offered in X, though acme/one is one of X's repos"
    );

    // Resuming it from X is refused and starts nothing; the saved run is untouched.
    assert!(state.projects.set_active(&x.id));
    let refused = run_resume_start(
        State(state.clone()),
        Path(y_run.clone()),
        Query(ResumeQuery::default()),
    )
    .await
    .into_response();
    assert_eq!(refused.status(), StatusCode::CONFLICT);
    let body = body_json(refused).await;
    assert!(body["job_id"].is_null(), "no job was started: {body}");
    let why = body["error"].as_str().unwrap().to_string();
    assert!(
        why.contains("Client Y") && why.contains("Client X"),
        "the refusal names both projects: {why}"
    );
    assert_eq!(
        crate::run_store::read_record(&y_run).unwrap().attempt,
        1,
        "the refused resume did not touch the run"
    );
    // The plan ("what would Run what remains do") is refused from X the same way: a run is
    // previewed only in the project that started it. From Y it answers.
    let plan = run_resume_plan(State(state.clone()), Path(y_run.clone()))
        .await
        .into_response();
    assert_eq!(plan.status(), StatusCode::CONFLICT);
    let why = body_json(plan).await["error"].as_str().unwrap().to_string();
    assert!(
        why.contains("Client Y") && why.contains("Client X"),
        "the plan's refusal names both projects: {why}"
    );
    assert!(state.projects.set_active(&y.id));
    let plan = run_resume_plan(State(state.clone()), Path(y_run.clone()))
        .await
        .into_response();
    assert_eq!(plan.status(), StatusCode::OK);
    assert!(state.projects.set_active(&x.id));

    // An old cockpit run with no project id: acme/two is held by Y alone, so it is placed in Y.
    let old_two = saved_cockpit_run_in(None, &[("acme/two", two.as_path())]).run_id();
    assert!(listed_ids(&app, &y.id).await.contains(&old_two));
    assert!(!listed_ids(&app, &x.id).await.contains(&old_two));
    // acme/one is held by both projects: the old run is listed nowhere and says why in the run
    // listing the command line shows.
    let old_one = saved_cockpit_run_in(None, &[("acme/one", one.as_path())]).run_id();
    assert!(!listed_ids(&app, &x.id).await.contains(&old_one));
    assert!(!listed_ids(&app, &y.id).await.contains(&old_one));
    let runs = crate::run_store::list_runs();
    let summary = runs.iter().find(|r| r.run_id == old_one).unwrap();
    assert!(
        summary
            .note
            .as_deref()
            .is_some_and(|n| n.contains("saved before runs recorded their project")),
        "{:?}",
        summary.note
    );
    // Neither project can resume it.
    for open in [&x.id, &y.id] {
        assert!(state.projects.set_active(open));
        let refused = run_resume_start(
            State(state.clone()),
            Path(old_one.clone()),
            Query(ResumeQuery::default()),
        )
        .await
        .into_response();
        assert_eq!(refused.status(), StatusCode::CONFLICT);
    }
    // A run that names its project has no such note.
    let named = runs.iter().find(|r| r.run_id == y_run).unwrap();
    assert_eq!(named.project_id.as_deref(), Some(y.id.as_str()));
    assert!(named.note.is_none());
}

/// A cockpit run's project id is read back from the record, and a record written before the field
/// existed reads as no project.
#[test]
#[serial_test::serial(process_env)]
fn a_run_record_without_a_project_id_reads_as_no_project() {
    let state_dir = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    stage_fixture(repo.path());
    let _state_dir = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state_dir.path());
    let named = saved_cockpit_run_in(Some("proj-1"), &[("acme/one", repo.path())]);
    let id = named.run_id();
    assert_eq!(
        crate::run_store::read_record(&id)
            .unwrap()
            .project_id
            .as_deref(),
        Some("proj-1")
    );
    let path = crate::run_store::runs_dir().join(&id).join("run.json");
    let mut json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    json.as_object_mut().unwrap().remove("project_id");
    std::fs::write(&path, json.to_string()).unwrap();
    assert_eq!(crate::run_store::read_record(&id).unwrap().project_id, None);
}

/// #566: an inspection run under its own state folder (`CAMERATA_STATE_DIR`) is listed and
/// previewed for resuming only while the server runs on that folder. A server on another folder
/// lists none of its runs and does not find it by id.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn resumes_find_only_the_runs_of_the_state_folder_the_server_runs_on() {
    let root = tempfile::tempdir().unwrap();
    let acme_state = root.path().join("acme-2026-state");
    let other_state = root.path().join("dev-state");
    let repo = root.path().join("repo");
    for d in [&acme_state, &other_state, &repo] {
        std::fs::create_dir_all(d).unwrap();
    }
    stage_fixture(&repo);

    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = state
        .projects
        .create("acme-isolated", vec!["acme/one".to_string()])
        .unwrap();
    state
        .settings
        .set_repo_path("acme/one", Some(repo.to_string_lossy().into_owned()));
    let app = router(state.clone());
    let listing = format!("/api/inspections?project_id={}", project.id);

    let run_id = {
        let _acme = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", &acme_state);
        let id = saved_cockpit_run_in(Some(&project.id), &[("acme/one", &repo)]).run_id();
        let (_, body) = get_json(app.clone(), &listing).await;
        let ids: Vec<&str> = body["inspections"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|r| r["id"].as_str())
            .collect();
        assert_eq!(ids, [id.as_str()], "its own folder lists the run: {body}");
        id
    };

    let _other = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", &other_state);
    let (status, body) = get_json(app.clone(), &listing).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["inspections"].as_array().unwrap().len(),
        0,
        "another state folder lists none of its runs: {body}"
    );
    let (status, _) = get_json(app.clone(), &format!("/api/inspections/{run_id}/plan")).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "another state folder does not find the run by id"
    );
}

/// `GET /api/inspections` lists the open project's saved inspections with where each stands, a
/// live one is never offered for resuming, another project's runs are not listed, the plan and
/// resume live under the same namespace, and the two old `/api/runs/:id/...` paths still answer.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn the_inspections_endpoint_lists_the_open_projects_saved_runs() {
    let root = tempfile::tempdir().unwrap();
    let state_dir = root.path().join("state");
    let repo = root.path().join("repo");
    let other_repo = root.path().join("other");
    for d in [&state_dir, &repo, &other_repo] {
        std::fs::create_dir_all(d).unwrap();
    }
    stage_fixture(&repo);
    stage_fixture(&other_repo);
    let _state_dir = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", &state_dir);

    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = state
        .projects
        .create("Listing", vec!["acme/one".to_string()])
        .unwrap();
    state
        .settings
        .set_repo_path("acme/one", Some(repo.to_string_lossy().into_owned()));
    let app = router(state.clone());

    // Nothing saved yet.
    let (status, body) = get_json(app.clone(), "/api/inspections").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["project_id"], project.id.as_str());
    assert_eq!(body["inspections"].as_array().unwrap().len(), 0, "{body}");

    // One interrupted (its holder is gone), one live (still held), one of another project.
    let args = serde_json::to_value(audit_request()).unwrap();
    let interrupted_id = {
        let store = saved_cockpit_run("acme/one", &repo, args.clone());
        store.run_id()
    };
    let live = saved_cockpit_run("acme/one", &repo, args.clone());
    let live_id = live.run_id();
    let stranger = saved_cockpit_run("acme/elsewhere", &other_repo, args.clone());
    let stranger_id = stranger.run_id();

    let (status, body) = get_json(app.clone(), "/api/inspections").await;
    assert_eq!(status, StatusCode::OK);
    let listed = body["inspections"].as_array().unwrap();
    assert_eq!(listed.len(), 2, "only this project's runs: {body}");
    assert!(
        !listed.iter().any(|r| r["id"] == stranger_id.as_str()),
        "{body}"
    );
    let row = |id: &str| {
        listed
            .iter()
            .find(|r| r["id"] == id)
            .unwrap_or_else(|| panic!("{id} is listed: {body}"))
    };
    let interrupted = row(&interrupted_id);
    assert_eq!(interrupted["status"], "interrupted");
    assert_eq!(interrupted["resumable_here"], true);
    assert_eq!(interrupted["repos"][0], "acme/one");
    assert!(interrupted["remaining_parts"].as_u64().unwrap() > 0);
    assert!(interrupted["started"].is_string());
    assert!(interrupted["estimate_usd"].is_number());
    let live_row = row(&live_id);
    assert_eq!(live_row["status"], "live");
    assert_eq!(
        live_row["resumable_here"], false,
        "a running inspection is never offered"
    );

    // The plan and the resume answer under the namespace, and under the old paths.
    for prefix in ["/api/inspections", "/api/runs"] {
        let (status, plan) =
            get_json(app.clone(), &format!("{prefix}/{interrupted_id}/plan")).await;
        assert_eq!(status, StatusCode::OK, "{prefix}: {plan}");
        assert_eq!(plan["state"], "interrupted", "{prefix}: {plan}");
        let (status, _) = get_json(app.clone(), &format!("{prefix}/no-such-run/plan")).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{prefix}");
    }
    // A live inspection's plan refuses in plain words.
    let (_, plan) = get_json(app.clone(), &format!("/api/inspections/{live_id}/plan")).await;
    assert!(
        plan["refusal"]
            .as_str()
            .is_some_and(|r| r.contains("being worked on right now")),
        "{plan}"
    );
    drop((live, stranger));
}

/// What the findings of a scan are, without the fields that name the run (ids and times): the
/// content a reader would compare between two runs of the same code.
fn findings_content(report: &crate::onboard::ScanReport) -> Vec<serde_json::Value> {
    let mut rows: Vec<serde_json::Value> = report
        .findings
        .iter()
        .map(|f| serde_json::to_value(f).unwrap())
        .collect();
    rows.sort_by_key(|v| v.to_string());
    rows
}

/// Stop every fake `claude` still hanging in a calibration call: the pid it wrote is the one to
/// stop, so no test process outlives the test.
fn stop_hanging_claude(hang_flag: &std::path::Path) {
    let pid_file = std::path::PathBuf::from(format!("{}.pid", hang_flag.display()));
    if let Ok(pid) = std::fs::read_to_string(pid_file) {
        let _ = std::process::Command::new("kill").arg(pid.trim()).status();
    }
}

/// Zach's rule: "any interruption should cost minutes, never the run". A cockpit scan job whose
/// task dies mid-run (here: the runtime it ran on is shut down while a calibration call is in
/// flight, the way an app crash or a laptop dying ends it) is listed as Interrupted, the plan
/// offers the parts that remain, and "Run what remains" completes it with the findings an
/// uninterrupted job gives and no call repeated for a stored reply. While the job runs, the
/// listing says Live and never offers it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_cockpit_scan_killed_mid_run_is_interrupted_and_run_what_remains_completes_it() {
    if !camerata_test_env::python3_on_path_for(
        "a_cockpit_scan_killed_mid_run_is_interrupted_and_run_what_remains_completes_it",
    ) {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let bin = root.path().join("bin");
    let state_dir = root.path().join("state");
    let repo = root.path().join("repo");
    for d in [&bin, &state_dir, &repo] {
        std::fs::create_dir_all(d).unwrap();
    }
    {
        use std::os::unix::fs::PermissionsExt;
        let claude = bin.join("claude");
        std::fs::write(&claude, FAKE_CLAUDE).unwrap();
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
        let _ = std::process::Command::new(&claude)
            .env("CAMERATA_FAKE_WARM", "1")
            .status();
    }
    stage_fixture(&repo);
    let baseline_log = root.path().join("baseline-calls.log");
    let log = root.path().join("calls.log");
    let hang_flag = root.path().join("calibration-hangs");
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let _path = camerata_test_env::EnvGuard::set("PATH", &path);
    let _state_dir = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", &state_dir);
    let _dep = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let _semgrep =
        camerata_test_env::EnvGuard::set(crate::scan_tools::DISABLE_SEMGREP_ENV_VAR, "1");
    let _hang = camerata_test_env::EnvGuard::set("FAKE_CALIBRATION_HANG", &hang_flag);
    let _efficiency = camerata_test_env::EnvGuard::set(
        crate::efficiency::EFFICIENCY_ENV,
        "terse_output=off,warm_schedule=off",
    );

    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = state
        .projects
        .create("Killed", vec!["acme/one".to_string()])
        .unwrap();
    use_engine_finder(&state, &project.id);
    state
        .projects
        .set_backend(&project.id, crate::project::ProjectBackend::Cli)
        .unwrap();
    state
        .projects
        .set_client_engagement(&project.id, false, false)
        .unwrap();
    state
        .settings
        .set_repo_path("acme/one", Some(repo.to_string_lossy().into_owned()));
    let app = router(state.clone());

    // ── The uninterrupted job, for what a whole scan gives ────────────────────────────────
    let baseline = {
        let _log = camerata_test_env::EnvGuard::set("FAKE_LOG", &baseline_log);
        let job_id = start_audit_job(&state, audit_request(), AuditJobOptions::default()).await;
        let job = finished(&state, &job_id).await;
        assert_eq!(job.status, "done", "{:?}", job.message);
        state.get_last_scan(&project.id).expect("the baseline scan")
    };
    assert!(
        baseline.incomplete_reasons().is_empty(),
        "{:?}",
        baseline.failed_passes
    );
    assert!(!baseline.findings.is_empty());
    let baseline_audit_calls = stage_calls(&baseline_log)
        .iter()
        .filter(|s| *s == "audit")
        .count();
    assert!(baseline_audit_calls > 0);

    // ── The job that is killed: its calibration call hangs, then its runtime goes away ────
    // It starts just before midnight UTC on a fixed run clock (#780); the resume runs after it.
    std::fs::write(&hang_flag, "hang").unwrap();
    let _log = camerata_test_env::EnvGuard::set("FAKE_LOG", &log);
    let mut clock =
        camerata_test_env::EnvGuard::set(crate::run_clock::TEST_CLOCK_ENV, "2026-12-04T23:59:30Z");
    let job_runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let job_id = {
        let state = state.clone();
        job_runtime
            .spawn(async move {
                start_audit_job(&state, audit_request(), AuditJobOptions::default()).await
            })
            .await
            .unwrap()
    };
    let started = std::time::Instant::now();
    while !stage_calls(&log).iter().any(|s| s == "calibration") {
        assert!(
            started.elapsed() < std::time::Duration::from_secs(300),
            "the job never reached calibration: {:?}",
            state.jobs.get(&job_id).map(|j| j.message)
        );
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    let audit_calls_before_kill = stage_calls(&log).iter().filter(|s| *s == "audit").count();
    assert_eq!(audit_calls_before_kill, baseline_audit_calls);

    // While the job runs the listing says live and never offers it.
    let (_, listed) = get_json(app.clone(), "/api/inspections").await;
    let running: Vec<&serde_json::Value> = listed["inspections"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["status"] == "live")
        .collect();
    assert_eq!(running.len(), 1, "{listed}");
    assert_eq!(running[0]["resumable_here"], false, "{listed}");
    let run_id = running[0]["id"].as_str().unwrap().to_string();
    let (_, plan) = get_json(app.clone(), &format!("/api/inspections/{run_id}/plan")).await;
    assert!(
        plan["refusal"]
            .as_str()
            .is_some_and(|r| r.contains("being worked on right now")),
        "a live run's resume is refused: {plan}"
    );

    // The kill: every task of the job goes, and with them the run's lock.
    job_runtime.shutdown_background();
    let started = std::time::Instant::now();
    loop {
        let liveness = crate::run_store::liveness_of(&crate::run_store::runs_dir().join(&run_id));
        if liveness != crate::run_store::Liveness::Live {
            break;
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(60),
            "the killed job still holds its run's lock"
        );
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    stop_hanging_claude(&hang_flag);

    // ── Interrupted in the listing, with what remains and no refusal ──────────────────────
    let (_, listed) = get_json(app.clone(), "/api/inspections").await;
    let row = listed["inspections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == run_id.as_str())
        .unwrap_or_else(|| panic!("the killed run is listed: {listed}"));
    assert_eq!(row["status"], "interrupted", "{row}");
    assert_eq!(row["resumable_here"], true, "{row}");
    assert!(row["remaining_parts"].as_u64().unwrap() > 0, "{row}");
    let (_, plan) = get_json(app.clone(), &format!("/api/inspections/{run_id}/plan")).await;
    assert_eq!(plan["state"], "interrupted", "{plan}");
    assert!(plan["refusal"].is_null(), "{plan}");
    let remaining = plan["text"].as_str().unwrap();
    assert!(remaining.contains("calibration"), "{remaining}");
    assert_eq!(
        plan["estimate"]["calls_stored"].as_u64().unwrap() as usize,
        audit_calls_before_kill,
        "the audit replies are stored and will not be sent again: {remaining}"
    );
    assert_eq!(
        crate::run_store::read_record(&run_id).unwrap().status,
        crate::run_store::RunStatus::Running,
        "the record still says running: nothing finished it"
    );

    // ── Run what remains ──────────────────────────────────────────────────────────────────
    std::fs::remove_file(&hang_flag).unwrap();
    drop(clock);
    clock =
        camerata_test_env::EnvGuard::set(crate::run_clock::TEST_CLOCK_ENV, "2026-12-05T00:00:30Z");
    let resume = run_resume_start(
        State(state.clone()),
        Path(run_id.clone()),
        Query(ResumeQuery::default()),
    )
    .await
    .into_response();
    assert_eq!(resume.status(), StatusCode::OK);
    let resume_job = body_json(resume).await["job_id"]
        .as_str()
        .unwrap()
        .to_string();
    let job = finished(&state, &resume_job).await;
    assert_eq!(job.status, "done", "{:?}", job.message);
    let resumed = state.get_last_scan(&project.id).unwrap();
    assert_eq!(resumed.run_id.as_deref(), Some(run_id.as_str()));
    assert!(
        resumed.incomplete_reasons().is_empty(),
        "{:?}",
        resumed.incomplete_reasons()
    );
    assert_eq!(
        findings_content(&resumed),
        findings_content(&baseline),
        "the resumed job has the findings of the uninterrupted one"
    );
    let calls = stage_calls(&log);
    assert_eq!(
        calls.iter().filter(|s| *s == "audit").count(),
        audit_calls_before_kill,
        "no audit call was repeated for a stored reply: {calls:?}"
    );
    assert_eq!(
        calls.iter().filter(|s| *s == "fix").count(),
        stage_calls(&baseline_log)
            .iter()
            .filter(|s| *s == "fix")
            .count(),
        "the fix stage ran once, after the resume: {calls:?}"
    );
    let record = crate::run_store::read_record(&run_id).unwrap();
    assert_eq!(record.status, crate::run_store::RunStatus::Complete);
    // The inspection date (#780): the run's start, saved with it and kept by the resume after
    // midnight, is the one the report states.
    assert_eq!(
        record.inspection_started_at.as_deref(),
        Some("2026-12-04T23:59:30Z")
    );
    assert_eq!(
        resumed.provenance.inspection_started_at,
        record.inspection_started_at
    );
    assert_eq!(
        crate::report_export::generated_at_label(&resumed.provenance),
        "2026-12-04 23:59 UTC"
    );
    drop(clock);
    let (_, listed) = get_json(app, "/api/inspections").await;
    let row = listed["inspections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == run_id.as_str())
        .unwrap();
    assert_eq!(row["status"], "complete", "{row}");
    assert_eq!(row["resumable_here"], false, "{row}");
}

// ---- the kept group review model on a cockpit resume ----

/// A cockpit scan of the fixture whose group review part failed (the provider was down for it), and
/// the paths a test needs to resume it. The fake `claude` plays the model, so a test sees every
/// call in `log` and the model each group review call asked for in `model_log`.
struct InterruptedScan {
    _root: tempfile::TempDir,
    _guards: Vec<camerata_test_env::EnvGuard>,
    _dead_api: crate::api_base::DeadApiGuard,
    state: AppState,
    project_id: String,
    run_id: String,
    log: std::path::PathBuf,
    model_log: std::path::PathBuf,
    /// While this file exists the fake group review call fails.
    group_review_down: std::path::PathBuf,
    /// The file whose presence is the outage this scan ran under (the group review's, or the
    /// stage 503 file); removing it ends the outage.
    outage_flag: std::path::PathBuf,
    /// The first scan's final job state.
    job: crate::jobs::JobState,
}

async fn interrupted_scan() -> InterruptedScan {
    interrupted_scan_with("down").await
}

/// As [`interrupted_scan`], with the group review call failing the way `mode` says: `down` is a
/// reply that is not JSON, `transport` is a connection failure with no reply at all.
async fn interrupted_scan_with(mode: &str) -> InterruptedScan {
    scan_rig(mode, false).await
}

/// The same rig, with the project's finder set to the agent and no assumption about how the scan
/// ends (the fake `claude` plays the model for the engine's passes, not for the agent finder).
async fn interrupted_scan_with_finder() -> InterruptedScan {
    scan_rig("down", true).await
}

async fn scan_rig(mode: &str, agent_finder: bool) -> InterruptedScan {
    scan_rig_hooked(mode, agent_finder, None).await
}

/// Called with the app state and the job's id as soon as a rig's job is started.
type StartedHook<'a> = &'a (dyn Fn(&AppState, &str) + Sync);

/// The app of a rig before any scan: the fake `claude` on PATH, the fixture repository, one
/// internal project on the command line backend, and the outage `mode` names (see
/// [`interrupted_scan_with`] and [`scan_rig_hooked`]). The synchronous route's tests drive it
/// (`audit_endpoint_seam_tests`).
pub(crate) struct AppRig {
    pub(crate) root: tempfile::TempDir,
    pub(crate) guards: Vec<camerata_test_env::EnvGuard>,
    /// Every Anthropic API call of the rig goes to a local address that refuses it at once,
    /// naming the call (#887): a test that sets the API backend with a test key and whose
    /// refusal regressed fails in a second instead of waiting on the network.
    pub(crate) dead_api: crate::api_base::DeadApiGuard,
    pub(crate) state: AppState,
    pub(crate) project_id: String,
    /// One line per model call the fake answered (its stage), or `dropped <stage>`.
    pub(crate) log: std::path::PathBuf,
    pub(crate) model_log: std::path::PathBuf,
    pub(crate) group_review_down: std::path::PathBuf,
    pub(crate) outage_flag: std::path::PathBuf,
}

pub(crate) fn app_rig(mode: &str, agent_finder: bool) -> AppRig {
    let root = tempfile::tempdir().unwrap();
    let bin = root.path().join("bin");
    let state_dir = root.path().join("state");
    let repo = root.path().join("repo");
    for d in [&bin, &state_dir, &repo] {
        std::fs::create_dir_all(d).unwrap();
    }
    {
        use std::os::unix::fs::PermissionsExt;
        let claude = bin.join("claude");
        std::fs::write(&claude, FAKE_CLAUDE).unwrap();
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
        let _ = std::process::Command::new(&claude)
            .env("CAMERATA_FAKE_WARM", "1")
            .status();
    }
    stage_fixture(&repo);
    let log = root.path().join("calls.log");
    let model_log = root.path().join("models.log");
    // The calibration answer is fine here; the group review call is what is down.
    let group_review_down = root.path().join("group-review-down");
    // `stage503:<stage>` takes that stage's calls down with a 503 instead of the group review's.
    let stage_down = root.path().join("stage-503");
    // `drop:<stage>` drops that stage's connections (a transport failure) instead (#582).
    let stage_drop = root.path().join("stage-drop");
    let outage_flag = if let Some(stage) = mode.strip_prefix("stage503:") {
        std::fs::write(&stage_down, stage).unwrap();
        stage_down.clone()
    } else if let Some(stage) = mode.strip_prefix("drop:") {
        std::fs::write(&stage_drop, stage).unwrap();
        stage_drop.clone()
    } else {
        std::fs::write(&group_review_down, mode).unwrap();
        group_review_down.clone()
    };
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let guards = vec![
        camerata_test_env::EnvGuard::set("FAKE_GROUP_REVIEW_DOWN", &group_review_down),
        camerata_test_env::EnvGuard::set("FAKE_503_STAGE_FILE", &stage_down),
        camerata_test_env::EnvGuard::set("FAKE_DROP_STAGE_FILE", &stage_drop),
        camerata_test_env::EnvGuard::set("PATH", &path),
        camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", &state_dir),
        camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1"),
        camerata_test_env::EnvGuard::set(crate::scan_tools::DISABLE_SEMGREP_ENV_VAR, "1"),
        camerata_test_env::EnvGuard::set("FAKE_LOG", &log),
        camerata_test_env::EnvGuard::set("FAKE_MODEL_LOG", &model_log),
        camerata_test_env::EnvGuard::set(
            crate::efficiency::EFFICIENCY_ENV,
            "terse_output=off,warm_schedule=off",
        ),
        // Anything that would leave the machine goes to a closed local port instead.
        camerata_test_env::EnvGuard::set("HTTPS_PROXY", "http://127.0.0.1:9"),
        camerata_test_env::EnvGuard::set("ALL_PROXY", "http://127.0.0.1:9"),
    ];
    let dead_api = crate::api_base::DeadApiGuard::set();
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = state
        .projects
        .create("Resume", vec!["acme/one".to_string()])
        .unwrap();
    state
        .projects
        .set_backend(&project.id, crate::project::ProjectBackend::Cli)
        .unwrap();
    state
        .projects
        .set_client_engagement(&project.id, false, false)
        .unwrap();
    state
        .settings
        .set_repo_path("acme/one", Some(repo.to_string_lossy().into_owned()));
    // A new project runs the agent finder; the engine rigs choose the engine explicitly.
    {
        let project = state.projects.get(&project.id).unwrap();
        state
            .projects
            .set_review_settings(
                &project.id,
                camerata_api_types::project::ReviewSettings {
                    finder: if agent_finder {
                        camerata_api_types::project::ProjectFinder::Agent
                    } else {
                        camerata_api_types::project::ProjectFinder::Engine
                    },
                    ..project.review
                },
            )
            .unwrap()
            .unwrap();
    }
    AppRig {
        root,
        guards,
        dead_api,
        state,
        project_id: project.id,
        log,
        model_log,
        group_review_down,
        outage_flag,
    }
}

/// [`scan_rig`], calling `started` with the job's id as soon as the job is started (before it
/// finishes). A hooked rig makes no assumption about how the scan ends.
async fn scan_rig_hooked(
    mode: &str,
    agent_finder: bool,
    started: Option<StartedHook<'_>>,
) -> InterruptedScan {
    let AppRig {
        root,
        guards,
        dead_api,
        state,
        project_id,
        log,
        model_log,
        group_review_down,
        outage_flag,
    } = app_rig(mode, agent_finder);
    let job_id = start_audit_job(&state, audit_request(), AuditJobOptions::default()).await;
    if let Some(started) = started {
        started(&state, &job_id);
    }
    let job = finished(&state, &job_id).await;
    if agent_finder || started.is_some() {
        // Whatever the job's status, the run's folder is the only one in the state folder.
        let run_id = std::fs::read_dir(crate::run_store::runs_dir())
            .expect("the scan made a run folder")
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .next()
            .expect("the scan saved a run");
        return InterruptedScan {
            _root: root,
            _guards: guards,
            _dead_api: dead_api,
            state,
            project_id,
            run_id,
            log,
            model_log,
            group_review_down,
            outage_flag,
            job,
        };
    }
    assert_eq!(job.status, "done", "{:?}", job.message);
    let first = state.get_last_scan(&project_id).unwrap();
    let run_id = first.run_id.clone().expect("the scan was saved as a run");
    assert_eq!(
        crate::run_store::read_record(&run_id).unwrap().status,
        crate::run_store::RunStatus::Incomplete
    );
    InterruptedScan {
        _root: root,
        _guards: guards,
        _dead_api: dead_api,
        state,
        project_id,
        run_id,
        log,
        model_log,
        group_review_down,
        outage_flag,
        job,
    }
}

/// Rewrite the saved record of `run_id` the way an earlier build, or a hand edit, could have
/// left it.
fn patch_saved_run(run_id: &str, patch: impl FnOnce(&mut serde_json::Value)) {
    let path = crate::run_store::runs_dir().join(run_id).join("run.json");
    let mut value: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).expect("the record is JSON");
    patch(&mut value);
    std::fs::write(&path, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
}

/// A client engagement checks the group review model a cockpit resume keeps. A run recorded on
/// `vendor/x` (started as the maintainer's own development) resumed in a project that is now a
/// client engagement on the API is refused before any model call.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_cockpit_resume_is_refused_when_the_kept_group_review_model_is_not_allowed_for_client_work(
) {
    if !camerata_test_env::python3_on_path_for("a_cockpit_resume_is_refused_when_the_kept_group") {
        return;
    }
    let rig = interrupted_scan().await;
    patch_saved_run(&rig.run_id, |v| {
        v["models"]["group_review"] = serde_json::json!("vendor/x");
        v["models"]["backend"] = serde_json::json!("api");
    });
    // The project is a client engagement on the API now, with a key (a test value that never
    // leaves the machine).
    rig.state
        .credential_store
        .set(crate::credentials::ANTHROPIC_API_KEY, "sk-ant-test-value")
        .unwrap();
    rig.state
        .projects
        .set_backend(&rig.project_id, crate::project::ProjectBackend::Api)
        .unwrap();
    rig.state
        .projects
        .set_client_engagement(&rig.project_id, true, false)
        .unwrap();
    std::fs::remove_file(&rig.group_review_down).unwrap();
    let calls_before = stage_calls(&rig.log).len();
    let segments_before = crate::run_store::read_record(&rig.run_id).unwrap().segments;

    let resume = run_resume_start(
        State(rig.state.clone()),
        Path(rig.run_id.clone()),
        Query(ResumeQuery::default()),
    )
    .await
    .into_response();
    assert_eq!(resume.status(), StatusCode::OK);
    let job_id = body_json(resume).await["job_id"]
        .as_str()
        .unwrap()
        .to_string();
    let job = finished(&rig.state, &job_id).await;
    assert_eq!(
        job.status, "failed",
        "a client engagement must not send client code to the kept model: {:?}",
        job.message
    );
    let why = job.message.clone().unwrap_or_default();
    assert!(why.contains("client engagement"), "{why}");
    assert!(why.contains("vendor/x"), "{why}");
    // #885: a model refusal still carries the app's model fix, once, at the end.
    assert!(why.ends_with(&format!(" {APP_CLIENT_LOCK_FIX}")), "{why}");
    assert_eq!(why.matches(APP_CLIENT_LOCK_FIX).count(), 1, "{why}");
    assert_eq!(
        stage_calls(&rig.log).len(),
        calls_before,
        "no model call was made"
    );
    assert_eq!(
        crate::run_store::read_record(&rig.run_id).unwrap().segments,
        segments_before,
        "a refused resume leaves no segment of its own"
    );
}

/// The whole message a cockpit resume refused for the rule index shows (#885 round 2): the
/// reason, then the resume's own fix. The project's Rule index is already Off, or the project is
/// on the Engine finder, on this path (with it On the lock at the top of the job refuses first),
/// and the run keeps the setting it started with, so "set Rule index to Off" would be the wrong
/// advice; so would the app's model fix.
const COCKPIT_RESUME_RULE_INDEX_REFUSAL: &str = "This is a client engagement, so the agent \
     finder's rule index is refused: it is experimental and stays on internal runs until graded \
     runs show it finds as much as the whole checklist. Nothing was read and no model was called. \
     The run being resumed keeps the rule index it started with (on). Start a new inspection with \
     Rule index Off, or turn off Client engagement if this is your own development and not client \
     work.";

/// #885: an agent finder run started internal with the rule index on, resumed in a project that
/// is now a client engagement with Rule index Off, is refused with the rule index reason and the
/// resume's own fix only. The models are all Anthropic API models, so the app's model fix ("set
/// the backend to API and the audit and calibration models to Claude models") would be the wrong
/// advice.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_cockpit_resume_refused_for_the_rule_index_shows_only_that_refusals_fix() {
    if !camerata_test_env::python3_on_path_for("a_cockpit_resume_refused_for_the_rule_index") {
        return;
    }
    let rig = interrupted_scan_with_finder().await;
    patch_saved_run(&rig.run_id, |v| {
        v["models"]["finder_rule_index"] = serde_json::json!(true);
        v["models"]["backend"] = serde_json::json!("api");
    });
    rig.state
        .credential_store
        .set(crate::credentials::ANTHROPIC_API_KEY, "sk-ant-test-value")
        .unwrap();
    rig.state
        .projects
        .set_backend(&rig.project_id, crate::project::ProjectBackend::Api)
        .unwrap();
    rig.state
        .projects
        .set_client_engagement(&rig.project_id, true, false)
        .unwrap();
    std::fs::remove_file(&rig.outage_flag).unwrap();
    let calls_before = stage_calls(&rig.log).len();
    let segments_before = crate::run_store::read_record(&rig.run_id).unwrap().segments;

    let job = resume_job(&rig).await;
    assert_eq!(job.status, "failed", "{:?}", job.message);
    assert_eq!(
        job.message.as_deref(),
        Some(COCKPIT_RESUME_RULE_INDEX_REFUSAL),
        "the resume's own rule index fix, and nothing else"
    );
    assert!(
        !rig.state
            .projects
            .get(&rig.project_id)
            .unwrap()
            .review
            .finder_rule_index,
        "the project's Rule index is Off on this path"
    );
    assert_eq!(
        stage_calls(&rig.log).len(),
        calls_before,
        "no model call was made"
    );
    assert_eq!(
        crate::run_store::read_record(&rig.run_id).unwrap().segments,
        segments_before,
        "a refused resume leaves no segment of its own"
    );
}

/// A client engagement run resumed from the cockpit while the test clock is set is refused: the
/// finish (the date version 1 is sealed by) would read the test clock, not this computer's
/// clock (#780). The job fails with the plain sentence and the saved run is not touched.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_cockpit_resume_of_a_client_run_is_refused_while_the_test_clock_is_set() {
    if !camerata_test_env::python3_on_path_for("a_cockpit_resume_of_a_client_run_is_refused") {
        return;
    }
    let rig = interrupted_scan().await;
    patch_saved_run(&rig.run_id, |v| {
        v["models"]["backend"] = serde_json::json!("api");
    });
    // A client engagement on the API with a key (a test value that never leaves the machine),
    // so the only thing left to refuse is the test clock.
    rig.state
        .credential_store
        .set(crate::credentials::ANTHROPIC_API_KEY, "sk-ant-test-value")
        .unwrap();
    rig.state
        .projects
        .set_backend(&rig.project_id, crate::project::ProjectBackend::Api)
        .unwrap();
    rig.state
        .projects
        .set_client_engagement(&rig.project_id, true, false)
        .unwrap();
    std::fs::remove_file(&rig.group_review_down).unwrap();
    let record_path = crate::run_store::runs_dir()
        .join(&rig.run_id)
        .join("run.json");
    let before = std::fs::read(&record_path).unwrap();
    let calls_before = stage_calls(&rig.log).len();

    let _clock =
        camerata_test_env::EnvGuard::set(crate::run_clock::TEST_CLOCK_ENV, "2026-12-05T00:00:30Z");
    let job = resume_job(&rig).await;
    assert_eq!(
        job.status, "failed",
        "a client run must not resume on a test clock: {:?}",
        job.message
    );
    let why = job.message.clone().unwrap_or_default();
    assert!(why.contains("CAMERATA_TEST_CLOCK is set"), "{why}");
    assert_eq!(
        std::fs::read(&record_path).unwrap(),
        before,
        "a refused resume leaves run.json byte for byte as it was"
    );
    assert_eq!(
        stage_calls(&rig.log).len(),
        calls_before,
        "no model call was made"
    );
}

/// The group review calls the fake `claude` answered, as the models they asked for.
fn group_review_models(model_log: &std::path::Path) -> Vec<String> {
    std::fs::read_to_string(model_log)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.strip_prefix("group_review "))
        .map(str::to_string)
        .collect()
}

/// Run what remains for `rig`'s run; the job's final state.
async fn resume_job(rig: &InterruptedScan) -> crate::jobs::JobState {
    let resume = run_resume_start(
        State(rig.state.clone()),
        Path(rig.run_id.clone()),
        Query(ResumeQuery::default()),
    )
    .await
    .into_response();
    assert_eq!(resume.status(), StatusCode::OK);
    let job_id = body_json(resume).await["job_id"]
        .as_str()
        .unwrap()
        .to_string();
    finished(&rig.state, &job_id).await
}

/// A run recorded on Fable 5.1, resumed in a project that has no pick of its own (it holds the
/// built-in default, Opus 5.5), asks Fable 5.1 for its group review and says so on the run.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_cockpit_resume_with_no_group_review_pick_stays_on_the_recorded_model_and_says_so() {
    if !camerata_test_env::python3_on_path_for("a_cockpit_resume_with_no_group_review_pick") {
        return;
    }
    let rig = interrupted_scan().await;
    patch_saved_run(&rig.run_id, |v| {
        v["models"]["group_review"] = serde_json::json!("claude-fable-5-1");
    });
    std::fs::remove_file(&rig.group_review_down).unwrap();
    let asked_before = group_review_models(&rig.model_log).len();
    let job = resume_job(&rig).await;
    assert_eq!(job.status, "done", "{:?}", job.message);
    let asked = group_review_models(&rig.model_log);
    assert!(
        asked.len() > asked_before,
        "the resume asked the group reviewer"
    );
    for model in &asked[asked_before..] {
        assert_eq!(model, "claude-fable-5-1");
    }
    let notice = "Group review stays on claude-fable-5-1, the model this run started with.";
    let record = crate::run_store::read_record(&rig.run_id).unwrap();
    assert_eq!(
        record.notes.iter().filter(|n| n.as_str() == notice).count(),
        1,
        "{:?}",
        record.notes
    );
}

/// A project whose saved group review model differs from the one the run started on is an
/// explicit different pick: the resume is refused before any model call.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_cockpit_resume_with_a_different_group_review_pick_is_refused() {
    if !camerata_test_env::python3_on_path_for("a_cockpit_resume_with_a_different_group_review") {
        return;
    }
    let rig = interrupted_scan().await;
    patch_saved_run(&rig.run_id, |v| {
        v["models"]["group_review"] = serde_json::json!("claude-fable-5-1");
    });
    rig.state
        .projects
        .set_review_settings(
            &rig.project_id,
            camerata_api_types::project::ReviewSettings {
                group_review_model: "claude-fable-5-2".to_string(),
                finder: camerata_api_types::project::ProjectFinder::Engine,
                ..camerata_api_types::project::ReviewSettings::default()
            },
        )
        .expect("the project exists")
        .expect("the setting is accepted");
    std::fs::remove_file(&rig.group_review_down).unwrap();
    let calls_before = stage_calls(&rig.log).len();
    let job = resume_job(&rig).await;
    assert_eq!(job.status, "failed", "{:?}", job.message);
    let why = job.message.clone().unwrap_or_default();
    assert!(
        why.contains("claude-fable-5-1") && why.contains("claude-fable-5-2"),
        "{why}"
    );
    assert_eq!(
        stage_calls(&rig.log).len(),
        calls_before,
        "no model call was made"
    );
}

/// The version check follows the kept group review model: a run recorded on a model with no
/// minimum resumes on an old Claude Code even though the project's current default model needs a
/// newer one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_cockpit_resume_checks_the_version_for_the_kept_group_review_model() {
    if !camerata_test_env::python3_on_path_for("a_cockpit_resume_checks_the_version_for_the_kept") {
        return;
    }
    let rig = interrupted_scan().await;
    patch_saved_run(&rig.run_id, |v| {
        v["models"]["group_review"] = serde_json::json!("claude-fable-5-1");
    });
    std::fs::remove_file(&rig.group_review_down).unwrap();
    let _old = camerata_test_env::EnvGuard::set("FAKE_VERSION", "2.1.285 (Claude Code)");
    let job = resume_job(&rig).await;
    assert_eq!(job.status, "done", "{:?}", job.message);
}

/// A resume whose kept group review model needs a newer Claude Code than the one installed is
/// refused before any model call.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_cockpit_resume_on_a_kept_model_needing_a_newer_claude_code_is_refused() {
    if !camerata_test_env::python3_on_path_for("a_cockpit_resume_on_a_kept_model_needing") {
        return;
    }
    let rig = interrupted_scan().await;
    patch_saved_run(&rig.run_id, |v| {
        v["models"]["group_review"] = serde_json::json!("claude-fable-5-2");
    });
    std::fs::remove_file(&rig.group_review_down).unwrap();
    let _old = camerata_test_env::EnvGuard::set("FAKE_VERSION", "2.1.285 (Claude Code)");
    let calls_before = stage_calls(&rig.log).len();
    let job = resume_job(&rig).await;
    assert_eq!(job.status, "failed", "{:?}", job.message);
    let why = job.message.clone().unwrap_or_default();
    assert!(why.contains("2.1.285") && why.contains("2.1.290"), "{why}");
    assert_eq!(stage_calls(&rig.log).len(), calls_before, "no model call");
}

/// Run to completion: a connection failure on the group review call ends the scan in bounded
/// time with the run incomplete, never hung. (Seen 2026-11-16: the job sat in retries for more
/// than five minutes.)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_503_outage_on_the_group_review_ends_the_scan_in_bounded_time_as_a_failed_part() {
    group_review_outage_ends_in_bounded_time("unavailable").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_transport_outage_on_the_group_review_ends_the_scan_in_bounded_time_as_a_failed_part() {
    group_review_outage_ends_in_bounded_time("transport").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_503_outage_on_the_scan_ends_the_job_in_bounded_time() {
    group_review_outage_ends_in_bounded_time("stage503:audit").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_503_outage_on_calibration_ends_the_job_in_bounded_time() {
    group_review_outage_ends_in_bounded_time("stage503:calibration").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_503_outage_on_the_fix_stage_ends_the_job_in_bounded_time() {
    group_review_outage_ends_in_bounded_time("stage503:fix").await;
}

/// Records every wait a retry asks for and returns at once, so an outage test asserts the
/// WAITS (what the policy decided) instead of how long the machine took.
#[derive(Default)]
struct WaitRecorder {
    waits: std::sync::Mutex<Vec<std::time::Duration>>,
}

impl WaitRecorder {
    fn secs(&self) -> Vec<u64> {
        self.waits
            .lock()
            .unwrap()
            .iter()
            .map(std::time::Duration::as_secs)
            .collect()
    }
}

impl camerata_llm::Sleeper for WaitRecorder {
    fn sleep<'a>(
        &'a self,
        d: std::time::Duration,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
        self.waits.lock().unwrap().push(d);
        Box::pin(async {})
    }
}

/// Installs a [`WaitRecorder`] as the process sleeper and removes it again, panic or not.
struct RecorderGuard(Arc<WaitRecorder>);

impl RecorderGuard {
    fn install() -> Self {
        let recorder = Arc::new(WaitRecorder::default());
        camerata_llm::set_process_sleeper(Some(recorder.clone()));
        Self(recorder)
    }
}

impl Drop for RecorderGuard {
    fn drop(&mut self) {
        camerata_llm::set_process_sleeper(None);
    }
}

async fn group_review_outage_ends_in_bounded_time(mode: &str) {
    if !camerata_test_env::python3_on_path_for("a_transport_outage_on_the_group_review") {
        return;
    }
    let recorder = RecorderGuard::install();
    let rig = tokio::time::timeout(
        std::time::Duration::from_secs(120),
        interrupted_scan_with(mode),
    )
    .await
    .expect("the scan job hung on an outage (no end within 120 s)");
    assert_eq!(
        crate::run_store::read_record(&rig.run_id).unwrap().status,
        crate::run_store::RunStatus::Incomplete
    );
    // What the policy decided: it waited, each send spent no more than its 60 s budget on the
    // transport's quick retries (5, 20, 60 clipped to 35 for a 503; 2, 8, 30 for a lost
    // connection), and between sends the call waited the long network wait (#582: 30 seconds,
    // then 1, 2, 4 and 8 minutes), six sends and about fifteen minutes of network wait a call.
    let waits = recorder.0.secs();
    assert!(!waits.is_empty(), "the outage was retried: {waits:?}");
    let quick: &[u64] = if mode == "transport" {
        &[2, 8, 30]
    } else {
        &[5, 20, 35]
    };
    let network: Vec<u64> = crate::network_wait::NETWORK_WAIT_STEPS
        .iter()
        .map(std::time::Duration::as_secs)
        .collect();
    let allowed: Vec<u64> = quick
        .iter()
        .copied()
        .chain(network.iter().copied())
        .collect();
    for w in &waits {
        assert!(
            allowed.contains(w),
            "wait {w} is not a step of {allowed:?}: {waits:?}"
        );
    }
    let quick_per_send: u64 = quick.iter().sum();
    let per_call: u64 = quick_per_send * (network.len() as u64 + 1)
        + crate::network_wait::NETWORK_WAIT_TOTAL.as_secs();
    assert_eq!(
        waits.iter().sum::<u64>() % per_call,
        0,
        "every call ran its whole schedule and no more: {waits:?}"
    );
    assert!(
        waits.contains(quick.last().unwrap()),
        "the last step of the schedule was taken (a 503's is clipped to the 35 s left): {waits:?}"
    );
    assert!(
        waits.contains(network.last().unwrap()),
        "the whole network wait was taken before the call failed: {waits:?}"
    );
    // The failed part is listed, so a resume knows what to run.
    let scan = rig.state.get_last_scan(&rig.project_id).unwrap();
    assert!(
        scan.failed_passes.iter().any(|f| !f.scope_note),
        "the failed part is listed: {:?}",
        scan.failed_passes
    );
    // The outage ends and a resume finishes the run.
    std::fs::remove_file(&rig.outage_flag).unwrap();
    let job = resume_job(&rig).await;
    assert_eq!(job.status, "done", "{:?}", job.message);
    assert_eq!(
        crate::run_store::read_record(&rig.run_id).unwrap().status,
        crate::run_store::RunStatus::Complete
    );
}

// ---- a run keeps its finder for life, and a server scan on an agent project runs the agent ----

/// A run that started on the engine finder resumes on it even when the project's finder was
/// changed to the agent in between: the run says so once, records the engine, and builds no rooms.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_cockpit_resume_keeps_the_finder_the_run_started_with_and_says_so() {
    if !camerata_test_env::python3_on_path_for("a_cockpit_resume_keeps_the_finder_the_run") {
        return;
    }
    let rig = interrupted_scan().await;
    let project = rig.state.projects.get(&rig.project_id).unwrap();
    rig.state
        .projects
        .set_review_settings(
            &rig.project_id,
            camerata_api_types::project::ReviewSettings {
                finder: camerata_api_types::project::ProjectFinder::Agent,
                ..project.review
            },
        )
        .expect("the project exists")
        .expect("the setting is accepted");
    std::fs::remove_file(&rig.outage_flag).unwrap();
    let job = resume_job(&rig).await;
    assert_eq!(job.status, "done", "{:?}", job.message);
    let notice = "The finder stays on engine, the one this run started with.";
    let record = crate::run_store::read_record(&rig.run_id).unwrap();
    assert_eq!(
        record.notes.iter().filter(|n| n.as_str() == notice).count(),
        1,
        "{:?}",
        record.notes
    );
    assert_eq!(record.models.finder, "engine");
    assert!(
        !crate::run_store::runs_dir()
            .join(&rig.run_id)
            .join("finder-rooms")
            .exists(),
        "the engine finder builds no rooms"
    );
}

/// #787 round 2, must-fix 1: an agent finder run started with the rule index off resumes with
/// it off after the project's setting was turned on. The run says so once and records off, and
/// no room the resume builds holds rule files: its checklist is the whole list, so the pieces the
/// run stored (answered from the whole list) are checked the way they were answered.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_cockpit_resume_keeps_the_rule_index_setting_the_run_started_with() {
    if !camerata_test_env::python3_on_path_for("a_cockpit_resume_keeps_the_rule_index_setting") {
        return;
    }
    let rig = interrupted_scan_with_finder().await;
    assert!(
        !crate::run_store::read_record(&rig.run_id)
            .unwrap()
            .models
            .finder_rule_index
    );
    let project = rig.state.projects.get(&rig.project_id).unwrap();
    rig.state
        .projects
        .set_review_settings(
            &rig.project_id,
            camerata_api_types::project::ReviewSettings {
                finder_rule_index: true,
                ..project.review
            },
        )
        .expect("the project exists")
        .expect("the setting is accepted");
    let rooms = crate::run_store::runs_dir()
        .join(&rig.run_id)
        .join("finder-rooms");
    let _ = std::fs::remove_dir_all(&rooms);
    std::fs::remove_file(&rig.outage_flag).unwrap();
    let _ = resume_job(&rig).await;
    let notice = "The rule index stays off, the setting this run started with.";
    let record = crate::run_store::read_record(&rig.run_id).unwrap();
    assert_eq!(
        record.notes.iter().filter(|n| n.as_str() == notice).count(),
        1,
        "{:?}",
        record.notes
    );
    assert!(!record.models.finder_rule_index);
    let built: Vec<std::path::PathBuf> = std::fs::read_dir(&rooms)
        .unwrap_or_else(|e| panic!("the resume built no room in {}: {e}", rooms.display()))
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("room-"))
        })
        .collect();
    assert!(!built.is_empty(), "the resume built no room");
    for room in built {
        assert!(
            !room.join("_camerata/rules").exists(),
            "{} holds rule files",
            room.display()
        );
        let checklist =
            std::fs::read_to_string(room.join("_camerata/checklist.md")).unwrap_or_default();
        assert!(!checklist.contains("# Rule index"), "{checklist}");
    }
}

/// The one server scan with an agent project: the agent finder runs (its rooms are built in the
/// run's folder, with the setup the server built), not the engine's scan pass.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_server_scan_on_an_agent_project_runs_the_agent_finder() {
    if !camerata_test_env::python3_on_path_for("a_server_scan_on_an_agent_project") {
        return;
    }
    let rig = interrupted_scan_with_finder().await;
    let job = &rig.job;
    let message = job.message.clone().unwrap_or_default();
    assert!(!message.contains("needs a finder setup"), "{message}");
    if let Some(report) = rig.state.get_last_scan(&rig.project_id) {
        let err = report.ai_error.clone().unwrap_or_default();
        assert!(!err.contains("needs a finder setup"), "{err}");
    }
    let rooms = crate::run_store::runs_dir()
        .join(&rig.run_id)
        .join("finder-rooms");
    let made = std::fs::read_dir(&rooms)
        .unwrap_or_else(|e| panic!("{} was not made: {e}", rooms.display()))
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("room-"))
        .count();
    assert!(made >= 1, "no room was built in {}", rooms.display());
    assert!(
        !stage_calls(&rig.log).iter().any(|s| s == "audit"),
        "the engine's scan pass ran: {:?}",
        stage_calls(&rig.log)
    );
}

/// Outside review Part 1 item 4, route level: an agent finder scan, started from the app, stops
/// before any call or run spend when a rule file did not load, on both audit routes (the job and
/// the synchronous one), with the #816 start refusal naming the file. This rig is an internal project; the command line test
/// (`a_corrupt_rule_file_stops_every_agent_run_before_any_spend`) covers both kinds.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn an_agent_scan_stops_on_both_audit_routes_when_a_rule_file_did_not_load() {
    if !camerata_test_env::python3_on_path_for("an_agent_scan_stops_on_both_audit_routes") {
        return;
    }
    let corpus = tempfile::tempdir().unwrap();
    let dir = corpus.path().join("sec");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("sec-corrupt-1.toml"),
        "id = \"SEC-CORRUPT-1\"\n[[[ not toml",
    )
    .unwrap();
    let _corpus = camerata_test_env::EnvGuard::set("CAMERATA_CORPUS_PATH", corpus.path());
    let rig = app_rig("down", true);
    let job_id = start_audit_job(&rig.state, audit_request(), AuditJobOptions::default()).await;
    let job = finished(&rig.state, &job_id).await;
    let message = job.message.clone().unwrap_or_default();
    assert_eq!(job.status, "failed", "{message}");
    // #816: the start is refused, so no run folder exists.
    assert_eq!(
        std::fs::read_dir(crate::run_store::runs_dir()).map_or(0, |d| d.count()),
        0,
        "no run record may be created"
    );
    assert!(
        message.starts_with(crate::RULE_LIBRARY_REFUSAL_PREFIX)
            && message.contains("sec-corrupt-1.toml"),
        "{message}"
    );
    assert!(
        stage_calls(&rig.log).is_empty(),
        "no model call: {:?}",
        stage_calls(&rig.log)
    );
    let axum::Json(report) =
        onboard_audit(State(rig.state.clone()), axum::Json(audit_request())).await;
    let err = report.ai_blocked_reason.clone().unwrap_or_default();
    assert!(report.blocked, "{err}");
    assert!(
        err.starts_with(crate::RULE_LIBRARY_REFUSAL_PREFIX) && err.contains("sec-corrupt-1.toml"),
        "{err}"
    );
    assert!(
        stage_calls(&rig.log).is_empty(),
        "no model call: {:?}",
        stage_calls(&rig.log)
    );
}

#[test]
fn a_resume_with_a_limit_raises_the_saved_runs_spend_limit() {
    let saved: AuditReq =
        serde_json::from_value(serde_json::json!({ "max_cost_usd": 260.0 })).unwrap();
    let raised = ResumeQuery {
        max_cost_usd: Some(320.7),
    }
    .apply(saved);
    assert_eq!(raised.max_cost_usd, Some(320.7));
    let saved: AuditReq =
        serde_json::from_value(serde_json::json!({ "max_cost_usd": 260.0 })).unwrap();
    let kept = ResumeQuery::default().apply(saved);
    assert_eq!(
        kept.max_cost_usd,
        Some(260.0),
        "no limit sent keeps the saved one"
    );
}

#[test]
fn a_raised_limit_is_honoured_only_for_a_run_the_spend_limit_stopped() {
    let stopped = vec![
        "the spend limit stopped the run; 2 parts did not run and were never checked".to_string(),
    ];
    assert!(reasons_name_spend_limit(&stopped));
    let outage_or_limit = vec![
        "the spend limit or an outage stopped the run; 1 part did not run and was never checked"
            .to_string(),
    ];
    assert!(reasons_name_spend_limit(&outage_or_limit));
    let failed = vec!["1 part failed (a/b, calibration)".to_string()];
    assert!(!reasons_name_spend_limit(&failed));
    assert!(!reasons_name_spend_limit(&[]));
    let outage = vec!["the run stopped because the model provider could not be reached; 1 part did not run and was never checked".to_string()];
    assert!(!reasons_name_spend_limit(&outage));

    // A stopped checkpoint in the run folder is the other way a run is a spend-limit stop.
    let dir = tempfile::tempdir().unwrap();
    assert!(!checkpoint_stopped(dir.path()));
    let cp = crate::cost_checkpoint::CostCheckpoint {
        stopped: true,
        ..Default::default()
    };
    std::fs::write(
        dir.path().join(crate::cost_checkpoint::CHECKPOINT_FILE),
        serde_json::to_vec(&cp).unwrap(),
    )
    .unwrap();
    assert!(checkpoint_stopped(dir.path()));
    let running = crate::cost_checkpoint::CostCheckpoint::default();
    std::fs::write(
        dir.path().join(crate::cost_checkpoint::CHECKPOINT_FILE),
        serde_json::to_vec(&running).unwrap(),
    )
    .unwrap();
    assert!(!checkpoint_stopped(dir.path()));
}

#[test]
fn a_limit_that_is_not_a_positive_number_is_the_smallest_limit_never_no_limit() {
    for bad in [f64::NAN, 0.0, -5.0, f64::INFINITY, f64::NEG_INFINITY] {
        let req: AuditReq =
            serde_json::from_value(serde_json::json!({ "max_cost_usd": null })).unwrap();
        let req = AuditReq {
            max_cost_usd: Some(bad),
            ..req
        };
        let controls = req.run_controls(None, None);
        assert_eq!(
            controls.max_cost_usd,
            Some(f64::MIN_POSITIVE),
            "{bad} must not remove the guard"
        );
    }
}

// ---- Agent activity rows of the stages after the scan ----

/// The group review shows in Agent activity on the saved background job path: its row is there
/// (blocked, with the reason, because the fake model is down for it) and nothing is left running.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_job_scan_shows_its_group_review_row_in_agent_activity() {
    if !camerata_test_env::python3_on_path_for("a_job_scan_shows_its_group_review_row") {
        return;
    }
    let rig = interrupted_scan().await;
    let rows = rig.state.transcripts.get(crate::SCAN_AUDIT_KEY);
    let review = rows
        .iter()
        .find(|r| r.role.starts_with("Group review ("))
        .unwrap_or_else(|| panic!("no group review row: {rows:#?}"));
    assert_eq!(review.status, "blocked", "{review:#?}");
    assert!(
        rows.iter().all(|r| r.status != "running"),
        "no row is left running when the scan ends: {rows:#?}"
    );
}

/// The same on the plain request path (`POST /api/onboard/audit`).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_plain_request_scan_shows_its_group_review_row_in_agent_activity() {
    if !camerata_test_env::python3_on_path_for("a_plain_request_scan_shows_its_group_review_row") {
        return;
    }
    let rig = interrupted_scan().await;
    // Start clean, so a row found afterwards is this request's own.
    rig.state.transcripts.clear(crate::SCAN_AUDIT_KEY);
    let _ = onboard_audit(State(rig.state.clone()), Json(audit_request())).await;
    let rows = rig.state.transcripts.get(crate::SCAN_AUDIT_KEY);
    assert!(
        rows.iter().any(|r| r.role.starts_with("Group review (")),
        "no group review row: {rows:#?}"
    );
    assert!(
        rows.iter().all(|r| r.status != "running"),
        "no row is left running when the scan ends: {rows:#?}"
    );
}

// ---- the engine pin (V1 item 39): the build that starts an inspection finishes it ----

/// The run folders under the state directory.
fn run_folders() -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(crate::run_store::runs_dir())
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

/// A cockpit inspection saved on another build is not resumed on this one (issue #341):
/// `/api/inspections` reports it as `other_build` and not `resumable_here`, the plan route returns
/// the refusal in plain words, and "Run what remains" is refused by the route itself (409) with
/// no job started, no run folder made and no model call.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_cockpit_inspection_started_on_another_build_cannot_be_continued() {
    if !camerata_test_env::python3_on_path_for("a_cockpit_inspection_started_on_another_build") {
        return;
    }
    let rig = interrupted_scan().await;
    patch_saved_run(&rig.run_id, |v| {
        v["pin"]["build"]["commit"] = serde_json::json!("1234567890abcdef1234567890abcdef12345678");
        v["pin"]["build"]["built_from"] = serde_json::json!("/Users/auditor/camerata-scan-acme");
    });
    std::fs::remove_file(&rig.group_review_down).unwrap();
    let app = router(rig.state.clone());

    let (status, listed) = get_json(app.clone(), "/api/inspections").await;
    assert_eq!(status, StatusCode::OK);
    let row = listed["inspections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == rig.run_id.as_str())
        .unwrap_or_else(|| panic!("listed: {listed}"))
        .clone();
    assert_eq!(row["other_build"], true, "{row}");
    assert_eq!(row["resumable_here"], false, "{row}");
    assert_eq!(row["started_on_build"], "1234567890ab", "{row}");
    assert_eq!(
        row["built_from"], "/Users/auditor/camerata-scan-acme",
        "{row}"
    );
    assert!(
        row["build_refusal"].as_str().is_some_and(
            |r| r.contains("must finish it") && r.contains("/Users/auditor/camerata-scan-acme")
        ),
        "{row}"
    );

    let (status, plan) = get_json(app, &format!("/api/inspections/{}/plan", rig.run_id)).await;
    assert_eq!(status, StatusCode::OK);
    let refusal = plan["refusal"].as_str().unwrap_or_default();
    assert!(refusal.contains("started on build 1234567890ab"), "{plan}");

    let calls_before = stage_calls(&rig.log).len();
    let folders_before = run_folders();
    let segments_before = crate::run_store::read_record(&rig.run_id).unwrap().segments;
    let resume = run_resume_start(
        State(rig.state.clone()),
        Path(rig.run_id.clone()),
        Query(ResumeQuery::default()),
    )
    .await
    .into_response();
    assert_eq!(resume.status(), StatusCode::CONFLICT);
    let body = body_json(resume).await;
    assert!(body["job_id"].is_null(), "no job is started: {body}");
    assert_eq!(body["other_build"], true, "{body}");
    let why = body["error"].as_str().unwrap_or_default();
    assert!(why.contains("must finish it"), "{body}");
    assert!(why.contains("/Users/auditor/camerata-scan-acme"), "{body}");
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(
        stage_calls(&rig.log).len(),
        calls_before,
        "no model call was made"
    );
    assert_eq!(run_folders(), folders_before, "no run was made");
    assert_eq!(
        crate::run_store::read_record(&rig.run_id).unwrap().segments,
        segments_before,
        "the saved run was not opened"
    );
}

/// "Start again on this build" (issue #341): `POST /api/inspections/:id/restart` starts the saved
/// inspection again from scratch on this build, as a new run that records `restarted_from` and
/// this build's pin. It reuses no stored reply: the scan's own model calls are sent again. The
/// saved run another build started is left as it was.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn an_inspection_another_build_started_is_started_again_on_this_build() {
    if !camerata_test_env::python3_on_path_for("an_inspection_another_build_started_is_started") {
        return;
    }
    let rig = interrupted_scan().await;
    patch_saved_run(&rig.run_id, |v| {
        v["pin"]["build"]["commit"] = serde_json::json!("1234567890abcdef1234567890abcdef12345678");
    });
    std::fs::remove_file(&rig.group_review_down).unwrap();
    let saved_before = std::fs::read(
        crate::run_store::runs_dir()
            .join(&rig.run_id)
            .join("run.json"),
    )
    .unwrap();
    let audit_calls = |log: &std::path::Path| {
        stage_calls(log)
            .iter()
            .filter(|c| c.as_str() == "audit")
            .count()
    };
    let audits_before = audit_calls(&rig.log);
    assert!(audits_before > 0, "the first scan called the model");

    let restart = run_restart_start(
        State(rig.state.clone()),
        Path(rig.run_id.clone()),
        axum::extract::Query(Default::default()),
    )
    .await
    .into_response();
    assert_eq!(restart.status(), StatusCode::OK);
    let job_id = body_json(restart).await["job_id"]
        .as_str()
        .expect("a job")
        .to_string();
    let job = finished(&rig.state, &job_id).await;
    assert_eq!(job.status, "done", "{:?}", job.message);

    let report = rig.state.get_last_scan(&rig.project_id).unwrap();
    let new_id = report
        .run_id
        .clone()
        .expect("the restart is saved as a run");
    assert_ne!(new_id, rig.run_id, "a new run, not the saved one");
    let record = crate::run_store::read_record(&new_id).unwrap();
    assert_eq!(record.restarted_from.as_deref(), Some(rig.run_id.as_str()));
    assert_eq!(
        record.pin.expect("pinned").build,
        crate::run_store::engine_pin::BuildId::current(),
        "started on this build"
    );
    assert_eq!(
        audit_calls(&rig.log),
        audits_before * 2,
        "every scan call was sent again: no stored reply was reused"
    );
    assert_eq!(
        report.provenance.scanned_with,
        Some(crate::onboard::ScanBuild::from_pin(
            &crate::run_store::read_record(&new_id).unwrap().pin.unwrap()
        )),
        "the report states the build that scanned it"
    );
    assert_eq!(
        std::fs::read(
            crate::run_store::runs_dir()
                .join(&rig.run_id)
                .join("run.json")
        )
        .unwrap(),
        saved_before,
        "the saved run is left as it was"
    );
    // A run that is not this project's, or not the app's, is refused with no job.
    let missing = run_restart_start(
        State(rig.state.clone()),
        Path("no-such-run".to_string()),
        axum::extract::Query(Default::default()),
    )
    .await
    .into_response();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

/// The route is mounted where the app calls it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn the_restart_route_answers_under_the_inspections_namespace() {
    use tower::ServiceExt;
    let state_dir = tempfile::tempdir().unwrap();
    let _g = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state_dir.path());
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let resp = router(state)
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/inspections/no-such-run/restart")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

/// A saved inspection with no pin (started before builds were recorded) and one whose rule
/// library changed are both refused at the start of the resume, with no model call.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_cockpit_resume_with_no_pin_or_another_rule_library_is_refused() {
    if !camerata_test_env::python3_on_path_for("a_cockpit_resume_with_no_pin_or_another_rule") {
        return;
    }
    let rig = interrupted_scan().await;
    std::fs::remove_file(&rig.group_review_down).unwrap();
    let calls_before = stage_calls(&rig.log).len();
    patch_saved_run(&rig.run_id, |v| {
        v["pin"]["corpus_version"] = serde_json::json!("sha256:not-this-library");
    });
    let job = resume_job(&rig).await;
    assert_eq!(job.status, "failed", "{:?}", job.message);
    assert!(
        job.message
            .clone()
            .unwrap_or_default()
            .contains("rule library changed"),
        "{:?}",
        job.message
    );
    patch_saved_run(&rig.run_id, |v| v["pin"] = serde_json::Value::Null);
    let job = resume_job(&rig).await;
    assert_eq!(job.status, "failed", "{:?}", job.message);
    assert!(
        job.message
            .clone()
            .unwrap_or_default()
            .contains("before Camerata recorded which build ran it"),
        "{:?}",
        job.message
    );
    assert_eq!(
        stage_calls(&rig.log).len(),
        calls_before,
        "no model call was made"
    );
}

/// An internal inspection (the project is not a client engagement) still starts on a build with
/// uncommitted changes and records it; the same build is refused for a client inspection, before
/// any model call.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_client_inspection_does_not_start_on_a_dirty_build_but_an_internal_one_does() {
    if !camerata_test_env::python3_on_path_for("a_client_inspection_does_not_start_on_a_dirty") {
        return;
    }
    use crate::run_store::engine_pin::{test_build, BuildId};
    /// Puts the test build back even when an assertion below panics.
    struct RestoreBuild;
    impl Drop for RestoreBuild {
        fn drop(&mut self) {
            test_build::set(None);
        }
    }
    let _restore = RestoreBuild;
    test_build::set(Some(BuildId {
        dirty: true,
        ..BuildId::clean_test_build()
    }));
    let rig = interrupted_scan().await;
    let record = crate::run_store::read_record(&rig.run_id).unwrap();
    assert!(
        record.pin.expect("pinned").build.dirty,
        "an internal run starts on a dirty build"
    );
    // The same project as a client engagement: refused at the start.
    rig.state
        .projects
        .set_client_engagement(&rig.project_id, true, false)
        .unwrap();
    rig.state
        .projects
        .set_backend(&rig.project_id, crate::project::ProjectBackend::Api)
        .unwrap();
    let calls_before = stage_calls(&rig.log).len();
    let job_id = start_audit_job(&rig.state, audit_request(), AuditJobOptions::default()).await;
    let job = finished(&rig.state, &job_id).await;
    assert_eq!(job.status, "failed", "{:?}", job.message);
    let why = job.message.clone().unwrap_or_default();
    assert!(
        why.contains("cannot start an inspection for a client"),
        "{why}"
    );
    assert_eq!(
        stage_calls(&rig.log).len(),
        calls_before,
        "no model call was made"
    );
}

/// A cockpit resume keeps the clone judge model the inspection started on, even when the project
/// now names another (the app always passes its project's pick), and says so on the run.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_cockpit_resume_keeps_the_clone_judge_the_inspection_started_on() {
    if !camerata_test_env::python3_on_path_for("a_cockpit_resume_keeps_the_clone_judge") {
        return;
    }
    let rig = interrupted_scan().await;
    patch_saved_run(&rig.run_id, |v| {
        v["pin"]["clone_judge_model"] = serde_json::json!("claude-haiku-5-5");
    });
    rig.state
        .projects
        .set_review_settings(
            &rig.project_id,
            camerata_api_types::project::ReviewSettings {
                clone_judge_model: "claude-sonnet-5-5".to_string(),
                finder: camerata_api_types::project::ProjectFinder::Engine,
                ..camerata_api_types::project::ReviewSettings::default()
            },
        )
        .expect("the project exists")
        .expect("the setting is accepted");
    std::fs::remove_file(&rig.group_review_down).unwrap();
    let job = resume_job(&rig).await;
    assert_eq!(job.status, "done", "{:?}", job.message);
    let record = crate::run_store::read_record(&rig.run_id).unwrap();
    assert!(
        record
            .notes
            .iter()
            .any(|n| n.contains("The clone check stays on claude-haiku-5-5")),
        "{:?}",
        record.notes
    );
}

/// The synchronous scan route refuses a client inspection on a dirty build, like the job route.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn the_synchronous_scan_route_refuses_a_client_inspection_on_a_dirty_build() {
    use crate::run_store::engine_pin::{test_build, BuildId};
    struct RestoreBuild;
    impl Drop for RestoreBuild {
        fn drop(&mut self) {
            test_build::set(None);
        }
    }
    let _restore = RestoreBuild;
    let state_dir = tempfile::tempdir().unwrap();
    let _g = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state_dir.path());
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = state
        .projects
        .create("Sync", vec!["acme/one".to_string()])
        .unwrap();
    state
        .projects
        .set_backend(&project.id, crate::project::ProjectBackend::Api)
        .unwrap();
    state
        .projects
        .set_client_engagement(&project.id, true, false)
        .unwrap();
    test_build::set(Some(BuildId {
        dirty: true,
        ..BuildId::clean_test_build()
    }));
    let Json(report) = onboard_audit(State(state), Json(audit_request())).await;
    let why = report.message.clone().unwrap_or_default();
    assert!(report.blocked, "{why}");
    assert!(
        why.contains("cannot start an inspection for a client"),
        "{why}"
    );
}

// ---- #582: the app job stops on a long outage and starts no later stage --------------------

/// The app's job path, end to end: the fix stage's connections drop for good. Every call waits the
/// long network wait (instant here), the run stops with the outage stop, and the group reviewer is
/// never called. Once the network is back, "Run what remains" finishes the run and the group review
/// runs then, over the whole set.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn an_app_scan_stopped_by_an_outage_starts_no_group_review_and_a_resume_runs_it() {
    if !camerata_test_env::python3_on_path_for("an_app_scan_stopped_by_an_outage") {
        return;
    }
    let waits = crate::network_wait::InstantWaits::install();
    let rig = interrupted_scan_with("drop:fix").await;
    let scan = rig.state.get_last_scan(&rig.project_id).unwrap();
    assert!(
        scan.ledger.is_outage_stopped(),
        "the long drop stopped the run: {:?}",
        scan.failed_passes
    );
    assert!(
        waits
            .waits()
            .contains(crate::network_wait::NETWORK_WAIT_STEPS.last().unwrap()),
        "the run waited the whole network wait first: {:?}",
        waits.waits()
    );
    let calls = |log: &std::path::Path| std::fs::read_to_string(log).unwrap_or_default();
    let group_reviews = |text: &str| text.lines().filter(|l| *l == "group_review").count();
    assert_eq!(
        group_reviews(&calls(&rig.log)),
        0,
        "the group reviewer was called after the outage stop: {}",
        calls(&rig.log)
    );

    // The network is back: the resume finishes the run, and the group review runs then.
    std::fs::remove_file(&rig.outage_flag).unwrap();
    let job = resume_job(&rig).await;
    assert_eq!(job.status, "done", "{:?}", job.message);
    assert_eq!(
        crate::run_store::read_record(&rig.run_id).unwrap().status,
        crate::run_store::RunStatus::Complete
    );
    assert!(group_reviews(&calls(&rig.log)) > 0, "{}", calls(&rig.log));
}

/// A step only the long network wait sleeps (one minute), for a test sleeper to key on (#830).
/// The wait's first step, 30 seconds, is also the transport's last quick retry of a dropped
/// connection (2, 8 and 30 seconds, `camerata_llm::retry`), so a sleeper keyed on it fires on a
/// client with no network wait at all and its test passes without the wait ever running.
pub(crate) const NETWORK_WAIT_ONLY_STEP: std::time::Duration =
    crate::network_wait::NETWORK_WAIT_STEPS[1];

/// How long the sleeper holds the wait's one minute step: past the count taken at the Stop (a
/// second and a half) and the job's cancel poll (200 ms), so only the Stop waking the wait ends
/// the step before the count. A working Stop drops it at once, so a passing run waits none of it.
const ONE_MINUTE_STEP_HOLD: std::time::Duration = std::time::Duration::from_secs(3);

/// A sleeper for the long network wait that, at the wait's one minute step, cancels the app's job
/// the way the cockpit's Stop does (the job's cancel flag), then holds the step for
/// [`ONE_MINUTE_STEP_HOLD`]. Every other wait is instant.
///
/// Once a second and a half has let a call already on its way land, a task of its own records how
/// many model calls had gone out: the Stop wakes the network wait mid-step and drops this sleep, as
/// it must, so a count taken inside the sleep would never be recorded (#830). The hold outlasts
/// the count, so a call the Stop did not wake sends again only after the count, where the test
/// sees it. A [`MidStep`] guard records whether the step was dropped before its hold ended, which
/// is the Stop waking the wait.
struct CancelAtOneMinuteStep {
    job: std::sync::OnceLock<(crate::jobs::JobStore, String)>,
    canceled: std::sync::atomic::AtomicBool,
    sent_at_cancel: Arc<std::sync::Mutex<Option<usize>>>,
    woken_mid_step: std::sync::atomic::AtomicBool,
}

/// Held across the one minute step's sleep: dropped before `ended` is set, the step was cut short.
struct MidStep<'a> {
    woken: &'a std::sync::atomic::AtomicBool,
    ended: bool,
}

impl Drop for MidStep<'_> {
    fn drop(&mut self) {
        if !self.ended {
            self.woken.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }
}

impl crate::network_wait::Sleeper for CancelAtOneMinuteStep {
    fn sleep<'a>(
        &'a self,
        d: std::time::Duration,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
        Box::pin(async move {
            let at_step = d == NETWORK_WAIT_ONLY_STEP
                && !self
                    .canceled
                    .swap(true, std::sync::atomic::Ordering::SeqCst);
            if !at_step {
                tokio::task::yield_now().await;
                return;
            }
            while self.job.get().is_none() {
                tokio::task::yield_now().await;
            }
            let (jobs, id) = self.job.get().unwrap();
            let log = std::env::var("FAKE_LOG").unwrap_or_default();
            let sent_at_cancel = self.sent_at_cancel.clone();
            // What the cockpit's Stop does (`routes::onboarding`): the job is canceled.
            jobs.cancel(id);
            tokio::spawn(async move {
                // A call already on its way when the Stop came lands in the log meanwhile.
                tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
                let sent = std::fs::read_to_string(log)
                    .unwrap_or_default()
                    .lines()
                    .count();
                *sent_at_cancel.lock().unwrap() = Some(sent);
            });
            let mut step = MidStep {
                woken: &self.woken_mid_step,
                ended: false,
            };
            tokio::time::sleep(ONE_MINUTE_STEP_HOLD).await;
            step.ended = true;
        })
    }
}

/// The cockpit's Stop during an outage (#583): the job's cancel reaches the run's control, so a
/// call that is waiting out the network never sends again, and nothing else is sent.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn the_cockpit_stop_during_a_network_wait_sends_nothing_more() {
    if !camerata_test_env::python3_on_path_for("the_cockpit_stop_during_a_network_wait") {
        return;
    }
    let sleeper = Arc::new(CancelAtOneMinuteStep {
        job: std::sync::OnceLock::new(),
        canceled: std::sync::atomic::AtomicBool::new(false),
        sent_at_cancel: Arc::default(),
        woken_mid_step: std::sync::atomic::AtomicBool::new(false),
    });
    crate::network_wait::set_process_sleeper(Some(sleeper.clone()));
    let hook = |state: &AppState, id: &str| {
        let _ = sleeper.job.set((state.jobs.clone(), id.to_string()));
    };
    let rig = scan_rig_hooked("drop:fix", false, Some(&hook)).await;
    // The job reads "cancelled" at once; its worker may still be running. Wait for the count
    // taken at the Stop, then for the call log to stay quiet: a run that went on sending after
    // the Stop (every later wait is instant here) would keep writing to it.
    let read = || std::fs::read_to_string(&rig.log).unwrap_or_default();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while sleeper.sent_at_cancel.lock().unwrap().is_none() && std::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let mut last = read();
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        let now = read();
        if now == last || std::time::Instant::now() > deadline {
            break;
        }
        last = now;
    }
    crate::network_wait::set_process_sleeper(None);
    let sent_at_cancel = sleeper
        .sent_at_cancel
        .lock()
        .unwrap()
        .expect("a fix call waited for the network and the job was canceled then");
    let sent = read();
    assert_eq!(
        sent.lines().count(),
        sent_at_cancel,
        "a model call went out after the Stop: {sent}"
    );
    assert!(
        sleeper
            .woken_mid_step
            .load(std::sync::atomic::Ordering::SeqCst),
        "the Stop did not wake the call waiting out the network: its one minute step ran out"
    );
    assert_eq!(rig.job.status, "cancelled", "{:?}", rig.job.message);
}

/// A finder wire whose every connection drops, counting the sends, and the sends made once the
/// Stop had had time to land (`settled` set).
#[derive(Default)]
struct DroppingFinderWire {
    sends: std::sync::atomic::AtomicUsize,
    after_stop: std::sync::atomic::AtomicUsize,
    settled: Arc<std::sync::atomic::AtomicBool>,
}

#[async_trait::async_trait]
impl crate::ai_audit::agent_finder::api_agent::FinderWire for DroppingFinderWire {
    async fn send(
        &self,
        _body: &serde_json::Value,
        _use_caching: bool,
    ) -> Result<crate::llm::LlmResponse, crate::api_agent_driver::AnthropicPostError> {
        use std::sync::atomic::Ordering;
        self.sends.fetch_add(1, Ordering::SeqCst);
        if self.settled.load(Ordering::SeqCst) {
            self.after_stop.fetch_add(1, Ordering::SeqCst);
        }
        Err(crate::api_agent_driver::AnthropicPostError::Network(
            "Anthropic API request failed: connection reset by peer".to_string(),
        ))
    }
}

/// How the agent finder's one minute step ended in the Stop test (#901).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FinderStepEnd {
    /// Dropped while held: the Stop woke the network wait.
    WokenByTheStop,
    /// Held to its release: nothing woke the wait, and the test let it go.
    Released,
}

/// Held across the agent finder's one minute step. Dropped before the step was released, the
/// Stop cut it short; the first end recorded is the one that counts.
struct FinderStep {
    ended: Arc<std::sync::OnceLock<FinderStepEnd>>,
}

impl Drop for FinderStep {
    fn drop(&mut self) {
        let _ = self.ended.set(FinderStepEnd::WokenByTheStop);
    }
}

/// The cockpit's Stop while the agent finder waits out the network (#582, #583): the agent's wait
/// honors the run's control, so the waiting piece never sends again and no other piece sends.
///
/// The pause holds the one minute step until the test releases it, so only the Stop waking the
/// wait can end it while the test watches: past the mark taken a second and a half after the
/// Stop, and with no clock that a slow run could outlast (#901). The test asserts the Stop cut
/// the step short, so a Stop that only refused the next send, after the step ran out, fails.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn the_cockpit_stop_during_the_agent_finders_network_wait_sends_nothing_more() {
    use std::sync::atomic::Ordering;
    if !camerata_test_env::python3_on_path_for("the_cockpit_stop_during_the_agent_finders") {
        return;
    }
    let job: Arc<std::sync::OnceLock<(crate::jobs::JobStore, String)>> = Arc::default();
    let wire = Arc::new(DroppingFinderWire::default());
    let canceled = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let step_end: Arc<std::sync::OnceLock<FinderStepEnd>> = Arc::default();
    let release = Arc::new(tokio::sync::Notify::new());
    let pause: crate::ai_audit::agent_finder::api_agent::PauseFn = {
        let (job, canceled, settled) = (job.clone(), canceled.clone(), wire.settled.clone());
        let (step_end, release) = (step_end.clone(), release.clone());
        Arc::new(move |d| {
            let (job, canceled, settled) = (job.clone(), canceled.clone(), settled.clone());
            let (step_end, release) = (step_end.clone(), release.clone());
            Box::pin(async move {
                // Keyed on the one minute step (#830): the finder's quick retries are jittered
                // (a 30 second retry can come out above 30 seconds), its network steps are not,
                // and no quick retry reaches a minute.
                let at_step = d == NETWORK_WAIT_ONLY_STEP && !canceled.swap(true, Ordering::SeqCst);
                if !at_step {
                    tokio::task::yield_now().await;
                    return;
                }
                while job.get().is_none() {
                    tokio::task::yield_now().await;
                }
                let (jobs, id) = job.get().unwrap();
                // Long enough for the Stop to reach the run's control; from here no send may go.
                // Marked from a task of its own: the Stop now wakes this very wait, which
                // drops this future before a sleep in it could end.
                tokio::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
                    settled.store(true, Ordering::SeqCst);
                });
                // What the cockpit's Stop does (`routes::onboarding`).
                jobs.cancel(id);
                // Held until the Stop wakes the wait (this future is dropped) or the test lets it
                // go: never by a clock, so the step cannot end before the mark on its own.
                let step = FinderStep {
                    ended: step_end.clone(),
                };
                release.notified().await;
                let _ = step_end.set(FinderStepEnd::Released);
                drop(step);
            })
        })
    };
    let factory: crate::ai_audit::agent_finder::run::AgentFactoryOverride = {
        let (wire, pause) = (wire.clone(), pause.clone());
        Arc::new(move |meter| {
            let agent = crate::ai_audit::agent_finder::api_agent::ApiPieceAgent::new(
                "claude-sonnet-5-5",
                "sk-test-not-a-real-key",
            )
            .with_meter(meter)
            .with_wire(wire.clone())
            .with_pause(pause.clone());
            Arc::new(agent) as Arc<dyn crate::ai_audit::agent_finder::PieceAgent>
        })
    };
    let hook = |state: &AppState, id: &str| {
        let _ = job.set((state.jobs.clone(), id.to_string()));
    };
    let rig = crate::ai_audit::agent_finder::run::with_agent_factory_override(
        factory,
        scan_rig_hooked("down", true, Some(&hook)),
    )
    .await;
    // The job reads "cancelled" at once. A working Stop wakes the held step within its cancel
    // poll; one that does not leaves it held, and the test lets it go only at the deadline.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while step_end.get().is_none() && std::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    if step_end.get().is_none() {
        assert!(
            canceled.load(Ordering::SeqCst),
            "the agent finder never reached its one minute network wait step"
        );
        // `notify_one` keeps its permit for a step not yet waiting, so the release is not lost.
        release.notify_one();
        let released_by = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while step_end.get().is_none() && std::time::Instant::now() < released_by {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }
    assert_eq!(
        step_end.get().copied(),
        Some(FinderStepEnd::WokenByTheStop),
        "the Stop did not wake the agent finder's network wait: its one minute step was held \
         until the test let it go"
    );
    // Then wait for the agent's sends to stay quiet.
    while !wire.settled.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let mut last = wire.sends.load(Ordering::SeqCst);
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        let now = wire.sends.load(Ordering::SeqCst);
        if now == last || std::time::Instant::now() > deadline {
            break;
        }
        last = now;
    }
    assert!(
        wire.settled.load(Ordering::SeqCst),
        "a finder request waited out the network and the job was cancelled then"
    );
    assert_eq!(
        wire.after_stop.load(Ordering::SeqCst),
        0,
        "the agent finder sent after the Stop ({} sends in all)",
        wire.sends.load(Ordering::SeqCst)
    );
    assert_eq!(rig.job.status, "cancelled", "{:?}", rig.job.message);
}
