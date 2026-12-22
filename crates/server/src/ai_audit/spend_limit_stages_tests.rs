//! R5: the spend limit is checked before every call of every stage that sends one.
//!
//! One table of the stages the run meter names ([`Stage::ALL`]). Each test runs the real
//! stage entry on a meter whose spend ALREADY exceeds the limit (the way a resumed run starts:
//! the stored replies were paid for) and counts the calls its model receives. A stage that has
//! started may finish its current call; nothing new starts once the limit is reached, so a run
//! that begins past the limit sends nothing in any stage.
//!
//! No network: every model is a counting stub that fails the test's expectation by being asked.

use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::cost_cap::RunControls;
use crate::llm::{LlmPort, LlmRequest, LlmResponse};

const REPO: &str = "acme/widgets";
const LIMIT: f64 = 5.0;
const STORED: f64 = 12.0;

/// Counts every request it receives and answers each with an error, so a stage that was
/// (wrongly) allowed to send one ends as a failed part and the count says so.
struct Counting {
    calls: AtomicUsize,
}

impl Counting {
    fn new() -> Self {
        Self {
            calls: AtomicUsize::new(0),
        }
    }
    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait::async_trait]
impl LlmPort for Counting {
    async fn complete(&self, _req: LlmRequest) -> anyhow::Result<LlmResponse> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        anyhow::bail!("the spend limit was already passed: this call must not be sent")
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        _on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        self.complete(req).await
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// A meter for a run limited to [`LIMIT`] dollars that has already spent [`STORED`]: the shape of
/// a resume whose stored replies cost more than the limit allows.
fn past_the_limit() -> UsageMeter {
    let controls = RunControls {
        scope: Default::default(),
        max_cost_usd: Some(LIMIT),
        ..RunControls::default()
    };
    let prior = ActualUsage {
        cost_usd: STORED,
        calls: 40,
        cost_complete: true,
        ..ActualUsage::default()
    };
    let meter = UsageMeter::continuing(controls, &prior);
    assert!(meter.cap_reached(), "the fixture is past its limit");
    meter
}

fn findings(n: usize) -> Vec<Finding> {
    (0..n)
        .map(|i| Finding {
            repo: REPO.to_string(),
            path: format!("src/f{i}.rs"),
            line: 3,
            rule_id: "ARCH-1".to_string(),
            severity: "high".to_string(),
            snippet: format!("snippet {i}"),
            detail: "detail".to_string(),
            ..Finding::default()
        })
        .collect()
}

fn files() -> Vec<(String, String)> {
    (0..4)
        .map(|i| {
            (
                format!("src/f{i}.rs"),
                "fn a() {}\nfn b() {}\nfn c() {}\n".to_string(),
            )
        })
        .collect()
}

#[test]
fn the_table_names_every_stage_the_meter_counts() {
    // A new stage must add its row here: the test below walks `Stage::ALL`, and this pins the
    // list the other tests in this file cover.
    assert_eq!(
        Stage::ALL.map(Stage::label),
        [
            "scan",
            "alternatives",
            "detail",
            "calibration",
            "group-review",
            "fix",
            "deep",
            "clone-judge",
            "finder",
            "duplicate-check",
            "rule-fit"
        ]
    );
}

/// Two copies of one decision written in four files, so the clone rule has candidates to judge.
fn clone_files() -> Vec<(String, String)> {
    let discount = |func: &str, rate: &str| {
        format!(
            "import {{ money }} from './money';
export function {func}(order, user) {{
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
    };
    [
        ("src/cart/total.ts", "applyDiscount", "0.2"),
        ("src/checkout/summary.ts", "quoteTotal", "0.15"),
        ("src/orders/price.ts", "priceOrder", "0.2"),
        ("src/invoices/amount.ts", "invoiceAmount", "0.1"),
    ]
    .iter()
    .map(|(p, f, r)| ((*p).to_string(), discount(f, r)))
    .collect()
}

/// Run the real entry of `stage` once on `llm` and `meter`.
#[allow(clippy::too_many_lines)]
async fn run_stage_once(stage: Stage, llm: &dyn LlmPort, meter: &UsageMeter) {
    match stage {
        Stage::ScanPass => {
            let files = vec![("a.rs".to_string(), "fn a() {}".to_string())];
            let chunks: Vec<&[(String, String)]> = vec![files.as_slice()];
            let rule_batches: Vec<Vec<(String, String)>> = (0..3)
                .map(|n| vec![(format!("RULE-{n}"), format!("rule {n}"))])
                .collect();
            let batches: Vec<&[(String, String)]> =
                rule_batches.iter().map(Vec::as_slice).collect();
            let _ = run_passes(
                llm,
                REPO,
                &RepoMap::whole_text("REPO MAP:\nfoo.rs: fn foo()\n"),
                &crate::prompt_frame::FrameNonce::generate(),
                &std::collections::HashSet::new(),
                None,
                None,
                None,
                &chunks,
                None,
                &batches,
                4,
                "pass[all]",
                "r5",
                Some(meter),
                false,
            )
            .await;
        }
        Stage::Alternatives => {
            let opt = |id: &str| crate::onboard::RuleOptionView {
                id: id.to_string(),
                label: id.to_string(),
                directive: format!("Do it the {id} way."),
                why: "why".to_string(),
                violates: false,
            };
            let rules = vec![RuleAlternatives {
                rule_id: "RULE-A".to_string(),
                options: vec![opt("opt-a"), opt("opt-b")],
                selected_option_id: Some("opt-a".to_string()),
                kind: Some(camerata_rules::RuleKind::Decision),
            }];
            let files = vec![("src/a.rs".to_string(), "fn a() {}\n".to_string())];
            let _ = recommend_alternatives(
                llm,
                REPO,
                &files,
                &files,
                &crate::prompt_frame::FrameNonce::generate(),
                &rules,
                None,
                None,
                Some(meter),
            )
            .await;
        }
        Stage::DetailRegeneration => {
            let (out, _failed) = detail_regen::regenerate_full_details(
                llm,
                REPO,
                findings(3),
                &files(),
                &[],
                &crate::prompt_frame::FrameNonce::generate(),
                None,
                Some(meter),
            )
            .await;
            assert_eq!(out.len(), 3, "no finding is dropped");
        }
        Stage::Calibration => {
            let (out, _failed) = verify_findings(
                llm,
                REPO,
                findings(100),
                None,
                None,
                Some(meter),
                &Stage1Inputs::new("A repo."),
            )
            .await;
            assert_eq!(out.len(), 100, "no finding is dropped");
        }
        Stage::GroupReview => {
            let mut report = crate::onboard::ScanReport::gated(&[REPO.to_string()]);
            report.gated = false;
            report.code_lines = 40_000;
            for i in 0..6 {
                let mut f = Finding {
                    repo: REPO.to_string(),
                    path: format!("src/f{i:04}.rs"),
                    line: 10 + i,
                    rule_id: "SEC-NO-RAW-SQL-CONCAT-1".to_string(),
                    severity: "medium".to_string(),
                    snippet: format!("call_{i}();"),
                    detail: format!("Headline {i}: the handler skips the check."),
                    effort: Some("low".to_string()),
                    confidence: Some("high".to_string()),
                    ..Finding::default()
                };
                f.captures.insert(
                    STAGE1_CAPTURE.to_string(),
                    serde_json::json!({"real": "yes", "reason": "r"}).to_string(),
                );
                report.findings.push(f);
            }
            report.assign_site_keys();
            let rules: Vec<(String, String)> = Vec::new();
            let cfg = group_review::GroupReviewConfig {
                model: "claude-fable-5-1",
                repo_shape: "This repository has 12 code files.",
                rules: &rules,
                rank: crate::review_tree::RankSettings::default(),
                max_in_flight: 4,
                cli_backend: false,
                batch: false,
                job: None,
                feedback: None,
            };
            let _ = group_review::review_groups(&mut report, llm, &cfg, Some(meter)).await;
        }
        Stage::FixGeneration => {
            let (out, _failed) =
                generate_fix_specifics(llm, REPO, findings(60), &files(), None, Some(meter), None)
                    .await;
            assert_eq!(out.len(), 60, "no finding is dropped");
        }
        Stage::DeepTier => {
            let _ = run_deep_tier(
                llm,
                REPO,
                &files(),
                Some("claude-opus-5-5"),
                ScanMode::Parallel,
                None,
                Some(meter),
                true,
            )
            .await;
        }
        // Driven by the agent finder's runner; nothing to run for it here.
        Stage::Finder => {}
        Stage::RuleFit => {
            let mut report = crate::release_gate::test_scan_report();
            report.findings = vec![Finding {
                repo: REPO.to_string(),
                path: "src/a.rs".to_string(),
                line: 10,
                rule_id: "AI-QUERY-SHAPE".to_string(),
                severity: "medium".to_string(),
                detail: "a query problem".to_string(),
                ..Finding::default()
            }];
            report.assign_site_keys();
            let mut corpus = camerata_rules::RuleSet::default();
            corpus.push(camerata_rules::bare_rule(
                "ARCH-UNBOUNDED-QUERY-1",
                "api-layer",
            ));
            let items = crate::rule_fit::settle_by_engine(
                &report.findings,
                &mut crate::rule_fit::RuleFitBlock::default(),
                Some(&corpus),
                &[],
                None,
            );
            assert_eq!(items.len(), 1, "the fixture has one id for the judge");
            let _ = crate::rule_fit::judge::run_judge(
                &report,
                llm,
                meter,
                "claude-sonnet-5-5",
                &items,
                false,
                false,
                None,
                None,
            )
            .await;
        }
        Stage::DuplicateCheck => {
            let mut report = crate::release_gate::test_scan_report();
            report.findings = vec![
                Finding {
                    repo: REPO.to_string(),
                    path: "src/a.rs".to_string(),
                    line: 10,
                    rule_id: "SEC-A-1".to_string(),
                    severity: "high".to_string(),
                    detail: "one".to_string(),
                    ..Finding::default()
                },
                Finding {
                    repo: REPO.to_string(),
                    path: "src/a.rs".to_string(),
                    line: 12,
                    rule_id: "SEC-B-1".to_string(),
                    severity: "high".to_string(),
                    detail: "two".to_string(),
                    ..Finding::default()
                },
            ];
            report.assign_site_keys();
            let candidates = crate::possible_duplicate::DupIndex::candidates(
                report.tree.as_ref(),
                &report.findings,
            );
            assert_eq!(candidates.len(), 1, "the fixture has one candidate pair");
            let _ = crate::possible_duplicate::check::run_check(
                &report,
                llm,
                meter,
                "claude-sonnet-5-5",
                &candidates,
                false,
                false,
                None,
                None,
            )
            .await;
        }
        Stage::CloneJudge => {
            use crate::onboard::clone_advisory::{
                judge_clone_candidates, JudgeRequest, VerdictCache,
            };
            use camerata_checks::clone_rules::{candidates, CloneRule};
            let files = clone_files();
            let armed = std::collections::HashSet::from([CloneRule::SingleSourceLogic.id()]);
            let set = candidates(&files, &armed);
            let _ = judge_clone_candidates(
                Some(llm),
                JudgeRequest {
                    repo: REPO,
                    files: &files,
                    set,
                    judge_model: "claude-haiku-5-5",
                    corpus: None,
                    unavailable_reason: crate::onboard::clone_advisory::DETERMINISTIC_ONLY_REASON,
                },
                &mut VerdictCache::default(),
                Some(meter),
                None,
            )
            .await;
        }
    }
}

#[tokio::test]
async fn a_run_that_starts_past_the_limit_sends_no_call_in_any_stage() {
    let mut sent: Vec<String> = Vec::new();
    // The finder has no entry to drive here; its admission and spend limit are tested with the
    // runner (agent finder build 3).
    for stage in Stage::ALL.into_iter().filter(|s| *s != Stage::Finder) {
        let llm = Counting::new();
        let meter = past_the_limit();
        run_stage_once(stage, &llm, &meter).await;
        if llm.calls() > 0 {
            sent.push(format!("{} sent {} call(s)", stage.label(), llm.calls()));
        }
    }
    assert!(
        sent.is_empty(),
        "nothing new starts once the limit is reached: {sent:?}"
    );
}

#[tokio::test]
async fn the_same_stages_do_send_when_the_limit_is_not_reached() {
    // The control for the test above: each stage fixture really reaches its model, so a count of
    // zero past the limit is the limit's doing and not an input that sends nothing.
    let mut silent: Vec<&str> = Vec::new();
    for stage in Stage::ALL.into_iter().filter(|s| *s != Stage::Finder) {
        let llm = Counting::new();
        let meter = UsageMeter::with_controls(RunControls {
            scope: Default::default(),
            max_cost_usd: Some(LIMIT),
            ..RunControls::default()
        });
        run_stage_once(stage, &llm, &meter).await;
        if llm.calls() == 0 {
            silent.push(stage.label());
        }
    }
    assert!(silent.is_empty(), "these fixtures sent nothing: {silent:?}");
}

#[tokio::test]
async fn a_judge_stopped_by_the_limit_is_recorded_not_run() {
    let llm = Counting::new();
    let meter = past_the_limit();
    run_stage_once(Stage::CloneJudge, &llm, &meter).await;
    let record = meter.cost_cap_record().expect("a limit was set");
    assert!(
        record
            .not_run_stages
            .iter()
            .any(|s| s.stage == STAGE_CLONE_JUDGE),
        "the stage is recorded as NOT RUN: {:?}",
        record.not_run_stages
    );
}

// ── a resume's stored spend counts toward the limit ─────────────────────────────────────────

fn resumed_meter(limit: f64, stored: f64) -> UsageMeter {
    UsageMeter::with_controls(RunControls {
        scope: Default::default(),
        max_cost_usd: Some(limit),
        stored_spend_usd: stored,
        ..RunControls::default()
    })
}

#[tokio::test]
async fn a_resumes_stored_spend_counts_toward_the_limit_before_any_call() {
    // The run's stored replies cost $12 against a $5 limit: this attempt has paid nothing, and
    // nothing new may start.
    let meter = resumed_meter(LIMIT, STORED);
    assert!(meter.cap_reached(), "stored spend alone reaches the limit");
    assert!(meter.admit().await.is_err(), "no pass is admitted");
    assert!(meter.stage_blocked(REPO, STAGE_CALIBRATION));
    let record = meter.cost_cap_record().expect("a limit was set");
    assert!(
        (record.spent_usd - STORED).abs() < 1e-9,
        "the record reads the whole run's spend: {}",
        record.spent_usd
    );
    assert_eq!(
        meter.spent_usd(),
        0.0,
        "the usage figures stay what this attempt paid"
    );
}

#[tokio::test]
async fn stored_spend_and_new_spend_add_up_against_the_limit() {
    // $3 stored, $5 limit: the first pass is admitted; once $2 more is paid the limit is reached.
    let meter = resumed_meter(LIMIT, 3.0);
    assert!(!meter.cap_reached());
    let permit = meter.admit().await.expect("the first pass is admitted");
    drop(permit);
    meter.record_stage(
        Stage::ScanPass,
        &LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text: String::new(),
            model: "m".into(),
            backend: "api".into(),
            cost_usd: Some(2.0),
            input_tokens: Some(1),
            output_tokens: Some(1),
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            or_cache_discount: None,
            truncated: false,
        },
    );
    assert!(meter.cap_reached(), "$3 stored + $2 new reaches $5");
    assert!(meter.admit().await.is_err());
}

#[test]
fn the_stage_that_continues_a_run_keeps_the_stored_spend() {
    let controls = RunControls {
        scope: Default::default(),
        max_cost_usd: Some(LIMIT),
        stored_spend_usd: 4.0,
        ..RunControls::default()
    };
    let prior = ActualUsage {
        cost_usd: 0.5,
        calls: 3,
        cost_complete: true,
        ..ActualUsage::default()
    };
    let meter = UsageMeter::continuing(controls, &prior);
    assert!(
        (meter.cost_cap_record().unwrap().spent_usd - 4.5).abs() < 1e-9,
        "prior usage plus the stored spend, counted once each"
    );
}

#[test]
fn the_cap_record_reads_the_whole_run_even_when_the_last_stage_refused_nothing() {
    // The group reviewer's meter continues the scan's. Its replies were all stored, so it
    // refused nothing and sent nothing, but the run's spend ($43.51) is past the limit ($25):
    // the record the final report prints must say so and not the scan's $19.61.
    let controls = RunControls {
        scope: Default::default(),
        max_cost_usd: Some(25.0),
        ..RunControls::default()
    };
    let prior = ActualUsage {
        cost_usd: 43.51,
        calls: 297,
        cost_complete: true,
        ..ActualUsage::default()
    };
    let meter = UsageMeter::continuing(controls, &prior);
    let mut report = crate::onboard::ScanReport::gated(&[REPO.to_string()]);
    report
        .ledger
        .record_cost_cap(crate::cost_cap::CostCapRecord {
            cap_usd: 25.0,
            spent_usd: 19.61,
            ..crate::cost_cap::CostCapRecord::default()
        });
    group_review::fold_spend_into_report(&mut report, &meter);
    let record = report.ledger.cost_cap().expect("the record is kept");
    assert!(
        (record.spent_usd - 43.51).abs() < 1e-9,
        "the record reads the stage's total: {}",
        record.spent_usd
    );
    assert!(
        !record.stopped_the_run(),
        "nothing was refused, so the run is complete"
    );
}

// ── the limit's total counts every stage, and agrees with the stage table ───────────────────

/// Answers every call with a model refusal that carries what the call was BILLED ($0.60 on Opus
/// 5.5), so each stage's real entry meters a real cost through its real failure path, and
/// counts the calls it received.
struct Billing {
    calls: AtomicUsize,
}

impl Billing {
    fn new() -> Self {
        Self {
            calls: AtomicUsize::new(0),
        }
    }
    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait::async_trait]
impl LlmPort for Billing {
    async fn complete(&self, _req: LlmRequest) -> anyhow::Result<LlmResponse> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Err(crate::llm::refusal_error_billed(
            &serde_json::json!({
                "model": "claude-opus-5-5",
                "content": [],
                "stop_reason": "refusal",
                "usage": { "input_tokens": 100_000, "output_tokens": 10_000 }
            }),
            "claude-opus-5-5",
            "api",
            crate::llm::PriceBasis {
                batch: false,
                cache_ttl: crate::llm::CacheTtl::FiveMinutes,
            },
        )
        .expect("a refusal stop_reason is an error"))
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        _on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        self.complete(req).await
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

fn cents(usd: f64) -> i64 {
    (usd * 100.0).round() as i64
}

/// The limit's running total (`UsageMeter::limit_spend_usd`, the figure admission compares with
/// the limit) and the `StageMeter` table must agree to the cent.
fn assert_limit_and_stage_table_agree(meter: &UsageMeter, what: &str) {
    let limit_total = meter.limit_spend_usd();
    let table_total = meter.stage_telemetry(1_000).total().cost_usd;
    assert_eq!(
        cents(limit_total),
        cents(table_total),
        "{what}: the limit counts ${limit_total:.4} and the stage table ${table_total:.4}"
    );
}

#[tokio::test]
async fn every_stage_entry_adds_its_cost_to_the_limit_total_and_the_stage_table() {
    // A stage whose billed call never reaches the limit's total is a way past the limit: the
    // run would read as cheaper than it was and keep going. Each real stage entry runs on its
    // own meter with a limit far above the spend, so nothing is refused.
    let mut bypassed: Vec<String> = Vec::new();
    // The finder's entry is the agent runner (covered by the agent finder's own tests and by
    // the meter-level table below), not a function this table can call.
    for stage in Stage::ALL.into_iter().filter(|s| *s != Stage::Finder) {
        let llm = Billing::new();
        let meter = UsageMeter::with_controls(RunControls {
            scope: Default::default(),
            max_cost_usd: Some(10_000.0),
            ..RunControls::default()
        });
        run_stage_once(stage, &llm, &meter).await;
        let sent = llm.calls();
        let row = meter
            .stage_telemetry(1_000)
            .stages
            .iter()
            .find(|r| r.stage == stage)
            .map(|r| r.usage.clone())
            .unwrap_or_default();
        let limit_total = meter.limit_spend_usd();
        assert!(sent > 0, "{}: the fixture sent nothing", stage.label());
        if cents(row.cost_usd) != cents(0.60 * sent as f64)
            || cents(limit_total) != cents(0.60 * sent as f64)
        {
            bypassed.push(format!(
                "{}: {sent} billed call(s) = ${:.2}, stage row ${:.2}, limit total ${limit_total:.2}",
                stage.label(),
                0.60 * sent as f64,
                row.cost_usd
            ));
        }
        assert_limit_and_stage_table_agree(&meter, stage.label());
    }
    assert!(
        bypassed.is_empty(),
        "a stage's billed calls must all reach the limit's total: {bypassed:?}"
    );
}

#[test]
fn the_limit_total_is_the_sum_of_all_eleven_stages_to_the_cent() {
    let meter = UsageMeter::with_controls(RunControls {
        scope: Default::default(),
        max_cost_usd: Some(10_000.0),
        ..RunControls::default()
    });
    let mut expected = 0.0;
    for (i, stage) in Stage::ALL.into_iter().enumerate() {
        let cost = 0.13 + 0.07 * i as f64;
        let r = LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            text: String::new(),
            model: "claude-sonnet-5-5".to_string(),
            backend: "api".to_string(),
            cost_usd: Some(cost),
            input_tokens: Some(1_000),
            output_tokens: Some(100),
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            or_cache_discount: None,
            truncated: false,
            elapsed_ms: None,
        };
        meter.record_stage(stage, &r);
        expected += cost;
        let row = meter
            .stage_telemetry(1_000)
            .stages
            .iter()
            .find(|r| r.stage == stage)
            .map(|r| r.usage.cost_usd)
            .expect("the stage has a row");
        assert_eq!(cents(row), cents(cost), "{} row", stage.label());
    }
    assert_eq!(Stage::ALL.len(), 11, "a new stage must join this table");
    assert_eq!(cents(meter.snapshot().cost_usd), cents(expected));
    assert_limit_and_stage_table_agree(&meter, "all eleven stages");
}

#[tokio::test]
async fn once_earlier_stages_have_spent_the_limit_every_later_stage_sends_nothing() {
    // One meter, the stages in pipeline order, a limit of $0.60 and every call billed $0.60.
    // The first stage's spend (and each later one's) is what the limit counts, so as soon as
    // the total reaches the limit nothing after it may send, whatever its stage.
    let meter = UsageMeter::with_controls(RunControls {
        scope: Default::default(),
        max_cost_usd: Some(0.60),
        ..RunControls::default()
    });
    let mut crossed_after: Option<&str> = None;
    let mut sent_after: Vec<String> = Vec::new();
    for stage in Stage::ALL.into_iter().filter(|s| *s != Stage::Finder) {
        let llm = Billing::new();
        let was_reached = meter.cap_reached();
        run_stage_once(stage, &llm, &meter).await;
        if was_reached && llm.calls() > 0 {
            sent_after.push(format!("{} sent {}", stage.label(), llm.calls()));
        }
        if crossed_after.is_none() && meter.cap_reached() {
            crossed_after = Some(stage.label());
        }
        assert_limit_and_stage_table_agree(&meter, stage.label());
    }
    assert!(crossed_after.is_some(), "the fixture must reach the limit");
    assert!(
        sent_after.is_empty(),
        "no stage may start a call once the total reached the limit: {sent_after:?}"
    );
}
