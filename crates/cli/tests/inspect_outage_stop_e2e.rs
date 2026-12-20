#![allow(clippy::unwrap_used)]
//! #582, end to end over the fixture repos with a SCRIPTED model (no network, no spend): an outage
//! mid-run either costs minutes or stops the run, and a stopped run starts no later stage.
//!
//! The fake provider drops every connection for N VIRTUAL seconds, from the first request of a
//! chosen stage. Every wait of the run's network wait sleeps through the process sleeper, which
//! here moves a virtual clock and returns at once, so a fifteen-minute wait takes no time.
//!
//! * A short drop: the run waits, sends the same requests again and finishes with the same output
//!   as an uninterrupted run.
//! * A long drop: the run exits with the outage code and has not called the group reviewer or the
//!   possible-duplicate check. A resume finishes every repo and runs the group review once, over
//!   all of them.
//! * An auth failure never waits.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use camerata::inspect_cmd::{
    resume_inspect, run_inspect_pipeline_controlled, InspectArgs, InspectError, InspectOutcome,
    Seams, EXIT_INCOMPLETE_RUN,
};
use camerata_server::cost_cap::FailureClass;
use camerata_server::llm::{LlmPort, LlmRequest, LlmResponse, ProjectBackend};

// ── The virtual clock ────────────────────────────────────────────────────────────────────────

/// A sleeper that moves the virtual clock by each wait and returns at once.
struct VirtualClock {
    secs: AtomicU64,
}

impl camerata_server::network_wait::Sleeper for VirtualClock {
    fn sleep<'a>(
        &'a self,
        d: Duration,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
        self.secs.fetch_add(d.as_secs(), Ordering::SeqCst);
        Box::pin(tokio::task::yield_now())
    }
}

/// Installs the virtual clock as the process sleeper while alive.
struct ClockGuard(Arc<VirtualClock>);

impl ClockGuard {
    fn install() -> Self {
        let clock = Arc::new(VirtualClock {
            secs: AtomicU64::new(0),
        });
        camerata_server::network_wait::set_process_sleeper(Some(clock.clone()));
        Self(clock)
    }
    fn now(&self) -> u64 {
        self.0.secs.load(Ordering::SeqCst)
    }
}

impl Drop for ClockGuard {
    fn drop(&mut self) {
        camerata_server::network_wait::set_process_sleeper(None);
    }
}

// ── The fake provider ────────────────────────────────────────────────────────────────────────

/// The stage a request belongs to, read from its system prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Finder,
    Fix,
    CloneJudge,
    RuleFit,
    GroupReview,
    DuplicateCheck,
    Other,
}

fn stage_of(req: &LlmRequest) -> Stage {
    let system = req.system.as_deref().unwrap_or_default();
    if camerata_server::rule_fit::judge::is_judge_request(req) {
        Stage::RuleFit
    } else if camerata_server::ai_audit::group_review::stand_in_reply(Some(system), "").is_some() {
        Stage::GroupReview
    } else if system.starts_with(&camerata_server::possible_duplicate::check::system_prompt()) {
        Stage::DuplicateCheck
    } else if system.starts_with("You write ONE concrete, codebase-specific fix") {
        Stage::Fix
    } else if system.starts_with("You are a senior software architect performing a CONFORMANCE") {
        Stage::Finder
    } else if system
        .starts_with(camerata_server::onboard::clone_advisory::prompt::JUDGE_SYSTEM_PREFIX)
    {
        Stage::CloneJudge
    } else {
        Stage::Other
    }
}

/// What goes wrong, from the first request of `from` on.
#[derive(Clone, Copy)]
enum Fault {
    /// Every connection drops for `secs` virtual seconds.
    Drop { from: Stage, secs: u64 },
    /// The provider refuses the key.
    Auth { from: Stage },
}

struct Provider {
    clock: Arc<VirtualClock>,
    fault: Option<Fault>,
    started_at: Mutex<Option<u64>>,
    /// Every request: its stage and whether it was answered.
    calls: Mutex<Vec<(Stage, bool)>>,
    /// The run's control, when the test hands it one: a request that arrives once it refuses
    /// sends (an operator or outage stop) is counted in `after_stop`.
    control: Mutex<Option<Arc<camerata_server::operator_stop::RunControl>>>,
    after_stop: std::sync::atomic::AtomicUsize,
    /// The batches the provider accepted, by id: their items.
    batches: Mutex<Vec<(String, Vec<camerata_server::llm::BatchItem>)>>,
    /// The stage whose first answered request is followed by the operator's stop on the watched
    /// control, as Ctrl+C does while the run is still polled ([`operator_stop::run_until_stopped`]).
    stop_on: Mutex<Option<Stage>>,
    /// The finder names one rule that is not in the library (an invented id), so the rule fit
    /// judge has an id to ask about.
    invent: std::sync::atomic::AtomicBool,
    /// Set once the provider stopped the run ([`Self::stop_after`]).
    stopped: std::sync::atomic::AtomicBool,
    /// The stage whose first submit is accepted (the batch is recorded) but loses its reply: a
    /// transport error not marked `not_sent`, as when the connection drops after the request
    /// reached the provider. Cleared when it fires.
    lost_submit_reply: Mutex<Option<Stage>>,
    /// When true, the next poll fails once in transport.
    fail_next_poll: std::sync::atomic::AtomicBool,
    /// How many polls failed in transport.
    failed_polls: std::sync::atomic::AtomicUsize,
}

impl Provider {
    fn new(clock: &ClockGuard, fault: Option<Fault>) -> Self {
        Self {
            clock: clock.0.clone(),
            fault,
            started_at: Mutex::new(None),
            calls: Mutex::new(Vec::new()),
            control: Mutex::new(None),
            after_stop: std::sync::atomic::AtomicUsize::new(0),
            batches: Mutex::new(Vec::new()),
            stop_on: Mutex::new(None),
            invent: std::sync::atomic::AtomicBool::new(false),
            stopped: std::sync::atomic::AtomicBool::new(false),
            lost_submit_reply: Mutex::new(None),
            fail_next_poll: std::sync::atomic::AtomicBool::new(false),
            failed_polls: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    /// Make the next poll fail once in transport; the run's network wait retries it.
    fn dropping_one_poll(self) -> Self {
        self.fail_next_poll.store(true, Ordering::SeqCst);
        self
    }

    /// Accept and record the first submit of `from`, then return a transport error whose reply
    /// was lost (not marked `not_sent`).
    fn losing_one_submit_reply(self, from: Stage) -> Self {
        *self.lost_submit_reply.lock().unwrap() = Some(from);
        self
    }

    fn failed_polls(&self) -> usize {
        self.failed_polls.load(Ordering::SeqCst)
    }

    /// The custom ids of each accepted batch, in submission order.
    fn batch_ids(&self) -> Vec<Vec<String>> {
        self.batches
            .lock()
            .unwrap()
            .iter()
            .map(|(_, items)| items.iter().map(|i| i.custom_id.clone()).collect())
            .collect()
    }

    /// The operator's stop on the watched control, once, after the first answered request of the
    /// stage [`Self::stop_on`] names.
    async fn stop_after(&self, req: &LlmRequest, answered: bool) {
        let stop = answered && *self.stop_on.lock().unwrap() == Some(stage_of(req));
        let control = self.control.lock().unwrap().clone();
        if let (true, Some(control)) = (stop, control) {
            *self.stop_on.lock().unwrap() = None;
            self.stopped.store(true, Ordering::SeqCst);
            control.stop().await;
        }
    }

    /// With [`Self::invent`] set: the finder's invented finding, and well-formed replies for the
    /// parts a model finding goes through after it (its calibration and its fix), so a run that
    /// carries it completes. `None` otherwise, and for any other request.
    fn invented_part_reply(&self, stage: Stage, req: &LlmRequest) -> Option<String> {
        use camerata_server::run_store::PartKind;
        if !self.invent.load(Ordering::SeqCst) {
            return None;
        }
        if stage == Stage::Finder {
            return Some(INVENTED_FINDING.to_string());
        }
        match camerata_server::run_store::journal::classify(req).0 {
            PartKind::Calibration => Some(
                serde_json::json!({
                    "severity": "medium", "real": "yes", "reason": "checked", "effort": "low",
                })
                .to_string(),
            ),
            PartKind::Fix => {
                // A fix is addressed by the opaque id its block's frame is labeled with.
                let fixes: Vec<serde_json::Value> = req
                    .prompt
                    .lines()
                    .filter(|l| l.starts_with("<<<UNTRUSTED "))
                    .filter_map(|l| l.split("\"finding ").nth(1))
                    .filter_map(|rest| rest.split('"').next())
                    .map(|id| serde_json::json!({"id": id, "fix": "Add a limit to the query."}))
                    .collect();
                Some(serde_json::json!({ "fixes": fixes }).to_string())
            }
            _ => None,
        }
    }

    /// [`Self::new`] with a finder that names an invented id ([`INVENTED_FINDING`]).
    fn inventing(clock: &ClockGuard, fault: Option<Fault>) -> Self {
        let p = Self::new(clock, fault);
        p.invent.store(true, Ordering::SeqCst);
        p
    }

    fn watch(&self, control: &Arc<camerata_server::operator_stop::RunControl>) {
        *self.control.lock().unwrap() = Some(control.clone());
    }

    /// Requests of any kind that reached the provider after the run's stop.
    fn after_stop(&self) -> usize {
        self.after_stop.load(Ordering::SeqCst)
    }

    fn calls_of(&self, stage: Stage) -> usize {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|(s, _)| *s == stage)
            .count()
    }

    fn refused(&self) -> usize {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, ok)| !ok)
            .count()
    }

    fn respond(&self, req: &LlmRequest) -> anyhow::Result<LlmResponse> {
        if self
            .control
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|c| c.refuses_sends())
        {
            self.after_stop.fetch_add(1, Ordering::SeqCst);
        }
        let stage = stage_of(req);
        let now = self.clock.secs.load(Ordering::SeqCst);
        let failure = match self.fault {
            None => None,
            Some(Fault::Drop { from, secs }) => {
                let mut started = self.started_at.lock().unwrap();
                if started.is_none() && stage == from {
                    *started = Some(now);
                }
                started.filter(|at| now < at + secs).map(|_| {
                    (
                        FailureClass::Transport,
                        "Anthropic API request failed: connection reset by peer",
                    )
                })
            }
            Some(Fault::Auth { from }) => {
                let mut started = self.started_at.lock().unwrap();
                if started.is_none() && stage == from {
                    *started = Some(now);
                }
                started.map(|_| {
                    (
                        FailureClass::AuthOrBilling,
                        "Anthropic API HTTP 401: invalid x-api-key",
                    )
                })
            }
        };
        self.calls.lock().unwrap().push((stage, failure.is_none()));
        if let Some((class, message)) = failure {
            let mut f = camerata_server::failure::LlmCallFailure::new(class, message);
            f.retryable = class == FailureClass::Transport;
            return Err(anyhow::Error::new(f));
        }
        Ok(self.answer(req))
    }

    /// The reply the provider gives `req` when it answers.
    fn answer(&self, req: &LlmRequest) -> LlmResponse {
        let stage = stage_of(req);
        let text = if stage == Stage::CloneJudge {
            clone_verdicts(&req.prompt)
        } else if let Some(reply) =
            camerata_server::rule_fit::judge::stand_in_reply(req.system.as_deref(), &req.prompt)
        {
            // No listed rule fits: the id stays a rule candidate, and the run is complete.
            reply
        } else if let Some(reply) = self.invented_part_reply(stage, req) {
            reply
        } else {
            camerata_server::ai_audit::group_review::stand_in_reply(
                req.system.as_deref(),
                &req.prompt,
            )
            .unwrap_or_else(|| {
            r#"{"findings":[],"proposed_rules":[],"needs_files":[],"verdicts":[],"fixes":[],"recommendations":[]}"#
                .to_string()
            })
        };
        LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text,
            model: req.model.clone(),
            backend: "stub".to_string(),
            cost_usd: Some(0.0),
            input_tokens: Some(10),
            output_tokens: Some(10),
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            or_cache_discount: None,
            truncated: false,
        }
    }
}

#[async_trait]
impl LlmPort for Provider {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        let out = self.respond(&req);
        self.stop_after(&req, out.is_ok()).await;
        out
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        let r = self.respond(&req);
        if let Ok(r) = &r {
            on_delta(&r.text);
        }
        self.stop_after(&req, r.is_ok()).await;
        r
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// The clone judge's answer: "unsure" for every candidate the request frames (an undecided
/// candidate is not reported, so the check completes and adds no row).
fn clone_verdicts(prompt: &str) -> String {
    let verdicts: Vec<serde_json::Value> = prompt
        .lines()
        .filter(|l| l.starts_with("<<<UNTRUSTED "))
        .filter_map(|l| l.split("\"candidate ").nth(1))
        .filter_map(|rest| rest.split('"').next())
        .map(|id| serde_json::json!({"id": id, "verdict": "unsure", "concept": ""}))
        .collect();
    serde_json::json!({ "verdicts": verdicts }).to_string()
}

/// The finder's reply when it names an invented id: one finding of a rule the library does not
/// hold, quoting a line the fixture has.
const INVENTED_FINDING: &str = r#"{"findings":[{"rule":"LIST-QUERY-RETURNS-EVERY-ROW-1","severity":"medium","path":"src/db.rs","line":8,"code":"pub fn find_user_query(user_id: &str) -> String {","title":"The list query returns every row","detail":"The query has no limit, so a large table is read whole."}],"proposed_rules":[],"needs_files":[],"verdicts":[],"fixes":[],"recommendations":[]}"#;

/// Two copies of one pricing decision: the clone check's candidates.
const DECISION: &str = "pub fn FUNC(order: &Order, user: &User) -> f64 {\n    let base = order.subtotal * order.quantity as f64;\n    if user.is_premium {\n        let discount = base * RATE;\n        return base - discount;\n    }\n    if base > 100.0 && order.coupon.is_some() {\n        return base - 10.0;\n    }\n    base + order.shipping\n}\n";

/// A batch item as the request it carries (the system prompt, the user text, the model).
fn request_of(item: &camerata_server::llm::BatchItem) -> LlmRequest {
    let content = serde_json::to_value(&item.params.messages[0].content).unwrap();
    let prompt = match content.as_str() {
        Some(t) => t.to_string(),
        None => content
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|b| b["text"].as_str())
            .collect::<String>(),
    };
    let mut req = LlmRequest::new(prompt);
    req.system.clone_from(&item.params.system);
    req.model.clone_from(&item.params.model);
    req
}

/// The same provider through the Message Batches API. A submit while the network is down is
/// refused at connect (it never reached the provider, so the run may wait and send it again);
/// a submit once the run stopped is counted in `after_stop`. With
/// [`Provider::losing_one_submit_reply`] the batch is accepted and recorded, then the submit
/// returns a transport error not marked `not_sent`. One poll can fail once in transport
/// ([`Provider::dropping_one_poll`]).
#[async_trait]
impl camerata_server::ai_audit::BatchApi for Provider {
    fn has_api_key(&self) -> bool {
        true
    }
    fn realtime(&self) -> &dyn LlmPort {
        self
    }
    async fn count_input_tokens(&self, _req: &LlmRequest, _model: &str) -> Option<u64> {
        None
    }
    async fn submit(&self, items: Vec<camerata_server::llm::BatchItem>) -> anyhow::Result<String> {
        let first = items.first().map(request_of);
        let lost_from = *self.lost_submit_reply.lock().unwrap();
        if let Some(from) = lost_from {
            if first.as_ref().is_some_and(|r| stage_of(r) == from) {
                *self.lost_submit_reply.lock().unwrap() = None;
                let mut batches = self.batches.lock().unwrap();
                let id = format!("msgbatch_acme_{}", batches.len());
                batches.push((id.clone(), items));
                drop(batches);
                self.calls.lock().unwrap().push((from, false));
                let mut f = camerata_server::failure::LlmCallFailure::new(
                    FailureClass::Transport,
                    "Anthropic API request failed: connection reset by peer after the batch was accepted",
                );
                f.retryable = true;
                f.attempts = vec![camerata_server::failure::AttemptRecord {
                    message: "error sending request: connection reset by peer".to_string(),
                    not_sent: false,
                    ..Default::default()
                }];
                return Err(anyhow::Error::new(f));
            }
        }
        if let Some(Err(e)) = first.as_ref().map(|r| self.respond(r)) {
            let mut f = camerata_server::failure::LlmCallFailure::new(
                camerata_server::failure::classify_error(&e),
                format!("{e:#}"),
            );
            f.attempts = vec![camerata_server::failure::AttemptRecord {
                message: "error sending request: connection refused".to_string(),
                not_sent: true,
                ..Default::default()
            }];
            return Err(anyhow::Error::new(f));
        }
        let mut batches = self.batches.lock().unwrap();
        let id = format!("msgbatch_acme_{}", batches.len());
        batches.push((id.clone(), items));
        Ok(id)
    }
    async fn poll(&self, _batch_id: &str) -> anyhow::Result<camerata_server::llm::BatchStatus> {
        if self.fail_next_poll.swap(false, Ordering::SeqCst) {
            self.failed_polls.fetch_add(1, Ordering::SeqCst);
            let mut f = camerata_server::failure::LlmCallFailure::new(
                FailureClass::Transport,
                "Anthropic API request failed: connection reset by peer",
            );
            f.retryable = true;
            f.attempts = vec![camerata_server::failure::AttemptRecord {
                message: "error sending request: connection reset by peer".to_string(),
                not_sent: true,
                ..Default::default()
            }];
            return Err(anyhow::Error::new(f));
        }
        Ok(camerata_server::llm::BatchStatus {
            processing_status: "ended".to_string(),
            request_counts: Default::default(),
        })
    }
    async fn fetch(
        &self,
        batch_id: &str,
        _ttl: camerata_server::llm::CacheTtl,
    ) -> anyhow::Result<Vec<camerata_server::llm::BatchResultRow>> {
        let batches = self.batches.lock().unwrap();
        let items = batches
            .iter()
            .find(|(id, _)| id == batch_id)
            .map(|(_, items)| items.clone())
            .unwrap_or_default();
        Ok(items
            .iter()
            .map(|item| camerata_server::llm::BatchResultRow {
                custom_id: item.custom_id.clone(),
                response: Some(self.answer(&request_of(item))),
                error: None,
                billed: None,
            })
            .collect())
    }
}

// ── The runs ─────────────────────────────────────────────────────────────────────────────────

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

fn stage_fixture(dest: &Path, clones: bool) {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../server/tests/fixtures/e2e_report_repo");
    copy(&root, dest);
    if clones {
        for (file, func, rate) in [
            ("src/pricing.rs", "apply_discount", "0.2"),
            ("src/quote.rs", "quote_total", "0.15"),
        ] {
            std::fs::write(
                dest.join(file),
                DECISION.replace("FUNC", func).replace("RATE", rate),
            )
            .unwrap();
        }
    }
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.email", "outage-e2e@camerata.local"],
        &["config", "user.name", "Outage E2E"],
        &["add", "."],
        &["commit", "-q", "-m", "fixture"],
    ] {
        let out = std::process::Command::new("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .current_dir(dest)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    }
}

/// Two fixture repos, the state folder and the export path, kept alive for the test.
struct Workspace {
    _state: tempfile::TempDir,
    _state_env: camerata_test_env::EnvGuard,
    _dep_env: camerata_test_env::EnvGuard,
    repos: Vec<tempfile::TempDir>,
    out: tempfile::TempDir,
}

impl Workspace {
    fn new(repos: usize) -> Self {
        Self::with(repos, false)
    }

    /// `repos` fixture repos, each holding two copies of one decision when `clones` is set.
    fn with(repos: usize, clones: bool) -> Self {
        let state = tempfile::tempdir().unwrap();
        let state_env = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
        let dep_env = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
        let repos = (0..repos)
            .map(|_| {
                let r = tempfile::tempdir().unwrap();
                stage_fixture(r.path(), clones);
                r
            })
            .collect();
        Self {
            _state: state,
            _state_env: state_env,
            _dep_env: dep_env,
            repos,
            out: tempfile::tempdir().unwrap(),
        }
    }

    fn export(&self, name: &str) -> PathBuf {
        self.out.path().join(name)
    }

    fn args(&self, export: &Path) -> InspectArgs {
        let names = ["acme/acme-api", "acme/acme-web"];
        InspectArgs {
            repo: self.repos[0].path().to_path_buf(),
            also_repos: self.repos[1..]
                .iter()
                .map(|r| r.path().to_path_buf())
                .collect(),
            repo_names: names[..self.repos.len()]
                .iter()
                .map(|n| (*n).to_string())
                .collect(),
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
            // Full details from the finder: a model finding then needs no detail rewrite, which
            // the fake provider does not answer.
            efficiency: vec![
                "warm_schedule=off".to_string(),
                "terse_output=off".to_string(),
            ],
            client: "Acme Corp".to_string(),
            client_engagement: false,
            run_client_tooling: false,
            consensus: false,
            finder: Default::default(),
            exclude: Vec::new(),
        }
    }

    async fn run(&self, llm: &Provider, export: &Path) -> Result<InspectOutcome, InspectError> {
        self.run_args(llm, self.args(export)).await
    }

    /// A run with `args`, on a run control the provider watches: a request that reaches the
    /// provider once the run stopped is counted ([`Provider::after_stop`]). An outage stop must
    /// have reached the control by the end: the provider's count is only as good as that.
    async fn run_args(
        &self,
        llm: &Provider,
        args: InspectArgs,
    ) -> Result<InspectOutcome, InspectError> {
        let control = Arc::new(camerata_server::operator_stop::RunControl::new());
        llm.watch(&control);
        let out = self.run_on(llm, args, control.clone()).await;
        let stopped = match &out {
            Ok(o) => o.outage_stopped(),
            Err(e) => e.exit_code() == EXIT_INCOMPLETE_RUN,
        };
        if stopped {
            assert!(
                control.refuses_sends(),
                "the outage stop never reached the run's control: waiting calls could still send"
            );
        }
        out
    }

    async fn run_on(
        &self,
        llm: &dyn LlmPort,
        args: InspectArgs,
        control: Arc<camerata_server::operator_stop::RunControl>,
    ) -> Result<InspectOutcome, InspectError> {
        run_inspect_pipeline_controlled(
            args,
            true,
            &camerata_server::credentials::MemoryCredentialStore::new(),
            Seams {
                resume: None,
                llm: Some(llm),
                preflight_sink: &|_| {},
                tools: None,
            },
            control,
        )
        .await
    }

    async fn resume(
        &self,
        llm: &Provider,
        run_id: &str,
        export: &Path,
    ) -> Result<InspectOutcome, InspectError> {
        resume_inspect(
            run_id,
            &[],
            Some(export.to_path_buf()),
            None,
            true,
            &camerata_server::credentials::MemoryCredentialStore::new(),
            Seams {
                resume: None,
                llm: Some(llm),
                preflight_sink: &|_| {},
                tools: None,
            },
        )
        .await
    }
}

fn zip_entry(path: &Path, name: &str) -> String {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    archive
        .by_name(name)
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

/// What a run found, in a form two runs can be compared by: every finding's rule, place, severity
/// and title, sorted.
fn findings_of(export: &Path) -> Vec<String> {
    let doc: serde_json::Value =
        serde_json::from_str(&zip_entry(export, "json/inspection.json")).unwrap();
    let mut out: Vec<String> = doc["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            format!(
                "{} | {} | {} | {} | {} | {}",
                f["repo"], f["rule_id"], f["file"], f["line"], f["severity"], f["title"]
            )
        })
        .collect();
    out.sort();
    out
}

fn typst(test: &str) -> bool {
    camerata_test_env::typst_on_path_for(test)
}

/// An uninterrupted run over `repos` fixture repos: its findings and how many group review calls
/// it made.
/// (Over fixture repos that hold clone candidates when `clones` is set.)
async fn reference_with(repos: usize, clones: bool) -> (Vec<String>, usize) {
    let clock = ClockGuard::install();
    let ws = Workspace::with(repos, clones);
    let llm = Provider::new(&clock, None);
    let export = ws.export("reference.zip");
    let outcome = ws
        .run(&llm, &export)
        .await
        .expect("the reference run completes");
    assert!(
        outcome.incomplete_reasons.is_empty(),
        "{:?}",
        outcome.incomplete_reasons
    );
    assert_eq!(clock.now(), 0, "an uninterrupted run never waits");
    (findings_of(&export), llm.calls_of(Stage::GroupReview))
}

/// An uninterrupted batch-mode run over `repos` fixture repos: its findings and the custom ids
/// of each accepted batch, in submission order.
async fn batch_reference_with(repos: usize, clones: bool) -> (Vec<String>, Vec<Vec<String>>) {
    let clock = ClockGuard::install();
    let ws = Workspace::with(repos, clones);
    let provider = Arc::new(Provider::new(&clock, None));
    let seam = camerata_server::ai_audit::BatchSeam::new(provider.clone());
    let control = Arc::new(camerata_server::operator_stop::RunControl::new());
    provider.watch(&control);
    let export = ws.export("batch-reference.zip");
    let mut args = ws.args(&export);
    args.batch = true;
    args.realtime = false;
    let outcome = ws
        .run_on(&seam, args, control)
        .await
        .expect("the reference run completes");
    assert!(
        outcome.incomplete_reasons.is_empty(),
        "{:?}",
        outcome.incomplete_reasons
    );
    assert_eq!(clock.now(), 0, "an uninterrupted run never waits");
    let batches = provider.batch_ids();
    assert!(!batches.is_empty(), "the reference run used the batch path");
    let findings = findings_of(&export);
    assert!(!findings.is_empty(), "the reference run found something");
    (findings, batches)
}

// ── A short drop costs minutes ───────────────────────────────────────────────────────────────

async fn a_short_drop_waits_and_finishes_like_an_uninterrupted_run(from: Stage, test: &str) {
    a_short_drop_case(from, test, false).await;
}

async fn a_short_drop_case(from: Stage, test: &str, clones: bool) {
    if !typst(test) {
        return;
    }
    let (want, _) = reference_with(1, clones).await;
    let clock = ClockGuard::install();
    let ws = Workspace::with(1, clones);
    // Three minutes: far past the transport's own retries, well inside the network wait.
    let llm = Provider::new(&clock, Some(Fault::Drop { from, secs: 180 }));
    let export = ws.export("short.zip");
    let outcome = ws
        .run(&llm, &export)
        .await
        .expect("the run waits and completes");
    assert!(llm.refused() > 0, "the drop happened");
    assert!(
        clock.now() >= 180,
        "the run waited out the drop: {} s",
        clock.now()
    );
    assert!(
        outcome.incomplete_reasons.is_empty(),
        "a short drop left the run incomplete: {:?}",
        outcome.incomplete_reasons
    );
    assert!(!outcome.outage_stopped());
    assert_eq!(outcome.exit_code(), 0);
    assert_eq!(
        findings_of(&export),
        want,
        "the same output as an uninterrupted run"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_short_drop_during_the_finder_costs_minutes_not_the_run() {
    a_short_drop_waits_and_finishes_like_an_uninterrupted_run(
        Stage::Finder,
        "a_short_drop_during_the_finder",
    )
    .await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_short_drop_during_the_fix_stage_costs_minutes_not_the_run() {
    a_short_drop_waits_and_finishes_like_an_uninterrupted_run(
        Stage::Fix,
        "a_short_drop_during_the_fix_stage",
    )
    .await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_short_drop_during_the_clone_check_costs_minutes_not_the_run() {
    a_short_drop_case(
        Stage::CloneJudge,
        "a_short_drop_during_the_clone_check",
        true,
    )
    .await;
}

// ── A long drop stops the run, and no later stage starts ─────────────────────────────────────

async fn a_long_drop_stops_the_run_and_a_resume_reviews_every_repo_once(from: Stage, test: &str) {
    a_long_drop_case(from, test, false).await;
}

/// The end of a run the outage stop ended (#582): nothing is exported, internal or not, it exits 6 with the outage named, and it is saved for `--resume`. Its run id.
fn stopped_without_export(result: Result<InspectOutcome, InspectError>, export: &Path) -> String {
    assert!(
        !export.exists(),
        "an export was written after the outage stop"
    );
    let outcome = match result {
        Ok(outcome) => outcome,
        Err(e) => panic!("the stopped internal run ended with an error: {e}"),
    };
    assert!(outcome.outage_stopped(), "{:?}", outcome.incomplete_reasons);
    assert_eq!(outcome.exit_code(), EXIT_INCOMPLETE_RUN);
    assert_eq!(outcome.export_zip_bytes, 0, "nothing was exported");
    outcome.run_id.expect("the run was saved")
}

async fn a_long_drop_case(from: Stage, test: &str, clones: bool) {
    if !typst(test) {
        return;
    }
    let (want, want_group_calls) = reference_with(2, clones).await;
    assert!(want_group_calls > 0, "the reference run had a group review");
    let clock = ClockGuard::install();
    let ws = Workspace::with(2, clones);
    // A day: past any wait.
    let down = Provider::new(
        &clock,
        Some(Fault::Drop {
            from,
            secs: 24 * 3600,
        }),
    );
    let export = ws.export("stopped.zip");
    let run_id = stopped_without_export(ws.run(&down, &export).await, &export);
    assert!(down.calls_of(from) > 0, "the drop reached the stage");
    assert_eq!(
        down.after_stop(),
        0,
        "a model request of some kind reached the provider after the outage stop"
    );
    assert!(
        clock.now() >= camerata_server::network_wait::NETWORK_WAIT_TOTAL.as_secs(),
        "the run waited the whole network wait before stopping: {} s",
        clock.now()
    );
    assert_eq!(
        down.calls_of(Stage::GroupReview),
        0,
        "the group reviewer was called after the outage stop"
    );
    assert_eq!(
        down.calls_of(Stage::DuplicateCheck),
        0,
        "the possible-duplicate check was called after the outage stop"
    );
    // Saved, with the stop reason in run.json (owner's binding answer, 2026-11-30): the exit code
    // is the plain incomplete one, so run.json is where a script reads why.
    let record = camerata_server::run_store::read_record(&run_id).expect("run.json");
    assert_eq!(
        record.status,
        camerata_server::run_store::RunStatus::Incomplete
    );
    assert!(
        record
            .incomplete_reasons
            .iter()
            .any(|r| r.contains("model provider could not be reached")),
        "the outage stop is named in run.json: {:?}",
        record.incomplete_reasons
    );

    // The provider is back: the resume finishes every repo and reviews them once, together.
    let up = Provider::new(&clock, None);
    let resumed_export = ws.export("resumed.zip");
    let resumed = ws
        .resume(&up, &run_id, &resumed_export)
        .await
        .expect("the resume completes");
    assert!(
        resumed.incomplete_reasons.is_empty(),
        "{:?}",
        resumed.incomplete_reasons
    );
    assert_eq!(resumed.exit_code(), 0);
    assert_eq!(
        up.calls_of(Stage::GroupReview),
        want_group_calls,
        "the resume runs exactly one group review, over every repo"
    );
    assert_eq!(findings_of(&resumed_export), want);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_long_drop_during_the_clone_check_stops_the_run_before_the_group_review() {
    a_long_drop_case(
        Stage::CloneJudge,
        "a_long_drop_during_the_clone_check",
        true,
    )
    .await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_long_drop_during_the_finder_stops_the_run_before_the_group_review() {
    a_long_drop_stops_the_run_and_a_resume_reviews_every_repo_once(
        Stage::Finder,
        "a_long_drop_during_the_finder",
    )
    .await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_long_drop_during_the_fix_stage_stops_the_run_before_the_group_review() {
    a_long_drop_stops_the_run_and_a_resume_reviews_every_repo_once(
        Stage::Fix,
        "a_long_drop_during_the_fix_stage",
    )
    .await;
}

/// Two problems of different rules two lines apart in one file of every fixture repo: the
/// possible-duplicate check's candidate pair (a raw SQL concatenation and a secret in a URL).
fn plant_a_candidate_pair(ws: &Workspace) {
    for repo in &ws.repos {
        std::fs::write(
            repo.path().join("src/pair.rs"),
            "pub fn lookup(id: &str) -> (String, String) {\n    let q = format!(\"SELECT * FROM orders WHERE id = {id}\");\n    let u = \"https://hooks.example.com/notify?token=abc123def456\".to_string();\n    (q, u)\n}\n",
        )
        .unwrap();
        for args in [
            &["add", "."][..],
            &["commit", "-q", "-m", "a candidate pair"],
        ] {
            let out = std::process::Command::new("git")
                .args(camerata_server::test_git::DETERMINISTIC_GIT)
                .current_dir(repo.path())
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?}");
        }
    }
}

/// A long drop that starts in a run-wide stage, the group review or the possible-duplicate check:
/// the stop is folded into the report and ledger, so nothing is exported, the run exits 6 with
/// the reason in run.json, and a resume finishes it like an uninterrupted run.
async fn a_long_drop_in_a_run_wide_stage_case(from: Stage, test: &str) {
    if !typst(test) {
        return;
    }
    let clock = ClockGuard::install();
    let (want, want_fit_calls, want_group_calls, want_dup_calls) = {
        let ws = Workspace::with(2, true);
        plant_a_candidate_pair(&ws);
        let llm = Provider::inventing(&clock, None);
        let export = ws.export("reference.zip");
        let outcome = ws
            .run(&llm, &export)
            .await
            .expect("the reference run completes");
        assert!(
            outcome.incomplete_reasons.is_empty(),
            "{:?}",
            outcome.incomplete_reasons
        );
        (
            findings_of(&export),
            llm.calls_of(Stage::RuleFit),
            llm.calls_of(Stage::GroupReview),
            llm.calls_of(Stage::DuplicateCheck),
        )
    };
    assert!(
        want_fit_calls > 0,
        "the reference run asked the rule fit judge"
    );
    assert!(want_group_calls > 0, "the reference run had a group review");
    assert!(
        want_dup_calls > 0,
        "the reference run had a possible-duplicate check"
    );
    let ws = Workspace::with(2, true);
    plant_a_candidate_pair(&ws);
    let down = Provider::inventing(
        &clock,
        Some(Fault::Drop {
            from,
            secs: 24 * 3600,
        }),
    );
    let export = ws.export("stopped.zip");
    let run_id = stopped_without_export(ws.run(&down, &export).await, &export);
    assert!(down.calls_of(from) > 0, "the drop reached the stage");
    assert_eq!(
        down.after_stop(),
        0,
        "a model request of some kind reached the provider after the outage stop"
    );
    assert!(
        clock.now() >= camerata_server::network_wait::NETWORK_WAIT_TOTAL.as_secs(),
        "the run waited the whole network wait before stopping: {} s",
        clock.now()
    );
    if from == Stage::RuleFit {
        assert_eq!(
            down.calls_of(Stage::GroupReview),
            0,
            "the group reviewer was called after the outage stop"
        );
    }
    if matches!(from, Stage::RuleFit | Stage::GroupReview) {
        assert_eq!(
            down.calls_of(Stage::DuplicateCheck),
            0,
            "the possible-duplicate check was called after the outage stop"
        );
    }
    let record = camerata_server::run_store::read_record(&run_id).expect("run.json");
    assert_eq!(
        record.status,
        camerata_server::run_store::RunStatus::Incomplete
    );
    assert!(
        record
            .incomplete_reasons
            .iter()
            .any(|r| r.contains("model provider could not be reached")),
        "the outage stop is named in run.json: {:?}",
        record.incomplete_reasons
    );

    // The provider is back: the resume finishes the stopped stage and everything after it.
    let up = Provider::inventing(&clock, None);
    let resumed_export = ws.export("resumed.zip");
    let resumed = ws
        .resume(&up, &run_id, &resumed_export)
        .await
        .expect("the resume completes");
    assert!(
        resumed.incomplete_reasons.is_empty(),
        "{:?}",
        resumed.incomplete_reasons
    );
    assert_eq!(resumed.exit_code(), 0);
    if from == Stage::RuleFit {
        assert_eq!(
            up.calls_of(Stage::RuleFit),
            want_fit_calls,
            "the resume asks the rule fit judge once"
        );
    } else {
        assert_eq!(
            up.calls_of(Stage::RuleFit),
            0,
            "the rule fit judge that answered before the stop is replayed, never paid again"
        );
    }
    if matches!(from, Stage::RuleFit | Stage::GroupReview) {
        assert_eq!(
            up.calls_of(Stage::GroupReview),
            want_group_calls,
            "the resume runs exactly one group review, over every repo"
        );
    } else {
        assert_eq!(
            up.calls_of(Stage::GroupReview),
            0,
            "the group review that answered before the stop is replayed, never paid again"
        );
    }
    assert_eq!(
        up.calls_of(Stage::DuplicateCheck),
        want_dup_calls,
        "the resume runs the possible-duplicate check once"
    );
    assert_eq!(findings_of(&resumed_export), want);
}

/// A stop before the rule fit judge (#582): the judge is a run-wide
/// stage, so after a long drop in the fix stage it sends nothing and leaves one note.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_long_drop_before_the_rule_fit_judge_never_asks_it() {
    if !typst("a_long_drop_before_the_rule_fit_judge") {
        return;
    }
    let clock = ClockGuard::install();
    {
        let ws = Workspace::new(1);
        let llm = Provider::inventing(&clock, None);
        let export = ws.export("reference.zip");
        ws.run(&llm, &export)
            .await
            .expect("the reference run completes");
        assert!(
            llm.calls_of(Stage::RuleFit) > 0,
            "anti-vacuity: an uninterrupted run asks the rule fit judge"
        );
    }
    let ws = Workspace::new(1);
    let down = Provider::inventing(
        &clock,
        Some(Fault::Drop {
            from: Stage::Fix,
            secs: 24 * 3600,
        }),
    );
    let export = ws.export("stopped.zip");
    let run_id = stopped_without_export(ws.run(&down, &export).await, &export);
    assert_eq!(
        down.calls_of(Stage::RuleFit),
        0,
        "the rule fit judge was asked after the outage stop"
    );
    let saved: serde_json::Value = serde_json::from_slice(
        &std::fs::read(
            camerata_server::run_store::runs_dir()
                .join(&run_id)
                .join(camerata_server::run_store::REPORT_FILE),
        )
        .expect("the saved report"),
    )
    .expect("it parses");
    let notes = saved["ledger"]["runner_notes"].to_string();
    assert!(
        notes.contains("rule fit judge: not started"),
        "the judge says it did not start: {notes}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_long_drop_during_the_rule_fit_judge_stops_the_run_with_no_export() {
    a_long_drop_in_a_run_wide_stage_case(Stage::RuleFit, "a_long_drop_during_the_rule_fit_judge")
        .await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_long_drop_during_the_group_review_stops_the_run_with_no_export() {
    a_long_drop_in_a_run_wide_stage_case(Stage::GroupReview, "a_long_drop_during_the_group_review")
        .await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_long_drop_during_the_duplicate_check_stops_the_run_with_no_export() {
    a_long_drop_in_a_run_wide_stage_case(
        Stage::DuplicateCheck,
        "a_long_drop_during_the_duplicate_check",
    )
    .await;
}

/// Issue #582: once the outage stop fires, no later stage runs, the export included (no
/// ruling allows an `--internal` export after a stop). The run is saved, nothing is
/// exported, internal or not, the command exits 6 and `--resume` finishes it.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn after_an_outage_stop_no_export_is_written_not_even_an_internal_one() {
    if !typst("after_an_outage_stop_no_export_is_written") {
        return;
    }
    let clock = ClockGuard::install();
    let ws = Workspace::new(1);
    // The provider goes down at the fix stage, after the finder answered.
    let llm = Provider::new(
        &clock,
        Some(Fault::Drop {
            from: Stage::Fix,
            secs: 24 * 3600,
        }),
    );
    let export = ws.export("internal.zip");
    let run_id = stopped_without_export(ws.run(&llm, &export).await, &export);
    let record = camerata_server::run_store::read_record(&run_id).expect("run.json");
    assert_eq!(
        record.status,
        camerata_server::run_store::RunStatus::Incomplete,
        "saved for --resume"
    );
    let answered_before_stop = llm
        .calls
        .lock()
        .unwrap()
        .iter()
        .filter(|(_, ok)| *ok)
        .count();
    // Nothing after the stop was answered: every request from the drop on was refused, and none
    // came from a stage after the scan.
    assert_eq!(llm.calls_of(Stage::GroupReview), 0);
    assert_eq!(llm.calls_of(Stage::DuplicateCheck), 0);
    assert_eq!(
        llm.after_stop(),
        0,
        "a model request of some kind reached the provider after the outage stop"
    );
    assert!(answered_before_stop > 0);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn after_an_outage_stop_a_client_export_is_refused() {
    if !typst("after_an_outage_stop_a_client_export") {
        return;
    }
    let clock = ClockGuard::install();
    let ws = Workspace::new(1);
    let llm = Provider::new(
        &clock,
        Some(Fault::Drop {
            from: Stage::Fix,
            secs: 24 * 3600,
        }),
    );
    let export = ws.export("client.zip");
    let mut args = ws.args(&export);
    args.client_engagement = true;
    let err = ws
        .run_args(&llm, args)
        .await
        .expect_err("a client export of a stopped run is refused");
    assert_eq!(err.exit_code(), EXIT_INCOMPLETE_RUN, "{err}");
    assert!(!export.exists(), "no package was written for the client");
    assert_eq!(llm.calls_of(Stage::GroupReview), 0);
    assert_eq!(llm.after_stop(), 0);
}

// ── A run that finishes while the operator's stop runs ──────────────────────────────────────

/// The command line's stop keeps the run polled for up to 7 s, so a run can
/// finish after Ctrl+C. Nothing may be exported then, internal or for a client: the operator
/// stopped the run. The provider stops the run's control as it answers the group review, the last
/// model stage of a one-repo run, and the pipeline runs on to its end.
async fn a_run_finished_after_the_operator_stop_case(client: bool, test: &str) {
    if !typst(test) {
        return;
    }
    let clock = ClockGuard::install();
    let ws = Workspace::new(1);
    let llm = Provider::new(&clock, None);
    *llm.stop_on.lock().unwrap() = Some(Stage::GroupReview);
    let export = ws.export("after-stop.zip");
    let mut args = ws.args(&export);
    args.client_engagement = client;
    let result = ws.run_args(&llm, args).await;
    assert!(
        llm.stopped.load(Ordering::SeqCst),
        "anti-vacuity: the operator's stop came as the group review answered"
    );
    assert_eq!(
        llm.calls_of(Stage::DuplicateCheck),
        0,
        "anti-vacuity: no stage after the group review was refused by the stop"
    );
    assert!(
        !export.exists(),
        "an export was written after the operator stopped the run (client: {client}): {:?}",
        result.as_ref().map(|o| o.export_zip_bytes)
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_run_that_finishes_after_the_operator_stop_writes_no_internal_export() {
    a_run_finished_after_the_operator_stop_case(false, "a_run_that_finishes_after_the_stop").await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_run_that_finishes_after_the_operator_stop_writes_no_client_export() {
    a_run_finished_after_the_operator_stop_case(true, "a_run_that_finishes_after_the_stop_client")
        .await;
}

// ── An auth stop never waits ─────────────────────────────────────────────────────────────────

#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_auth_failure_stops_the_run_without_waiting_for_the_network() {
    if !typst("an_auth_failure_stops_the_run_without_waiting") {
        return;
    }
    let clock = ClockGuard::install();
    let ws = Workspace::new(1);
    let llm = Provider::new(
        &clock,
        Some(Fault::Auth {
            from: Stage::Finder,
        }),
    );
    let export = ws.export("auth.zip");
    stopped_without_export(ws.run(&llm, &export).await, &export);
    assert_eq!(clock.now(), 0, "an auth failure waited for the network");
    assert_eq!(llm.calls_of(Stage::GroupReview), 0);
}

/// The batch path (#582): a long drop while the fix stage's batches are submitted stops the
/// run, and once it stopped no batch is submitted. Polls and fetches are not billed and may go on.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_long_drop_in_batch_mode_stops_the_run_and_submits_no_batch_after_the_stop() {
    if !typst("a_long_drop_in_batch_mode") {
        return;
    }
    let clock = ClockGuard::install();
    let _poll = camerata_test_env::EnvGuard::set("CAMERATA_BATCH_POLL_SECS", "1");
    let ws = Workspace::new(1);
    let provider = Arc::new(Provider::new(
        &clock,
        Some(Fault::Drop {
            from: Stage::Fix,
            secs: 24 * 3600,
        }),
    ));
    let seam = camerata_server::ai_audit::BatchSeam::new(provider.clone());
    let control = Arc::new(camerata_server::operator_stop::RunControl::new());
    provider.watch(&control);
    let export = ws.export("batch.zip");
    let mut args = ws.args(&export);
    args.batch = true;
    args.realtime = false;
    stopped_without_export(ws.run_on(&seam, args, control.clone()).await, &export);
    assert!(
        !provider.batches.lock().unwrap().is_empty(),
        "the run used the batch path before the drop"
    );
    assert!(
        provider.calls_of(Stage::Fix) > 0,
        "the drop reached the fix stage"
    );
    assert!(control.refuses_sends());
    assert_eq!(
        provider.after_stop(),
        0,
        "a batch was submitted (or a request sent) after the outage stop"
    );
    assert_eq!(provider.calls_of(Stage::GroupReview), 0);
}

/// A short drop in batch mode clears inside the network wait: the run finishes like an
/// uninterrupted batch run, with one batch per submit. A submit whose reply is lost after the
/// provider accepted the batch is not sent again.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_short_drop_in_batch_mode_finishes_like_an_uninterrupted_run_with_one_batch_per_submit() {
    if !typst("a_short_drop_in_batch_mode") {
        return;
    }
    let _poll = camerata_test_env::EnvGuard::set("CAMERATA_BATCH_POLL_SECS", "1");
    let (want, want_batches) = batch_reference_with(1, false).await;
    let clock = ClockGuard::install();
    let ws = Workspace::new(1);
    let wait = camerata_server::network_wait::NETWORK_WAIT_TOTAL.as_secs();
    let drop_secs = wait / 4;
    assert!(
        drop_secs < wait,
        "the drop is shorter than the network wait"
    );
    let provider = Arc::new(
        Provider::new(
            &clock,
            Some(Fault::Drop {
                from: Stage::Fix,
                secs: drop_secs,
            }),
        )
        .dropping_one_poll(),
    );
    let seam = camerata_server::ai_audit::BatchSeam::new(provider.clone());
    let control = Arc::new(camerata_server::operator_stop::RunControl::new());
    provider.watch(&control);
    let export = ws.export("batch-short.zip");
    let mut args = ws.args(&export);
    args.batch = true;
    args.realtime = false;
    let outcome = ws
        .run_on(&seam, args, control)
        .await
        .expect("the run waits and completes");
    assert!(provider.refused() > 0, "the drop happened");
    assert_eq!(
        provider.failed_polls(),
        1,
        "one poll dropped and was retried"
    );
    assert!(
        provider.calls_of(Stage::Fix) > 0,
        "the drop reached the fix stage"
    );
    assert!(
        clock.now() >= drop_secs,
        "the run waited out the drop: {} s",
        clock.now()
    );
    assert!(
        clock.now() < wait,
        "the drop cleared inside the network wait: {} s",
        clock.now()
    );
    assert!(
        outcome.incomplete_reasons.is_empty(),
        "a short drop left the run incomplete: {:?}",
        outcome.incomplete_reasons
    );
    assert!(!outcome.outage_stopped());
    assert_eq!(outcome.exit_code(), 0);
    assert_eq!(
        findings_of(&export),
        want,
        "the same output as an uninterrupted run"
    );
    assert_eq!(
        provider.batch_ids(),
        want_batches,
        "exactly one batch per submit: no batch was accepted twice"
    );

    // A submit that reached the provider and was accepted, with only its reply lost, is not
    // sent again: the batch list still matches the reference, with no second batch for it.
    let clock = ClockGuard::install();
    let ws = Workspace::new(1);
    let provider =
        Arc::new(Provider::new(&clock, None).losing_one_submit_reply(Stage::GroupReview));
    let seam = camerata_server::ai_audit::BatchSeam::new(provider.clone());
    let control = Arc::new(camerata_server::operator_stop::RunControl::new());
    provider.watch(&control);
    let export = ws.export("batch-lost-reply.zip");
    let mut args = ws.args(&export);
    args.batch = true;
    args.realtime = false;
    let outcome = ws
        .run_on(&seam, args, control)
        .await
        .expect("the run ends after the lost reply");
    assert!(provider.refused() > 0, "the submit's reply was lost");
    assert_eq!(
        provider.batch_ids(),
        want_batches,
        "a submit that may have been accepted is not sent again"
    );
    assert!(
        !outcome.incomplete_reasons.is_empty(),
        "the lost reply left the group review incomplete rather than resubmitting it"
    );
}
