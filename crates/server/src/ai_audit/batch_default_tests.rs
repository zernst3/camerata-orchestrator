//! Rank 2: batch mode as the API default. Every test drives [`run_passes_batch`] through a fake
//! [`batch_mode::BatchApi`] (no network): the switch ON reaches resubmission, the shared
//! truncation retry and the failed-pass disclosure; OFF reproduces the pre-rank-2 path; the
//! spend limit gates the resubmission; the TTL rule and the mode resolution are pinned.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use super::batch_mode::{
    batch_cache_ttl, disclosable_error, one_hour_cache_is_cheaper, resolve_scan_mode, BatchApi,
    CLI_BACKEND_REALTIME_NOTICE,
};
use super::*;
use crate::cost_cap::RunControls;
use crate::efficiency::EfficiencyConfig;
use crate::llm::{
    BackendResolution, BatchItem, BatchRequestCounts, BatchResultRow, BatchStatus, CacheTtl,
    LlmPort, LlmRequest, LlmResponse,
};

const REPO: &str = "acme/widgets";
const REPO_MAP: &str = "REPO MAP:\nfoo.rs: fn foo()\n";

/// What the fake answers for one item in one submission round (0-based).
#[derive(Clone)]
pub(super) enum Reply {
    Ok,
    /// A reply with no findings (for tests that look at what was SENT, not what came back).
    Empty,
    Truncated,
    /// A complete reply that holds no JSON.
    Malformed,
    Errored,
    Missing,
    /// A failed item that was nevertheless billed (a model refusal).
    Refused,
    /// A failed item the provider refused for credit (not billed): [`CREDIT_ERROR`].
    CreditError,
}

/// The provider's row error when the account has no credit left. It is not billed.
pub(super) const CREDIT_ERROR: &str =
    "Your credit balance is too low to access the Anthropic API. Please go to Plans & Billing.";

fn response(text: &str, truncated: bool, cost: f64) -> LlmResponse {
    LlmResponse {
        reported_model: None,
        cli_cost_usd: None,
        elapsed_ms: None,
        text: text.to_string(),
        model: "stub".to_string(),
        backend: "api/batch".to_string(),
        cost_usd: Some(cost),
        input_tokens: Some(1_000),
        output_tokens: Some(100),
        cache_read_input_tokens: 0,
        cache_creation_input_tokens: 0,
        or_cache_discount: None,
        truncated,
    }
}

/// The real-time side of the fake: counts calls and records each request's output cap.
struct Realtime {
    calls: AtomicUsize,
    max_tokens: Mutex<Vec<u32>>,
    /// Every real-time call fails on the transport (the provider is unreachable).
    fails: bool,
}

/// A submit the provider never saw: the connection was refused before anything was sent, the way
/// a down provider fails. Typed as never sent (#582), so the batch runner may submit again; a
/// submit that may have been accepted (a 5xx, a lost reply) is never sent twice.
fn refused_before_sending(message: &str) -> anyhow::Error {
    let mut f = camerata_llm::failure::LlmCallFailure::new(FailureClass::Transport, message);
    f.attempts = vec![camerata_llm::failure::AttemptRecord {
        not_sent: true,
        ..camerata_llm::failure::AttemptRecord::default()
    }];
    anyhow::Error::new(f)
}

#[async_trait::async_trait]
impl LlmPort for Realtime {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.max_tokens.lock().unwrap().push(req.max_tokens);
        if self.fails {
            return Err(anyhow::Error::new(
                camerata_llm::failure::LlmCallFailure::new(
                    FailureClass::Transport,
                    "Anthropic API HTTP 529: overloaded",
                ),
            ));
        }
        Ok(response(&finding_json("RETRIED-1"), false, 0.01))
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

/// Answers one item: (submission round, custom id) -> reply.
type Script = dyn Fn(usize, &str) -> Reply + Send + Sync;

/// A Message Batches API that answers each item by a script keyed on (round, custom id), and
/// logs every submission.
pub(super) struct FakeBatch {
    script: Box<Script>,
    submissions: Mutex<Vec<Vec<BatchItem>>>,
    /// The system prompt and prompt of every `count_input_tokens` request.
    counted: Mutex<Vec<(Option<String>, String)>>,
    /// `submit` calls so far, and the 0-based call that fails (nothing is accepted).
    submit_attempts: AtomicUsize,
    submit_fails_on: Option<usize>,
    /// Every `submit` call fails, as a provider outage would.
    submit_fails_always: bool,
    pending: Mutex<HashMap<String, Vec<String>>>,
    realtime: Realtime,
    cost: f64,
    /// Every poll fails (the batch was accepted, but its status cannot be read).
    poll_fails: bool,
    /// Every fetch fails (the batch ended, but its results cannot be read).
    fetch_fails: bool,
    polls: AtomicUsize,
    /// The model id every result row reports, with NO dollar figure (as the real parser leaves a
    /// row whose id the registry cannot price). `None`: the stub id with the scripted cost.
    echo_model: Option<String>,
}

impl FakeBatch {
    pub(super) fn new(script: impl Fn(usize, &str) -> Reply + Send + Sync + 'static) -> Self {
        Self {
            script: Box::new(script),
            submissions: Mutex::new(Vec::new()),
            counted: Mutex::new(Vec::new()),
            submit_attempts: AtomicUsize::new(0),
            submit_fails_on: None,
            submit_fails_always: false,
            pending: Mutex::new(HashMap::new()),
            realtime: Realtime {
                calls: AtomicUsize::new(0),
                max_tokens: Mutex::new(Vec::new()),
                fails: false,
            },
            cost: 0.01,
            poll_fails: false,
            fetch_fails: false,
            polls: AtomicUsize::new(0),
            echo_model: None,
        }
    }
    /// Every result row comes back as model `id` with no dollar figure, as the real parser
    /// leaves a row whose echoed id the model registry cannot price.
    pub(super) fn echoing_model(mut self, id: &str) -> Self {
        self.echo_model = Some(id.to_string());
        self
    }
    /// One result row's reply: the scripted cost on the stub id, or the echoed id unpriced.
    fn reply(&self, text: &str, truncated: bool) -> LlmResponse {
        let mut r = response(text, truncated, self.cost);
        if let Some(id) = &self.echo_model {
            r.model = id.clone();
            r.cost_usd = None;
        }
        r
    }
    /// Real-time calls (the end-of-run second try) fail on the transport too.
    pub(super) fn with_realtime_failing(mut self) -> Self {
        self.realtime.fails = true;
        self
    }
    /// The `n`th (0-based) `submit` call fails outright, as a provider outage would.
    pub(super) fn failing_submit_on(mut self, n: usize) -> Self {
        self.submit_fails_on = Some(n);
        self
    }
    /// Every item of every submission, in order, as `(custom id, system prompt, prompt text)`.
    pub(super) fn submitted_items(&self) -> Vec<Vec<(String, Option<String>, String)>> {
        self.submissions
            .lock()
            .unwrap()
            .iter()
            .map(|items| {
                items
                    .iter()
                    .map(|i| {
                        let content = serde_json::to_value(&i.params.messages[0].content).unwrap();
                        let text = match content.as_str() {
                            Some(t) => t.to_string(),
                            None => content
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(|b| b["text"].as_str())
                                .collect::<String>(),
                        };
                        (i.custom_id.clone(), i.params.system.clone(), text)
                    })
                    .collect()
            })
            .collect()
    }
    /// Real-time calls so far (the end-of-run second try and the truncation retry).
    pub(super) fn realtime_calls(&self) -> usize {
        self.realtime.calls.load(Ordering::SeqCst)
    }
    pub(super) fn submitted_ids(&self) -> Vec<Vec<String>> {
        self.submissions
            .lock()
            .unwrap()
            .iter()
            .map(|items| items.iter().map(|i| i.custom_id.clone()).collect())
            .collect()
    }
}

/// A findings reply naming one rule, so a test can tell which reply a pass used.
fn finding_json(rule: &str) -> String {
    format!(
        r#"{{"findings":[{{"path":"foo.rs","line":1,"rule":"{rule}","severity":"low","title":"t","detail":"d","snippet":"fn foo()"}}]}}"#
    )
}

#[async_trait::async_trait]
impl BatchApi for FakeBatch {
    fn has_api_key(&self) -> bool {
        true
    }
    fn realtime(&self) -> &dyn LlmPort {
        &self.realtime
    }
    async fn count_input_tokens(&self, req: &LlmRequest, _model: &str) -> Option<u64> {
        self.counted
            .lock()
            .unwrap()
            .push((req.system.clone(), req.prompt.clone()));
        Some(1_000)
    }
    async fn submit(&self, items: Vec<BatchItem>) -> anyhow::Result<String> {
        let attempt = self.submit_attempts.fetch_add(1, Ordering::SeqCst);
        if self.submit_fails_always {
            // The provider is down: nothing reaches it.
            return Err(refused_before_sending(
                "Message Batches API request failed: connection refused",
            ));
        }
        if self.submit_fails_on == Some(attempt) {
            anyhow::bail!("Message Batches API HTTP 503: submission refused");
        }
        let mut subs = self.submissions.lock().unwrap();
        let id = format!("msgbatch_{}", subs.len());
        self.pending.lock().unwrap().insert(
            id.clone(),
            items.iter().map(|i| i.custom_id.clone()).collect(),
        );
        subs.push(items);
        Ok(id)
    }
    async fn poll(&self, _batch_id: &str) -> anyhow::Result<BatchStatus> {
        self.polls.fetch_add(1, Ordering::SeqCst);
        if self.poll_fails {
            anyhow::bail!("Message Batches API HTTP 503: {{\"error\":{{\"type\":\"api_error\",\"message\":\"service unavailable, try later\"}}}}");
        }
        Ok(BatchStatus {
            processing_status: "ended".to_string(),
            request_counts: BatchRequestCounts::default(),
        })
    }
    async fn fetch(&self, batch_id: &str, _ttl: CacheTtl) -> anyhow::Result<Vec<BatchResultRow>> {
        if self.fetch_fails {
            anyhow::bail!("Message Batches API HTTP 503: results unavailable");
        }
        let round: usize = batch_id.trim_start_matches("msgbatch_").parse().unwrap();
        let ids = self.pending.lock().unwrap()[batch_id].clone();
        Ok(ids
            .into_iter()
            .filter_map(|id| {
                let row = |response: Option<LlmResponse>, error: Option<&str>| BatchResultRow {
                    custom_id: id.clone(),
                    response,
                    error: error.map(str::to_string),
                    billed: None,
                };
                match (self.script)(round, &id) {
                    Reply::Ok => Some(row(
                        Some(self.reply(&finding_json(&format!("R{round}")), false)),
                        None,
                    )),
                    Reply::Empty => Some(row(
                        Some(self.reply(r#"{"findings":[],"needs_files":[]}"#, false)),
                        None,
                    )),
                    Reply::Truncated => Some(row(
                        Some(self.reply(r#"{"findings":[{"path":"#, true)),
                        None,
                    )),
                    Reply::Malformed => {
                        Some(row(Some(self.reply("prose, not JSON at all", false)), None))
                    }
                    Reply::Errored => Some(row(None, Some("overloaded"))),
                    Reply::Missing => None,
                    Reply::Refused => Some(BatchResultRow {
                        billed: Some(self.reply("", false)),
                        ..row(None, Some("the model refused this request (refusal)"))
                    }),
                    Reply::CreditError => Some(row(None, Some(CREDIT_ERROR))),
                }
            })
            .collect())
    }
}

pub(super) fn eff(batch_default: bool) -> EfficiencyConfig {
    EfficiencyConfig {
        batch_default,
        ..EfficiencyConfig::default()
    }
}

pub(super) fn meter(efficiency: EfficiencyConfig, cap: Option<f64>) -> UsageMeter {
    UsageMeter::with_controls(RunControls {
        scope: Default::default(),
        finder: Default::default(),
        finder_model: None,
        finder_force_pieces: None,
        stored_spend_usd: 0.0,
        review: Default::default(),
        efficiency,
        max_cost_usd: cap,
        estimate_hint_usd: None,
        fix_model: None,
        clone_judge_model: None,
        consensus: false,
        checkpoint: Default::default(),
        batch_highlight_budget: Default::default(),
        compare_app_and_server: false,
        compare_app_and_database: false,
        trace_open_questions: false,
        more_ends: Default::default(),
        text_per_place: false,
        operator_lines: Default::default(),
    })
}

/// Two chunks, two rule-batches of one rule each: four items `c0-b0 c0-b1 c1-b0 c1-b1`.
async fn run(api: &FakeBatch, meter: &UsageMeter) -> (Vec<Finding>, usize, Vec<PassFailure>) {
    let c0 = vec![("foo.rs".to_string(), "fn foo() {}\n".to_string())];
    let c1 = vec![("bar.rs".to_string(), "fn bar() {}\n".to_string())];
    let chunks: Vec<&[(String, String)]> = vec![&c0, &c1];
    let b0 = vec![("RULE-A-1".to_string(), "do a".to_string())];
    let b1 = vec![("RULE-B-1".to_string(), "do b".to_string())];
    let batches: Vec<&[(String, String)]> = vec![&b0, &b1];
    let adopted: HashSet<String> = HashSet::new();
    let (findings, _proposed, _requested, ok, failures) = run_passes_batch(
        api,
        REPO,
        &RepoMap::whole_text(REPO_MAP),
        &crate::prompt_frame::FrameNonce::fixed("0123456789abcdef0123456789abcdef"),
        &adopted,
        None,
        None,
        &chunks,
        None,
        &batches,
        "pass",
        Some(meter),
        false,
    )
    .await
    .expect("the batch path runs");
    (findings, ok, failures)
}

#[tokio::test(start_paused = true)]
async fn switch_on_resubmits_an_errored_item_once_in_a_follow_up_batch() {
    let api = FakeBatch::new(|round, id| match (round, id) {
        (0, "c1-b0") => Reply::Errored,
        (0, "c0-b1") => Reply::Missing,
        _ => Reply::Ok,
    });
    let m = meter(eff(true), None);
    let (findings, ok, failures) = run(&api, &m).await;
    assert_eq!(
        api.submitted_ids(),
        vec![
            vec!["c0-b0", "c0-b1", "c1-b0", "c1-b1"],
            vec!["c0-b1", "c1-b0"],
        ],
        "only the failed items go out again, together, once"
    );
    assert_eq!(ok, 4, "every item ended with a reply");
    assert_eq!(
        findings.iter().filter(|f| f.rule_id == "AI-R1").count(),
        2,
        "the resubmitted items' replies are used"
    );
    assert!(failures.is_empty(), "{failures:?}");
}

#[tokio::test(start_paused = true)]
async fn an_item_that_fails_twice_is_a_failed_pass_and_the_export_says_incomplete() {
    // Fails in the batch, in the follow-up batch and (the provider being down) on the
    // end-of-run second try as well.
    let mut api = FakeBatch::new(|_round, id| {
        if id == "c1-b1" {
            Reply::Errored
        } else {
            Reply::Ok
        }
    });
    api.realtime.fails = true;
    let m = meter(eff(true), None);
    let (_findings, ok, failures) = run(&api, &m).await;
    assert_eq!(api.submitted_ids().len(), 2, "resubmitted exactly once");
    assert_eq!(ok, 3);
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert_eq!(failures[0].pass, "pass 2/2 \u{b7} rules 2/2");
    assert!(
        failures[0]
            .error
            .contains("resubmitted once and failed again"),
        "{}",
        failures[0].error
    );

    // The same row every other failed pass gets reaches the client report's failed-pass
    // disclosure, in the summary and the methodology.
    let rows = failed_pass_rows(REPO, ok, &failures);
    assert_eq!(rows.len(), 1);
    assert!(
        rows[0]
            .reason
            .contains("3 of 4 passes in this round answered"),
        "{}",
        rows[0].reason
    );
    assert!(!rows[0].reason.contains('\u{2014}'), "no em-dash");
    let mut report = crate::onboard::ScanReport::gated(&[REPO.to_string()]);
    report.gated = false;
    report.failed_passes = rows;
    let json = crate::report_export::build_report_json(
        &crate::report_export::ReviewedReport::unreviewed(&report.seal(), &HashMap::new()),
        None,
        &crate::report_export::ReportOptions::default(),
    );
    for lines in [
        &json.executive_summary.failed_passes,
        &json.methodology.failed_passes,
    ] {
        assert!(lines.iter().any(|l| l.contains("pass 2/2")), "{lines:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn switch_off_reproduces_the_single_submission_with_no_resubmission() {
    let api = FakeBatch::new(|_round, id| {
        if id == "c1-b1" {
            Reply::Errored
        } else {
            Reply::Ok
        }
    });
    let m = meter(eff(false), None);
    let (_findings, ok, failures) = run(&api, &m).await;
    assert_eq!(api.submitted_ids().len(), 1, "no follow-up batch");
    assert_eq!(ok, 3);
    assert_eq!(failures.len(), 1, "the failure is reported as before");
    assert_eq!(
        failures[0].error, "overloaded",
        "the reason is the API's own, unwrapped"
    );
    let items = &api.submissions.lock().unwrap()[0];
    let body = serde_json::to_string(items).unwrap();
    assert!(
        body.contains(r#""ttl":"1h""#),
        "off keeps the 1-hour batch cache"
    );
}

#[tokio::test(start_paused = true)]
async fn a_truncated_batch_item_gets_the_shared_real_time_truncation_retry() {
    let api = FakeBatch::new(|_round, id| {
        if id == "c0-b0" {
            Reply::Truncated
        } else {
            Reply::Ok
        }
    });
    let m = meter(eff(true), None);
    let (findings, ok, _) = run(&api, &m).await;
    assert_eq!(ok, 4);
    assert_eq!(api.realtime.calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        *api.realtime.max_tokens.lock().unwrap(),
        vec![2 * scan_max_tokens(1)],
        "the same doubled cap the real-time retry asks for"
    );
    assert!(
        findings.iter().any(|f| f.rule_id == "AI-RETRIED-1"),
        "the retry's reply is the one used"
    );
    assert_eq!(
        api.submitted_ids().len(),
        1,
        "a truncated reply is not resubmitted"
    );

    // OFF: the cut-off reply is used as it came, with no real-time call.
    let api = FakeBatch::new(|_round, id| {
        if id == "c0-b0" {
            Reply::Truncated
        } else {
            Reply::Ok
        }
    });
    let m = meter(eff(false), None);
    run(&api, &m).await;
    assert_eq!(api.realtime.calls.load(Ordering::SeqCst), 0);
}

#[tokio::test(start_paused = true)]
async fn the_truncation_retry_switch_still_governs_batch_items() {
    let api = FakeBatch::new(|_round, _id| Reply::Truncated);
    let mut efficiency = eff(true);
    efficiency.truncation_retry = false;
    let m = meter(efficiency, None);
    run(&api, &m).await;
    assert_eq!(api.realtime.calls.load(Ordering::SeqCst), 0);
}

#[tokio::test(start_paused = true)]
async fn the_spend_limit_is_checked_before_the_resubmission_batch() {
    // Each reply costs $5, so after the first round the $10 limit is passed and the follow-up
    // batch must not be submitted.
    let mut api = FakeBatch::new(|round, id| match (round, id) {
        (0, "c1-b1") => Reply::Errored,
        _ => Reply::Ok,
    });
    api.cost = 5.0;
    let m = meter(eff(true), Some(10.0));
    let (_findings, ok, _) = run(&api, &m).await;
    assert_eq!(ok, 3);
    assert_eq!(api.submitted_ids().len(), 1, "the resubmission was refused");
    let record = m.cost_cap_record().expect("a cap was set");
    assert_eq!(record.not_run_passes.len(), 1, "{record:?}");
    assert_eq!(
        (
            record.not_run_passes[0].chunk,
            record.not_run_passes[0].rule_batch
        ),
        (2, 2)
    );
    let record = m.cost_cap_record().expect("a cap was set");
    assert!(
        record.notes.iter().any(|n| n.contains("c1-b1")
            && n.contains("failed in the first submission")
            && n.contains("resubmission was not run")),
        "the NOT RUN item's note says it had already failed once: {:?}",
        record.notes
    );
}

/// The plain rule (`n >= 2`) must stay equal to the price comparison it was reduced from, so a
/// price change that moves the threshold fails here instead of leaving the rule stale.
#[test]
fn the_ttl_rule_matches_the_price_arithmetic_it_reduces_to() {
    let write_5m = crate::llm::PriceBasis::batch(CacheTtl::FiveMinutes)
        .cache_ttl
        .write_multiplier();
    let write_1h = crate::llm::PriceBasis::batch(CacheTtl::OneHour)
        .cache_ttl
        .write_multiplier();
    for n in 1..200usize {
        let one_hour = write_1h + (n as f64 - 1.0) * crate::llm::CACHE_READ_MULT;
        let five_min = n as f64 * write_5m;
        assert_eq!(
            one_hour_cache_is_cheaper(n),
            one_hour < five_min,
            "n = {n}: 1h {one_hour} against 5m {five_min}"
        );
    }
}

#[test]
fn one_hour_ttl_only_when_the_arithmetic_says_it_is_cheaper() {
    assert!(!one_hour_cache_is_cheaper(0));
    assert!(
        !one_hour_cache_is_cheaper(1),
        "one item: 2x write against 1.25x"
    );
    assert!(one_hour_cache_is_cheaper(2), "2.1 against 2.5");
    assert!(one_hour_cache_is_cheaper(500));

    assert_eq!(batch_cache_ttl(eff(true), 1), CacheTtl::FiveMinutes);
    assert_eq!(batch_cache_ttl(eff(true), 40), CacheTtl::OneHour);
    assert_eq!(
        batch_cache_ttl(eff(false), 1),
        CacheTtl::OneHour,
        "off: the pre-rank-2 1-hour batch cache"
    );
    let mut short = eff(true);
    short.batch_long_cache = false;
    assert_eq!(batch_cache_ttl(short, 40), CacheTtl::FiveMinutes);
}

#[tokio::test(start_paused = true)]
async fn a_one_item_resubmission_asks_for_the_five_minute_cache() {
    let api = FakeBatch::new(|round, id| match (round, id) {
        (0, "c0-b0") => Reply::Errored,
        _ => Reply::Ok,
    });
    let m = meter(eff(true), None);
    run(&api, &m).await;
    let subs = api.submissions.lock().unwrap();
    let first = serde_json::to_string(&subs[0]).unwrap();
    let retry = serde_json::to_string(&subs[1]).unwrap();
    assert!(first.contains(r#""ttl":"1h""#), "four items: 1 hour");
    assert!(!retry.contains(r#""ttl":"1h""#), "one item: 5 minutes");
}

#[test]
fn an_unknown_scan_mode_is_an_error_naming_the_choices() {
    let err = ScanMode::parse(Some("batchh")).unwrap_err();
    assert!(err.contains("batchh") && err.contains("parallel") && err.contains("batch"));
    assert_eq!(ScanMode::parse(None), Ok(None));
    assert_eq!(ScanMode::parse(Some("  ")), Ok(None));
    assert_eq!(ScanMode::parse(Some("AUTO")), Ok(None));
    assert_eq!(ScanMode::parse(Some("Batch")), Ok(Some(ScanMode::Batch)));
    assert_eq!(
        ScanMode::parse(Some("parallel")),
        Ok(Some(ScanMode::Parallel))
    );
    assert_eq!(
        ScanMode::parse(Some("sequential")),
        Ok(Some(ScanMode::Sequential))
    );
}

#[test]
fn the_default_mode_is_batch_on_the_api_backend_only_with_the_switch_on() {
    let api = BackendResolution::Api;
    let on = resolve_scan_mode(None, &api, eff(true));
    assert_eq!((on.mode, on.notice), (ScanMode::Batch, None));
    let off = resolve_scan_mode(None, &api, eff(false));
    assert_eq!(
        (off.mode, off.notice),
        (ScanMode::Parallel, None),
        "off: batch is opt-in again"
    );
    let forced = resolve_scan_mode(Some(ScanMode::Parallel), &api, eff(true));
    assert_eq!(forced.mode, ScanMode::Parallel, "real time can be forced");
    let opted = resolve_scan_mode(Some(ScanMode::Batch), &api, eff(false));
    assert_eq!(opted.mode, ScanMode::Batch, "off: opting in still works");
    let blocked = BackendResolution::Blocked {
        message: "no key".to_string(),
    };
    assert_eq!(
        resolve_scan_mode(None, &blocked, eff(true)).mode,
        ScanMode::Parallel
    );
}

#[test]
fn the_cli_backend_stays_real_time_and_says_so() {
    let choice = resolve_scan_mode(None, &BackendResolution::Cli, eff(true));
    assert_eq!(choice.mode, ScanMode::Parallel);
    assert_eq!(choice.notice.as_deref(), Some(CLI_BACKEND_REALTIME_NOTICE));
    assert!(!CLI_BACKEND_REALTIME_NOTICE.contains('\u{2014}'));
    let off = resolve_scan_mode(None, &BackendResolution::Cli, eff(false));
    assert_eq!(off.notice, None, "off: today's default, nothing to explain");
}

#[test]
fn a_disclosed_provider_error_is_its_type_and_message_never_a_body() {
    let raw = r#"Anthropic API HTTP 400: {"type":"error","error":{"type":"invalid_request_error","message":"prompt is too long"},"request_id":"req_1","echo":"SECRET REPO CONTENT"}"#;
    let shown = disclosable_error(raw);
    assert_eq!(
        shown,
        "Anthropic API HTTP 400: invalid_request_error: prompt is too long"
    );
    assert!(!shown.contains("SECRET") && !shown.contains("request_id"));
    // A body that is not the API's error shape is dropped, leaving the prefix.
    assert_eq!(
        disclosable_error(r#"batch results HTTP 502: {"unexpected":"<html>"}"#),
        "batch results HTTP 502"
    );
    assert_eq!(
        disclosable_error("batch results HTTP 502: <html>bad gateway</html>"),
        "batch results HTTP 502: <html>bad gateway</html>",
        "no JSON body: kept, capped"
    );
    assert_eq!(disclosable_error(&shown), shown, "idempotent");
    let long = disclosable_error(&"x".repeat(1_000));
    assert!(long.chars().count() <= 403, "{}", long.chars().count());
}

/// A real-time pass that errors while its siblings succeed used to vanish into `last_err`; it is
/// now disclosed in the same shape a twice-failed batch item is.
#[tokio::test]
async fn a_failed_real_time_pass_is_disclosed_too() {
    struct FailSecond(AtomicUsize);
    #[async_trait::async_trait]
    impl LlmPort for FailSecond {
        async fn complete(&self, _req: LlmRequest) -> anyhow::Result<LlmResponse> {
            // Fails the second pass and, when it is tried once more at the end of the round,
            // fails it again: the disclosure is for a pass that fails both tries.
            if matches!(self.0.fetch_add(1, Ordering::SeqCst), 1 | 2) {
                anyhow::bail!("HTTP 500 after retries");
            }
            Ok(response(r#"{"findings":[]}"#, false, 0.01))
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
    let llm = FailSecond(AtomicUsize::new(0));
    let m = meter(eff(true), None);
    let c0 = vec![("foo.rs".to_string(), "fn foo() {}\n".to_string())];
    let chunks: Vec<&[(String, String)]> = vec![&c0];
    let b0 = vec![("RULE-A-1".to_string(), "do a".to_string())];
    let b1 = vec![("RULE-B-1".to_string(), "do b".to_string())];
    let batches: Vec<&[(String, String)]> = vec![&b0, &b1];
    let (_f, _p, _r, ok, failures) = run_passes(
        &llm,
        REPO,
        &RepoMap::whole_text(REPO_MAP),
        &crate::prompt_frame::FrameNonce::fixed("0123456789abcdef0123456789abcdef"),
        &HashSet::new(),
        None,
        None,
        None,
        &chunks,
        None,
        &batches,
        1,
        "pass",
        "audit-test",
        Some(&m),
        false,
    )
    .await;
    assert_eq!(ok, 1);
    assert_eq!(failures.len(), 1, "{failures:?}");
    let failed = failed_pass_rows(REPO, ok, &failures);
    assert!(
        failed[0].reason.contains("HTTP 500"),
        "{}",
        failed[0].reason
    );
    assert!(failed[0]
        .reason
        .contains("1 of 2 passes in this round answered"));
}

/// B1: a poll that keeps failing AFTER a successful submit must never send the batch again. The
/// batch may still be running and billed; the cap cannot see a second copy and its id would be
/// lost. The items are disclosed as failed passes naming the batch id, with a meter note.
#[tokio::test(start_paused = true)]
async fn a_failed_poll_after_a_successful_submit_is_never_resubmitted() {
    let mut api = FakeBatch::new(|_round, _id| Reply::Ok);
    api.poll_fails = true;
    let m = meter(eff(true), Some(1_000.0));
    let (findings, ok, failures) = run(&api, &m).await;
    assert_eq!(
        api.submitted_ids().len(),
        1,
        "the accepted batch is not paid for a second time"
    );
    assert_eq!(ok, 0);
    assert!(findings.is_empty());
    assert_eq!(failures.len(), 4, "every item is disclosed: {failures:?}");
    for f in &failures {
        assert!(
            f.error.contains("msgbatch_0"),
            "names the batch: {}",
            f.error
        );
        assert!(f.error.contains("not resubmitted"), "{}", f.error);
        assert!(!f.error.contains("{"), "never a response body: {}", f.error);
        assert!(
            f.error
                .contains("api_error: service unavailable, try later"),
            "{}",
            f.error
        );
    }
    assert!(
        api.polls.load(Ordering::SeqCst) > 5,
        "poll and fetch are retried a bounded number of times first"
    );
    let record = m.cost_cap_record();
    let notes = record.map(|r| r.notes).unwrap_or_default();
    assert!(
        notes
            .iter()
            .any(|n| n.contains("msgbatch_0") && n.contains("NOT resubmitted")),
        "a meter note names the batch: {notes:?}"
    );
}

/// B1 (counterpart): a SUBMIT that fails accepted nothing, so those items may be sent again.
#[tokio::test(start_paused = true)]
async fn a_failed_submit_is_the_only_failure_that_may_be_resubmitted() {
    struct FailFirstSubmit(FakeBatch, AtomicUsize);
    #[async_trait::async_trait]
    impl BatchApi for FailFirstSubmit {
        fn has_api_key(&self) -> bool {
            true
        }
        fn realtime(&self) -> &dyn LlmPort {
            self.0.realtime()
        }
        async fn count_input_tokens(&self, r: &LlmRequest, m: &str) -> Option<u64> {
            self.0.count_input_tokens(r, m).await
        }
        async fn submit(&self, items: Vec<BatchItem>) -> anyhow::Result<String> {
            if self.1.fetch_add(1, Ordering::SeqCst) == 0 {
                return Err(refused_before_sending("connection refused"));
            }
            self.0.submit(items).await
        }
        async fn poll(&self, id: &str) -> anyhow::Result<BatchStatus> {
            self.0.poll(id).await
        }
        async fn fetch(&self, id: &str, ttl: CacheTtl) -> anyhow::Result<Vec<BatchResultRow>> {
            self.0.fetch(id, ttl).await
        }
    }
    let api = FailFirstSubmit(FakeBatch::new(|_round, _id| Reply::Ok), AtomicUsize::new(0));
    let c0 = vec![("foo.rs".to_string(), "fn foo() {}\n".to_string())];
    let chunks: Vec<&[(String, String)]> = vec![&c0];
    let b0 = vec![("RULE-A-1".to_string(), "do a".to_string())];
    let batches: Vec<&[(String, String)]> = vec![&b0];
    let m = meter(eff(true), None);
    let (_f, _p, _r, ok, failures) = run_passes_batch(
        &api,
        REPO,
        &RepoMap::whole_text(REPO_MAP),
        &crate::prompt_frame::FrameNonce::fixed("0123456789abcdef0123456789abcdef"),
        &HashSet::new(),
        None,
        None,
        &chunks,
        None,
        &batches,
        "pass",
        Some(&m),
        false,
    )
    .await
    .expect("the batch path runs");
    assert_eq!(ok, 1, "the resubmission answered: {failures:?}");
    assert_eq!(api.0.submitted_ids().len(), 1, "one accepted submission");
}

/// A model refusal inside a batch is billed even though it failed: the cap counts it, and the
/// failure is reported as a refusal.
#[tokio::test(start_paused = true)]
async fn a_billed_batch_refusal_counts_toward_the_cap_and_is_reported_as_a_refusal() {
    let mut api = FakeBatch::new(|_round, id| {
        if id == "c0-b0" {
            Reply::Refused
        } else {
            Reply::Ok
        }
    });
    api.cost = 1.0;
    let m = meter(eff(false), Some(100.0));
    let (_f, ok, failures) = run(&api, &m).await;
    assert_eq!(ok, 3);
    assert_eq!(failures.len(), 1);
    assert!(
        failures[0].error.contains("refusal"),
        "{}",
        failures[0].error
    );
    assert!(
        (m.spent_usd() - 4.0).abs() < 1e-9,
        "three replies and the billed refusal: {}",
        m.spent_usd()
    );
}

// ── a batch item carries the same system prompt a real-time pass would ──────────────────────

/// Every submitted item's system prompt, and every `count_input_tokens` request's.
fn systems_sent(api: &FakeBatch) -> (Vec<Option<String>>, Vec<Option<String>>) {
    let items = api
        .submitted_items()
        .into_iter()
        .flatten()
        .map(|(_, system, _)| system)
        .collect();
    let counted = api
        .counted
        .lock()
        .unwrap()
        .iter()
        .map(|(system, _)| system.clone())
        .collect();
    (items, counted)
}

#[tokio::test(start_paused = true)]
async fn batch_items_carry_the_terse_system_prompt_and_the_token_count_uses_the_same_one() {
    for terse in [true, false] {
        let mut config = eff(true);
        config.set("terse_output", terse).unwrap();
        let api = FakeBatch::new(|_round, _id| Reply::Empty);
        let m = meter(config, None);
        let (_findings, ok, failures) = run(&api, &m).await;
        assert_eq!(ok, 4, "{failures:?}");
        let expected = Some(crate::prompt_frame::with_untrusted_clause(
            audit_system_prompt_with(terse),
            &crate::prompt_frame::FrameNonce::fixed("0123456789abcdef0123456789abcdef"),
        ));
        let (items, counted) = systems_sent(&api);
        assert_eq!(items.len(), 4, "all four items were submitted");
        assert!(
            items.iter().all(|s| *s == expected),
            "terse_output={terse}: every batch item carries audit_system_prompt_with({terse})"
        );
        assert_eq!(
            counted,
            vec![expected],
            "terse_output={terse}: the exact token count is taken on the same system prompt"
        );
    }
    assert_ne!(
        audit_system_prompt_with(true),
        audit_system_prompt_with(false),
        "the two forms differ, so the loop above tells them apart"
    );
}

fn wasted_and_calls(m: &UsageMeter) -> (u64, u64) {
    let usage = m.stage_telemetry(1_000).stages[0].usage.clone();
    (usage.calls, usage.wasted_calls)
}

#[tokio::test(start_paused = true)]
async fn a_malformed_batch_reply_is_counted_wasted_once_in_both_modes() {
    for batch_default in [true, false] {
        let api = FakeBatch::new(|_round, _id| Reply::Malformed);
        let m = meter(eff(batch_default), None);
        let (_f, ok, failures) = run(&api, &m).await;
        assert_eq!(ok, 0);
        assert_eq!(failures.len(), 4);
        assert_eq!(
            wasted_and_calls(&m),
            (4, 4),
            "four replies, each staged once and counted wasted once (batch_default {batch_default})"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_truncated_batch_reply_with_the_retry_off_is_counted_wasted() {
    let api = FakeBatch::new(|_round, _id| Reply::Truncated);
    let mut efficiency = eff(true);
    efficiency.truncation_retry = false;
    let m = meter(efficiency, None);
    run(&api, &m).await;
    assert_eq!(api.realtime.calls.load(Ordering::SeqCst), 0);
    assert_eq!(wasted_and_calls(&m), (4, 4));
}

// ── Run to completion: a provider outage during batch mode stops the run ─────────────────────

/// Submit failures feed the outage counter: with the provider down, the submit and the follow-up
/// batch fail (two in a row) and the first real-time second try is the third, which stops the
/// run. Nothing is sent after that (the other second tries and any later route group are
/// refused, recorded NOT RUN with class outage stop).
#[tokio::test(start_paused = true)]
async fn submit_failures_in_batch_mode_trip_the_outage_stop() {
    let mut api = FakeBatch::new(|_round, _id| Reply::Ok);
    api.submit_fails_always = true;
    api.realtime.fails = true;
    // Each failure lands a minute after the one before: a long outage, not one wave.
    let m = meter(eff(true), None).with_health(crate::run_health::RunHealth::stepping(60));

    let (_f, ok, failures) = run(&api, &m).await;
    assert_eq!(ok, 0);
    assert_eq!(failures.len(), 4);
    assert_eq!(
        api.submit_attempts.load(Ordering::SeqCst),
        2,
        "submit, then the follow-up"
    );
    assert!(
        m.outage_stopped(),
        "the third failure in a row stops the run"
    );
    assert_eq!(
        api.realtime.calls.load(Ordering::SeqCst),
        1,
        "the stop ends the second tries after the first one failed"
    );

    // A later route group sends nothing at all.
    let (_f, _ok, _failures) = run(&api, &m).await;
    assert_eq!(
        api.submit_attempts.load(Ordering::SeqCst),
        2,
        "no new work is dispatched after the stop"
    );
    assert_eq!(api.realtime.calls.load(Ordering::SeqCst), 1);
    let record = m.outage_record().expect("the stop is on record");
    assert_eq!(record.trigger.class, FailureClass::Transport);
    assert!(
        record
            .not_run_passes
            .iter()
            .all(|p| p.class == FailureClass::OutageStop),
        "{record:?}"
    );
    assert_eq!(
        record.not_run_passes.len(),
        4,
        "the later group's four items were never sent"
    );
}

/// Poll failures count too: a batch that was accepted but whose status cannot be read trips the
/// stop, so the run does not go on to burn through more batches.
#[tokio::test(start_paused = true)]
async fn poll_failures_in_batch_mode_trip_the_outage_stop() {
    let mut api = FakeBatch::new(|_round, _id| Reply::Ok);
    api.poll_fails = true;
    // Each failure lands a minute after the one before: a long outage, not one wave.
    let m = meter(eff(true), None).with_health(crate::run_health::RunHealth::stepping(60));
    let (_f, _ok, failures) = run(&api, &m).await;
    assert_eq!(failures.len(), 4);
    assert!(m.outage_stopped(), "repeated poll failures are an outage");

    // A later group sends nothing.
    let submitted_before = api.submitted_ids().len();
    let _ = run(&api, &m).await;
    assert_eq!(api.submitted_ids().len(), submitted_before);
}

/// A poll that fails once and recovers is not an outage.
#[tokio::test(start_paused = true)]
async fn a_successful_batch_resets_the_streak() {
    let api = FakeBatch::new(|_round, _id| Reply::Ok);
    let m = meter(eff(true), None);
    m.health().note_failure(FailureClass::Transport, "a");
    m.health().note_failure(FailureClass::Transport, "b");
    let (_f, ok, failures) = run(&api, &m).await;
    assert_eq!(ok, 4);
    assert!(failures.is_empty());
    assert!(!m.outage_stopped());
    assert_eq!(
        m.health().streak(),
        0,
        "a clean batch starts the count over"
    );
}

// ── Run to completion: the end-of-run second try for a batch item ────────────────────────────

/// An item that failed in the batch and again in the follow-up batch gets one more try, in real
/// time, and its reply is used: no failed pass, so the client export is allowed.
#[tokio::test(start_paused = true)]
async fn a_batch_item_that_fails_twice_in_batch_succeeds_on_the_second_try() {
    let api = FakeBatch::new(|_round, id| {
        if id == "c1-b1" {
            Reply::Errored
        } else {
            Reply::Ok
        }
    });
    let m = meter(eff(true), None);
    let (findings, ok, failures) = run(&api, &m).await;
    assert_eq!(
        api.submitted_ids().len(),
        2,
        "batch, then the follow-up batch"
    );
    assert_eq!(
        api.realtime.calls.load(Ordering::SeqCst),
        1,
        "one real-time second try"
    );
    assert_eq!(ok, 4, "every item ended with a reply");
    assert!(failures.is_empty(), "{failures:?}");
    assert!(
        findings.iter().any(|f| f.rule_id == "AI-RETRIED-1"),
        "the second try's reply is used"
    );
}

#[tokio::test(start_paused = true)]
async fn a_batch_item_that_fails_the_second_try_too_records_it_with_the_class() {
    let mut api = FakeBatch::new(|_round, id| {
        if id == "c1-b1" {
            Reply::Errored
        } else {
            Reply::Ok
        }
    });
    api.realtime.fails = true;
    let m = meter(eff(true), None);
    let (_findings, ok, failures) = run(&api, &m).await;
    assert_eq!(ok, 3);
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].class, FailureClass::Transport);
    assert!(
        failures[0].attempts.iter().any(|a| a.second_try),
        "{:?}",
        failures[0].attempts
    );
    assert_eq!(
        api.realtime.calls.load(Ordering::SeqCst),
        1,
        "exactly one second try"
    );
}

/// A batch that ended but whose results could not be fetched (the polls succeeded, so this is not
/// an outage and the run goes on): its items are not sent again, in real time or otherwise, since
/// the batch may be billed, and each is recorded as a transport failure naming the batch id so a
/// later resume can fetch it.
#[tokio::test(start_paused = true)]
async fn an_unfetched_batch_is_a_transport_failure_naming_the_batch_and_is_not_sent_again() {
    let mut api = FakeBatch::new(|_round, _id| Reply::Ok);
    api.fetch_fails = true;
    let m = meter(eff(true), None);
    let (_f, ok, failures) = run(&api, &m).await;
    assert_eq!(ok, 0);
    assert_eq!(failures.len(), 4);
    assert!(
        !m.outage_stopped(),
        "every poll answered, so the provider is reachable: not an outage"
    );
    assert_eq!(
        api.realtime.calls.load(Ordering::SeqCst),
        0,
        "an accepted batch's items are never sent again"
    );
    assert_eq!(
        api.submitted_ids().len(),
        1,
        "and never resubmitted as a batch either"
    );
    for f in &failures {
        assert_eq!(f.class, FailureClass::Transport, "{f:?}");
        assert!(
            f.error.contains("msgbatch_0"),
            "names the batch: {}",
            f.error
        );
        assert!(!f.attempts.is_empty(), "one record of what happened: {f:?}");
    }
}

/// A batch that was accepted but whose results could not be retrieved is not sent again, in real
/// time or otherwise: it may be running and billed.
#[tokio::test(start_paused = true)]
async fn an_accepted_batch_is_not_given_a_real_time_second_try() {
    let mut api = FakeBatch::new(|_round, _id| Reply::Ok);
    api.poll_fails = true;
    let m = meter(eff(true), Some(1_000.0));
    let (_f, _ok, failures) = run(&api, &m).await;
    assert_eq!(failures.len(), 4);
    assert_eq!(api.realtime.calls.load(Ordering::SeqCst), 0);
}

/// A batch result row is priced by the model id the API echoes in it. Should that id be one the
/// model registry does not price (a snapshot or variant name the catalog has no entry for), the
/// row is priced as the model the request NAMED, which the pre-flight checked for a price: the
/// spend limit stays enforceable, every item is used, and the ledger names both ids. Before this,
/// such a row's cost was unknown and the limit refused the rest of the run.
#[tokio::test(start_paused = true)]
async fn a_row_echoing_an_unpriced_model_id_is_priced_as_the_requested_model() {
    let echoed = "claude-sonnet-5-experimental";
    assert!(!crate::llm::is_priced(echoed), "the fixture id is unpriced");
    let api = FakeBatch::new(|_round, _id| Reply::Ok).echoing_model(echoed);
    let m = meter(eff(true), Some(50.0));
    let (_f, ok, failures) = run(&api, &m).await;
    assert_eq!(ok, 4, "every item was used: {failures:?}");
    assert!(
        !m.cost_unknown(),
        "the limit stays enforceable: {:?}",
        m.cost_cap_record()
    );
    let requested = resolve_audit_model(None);
    assert!(crate::llm::is_priced(&requested));
    let per_item = crate::llm::usage_cost_usd(
        &requested,
        &crate::llm::CallUsage {
            input: Some(1_000),
            output: Some(100),
            cache_read: 0,
            cache_creation: 0,
            cache_creation_1h: None,
        },
        crate::llm::PriceBasis::batch(crate::llm::BATCH_CACHE_TTL),
    )
    .expect("the requested model is priced");
    assert!(
        (m.spent_usd() - 4.0 * per_item).abs() < 1e-5,
        "four items at the requested model's batch price: spent {} expected {}",
        m.spent_usd(),
        4.0 * per_item
    );
    let notes = m.cost_cap_record().map(|r| r.notes).unwrap_or_default();
    assert!(
        notes
            .iter()
            .any(|n| n.contains(&format!("`{echoed}`")) && n.contains(&format!("`{requested}`"))),
        "the ledger names the echoed id and the id it was priced as: {notes:?}"
    );
    assert!(
        notes.iter().all(|n| !n.contains("could not be enforced")),
        "{notes:?}"
    );
}

/// P4: a model refusal in a batch is a content failure. The model answered (and was billed), so
/// the item is not resubmitted in a follow-up batch and not sent again in real time.
#[tokio::test(start_paused = true)]
async fn a_billed_batch_refusal_is_not_resubmitted_or_sent_again_in_real_time() {
    let api = FakeBatch::new(|_round, id| {
        if id == "c0-b0" {
            Reply::Refused
        } else {
            Reply::Ok
        }
    });
    let m = meter(eff(true), None);
    let (_f, ok, failures) = run(&api, &m).await;
    assert_eq!(ok, 3);
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(
        failures[0].error.contains("refusal"),
        "{}",
        failures[0].error
    );
    assert_eq!(api.submitted_ids().len(), 1, "no follow-up batch");
    assert_eq!(
        api.realtime.calls.load(Ordering::SeqCst),
        0,
        "no real-time second try"
    );
}

/// Batch mode (the API backend's default, `resolve_scan_mode`) has no per-call time: the stage's
/// run figures come from the round, so a batched scan still saves a span and a wait.
#[tokio::test(start_paused = true)]
async fn a_batched_scan_stage_records_its_round_span() {
    let api = FakeBatch::new(|_, _| Reply::Ok);
    let m = meter(eff(true), None);
    let _ = run(&api, &m).await;
    let t = m.stage_telemetry(0);
    let scan = &t
        .stages
        .iter()
        .find(|s| s.stage == crate::stage_telemetry::Stage::ScanPass)
        .expect("the scan stage ran")
        .usage;
    let (first, last) = (scan.first_call_unix_ms, scan.last_call_unix_ms);
    assert!(
        first.is_some() && last.is_some(),
        "the round span is recorded"
    );
    assert!(last >= first);
    assert_eq!(scan.busy_ms, 0, "batch rows have no call time");
}
