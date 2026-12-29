#![allow(clippy::unwrap_used)]
//! END-TO-END (scripted model, zero spend): the efficiency switches and the spend cap through the
//! real brownfield pipeline (`onboard::audit_repos_with_llm_controlled`).
//!
//! * the set of measures that were on is recorded on the operator ledger and in the telemetry
//!   table, and a switch changes behavior (`result_cache` off forces a full AI re-scan);
//! * a capped run stops between passes, names every (chunk, rule-batch) it did not run in the
//!   failed-pass list, records the unchecked rules as NOT run in the ledger, and says nothing
//!   about dollars to the client; a run under its cap is complete.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use camerata_server::ai_audit::ScanMode;
use camerata_server::cost_cap::RunControls;
use camerata_server::efficiency::EfficiencyConfig;
use camerata_server::llm::{BackendResolution, LlmPort, LlmRequest, LlmResponse};
use camerata_server::onboard::{self, ScanReport, SelectedRule};
use camerata_server::scan_cache::ScanManifest;

/// Answers every call with an empty, well-formed result and a fixed cost.
struct Stub {
    cost: f64,
    calls: AtomicUsize,
}

impl Stub {
    fn new(cost: f64) -> Self {
        Self {
            cost,
            calls: AtomicUsize::new(0),
        }
    }
    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl LlmPort for Stub {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        // The rule fit judge (#616) is answered "no listed rule fits": this model scripts other stages.
        if let Some(reply) = camerata_server::rule_fit::judge::stand_in_response(&req) {
            return Ok(reply);
        }
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text: r#"{"findings":[],"proposed_rules":[],"needs_files":[],"verdicts":[],"fixes":[],"recommendations":[]}"#
                .to_string(),
            model: req.model,
            backend: "stub".to_string(),
            cost_usd: Some(self.cost),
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
        if let Some(reply) = camerata_server::rule_fit::judge::stand_in_response(&req) {
            on_delta(&reply.text);
            return Ok(reply);
        }
        let r = self.complete(req).await?;
        on_delta(&r.text);
        Ok(r)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

fn stage_repo(dest: &Path) {
    std::fs::create_dir_all(dest.join("src")).unwrap();
    std::fs::write(dest.join("src/app.ts"), "export const a = 1;\n").unwrap();
    let g = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .current_dir(dest)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    };
    g(&["init", "-q", "-b", "main"]);
    g(&["config", "user.email", "cap-e2e@camerata.local"]);
    g(&["config", "user.name", "Cap E2E"]);
    g(&["add", "."]);
    g(&["commit", "-q", "-m", "fixture"]);
}

/// 90 rules = six rule-batches of 15 in parallel mode, over one chunk.
fn selected() -> Vec<SelectedRule> {
    (0..90)
        .map(|n| SelectedRule {
            id: format!("ARCH-CAP-TEST-{n:02}-1"),
            directive: format!("cap e2e rule {n}"),
            repos: Vec::new(),
        })
        .collect()
}

async fn scan(
    llm: &dyn LlmPort,
    dir: &Path,
    prior: Option<&ScanManifest>,
    controls: RunControls,
) -> (ScanReport, ScanManifest) {
    let sources = vec![("acme/shop".to_string(), dir.to_path_buf())];
    onboard::audit_repos_with_llm_controlled(
        llm,
        &sources,
        &selected(),
        Vec::new(),
        None,
        None,
        ScanMode::Parallel,
        false,
        None,
        None,
        prior,
        false,
        false,
        true,
        true,
        BackendResolution::Api,
        None,
        &HashMap::new(),
        controls,
    )
    .await
}

fn controls(cap: Option<f64>, efficiency: EfficiencyConfig) -> RunControls {
    RunControls {
        scope: Default::default(),
        finder: Default::default(),
        finder_model: None,
        finder_force_pieces: None,
        checkpoint: Default::default(),
        stored_spend_usd: 0.0,
        review: Default::default(),
        efficiency,
        max_cost_usd: cap,
        estimate_hint_usd: None,
        // No fix model: a capped run takes the fix stage's default (Haiku 5.5), which the model
        // registry prices.
        fix_model: None,
        clone_judge_model: None,
        consensus: false,
        batch_highlight_budget: Default::default(),
        compare_app_and_server: false,
        compare_app_and_database: false,
        trace_open_questions: false,
        more_ends: Default::default(),
        text_per_place: false,
        operator_lines: Default::default(),
    }
}

#[tokio::test]
async fn the_ledger_and_the_telemetry_state_which_measures_were_on() {
    let dir = tempfile::tempdir().unwrap();
    stage_repo(dir.path());
    let mut efficiency = EfficiencyConfig::default();
    efficiency.set("warm_schedule", false).unwrap();
    efficiency.set("fix_prefilter", false).unwrap();
    efficiency.set("terse_output", false).unwrap();

    let (report, _m) = scan(
        &Stub::new(0.01),
        dir.path(),
        None,
        controls(None, efficiency),
    )
    .await;

    assert_eq!(report.ledger.efficiency(), Some(&efficiency));
    let telemetry = report.ledger.stage_telemetry().expect("a model ran");
    assert_eq!(telemetry.efficiency, Some(efficiency));
    let table = telemetry.render_table();
    assert!(table.contains("warm_schedule=off"), "{table}");
    assert!(table.contains("fix_prefilter=off"), "{table}");
    assert!(table.contains("terse_output=off"), "{table}");
    assert!(table.contains("result_cache=on"), "{table}");

    // The ledger is persisted as JSON; the set survives the round trip.
    let back: camerata_server::scan_ledger::ScanLedger =
        serde_json::from_str(&serde_json::to_string(&report.ledger).unwrap()).unwrap();
    assert_eq!(back.efficiency(), Some(&efficiency));
}

#[tokio::test]
async fn result_cache_off_forces_a_full_ai_rescan_that_the_default_would_have_skipped() {
    let dir = tempfile::tempdir().unwrap();
    stage_repo(dir.path());
    let first = Stub::new(0.01);
    let (_r, manifest) = scan(
        &first,
        dir.path(),
        None,
        controls(None, EfficiencyConfig::default()),
    )
    .await;
    assert!(first.calls() > 0);

    let reuse = Stub::new(0.01);
    let (report, _m) = scan(
        &reuse,
        dir.path(),
        Some(&manifest),
        controls(None, EfficiencyConfig::default()),
    )
    .await;
    assert_eq!(
        reuse.calls(),
        0,
        "unchanged tree, default: nothing is re-asked"
    );
    assert!(
        report
            .message
            .as_deref()
            .unwrap_or("")
            .contains("fully cached"),
        "{:?}",
        report.message
    );

    let mut off = EfficiencyConfig::default();
    off.set("result_cache", false).unwrap();
    let rescan = Stub::new(0.01);
    let (report, _m) = scan(&rescan, dir.path(), Some(&manifest), controls(None, off)).await;
    assert!(rescan.calls() > 0, "switch off: the AI tier runs again");
    assert!(
        report
            .message
            .as_deref()
            .unwrap_or("")
            .contains("result cache switched off"),
        "{:?}",
        report.message
    );
}

#[tokio::test]
async fn a_capped_scan_stops_between_passes_and_says_exactly_what_it_did_not_run() {
    let dir = tempfile::tempdir().unwrap();
    stage_repo(dir.path());
    let llm = Stub::new(1.0);
    let (report, _m) = scan(
        &llm,
        dir.path(),
        None,
        controls(Some(2.5), EfficiencyConfig::default()),
    )
    .await;

    // pass 1 alone ($1), then passes are admitted while spent + in_flight * $1 < $2.5: two more.
    assert_eq!(llm.calls(), 3);
    let usage = report.actual_usage.as_ref().unwrap();
    assert!(
        usage.cost_usd <= 2.5 + 1.0,
        "within one pass of the cap: {usage:?}"
    );

    assert!(report.ledger.is_cost_capped());
    let cap = report.ledger.cost_cap().unwrap();
    assert_eq!(cap.not_run_passes.len(), 3);

    // The client-visible disclosure: one failed-pass entry, NOT RUN, no dollars.
    let not_run: Vec<_> = report
        .failed_passes
        .iter()
        .filter(|f| f.reason.contains("NOT RUN"))
        .collect();
    assert_eq!(not_run.len(), 1, "{:?}", report.failed_passes);
    assert!(not_run[0].pass.contains("chunk 1/1"), "{}", not_run[0].pass);
    assert!(
        not_run[0].reason.contains("rule-batch 4, 5, 6 of 6"),
        "{}",
        not_run[0].reason
    );
    assert!(
        not_run[0].reason.contains("45 rule check"),
        "{}",
        not_run[0].reason
    );
    assert!(!not_run[0].reason.contains('$'));

    // The ledger does not call a rule that never ran "ran, found nothing".
    let ran_batches = ["ARCH-CAP-TEST-00-1", "ARCH-CAP-TEST-44-1"];
    for id in ran_batches {
        assert!(
            report.ledger.rule(id).unwrap().ran,
            "{id} was in a pass that ran"
        );
    }
    for id in ["ARCH-CAP-TEST-45-1", "ARCH-CAP-TEST-89-1"] {
        let entry = report.ledger.rule(id).unwrap();
        assert!(!entry.ran, "{id} was never checked");
        assert!(
            entry
                .skip_reason
                .as_deref()
                .unwrap_or("")
                .contains("spend limit"),
            "{entry:?}"
        );
    }
}

#[tokio::test]
async fn a_scan_under_its_cap_is_complete() {
    let dir = tempfile::tempdir().unwrap();
    stage_repo(dir.path());
    let llm = Stub::new(0.01);
    let (report, _m) = scan(
        &llm,
        dir.path(),
        None,
        controls(Some(50.0), EfficiencyConfig::default()),
    )
    .await;
    assert!(!report.ledger.is_cost_capped());
    assert!(report
        .failed_passes
        .iter()
        .all(|f| !f.reason.contains("NOT RUN")));
    assert!(report.ledger.rule("ARCH-CAP-TEST-89-1").unwrap().ran);
}

/// Rank 10: a spend-limited run with NO fix model set is admitted. The fix stage's default model
/// (Haiku 5.5) is priced in the model registry, so the limit is enforceable and nothing refuses
/// the run before it starts.
#[tokio::test]
async fn a_capped_default_run_is_admitted_because_the_default_fix_model_is_priced() {
    let dir = tempfile::tempdir().unwrap();
    stage_repo(dir.path());
    let llm = Stub::new(0.01);
    let (report, _m) = scan(
        &llm,
        dir.path(),
        None,
        controls(Some(50.0), EfficiencyConfig::default()),
    )
    .await;
    assert!(
        report.ai_blocked_reason.is_none() && !report.blocked,
        "refused: {:?}",
        report.ai_blocked_reason
    );
    assert!(llm.calls() > 0, "the run started");
    assert!(
        camerata_server::llm::models()
            .iter()
            .any(|m| m.id == camerata_server::ai_audit::FIX_STAGE_HAIKU_MODEL),
        "the default fix model is in the priced catalog"
    );
}

#[tokio::test]
async fn a_later_repo_after_the_cap_is_reached_runs_nothing_and_is_recorded() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    stage_repo(a.path());
    stage_repo(b.path());
    let sources = vec![
        ("acme/one".to_string(), a.path().to_path_buf()),
        ("acme/two".to_string(), b.path().to_path_buf()),
    ];
    let llm = Stub::new(10.0);
    let (report, manifest) = onboard::audit_repos_with_llm_controlled(
        &llm,
        &sources,
        &selected(),
        Vec::new(),
        None,
        None,
        ScanMode::Sequential,
        false,
        None,
        None,
        None,
        false,
        false,
        true,
        true,
        BackendResolution::Api,
        None,
        &HashMap::new(),
        controls(Some(5.0), EfficiencyConfig::default()),
    )
    .await;
    // Repo one's single pass is admitted (nothing spent) and costs $10; repo two's is refused.
    assert_eq!(llm.calls(), 1);
    assert!(report.ledger.is_cost_capped());
    let cap = report.ledger.cost_cap().unwrap();
    // The cap had bitten before repo two began, so its model work is not started at all: no pass
    // is refused one by one, and the repo is named as unfinished instead.
    assert_eq!(cap.repos_not_finished, vec!["acme/two".to_string()]);
    // The repo the cap never reached is not recorded as audited, so the next scan audits it
    // instead of carrying it on as reviewed and clean.
    assert!(
        manifest.files.get("acme/two").is_none_or(|f| f.is_empty()),
        "{:?}",
        manifest.files
    );
    assert!(manifest
        .files
        .get("acme/one")
        .is_some_and(|f| !f.is_empty()));
    assert!(report
        .failed_passes
        .iter()
        .any(|f| f.repo == "acme/two" && f.reason.contains("NOT RUN")));
}

/// Three ~150K-character files = two chunks (350K per chunk); 15 rules = one rule-batch.
fn stage_two_chunk_repo(dest: &Path) {
    std::fs::create_dir_all(dest.join("src")).unwrap();
    for f in 0..3 {
        let body: String = (0..6_000)
            .map(|i| format!("export const v{f}_{i} = {i};\n"))
            .collect();
        std::fs::write(dest.join(format!("src/big{f}.ts")), body).unwrap();
    }
    let g = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .current_dir(dest)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    };
    g(&["init", "-q", "-b", "main"]);
    g(&["config", "user.email", "cap-e2e@camerata.local"]);
    g(&["config", "user.name", "Cap E2E"]);
    g(&["add", "."]);
    g(&["commit", "-q", "-m", "fixture"]);
}

#[tokio::test]
async fn a_rule_checked_on_one_chunk_of_two_is_partial_incomplete_coverage_not_a_contradiction() {
    let dir = tempfile::tempdir().unwrap();
    stage_two_chunk_repo(dir.path());
    let sources = vec![("acme/shop".to_string(), dir.path().to_path_buf())];
    let rules: Vec<SelectedRule> = selected().into_iter().take(15).collect();
    let llm = Stub::new(1.0);
    let (report, _m) = onboard::audit_repos_with_llm_controlled(
        &llm,
        &sources,
        &rules,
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
        true,
        true,
        BackendResolution::Api,
        None,
        &HashMap::new(),
        controls(Some(0.5), EfficiencyConfig::default()),
    )
    .await;

    // Chunk 1 ran ($1 spent, past the $0.50 limit); chunk 2 was refused.
    assert_eq!(llm.calls(), 1);
    let cap = report.ledger.cost_cap().unwrap();
    assert_eq!(cap.not_run_passes.len(), 1);
    assert_eq!(cap.not_run_passes[0].chunk, 2);

    let id = "ARCH-CAP-TEST-00-1";
    let entry = report.ledger.rule(id).unwrap();
    assert!(entry.ran, "it did run, on the first chunk");
    assert!(entry.partial_reason.is_some(), "{entry:?}");
    assert!(
        !entry.verified_clean(),
        "never clean: half the code was not checked"
    );
    assert!(
        report
            .ledger
            .excluded_rules()
            .iter()
            .any(|(r, why)| *r == id && why.contains("part of the code")),
        "listed with its reason: {:?}",
        report.ledger.excluded_rules()
    );

    // The integrity gate fails it as incomplete coverage (its own code), not as a skip.
    let verdict = camerata_server::integrity_gate::evaluate(
        &report.ledger,
        &camerata_server::integrity_gate::IntegrityGateOptions {
            required_tiers: Vec::new(),
            require_semantic_tier: false,
            require_recorded_model: false,
        },
    );
    assert!(
        verdict
            .failures
            .iter()
            .any(|f| f.code == "partial_coverage" && f.detail.contains(id)),
        "{:?}",
        verdict.failures
    );
    assert!(!verdict
        .failures
        .iter()
        .any(|f| f.code == "unjustified_skip" && f.detail.contains(id)));
}

#[tokio::test]
async fn the_job_counts_refused_passes_as_not_run_never_as_done() {
    let dir = tempfile::tempdir().unwrap();
    stage_repo(dir.path());
    let sources = vec![("acme/shop".to_string(), dir.path().to_path_buf())];
    let jobs = camerata_server::jobs::JobStore::new();
    let jid = jobs.create("audit", None);
    let llm = Stub::new(1.0);
    let (report, _m) = onboard::audit_repos_with_llm_controlled(
        &llm,
        &sources,
        &selected(),
        Vec::new(),
        None,
        None,
        ScanMode::Parallel,
        false,
        None,
        Some((&jobs, &jid)),
        None,
        false,
        false,
        true,
        true,
        BackendResolution::Api,
        None,
        &HashMap::new(),
        controls(Some(2.5), EfficiencyConfig::default()),
    )
    .await;

    // Six rule-batches: three ran, three were refused.
    let state = jobs.get(&jid).unwrap();
    assert_eq!(state.not_run, 3, "{state:?}");
    assert_eq!(state.total, 6);
    assert!(
        state.done + state.not_run <= state.total && state.done < state.total,
        "a stopped scan must never read as complete: done {} of {}",
        state.done,
        state.total
    );
    // The report itself says it is incomplete, in words, for the desktop app's message line.
    let message = report.message.as_deref().unwrap_or("");
    assert!(message.contains("INCOMPLETE"), "{message}");
    assert!(
        !message.contains('$'),
        "no dollar figure in the client-visible message"
    );
}

async fn scan_with_unpriced_model(dir: &Path, cap: Option<f64>, llm: &Stub) -> ScanReport {
    let sources = vec![("acme/shop".to_string(), dir.to_path_buf())];
    onboard::audit_repos_with_llm_controlled(
        llm,
        &sources,
        &selected(),
        Vec::new(),
        Some("some-free-model:free"),
        None,
        ScanMode::Parallel,
        false,
        None,
        None,
        None,
        false,
        false,
        true,
        true,
        BackendResolution::Api,
        None,
        &HashMap::new(),
        controls(cap, EfficiencyConfig::default()),
    )
    .await
    .0
}

#[tokio::test]
async fn a_spend_limit_with_an_unpriced_model_refuses_to_start_before_any_model_call() {
    let dir = tempfile::tempdir().unwrap();
    stage_repo(dir.path());

    // Limit set: refused, nothing called, the model is named and the reason is plain.
    let refused = Stub::new(1.0);
    let report = scan_with_unpriced_model(dir.path(), Some(5.0), &refused).await;
    assert_eq!(refused.calls(), 0, "no model call");
    assert!(report.blocked, "the scan did not start");
    let why = report.message.as_deref().unwrap_or("");
    assert!(why.contains("`some-free-model:free`"), "{why}");
    assert!(
        why.contains("cannot be enforced") && why.contains("Nothing was run"),
        "{why}"
    );
    assert_eq!(report.ai_blocked_reason.as_deref(), Some(why));

    // No limit: unchanged, the same unpriced model simply runs.
    let uncapped = Stub::new(0.0);
    let report = scan_with_unpriced_model(dir.path(), None, &uncapped).await;
    assert!(uncapped.calls() > 0, "an uncapped run is unchanged");
    assert!(!report.blocked);
}

/// The real transport as the spend limit meets it: a request that names no model is sent to the
/// PROCESS default (`CAMERATA_LLM_MODEL`, which an operator's `.env` may set to any id), and the
/// response carries a dollar figure only when the model registry can price that id. Tokens are
/// one real-time scan pass of the benchmark fixture at Sonnet prices.
struct ProcessDefaultStub {
    process_default: &'static str,
    requested: std::sync::Mutex<Vec<String>>,
}

impl ProcessDefaultStub {
    fn new(process_default: &'static str) -> Self {
        Self {
            process_default,
            requested: std::sync::Mutex::new(Vec::new()),
        }
    }
    fn requested(&self) -> Vec<String> {
        self.requested.lock().unwrap().clone()
    }
}

#[async_trait]
impl LlmPort for ProcessDefaultStub {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        // The rule fit judge (#616) is answered "no listed rule fits": this model scripts other stages.
        if let Some(reply) = camerata_server::rule_fit::judge::stand_in_response(&req) {
            return Ok(reply);
        }
        self.requested.lock().unwrap().push(req.model.clone());
        let model = if req.model.trim().is_empty() {
            self.process_default.to_string()
        } else {
            req.model
        };
        let (input, output) = (24_340u64, 4_000u64);
        let cost_usd = camerata_server::llm::usage_cost_usd(
            &model,
            &camerata_server::llm::CallUsage {
                input: Some(input),
                output: Some(output),
                cache_read: 0,
                cache_creation: 0,
                cache_creation_1h: None,
            },
            camerata_server::llm::PriceBasis::realtime(),
        );
        Ok(LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text: r#"{"findings":[],"proposed_rules":[],"needs_files":[],"verdicts":[],"fixes":[],"recommendations":[]}"#
                .to_string(),
            model,
            backend: "api".to_string(),
            cost_usd,
            input_tokens: Some(input),
            output_tokens: Some(output),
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
        if let Some(reply) = camerata_server::rule_fit::judge::stand_in_response(&req) {
            on_delta(&reply.text);
            return Ok(reply);
        }
        let r = self.complete(req).await?;
        on_delta(&r.text);
        Ok(r)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// The 2026-10-29 efficiency run: `camerata inspect --max-cost-usd 10` with no `--model`, the
/// pre-flight estimating about $2.61 on `claude-sonnet-5`, and `.env` setting
/// `CAMERATA_LLM_MODEL=claude-sonnet-4-6` (an id the registry does not price). Every stage's
/// request must name the model the pre-flight priced, so each call is costed and the run
/// completes well under its limit; a request sent with no model would reach the process default
/// instead, its cost would be unknown, and the limit would refuse the whole run with $9.99 of
/// headroom.
#[tokio::test]
async fn a_capped_run_with_no_chosen_model_names_the_priced_default_on_every_call_and_completes() {
    let dir = tempfile::tempdir().unwrap();
    stage_repo(dir.path());
    let llm = ProcessDefaultStub::new("claude-sonnet-4-6");
    let (report, _) = scan(
        &llm,
        dir.path(),
        None,
        controls(Some(10.0), EfficiencyConfig::default()),
    )
    .await;

    let expected = camerata_server::ai_audit::resolve_audit_model(None);
    assert!(
        camerata_server::llm::is_priced(&expected),
        "the run's default audit model `{expected}` is priced"
    );
    let requested = llm.requested();
    assert!(!requested.is_empty(), "the scan ran");
    let unnamed: Vec<&String> = requested.iter().filter(|m| m.trim().is_empty()).collect();
    assert!(
        unnamed.is_empty(),
        "{} of {} requests named no model and so went to the process default the pre-flight \
         never priced",
        unnamed.len(),
        requested.len()
    );
    let other: Vec<&String> = requested
        .iter()
        .filter(|m| !camerata_server::llm::is_priced(m))
        .collect();
    assert!(
        other.is_empty(),
        "every request names a priced model: {other:?}"
    );

    let cap = report.ledger.cost_cap().expect("a limit was set");
    assert!(
        !report.ledger.is_cost_capped(),
        "nothing was refused: {} passes, stages {:?}, notes {:?}",
        cap.not_run_passes.len(),
        cap.not_run_stages,
        cap.notes
    );
    assert!(cap.notes.is_empty(), "no enforcement note: {:?}", cap.notes);
    assert!(
        cap.spent_usd > 0.0 && cap.spent_usd < 10.0,
        "every call was costed and the run stayed under its limit: spent {}",
        cap.spent_usd
    );
    assert!(
        report.failed_passes.is_empty(),
        "no NOT RUN pass: {:?}",
        report.failed_passes
    );
}

/// Every reply reports tokens on a model id the registry does not price, and no dollar figure:
/// the cost of each call is unknown, so a spend limit cannot be enforced past the first call.
struct UnpricedReplyStub {
    calls: AtomicUsize,
}

#[async_trait]
impl LlmPort for UnpricedReplyStub {
    async fn complete(&self, _req: LlmRequest) -> anyhow::Result<LlmResponse> {
        // The rule fit judge (#616) is answered "no listed rule fits": this model scripts other stages.
        if let Some(reply) = camerata_server::rule_fit::judge::stand_in_response(&_req) {
            return Ok(reply);
        }
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text: r#"{"findings":[],"proposed_rules":[],"needs_files":[],"verdicts":[],"fixes":[],"recommendations":[]}"#
                .to_string(),
            model: "claude-unlisted-9".to_string(),
            backend: "api".to_string(),
            cost_usd: None,
            input_tokens: Some(30_000),
            output_tokens: Some(4_000),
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
        if let Some(reply) = camerata_server::rule_fit::judge::stand_in_response(&req) {
            on_delta(&reply.text);
            return Ok(reply);
        }
        let r = self.complete(req).await?;
        on_delta(&r.text);
        Ok(r)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// When a call's cost could not be determined, every disclosure of what did not run says the
/// limit could not be enforced, never that it was reached: the repo the stop kept from starting,
/// the ledger's record, and the client-visible failed-pass list. No dollar figure anywhere.
#[tokio::test]
async fn a_later_repo_stopped_by_an_unknown_cost_is_not_told_the_limit_was_reached() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    stage_repo(a.path());
    stage_repo(b.path());
    let sources = vec![
        ("acme/one".to_string(), a.path().to_path_buf()),
        ("acme/two".to_string(), b.path().to_path_buf()),
    ];
    let llm = UnpricedReplyStub {
        calls: AtomicUsize::new(0),
    };
    let (report, _manifest) = onboard::audit_repos_with_llm_controlled(
        &llm,
        &sources,
        &selected(),
        Vec::new(),
        None,
        None,
        ScanMode::Sequential,
        false,
        None,
        None,
        None,
        false,
        false,
        true,
        true,
        BackendResolution::Api,
        None,
        &HashMap::new(),
        controls(Some(10.0), EfficiencyConfig::default()),
    )
    .await;
    // Repo one's first pass is admitted (nothing spent); its cost is unknown, so nothing more is.
    assert_eq!(llm.calls(), 1, "one call, then nothing is admitted");
    let cap = report.ledger.cost_cap().expect("a limit was set");
    assert!(cap.cost_unknown, "{cap:?}");
    assert!(cap.stopped_the_run());
    assert_eq!(cap.repos_not_finished, vec!["acme/two".to_string()]);
    let two: Vec<_> = report
        .failed_passes
        .iter()
        .filter(|f| f.repo == "acme/two" && f.reason.contains("NOT RUN"))
        .collect();
    assert_eq!(two.len(), 1, "{:?}", report.failed_passes);
    for f in &report.failed_passes {
        assert!(
            !f.reason.contains("was reached"),
            "the limit was not reached: {}",
            f.reason
        );
        assert!(!f.reason.contains('$'), "{}", f.reason);
    }
    assert!(
        two[0].reason.contains("could not be enforced"),
        "{}",
        two[0].reason
    );
    if let Some(note) = &report
        .ledger
        .rule("ARCH-CAP-TEST-00-1")
        .unwrap()
        .skip_reason
    {
        assert!(!note.contains("was reached"), "{note}");
    }
}

impl UnpricedReplyStub {
    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

/// A rule checked on one chunk of two before an unknown cost stopped the run is partial, and the
/// ledger's partial note says the limit could not be enforced, not that it was reached.
#[tokio::test]
async fn a_partial_rule_after_an_unknown_cost_is_not_told_the_limit_was_reached() {
    let dir = tempfile::tempdir().unwrap();
    stage_two_chunk_repo(dir.path());
    let sources = vec![("acme/shop".to_string(), dir.path().to_path_buf())];
    let rules: Vec<SelectedRule> = selected().into_iter().take(15).collect();
    let llm = UnpricedReplyStub {
        calls: AtomicUsize::new(0),
    };
    let (report, _m) = onboard::audit_repos_with_llm_controlled(
        &llm,
        &sources,
        &rules,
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
        true,
        true,
        BackendResolution::Api,
        None,
        &HashMap::new(),
        controls(Some(10.0), EfficiencyConfig::default()),
    )
    .await;
    assert_eq!(llm.calls(), 1, "chunk 1 ran, chunk 2 was refused");
    let cap = report.ledger.cost_cap().expect("a limit was set");
    assert!(cap.cost_unknown, "{cap:?}");
    let entry = report.ledger.rule("ARCH-CAP-TEST-00-1").unwrap();
    let partial = entry
        .partial_reason
        .as_deref()
        .expect("checked on one chunk of two");
    assert!(partial.contains("could not be enforced"), "{partial}");
    assert!(!partial.contains("was reached"), "{partial}");
    assert!(!partial.contains('$'), "{partial}");
}
