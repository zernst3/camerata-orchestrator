//! The recheck of a saved, incomplete inspection (`camerata inspect --recheck-saved`). Synthetic
//! data only: a scratch git repo with one decision written twice, a run saved the way the scan
//! saves it (the real clone judge over a journaled scripted model that answers garbage, the real
//! sealed report and ledger writers), and a counting model that must stay unasked.

use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use camerata_api_types::audit::{FinderRowRef, FindingKind, PlaceStatus, RuleConvention};
use camerata_checks::clone_rules::CloneRule;
use std::sync::Arc;

use super::*;
use crate::ai_audit::rejection_reason_tests::{call_files, new_run, state_dir};
use crate::llm::{LlmRequest, LlmResponse};
use crate::onboard::clone_advisory::{judge_clone_candidates, JudgeRequest, VerdictCache};
use crate::onboard::Finding;
use crate::review_tree::FlaggedBy;
use crate::run_store::engine_pin::BuildId;
use crate::run_store::journal::JournalLlm;
use crate::run_store::{finish_run, ExportRefusal, RunStatus};
use crate::scan_ledger::{ScanLedger, INTEGRITY_PASS_PREFIX};

const RULE: CloneRule = CloneRule::SingleSourceLogic;
const REPO: &str = "o/r";
/// The build that made the real saved run: its clone judge parse is the original one.
const LEGACY_BUILD: &str = "a7e1e1d55864e003f5f20ace0ff6e0577b2cb96f";
const BUILD_A: &str = "b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0";

fn discount(func: &str, rate: &str) -> String {
    format!(
        "export function {func}(order, user) {{
  const base = order.subtotal * order.quantity;
  if (user.isPremium) {{
    const discount = base * {rate};
    return base - discount;
  }}
  if (base > 100 && order.coupon !== null) {{
    return base - 10;
  }}
  return base + order.shipping;
}}
"
    )
}

/// A model that answers with `reply` and counts how often it is asked.
struct Counting {
    calls: AtomicUsize,
    models: std::sync::Mutex<Vec<String>>,
    reply: Box<dyn Fn(&LlmRequest) -> String + Send + Sync>,
    /// The backend name its replies carry (`stub` unless a test needs another).
    backend: &'static str,
}

impl Counting {
    fn garbage() -> Self {
        Self::with(|_| "I cannot give verdicts for these.".to_string())
    }

    fn with(reply: impl Fn(&LlmRequest) -> String + Send + Sync + 'static) -> Self {
        Self {
            calls: AtomicUsize::new(0),
            models: std::sync::Mutex::new(Vec::new()),
            reply: Box::new(reply),
            backend: "stub",
        }
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl LlmPort for Counting {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.models.lock().unwrap().push(req.model.clone());
        Ok(LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text: (self.reply)(&req),
            model: req.model.clone(),
            backend: self.backend.to_string(),
            cost_usd: Some(0.001),
            input_tokens: Some(100),
            output_tokens: Some(10),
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
        let r = self.complete(req).await?;
        on_delta(&r.text);
        Ok(r)
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// The ids a judge request asks about.
fn asked(req: &LlmRequest) -> Vec<String> {
    req.prompt
        .split_once(crate::onboard::clone_advisory::prompt::BATCH_MARKER)
        .map(|(_, rest)| rest)
        .unwrap_or_default()
        .lines()
        .filter(|l| l.starts_with('{'))
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter_map(|i| i["id"].as_str().map(str::to_string))
        .collect()
}

/// One verdict object per candidate: what the first build's reader turned down and the current
/// one merges.
fn disjoint_objects(ids: &[String]) -> String {
    disjoint_objects_with(ids, "same_decision")
}

fn disjoint_objects_with(ids: &[String], word: &str) -> String {
    ids.iter()
        .map(|id| {
            serde_json::json!({"verdicts": [{"id": id, "verdict": word,
                "concept": "the discount"}]})
            .to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// What the saved run's stored reply to the judge is, after the first build turned it down.
#[derive(Clone, Copy, PartialEq)]
enum Stored {
    /// Verdict objects the current reader merges.
    ReadableNow,
    /// Prose with no verdict in it.
    Unreadable,
}

#[derive(Clone, Copy)]
struct Spec {
    stored: Stored,
    /// The first build's integrity check lost a finder row that the collapse had merged into
    /// another row's `flagged_by` (#586).
    merged_row_defect: bool,
    /// A second row of the rule, judged, so the part is not a whole-rule failure.
    partly_judged: bool,
    /// A failed part the recheck does not redo (the fix stage), which must stay as saved.
    other_failure: bool,
    /// The repo holds committed build output, a vendored library, a `node_modules` file and a
    /// lockfile with a fake token each, and the run's ledger says its security floor ran: the
    /// run was made by a build that never searched them (#619).
    planted_secrets: bool,
    /// With `planted_secrets`: the saved ledger says the three classes were already searched.
    searched_before: bool,
    /// With `planted_secrets`: the ledger records only the secret-shaped rules, as a build whose
    /// floor ran a different set of other rules would.
    only_secret_rules: bool,
    /// The saved report's stack names Next.js, so a rule's stack exception can apply.
    stack_exception: bool,
}

const NORMAL: Spec = Spec {
    stored: Stored::ReadableNow,
    merged_row_defect: true,
    partly_judged: false,
    other_failure: false,
    planted_secrets: false,
    searched_before: false,
    only_secret_rules: false,
    stack_exception: false,
};

struct Saved {
    run_id: String,
    repo: tempfile::TempDir,
    ledger_file: std::path::PathBuf,
    _state: (tempfile::TempDir, camerata_test_env::EnvGuard),
}

/// An obviously fake vendor token, different for each `n` (the shape the scan's own tests use).
fn fake_token(n: u32) -> String {
    format!("ghp_{n:02}23456789012345678901234567890123456")
}

/// A file whose `line` (1-based) holds the token.
fn with_token_on_line(line: usize, token: &str) -> String {
    let mut out = String::new();
    for i in 1..line {
        out.push_str(&format!("var filler{i} = {i};\n"));
    }
    out.push_str(&format!("var secret = \"{token}\";\n"));
    out
}

/// Where the planted fake tokens are: path, line and token number.
const PLANTED: [(&str, usize, u32); 4] = [
    ("dist/app.bundle.js", 3, 1),
    ("vendor/acme-lib/index.js", 4, 2),
    ("node_modules/acme-pkg/index.js", 2, 3),
    ("package-lock.json", 5, 4),
];

fn git_repo(planted: bool) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let g = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .current_dir(dir.path())
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    };
    g(&["init", "-q", "-b", "main"]);
    g(&["config", "user.email", "t@example.com"]);
    g(&["config", "user.name", "T"]);
    std::fs::create_dir_all(dir.path().join("src/cart")).unwrap();
    std::fs::create_dir_all(dir.path().join("src/checkout")).unwrap();
    std::fs::write(
        dir.path().join("src/cart/total.ts"),
        discount("applyDiscount", "0.2"),
    )
    .unwrap();
    std::fs::write(
        dir.path().join("src/checkout/summary.ts"),
        discount("quoteTotal", "0.15"),
    )
    .unwrap();
    if planted {
        for (path, line, n) in PLANTED {
            let full = dir.path().join(path);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            let text = if path.ends_with(".json") {
                format!(
                    "{{\n  \"name\": \"acme-app\",\n  \"packages\": {{}},\n  \"registry\": \"x\",\n  \"token\": \"{}\"\n}}\n",
                    fake_token(n)
                )
            } else {
                with_token_on_line(line, &fake_token(n))
            };
            std::fs::write(full, text).unwrap();
        }
    }
    g(&["add", "."]);
    g(&["commit", "-q", "-m", "one decision, written twice"]);
    dir
}

fn controls() -> crate::cost_cap::RunControls {
    crate::cost_cap::RunControls::default()
}

fn rule_files(repo: &std::path::Path) -> Vec<(String, String)> {
    crate::onboard::read_local_repo_files(repo, &controls().scope.for_repo(REPO))
        .unwrap()
        .files
}

fn finding(rule: &str, path: &str, line: usize) -> Finding {
    Finding {
        repo: REPO.to_string(),
        path: path.to_string(),
        line,
        rule_id: rule.to_string(),
        severity: "medium".to_string(),
        snippet: "const query = build(userInput);".to_string(),
        detail: "The query is built from the caller's text.".to_string(),
        ..Finding::default()
    }
}

/// A report the way the first build left it, built from the fewest fields a report needs: every
/// other field is read as its default, as it is for a report saved before the field existed.
fn report_of(findings: &[Finding]) -> ScanReport {
    serde_json::from_value(serde_json::json!({
        "repos": [REPO],
        "files_scanned": 2,
        "findings": findings,
        "proposed_rules": [],
        "gated": false,
    }))
    .unwrap()
}

/// Save a run the way the first build saves it: the real clone judge asks a scripted model
/// through the run's journal and fails on garbage, the sealed report and the ledger are written,
/// the run ends incomplete, and its pin names an older build.
async fn saved_run(spec: Spec) -> Saved {
    let state = state_dir();
    let repo = git_repo(spec.planted_secrets);
    let store = new_run(repo.path());
    let files = rule_files(repo.path());
    let armed: std::collections::HashSet<&str> = [RULE.id()].into_iter().collect();
    let set = camerata_checks::clone_rules::candidates(&files, &armed);
    let ids: Vec<String> = set.by_rule[&RULE].iter().map(|c| c.id.clone()).collect();
    assert_eq!(ids.len(), 1, "the fixture holds one candidate: {ids:?}");
    let judge_model = store.record().pin.unwrap().clone_judge_model;
    let stub = Counting::garbage();
    let journal = JournalLlm::new(&stub, store.clone());
    let mut cache = VerdictCache::default();
    let outcome = crate::prompt_frame::with_seed(
        Some(store.nonce_seed()),
        judge_clone_candidates(
            Some(&journal),
            JudgeRequest {
                repo: REPO,
                files: &files,
                set,
                judge_model: &judge_model,
                corpus: None,
                unavailable_reason: "",
            },
            &mut cache,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(outcome.failed.len(), 1, "the first build's judge failed");
    assert_eq!(stub.calls(), 2, "the first ask and its repair");
    // The first build turned the stored replies down; the current reader may read them.
    if spec.stored == Stored::ReadableNow {
        for file in call_files(&store) {
            let mut file = file;
            for entry in file.entries.values_mut() {
                if let Some(r) = entry.response.as_mut() {
                    r.text = disjoint_objects(&ids);
                }
            }
            std::fs::write(
                store.dir().join("calls").join(format!("{}.json", file.key)),
                serde_json::to_vec(&file).unwrap(),
            )
            .unwrap();
        }
    }
    let mut rows = vec![finding("SEC-NO-RAW-SQL-1", "src/db.ts", 20)];
    let mut ledger = ScanLedger::new();
    if spec.planted_secrets {
        let rules: Vec<&str> = if spec.only_secret_rules {
            crate::onboard::audit::SECRET_SHAPED_RULES.to_vec()
        } else {
            crate::onboard::AUDIT_RULES.to_vec()
        };
        for rid in rules {
            ledger.record_rule(
                REPO,
                rid,
                crate::scan_ledger::RuleTier::Deterministic,
                true,
                None,
                2,
                0,
            );
        }
        if spec.searched_before {
            ledger.record_secret_only_recheck(SecretOnlyTotals {
                ran: true,
                ..Default::default()
            });
        }
    }
    crate::onboard::clone_advisory::record_in_ledger(&mut ledger, REPO, &outcome);
    let mut failed = outcome.failed.clone();
    let mut records: Vec<RuleConvention> = Vec::new();
    if spec.merged_row_defect {
        // A finder row the collapse folded into the survivor's `flagged_by`: kept, not lost.
        rows[0].flagged_by.push(FlaggedBy {
            rule_id: "SEC-OPT-1".to_string(),
            tool: None,
            site_key: "k-folded".to_string(),
            path: "src/db.ts".to_string(),
            line: 9,
        });
        records.push(RuleConvention {
            repo: REPO.to_string(),
            rule_id: "SEC-OPT-1".to_string(),
            finder_rows: vec![FinderRowRef {
                site_key: "k-folded".to_string(),
                path: "src/db.ts".to_string(),
                line: 9,
                keyed_rule_id: "SEC-OPT-1".to_string(),
                status: PlaceStatus::Departs,
                ..FinderRowRef::default()
            }],
            ..RuleConvention::default()
        });
        let mut block = crate::scan_ledger::ConventionsBlock::from_records(&records, &rows);
        block.lost_finder_rows = 1;
        ledger.record_conventions(block);
        failed.push(
            crate::scan_ledger::convention_accounting_failure(
                REPO,
                &[("SEC-OPT-1".to_string(), "src/db.ts".to_string(), 9)],
            )
            .unwrap(),
        );
    }
    rows.extend(outcome.not_assessed.clone());
    if spec.other_failure {
        failed.push(FailedPass {
            repo: REPO.to_string(),
            pass: "fix text".to_string(),
            reason: "a fix reply was turned down".to_string(),
            files_not_reviewed: 0,
            class: FailureClass::Content,
            files: Vec::new(),
            attempts: Vec::new(),
            scope_note: false,
        });
    }
    if spec.partly_judged {
        // A confirmed row of the rule: the first build judged part of it.
        // A clone-tool row that names no candidate: it cannot be tied to a batch. (A row of the
        // rule's id with no clone tool is a finder row and is never read.)
        let mut row = finding(RULE.id(), "src/cart/total.ts", 1);
        row.preview_tool = Some(crate::onboard::architectural::ARCH_PREVIEW_TOOL.to_string());
        row.captures.insert("concept".to_string(), "x".to_string());
        row.captures
            .insert("family".to_string(), "no-such-family".to_string());
        rows.push(row);
    }
    let mut report = report_of(&rows);
    if spec.stack_exception {
        report.stacks.push(crate::onboard::RepoStack {
            repo: REPO.to_string(),
            languages: vec!["JavaScript".to_string()],
            frameworks: vec!["Next.js".to_string()],
            ai_signals: Vec::new(),
            chain_libraries: Vec::new(),
        });
    }
    report.conventions = records;
    report.failed_passes = failed;
    report.ledger = ledger;
    // Sealed now, after every call the first build made, as a real run stamps its report (#617).
    report.provenance.finished_at = chrono::Utc::now().to_rfc3339();
    let sealed = report.seal();
    crate::run_store::write_report(&store.dir().join(REPORT_FILE), &sealed).unwrap();
    let ledger_file = state.0.path().join("o-r.ledger.json");
    std::fs::write(&ledger_file, serde_json::to_vec(&sealed.ledger).unwrap()).unwrap();
    finish_run(&store, &sealed, false, ExportRefusal::None).unwrap();
    let run_id = store.run_id();
    drop(store);
    // The run was made by an older build.
    let path = crate::run_store::runs_dir().join(&run_id).join("run.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    v["pin"]["build"]["commit"] = serde_json::json!(BUILD_A);
    v["pin"]["build"]["dirty"] = serde_json::json!(false);
    std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
    Saved {
        run_id,
        repo,
        ledger_file,
        _state: state,
    }
}

fn selected() -> Vec<SelectedRule> {
    vec![SelectedRule {
        id: RULE.id().to_string(),
        directive: String::new(),
        repos: Vec::new(),
    }]
}

struct Ctx {
    sources: Vec<(String, std::path::PathBuf)>,
    selected: Vec<SelectedRule>,
    controls: crate::cost_cap::RunControls,
}

fn ctx(saved: &Saved) -> Ctx {
    Ctx {
        sources: vec![(REPO.to_string(), saved.repo.path().to_path_buf())],
        selected: selected(),
        controls: controls(),
    }
}

fn inputs<'a>(saved: &'a Saved, c: &'a Ctx, reask: ReaskFlag, client: bool) -> RecheckInputs<'a> {
    RecheckInputs {
        run_id: saved.run_id.clone(),
        sources: &c.sources,
        selected: &c.selected,
        corpus: None,
        controls: &c.controls,
        pin: EnginePin::for_run(None, &c.controls),
        client_engagement: client,
        ledger_file: &saved.ledger_file,
        reask,
        judge_rule_fits: false,
        model_calls: None,
    }
}

async fn recheck(
    saved: &Saved,
    reask: ReaskFlag,
    llm: &Counting,
) -> Result<Rechecked, RecheckError> {
    let c = ctx(saved);
    recheck_saved_run(&inputs(saved, &c, reask, false), Some(llm), &mut |_| {}).await
}

fn clone_rows(report: &ScanReport) -> Vec<&Finding> {
    report
        .findings
        .iter()
        .filter(|f| f.rule_id == RULE.id())
        .collect()
}

// ── Acceptance: zero model calls ─────────────────────────────────────────────────────────────

/// The saved run's integrity failure is the #586 case (a finder row merged into another row's
/// `flagged_by`) and its clone part failed with a stored reply the current reader merges: the
/// recheck passes with ZERO model calls and the rows are the saved rows plus the clone verdicts.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_saved_run_with_the_merged_row_defect_and_a_readable_stored_reply_rechecks_with_zero_calls(
) {
    let saved = saved_run(NORMAL).await;
    let before = load_saved_report(
        &crate::run_store::runs_dir().join(&saved.run_id),
        &saved.ledger_file,
    )
    .unwrap();
    assert!(
        before
            .failed_passes
            .iter()
            .any(|f| f.pass.starts_with(INTEGRITY_PASS_PREFIX)),
        "the saved run carries the first build's integrity failure"
    );
    let llm = Counting::garbage();
    let done = recheck(&saved, ReaskFlag::Off, &llm)
        .await
        .expect("the recheck passes");
    assert_eq!(llm.calls(), 0, "no model call at all");
    let report = &done.report;
    assert!(
        report.failed_passes.is_empty(),
        "both failures are put right: {:?}",
        report.failed_passes
    );
    assert!(report.incomplete_reasons().is_empty());
    // Saved rows are used as saved, and the clone verdicts are added: the rule's one
    // not-assessed row is replaced by one row per site of the confirmed candidate.
    let saved_other: Vec<&Finding> = before
        .findings
        .iter()
        .filter(|f| f.rule_id != RULE.id())
        .collect();
    let now_other: Vec<&Finding> = report
        .findings
        .iter()
        .filter(|f| f.rule_id != RULE.id())
        .collect();
    assert_eq!(now_other.len(), saved_other.len());
    for (a, b) in saved_other.iter().zip(&now_other) {
        assert_eq!((&a.path, a.line, &a.rule_id), (&b.path, b.line, &b.rule_id));
    }
    let rows = clone_rows(report);
    assert_eq!(rows.len(), 2, "one row per site of the confirmed candidate");
    assert!(
        rows.iter()
            .all(|r| !matches!(r.kind, Some(FindingKind::NotAssessed(_)))),
        "the not-assessed row is gone"
    );
    let mut paths: Vec<&str> = rows.iter().map(|r| r.path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(paths, ["src/cart/total.ts", "src/checkout/summary.ts"]);
    // The ledger counts the rule as having run, with the rows it emitted.
    let entry = report.ledger.rule_for_repo(RULE.id(), REPO).unwrap();
    assert!(entry.ran && entry.skip_reason.is_none());
    assert_eq!(entry.findings_emitted, 2);
    assert!(entry.coverage_note.is_none(), "{:?}", entry.coverage_note);
    // The saved run had no answer it could read; the recheck read the model's (#1772).
    let saved_entry = before.ledger.rule_for_repo(RULE.id(), REPO).unwrap();
    assert_ne!(saved_entry.model_took_part, Some(true));
    assert_eq!(entry.model_took_part, Some(true));
    // The row accounting stays whole.
    assert_eq!(report.ledger.total_unaccounted(), 0);
    assert!(report
        .ledger
        .stages()
        .iter()
        .any(|s| s.stage == "clone-advisory-recheck"));
}

/// Across the whole recheck the model is a panic: any stage that asked it would fail the test, and
/// the ledger holds exactly the saved stages plus the one the delta adds.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn no_stage_but_the_named_clone_part_is_ever_entered() {
    struct Forbidden;
    #[async_trait]
    impl LlmPort for Forbidden {
        async fn complete(&self, _: LlmRequest) -> anyhow::Result<LlmResponse> {
            panic!("a stage asked the model during a recheck that needs no call");
        }
        async fn complete_streaming(
            &self,
            _: LlmRequest,
            _: &mut (dyn for<'a> FnMut(&'a str) + Send),
        ) -> anyhow::Result<LlmResponse> {
            panic!("a stage asked the model during a recheck that needs no call");
        }
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
    }
    let saved = saved_run(NORMAL).await;
    let before = load_saved_report(
        &crate::run_store::runs_dir().join(&saved.run_id),
        &saved.ledger_file,
    )
    .unwrap();
    let c = ctx(&saved);
    let done = recheck_saved_run(
        &inputs(&saved, &c, ReaskFlag::Allow { max_parts: 5 }, false),
        Some(&Forbidden),
        &mut |_| {},
    )
    .await
    .expect("a stored reply settles it: the flag asks nothing");
    let stages_before: Vec<&str> = before
        .ledger
        .stages()
        .iter()
        .map(|s| s.stage.as_str())
        .collect();
    let stages_now: Vec<&str> = done
        .report
        .ledger
        .stages()
        .iter()
        .map(|s| s.stage.as_str())
        .collect();
    assert_eq!(
        stages_now[..stages_before.len()],
        stages_before[..],
        "the saved stages are kept as saved"
    );
    assert_eq!(
        &stages_now[stages_before.len()..],
        ["collapse-identical", "group", "clone-advisory-recheck"],
        "the delta, then the scan's own steps for its rows, are the only stages this run adds"
    );
    assert_eq!(
        done.report.actual_usage, before.actual_usage,
        "no model spend was added to the run"
    );
}

// ── The delta: what a stored reply cannot settle ─────────────────────────────────────────────

const UNREADABLE: Spec = Spec {
    stored: Stored::Unreadable,
    merged_row_defect: true,
    partly_judged: false,
    other_failure: false,
    planted_secrets: false,
    searched_before: false,
    only_secret_rules: false,
    stack_exception: false,
};

/// A stored reply the current reader cannot read, and no flag: the recheck refuses naming the
/// part, with zero calls.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_unreadable_stored_reply_without_the_flag_refuses_naming_the_part_and_asks_nothing() {
    let saved = saved_run(UNREADABLE).await;
    let llm = Counting::garbage();
    let Err(RecheckError::Refused(why)) = recheck(&saved, ReaskFlag::Off, &llm).await else {
        panic!("expected a refusal");
    };
    assert!(why.contains(RULE.id()) && why.contains(REPO), "{why}");
    assert!(why.contains("--reask-failed-judge"), "{why}");
    assert_eq!(llm.calls(), 0);
}

/// With the flag exactly one call goes out, on the run's own judge model, and the run records it
/// on this build.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn with_the_flag_the_unreadable_part_is_asked_once_on_the_runs_own_model_and_recorded() {
    let saved = saved_run(UNREADABLE).await;
    let run_model = read_record(&saved.run_id)
        .unwrap()
        .pin
        .unwrap()
        .clone_judge_model;
    let llm = Counting::with(|req| disjoint_objects(&asked(req)));
    let mut told = String::new();
    let c = ctx(&saved);
    let done = recheck_saved_run(
        &inputs(&saved, &c, ReaskFlag::Allow { max_parts: 5 }, false),
        Some(&llm),
        &mut |t| told.push_str(t),
    )
    .await
    .expect("the one call settles it");
    assert_eq!(llm.calls(), 1, "exactly one call");
    assert_eq!(
        llm.models.lock().unwrap().as_slice(),
        std::slice::from_ref(&run_model)
    );
    assert!(
        told.contains(RULE.id()) && told.contains("1 clone check part"),
        "the part is listed before it runs: {told}"
    );
    assert_eq!(clone_rows(&done.report).len(), 2);
    let detail = done.record.recheck.as_ref().expect("recheck detail");
    assert_eq!(detail.clone_parts.len(), 1);
    assert_eq!(
        detail.clone_parts[0].how,
        RedoHow::AskedAgain { model: run_model }
    );
    assert_eq!(done.record.deterministic_build, BuildId::current());
    // The call is in the run's own store, filed under the request the scan sent.
    let stored: usize = call_files(&done.store)
        .iter()
        .map(|f| f.entries.len())
        .sum();
    assert!(stored >= 3, "the two first-build replies and the new one");
}

/// The re-asked reply is a verdict object that names no candidate asked about: the call is
/// recorded as rejected in the run's store, never kept as a good reply, and the usage and the
/// ledger carry the call.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_re_asked_reply_with_no_usable_verdict_is_stored_as_rejected_and_the_call_is_counted() {
    let saved = saved_run(UNREADABLE).await;
    let llm = Counting::with(|_| {
        r#"{"verdicts":[{"id":"not-asked","verdict":"same_decision","concept":"x"}]}"#.to_string()
    });
    let Err(RecheckError::Refused(_)) =
        recheck(&saved, ReaskFlag::Allow { max_parts: 5 }, &llm).await
    else {
        panic!("expected a refusal");
    };
    let dir = crate::run_store::runs_dir()
        .join(&saved.run_id)
        .join("calls");
    let statuses: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            serde_json::from_slice::<crate::run_store::journal::CallFile>(
                &std::fs::read(e.unwrap().path()).unwrap(),
            )
            .ok()
        })
        .flat_map(|f| f.entries.into_values())
        .filter(|e| {
            e.response
                .as_ref()
                .is_some_and(|r| r.text.contains("not-asked"))
        })
        .map(|e| e.status)
        .collect();
    assert_eq!(
        statuses,
        [crate::run_store::journal::EntryStatus::Rejected],
        "the unusable reply is stored as rejected, not good"
    );
}

/// A call that was made is on the run's usage and on the ledger's clone judge stage.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_re_asked_call_is_added_to_the_runs_usage_and_the_ledger() {
    let saved = saved_run(UNREADABLE).await;
    let llm = Counting::with(|req| disjoint_objects(&asked(req)));
    let done = recheck(&saved, ReaskFlag::Allow { max_parts: 5 }, &llm)
        .await
        .unwrap();
    let usage = done.report.actual_usage.clone().expect("usage");
    assert_eq!(usage.calls, 1);
    assert!((usage.cost_usd - 0.001).abs() < 1e-9, "{}", usage.cost_usd);
    let telemetry = done
        .report
        .ledger
        .stage_telemetry()
        .expect("ledger telemetry");
    let record = telemetry
        .stages
        .iter()
        .find(|r| r.stage == crate::stage_telemetry::Stage::CloneJudge)
        .expect("clone judge stage");
    assert_eq!(record.usage.calls, 1);
}

/// The cap: more parts than the flag allows refuse before any call.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn more_parts_than_the_cap_refuse_before_any_call() {
    let saved = saved_run(UNREADABLE).await;
    let llm = Counting::with(|req| disjoint_objects(&asked(req)));
    let Err(RecheckError::Refused(why)) =
        recheck(&saved, ReaskFlag::Allow { max_parts: 0 }, &llm).await
    else {
        panic!("expected a refusal");
    };
    assert!(why.contains("more than the 0 allowed"), "{why}");
    assert_eq!(llm.calls(), 0, "nothing is sent over the cap");
}

/// A re-asked reply that still holds no verdict leaves the part failed: refused, nothing exported.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_re_asked_reply_that_still_cannot_be_read_refuses() {
    let saved = saved_run(UNREADABLE).await;
    let llm = Counting::garbage();
    let Err(RecheckError::Refused(why)) =
        recheck(&saved, ReaskFlag::Allow { max_parts: 5 }, &llm).await
    else {
        panic!("expected a refusal");
    };
    assert!(why.contains("still could not be settled"), "{why}");
    assert_eq!(llm.calls(), 1, "never more than the one call");
}

/// The spend limit: a call that could pass it is refused before it is sent.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_call_that_could_pass_the_spend_limit_is_refused_before_it_is_sent() {
    let saved = saved_run(UNREADABLE).await;
    let llm = Counting::with(|req| disjoint_objects(&asked(req)));
    let mut c = ctx(&saved);
    c.controls.max_cost_usd = Some(0.000_001);
    let Err(RecheckError::Refused(why)) = recheck_saved_run(
        &inputs(&saved, &c, ReaskFlag::Allow { max_parts: 5 }, false),
        Some(&llm),
        &mut |_| {},
    )
    .await
    else {
        panic!("expected a refusal");
    };
    assert!(why.contains("spend limit"), "{why}");
    assert_eq!(llm.calls(), 0);
}

/// A part the first build judged in part is not a whole failure: refused, naming it.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_part_judged_in_part_is_refused_not_redone() {
    let saved = saved_run(Spec {
        partly_judged: true,
        ..NORMAL
    })
    .await;
    let llm = Counting::garbage();
    let Err(RecheckError::Refused(why)) = recheck(&saved, ReaskFlag::Off, &llm).await else {
        panic!("expected a refusal");
    };
    assert!(why.contains(RULE.id()) && why.contains("judged"), "{why}");
    assert_eq!(llm.calls(), 0);
}

// ── Both builds are recorded ─────────────────────────────────────────────────────────────────

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_run_the_ledger_and_the_report_state_both_builds_and_what_reran() {
    let saved = saved_run(NORMAL).await;
    let llm = Counting::garbage();
    let done = recheck(&saved, ReaskFlag::Off, &llm).await.unwrap();
    let a = &BUILD_A[..12];
    let b = BuildId::current().short_commit().unwrap();
    let in_ledger = done.report.ledger.rerun().expect("the ledger records it");
    assert_eq!(in_ledger.model_build.commit.as_deref(), Some(BUILD_A));
    assert_eq!(in_ledger.deterministic_build, BuildId::current());
    // "How this was done", as the PDF data carries it.
    let opts = crate::report_export::ReportOptions::default();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(
        &done.report,
        &std::collections::HashMap::new(),
    );
    let note = crate::report_export::build_report_json(&reviewed, None, &opts)
        .methodology
        .deterministic_note;
    let expected = format!(
        "The findings, fix text and reviews in this inspection come from Camerata build {a}. The \
         final consistency checks and the export were run again on Camerata build {b}, using \
         those saved results unchanged. The duplicated code check for 1 candidate pair in o/r was \
         completed on build {b}, by reading the model's saved answer again. Any duplicated code it \
         confirmed carries the rule's standard fix and is not included in Patterns across services."
    );
    assert!(note.ends_with(&expected), "{note}");
    assert!(
        !note.contains('\u{2014}') && !note.contains('\u{2013}'),
        "no dashes: {note}"
    );
    // The workbook's Start here sheet says the same.
    let xlsx = crate::xlsx_export::build_workbook(&reviewed, None, &opts).unwrap();
    let grid = crate::release_gate::xlsx_sheet_grid(&xlsx, "Start here").unwrap();
    let cell = grid
        .iter()
        .find(|r| r.first().is_some_and(|c| c == "How this was done"))
        .and_then(|r| r.get(1))
        .expect("Start here has a How this was done row");
    assert!(cell.contains(a) && cell.contains(b.as_str()), "{cell}");
    // The run's own record keeps it once the export is written.
    done.store
        .commit_recheck(done.record.clone(), None)
        .unwrap();
    let record = read_record(&saved.run_id).unwrap();
    assert_eq!(record.reruns.len(), 1);
    assert_eq!(
        record.pin.as_ref().unwrap().build.commit.as_deref(),
        Some(BUILD_A),
        "the model work stays pinned to the build that made it"
    );
}

// ── The final checks are this build's own ────────────────────────────────────────────────────

/// A finder row that is in no final row, no row set aside and no `flagged_by` is still lost on
/// this build: the check replaces the stored failure with its own result, and still fails.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_row_that_is_really_lost_still_fails_the_check_on_this_build() {
    let saved = saved_run(NORMAL).await;
    // Remove the survivor's `flagged_by`: the finder row is now in none of the rows.
    let dir = crate::run_store::runs_dir().join(&saved.run_id);
    let mut report = load_saved_report(&dir, &saved.ledger_file).unwrap();
    for f in &mut report.findings {
        f.flagged_by.clear();
    }
    let sealed = report.seal();
    crate::run_store::write_report(&dir.join(REPORT_FILE), &sealed).unwrap();
    let llm = Counting::garbage();
    let done = recheck(&saved, ReaskFlag::Off, &llm).await.unwrap();
    let integrity: Vec<&FailedPass> = done
        .report
        .failed_passes
        .iter()
        .filter(|f| f.pass.starts_with(INTEGRITY_PASS_PREFIX))
        .collect();
    assert_eq!(integrity.len(), 1, "{:?}", done.report.failed_passes);
    assert!(integrity[0].reason.contains("SEC-OPT-1"));
    assert!(!done.report.incomplete_reasons().is_empty());
}

// ── Refusals ─────────────────────────────────────────────────────────────────────────────────

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_missing_or_unreadable_report_or_ledger_refuses_naming_the_cause() {
    let saved = saved_run(NORMAL).await;
    let dir = crate::run_store::runs_dir().join(&saved.run_id);
    let llm = Counting::garbage();
    // Unreadable ledger.
    std::fs::write(&saved.ledger_file, b"{ not a ledger").unwrap();
    let Err(RecheckError::Refused(why)) = recheck(&saved, ReaskFlag::Off, &llm).await else {
        panic!("expected a refusal");
    };
    assert!(
        why.contains("ledger") && why.contains("could not be read"),
        "{why}"
    );
    // Missing ledger.
    std::fs::remove_file(&saved.ledger_file).unwrap();
    let Err(RecheckError::Refused(why)) = recheck(&saved, ReaskFlag::Off, &llm).await else {
        panic!("expected a refusal");
    };
    assert!(why.contains("ledger") && why.contains("missing"), "{why}");
    // Unreadable report.
    std::fs::write(dir.join(REPORT_FILE), b"[1, 2").unwrap();
    let Err(RecheckError::Refused(why)) = recheck(&saved, ReaskFlag::Off, &llm).await else {
        panic!("expected a refusal");
    };
    assert!(
        why.contains("report") && why.contains("could not be read"),
        "{why}"
    );
    // Missing report.
    std::fs::remove_file(dir.join(REPORT_FILE)).unwrap();
    let Err(RecheckError::Refused(why)) = recheck(&saved, ReaskFlag::Off, &llm).await else {
        panic!("expected a refusal");
    };
    assert!(why.contains("report") && why.contains("missing"), "{why}");
    assert_eq!(llm.calls(), 0);
}

/// Mark a saved run complete in its record, as a build that finished it leaves it.
fn mark_complete(saved: &Saved) {
    let path = crate::run_store::runs_dir()
        .join(&saved.run_id)
        .join("run.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    v["status"] = serde_json::json!("complete");
    std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
}

/// Changed on purpose (#646, PO ruling 2026-11-30): a complete run used to be refused as already
/// complete. It is now rechecked for the deterministic checks only, with zero model calls (here
/// its stored clone reply is read again), and it is a new report version.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_complete_run_is_rechecked_with_zero_calls_no_longer_refused_as_already_complete() {
    let saved = saved_run(NORMAL).await;
    mark_complete(&saved);
    let llm = Counting::garbage();
    let done = recheck(&saved, ReaskFlag::Off, &llm)
        .await
        .expect("a complete run is rechecked (#646)");
    assert_eq!(llm.calls(), 0);
    assert_eq!(
        done.record.version.as_ref().map(|v| v.number),
        Some(2),
        "a new sealed version"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_client_run_refuses_a_build_with_uncommitted_changes() {
    let saved = saved_run(NORMAL).await;
    let c = ctx(&saved);
    let mut client = inputs(&saved, &c, ReaskFlag::Off, true);
    client.pin.build.dirty = true;
    let llm = Counting::garbage();
    let Err(RecheckError::Refused(why)) = recheck_saved_run(&client, Some(&llm), &mut |_| {}).await
    else {
        panic!("expected a refusal");
    };
    assert!(why.contains("not committed"), "{why}");
    // An internal run is not held to it.
    let mut internal = inputs(&saved, &c, ReaskFlag::Off, false);
    internal.pin.build.dirty = true;
    assert!(recheck_saved_run(&internal, Some(&llm), &mut |_| {})
        .await
        .is_ok());
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_repository_that_is_not_the_tree_the_run_read_refuses_the_delta() {
    let saved = saved_run(NORMAL).await;
    std::fs::write(
        saved.repo.path().join("src/new.ts"),
        "export const x = 1;\n",
    )
    .unwrap();
    let llm = Counting::garbage();
    let Err(RecheckError::Refused(why)) = recheck(&saved, ReaskFlag::Off, &llm).await else {
        panic!("expected a refusal");
    };
    assert!(why.contains("changes that were not there"), "{why}");
    assert_eq!(llm.calls(), 0);
}

/// A report saved before a field existed reads with that field's default; a field the ledger
/// says the run had is not one that may be missing.
#[test]
fn a_report_in_an_older_format_loads_but_never_without_what_the_ledger_says_it_had() {
    let sealed = report_of(&[finding("SEC-X-1", "a.ts", 1)]).seal();
    let dir = tempfile::tempdir().unwrap();
    let ledger = dir.path().join("l.json");
    std::fs::write(&ledger, serde_json::to_vec(&sealed.ledger).unwrap()).unwrap();
    let write = |v: &serde_json::Value| {
        std::fs::write(dir.path().join(REPORT_FILE), serde_json::to_vec(v).unwrap()).unwrap();
    };
    let mut v = serde_json::to_value(&sealed).unwrap();
    for gone in [
        "excluded_noise_lines",
        "volume_by_repo",
        "patterns_across_services",
        "repos_not_inspected",
        "recommendations_by_repo",
    ] {
        assert!(v.as_object_mut().unwrap().remove(gone).is_some(), "{gone}");
    }
    write(&v);
    let loaded = load_saved_report(dir.path(), &ledger).expect("an older report still loads");
    assert_eq!(loaded.findings.len(), 1);
    // The embedded ledger missing: refused, never read as an empty one.
    v.as_object_mut().unwrap().remove("ledger");
    write(&v);
    let Err(RecheckError::Refused(why)) = load_saved_report(dir.path(), &ledger) else {
        panic!("expected a refusal");
    };
    assert!(why.contains("embedded ledger"), "{why}");
}

/// A saved ledger file the report's own ledger does not match is refused, naming the mismatch.
#[test]
fn a_ledger_file_that_is_not_the_reports_ledger_is_refused() {
    let sealed = report_of(&[finding("SEC-X-1", "a.ts", 1)]).seal();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join(REPORT_FILE),
        serde_json::to_vec(&sealed).unwrap(),
    )
    .unwrap();
    let mut other = sealed.ledger.clone();
    other.record_rule(
        "o/r",
        "SEC-X-1",
        crate::scan_ledger::RuleTier::Deterministic,
        true,
        None,
        1,
        0,
    );
    let ledger = dir.path().join("l.json");
    std::fs::write(&ledger, serde_json::to_vec(&other).unwrap()).unwrap();
    let Err(RecheckError::Refused(why)) = load_saved_report(dir.path(), &ledger) else {
        panic!("expected a refusal");
    };
    assert!(why.contains("does not match"), "{why}");
}

/// A run saved by a build older than a ledger field (here `input.skipped_totals.secret_only`,
/// added by #619) has the field in neither its report's ledger nor its ledger file. The two are
/// still the same ledger, so the run loads: this build's defaults never count as a mismatch.
#[test]
fn a_run_saved_before_a_ledger_field_existed_still_loads() {
    let sealed = report_of(&[finding("SEC-X-1", "a.ts", 1)]).seal();
    let dir = tempfile::tempdir().unwrap();
    let strip = |ledger: &mut serde_json::Value| {
        let totals = ledger["input"]["skipped_totals"].as_object_mut().unwrap();
        assert!(
            totals.remove("secret_only").is_some(),
            "this build writes it"
        );
    };
    let mut report = serde_json::to_value(&sealed).unwrap();
    strip(&mut report["ledger"]);
    std::fs::write(
        dir.path().join(REPORT_FILE),
        serde_json::to_vec(&report).unwrap(),
    )
    .unwrap();
    let mut file = serde_json::to_value(&sealed.ledger).unwrap();
    strip(&mut file);
    let ledger = dir.path().join("l.json");
    std::fs::write(&ledger, serde_json::to_vec(&file).unwrap()).unwrap();
    load_saved_report(dir.path(), &ledger).expect("an older run's matching ledgers load");
}

/// The two ledgers are compared as written: a field this build does not know is still compared,
/// so a ledger file that differs only there is refused and the field is named.
#[test]
fn a_ledger_file_that_differs_only_in_a_field_this_build_does_not_know_is_refused() {
    let sealed = report_of(&[finding("SEC-X-1", "a.ts", 1)]).seal();
    let dir = tempfile::tempdir().unwrap();
    let mut report = serde_json::to_value(&sealed).unwrap();
    report["ledger"]["a_later_field"] = serde_json::json!(1);
    std::fs::write(
        dir.path().join(REPORT_FILE),
        serde_json::to_vec(&report).unwrap(),
    )
    .unwrap();
    let mut file = serde_json::to_value(&sealed.ledger).unwrap();
    file["a_later_field"] = serde_json::json!(2);
    let ledger = dir.path().join("l.json");
    std::fs::write(&ledger, serde_json::to_vec(&file).unwrap()).unwrap();
    let Err(RecheckError::Refused(why)) = load_saved_report(dir.path(), &ledger) else {
        panic!("expected a refusal");
    };
    assert!(why.contains("differing: a_later_field"), "{why}");
    // The same unknown field with the same value on both sides is the same ledger.
    file["a_later_field"] = serde_json::json!(1);
    std::fs::write(&ledger, serde_json::to_vec(&file).unwrap()).unwrap();
    load_saved_report(dir.path(), &ledger).expect("matching ledgers load");
}

/// The first build saves its ledger file BEFORE it seals, and the seal rebuilds the review tree
/// (which records the fix merge and the place merge in the report's ledger). A run written in
/// that order has a ledger file without those two blocks as the seal left them, and it must load.
#[test]
fn a_ledger_file_written_before_the_seal_rebuilt_the_tree_still_loads() {
    let sealed = report_of(&[finding("SEC-X-1", "a.ts", 1)]).seal();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join(REPORT_FILE),
        serde_json::to_vec(&sealed).unwrap(),
    )
    .unwrap();
    let mut file: serde_json::Value = serde_json::to_value(&sealed.ledger).unwrap();
    let o = file.as_object_mut().unwrap();
    assert!(
        o.contains_key("fix_merge") && o.contains_key("place_merge"),
        "the seal recorded both blocks"
    );
    o.remove("fix_merge");
    o.remove("place_merge");
    let ledger = dir.path().join("l.json");
    std::fs::write(&ledger, serde_json::to_vec(&file).unwrap()).unwrap();
    load_saved_report(dir.path(), &ledger).expect("loads");
}

/// The ledger stage checks are the first build's: a stage failure it stored stays as saved, and a
/// stage it never checked (one added after the convention check) is not checked by the recheck.
#[test]
fn the_recheck_adds_no_check_the_first_build_never_ran() {
    let mut report = report_of(&[finding("SEC-X-1", "a.ts", 1)]);
    // A stage the first build checked and flagged, kept as saved.
    let flagged = report
        .ledger
        .record_stage("early", 1, 5, Default::default())
        .clone();
    report
        .failed_passes
        .push(crate::scan_ledger::stage_disclosure(REPO, &flagged).expect("a gap to disclose"));
    // A stage recorded after the first build's checks, with a gap it never looked at.
    report.ledger.record_stage("late", 1, 9, Default::default());
    run_integrity_checks(&mut report);
    let passes: Vec<&str> = report
        .failed_passes
        .iter()
        .map(|f| f.pass.as_str())
        .collect();
    assert_eq!(passes, ["pipeline integrity (early)"], "{passes:?}");
}

/// The client sentence, pinned exactly for each variant.
#[test]
fn the_how_this_was_done_sentence_is_exactly_the_owners_text_for_each_variant() {
    let (a, b) = ("aaaaaaaaaaaa", "bbbbbbbbbbbb");
    let base = "The findings, fix text and reviews in this inspection come from Camerata build aaaaaaaaaaaa. The final consistency checks and the export were run again on Camerata build bbbbbbbbbbbb, using those saved results unchanged.";
    let tail = " Any duplicated code it confirmed carries the rule's standard fix and is not included in Patterns across services.";
    let part = |how| RedonePart {
        repo: "acme/api".to_string(),
        rule: RULE.id().to_string(),
        candidates: 16,
        batches: 1,
        asked_again: 0,
        reasked_from: None,
        reasked_attempt: None,
        how,
    };
    assert_eq!(RecheckDetail::default().sentence(a, b), base);
    let read = RecheckDetail {
        clone_parts: vec![part(RedoHow::ReadStored)],
        secret_search: None,
        rule_fit_calls: 0,
    };
    assert_eq!(
        read.sentence(a, b),
        format!("{base} The duplicated code check for 16 candidate pairs in acme/api was completed on build bbbbbbbbbbbb, by reading the model's saved answer again.{tail}")
    );
    let asked = RecheckDetail {
        clone_parts: vec![part(RedoHow::AskedAgain {
            model: "claude-haiku-4-5".to_string(),
        })],
        secret_search: None,
        rule_fit_calls: 0,
    };
    assert_eq!(
        asked.sentence(a, b),
        format!("{base} The duplicated code check for 16 candidate pairs in acme/api was completed on build bbbbbbbbbbbb, by asking claude-haiku-4-5 once more.{tail}")
    );
}

/// The new rows go through the scan's own deterministic steps: keyed, placed, and the stages are
/// on the ledger.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_new_rows_are_collapsed_grouped_and_keyed_by_the_scans_own_steps() {
    let saved = saved_run(NORMAL).await;
    let llm = Counting::garbage();
    let done = recheck(&saved, ReaskFlag::Off, &llm).await.unwrap();
    let rows = clone_rows(&done.report);
    assert!(rows.iter().all(|r| !r.site_key.is_empty()));
    let names: Vec<&str> = done
        .report
        .ledger
        .stages()
        .iter()
        .map(|s| s.stage.as_str())
        .collect();
    assert!(
        names.contains(&"collapse-identical") && names.contains(&"group"),
        "{names:?}"
    );
    assert_eq!(done.report.ledger.total_unaccounted(), 0);
}

fn full_rows(report: &ScanReport, not_rule: bool) -> Vec<Finding> {
    report
        .findings
        .iter()
        .filter(|f| (f.rule_id != RULE.id()) == not_rule)
        .cloned()
        .collect()
}

/// Everything the recheck does not redo is what was saved, field for field: every other row, the
/// set-aside rows, the coverage notes and every failed part it does not redo. A second seal
/// changes none of it.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn everything_not_redone_is_the_saved_value_field_for_field_before_and_after_the_reseal() {
    let saved = saved_run(Spec {
        other_failure: true,
        ..NORMAL
    })
    .await;
    let dir = crate::run_store::runs_dir().join(&saved.run_id);
    let before = load_saved_report(&dir, &saved.ledger_file).unwrap();
    // Sealing the saved report again changes nothing.
    let resealed = before.clone().seal().into_inner();
    assert_eq!(full_rows(&resealed, true), full_rows(&before, true));
    assert_eq!(resealed.discarded, before.discarded);
    let llm = Counting::garbage();
    let done = recheck(&saved, ReaskFlag::Off, &llm).await.unwrap();
    let after = &done.report;
    assert_eq!(
        full_rows(after, true),
        full_rows(&before, true),
        "every other row"
    );
    assert_eq!(after.discarded, before.discarded, "the set-aside rows");
    assert_eq!(
        serde_json::to_value(&after.coverage_notes).unwrap(),
        serde_json::to_value(&before.coverage_notes).unwrap(),
        "the coverage notes"
    );
    let other = |r: &ScanReport| -> Vec<FailedPass> {
        r.failed_passes
            .iter()
            .filter(|f| f.pass == "fix text")
            .cloned()
            .collect()
    };
    assert_eq!(other(after).len(), 1, "the failed part not redone stays");
    assert_eq!(
        serde_json::to_value(other(after)).unwrap(),
        serde_json::to_value(other(&before)).unwrap()
    );
}

/// A BatchSeam over the model, as the scan's seam is built, carries the flag path.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_flag_path_works_through_a_batch_seam() {
    struct Shim(Counting);
    #[async_trait]
    impl crate::ai_audit::BatchApi for Shim {
        fn has_api_key(&self) -> bool {
            false
        }
        fn realtime(&self) -> &dyn LlmPort {
            &self.0
        }
        async fn count_input_tokens(&self, _: &LlmRequest, _: &str) -> Option<u64> {
            None
        }
        async fn submit(&self, _: Vec<crate::llm::BatchItem>) -> anyhow::Result<String> {
            anyhow::bail!("no batch")
        }
        async fn poll(&self, _: &str) -> anyhow::Result<crate::llm::BatchStatus> {
            anyhow::bail!("no batch")
        }
        async fn fetch(
            &self,
            _: &str,
            _: crate::llm::CacheTtl,
        ) -> anyhow::Result<Vec<crate::llm::BatchResultRow>> {
            anyhow::bail!("no batch")
        }
        async fn cancel_batch(&self, _: &str) -> anyhow::Result<()> {
            Ok(())
        }
    }
    let saved = saved_run(UNREADABLE).await;
    let shim = Arc::new(Shim(Counting::with(|req| disjoint_objects(&asked(req)))));
    let seam = crate::ai_audit::BatchSeam::new(shim.clone());
    let c = ctx(&saved);
    let done = recheck_saved_run(
        &inputs(&saved, &c, ReaskFlag::Allow { max_parts: 5 }, false),
        Some(&seam),
        &mut |_| {},
    )
    .await
    .expect("the one call goes through the seam");
    assert_eq!(shim.0.calls(), 1);
    assert_eq!(clone_rows(&done.report).len(), 2);
}

/// Drops the connection on the first `down` calls, then answers as `inner` does.
struct DropsFirst {
    down: usize,
    inner: Counting,
    seen: AtomicUsize,
}

#[async_trait::async_trait]
impl LlmPort for DropsFirst {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        if self.seen.fetch_add(1, Ordering::SeqCst) < self.down {
            return Err(anyhow::Error::new(crate::failure::LlmCallFailure::new(
                crate::failure::FailureClass::Transport,
                "Anthropic API request failed: connection reset by peer",
            )));
        }
        self.inner.complete(req).await
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        let r = self.complete(req).await?;
        on_delta(&r.text);
        Ok(r)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// The recheck's one re-ask goes through the run's seam (#582): a short network drop is
/// waited out like any call of a run, and the call settles the part.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_re_asked_call_waits_out_a_short_network_drop() {
    let waits = crate::network_wait::InstantWaits::install();
    let saved = saved_run(UNREADABLE).await;
    let llm = DropsFirst {
        down: 1,
        inner: Counting::with(|req| disjoint_objects(&asked(req))),
        seen: AtomicUsize::new(0),
    };
    let c = ctx(&saved);
    let done = recheck_saved_run(
        &inputs(&saved, &c, ReaskFlag::Allow { max_parts: 5 }, false),
        Some(&llm),
        &mut |_| {},
    )
    .await;
    assert!(
        done.is_ok(),
        "the drop was waited out: {:?}",
        done.as_ref().err()
    );
    assert_eq!(
        waits.waits(),
        vec![crate::network_wait::NETWORK_WAIT_STEPS[0]]
    );
    assert_eq!(llm.inner.calls(), 1, "answered once, after the wait");
}

// ── #584 review round 1: the re-asked clone check part in the client report's model list ──────

/// Give the saved run's report and ledger file a model stage record, as a run saved by a build
/// with the record has: the finder and the first build's two clone check calls.
fn with_model_stage_record(saved: &Saved, judge_model: &str) {
    use crate::stage_telemetry::{Stage, StageMeter};
    let meter = StageMeter::default();
    let call = |model: &str| LlmResponse {
        reported_model: None,
        cli_cost_usd: None,
        elapsed_ms: None,
        text: String::new(),
        model: model.to_string(),
        backend: "api".to_string(),
        cost_usd: Some(0.001),
        input_tokens: Some(100),
        output_tokens: Some(10),
        cache_read_input_tokens: 0,
        cache_creation_input_tokens: 0,
        or_cache_discount: None,
        truncated: false,
    };
    meter.record(Stage::Finder, &call("acme-finder-model"));
    meter.record(Stage::CloneJudge, &call(judge_model));
    meter.record(Stage::CloneJudge, &call(judge_model));
    let record = crate::stage_models::RecordedStageModels::from_telemetry(&meter.snapshot(0));
    let report_path = crate::run_store::runs_dir()
        .join(&saved.run_id)
        .join(REPORT_FILE);
    let mut report: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&report_path).unwrap()).unwrap();
    report["ledger"]["model_stages"] = serde_json::to_value(&record).unwrap();
    std::fs::write(&report_path, serde_json::to_vec(&report).unwrap()).unwrap();
    std::fs::write(
        &saved.ledger_file,
        serde_json::to_vec(&report["ledger"]).unwrap(),
    )
    .unwrap();
}

fn clone_check_line(report: &ScanReport) -> Option<String> {
    crate::report_export::model_stages(report)
        .stages
        .into_iter()
        .find(|s| s.stage == "clone_check")
        .map(|s| s.line)
}

/// A run saved with the record: the re-asked call is added to the clone check, on the run's own
/// model, live, and the client list names it.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_re_asked_clone_check_part_is_added_to_the_runs_model_stages() {
    let saved = saved_run(UNREADABLE).await;
    let run_model = read_record(&saved.run_id)
        .unwrap()
        .pin
        .unwrap()
        .clone_judge_model;
    with_model_stage_record(&saved, &run_model);
    let llm = Counting::with(|req| disjoint_objects(&asked(req)));
    let done = recheck(&saved, ReaskFlag::Allow { max_parts: 5 }, &llm)
        .await
        .expect("the recheck completes");
    assert_eq!(llm.calls(), 1);
    let record = done
        .report
        .ledger
        .model_stages()
        .expect("the record is kept");
    let clone = record
        .stage(crate::stage_telemetry::Stage::CloneJudge)
        .expect("the clone check is recorded");
    assert_eq!(clone.models.get(&run_model).copied(), Some(3), "{clone:?}");
    assert_eq!(clone.modes.get("live").copied(), Some(3), "{clone:?}");
    assert!(
        record
            .stage(crate::stage_telemetry::Stage::Finder)
            .is_some(),
        "the other stages are kept"
    );
    // The two calls the run saved went out on the API at the stage's effort; the re-asked one
    // came back from a test double that is not the API, so it set none (#661).
    let seeded = crate::stage_telemetry::effort_key_of(
        crate::stage_telemetry::Stage::CloneJudge,
        &run_model,
        "api",
    );
    let effort = if seeded == "default" {
        "default".to_string()
    } else {
        format!("{seeded} and default")
    };
    assert_eq!(
        clone_check_line(&done.report),
        Some(format!(
            "Clone check: {run_model}, {effort} reasoning effort, live."
        ))
    );
}

/// A run saved before the record existed: the re-asked part starts a partial record, so the
/// clone check names the model it ran on this build and the rest stays the older run's.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_re_asked_clone_check_part_on_an_older_run_is_listed_with_its_model() {
    let saved = saved_run(UNREADABLE).await;
    let run_model = read_record(&saved.run_id)
        .unwrap()
        .pin
        .unwrap()
        .clone_judge_model;
    let mut llm = Counting::with(|req| disjoint_objects(&asked(req)));
    llm.backend = "cli";
    let done = recheck(&saved, ReaskFlag::Allow { max_parts: 5 }, &llm)
        .await
        .expect("the recheck completes");
    let record = done
        .report
        .ledger
        .model_stages()
        .expect("the re-asked part is recorded");
    assert!(record.partial, "the run predates the record");
    let key = format!("{run_model} (requested)");
    assert_eq!(
        record
            .stage(crate::stage_telemetry::Stage::CloneJudge)
            .and_then(|s| s.models.get(&key).copied()),
        Some(1)
    );
    assert_eq!(
        clone_check_line(&done.report),
        Some(format!(
            "Clone check: {key}, the Claude CLI's default reasoning effort, live."
        ))
    );
    // The operator telemetry names the call the same way.
    let telemetry = done.report.ledger.stage_telemetry().expect("telemetry");
    let judge = telemetry
        .stages
        .iter()
        .find(|r| r.stage == crate::stage_telemetry::Stage::CloneJudge)
        .unwrap();
    assert_eq!(
        judge.usage.models.get(&key).copied(),
        Some(1),
        "{:?}",
        judge.usage.models
    );
}

/// #661: the re-asked call adds its effort to the clone check beside its model, keyed as the
/// stage meter keys it, and the client list names it.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_re_asked_clone_check_part_adds_its_effort_to_the_runs_model_stages() {
    use crate::stage_telemetry::{effort_key_of, Stage};
    let saved = saved_run(UNREADABLE).await;
    let run_model = read_record(&saved.run_id)
        .unwrap()
        .pin
        .unwrap()
        .clone_judge_model;
    with_model_stage_record(&saved, &run_model);
    let mut llm = Counting::with(|req| disjoint_objects(&asked(req)));
    llm.backend = "api";
    recheck(&saved, ReaskFlag::Allow { max_parts: 5 }, &llm)
        .await
        .map(|done| {
            let record = done
                .report
                .ledger
                .model_stages()
                .expect("the record is kept");
            let clone = record.stage(Stage::CloneJudge).expect("the clone check");
            let effort = effort_key_of(Stage::CloneJudge, &run_model, "api");
            assert!(!effort.is_empty(), "an effort key is never empty");
            assert_eq!(clone.efforts.get(&effort).copied(), Some(3), "{clone:?}");
            let line = clone_check_line(&done.report).expect("listed");
            assert!(line.contains(" reasoning effort, live."), "{line}");
        })
        .expect("the recheck completes");
}

// ── A clone check part judged in part, batch by batch (#594) ─────────────────────────────────

/// The family id a candidate's rows carry (`captures["family"]`).
fn family_of(id: &str) -> String {
    id.strip_prefix(&format!("{}:", RULE.id()))
        .unwrap_or(id)
        .to_string()
}

/// One function whose statements follow a sequence unique to family `i`, so no two families share
/// a run of tokens long enough to be one clone candidate.
fn shaped_body(i: usize, name: &str, rate: &str) -> String {
    let shapes = [
        "  const v = order.a * user.b;\n",
        "  if (order.a > user.b) {\n    return order.c;\n  }\n",
        "  total = total + order.a - user.b;\n",
        "  for (const x of order.items) {\n    total += x.p;\n  }\n",
        "  if (user.a && !order.b) {\n    total = 0;\n  }\n",
        "  total = order.a ? user.b : order.c;\n",
    ];
    let mut s = (i as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut out = format!("export function {name}(order, user) {{\n  let total = {rate};\n");
    for _ in 0..14 {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        out.push_str(shapes[(s % 6) as usize]);
    }
    out.push_str("  return total;\n}\n");
    out
}

/// A decision written twice in each of `n` structurally different shapes, so the clone search finds
/// `n` candidates for the rule.
fn many_family_repo(n: usize) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let g = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .current_dir(dir.path())
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    };
    g(&["init", "-q", "-b", "main"]);
    g(&["config", "user.email", "t@example.com"]);
    g(&["config", "user.name", "T"]);
    for i in 0..n {
        std::fs::create_dir_all(dir.path().join(format!("src/a{i}"))).unwrap();
        std::fs::create_dir_all(dir.path().join(format!("src/b{i}"))).unwrap();
        std::fs::write(
            dir.path().join(format!("src/a{i}/total.ts")),
            shaped_body(i, &format!("applyA{i}"), "0.2"),
        )
        .unwrap();
        std::fs::write(
            dir.path().join(format!("src/b{i}/summary.ts")),
            shaped_body(i, &format!("quoteB{i}"), "0.15"),
        )
        .unwrap();
    }
    g(&["add", "."]);
    g(&["commit", "-q", "-m", "decisions, written twice"]);
    dir
}

/// Give the stored calls of a quarantined run the several attempts a resumed run holds: every
/// stored call is from attempt 5 (the final one, which sealed the saved report); batches 1 and 3
/// also hold an earlier answer from attempt 3 that the final attempt superseded (stored in an
/// slot after the final one but with an earlier time, so only the time orders them); the
/// delta batch gets its own attempts by `third`.
fn shape_attempts(store: &RunStore, log: &AskLog, batches: &[Vec<String>], third: Third) {
    use crate::run_store::journal::EntryStatus;
    let at = |day: u32| format!("2026-11-{day:02}T10:00:00Z");
    for mut file in call_files(store) {
        let Some((_, want)) = log.iter().find(|(k, _)| *k == file.key) else {
            continue;
        };
        let first_ask = log.iter().find(|(_, w)| w == want).map(|(k, _)| k.clone());
        for entry in file.entries.values_mut() {
            entry.attempt = 5;
            entry.at = at(26);
        }
        let save = |file: &crate::run_store::journal::CallFile| {
            std::fs::write(
                store.dir().join("calls").join(format!("{}.json", file.key)),
                serde_json::to_vec(file).unwrap(),
            )
            .unwrap();
        };
        let template = file.entries.values().next().cloned();
        let (Some(template), true) = (template, first_ask.as_deref() == Some(file.key.as_str()))
        else {
            save(&file);
            continue;
        };
        let mut extra: Vec<(u32, u32, String)> = Vec::new();
        if *want == batches[0] {
            let one = serde_json::json!({"verdicts": [{"id": want[0], "verdict": "same_decision",
                "concept": "the discount"}]});
            extra.push((3, 24, one.to_string()));
        } else if *want == batches[2] {
            extra.push((3, 24, disjoint_objects_with(want, "different")));
        } else if *want == batches[1] {
            match third {
                Third::QuarantinedUnreadableDelta => {
                    extra.push((3, 24, "no verdicts".to_string()));
                    extra.push((4, 25, "still none".to_string()));
                }
                Third::QuarantinedAnsweredAfterSeal => {
                    extra.push((3, 24, "no verdicts".to_string()));
                    extra.push((4, 25, "still none".to_string()));
                    // After the seal (day 27) and made by a later attempt: Done, and readable.
                    extra.push((7, 28, disjoint_objects_with(want, "same_decision")));
                }
                Third::QuarantinedEarliestReads => {
                    extra.push((3, 24, disjoint_objects_with(want, "same_decision")));
                    extra.push((4, 25, "no verdicts".to_string()));
                }
                _ => {}
            }
        }
        let first_free = file.entries.keys().max().map_or(0, |m| m + 1);
        for (next, (attempt, day, text)) in (first_free..).zip(extra) {
            let mut entry = template.clone();
            entry.attempt = attempt;
            entry.at = at(day);
            entry.status = if attempt == 7 {
                EntryStatus::Done
            } else {
                EntryStatus::Rejected
            };
            if let Some(r) = entry.response.as_mut() {
                r.text = text;
            }
            file.entries.insert(next, entry);
        }
        save(&file);
    }
}

/// What the first build left of the third batch of [`three_batch_run`].
#[derive(Clone, Copy, PartialEq)]
enum Third {
    /// The a7e1e1d5 shape: batch 1 answered `different` for all (no rows), batch 2 answered with
    /// prose the old reader turned down (now read as `different`), batch 3 answered `unsure` for
    /// its first candidate and `different` for the rest (held rows), and the finish of that build
    /// set EVERY stored reply to Rejected.
    QuarantinedDifferent,
    /// As above, but the delta batch now reads as confirmed.
    QuarantinedConfirmed,
    /// As above, but no stored entry of the delta batch reads (three attempts of prose).
    QuarantinedUnreadableDelta,
    /// As above, but only the delta batch's EARLIEST entry (attempt 3) reads now.
    QuarantinedEarliestReads,
    /// The delta batch holds [unusable a3, unusable a4, unusable a5, done a7]: a7 is a recheck's
    /// own re-ask, made after the saved report was sealed (at the end of attempt 5), and the
    /// run's record names attempt 7 as its latest.
    QuarantinedAnsweredAfterSeal,
    /// Prose nothing reads.
    Unreadable,
    /// Prose nothing reads, for batch 2 as well: one failed part with two batches unread.
    TwoUnreadable,
    /// A reply the current reader reads, for every candidate.
    Readable,
    /// A reply the current reader reads for all but one of its candidates.
    Partial,
    /// The scan never batched the candidates this way: its verdict cache held the first candidate,
    /// so its batches are shifted by one and none of the rebuilt keys 1 to 3 has a stored call.
    Shifted,
}

/// Each request a scripted model saw: its digest and the candidate ids it asked about.
type AskLog = Vec<(String, Vec<String>)>;

struct ThreeBatches {
    saved: Saved,
    /// The candidate ids of each batch, in the order asked.
    batches: Vec<Vec<String>>,
    /// The rows the first build saved for the rule (the good batch's), as saved.
    saved_rows: Vec<Finding>,
}

/// A saved run with three judge batches for one rule, the way the scan leaves it: batch 1 was
/// answered with good verdicts and merged (one candidate judged `different`, one `unsure`, the
/// rest `same_decision`); batch 2 was answered with prose the first build's reader turned down
/// and the current one reads; batch 3 was answered with prose nothing reads, unless
/// `Third::Readable`.
async fn three_batch_run(third: Third) -> ThreeBatches {
    three_batch_run_with(third, 0, false).await
}

/// [`three_batch_run`] with `finder` finder rows of the rule's id in the saved report, sealed with
/// the rest (no clone tool, finder captures, no family). With `borrow_family` the first carries
/// the family of a candidate of the second batch anyway, which a finder row must never be read as.
async fn three_batch_run_with(third: Third, finder: usize, borrow_family: bool) -> ThreeBatches {
    let state = state_dir();
    let repo = many_family_repo(22);
    let store = new_run(repo.path());
    let files = rule_files(repo.path());
    let armed: std::collections::HashSet<&str> = [RULE.id()].into_iter().collect();
    let mut set = camerata_checks::clone_rules::candidates(&files, &armed);
    let ids: Vec<String> = set.by_rule[&RULE].iter().map(|c| c.id.clone()).collect();
    if third == Third::Shifted {
        // The verdict cache served the first candidate: the scan batched the rest.
        set.by_rule.get_mut(&RULE).unwrap().remove(0);
    }
    let size = crate::onboard::clone_advisory::BATCH_SIZE;
    assert!(
        ids.len() > 2 * size + 1 && ids.len() <= 3 * size,
        "the fixture holds three batches of candidates: {}",
        ids.len()
    );
    let batches: Vec<Vec<String>> = ids.chunks(size).map(<[String]>::to_vec).collect();
    let judge_model = store.record().pin.unwrap().clone_judge_model;
    let first = if third == Third::Shifted {
        ids[1..=size].to_vec()
    } else {
        batches[0].clone()
    };
    let quarantined = matches!(
        third,
        Third::QuarantinedDifferent
            | Third::QuarantinedConfirmed
            | Third::QuarantinedUnreadableDelta
            | Third::QuarantinedEarliestReads
            | Third::QuarantinedAnsweredAfterSeal
    );
    let last = batches[2].clone();
    let log: Arc<std::sync::Mutex<AskLog>> = Arc::default();
    let seen = log.clone();
    let stub = Counting::with(move |req| {
        let want = asked(req);
        seen.lock()
            .unwrap()
            .push((crate::run_store::journal::request_key(req), want.clone()));
        if quarantined && (want == first || want == last) {
            let verdicts: Vec<serde_json::Value> = want
                .iter()
                .enumerate()
                .map(|(i, id)| {
                    let word = if want == last && i == 0 {
                        "unsure"
                    } else {
                        "different"
                    };
                    serde_json::json!({"id": id, "verdict": word, "concept": "the discount"})
                })
                .collect();
            serde_json::json!({ "verdicts": verdicts }).to_string()
        } else if !quarantined && want == first {
            let verdicts: Vec<serde_json::Value> = want
                .iter()
                .enumerate()
                .map(|(i, id)| {
                    // One held candidate: the rest judged different, so no saved row sits at
                    // a place a fresh row of another candidate would land on.
                    let word = if i == 1 { "unsure" } else { "different" };
                    serde_json::json!({"id": id, "verdict": word, "concept": "the discount"})
                })
                .collect();
            serde_json::json!({ "verdicts": verdicts }).to_string()
        } else {
            "I cannot give verdicts for these.".to_string()
        }
    });
    let journal = JournalLlm::new(&stub, store.clone());
    let mut cache = VerdictCache::default();
    let outcome = crate::prompt_frame::with_seed(
        Some(store.nonce_seed()),
        judge_clone_candidates(
            Some(&journal),
            JudgeRequest {
                repo: REPO,
                files: &files,
                set,
                judge_model: &judge_model,
                corpus: None,
                unavailable_reason: "",
            },
            &mut cache,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(outcome.failed.len(), 1, "the judge failed in part");
    assert!(
        outcome.not_assessed.is_empty(),
        "a part judged in part saves confirmed rows"
    );
    // The first build turned the replies of batches 2 and 3 down; the current reader may read
    // them. Each stored call is matched to its batch by the ids it asked about.
    let log = log.lock().unwrap().clone();
    for mut file in call_files(&store) {
        let Some((_, want)) = log.iter().find(|(k, _)| *k == file.key) else {
            continue;
        };
        if quarantined && *want != batches[1] {
            for entry in file.entries.values_mut() {
                entry.status = crate::run_store::journal::EntryStatus::Rejected;
                if *want == batches[0] {
                    // The original parse read it through a markdown fence.
                    if let Some(r) = entry.response.as_mut() {
                        r.text = format!("```json\n{}\n```", r.text);
                    }
                }
            }
            std::fs::write(
                store.dir().join("calls").join(format!("{}.json", file.key)),
                serde_json::to_vec(&file).unwrap(),
            )
            .unwrap();
            continue;
        }
        let text = if *want == batches[1]
            && matches!(
                third,
                Third::QuarantinedUnreadableDelta
                    | Third::QuarantinedEarliestReads
                    | Third::QuarantinedAnsweredAfterSeal
                    | Third::TwoUnreadable
            ) {
            None
        } else if *want == batches[1] {
            let word = if third == Third::QuarantinedDifferent {
                "different"
            } else {
                "same_decision"
            };
            Some(disjoint_objects_with(&batches[1], word))
        } else if *want == batches[2] && third == Third::Readable {
            Some(disjoint_objects(&batches[2]))
        } else if *want == batches[2] && third == Third::Partial {
            Some(disjoint_objects(&batches[2][..batches[2].len() - 1]))
        } else {
            None
        };
        if let Some(text) = text {
            for entry in file.entries.values_mut() {
                if let Some(r) = entry.response.as_mut() {
                    r.text = text.clone();
                }
                if quarantined {
                    entry.status = crate::run_store::journal::EntryStatus::Rejected;
                }
                if third == Third::Partial && *want == batches[2] {
                    // Turned down whole, so the journal asks again rather than replays it.
                    entry.status = crate::run_store::journal::EntryStatus::Rejected;
                }
            }
            std::fs::write(
                store.dir().join("calls").join(format!("{}.json", file.key)),
                serde_json::to_vec(&file).unwrap(),
            )
            .unwrap();
        }
    }
    if quarantined {
        shape_attempts(&store, &log, &batches, third);
    }
    let mut rows = vec![finding("SEC-NO-RAW-SQL-1", "src/db.ts", 20)];
    rows.extend(outcome.findings.clone());
    for i in 0..finder {
        let mut row = finding(RULE.id(), &format!("src/finder{i}.ts"), i + 1);
        row.captures
            .insert("finder-piece".to_string(), format!("piece-{i}"));
        row.captures
            .insert("stage1_verdict".to_string(), "confirmed".to_string());
        if borrow_family && i == 0 {
            row.captures
                .insert("family".to_string(), family_of(&batches[1][0]));
        }
        rows.push(row);
    }
    let mut ledger = ScanLedger::new();
    crate::onboard::clone_advisory::record_in_ledger(&mut ledger, REPO, &outcome);
    let mut report = report_of(&rows);
    report.failed_passes = outcome.failed.clone();
    report.ledger = ledger;
    report.provenance.finished_at = if quarantined {
        // The first build's last attempt (day 26) sealed the report on day 27.
        "2026-11-27T10:00:00Z".to_string()
    } else {
        // Sealed now, after every call the first build made, as a real run stamps it (#617).
        chrono::Utc::now().to_rfc3339()
    };
    // Sealed twice: a saved report's rows already carry the roles the seal's grouping gave them,
    // so the recheck's own seal leaves them as they are.
    let sealed = report.seal().into_inner().seal();
    // The rows as the first build saved them: sealed, with their keys.
    let saved_rows: Vec<Finding> = sealed
        .findings
        .iter()
        .filter(|f| f.rule_id == RULE.id())
        .cloned()
        .collect();
    crate::run_store::write_report(&store.dir().join(REPORT_FILE), &sealed).unwrap();
    let ledger_file = state.0.path().join("o-r.ledger.json");
    std::fs::write(&ledger_file, serde_json::to_vec(&sealed.ledger).unwrap()).unwrap();
    finish_run(&store, &sealed, false, ExportRefusal::None).unwrap();
    let run_id = store.run_id();
    drop(store);
    let path = crate::run_store::runs_dir().join(&run_id).join("run.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let build = if quarantined { LEGACY_BUILD } else { BUILD_A };
    if quarantined {
        // The run was resumed up to its fifth attempt, which sealed the saved report.
        v["attempt"] = serde_json::json!(if third == Third::QuarantinedAnsweredAfterSeal {
            7
        } else {
            5
        });
    }
    v["pin"]["build"]["commit"] = serde_json::json!(build);
    v["pin"]["build"]["dirty"] = serde_json::json!(false);
    std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
    ThreeBatches {
        saved: Saved {
            run_id,
            repo,
            ledger_file,
            _state: state,
        },
        batches,
        saved_rows,
    }
}

/// The saved files a refused recheck must leave as they were.
fn saved_bytes(saved: &Saved) -> Vec<Vec<u8>> {
    let dir = crate::run_store::runs_dir().join(&saved.run_id);
    [
        dir.join(REPORT_FILE),
        dir.join("run.json"),
        saved.ledger_file.clone(),
    ]
    .iter()
    .map(|p| std::fs::read(p).unwrap())
    .collect()
}

/// Change the saved report's rows in place, leaving everything else (the seal's inputs, the
/// ledger) as saved.
fn edit_saved_findings(dir: &std::path::Path, edit: impl FnOnce(&mut Vec<serde_json::Value>)) {
    let path = dir.join(REPORT_FILE);
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let rows = v["findings"].as_array_mut().unwrap();
    edit(rows);
    std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
}

/// The good batch's rows after the recheck are the saved rows, field for field (matched by place,
/// since the re-seal may order the rows differently).
fn assert_rows_as_saved(kept: &[&Finding], saved: &[Finding]) {
    assert_eq!(kept.len(), saved.len(), "the same number of rows");
    for was in saved {
        let was = serde_json::to_value(was).unwrap();
        let now = kept
            .iter()
            .map(|f| serde_json::to_value(f).unwrap())
            .find(|n| n["path"] == was["path"] && n["line"] == was["line"])
            .expect("a saved row is still there");
        let differing: Vec<String> = was
            .as_object()
            .unwrap()
            .iter()
            .filter(|(k, v)| now.get(k.as_str()) != Some(*v))
            .map(|(k, v)| format!("{k}: {v} -> {:?}", now.get(k.as_str())))
            .collect();
        assert!(
            differing.is_empty() && now == was,
            "a saved row changed: {differing:?}; was role {:?} now role {:?} at {} {}; saved count {}",
            was.get("group_role"),
            now.get("group_role"),
            was["path"],
            was["line"],
            saved.len()
        );
    }
}

fn rows_of_families<'a>(report: &'a ScanReport, ids: &[String]) -> Vec<&'a Finding> {
    let fams: std::collections::HashSet<String> = ids.iter().map(|i| family_of(i)).collect();
    clone_rows(report)
        .into_iter()
        .filter(|f| {
            f.captures
                .get("family")
                .is_some_and(|fam| fams.contains(fam))
        })
        .collect()
}

/// Without the flag the unreadable batch refuses the recheck, naming it; nothing is asked and no
/// saved file changes.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_part_with_an_unreadable_batch_refuses_naming_it_and_changes_nothing() {
    let run = three_batch_run(Third::Unreadable).await;
    let before = saved_bytes(&run.saved);
    let llm = Counting::garbage();
    let Err(RecheckError::Refused(why)) = recheck(&run.saved, ReaskFlag::Off, &llm).await else {
        panic!("expected a refusal");
    };
    assert!(
        why.contains("batch 3 of 3"),
        "names the unreadable batch: {why}"
    );
    assert!(
        !why.contains("batch 1 of 3") && !why.contains("batch 2 of 3"),
        "names only the batch left: {why}"
    );
    assert!(!why.contains("Resume the run"), "{why}");
    assert_eq!(llm.calls(), 0);
    assert_eq!(saved_bytes(&run.saved), before, "saved files untouched");
}

/// With the flag: exactly one call (the unreadable batch), the good batch's saved rows are
/// byte-identical, the rejected-but-readable batch's verdicts are added with no call, and no
/// candidate has a second row.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn with_the_flag_one_call_is_made_good_rows_stay_and_the_readable_batch_is_added() {
    let run = three_batch_run(Third::Unreadable).await;
    let log: Arc<std::sync::Mutex<Vec<Vec<String>>>> = Arc::default();
    let seen = log.clone();
    let llm = Counting::with(move |req| {
        seen.lock().unwrap().push(asked(req));
        disjoint_objects(&asked(req))
    });
    let done = recheck(&run.saved, ReaskFlag::Allow { max_parts: 5 }, &llm)
        .await
        .expect("the recheck passes");
    assert_eq!(llm.calls(), 1, "only the unreadable batch is asked");
    assert_eq!(
        log.lock().unwrap().as_slice(),
        &[run.batches[2].clone()],
        "and it asks only about its own candidates"
    );
    let report = &done.report;
    assert!(
        report.failed_passes.is_empty(),
        "{:?}",
        report.failed_passes
    );
    // The good batch's saved rows, byte for byte.
    let kept = rows_of_families(report, &run.batches[0]);
    assert_rows_as_saved(&kept, &run.saved_rows);
    // The rejected-but-readable batch and the asked batch got their rows, once each.
    for batch in [&run.batches[1], &run.batches[2]] {
        // (The collapse may fold rows of different candidates into one survivor.)
        assert!(
            !rows_of_families(report, batch).is_empty(),
            "the batch's candidates are judged"
        );
    }
    // No candidate is merged twice: a (family, path, line) row occurs once.
    let mut seen_rows = std::collections::HashSet::new();
    for f in clone_rows(report) {
        let key = (
            f.captures.get("family").cloned(),
            f.path.clone(),
            f.line,
            f.needs_review,
        );
        assert!(seen_rows.insert(key.clone()), "a second row for {key:?}");
    }
    assert!(
        clone_rows(report)
            .iter()
            .all(|f| !matches!(f.kind, Some(FindingKind::NotAssessed(_)))),
        "the part is settled: no not-assessed row"
    );
}

/// With only a good batch and a rejected-but-readable one, the part is settled from the run's own
/// stored replies: zero calls, nothing left unfinished.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_good_batch_and_readable_ones_finish_with_zero_calls() {
    let run = three_batch_run(Third::Readable).await;
    let llm = Counting::garbage();
    let done = recheck(&run.saved, ReaskFlag::Off, &llm)
        .await
        .expect("the recheck passes");
    assert_eq!(llm.calls(), 0);
    assert!(done.report.incomplete_reasons().is_empty());
    let kept = rows_of_families(&done.report, &run.batches[0]);
    assert_rows_as_saved(&kept, &run.saved_rows);
}

/// A saved row of a candidate whose batch was never merged cannot be tied to the batches: a second
/// row would follow, so the recheck refuses rather than guess.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_saved_row_for_a_candidate_of_an_unmerged_batch_refuses_naming_the_part() {
    let run = three_batch_run(Third::Readable).await;
    let dir = crate::run_store::runs_dir().join(&run.saved.run_id);
    edit_saved_findings(&dir, |rows| {
        let mut stray = rows[1].clone();
        stray["captures"]["family"] = serde_json::json!(family_of(&run.batches[1][0]));
        rows.push(stray);
    });
    let before = saved_bytes(&run.saved);
    let llm = Counting::garbage();
    let Err(RecheckError::Refused(why)) = recheck(&run.saved, ReaskFlag::Off, &llm).await else {
        panic!("expected a refusal");
    };
    assert!(why.contains(RULE.id()) && why.contains("judged"), "{why}");
    assert!(!why.contains("Resume the run"), "{why}");
    assert_eq!(llm.calls(), 0);
    assert_eq!(saved_bytes(&run.saved), before);
}

/// A good batch whose confirmed candidate has no saved row cannot be tied either: refused.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_good_batch_whose_confirmed_candidate_has_no_saved_row_refuses() {
    let run = three_batch_run(Third::Readable).await;
    let dir = crate::run_store::runs_dir().join(&run.saved.run_id);
    let gone = family_of(&run.batches[0][1]);
    edit_saved_findings(&dir, |rows| {
        rows.retain(|r| r["captures"]["family"] != serde_json::json!(gone));
    });
    let llm = Counting::garbage();
    let Err(RecheckError::Refused(why)) = recheck(&run.saved, ReaskFlag::Off, &llm).await else {
        panic!("expected a refusal");
    };
    assert!(why.contains(RULE.id()), "{why}");
    assert_eq!(llm.calls(), 0);
}

/// A stored reply that covers all but one of a batch's candidates does not settle it: without
/// the flag the recheck refuses, naming the batch and what is left, and changes nothing.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_stored_reply_that_misses_a_candidate_does_not_settle_its_batch() {
    let run = three_batch_run(Third::Partial).await;
    let before = saved_bytes(&run.saved);
    let llm = Counting::garbage();
    let Err(RecheckError::Refused(why)) = recheck(&run.saved, ReaskFlag::Off, &llm).await else {
        panic!("expected a refusal");
    };
    assert!(why.contains("batch 3 of 3"), "{why}");
    let n = run.batches[2].len();
    assert!(
        why.contains(&format!("{} of {n}", n - 1)),
        "names what the stored reply covers: {why}"
    );
    assert_eq!(llm.calls(), 0);
    assert_eq!(saved_bytes(&run.saved), before);
}

/// With the flag the partly read batch is asked once; a reply that is still partial refuses,
/// naming the batch and the count left, and the saved files stay as they were.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_re_asked_reply_that_is_still_partial_refuses_naming_the_count_left() {
    let run = three_batch_run(Third::Partial).await;
    let before = saved_bytes(&run.saved);
    let llm = Counting::with(|req| {
        let ids = asked(req);
        disjoint_objects(&ids[..ids.len() - 1])
    });
    let Err(RecheckError::Refused(why)) =
        recheck(&run.saved, ReaskFlag::Allow { max_parts: 5 }, &llm).await
    else {
        panic!("expected a refusal");
    };
    assert_eq!(llm.calls(), 1);
    let n = run.batches[2].len();
    assert!(
        why.contains("batch 3 of 3") && why.contains(&format!("1 of {n} candidates left")),
        "{why}"
    );
    assert_eq!(saved_bytes(&run.saved), before);
}

/// #863: the API key line counts clone check PARTS. One failed part with two batches no stored
/// reply settles is one part, though the recheck asks it in two calls (the dry run says
/// "ask 2 batch(es)").
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_key_line_counts_one_part_with_two_unread_batches_as_one_part() {
    let run = three_batch_run(Third::TwoUnreadable).await;
    let plan = plan_text(&run.saved, ReaskFlag::Allow { max_parts: 5 }).await;
    assert!(plan.contains("ask 2 batch(es) once each"), "{plan}");
    let llm = Counting::with(|req| disjoint_objects(&asked(req)));
    let calls = std::sync::OnceLock::new();
    let c = ctx(&run.saved);
    let inputs = RecheckInputs {
        model_calls: Some(&calls),
        ..inputs(&run.saved, &c, ReaskFlag::Allow { max_parts: 5 }, false)
    };
    recheck_saved_run(&inputs, Some(&llm), &mut |_| {})
        .await
        .expect("the two batches settle the part");
    assert_eq!(llm.calls(), 2, "one call for each unread batch");
    assert_eq!(
        calls.get().copied(),
        Some(ModelCalls {
            clone_parts: 1,
            rule_fit_ids: 0
        }),
        "the key line counts parts, not batches"
    );
}

/// The scan batched only the candidates its verdict cache did not hold; the run does not record
/// which those were, so a batch whose rebuilt request has no stored call cannot be shown to be
/// one the scan sent. It is never asked, flag or not.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_batch_with_no_stored_call_is_never_asked() {
    let run = three_batch_run(Third::Shifted).await;
    let before = saved_bytes(&run.saved);
    let llm = Counting::with(|req| disjoint_objects(&asked(req)));
    let Err(RecheckError::Refused(why)) =
        recheck(&run.saved, ReaskFlag::Allow { max_parts: 9 }, &llm).await
    else {
        panic!("expected a refusal");
    };
    assert_eq!(llm.calls(), 0, "nothing the scan never sent is asked");
    assert!(why.contains("cannot be reproduced"), "{why}");
    assert_eq!(saved_bytes(&run.saved), before);
}

/// The recheck lets go of the run's folder when it is done: the run control the re-ask went
/// through must not hold it (and its lock) past the recheck.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_recheck_lets_go_of_the_run_folder_when_it_is_done() {
    let saved = saved_run(UNREADABLE).await;
    let llm = Counting::with(|req| disjoint_objects(&asked(req)));
    let c = ctx(&saved);
    let control = Arc::new(crate::operator_stop::RunControl::new());
    let done = crate::operator_stop::with_run_control(
        control.clone(),
        recheck_saved_run(
            &inputs(&saved, &c, ReaskFlag::Allow { max_parts: 5 }, false),
            Some(&llm),
            &mut |_| {},
        ),
    )
    .await
    .expect("the one call settles it");
    assert_eq!(llm.calls(), 1);
    drop(done);
    assert!(
        control.run_id().is_none(),
        "the run control still holds the run's folder after the recheck"
    );
}

/// An operator stop that lands after the recheck let go of its folder still
/// names the run (for `--resume`) and writes its failure report beside the run's ledger.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_recheck_control_still_names_its_run_and_ledger_after_it_lets_go() {
    let saved = saved_run(UNREADABLE).await;
    let llm = Counting::with(|req| disjoint_objects(&asked(req)));
    let c = ctx(&saved);
    let inputs = inputs(&saved, &c, ReaskFlag::Allow { max_parts: 5 }, false);
    let control = Arc::new(crate::operator_stop::RunControl::new());
    let done = crate::operator_stop::with_run_control(
        control.clone(),
        recheck_saved_run(&inputs, Some(&llm), &mut |_| {}),
    )
    .await
    .expect("the one call settles it");
    drop(done);
    assert!(control.store().is_none(), "the folder was let go");
    assert_eq!(
        control.last_run_id().as_deref(),
        Some(saved.run_id.as_str()),
        "a stop after the recheck let go of its folder no longer names the run"
    );
    assert_eq!(
        control.ledger_file().as_deref(),
        Some(inputs.ledger_file),
        "a stop of the recheck has no ledger to write its failure report beside"
    );
}

// ── Finder rows that share the clone rule's id are never clone rows ─────────────────────────────

/// The finder rows of the saved report, as saved.
fn saved_finder_rows(run: &ThreeBatches) -> Vec<serde_json::Value> {
    let dir = crate::run_store::runs_dir().join(&run.saved.run_id);
    let v: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join(REPORT_FILE)).unwrap()).unwrap();
    v["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["captures"]["finder-piece"] != serde_json::Value::Null)
        .cloned()
        .collect()
}

/// The saved report with 17 finder rows of the rule's id: the failed batch is asked once, the part
/// resolves, the finder rows pass through byte for byte, and no candidate is merged twice.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn finder_rows_sharing_the_rule_id_pass_through_and_the_part_resolves() {
    let run = three_batch_run_with(Third::Unreadable, 17, false).await;
    let finder = saved_finder_rows(&run);
    let llm = Counting::with(|req| disjoint_objects(&asked(req)));
    let done = recheck(&run.saved, ReaskFlag::Allow { max_parts: 5 }, &llm)
        .await
        .expect("the part resolves");
    assert_eq!(llm.calls(), 1);
    // Every saved row that is not a clone row, the 17 finder rows and the others, is in the
    // rechecked report whole: every field, serialized, after the settle and the re-seal.
    let dir = crate::run_store::runs_dir().join(&run.saved.run_id);
    let before_report = load_saved_report(&dir, &run.saved.ledger_file).unwrap();
    let after_rows: Vec<serde_json::Value> = done
        .report
        .findings
        .iter()
        .map(|f| serde_json::to_value(f).unwrap())
        .collect();
    let mut kept = 0;
    for row in before_report
        .findings
        .iter()
        .filter(|f| !crate::onboard::clone_advisory::redo::is_clone_row(f))
    {
        kept += 1;
        let was = serde_json::to_value(row).unwrap();
        let same_place = after_rows.iter().find(|r| {
            r["path"] == was["path"] && r["line"] == was["line"] && r["rule_id"] == was["rule_id"]
        });
        let differing: Vec<String> = same_place
            .map(|now| {
                was.as_object()
                    .unwrap()
                    .iter()
                    .filter(|(k, v)| now.get(k.as_str()) != Some(*v))
                    .map(|(k, v)| format!("{k}: {v} -> {:?}", now.get(k.as_str())))
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            after_rows.contains(&was),
            "a saved non-clone row changed or is gone: {} {}:{} {differing:?}",
            row.rule_id,
            row.path,
            row.line
        );
    }
    assert!(
        kept >= 18,
        "the finder rows and the other row were compared: {kept}"
    );
    let after: Vec<serde_json::Value> = done
        .report
        .findings
        .iter()
        .filter(|f| f.preview_tool.is_none() && f.captures.contains_key("finder-piece"))
        .map(|f| serde_json::to_value(f).unwrap())
        .collect();
    assert_eq!(after.len(), 17, "every finder row is still there");
    for (was, now) in finder.iter().zip(&after) {
        assert_eq!(was["captures"], now["captures"]);
        assert_eq!((&was["path"], &was["line"]), (&now["path"], &now["line"]));
    }
    let mut seen = std::collections::HashSet::new();
    for f in clone_rows(&done.report)
        .into_iter()
        .filter(|f| f.preview_tool.is_some())
    {
        let key = (f.captures.get("family").cloned(), f.path.clone(), f.line);
        assert!(seen.insert(key.clone()), "a second row for {key:?}");
    }
}

/// A finder row is never counted as a judged candidate and never blocks the tie, even one that
/// carries a family capture of an unmerged batch's candidate.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_finder_row_never_blocks_the_tie_even_with_a_borrowed_family() {
    let run = three_batch_run_with(Third::Readable, 3, true).await;
    let llm = Counting::garbage();
    let done = recheck(&run.saved, ReaskFlag::Off, &llm)
        .await
        .expect("finder rows do not block the tie");
    assert_eq!(llm.calls(), 0);
    assert!(done.report.incomplete_reasons().is_empty());
}

/// With finder rows present and an unreadable batch, no flag: the refusal names the batch, not a
/// row that "names no candidate".
#[tokio::test]
#[serial_test::serial(process_env)]
async fn with_finder_rows_an_unreadable_batch_is_named_not_the_finder_rows() {
    let run = three_batch_run_with(Third::Unreadable, 17, false).await;
    let before = saved_bytes(&run.saved);
    let llm = Counting::garbage();
    let Err(RecheckError::Refused(why)) = recheck(&run.saved, ReaskFlag::Off, &llm).await else {
        panic!("expected a refusal");
    };
    assert!(why.contains("batch 3 of 3"), "{why}");
    assert!(!why.contains("names no candidate"), "{why}");
    assert_eq!(llm.calls(), 0);
    assert_eq!(saved_bytes(&run.saved), before);
}

// ── The dry-run is the real recheck's own checks, stopped before any call or write ──────────────

async fn plan_text(saved: &Saved, reask: ReaskFlag) -> String {
    let c = ctx(saved);
    plan_saved_run(&inputs(saved, &c, reask, false))
        .await
        .expect("a plan is always printed")
}

/// The refusal the real recheck makes, and the plan that must say the same.
async fn assert_plan_says_what_the_real_run_refuses(saved: &Saved, reask: ReaskFlag) {
    let llm = Counting::with(|req| disjoint_objects(&asked(req)));
    let why = match recheck(saved, reask, &llm).await {
        Err(RecheckError::Refused(why)) | Err(RecheckError::AlreadyComplete(why)) => why,
        Ok(_) => panic!("the real recheck was expected to refuse"),
    };
    assert_eq!(llm.calls(), 0, "the real run refused before any call");
    let before = saved_bytes(saved);
    let plan = plan_text(saved, reask).await;
    assert!(
        plan.contains(&format!("the recheck would refuse: {why}")),
        "plan: {plan}\nreal: {why}"
    );
    assert_eq!(saved_bytes(saved), before, "the plan wrote nothing");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_plan_reports_a_changed_tree_as_the_real_run_refuses_it() {
    let saved = saved_run(NORMAL).await;
    std::fs::write(
        saved.repo.path().join("src/new.ts"),
        "export const x = 1;\n",
    )
    .unwrap();
    assert_plan_says_what_the_real_run_refuses(&saved, ReaskFlag::Off).await;
}

/// Changed on purpose (#646): a complete run is no longer refused as such; the plan still says
/// exactly the refusal the real run makes for a complete run whose recheck would need a call.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_plan_reports_a_complete_run_that_would_need_a_call_as_the_real_run_refuses_it() {
    let saved = saved_run(UNREADABLE).await;
    mark_complete(&saved);
    assert_plan_says_what_the_real_run_refuses(&saved, ReaskFlag::Allow { max_parts: 5 }).await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_plan_reports_an_unreproducible_layout_as_the_real_run_refuses_it() {
    let run = three_batch_run(Third::Shifted).await;
    assert_plan_says_what_the_real_run_refuses(&run.saved, ReaskFlag::Allow { max_parts: 9 }).await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_plan_reports_an_exceeded_cap_as_the_real_run_refuses_it() {
    let saved = saved_run(UNREADABLE).await;
    assert_plan_says_what_the_real_run_refuses(&saved, ReaskFlag::Allow { max_parts: 0 }).await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_plan_reports_a_missing_judge_model_as_the_real_run_refuses_it() {
    let saved = saved_run(NORMAL).await;
    let path = crate::run_store::runs_dir()
        .join(&saved.run_id)
        .join("run.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    v["pin"]["clone_judge_model"] = serde_json::json!("");
    std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
    assert_plan_says_what_the_real_run_refuses(&saved, ReaskFlag::Off).await;
}

/// The plan's counts are what the real run then does on the same fixture: one batch asked, two
/// failed of three, one with saved verdicts; and a place where a fresh clone row would land on a
/// saved row is counted.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_plans_counts_equal_what_the_real_run_then_does() {
    let run = three_batch_run_with(Third::Unreadable, 2, false).await;
    let before = saved_bytes(&run.saved);
    let plan = plan_text(&run.saved, ReaskFlag::Allow { max_parts: 5 }).await;
    assert_eq!(saved_bytes(&run.saved), before, "the plan wrote nothing");
    assert!(
        plan.contains("batches rebuilt: 3; with saved verdicts: 1; failed: 2"),
        "{plan}"
    );
    assert!(
        plan.contains("2 finder or other row(s) of the same rule ignored"),
        "{plan}"
    );
    assert!(plan.contains("ask 1 batch(es) once each"), "{plan}");
    assert!(plan.contains("saved rows stay as they are"), "{plan}");
    let llm = Counting::with(|req| disjoint_objects(&asked(req)));
    recheck(&run.saved, ReaskFlag::Allow { max_parts: 5 }, &llm)
        .await
        .expect("the real run does what the plan said");
    assert_eq!(llm.calls(), 1, "exactly the one batch the plan said");
}

// ── The a7e1e1d5 shape: no stored status tells which batch failed ────────────────────────────────

/// What the unsure candidate's saved rows are, for the byte-identical check.
fn held_rows(run: &ThreeBatches) -> Vec<Finding> {
    let fam = family_of(&run.batches[2][0]);
    run.saved_rows
        .iter()
        .filter(|f| f.captures.get("family") == Some(&fam))
        .cloned()
        .collect()
}

/// Every stored reply is Rejected (the quarantine of that build), batch 3 was answered `unsure`
/// with its held rows saved, batch 1 answered `different`, and the delta batch reads now as
/// `different`: zero calls, the settled batches' rows byte-identical, nothing left unfinished.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_quarantined_run_settles_by_its_replies_and_the_delta_reads_with_zero_calls() {
    let run = three_batch_run_with(Third::QuarantinedDifferent, 17, false).await;
    let held = held_rows(&run);
    assert!(
        held.len() >= 2,
        "the unsure candidate has its rows: {}",
        held.len()
    );
    let llm = Counting::garbage();
    let done = recheck(&run.saved, ReaskFlag::Off, &llm)
        .await
        .expect("the delta reads from its stored reply");
    assert_eq!(llm.calls(), 0);
    assert!(done.report.incomplete_reasons().is_empty());
    let kept = rows_of_families(&done.report, &run.batches[2][..1]);
    assert_rows_as_saved(&kept, &held);
}

/// The same, with the delta batch reading as confirmed: its rows are added once, from the stored
/// reply, with zero calls; the settled batch's held rows stay byte for byte.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_quarantined_delta_that_reads_confirmed_adds_its_rows_once() {
    let run = three_batch_run_with(Third::QuarantinedConfirmed, 17, false).await;
    let held = held_rows(&run);
    let llm = Counting::garbage();
    let done = recheck(&run.saved, ReaskFlag::Off, &llm)
        .await
        .expect("the delta reads from its stored reply");
    assert_eq!(llm.calls(), 0);
    assert!(done.report.incomplete_reasons().is_empty());
    assert!(!rows_of_families(&done.report, &run.batches[1]).is_empty());
    assert_rows_as_saved(&rows_of_families(&done.report, &run.batches[2][..1]), &held);
    let mut seen = std::collections::HashSet::new();
    for f in clone_rows(&done.report)
        .into_iter()
        .filter(|f| f.preview_tool.is_some())
    {
        let key = (f.captures.get("family").cloned(), f.path.clone(), f.line);
        assert!(seen.insert(key.clone()), "a second row for {key:?}");
    }
}

/// The dry-run prints each batch's index, candidate count and state.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_plan_prints_each_batchs_state() {
    let run = three_batch_run(Third::QuarantinedConfirmed).await;
    let before = saved_bytes(&run.saved);
    let plan = plan_text(&run.saved, ReaskFlag::Off).await;
    assert_eq!(saved_bytes(&run.saved), before);
    let n2 = run.batches[2].len();
    assert!(
        plan.contains("batch 1 of 3 (16 candidates, 2 stored entries): settled, read by the original build, entry from attempt 5 of the run (2 of 2)"),
        "{plan}"
    );
    assert!(
        plan.contains("batch 2 of 3 (16 candidates, 2 stored entries): delta, not read by the original build, read again at zero calls from the entry from attempt 5 of the run"),
        "{plan}"
    );
    assert!(
        plan.contains(&format!(
            "batch 3 of 3 ({n2} candidates, 2 stored entries): settled, read by the original build, entry from attempt 5 of the run (2 of 2)"
        )),
        "{plan}"
    );
    assert!(plan.contains("the recheck would: read again"), "{plan}");
}

/// Every batch of the run was asked again by each resume: the saved report holds the FINAL
/// attempt's answers, so an earlier attempt's contradicting answer settles nothing, and the run
/// finishes at zero calls.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_final_attempts_entry_settles_a_batch_not_an_earlier_one() {
    let run = three_batch_run(Third::QuarantinedConfirmed).await;
    let llm = Counting::garbage();
    let done = recheck(&run.saved, ReaskFlag::Off, &llm)
        .await
        .expect("the final attempt's entries agree with the saved rows");
    assert_eq!(llm.calls(), 0);
    assert!(done.report.incomplete_reasons().is_empty());
}

/// A recheck's own earlier re-ask (attempt 7, recorded after the saved report was sealed) is never
/// what the original build applied: batches 1 and 3 settle from attempt 5, and batch 2 reads its
/// post-seal answer as the delta, at zero calls, adding its rows once.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_answer_recorded_after_the_seal_is_applied_as_the_delta_not_the_original() {
    let run = three_batch_run(Third::QuarantinedAnsweredAfterSeal).await;
    let held = held_rows(&run);
    let before = saved_bytes(&run.saved);
    let plan = plan_text(&run.saved, ReaskFlag::Off).await;
    assert_eq!(saved_bytes(&run.saved), before);
    assert!(
        plan.contains("batch 2 of 3")
            && plan.contains("answered after the seal, applied as the delta"),
        "{plan}"
    );
    let llm = Counting::garbage();
    let done = recheck(&run.saved, ReaskFlag::Off, &llm)
        .await
        .expect("the post-seal answer is the delta");
    assert_eq!(llm.calls(), 0);
    assert!(done.report.incomplete_reasons().is_empty());
    assert!(!rows_of_families(&done.report, &run.batches[1]).is_empty());
    assert_rows_as_saved(&rows_of_families(&done.report, &run.batches[2][..1]), &held);
}

/// Set the saved report's seal time (`provenance.finished_at`) in place, leaving everything else
/// as saved.
fn set_saved_seal_time(saved: &Saved, finished_at: &str) {
    let path = crate::run_store::runs_dir()
        .join(&saved.run_id)
        .join(REPORT_FILE);
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    v["provenance"]["finished_at"] = serde_json::json!(finished_at);
    std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
}

/// #617: a saved report whose seal time is empty or cannot be read gives the clone check no way
/// to tell a later recheck's own re-ask from the original build's answer. The recheck refuses,
/// naming the cause and what to do, before any call and with no saved file changed, and the dry
/// run says the same refusal. It never falls back to the older rule.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_saved_report_with_no_readable_seal_time_refuses_the_clone_check() {
    for seal in ["", "   ", "not a time"] {
        let run = three_batch_run(Third::QuarantinedAnsweredAfterSeal).await;
        set_saved_seal_time(&run.saved, seal);
        let before = saved_bytes(&run.saved);
        let llm = Counting::garbage();
        let Err(RecheckError::Refused(why)) =
            recheck(&run.saved, ReaskFlag::Allow { max_parts: 5 }, &llm).await
        else {
            panic!("a report with seal time {seal:?} must refuse");
        };
        assert!(
            why.contains("does not record when it was sealed")
                && why.contains("provenance.finished_at")
                && why.contains("Run a new inspection"),
            "{why}"
        );
        assert_eq!(llm.calls(), 0, "nothing was asked");
        assert_eq!(saved_bytes(&run.saved), before, "nothing was changed");
        assert_plan_says_what_the_real_run_refuses(&run.saved, ReaskFlag::Allow { max_parts: 5 })
            .await;
    }
}

/// No entry of the delta batch reads: refused without the flag, naming it; one re-ask with it.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_delta_with_no_readable_entry_is_refused_then_asked_once_with_the_flag() {
    let run = three_batch_run(Third::QuarantinedUnreadableDelta).await;
    let before = saved_bytes(&run.saved);
    let llm = Counting::with(|req| disjoint_objects_with(&asked(req), "different"));
    let Err(RecheckError::Refused(why)) = recheck(&run.saved, ReaskFlag::Off, &llm).await else {
        panic!("expected a refusal");
    };
    assert!(why.contains("batch 2 of 3"), "{why}");
    assert_eq!(llm.calls(), 0);
    assert_eq!(saved_bytes(&run.saved), before);
    recheck(&run.saved, ReaskFlag::Allow { max_parts: 5 }, &llm)
        .await
        .expect("one re-ask settles it");
    assert_eq!(llm.calls(), 1);
}

/// The delta's earliest entry (attempt 3) is the one that reads now: taken at zero calls, and the
/// plan says which entry it was.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_delta_reads_from_the_latest_entry_that_reads_even_the_earliest() {
    let run = three_batch_run(Third::QuarantinedEarliestReads).await;
    let plan = plan_text(&run.saved, ReaskFlag::Off).await;
    assert!(
        plan.contains("read again at zero calls from the entry from attempt 3 of the run (1 of "),
        "{plan}"
    );
    let llm = Counting::garbage();
    let done = recheck(&run.saved, ReaskFlag::Off, &llm)
        .await
        .expect("read from entry 1");
    assert_eq!(llm.calls(), 0);
    assert!(done.report.incomplete_reasons().is_empty());
    assert!(!rows_of_families(&done.report, &run.batches[1]).is_empty());
}

/// A candidate judged `different` that has saved rows disagrees with its reply: refused, with
/// counts only.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_row_for_a_candidate_judged_different_refuses_with_counts() {
    let run = three_batch_run(Third::QuarantinedDifferent).await;
    let dir = crate::run_store::runs_dir().join(&run.saved.run_id);
    let fam = family_of(&run.batches[2][1]);
    edit_saved_findings(&dir, |rows| {
        let mut extra = rows
            .iter()
            .find(|r| r["captures"]["family"] != serde_json::Value::Null)
            .unwrap()
            .clone();
        extra["captures"]["family"] = serde_json::json!(fam);
        rows.push(extra);
    });
    let llm = Counting::garbage();
    let Err(RecheckError::Refused(why)) = recheck(&run.saved, ReaskFlag::Off, &llm).await else {
        panic!("expected a refusal");
    };
    assert!(
        why.contains("disagree") && why.contains("batch 3 of 3"),
        "{why}"
    );
    assert_eq!(llm.calls(), 0);
}

/// A fresh clone row that would land on the rule, path and line of a saved row is refused before
/// anything is written, with the count; the plan shows the upper bound and says the real run
/// refuses.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_fresh_row_at_a_saved_rows_place_refuses_before_writing() {
    let run = three_batch_run(Third::QuarantinedConfirmed).await;
    let files = rule_files(run.saved.repo.path());
    let armed: std::collections::HashSet<&str> = [RULE.id()].into_iter().collect();
    let set = camerata_checks::clone_rules::candidates(&files, &armed);
    let target = set.by_rule[&RULE]
        .iter()
        .find(|c| c.id == run.batches[1][0])
        .unwrap();
    let (path, line) = (
        target.facts.sites[0].path.clone(),
        target.facts.sites[0].start_line,
    );
    let dir = crate::run_store::runs_dir().join(&run.saved.run_id);
    edit_saved_findings(&dir, |rows| {
        let mut row = rows
            .iter()
            .find(|r| r["rule_id"] == RULE.id())
            .unwrap()
            .clone();
        row["preview_tool"] = serde_json::Value::Null;
        row["captures"] = serde_json::json!({"finder-piece": "p"});
        row["path"] = serde_json::json!(path);
        row["line"] = serde_json::json!(line);
        rows.push(row);
    });
    let before = saved_bytes(&run.saved);
    let plan = plan_text(&run.saved, ReaskFlag::Off).await;
    assert!(
        plan.contains("the real recheck refuses if any of these become rows"),
        "{plan}"
    );
    let llm = Counting::garbage();
    let Err(RecheckError::Refused(why)) = recheck(&run.saved, ReaskFlag::Off, &llm).await else {
        panic!("expected a refusal");
    };
    assert!(
        why.contains("same rule, path and line as a saved row"),
        "{why}"
    );
    assert!(!why.contains(&path), "no paths: {why}");
    assert_eq!(saved_bytes(&run.saved), before, "nothing was written");
}

// ── A held run: every part done, only the client release gate refused ────────────────────────

/// A run the way `--recheck-saved` leaves it when the gate alone refuses: rechecked once, its
/// report sealed and saved, finished held.
async fn held_run() -> Saved {
    let saved = saved_run(NORMAL).await;
    let llm = Counting::garbage();
    let done = recheck(&saved, ReaskFlag::Off, &llm).await.unwrap();
    let Rechecked {
        report,
        store,
        record,
        ..
    } = done;
    crate::run_store::write_report(&store.dir().join(REPORT_FILE), &report).unwrap();
    std::fs::write(
        &saved.ledger_file,
        serde_json::to_vec(&report.ledger).unwrap(),
    )
    .unwrap();
    store.keep_changes();
    store.commit_recheck(record, None).unwrap();
    finish_run(&store, &report, false, ExportRefusal::HeldForDecisions).unwrap();
    drop(store);
    saved
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_gate_block_over_a_clean_report_holds_the_run_and_a_failed_part_does_not() {
    let saved = held_run().await;
    let held = read_record(&saved.run_id).unwrap();
    assert!(held.export_held, "the flag is set");
    assert!(held.export_held());
    assert_eq!(held.status, RunStatus::Incomplete);
    // The same block over a report that still has a failed pass is not a held export.
    let other = saved_run(NORMAL).await;
    let record = read_record(&other.run_id).unwrap();
    assert!(!record.export_held(), "a failed part is never held");
    let report = load_saved_report(
        &crate::run_store::runs_dir().join(&other.run_id),
        &other.ledger_file,
    )
    .unwrap();
    assert!(!report.incomplete_reasons().is_empty());
    let store = RunStore::open(&other.run_id).unwrap();
    finish_run(&store, &report, false, ExportRefusal::HeldForDecisions).unwrap();
    drop(store);
    assert!(!read_record(&other.run_id).unwrap().export_held());
}

/// A held run rechecked on a newer build reruns the final checks with zero calls, even with no
/// clone delta left, and saves held again when the gate still blocks.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_held_run_rechecked_on_a_newer_build_is_regrouped_with_zero_calls_and_held_again() {
    let saved = held_run().await;
    assert_eq!(read_record(&saved.run_id).unwrap().reruns.len(), 1);
    let llm = Counting::garbage();
    let done = recheck(&saved, ReaskFlag::Off, &llm)
        .await
        .expect("a held run is accepted by the recheck");
    assert_eq!(llm.calls(), 0, "no model call");
    assert!(done.report.incomplete_reasons().is_empty());
    assert!(
        done.report.ledger.rerun().is_some(),
        "the final checks ran again"
    );
    let Rechecked {
        report,
        store,
        record,
        ..
    } = done;
    crate::run_store::write_report(&store.dir().join(REPORT_FILE), &report).unwrap();
    store.keep_changes();
    store.commit_recheck(record, None).unwrap();
    finish_run(&store, &report, false, ExportRefusal::HeldForDecisions).unwrap();
    drop(store);
    let again = read_record(&saved.run_id).unwrap();
    assert!(again.export_held(), "held again");
    assert_eq!(again.reruns.len(), 2, "both rechecks are recorded");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_dry_run_plan_of_a_held_run_names_the_final_checks_only() {
    let saved = held_run().await;
    let c = ctx(&saved);
    let plan = plan_saved_run(&inputs(&saved, &c, ReaskFlag::Off, false))
        .await
        .unwrap();
    assert!(
        plan.contains("only the final checks would run again"),
        "{plan}"
    );
}

/// A run a pre-flag build left with the export part failed and nothing else (the shape a gate
/// refusal left, whatever the refusal was) is NOT held: the record cannot say a secret from a
/// missing decision, so it is incomplete, fail closed. A recheck accepts it (and runs the gate
/// again, which records the answer), though its report has nothing unfinished.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_run_saved_before_the_flag_with_a_failed_export_part_is_not_held_but_is_rechecked() {
    let saved = held_run().await;
    // The file as an older build wrote it: no flag.
    let path = crate::run_store::runs_dir()
        .join(&saved.run_id)
        .join("run.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    v.as_object_mut().unwrap().remove("export_held");
    std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
    let record = read_record(&saved.run_id).unwrap();
    assert!(
        !record.export_held(),
        "no flag, no proof it was only decisions"
    );
    assert!(record.export_part_failed_alone());
    assert_eq!(
        record.state(crate::run_store::Liveness::None),
        crate::run_store::RunState::Incomplete
    );
    let llm = Counting::garbage();
    let done = recheck(&saved, ReaskFlag::Off, &llm)
        .await
        .expect("the legacy shape is rechecked, so the gate answer can be recorded");
    assert_eq!(llm.calls(), 0);
    assert!(done.report.incomplete_reasons().is_empty());
}

/// The reason, the status and the held flag are one write: after a finish that records a reason
/// no read can see the run held, and a finish whose write fails says so.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_export_refusal_is_written_with_the_run_record_in_one_write_and_a_failed_write_is_reported(
) {
    let saved = held_run().await;
    let report = load_saved_report(
        &crate::run_store::runs_dir().join(&saved.run_id),
        &saved.ledger_file,
    )
    .unwrap();
    assert!(report.incomplete_reasons().is_empty());
    let store = RunStore::open(&saved.run_id).unwrap();
    finish_run(
        &store,
        &report,
        false,
        ExportRefusal::Other("the release gate refused the export (secrets)".to_string()),
    )
    .unwrap();
    let record = read_record(&saved.run_id).unwrap();
    assert!(!record.export_held && !record.export_held());
    assert_eq!(
        record.incomplete_reasons,
        vec!["the release gate refused the export (secrets)".to_string()]
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::run_store::runs_dir().join(&saved.run_id);
        let before = std::fs::read(dir.join("run.json")).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
        let wrote = finish_run(&store, &report, false, ExportRefusal::HeldForDecisions);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(wrote.is_err(), "a write that cannot be made is reported");
        assert_eq!(
            std::fs::read(dir.join("run.json")).unwrap(),
            before,
            "nothing half written"
        );
    }
}

// ── A held run stays held when a recheck is killed or cannot write its end ───────────────────

/// What a killed recheck leaves: the run opened (written running, the reasons cleared, the attempt
/// bumped) and never finished.
fn kill_after_open(run_id: &str) {
    let store = RunStore::open(run_id).unwrap();
    store.keep_changes();
    drop(store);
}

/// The invariant: after an interrupted recheck a held run is read as held (so a resume is refused),
/// a recheck is accepted, and the listing says held, not interrupted.
async fn assert_still_held_and_recheckable(saved: &Saved) {
    let record = read_record(&saved.run_id).unwrap();
    assert_eq!(
        record.status,
        RunStatus::Running,
        "the record was left running"
    );
    assert!(record.export_held(), "read by its last settled state");
    assert_eq!(
        record.state(crate::run_store::Liveness::None),
        crate::run_store::RunState::ExportHeld
    );
    let preview = crate::run_store::preview_resume(&saved.run_id).unwrap();
    assert!(
        preview
            .refusal
            .as_deref()
            .is_some_and(|r| r.contains("decide the held rows in the app, then export there")),
        "a resume is refused with the held message: {:?}",
        preview.refusal
    );
    let llm = Counting::garbage();
    let done = recheck(saved, ReaskFlag::Off, &llm)
        .await
        .expect("a recheck of the interrupted held run is accepted");
    assert_eq!(llm.calls(), 0);
    assert!(done.report.incomplete_reasons().is_empty());
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_held_run_whose_recheck_was_killed_after_it_opened_the_run_stays_held() {
    let saved = held_run().await;
    kill_after_open(&saved.run_id);
    assert_still_held_and_recheckable(&saved).await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_held_run_whose_final_write_failed_stays_held() {
    let saved = held_run().await;
    let report = load_saved_report(
        &crate::run_store::runs_dir().join(&saved.run_id),
        &saved.ledger_file,
    )
    .unwrap();
    let store = RunStore::open(&saved.run_id).unwrap();
    store.keep_changes();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::run_store::runs_dir().join(&saved.run_id);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
        let committed = store.commit_recheck(
            RerunRecord::new(
                &EnginePin::for_run(None, &controls()).build,
                &EnginePin::for_run(None, &controls()).build,
            ),
            None,
        );
        let finished = finish_run(&store, &report, false, ExportRefusal::HeldForDecisions);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(
            committed.is_err(),
            "the note and the rerun could not be written"
        );
        assert!(finished.is_err(), "the end could not be written");
    }
    drop(store);
    assert_still_held_and_recheckable(&saved).await;
}

/// A pre-flag run with only its export part failed stays a run to recheck, and is still never
/// held, whatever was interrupted.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_pre_flag_run_whose_recheck_was_killed_stays_recheckable_and_never_held() {
    let saved = held_run().await;
    let path = crate::run_store::runs_dir()
        .join(&saved.run_id)
        .join("run.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    v.as_object_mut().unwrap().remove("export_held");
    std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
    kill_after_open(&saved.run_id);
    let record = read_record(&saved.run_id).unwrap();
    assert_eq!(record.status, RunStatus::Running);
    assert!(!record.export_held(), "no proof it was only decisions");
    assert!(record.export_part_failed_alone());
    assert_eq!(
        record.state(crate::run_store::Liveness::None),
        crate::run_store::RunState::Incomplete
    );
    let llm = Counting::garbage();
    assert!(recheck(&saved, ReaskFlag::Off, &llm).await.is_ok());
}

/// A run killed mid-work that was not held stays what it was: interrupted.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_run_that_was_not_held_is_still_interrupted_when_left_running() {
    let saved = saved_run(NORMAL).await;
    kill_after_open(&saved.run_id);
    let record = read_record(&saved.run_id).unwrap();
    assert_eq!(record.reopened_from, None);
    assert_eq!(
        record.state(crate::run_store::Liveness::None),
        crate::run_store::RunState::Interrupted
    );
}

/// When the pre-flag run's recheck is refused (the prompts changed since its build), the message
/// says what the way on is, and that it may mean a new inspection.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_refused_recheck_of_a_pre_flag_run_names_the_real_next_step() {
    let saved = held_run().await;
    let path = crate::run_store::runs_dir()
        .join(&saved.run_id)
        .join("run.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    v.as_object_mut().unwrap().remove("export_held");
    v["pin"]["build"]["prompt_schema"] = serde_json::json!(9999);
    std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
    let llm = Counting::garbage();
    let Err(RecheckError::Refused(why)) = recheck(&saved, ReaskFlag::Off, &llm).await else {
        panic!("expected a refusal");
    };
    assert!(
        why.contains("questions Camerata asks the model changed"),
        "{why}"
    );
    assert!(
        why.contains("cannot be imported until a recheck records it"),
        "{why}"
    );
    assert!(why.contains("run a new inspection"), "{why}");
    assert!(
        !why.contains('\u{2014}') && !why.contains('\u{2013}'),
        "{why}"
    );
    // A held run (with the flag) gets the engine's own message, with no pre-flag text.
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    v["export_held"] = serde_json::json!(true);
    std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
    let Err(RecheckError::Refused(why)) = recheck(&saved, ReaskFlag::Off, &llm).await else {
        panic!("expected a refusal");
    };
    assert!(
        !why.contains("cannot be imported until a recheck records it"),
        "{why}"
    );
}

/// A held run whose recheck's gate now refuses for another reason stops reading as held before the
/// report is replaced: killed after that, it is a run to recheck, never held with a newer report.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_held_run_demoted_before_its_report_is_replaced_reads_as_export_refused_when_killed() {
    let saved = held_run().await;
    let store = RunStore::open(&saved.run_id).unwrap();
    store.demote_held_to_export_refused().unwrap();
    store.keep_changes();
    drop(store); // killed here
    let record = read_record(&saved.run_id).unwrap();
    assert_eq!(record.status, RunStatus::Running);
    assert!(!record.export_held(), "no longer held");
    assert!(record.export_part_failed_alone());
    let llm = Counting::garbage();
    assert!(recheck(&saved, ReaskFlag::Off, &llm).await.is_ok());
    // A run that was not held is left alone.
    let other = saved_run(NORMAL).await;
    let store = RunStore::open(&other.run_id).unwrap();
    store.demote_held_to_export_refused().unwrap();
    assert_eq!(store.record().reopened_from, None);
}

/// #612: a saved run with one cause in two repositories rechecks into one Fix for each repository,
/// with no model call, and the ledger's bookkeeping stays whole.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_saved_run_with_a_cross_repo_fix_rechecks_into_one_fix_per_repo_with_zero_calls() {
    let saved = saved_run(NORMAL).await;
    let dir = crate::run_store::runs_dir().join(&saved.run_id);
    edit_saved_findings(&dir, |rows| {
        let mut other = rows[0].clone();
        other["repo"] = serde_json::json!("acme/other");
        other["site_key"] = serde_json::json!("");
        rows.push(other);
    });
    let llm = Counting::garbage();
    let done = recheck(&saved, ReaskFlag::Off, &llm)
        .await
        .expect("the recheck passes");
    assert_eq!(llm.calls(), 0, "no model call at all");
    let report = &done.report;
    let tree = report.tree.as_ref().unwrap();
    for fx in &tree.fixes {
        let repos: std::collections::BTreeSet<&str> =
            fx.places.iter().map(|p| p.repo.as_str()).collect();
        assert!(repos.len() <= 1, "no Fix lists two repositories: {fx:?}");
    }
    let split: Vec<_> = tree.fixes.iter().filter(|f| f.is_split()).collect();
    assert_eq!(split.len(), 2, "{:?}", tree.fixes);
    assert!(split.iter().all(|f| f.siblings.len() == 1));
    let block = report
        .ledger
        .fix_merge()
        .expect("the fix merge is recorded");
    assert!(block.is_integral(), "{block:?}");
    assert_eq!(report.ledger.total_unaccounted(), 0);
}

// ── The secret search over build output, vendored code and lockfiles (#619) ───────────────────

const WITH_SECRETS: Spec = Spec {
    planted_secrets: true,
    ..NORMAL
};

fn secret_rows<'a>(report: &'a ScanReport, path: &str) -> Vec<&'a Finding> {
    report
        .findings
        .iter()
        .filter(|f| f.path == path && f.rule_id == "SEC-NO-VENDOR-TOKEN-1")
        .collect()
}

/// A run saved by a build that never searched build output, vendored code or lockfiles: the
/// recheck opens them at the recorded commit with zero model calls, adds one row per planted
/// token (file and line), keeps the row accounting whole and says so in "How this was done".
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_recheck_adds_the_secret_rows_from_build_output_vendored_code_and_lockfiles_with_zero_calls(
) {
    let saved = saved_run(WITH_SECRETS).await;
    let before = load_saved_report(
        &crate::run_store::runs_dir().join(&saved.run_id),
        &saved.ledger_file,
    )
    .unwrap();
    for (path, _, _) in PLANTED {
        assert!(
            secret_rows(&before, path).is_empty(),
            "{path}: not in the saved run"
        );
    }
    let llm = Counting::garbage();
    let done = recheck(&saved, ReaskFlag::Off, &llm)
        .await
        .expect("the recheck passes");
    assert_eq!(llm.calls(), 0, "no model call at all");
    let report = &done.report;
    for (path, line, _) in PLANTED {
        let rows = secret_rows(report, path);
        assert_eq!(rows.len(), 1, "{path}: one new row, got {rows:?}");
        assert_eq!(rows[0].line, line, "{path}: the planted line");
        assert!(
            !rows[0].site_key.is_empty(),
            "{path}: keyed by the scan's own steps"
        );
    }
    assert!(
        report.failed_passes.is_empty(),
        "{:?}",
        report.failed_passes
    );
    assert!(report.incomplete_reasons().is_empty());
    // The row accounting adds up: the stage names what it added and nothing is unaccounted.
    let stage = report
        .ledger
        .stages()
        .iter()
        .find(|s| s.stage == "secret-search-recheck")
        .expect("the stage is on the ledger");
    let added: usize = stage.added.iter().map(|(_, n)| n).sum();
    assert_eq!(stage.rows_out - stage.rows_in, added, "{stage:?}");
    assert_eq!(
        added, 8,
        "two rules (vendor token, hardcoded secret) fire on each planted token: {stage:?}"
    );
    assert_eq!(stage.unaccounted, 0, "{stage:?}");
    assert!(report.ledger.stages().iter().all(|s| s.unaccounted == 0));
    // The ledger counts the files by class and says the search ran.
    let t = report.ledger.input().skipped_totals.secret_only;
    assert!(t.ran);
    assert_eq!(
        (
            t.generated.searched,
            t.vendored.searched,
            t.lockfile.searched
        ),
        (1, 2, 1)
    );
    // "How this was done" names the classes searched on the newer build.
    let sentence = done.record.report_sentence();
    assert!(
        sentence.contains("generated files (by name or folder); vendored code and installed dependencies; lockfiles"),
        "{sentence}"
    );
    assert!(sentence.contains("opened 4 of 4 such files"), "{sentence}");
    assert!(
        !sentence.contains('\u{2014}') && !sentence.contains('\u{2013}'),
        "{sentence}"
    );
    // No raw token anywhere in the report.
    let json = serde_json::to_string(report).unwrap();
    for n in 1..=4 {
        assert!(!json.contains(&fake_token(n)), "token {n} is masked");
    }
}

/// The dry run prints how many rows the real run would add, per class, before it runs, and the
/// real run adds exactly that many.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_dry_run_prints_the_new_rows_per_class_and_the_real_run_adds_exactly_those() {
    let saved = saved_run(WITH_SECRETS).await;
    let c = ctx(&saved);
    let plan = plan_saved_run(&inputs(&saved, &c, ReaskFlag::Off, false))
        .await
        .unwrap();
    assert!(
        plan.contains(
            "generated files (by name or folder): 1 file(s) met, 1 opened, would add 2 new row(s)"
        ),
        "{plan}"
    );
    assert!(
        plan.contains("vendored code and installed dependencies: 2 file(s) met, 2 opened, would add 4 new row(s)"),
        "{plan}"
    );
    assert!(
        plan.contains("lockfiles: 1 file(s) met, 1 opened, would add 2 new row(s)"),
        "{plan}"
    );
    assert!(
        plan.contains("4 file(s) opened, would add 8 new row(s) (counted after the merge steps)"),
        "{plan}"
    );
    let done = recheck(&saved, ReaskFlag::Off, &Counting::garbage())
        .await
        .unwrap();
    let added = done
        .report
        .findings
        .iter()
        .filter(|f| {
            PLANTED.iter().any(|(p, _, _)| *p == f.path) && f.rule_id == "SEC-NO-VENDOR-TOKEN-1"
        })
        .count();
    assert_eq!(
        added, 4,
        "one vendor token row per planted token, plus one hardcoded-secret row each"
    );
    let all = done
        .report
        .findings
        .iter()
        .filter(|f| PLANTED.iter().any(|(p, _, _)| *p == f.path))
        .count();
    assert_eq!(all, 8, "the rows the dry run said it would add");
}

/// A run whose security floor did not run on the repo did not search for secrets at all: the
/// recheck does not add a search to it, says so, and the report claims nothing about these files.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_run_whose_floor_did_not_run_is_not_searched_and_claims_nothing() {
    let saved = saved_run(NORMAL).await;
    let c = ctx(&saved);
    let plan = plan_saved_run(&inputs(&saved, &c, ReaskFlag::Off, false))
        .await
        .unwrap();
    // Not planted: the run's security floor never ran in this fixture, so nothing is added to it.
    assert!(
        plan.contains("did not run its secret checks on every repository"),
        "{plan}"
    );
    let done = recheck(&saved, ReaskFlag::Off, &Counting::garbage())
        .await
        .unwrap();
    assert!(!done.report.ledger.input().skipped_totals.secret_only.ran);
    assert!(done
        .record
        .recheck
        .as_ref()
        .unwrap()
        .secret_search
        .is_none());
}

/// A saved run whose ledger says the three classes were already searched is not searched again.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_run_that_already_had_the_search_is_not_searched_again() {
    let saved = saved_run(WITH_SECRETS).await;
    let c = ctx(&saved);
    let mut report = load_saved_report(
        &crate::run_store::runs_dir().join(&saved.run_id),
        &saved.ledger_file,
    )
    .unwrap();
    report.ledger.record_secret_only_recheck(SecretOnlyTotals {
        ran: true,
        ..Default::default()
    });
    let record = read_record(&saved.run_id).unwrap();
    let step =
        plan_secret_search(&inputs(&saved, &c, ReaskFlag::Off, false), &record, &report).await;
    assert!(matches!(step, SecretStep::AlreadySearched));
    let lines = secret_lines(&step, false);
    assert!(
        lines[0].contains("the saved run already had it"),
        "{lines:?}"
    );
}

/// A clone that is no longer at the recorded commit is not searched, and nothing is claimed.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_checkout_that_moved_off_the_recorded_commit_is_not_searched() {
    let saved = saved_run(WITH_SECRETS).await;
    let c = ctx(&saved);
    let report = load_saved_report(
        &crate::run_store::runs_dir().join(&saved.run_id),
        &saved.ledger_file,
    )
    .unwrap();
    let out = std::process::Command::new("git")
        .args(crate::test_git::DETERMINISTIC_GIT)
        .arg("-C")
        .arg(saved.repo.path())
        .args(["commit", "-q", "--allow-empty", "-m", "moved"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let record = read_record(&saved.run_id).unwrap();
    let step =
        plan_secret_search(&inputs(&saved, &c, ReaskFlag::Off, false), &record, &report).await;
    let SecretStep::NotRun(why) = step else {
        panic!("expected a skip");
    };
    assert!(
        why.contains("was not run") && why.contains("commit"),
        "{why}"
    );
}

/// A row at the rule, path and line of a saved row is not added again.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_row_already_in_the_saved_report_is_not_added_twice() {
    let saved = saved_run(WITH_SECRETS).await;
    let c = ctx(&saved);
    let mut report = load_saved_report(
        &crate::run_store::runs_dir().join(&saved.run_id),
        &saved.ledger_file,
    )
    .unwrap();
    let record = read_record(&saved.run_id).unwrap();
    let all =
        plan_secret_search(&inputs(&saved, &c, ReaskFlag::Off, false), &record, &report).await;
    let SecretStep::Planned(all) = all else {
        panic!("planned")
    };
    assert_eq!(all.new_rows.total(), 8);
    let mut saved_row = finding("SEC-NO-VENDOR-TOKEN-1", "dist/app.bundle.js", 3);
    saved_row.snippet = "x".to_string();
    report.findings.push(saved_row);
    let some =
        plan_secret_search(&inputs(&saved, &c, ReaskFlag::Off, false), &record, &report).await;
    let SecretStep::Planned(some) = some else {
        panic!("planned")
    };
    assert_eq!(
        some.new_rows.total(),
        7,
        "the saved place is not found again"
    );
    assert_eq!(
        some.new_rows.generated, 1,
        "the other rule's row at that place is still new"
    );
}

/// The rows the recheck reports as added are the rows that are in the report, by class.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_rows_the_recheck_says_it_added_are_the_rows_in_the_report() {
    let saved = saved_run(WITH_SECRETS).await;
    let done = recheck(&saved, ReaskFlag::Off, &Counting::garbage())
        .await
        .unwrap();
    let detail = done.record.recheck.as_ref().unwrap().secret_search.unwrap();
    let in_report = |class: SecretOnlyClass| {
        done.report
            .findings
            .iter()
            .filter(|f| secret_only::class_of_searched_path(&f.path) == Some(class))
            .count()
    };
    assert_eq!(
        detail.new_rows.generated,
        in_report(SecretOnlyClass::Generated)
    );
    assert_eq!(
        detail.new_rows.vendored,
        in_report(SecretOnlyClass::Vendored)
    );
    assert_eq!(
        detail.new_rows.lockfile,
        in_report(SecretOnlyClass::Lockfile)
    );
    assert!(
        done.lines.iter().any(|l| l.contains("added 8 new row(s)")),
        "{:?}",
        done.lines
    );
}

/// A synthetic rule set whose vendor-token rule excepts `dist/` on a Next.js stack: the scan's own
/// steps then set aside the rows at `dist/`, so fewer rows are added than were found.
fn rules_excepting_dist() -> camerata_rules::RuleSet {
    let mut rule = camerata_rules::bare_rule("SEC-NO-VENDOR-TOKEN-1", "javascript");
    rule.stack_exceptions.push(camerata_rules::StackException {
        framework: "Next.js".to_string(),
        path_glob: "dist/**".to_string(),
        note: "A built bundle is not source.".to_string(),
    });
    let mut set = camerata_rules::RuleSet::default();
    set.push(rule);
    set
}

/// The count the recheck reports as added is the rows in the report, not the rows found before
/// the scan's own steps set some aside (#619 round 2, item 3).
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_rows_added_are_counted_after_the_scans_own_steps_set_some_aside() {
    let saved = saved_run(Spec {
        planted_secrets: true,
        stack_exception: true,
        ..NORMAL
    })
    .await;
    let corpus = rules_excepting_dist();
    let c = ctx(&saved);
    let mut inp = inputs(&saved, &c, ReaskFlag::Off, false);
    inp.corpus = Some(&corpus);
    let report = load_saved_report(
        &crate::run_store::runs_dir().join(&saved.run_id),
        &saved.ledger_file,
    )
    .unwrap();
    let record = read_record(&saved.run_id).unwrap();
    let SecretStep::Planned(found) = plan_secret_search(&inp, &record, &report).await else {
        panic!("planned")
    };
    assert_eq!(
        found.new_rows.generated, 2,
        "two rules fire at dist/ before the steps"
    );
    let done = recheck_saved_run(&inp, Some(&Counting::garbage()), &mut |_| {})
        .await
        .expect("the recheck passes");
    let in_report = done
        .report
        .findings
        .iter()
        .filter(|f| f.path == "dist/app.bundle.js")
        .count();
    assert_eq!(in_report, 1, "the excepted vendor-token row is set aside");
    let detail = done.record.recheck.as_ref().unwrap().secret_search.unwrap();
    assert_eq!(
        detail.new_rows.generated, in_report,
        "counted after the steps"
    );
    assert_eq!(detail.new_rows.total(), found.new_rows.total() - 1);
    let said = format!("added {} new row(s)", detail.new_rows.total());
    assert!(
        done.lines.iter().any(|l| l.contains(&said)),
        "{:?}",
        done.lines
    );
}

/// #647: the dry run counts the new secret search rows after the scan's own merge steps, the
/// way the real run counts what it added, so neither its total nor a class's count can be more
/// than the real run then adds.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_dry_run_counts_the_new_secret_rows_after_the_merge_steps() {
    let saved = saved_run(Spec {
        planted_secrets: true,
        stack_exception: true,
        ..NORMAL
    })
    .await;
    let corpus = rules_excepting_dist();
    let c = ctx(&saved);
    let mut inp = inputs(&saved, &c, ReaskFlag::Off, false);
    inp.corpus = Some(&corpus);
    let plan = plan_saved_run(&inp).await.unwrap();
    let done = recheck_saved_run(&inp, Some(&Counting::garbage()), &mut |_| {})
        .await
        .expect("the recheck passes");
    let added = done.record.recheck.as_ref().unwrap().secret_search.unwrap();
    assert_eq!(added.new_rows.generated, 1, "one row was set aside");
    let line_of = |label: &str| {
        plan.lines()
            .find(|l| l.trim_start().starts_with(label))
            .unwrap_or_else(|| panic!("no {label} line in {plan}"))
            .to_string()
    };
    for (label, n) in [
        ("generated files", added.new_rows.generated),
        ("vendored code", added.new_rows.vendored),
        ("lockfiles", added.new_rows.lockfile),
    ] {
        let line = line_of(label);
        assert!(
            line.ends_with(&format!("would add {n} new row(s)")),
            "the dry run said {line:?}; the real run added {n}"
        );
    }
    assert!(
        plan.contains(&format!(
            "would add {} new row(s) (counted after the merge steps)",
            added.new_rows.total()
        )),
        "{plan}"
    );
}

/// A saved run whose ledger says the search ran with the current classes is rechecked with no
/// second search: no new rows, no second pass recorded, nothing claimed again.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_run_whose_secret_search_already_ran_is_rechecked_without_a_second_search() {
    let saved = saved_run(Spec {
        planted_secrets: true,
        searched_before: true,
        ..NORMAL
    })
    .await;
    let done = recheck(&saved, ReaskFlag::Off, &Counting::garbage())
        .await
        .expect("the recheck passes");
    for (path, _, _) in PLANTED {
        assert!(
            secret_rows(&done.report, path).is_empty(),
            "{path}: no new row"
        );
    }
    assert!(
        done.report
            .ledger
            .stages()
            .iter()
            .all(|s| s.stage != "secret-search-recheck"),
        "no second pass is recorded"
    );
    assert!(done
        .record
        .recheck
        .as_ref()
        .unwrap()
        .secret_search
        .is_none());
    assert!(
        done.lines
            .iter()
            .any(|l| l.contains("the saved run already had it")),
        "{:?}",
        done.lines
    );
}

/// Only the secret-shaped rules must have run for the recheck to add rows: a saved run that lacks
/// another floor rule is still searched.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_saved_run_missing_a_non_secret_floor_rule_is_still_searched() {
    let saved = saved_run(Spec {
        planted_secrets: true,
        only_secret_rules: true,
        ..NORMAL
    })
    .await;
    let c = ctx(&saved);
    let report = load_saved_report(
        &crate::run_store::runs_dir().join(&saved.run_id),
        &saved.ledger_file,
    )
    .unwrap();
    assert!(report
        .ledger
        .rule_for_repo("SEC-NO-RAW-SQL-CONCAT-1", REPO)
        .is_none());
    let record = read_record(&saved.run_id).unwrap();
    let step =
        plan_secret_search(&inputs(&saved, &c, ReaskFlag::Off, false), &record, &report).await;
    assert!(matches!(step, SecretStep::Planned(_)));
}

// ── Rule fit (#616) ──────────────────────────────────────────────────────────────────────────

/// A made-up library: one rule the engine's match finds by name, one only a judge can pick.
fn fit_library() -> camerata_rules::RuleSet {
    let mut set = camerata_rules::RuleSet::default();
    for (id, domain, title) in [
        (
            "SEC-NO-RAW-SQL-CONCAT-1",
            "universal",
            "No SQL built by string concatenation",
        ),
        (
            "ARCH-UNBOUNDED-QUERY-1",
            "api-layer",
            "Every list query has a limit",
        ),
    ] {
        let mut rule = camerata_rules::bare_rule(id, domain);
        rule.title = title.to_string();
        set.push(rule);
    }
    set
}

/// Two findings the finder named itself, added to the saved report the way an older build left
/// them: no fit, no place in the tree, no site key.
fn add_finder_named_rows(saved: &Saved) {
    let dir = crate::run_store::runs_dir().join(&saved.run_id);
    edit_saved_findings(&dir, |rows| {
        for (rule, path, line, headline) in [
            (
                "AI-RAW-SQL-CONCAT",
                "src/db/report.ts",
                4,
                "SQL built from input",
            ),
            (
                "AI-PAGINATION-ABSENT",
                "src/db/list.ts",
                9,
                "The list query returns every row",
            ),
        ] {
            let row = Finding {
                repo: REPO.to_string(),
                path: path.to_string(),
                line,
                rule_id: rule.to_string(),
                severity: "medium".to_string(),
                snippet: format!("query_at_{line}()"),
                detail: format!(
                    "{headline}{}It is reachable from the public handler.",
                    crate::ai_audit::HEADLINE_SEP
                ),
                kind: Some(FindingKind::Defect),
                ..Finding::default()
            };
            rows.push(serde_json::to_value(row).unwrap());
        }
    });
}

async fn recheck_fit(
    saved: &Saved,
    library: &camerata_rules::RuleSet,
    judge: bool,
    llm: &Counting,
) -> Result<Rechecked, RecheckError> {
    let c = ctx(saved);
    let inputs = RecheckInputs {
        corpus: Some(library),
        judge_rule_fits: judge,
        ..inputs(saved, &c, ReaskFlag::Off, false)
    };
    recheck_saved_run(&inputs, Some(llm), &mut |_| {}).await
}

/// A judge that fits the pagination finding to the unbounded query rule, and is garbage for any
/// other request.
fn fit_judge() -> Counting {
    Counting::with(|req| {
        if crate::rule_fit::judge::is_check_request(req) {
            return crate::rule_fit::judge::every_check(&req.prompt, "covered");
        }
        if !crate::rule_fit::judge::is_judge_request(req) {
            return "I cannot give verdicts for these.".to_string();
        }
        serde_json::json!({"items": [{
            "n": 1,
            "rule": "ARCH-UNBOUNDED-QUERY-1",
            "reason": "a list query with no limit is what the rule describes",
        }]})
        .to_string()
    })
}

fn row_of<'a>(report: &'a ScanReport, rule_id: &str) -> &'a Finding {
    report
        .findings
        .iter()
        .find(|f| f.rule_id == rule_id)
        .unwrap_or_else(|| panic!("the {rule_id} row is in the report"))
}

/// A saved run made before rule fit existed rechecks with ZERO model calls: the engine's own
/// match moves the finding it can name under its library rule, with the reason on the row, the
/// other finding stays exactly as found and is listed as a rule candidate, and the bookkeeping
/// stays whole. Without `--judge-rule-fits` the judge is never asked.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_saved_run_rechecks_with_the_engines_rule_fit_and_zero_calls() {
    let saved = saved_run(NORMAL).await;
    add_finder_named_rows(&saved);
    let before = load_saved_report(
        &crate::run_store::runs_dir().join(&saved.run_id),
        &saved.ledger_file,
    )
    .unwrap();
    assert!(before.ledger.rule_fit().is_empty(), "an older run has none");
    let library = fit_library();
    let llm = fit_judge();
    let done = recheck_fit(&saved, &library, false, &llm)
        .await
        .expect("the recheck passes");
    assert_eq!(llm.calls(), 0, "no model call at all");
    let report = &done.report;
    let fitted = row_of(report, "AI-RAW-SQL-CONCAT");
    assert_eq!(
        crate::rule_fit::fitted_rule(fitted),
        Some("SEC-NO-RAW-SQL-CONCAT-1")
    );
    assert!(
        fitted.captures[crate::rule_fit::RULE_FIT_REASON_CAPTURE]
            .starts_with("invented id AI-RAW-SQL-CONCAT matches library rule"),
        "{:?}",
        fitted.captures
    );
    assert_eq!(fitted.group_path[1], "rule:SEC-NO-RAW-SQL-CONCAT-1");
    let left = row_of(report, "AI-PAGINATION-ABSENT");
    assert_eq!(crate::rule_fit::fitted_rule(left), None);
    assert!(left.group_path[1].starts_with("rule:ai/"), "{left:?}");
    let block = report.ledger.rule_fit();
    assert_eq!(block.tally(), (1, 0, 1));
    assert_eq!(block.calls, 0);
    let list = crate::rule_fit::RuleCandidateList::of(report);
    assert_eq!(list.candidates.len(), 1);
    assert_eq!(list.candidates[0].invented_id, "AI-PAGINATION-ABSENT");
    assert_eq!(
        list.candidates[0].status,
        crate::rule_fit::STATUS_NOT_JUDGED
    );
    // No row was added, merged or dropped by it, and the ledger still adds up.
    assert_eq!(
        report
            .findings
            .iter()
            .filter(|f| f.rule_id.starts_with("AI-"))
            .count(),
        2
    );
    let tree = report.tree.as_ref().unwrap();
    let fix = tree
        .fixes
        .iter()
        .find(|fx| fx.places.iter().any(|p| p.path == "src/db/report.ts"))
        .expect("the fitted row is in a Fix");
    assert_eq!(fix.rules, ["SEC-NO-RAW-SQL-CONCAT-1"]);
    assert!(report.ledger.fix_merge().unwrap().is_integral());
    assert_eq!(report.ledger.total_unaccounted(), 0);
    assert!(
        done.lines.iter().any(|l| l.contains(
            "1 finder-named id(s) have no decision; `--judge-rule-fits` asks the judge about \
             them in 1 call(s), and at most as many again"
        )),
        "{:?}",
        done.lines
    );
}

/// With `--judge-rule-fits` the judge is asked once about the one undecided id; its decision is
/// recorded on the run, and the next recheck reads it and asks nothing.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_judges_decisions_are_recorded_on_the_run_and_the_next_recheck_asks_nothing() {
    let saved = saved_run(NORMAL).await;
    add_finder_named_rows(&saved);
    let library = fit_library();
    let llm = fit_judge();
    let done = recheck_fit(&saved, &library, true, &llm)
        .await
        .expect("the recheck passes");
    assert_eq!(
        llm.calls(),
        2,
        "one call for the one undecided id, and the check"
    );
    let Rechecked {
        report,
        store,
        record,
        lines,
        ..
    } = done;
    let d = report
        .ledger
        .rule_fit()
        .of("AI-PAGINATION-ABSENT")
        .unwrap()
        .clone();
    assert_eq!(d.outcome, crate::rule_fit::FitOutcome::Fit);
    assert_eq!(d.rule_id, "ARCH-UNBOUNDED-QUERY-1");
    assert_eq!(d.model, "claude-sonnet-5-5");
    assert_eq!(report.ledger.rule_fit().calls, 2);
    assert_eq!(
        row_of(&report, "AI-PAGINATION-ABSENT").group_path[1],
        "rule:ARCH-UNBOUNDED-QUERY-1"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.contains("2 judge call(s) on claude-sonnet-5-5")),
        "{lines:?}"
    );
    assert!(report.ledger.fix_merge().unwrap().is_integral());
    assert_eq!(report.ledger.total_unaccounted(), 0);
    let recorded = report.ledger.rule_fit().clone();
    // The run is saved the way the command saves a held run.
    crate::run_store::write_report(&store.dir().join(REPORT_FILE), &report).unwrap();
    std::fs::write(
        &saved.ledger_file,
        serde_json::to_vec(&report.ledger).unwrap(),
    )
    .unwrap();
    store.keep_changes();
    store.commit_recheck(record, None).unwrap();
    finish_run(&store, &report, false, ExportRefusal::HeldForDecisions).unwrap();
    drop(store);
    // The operator's list is beside the saved report.
    let list: crate::rule_fit::RuleCandidateList = serde_json::from_slice(
        &std::fs::read(
            crate::run_store::runs_dir()
                .join(&saved.run_id)
                .join(crate::rule_fit::CANDIDATES_FILE),
        )
        .unwrap(),
    )
    .unwrap();
    assert!(list.candidates.is_empty());
    assert_eq!(list.fitted.len(), 2);

    let llm = Counting::garbage();
    let again = recheck_fit(&saved, &library, true, &llm)
        .await
        .expect("the recheck passes again");
    assert_eq!(llm.calls(), 0, "every id already has a recorded decision");
    assert_eq!(again.report.ledger.rule_fit(), &recorded);
    assert_eq!(
        row_of(&again.report, "AI-PAGINATION-ABSENT").group_path[1],
        "rule:ARCH-UNBOUNDED-QUERY-1"
    );
}

/// The failure path through the recheck (PO ruling on #695): a judge whose reply cannot be read
/// leaves the id not judged and nothing is guessed, and the failed call is a failed part, so the
/// run is incomplete. The next recheck with the flag asks about that id only, and the run is
/// whole again.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_failed_judge_call_leaves_the_run_incomplete_and_the_next_recheck_retries_only_it() {
    let saved = saved_run(NORMAL).await;
    add_finder_named_rows(&saved);
    let library = fit_library();
    let llm = Counting::garbage();
    let done = recheck_fit(&saved, &library, true, &llm)
        .await
        .expect("the recheck passes");
    assert!(llm.calls() >= 1);
    let report = &done.report;
    let d = report.ledger.rule_fit().of("AI-PAGINATION-ABSENT").unwrap();
    assert_eq!(d.outcome, crate::rule_fit::FitOutcome::NotJudged);
    assert_eq!(
        crate::rule_fit::fitted_rule(row_of(report, "AI-PAGINATION-ABSENT")),
        None
    );
    let failed: Vec<_> = report
        .failed_passes
        .iter()
        .filter(|f| crate::rule_fit::judge::is_failed_pass(f))
        .collect();
    assert_eq!(failed.len(), 1, "{:?}", report.failed_passes);
    assert!(
        !report.incomplete_reasons().is_empty(),
        "a failed part holds the run"
    );
    assert_eq!(report.ledger.total_unaccounted(), 0);
    // A client run with that failed part is refused when the recheck may not ask the judge, and
    // goes ahead when it may: the part is one this recheck redoes.
    let Rechecked {
        report,
        store,
        record,
        ..
    } = done;
    crate::run_store::write_report(&store.dir().join(REPORT_FILE), &report).unwrap();
    std::fs::write(
        &saved.ledger_file,
        serde_json::to_vec(&report.ledger).unwrap(),
    )
    .unwrap();
    store.keep_changes();
    store.commit_recheck(record, None).unwrap();
    finish_run(&store, &report, false, ExportRefusal::None).unwrap();
    drop(store);
    let c = ctx(&saved);
    let llm = fit_judge();
    let without_flag = RecheckInputs {
        corpus: Some(&library),
        ..inputs(&saved, &c, ReaskFlag::Off, true)
    };
    let Err(RecheckError::Refused(why)) =
        recheck_saved_run(&without_flag, Some(&llm), &mut |_| {}).await
    else {
        panic!("a client recheck that cannot redo the failed part is refused");
    };
    assert!(why.contains("rule fit"), "{why}");
    assert_eq!(llm.calls(), 0);
    // With the flag: one call, about the one id left, and the failed part is gone.
    let asked = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let seen = asked.clone();
    let llm = Counting::with(move |req| {
        seen.lock().unwrap().push_str(&req.prompt);
        if crate::rule_fit::judge::is_check_request(req) {
            return crate::rule_fit::judge::every_check(&req.prompt, "covered");
        }
        serde_json::json!({"items": [{
            "n": 1,
            "rule": "ARCH-UNBOUNDED-QUERY-1",
            "reason": "a list query with no limit is what the rule describes",
        }]})
        .to_string()
    });
    let done = recheck_fit(&saved, &library, true, &llm)
        .await
        .expect("the recheck passes");
    assert_eq!(llm.calls(), 2, "only the id left not judged is asked about");
    let asked = asked.lock().unwrap();
    assert!(asked.contains("AI-PAGINATION-ABSENT"));
    assert!(
        !asked.contains("AI-RAW-SQL-CONCAT"),
        "the id the engine fitted is not asked about"
    );
    assert!(
        done.report.failed_passes.is_empty(),
        "{:?}",
        done.report.failed_passes
    );
    assert!(done.report.incomplete_reasons().is_empty());
    assert_eq!(
        done.report.ledger.rule_fit().tally(),
        (2, 0, 0),
        "both ids are fitted"
    );
}

/// PO ruling on #695: a recheck asks the judge on the model the run pinned at its start, not the
/// model its arguments or the project name now.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_recheck_asks_the_judge_on_the_model_the_run_pinned() {
    let saved = saved_run(NORMAL).await;
    add_finder_named_rows(&saved);
    let path = crate::run_store::runs_dir()
        .join(&saved.run_id)
        .join("run.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    v["pin"]["rule_fit_model"] = serde_json::json!("claude-opus-5-5");
    std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
    let library = fit_library();
    let llm = fit_judge();
    let done = recheck_fit(&saved, &library, true, &llm)
        .await
        .expect("the recheck passes");
    assert_eq!(llm.calls(), 2);
    assert_eq!(
        llm.models.lock().unwrap().as_slice(),
        ["claude-opus-5-5", "claude-opus-5-5"],
        "the pinned model was asked"
    );
    let d = done
        .report
        .ledger
        .rule_fit()
        .of("AI-PAGINATION-ABSENT")
        .unwrap();
    assert_eq!(d.model, "claude-opus-5-5");
    assert_eq!(done.report.ledger.rule_fit().model, "claude-opus-5-5");
}

/// The dry run prints the calls the judge would take and makes none.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_dry_run_prints_the_expected_judge_calls_and_makes_none() {
    let saved = saved_run(NORMAL).await;
    add_finder_named_rows(&saved);
    let before = std::fs::read(
        crate::run_store::runs_dir()
            .join(&saved.run_id)
            .join(REPORT_FILE),
    )
    .unwrap();
    let library = fit_library();
    let c = ctx(&saved);
    for (judge, tail) in [
        (
            false,
            "(the real recheck sends none without --judge-rule-fits)",
        ),
        (
            true,
            "(--judge-rule-fits is on: the real recheck sends them)",
        ),
    ] {
        let inputs = RecheckInputs {
            corpus: Some(&library),
            judge_rule_fits: judge,
            ..inputs(&saved, &c, ReaskFlag::Off, false)
        };
        let plan = plan_saved_run(&inputs).await.unwrap();
        assert!(
            plan.contains(&format!(
                "rule fit: 1 finder-named id(s) already decided (1 fitted, 0 with no fit); 1 to \
                 ask the judge about, 1 call(s) at 10 ids a call, and at most as many again to \
                 check the rules it names against their full text {tail}"
            )),
            "{plan}"
        );
    }
    let after = std::fs::read(
        crate::run_store::runs_dir()
            .join(&saved.run_id)
            .join(REPORT_FILE),
    )
    .unwrap();
    assert_eq!(before, after, "nothing was written");
}

/// Save what a recheck returned the way the command saves it, so the next recheck reads it.
fn save_rechecked(saved: &Saved, done: Rechecked, refusal: ExportRefusal) {
    let Rechecked {
        report,
        store,
        record,
        ..
    } = done;
    crate::run_store::write_report(&store.dir().join(REPORT_FILE), &report).unwrap();
    std::fs::write(
        &saved.ledger_file,
        serde_json::to_vec(&report.ledger).unwrap(),
    )
    .unwrap();
    store.keep_changes();
    store.commit_recheck(record, None).unwrap();
    finish_run(&store, &report, false, refusal).unwrap();
}

/// Round 2 of #616 (PO ruling 1 on #695): a CLIENT recheck of a run saved before rule fit
/// existed, without `--judge-rule-fits`, is refused before anything is asked or written: its
/// finder-named ids were never judged, and the refusal names the flag that finishes the run.
/// With the flag the same client recheck goes ahead and the hold is gone.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_client_recheck_without_the_judge_is_refused_while_ids_are_not_judged() {
    let saved = saved_run(NORMAL).await;
    add_finder_named_rows(&saved);
    let library = fit_library();
    let c = ctx(&saved);
    let llm = fit_judge();
    let without_flag = RecheckInputs {
        corpus: Some(&library),
        ..inputs(&saved, &c, ReaskFlag::Off, true)
    };
    let Err(RecheckError::Refused(why)) =
        recheck_saved_run(&without_flag, Some(&llm), &mut |_| {}).await
    else {
        panic!("a client recheck with ids nobody judged is refused");
    };
    assert!(
        why.contains("1 problem name the finder made up was not compared with the rule library"),
        "{why}"
    );
    assert!(why.contains("--judge-rule-fits"), "{why}");
    assert!(
        !why.contains("cannot finish"),
        "the flag finishes it, so the refusal does not say nothing can: {why}"
    );
    assert_eq!(llm.calls(), 0, "nothing was asked");
    // The dry run says the same.
    let plan = plan_saved_run(&without_flag).await.unwrap();
    assert!(plan.contains("the recheck would refuse"), "{plan}");
    assert!(plan.contains("--judge-rule-fits"), "{plan}");
    // With the flag the client recheck asks about the one id and nothing holds the run.
    let with_flag = RecheckInputs {
        judge_rule_fits: true,
        ..without_flag
    };
    let done = recheck_saved_run(&with_flag, Some(&llm), &mut |_| {})
        .await
        .expect("the client recheck with the flag goes ahead");
    assert_eq!(llm.calls(), 2);
    assert!(
        done.report.incomplete_reasons().is_empty(),
        "{:?}",
        done.report.incomplete_reasons()
    );
}

/// A rule fit judge call that failed for a reason other than an outage (a reply that could not be
/// read) is a failed part a recheck redoes, like a clone check part whose reply could not be read.
/// Such a failure is not missing work of a repository, so it does not hold back the group
/// reviewer or the possible-duplicate check: both still run in the scan (#582). A client recheck
/// with `--judge-rule-fits` then finishes the run, and its export carries the group reviewer's
/// work, never a run where those stages did not run.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_failed_judge_call_still_lets_the_group_review_run_so_a_client_recheck_has_it() {
    let saved = saved_run(NORMAL).await;
    add_finder_named_rows(&saved);
    // The rest of the scan as this build runs it after the failed judge call: the judge's failed
    // part, then the group reviewer and the duplicate check over that report.
    let path = crate::run_store::runs_dir()
        .join(&saved.run_id)
        .join(REPORT_FILE);
    let mut report: ScanReport = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    report.failed_passes.push(crate::ai_audit::FailedPass {
        repo: REPO.to_string(),
        pass: crate::rule_fit::judge::FAILED_PASS_NAME.to_string(),
        reason: "1 finder-named id(s) were not judged against the rule library: the judge's \
                 reply could not be read"
            .to_string(),
        files_not_reviewed: 0,
        class: crate::ai_audit::FailureClass::Content,
        files: Vec::new(),
        attempts: Vec::new(),
        scope_note: false,
    });
    let reviewer = Counting::with(|req| {
        crate::ai_audit::group_review::stand_in_reply(req.system.as_deref(), &req.prompt)
            .unwrap_or_else(|| "I cannot give verdicts for these.".to_string())
    });
    let controls = crate::cost_cap::RunControls::default();
    crate::ai_audit::group_review::review_scan_report(
        &mut report,
        &reviewer,
        &controls,
        &[],
        true,
        false,
        None,
        None,
        None,
    )
    .await;
    crate::possible_duplicate::check::check_possible_duplicates(
        &mut report,
        &reviewer,
        &controls,
        true,
        false,
        None,
        None,
    )
    .await;
    let not_started: Vec<&String> = report
        .ledger
        .runner_notes()
        .iter()
        .filter(|n| n.contains("not started"))
        .collect();
    assert!(
        reviewer.calls() > 0 && not_started.is_empty(),
        "the group reviewer did not run over a scan whose only failures a recheck redoes: {} \
         call(s), {not_started:?}",
        reviewer.calls()
    );
    assert!(
        !report
            .failed_passes
            .iter()
            .any(|f| f.pass == crate::ai_audit::STAGE_GROUP_REVIEW),
        "{:?}",
        report.failed_passes
    );
    std::fs::write(
        &saved.ledger_file,
        serde_json::to_vec(&report.ledger).unwrap(),
    )
    .unwrap();
    crate::run_store::write_report(&path, &report.seal()).unwrap();

    // The client recheck with the judge answers the judge and finishes the run.
    let library = fit_library();
    let c = ctx(&saved);
    let llm = fit_judge();
    let client = RecheckInputs {
        corpus: Some(&library),
        judge_rule_fits: true,
        ..inputs(&saved, &c, ReaskFlag::Off, true)
    };
    let done = recheck_saved_run(&client, Some(&llm), &mut |_| {})
        .await
        .map_err(|e| e.to_string());
    assert!(
        done.is_ok(),
        "the client recheck was refused: {:?}",
        done.err()
    );
    let done = done.unwrap();
    assert!(
        done.report.incomplete_reasons().is_empty(),
        "{:?}",
        done.report.incomplete_reasons()
    );
    assert!(
        !done
            .report
            .ledger
            .runner_notes()
            .iter()
            .any(|n| n.contains("not started")),
        "the finished run's group reviewer and duplicate check ran"
    );
}

/// Round 2 of #616: ids a recheck leaves not judged show on the run's status and in the report,
/// not only in the console lines. An internal recheck without the flag goes ahead and records
/// them; the run then reads as incomplete, its record names the hold and the remedy, an
/// internal export is marked incomplete with it, and a client export is refused for it.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn ids_left_not_judged_show_in_the_run_status_and_the_report() {
    let saved = saved_run(NORMAL).await;
    add_finder_named_rows(&saved);
    let library = fit_library();
    let llm = fit_judge();
    let done = recheck_fit(&saved, &library, false, &llm)
        .await
        .expect("an internal recheck goes ahead");
    assert_eq!(llm.calls(), 0);
    let hold = "1 problem name the finder made up was not compared with the rule library, so \
                the findings under it may belong to a library rule; run `camerata inspect \
                --recheck-saved <RUN> --judge-rule-fits` to compare it";
    let reasons = done.report.incomplete_reasons();
    assert!(reasons.iter().any(|r| r == hold), "{reasons:?}");
    let marking = crate::report_export::internal_incomplete_marking(
        &done.report,
        &crate::report_export::ReportOptions {
            internal: true,
            ..Default::default()
        },
    )
    .expect("the internal export is marked incomplete");
    assert!(marking.contains(hold), "{marking}");
    let refused = crate::report_export::require_complete_run(
        &done.report,
        &crate::report_export::ReportOptions::default(),
    )
    .expect_err("a client export is refused");
    assert!(refused.message.contains(hold), "{}", refused.message);
    let run_id = saved.run_id.clone();
    save_rechecked(&saved, done, ExportRefusal::None);
    let record = read_record(&run_id).unwrap();
    assert_ne!(record.status, RunStatus::Complete);
    assert!(
        record.incomplete_reasons.iter().any(|r| r == hold),
        "{:?}",
        record.incomplete_reasons
    );
}

/// Round 2 of #616: a run pinned before rule fit existed gets the rule fit model pinned by the
/// first recheck that asks the judge, so every later recheck asks on that same model, whatever
/// the project or the flags name then.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_first_judging_recheck_pins_the_rule_fit_model_on_an_older_run() {
    let saved = saved_run(NORMAL).await;
    add_finder_named_rows(&saved);
    let path = crate::run_store::runs_dir()
        .join(&saved.run_id)
        .join("run.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    v["pin"]["rule_fit_model"] = serde_json::json!("");
    std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
    let library = fit_library();
    // The first recheck names Opus; its judge call fails, so the id is left to ask again.
    let mut c = ctx(&saved);
    c.controls.review.rule_fit_model = "claude-opus-5-5".to_string();
    let llm = Counting::garbage();
    let first = RecheckInputs {
        corpus: Some(&library),
        judge_rule_fits: true,
        ..inputs(&saved, &c, ReaskFlag::Off, false)
    };
    let done = recheck_saved_run(&first, Some(&llm), &mut |_| {})
        .await
        .expect("the recheck passes");
    assert_eq!(
        done.store.record().pin.unwrap().rule_fit_model,
        "claude-opus-5-5",
        "the model asked is pinned"
    );
    save_rechecked(&saved, done, ExportRefusal::None);
    assert_eq!(
        read_record(&saved.run_id)
            .unwrap()
            .pin
            .unwrap()
            .rule_fit_model,
        "claude-opus-5-5"
    );
    // The next recheck names the default model and is asked on the pinned one.
    let llm = fit_judge();
    let done = recheck_fit(&saved, &library, true, &llm)
        .await
        .expect("the recheck passes");
    assert_eq!(llm.calls(), 2);
    assert_eq!(
        llm.models.lock().unwrap().as_slice(),
        ["claude-opus-5-5", "claude-opus-5-5"]
    );
    assert_eq!(done.report.ledger.rule_fit().model, "claude-opus-5-5");
}

mod complete_run;
mod dep_scope;
mod lock_order;
