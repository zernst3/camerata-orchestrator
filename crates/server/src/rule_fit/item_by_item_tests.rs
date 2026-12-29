//! The rule fit judge read item by item, end to end over a saved run with a scripted judge (no
//! network, no spend): what a damaged reply costs, what is asked again and what a resume pays.
//!
//! Every case runs the three ways the judge is asked: the CLI, the API in real time and the
//! Message Batches API. The run is a real one (its journal, its checkpoints and its prompt seed),
//! so a resume reads back exactly what an interrupted inspection left.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use super::judge::{fit_invented_rules, fit_invented_rules_in_scan, is_failed_pass, FitSummary};
use super::tests::{report_of, row, standard_library};
use super::*;
use crate::ai_audit::{BatchApi, BatchSeam, FailureClass};
use crate::cost_cap::RunControls;
use crate::llm::{BatchItem, BatchRequestCounts, BatchResultRow, BatchStatus, CacheTtl};
use crate::llm::{LlmPort, LlmRequest, LlmResponse};
use crate::onboard::ScanReport;
use crate::run_store::{finish_run, ExportRefusal, ModelsRecord, NewRun, RunOrigin, RunStore};

/// How the judge is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Way {
    Cli,
    Api,
    Batch,
}

pub(super) const WAYS: [Way; 3] = [Way::Cli, Way::Api, Way::Batch];

/// What every call of the scripted judge costs.
pub(super) const CALL_USD: f64 = 0.25;

type ReplyFn = dyn Fn(usize, &[(usize, String)]) -> String + Send + Sync;

/// A scripted judge. `reply` gets how many calls came before and the numbered names of this one;
/// `check` the same for the calls that check a proposed rule against its text.
pub(super) struct Judge {
    reply: Box<ReplyFn>,
    check: Box<ReplyFn>,
    /// The names of each call it answered, in the order answered.
    asked: Mutex<Vec<Vec<String>>>,
    /// The same for the checks, and the prompt of each.
    checked: Mutex<Vec<(Vec<String>, String)>>,
    batches: Mutex<BTreeMap<String, Vec<BatchItem>>>,
    submits: AtomicUsize,
    /// A submitted batch never ends (the process is killed while it waits).
    hang_from: Option<usize>,
    polls_of_hung: AtomicUsize,
}

impl Judge {
    /// Finds that every proposed rule covers its item.
    pub(super) fn new(
        reply: impl Fn(usize, &[(usize, String)]) -> String + Send + Sync + 'static,
    ) -> Self {
        Self {
            reply: Box::new(reply),
            check: Box::new(|_, items| every(items, "covered")),
            asked: Mutex::new(Vec::new()),
            checked: Mutex::new(Vec::new()),
            batches: Mutex::new(BTreeMap::new()),
            submits: AtomicUsize::new(0),
            hang_from: None,
            polls_of_hung: AtomicUsize::new(0),
        }
    }

    /// How many batches were submitted.
    pub(super) fn submitted(&self) -> usize {
        self.submits.load(Ordering::SeqCst)
    }

    /// The provider still has the batches `earlier` was sent.
    pub(super) fn takes_over(&self, earlier: &Self) {
        *self.batches.lock().unwrap() = earlier.batches.lock().unwrap().clone();
    }

    /// Answers every item "no fit".
    fn sound() -> Self {
        Self::new(|_, items| whole(items))
    }

    pub(super) fn checking(
        mut self,
        check: impl Fn(usize, &[(usize, String)]) -> String + Send + Sync + 'static,
    ) -> Self {
        self.check = Box::new(check);
        self
    }

    pub(super) fn hanging_from(mut self, batch: usize) -> Self {
        self.hang_from = Some(batch);
        self
    }

    pub(super) fn asked(&self) -> Vec<Vec<String>> {
        self.asked.lock().unwrap().clone()
    }

    pub(super) fn checked(&self) -> Vec<Vec<String>> {
        let checked = self.checked.lock().unwrap();
        checked.iter().map(|(names, _)| names.clone()).collect()
    }

    /// The prompts of the checks.
    pub(super) fn check_prompts(&self) -> Vec<String> {
        let checked = self.checked.lock().unwrap();
        checked.iter().map(|(_, prompt)| prompt.clone()).collect()
    }

    fn answer(&self, system: Option<&str>, prompt: &str, model: &str) -> LlmResponse {
        let system = system.expect("a system prompt");
        let items = names_in(prompt);
        let names: Vec<String> = items.iter().map(|(_, name)| name.clone()).collect();
        let text = if system.starts_with(&judge::check_system_prompt()) {
            let before = {
                let mut checked = self.checked.lock().unwrap();
                checked.push((names, prompt.to_string()));
                checked.len() - 1
            };
            (self.check)(before, &items)
        } else {
            assert!(
                system.starts_with(&judge::system_prompt()),
                "only the judge is asked"
            );
            let before = {
                let mut asked = self.asked.lock().unwrap();
                asked.push(names);
                asked.len() - 1
            };
            (self.reply)(before, &items)
        };
        LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            // A list that never ends was cut off at the output limit, and the provider says so.
            truncated: text.starts_with("{\"items\"") && !text.ends_with('}'),
            text,
            model: model.to_string(),
            backend: "stub".to_string(),
            cost_usd: Some(CALL_USD),
            input_tokens: Some(100),
            output_tokens: Some(10),
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            or_cache_discount: None,
        }
    }
}

/// The numbered names a judge prompt asks about.
fn names_in(prompt: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut number = None;
    for line in prompt.lines() {
        if let Some(n) = line.strip_prefix("Item ").and_then(|n| n.parse().ok()) {
            number = Some(n);
        } else if let (Some(n), Some(name)) = (number, line.strip_prefix("Name: ")) {
            out.push((n, name.to_string()));
            number = None;
        }
    }
    out
}

pub(super) fn no_fit(n: usize) -> String {
    format!(r#"{{"n": {n}, "rule": null, "reason": "no listed rule is about this"}}"#)
}

/// Every item of a check with one verdict.
pub(super) fn every(items: &[(usize, String)], verdict: &str) -> String {
    list(
        &items
            .iter()
            .map(|(n, _)| verdict_of(*n, verdict, ""))
            .collect::<Vec<_>>(),
    )
}

/// One item of a check.
pub(super) fn verdict_of(n: usize, verdict: &str, words: &str) -> String {
    format!(
        r#"{{"n": {n}, "verdict": "{verdict}", "words": "{words}", "reason": "the text says so"}}"#
    )
}

/// An item that proposes `rule`.
pub(super) fn names_rule(n: usize, rule: &str) -> String {
    format!(r#"{{"n": {n}, "rule": "{rule}", "reason": "the title is about this"}}"#)
}

/// An item with a stray quote in its reason: not JSON.
pub(super) fn damaged(n: usize) -> String {
    format!(r#"{{"n": {n}, "rule": null, "reason": "it holds a 5" gap"}}"#)
}

pub(super) fn list(items: &[String]) -> String {
    format!("{{\"items\": [{}]}}", items.join(", "))
}

fn whole(items: &[(usize, String)]) -> String {
    list(&items.iter().map(|(n, _)| no_fit(*n)).collect::<Vec<_>>())
}

/// Every item answered but the one named `bad`, which is damaged.
fn all_but(items: &[(usize, String)], bad: &str) -> String {
    list(
        &items
            .iter()
            .map(
                |(n, name)| {
                    if name == bad {
                        damaged(*n)
                    } else {
                        no_fit(*n)
                    }
                },
            )
            .collect::<Vec<_>>(),
    )
}

#[async_trait]
impl LlmPort for Judge {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        Ok(self.answer(req.system.as_deref(), &req.prompt, &req.model))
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

#[async_trait]
impl BatchApi for Judge {
    fn has_api_key(&self) -> bool {
        true
    }
    fn realtime(&self) -> &dyn LlmPort {
        self
    }
    async fn count_input_tokens(&self, _req: &LlmRequest, _model: &str) -> Option<u64> {
        None
    }
    async fn submit(&self, items: Vec<BatchItem>) -> anyhow::Result<String> {
        let n = self.submits.fetch_add(1, Ordering::SeqCst);
        let id = format!("msgbatch_{n}");
        self.batches.lock().unwrap().insert(id.clone(), items);
        Ok(id)
    }
    async fn poll(&self, id: &str) -> anyhow::Result<BatchStatus> {
        let n: usize = id.trim_start_matches("msgbatch_").parse().unwrap();
        let hung = self.hang_from.is_some_and(|from| n >= from);
        if hung {
            self.polls_of_hung.fetch_add(1, Ordering::SeqCst);
        }
        Ok(BatchStatus {
            processing_status: if hung { "in_progress" } else { "ended" }.to_string(),
            request_counts: BatchRequestCounts {
                processing: u32::from(hung),
                ..BatchRequestCounts::default()
            },
        })
    }
    async fn fetch(&self, id: &str, _ttl: CacheTtl) -> anyhow::Result<Vec<BatchResultRow>> {
        let items = self.batches.lock().unwrap()[id].clone();
        Ok(items
            .iter()
            .map(|item| {
                let content = &item.params.messages[0].content;
                let prompt = content.as_str().map(str::to_string).unwrap_or_else(|| {
                    content
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|b| b["text"].as_str())
                        .collect()
                });
                BatchResultRow {
                    custom_id: item.custom_id.clone(),
                    response: Some(self.answer(
                        item.params.system.as_deref(),
                        &prompt,
                        &item.params.model,
                    )),
                    error: None,
                    billed: None,
                }
            })
            .collect())
    }
}

// ── A saved run ────────────────────────────────────────────────────────────────────────────

/// A saved run whose attempts each judge the same findings afresh, as an inspection's do.
pub(super) struct Run {
    way: Way,
    pub(super) id: String,
    /// Whether the stage checkpoint is in scope. An inspection has it; a recheck has only the
    /// run's journal.
    pub(super) checkpoints: bool,
    pub(super) rerun: bool,
    pub(super) names: Vec<String>,
    pub(super) library: RuleSet,
    /// What an attempt's report is given beside the rows of [`Self::names`].
    pub(super) prepare: Box<dyn Fn(&mut ScanReport) + Send + Sync>,
    _state: tempfile::TempDir,
    _repo: tempfile::TempDir,
    _env: [camerata_test_env::EnvGuard; 2],
}

impl Run {
    pub(super) fn new(way: Way, ids: usize) -> Self {
        let state = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        let env = [
            camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path()),
            camerata_test_env::EnvGuard::set("CAMERATA_BATCH_POLL_SECS", "1"),
        ];
        let store = RunStore::create(NewRun {
            pin: crate::run_store::engine_pin::EnginePin::for_run(None, &Default::default()),
            rules: None,
            project_key: "proj-1".to_string(),
            repos: vec![("acme/app".to_string(), repo.path().to_path_buf())],
            models: ModelsRecord {
                audit: String::new(),
                calibration: String::new(),
                fix: String::new(),
                backend: "api".to_string(),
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
            ai_scan_key: crate::scan_cache::AiScanKey {
                audit_model: String::new(),
                calibration_model: String::new(),
                prompt_schema_version: crate::ai_audit::AUDIT_PROMPT_SCHEMA_VERSION,
                directives_fingerprint: "fp".to_string(),
                terse_output: false,
                applies_to_routing: false,
            },
            args: serde_json::json!({}),
            estimate_usd: None,
            include_alternatives: false,
            origin: RunOrigin::Cli,
            restarted_from: None,
            project_id: None,
        })
        .unwrap();
        Self {
            way,
            id: store.run_id(),
            checkpoints: true,
            rerun: false,
            names: (0..ids)
                .map(|n| format!("AI-QUERY-SHAPE-{}", (b'A' + n as u8) as char))
                .collect(),
            library: standard_library(),
            prepare: Box::new(|_| {}),
            _state: state,
            _repo: repo,
            _env: env,
        }
    }

    /// The name of item `n` (from 1) in a call about all of them.
    pub(super) fn name(&self, n: usize) -> String {
        self.names[n - 1].clone()
    }

    pub(super) fn report(&self) -> ScanReport {
        let mut report = report_of(
            self.names
                .iter()
                .map(|id| row(id, &format!("src/{id}.rs"), 1, "A query problem"))
                .collect(),
        );
        (self.prepare)(&mut report);
        report
    }

    /// One attempt: the run is opened, every id is judged and the run is closed.
    pub(super) async fn attempt(&self, judge: &Arc<Judge>) -> (ScanReport, FitSummary) {
        self.attempt_with(judge, RunControls::default(), None).await
    }

    pub(super) async fn attempt_with(
        &self,
        judge: &Arc<Judge>,
        controls: RunControls,
        job: Option<(&crate::jobs::JobStore, &str)>,
    ) -> (ScanReport, FitSummary) {
        self.attempt_on(self.report(), judge, controls, job).await
    }

    /// One attempt that is killed while a batch of `judge` that never ends is waited for.
    pub(super) async fn killed_in_batch(&self, judge: &Arc<Judge>) {
        let killed = async {
            while judge.polls_of_hung.load(Ordering::SeqCst) < 3 {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
        };
        tokio::select! {
            _ = self.attempt(judge) => panic!("the batch never ends"),
            () = killed => {}
        }
    }

    /// One attempt over `report`, as a recheck goes on with the report a run left.
    pub(super) async fn attempt_on(
        &self,
        mut report: ScanReport,
        judge: &Arc<Judge>,
        mut controls: RunControls,
        job: Option<(&crate::jobs::JobStore, &str)>,
    ) -> (ScanReport, FitSummary) {
        let store = if self.rerun {
            RunStore::open_store_only(&self.id)
        } else {
            RunStore::open(&self.id)
        }
        .unwrap();
        controls.stored_spend_usd = store.stored_usd();
        let seam = BatchSeam::new(judge.clone() as Arc<dyn BatchApi>);
        let port: &dyn LlmPort = match self.way {
            Way::Cli => judge.as_ref(),
            Way::Api | Way::Batch => &seam,
        };
        let journaled = crate::run_store::journal::wrap(port, store.clone());
        let (cli, batch) = (self.way == Way::Cli, self.way == Way::Batch);
        let library = Some(&self.library);
        let judging = async {
            let llm = journaled.as_ref();
            // An inspection holds the stage back while a part is missing; a recheck does not.
            if self.checkpoints {
                fit_invented_rules_in_scan(
                    &mut report,
                    llm,
                    &controls,
                    library,
                    &[],
                    cli,
                    batch,
                    job,
                    None,
                )
                .await
            } else {
                fit_invented_rules(
                    &mut report,
                    llm,
                    &controls,
                    library,
                    &[],
                    cli,
                    batch,
                    job,
                    None,
                )
                .await
            }
        };
        let summary = crate::prompt_frame::with_seed(
            Some([5u8; crate::prompt_frame::NONCE_BYTES]),
            crate::checkpoint::with_run_checkpoints(
                self.checkpoints.then(|| store.checkpoint_dir()),
                crate::checkpoint::with_rerun_scope(self.rerun, judging),
            ),
        )
        .await;
        // The attempt ends as an inspection's does, which sets aside the replies of failed parts.
        finish_run(&store, &report, false, ExportRefusal::None).unwrap();
        (report, summary)
    }
}

/// The names of `report` recorded not judged.
pub(super) fn not_judged_names(report: &ScanReport) -> Vec<String> {
    report
        .ledger
        .rule_fit()
        .decisions
        .iter()
        .filter(|d| d.outcome == FitOutcome::NotJudged)
        .map(|d| d.invented_id.clone())
        .collect()
}

pub(super) fn failed_part(report: &ScanReport) -> Option<&crate::ai_audit::FailedPass> {
    report.failed_passes.iter().find(|p| is_failed_pass(p))
}

pub(super) fn spent(report: &ScanReport) -> f64 {
    report
        .actual_usage
        .as_ref()
        .map(|u| u.cost_usd)
        .unwrap_or_default()
}

// ── What a damaged reply costs ─────────────────────────────────────────────────────────────

/// One damaged item in a list of eight: the other seven keep their answers, the second call asks
/// about the damaged one alone, and the run is whole. Both calls are counted.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn only_the_damaged_item_is_asked_again() {
    for way in WAYS {
        let run = Run::new(way, 8);
        let bad = run.name(3);
        let judge = Arc::new(Judge::new(move |before, items| {
            if before == 0 {
                all_but(items, &bad)
            } else {
                whole(items)
            }
        }));
        let (report, summary) = run.attempt(&judge).await;
        assert_eq!(
            judge.asked(),
            [run.names.clone(), vec![run.name(3)]],
            "{way:?}"
        );
        assert_eq!(report.ledger.rule_fit().tally(), (0, 8, 0), "{way:?}");
        assert!(failed_part(&report).is_none(), "{way:?}");
        assert!(report.incomplete_reasons().is_empty(), "{way:?}");
        assert_eq!((summary.calls, summary.not_judged_ids), (2, 0), "{way:?}");
        assert_eq!(report.ledger.rule_fit().calls, 2, "{way:?}");
        assert!(
            (spent(&report) - 2.0 * CALL_USD).abs() < 1e-9,
            "{way:?}: both calls are counted, not {}",
            spent(&report)
        );
    }
}

/// A reply cut off at the end, twice: what closed is kept from both, only the items it never
/// reached are asked again, and after that one time the last is not judged, by name.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn a_cut_off_reply_keeps_what_closed_and_is_continued_once() {
    for way in WAYS {
        let run = Run::new(way, 6);
        let judge = Arc::new(Judge::new(|_, items| {
            let text = whole(items);
            // Cut inside the last two items of a long list, inside the last of a short one.
            let last = items[items.len() - if items.len() > 2 { 2 } else { 1 }].0;
            let at = text.find(&format!("{{\"n\": {last},")).unwrap();
            text[..at + 20].to_string()
        }));
        let (report, summary) = run.attempt(&judge).await;
        assert_eq!(
            judge.asked(),
            [run.names.clone(), vec![run.name(5), run.name(6)]],
            "{way:?}: asked once more and no more"
        );
        assert_eq!(not_judged_names(&report), [run.name(6)], "{way:?}");
        assert_eq!((summary.no_fit_ids, summary.calls), (5, 2), "{way:?}");
        // Named, held and never passed.
        let part = failed_part(&report).expect("a failed part");
        assert_eq!(part.class, FailureClass::Content, "{way:?}");
        assert!(
            part.reason
                .starts_with("1 finder-named id(s) were not judged against the rule library")
                && part.reason.contains(&run.name(6))
                && !part.reason.contains(&run.name(1)),
            "{way:?}: {}",
            part.reason
        );
        assert_eq!(not_judged_ids(&report), [run.name(6)], "{way:?}");
        assert!(!report.incomplete_reasons().is_empty(), "{way:?}");
        let list = RuleCandidateList::of(&report);
        let status = |name: &str| {
            list.candidates
                .iter()
                .find(|c| c.invented_id == name)
                .map(|c| c.status.clone())
        };
        assert_eq!(status(&run.name(6)).as_deref(), Some(STATUS_NOT_JUDGED));
        assert_eq!(status(&run.name(1)).as_deref(), Some(STATUS_NO_FIT));
        assert!(
            report
                .ledger
                .runner_notes()
                .iter()
                .any(|n| n.contains("not judged") && n.contains(&run.name(6))),
            "{way:?}: {:?}",
            report.ledger.runner_notes()
        );
    }
}

/// A reply that answers nothing (empty, or not JSON) is asked again whole, once.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn a_reply_that_answers_nothing_is_asked_again_whole_and_once() {
    for way in WAYS {
        for nothing in ["", "I cannot sort these."] {
            let run = Run::new(way, 3);
            let judge = Arc::new(Judge::new(move |before, items| {
                if before == 0 {
                    nothing.to_string()
                } else {
                    whole(items)
                }
            }));
            let (report, _) = run.attempt(&judge).await;
            assert_eq!(judge.asked(), [run.names.clone(), run.names.clone()]);
            assert_eq!(report.ledger.rule_fit().tally(), (0, 3, 0), "{way:?}");

            let run = Run::new(way, 3);
            let judge = Arc::new(Judge::new(move |_, _| nothing.to_string()));
            let (report, _) = run.attempt(&judge).await;
            assert_eq!(judge.asked().len(), 2, "{way:?}");
            assert_eq!(not_judged_names(&report), run.names, "{way:?}");
        }
    }
}

/// An answer for an item nobody asked about is ignored and noted. Two equal answers for one item
/// count as one; two different ones are asked about again at once, in the one second call that
/// also holds the open items. When that call says no more, the item is asked about alone, and stays
/// not judged when that says no more either.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn an_unasked_answer_is_noted_and_two_different_answers_are_asked_again() {
    for way in WAYS {
        for cured in [true, false] {
            let run = Run::new(way, 4);
            let (twice, bad) = (run.name(2), run.name(4));
            let judge = Arc::new(Judge::new({
                let twice = twice.clone();
                move |before, items| {
                    if before > 0 && cured {
                        return whole(items);
                    }
                    let mut all = Vec::new();
                    for (n, name) in items {
                        all.push(if *name == bad {
                            if before == 0 {
                                damaged(*n)
                            } else {
                                no_fit(*n)
                            }
                        } else {
                            no_fit(*n)
                        });
                        if *name == twice {
                            all.push(names_rule(*n, "ARCH-UNBOUNDED-QUERY-1"));
                        }
                    }
                    if before == 0 {
                        all.push(no_fit(1));
                        all.push(no_fit(17));
                    }
                    list(&all)
                }
            }));
            let (report, _) = run.attempt(&judge).await;
            let mut asked = vec![run.names.clone(), vec![run.name(2), run.name(4)]];
            if !cured {
                asked.push(vec![run.name(2)]);
            }
            assert_eq!(judge.asked(), asked, "{way:?} {cured}");
            assert!(report.findings.iter().all(|f| fitted_rule(f).is_none()));
            assert!(
                report
                    .ledger
                    .runner_notes()
                    .iter()
                    .any(|n| n.contains("nobody asked about") && n.contains("17")),
                "{way:?}: {:?}",
                report.ledger.runner_notes()
            );
            if cured {
                assert_eq!(report.ledger.rule_fit().tally(), (0, 4, 0), "{way:?}");
                assert!(failed_part(&report).is_none(), "{way:?}");
                continue;
            }
            assert_eq!(not_judged_names(&report), [run.name(2)], "{way:?}");
            let decided = report.ledger.rule_fit().of(&twice).unwrap();
            assert!(decided.reason.contains("two answers"), "{decided:?}");
            assert!(failed_part(&report).is_some(), "{way:?}");
        }
    }
}

/// The same unlisted rule named in both calls means that no listed rule fits, and the run notes
/// the id and the rule. A resume reads both replies back and asks nothing. Three different unlisted
/// rules say nothing: that id stays not judged.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn an_unlisted_rule_named_twice_means_that_no_listed_rule_fits() {
    for way in WAYS {
        // Alone in its call, and beside others.
        for ids in [1, 3] {
            let run = Run::new(way, ids);
            let odd = run.name(1);
            let judge = Arc::new(Judge::new(move |_, items| {
                list(
                    &items
                        .iter()
                        .map(|(n, name)| {
                            if *name == odd {
                                names_rule(*n, "ACME-NOT-SHOWN-1")
                            } else {
                                no_fit(*n)
                            }
                        })
                        .collect::<Vec<_>>(),
                )
            }));
            let (report, _) = run.attempt(&judge).await;
            assert_eq!(judge.asked(), [run.names.clone(), vec![run.name(1)]]);
            let noted = |report: &ScanReport| {
                report.ledger.runner_notes().iter().any(|n| {
                    n.contains(&format!("{} (named ACME-NOT-SHOWN-1)", run.name(1)))
                        && n.contains("no listed rule fits")
                })
            };
            let settled = |report: &ScanReport| {
                assert_eq!(report.ledger.rule_fit().tally(), (0, ids, 0), "{way:?}");
                assert!(report.incomplete_reasons().is_empty(), "{way:?}");
                assert!(noted(report), "{:?}", report.ledger.runner_notes());
            };
            settled(&report);
            let silent = Arc::new(Judge::new(|_, _| panic!("nothing is left to ask")));
            let (report, summary) = run.attempt(&silent).await;
            settled(&report);
            assert_eq!(summary.calls, 0, "{way:?} {ids}");
        }

        let run = Run::new(way, 2);
        let odd = run.name(1);
        let judge = Arc::new(Judge::new(move |before, items| {
            list(
                &items
                    .iter()
                    .map(|(n, name)| {
                        if *name == odd {
                            names_rule(*n, &format!("ACME-NOT-SHOWN-{before}"))
                        } else {
                            no_fit(*n)
                        }
                    })
                    .collect::<Vec<_>>(),
            )
        }));
        let (report, _) = run.attempt(&judge).await;
        assert_eq!(judge.asked().len(), 3, "{way:?}");
        assert_eq!(not_judged_names(&report), [run.name(1)], "{way:?}");
    }
}

/// How an item is answered, but not usably.
#[derive(Debug, Clone, Copy)]
enum NoUse {
    /// Two answers that do not agree.
    Twice,
    /// An unlisted rule, another one with each call.
    Unlisted,
}

/// A reply that answers the items named in `bad` in a way of no use, and the others soundly.
fn no_use(before: usize, items: &[(usize, String)], bad: &[String], how: NoUse) -> String {
    let mut all = Vec::new();
    for (n, name) in items {
        if !bad.contains(name) {
            all.push(no_fit(*n));
            continue;
        }
        match how {
            NoUse::Twice => {
                all.push(no_fit(*n));
                all.push(names_rule(*n, "ARCH-UNBOUNDED-QUERY-1"));
            }
            NoUse::Unlisted => all.push(names_rule(*n, &format!("ACME-NOT-SHOWN-{before}"))),
        }
    }
    list(&all)
}

const NO_USE: [NoUse; 2] = [NoUse::Twice, NoUse::Unlisted];

/// Two names whose second answer was no use either are each asked about a third time, alone, and the
/// run is whole. Every call is counted, and a resume reads them all back and pays for none.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn a_name_without_a_usable_answer_is_asked_about_a_third_time_alone() {
    for way in WAYS {
        for how in NO_USE {
            let run = Run::new(way, 5);
            let bad = [run.name(2), run.name(4)];
            let judge = Arc::new(Judge::new({
                let bad = bad.clone();
                move |before, items| {
                    let bad = if before < 2 { &bad[..] } else { &[] };
                    no_use(before, items, bad, how)
                }
            }));
            let (report, summary) = run.attempt(&judge).await;
            let mut asked = judge.asked();
            asked[2..].sort();
            let [two, four] = bad.clone();
            assert_eq!(
                asked,
                [run.names.clone(), bad.to_vec(), vec![two], vec![four]],
                "{way:?} {how:?}"
            );
            assert_eq!(report.ledger.rule_fit().tally(), (0, 5, 0), "{way:?}");
            assert!(failed_part(&report).is_none(), "{way:?} {how:?}");
            assert!(report.incomplete_reasons().is_empty(), "{way:?} {how:?}");
            assert_eq!((summary.calls, summary.not_judged_ids), (4, 0), "{way:?}");
            assert!((spent(&report) - 4.0 * CALL_USD).abs() < 1e-9, "{way:?}");

            let silent = Arc::new(Judge::new(|_, _| panic!("nothing is left to ask")));
            let (report, summary) = run.attempt(&silent).await;
            assert_eq!(report.ledger.rule_fit().tally(), (0, 5, 0), "{way:?}");
            assert_eq!(summary.calls, 0, "{way:?} {how:?}");
        }
    }
}

/// A question about the same name as one before it is really asked, never answered with the reply
/// that is stored for the earlier one: here the first reply says nothing and the second names an
/// unlisted rule. A resume reads the replies as they came.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn a_question_is_not_answered_with_the_reply_to_an_earlier_one() {
    for way in WAYS {
        for third_names_a_listed_rule in [true, false] {
            let run = Run::new(way, 1);
            let judge = Arc::new(Judge::new(move |before, items| match before {
                0 => "I cannot sort these.".to_string(),
                2 if third_names_a_listed_rule => {
                    list(&[names_rule(items[0].0, "ARCH-UNBOUNDED-QUERY-1")])
                }
                _ => list(&[names_rule(items[0].0, "ACME-NOT-SHOWN-1")]),
            }));
            let (report, _) = run.attempt(&judge).await;
            assert_eq!(judge.asked().len(), 3, "{way:?}");
            let tally = if third_names_a_listed_rule {
                (1, 0, 0)
            } else {
                (0, 1, 0)
            };
            assert_eq!(report.ledger.rule_fit().tally(), tally, "{way:?}");
            let silent = Arc::new(
                Judge::new(|_, _| panic!("nothing is left to ask"))
                    .checking(|_, _| panic!("nothing is left to check")),
            );
            let (report, _) = run.attempt(&silent).await;
            assert_eq!(report.ledger.rule_fit().tally(), tally, "{way:?}");
        }
    }
}

/// The rule the third answer names is checked against its text like any other.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn a_rule_named_by_the_third_answer_is_checked_and_filed() {
    for way in WAYS {
        let run = Run::new(way, 2);
        let bad = [run.name(1)];
        let judge = Arc::new(Judge::new(move |before, items| {
            if before < 2 {
                no_use(before, items, &bad, NoUse::Twice)
            } else {
                list(&[names_rule(items[0].0, "ARCH-UNBOUNDED-QUERY-1")])
            }
        }));
        let (report, _) = run.attempt(&judge).await;
        assert_eq!(judge.checked(), [vec![run.name(1)]], "{way:?}");
        assert_eq!(report.ledger.rule_fit().tally(), (1, 1, 0), "{way:?}");
    }
}

/// After the third answer nothing more is asked, and the name is held as before. A resume may ask
/// again and ends with the same names, whatever the judge answers in between.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn a_third_answer_of_no_use_is_the_last_and_a_resume_can_still_settle_it() {
    for way in WAYS {
        for how in NO_USE {
            let run = Run::new(way, 3);
            let calls = Arc::new(AtomicUsize::new(0));
            for round in 0..3 {
                let (bad, calls) = ([run.name(2)], calls.clone());
                let judge = Arc::new(Judge::new(move |_, items| {
                    // Two rules by turns, neither listed.
                    let n = calls.fetch_add(1, Ordering::SeqCst) % 2;
                    no_use(n, items, &bad, how)
                }));
                let (report, _) = run.attempt(&judge).await;
                assert_eq!(judge.asked().len(), 3, "{way:?} {how:?} {round}");
                assert_eq!(judge.asked()[2], [run.name(2)], "{way:?} {how:?}");
                assert_eq!(not_judged_names(&report), [run.name(2)], "{way:?}");
                let part = failed_part(&report).expect("a failed part");
                assert_eq!(part.class, FailureClass::Content, "{way:?} {how:?}");
            }
            let judge = Arc::new(Judge::sound());
            let (report, _) = run.attempt(&judge).await;
            assert_eq!(judge.asked(), [vec![run.name(2)]], "{way:?} {how:?}");
            assert_eq!(report.ledger.rule_fit().tally(), (0, 3, 0), "{way:?}");
        }
    }
}

// ── The spend limit and Stop ───────────────────────────────────────────────────────────────

/// The limit is reached by the first call: the second is not sent, the answers the first gave
/// stay and the damaged item is not judged.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn the_spend_limit_holds_between_the_two_calls() {
    for way in WAYS {
        let run = Run::new(way, 4);
        let bad = run.name(2);
        let judge = Arc::new(Judge::new(move |_, items| all_but(items, &bad)));
        let controls = RunControls {
            max_cost_usd: Some(CALL_USD),
            ..RunControls::default()
        };
        let (report, _) = run.attempt_with(&judge, controls, None).await;
        assert_eq!(judge.asked().len(), 1, "{way:?}");
        assert_eq!(not_judged_names(&report), [run.name(2)], "{way:?}");
        assert_eq!(report.ledger.rule_fit().tally(), (0, 3, 1), "{way:?}");
        assert_eq!(
            failed_part(&report).map(|p| p.class),
            Some(FailureClass::SpendLimit),
            "{way:?}"
        );
    }
}

/// The limit is reached by the second call, or Stop is pressed while it is answered: the third is
/// not sent, and the resume asks that one question.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn the_spend_limit_and_stop_hold_before_the_third_call() {
    for way in WAYS {
        for how in NO_USE {
            for stop in [false, true] {
                let run = Run::new(way, 4);
                let jobs = crate::jobs::JobStore::new();
                let job = jobs.create("inspection", None);
                let judge = Arc::new({
                    let (jobs, job, bad) = (jobs.clone(), job.clone(), [run.name(2)]);
                    Judge::new(move |before, items| {
                        if stop && before == 1 {
                            jobs.request_cancel(&job);
                        }
                        no_use(before, items, &bad, how)
                    })
                });
                let controls = RunControls {
                    max_cost_usd: (!stop).then_some(2.0 * CALL_USD),
                    ..RunControls::default()
                };
                let (report, _) = run
                    .attempt_with(&judge, controls, stop.then_some((&jobs, job.as_str())))
                    .await;
                assert_eq!(judge.asked().len(), 2, "{way:?} {how:?} stop: {stop}");
                assert_eq!(not_judged_names(&report), [run.name(2)], "{way:?}");
                if !stop {
                    let class = failed_part(&report).map(|p| p.class);
                    assert_eq!(class, Some(FailureClass::SpendLimit), "{way:?} {how:?}");
                }

                let judge = Arc::new(Judge::sound());
                let (report, _) = run.attempt(&judge).await;
                assert_eq!(judge.asked(), [vec![run.name(2)]], "{way:?} {how:?}");
                assert_eq!(report.ledger.rule_fit().tally(), (0, 4, 0), "{way:?}");
            }
        }
    }
}

/// Stop pressed while the first call is answered: its answers stay, nothing more is sent, and the
/// resume asks about the damaged item alone.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn stop_holds_between_the_two_calls_and_a_resume_goes_on_from_there() {
    for way in WAYS {
        let run = Run::new(way, 4);
        let jobs = crate::jobs::JobStore::new();
        let job = jobs.create("inspection", None);
        let bad = run.name(2);
        let judge = Arc::new({
            let (jobs, job) = (jobs.clone(), job.clone());
            Judge::new(move |_, items| {
                jobs.request_cancel(&job);
                all_but(items, &bad)
            })
        });
        let (report, _) = run
            .attempt_with(&judge, RunControls::default(), Some((&jobs, &job)))
            .await;
        assert_eq!(judge.asked().len(), 1, "{way:?}");
        assert_eq!(not_judged_names(&report), [run.name(2)], "{way:?}");

        let judge = Arc::new(Judge::sound());
        let (report, _) = run.attempt(&judge).await;
        assert_eq!(judge.asked(), [vec![run.name(2)]], "{way:?}");
        assert_eq!(report.ledger.rule_fit().tally(), (0, 4, 0), "{way:?}");
    }
}

// ── A resume ───────────────────────────────────────────────────────────────────────────────

/// A run left with one item not judged after both calls: each resume asks about that item alone,
/// never again about the ones judged, and the run is whole once it has an answer. A resume whose
/// judge fails again leaves the next one just as able to ask.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn a_resume_pays_only_for_what_was_not_judged() {
    for way in WAYS {
        let run = Run::new(way, 5);
        for round in 0..2 {
            let bad = run.name(4);
            let judge = Arc::new(Judge::new(move |_, items| all_but(items, &bad)));
            let (report, _) = run.attempt(&judge).await;
            let first = if round == 0 {
                run.names.clone()
            } else {
                vec![run.name(4)]
            };
            assert_eq!(judge.asked().first(), Some(&first), "{way:?} {round}");
            assert_eq!(judge.asked().last(), Some(&vec![run.name(4)]), "{way:?}");
            assert_eq!(not_judged_names(&report), [run.name(4)], "{way:?}");
        }
        let paid_before = RunStore::open(&run.id).unwrap().stored_usd();
        let judge = Arc::new(Judge::sound());
        let (report, summary) = run.attempt(&judge).await;
        assert_eq!(judge.asked(), [vec![run.name(4)]], "{way:?}");
        assert_eq!(report.ledger.rule_fit().tally(), (0, 5, 0), "{way:?}");
        assert!(report.incomplete_reasons().is_empty(), "{way:?}");
        assert_eq!(summary.calls, 1, "{way:?}: a stored reply is not a call");
        let paid = RunStore::open(&run.id).unwrap().stored_usd() - paid_before;
        assert!((paid - CALL_USD).abs() < 1e-9, "{way:?}: {paid}");

        // Everything is judged: one more resume asks nothing.
        let judge = Arc::new(Judge::new(|_, _| panic!("nothing is left to ask")));
        let (report, summary) = run.attempt(&judge).await;
        assert_eq!(report.ledger.rule_fit().tally(), (0, 5, 0), "{way:?}");
        assert_eq!(summary.calls, 0, "{way:?}");
    }
}

/// A run whose judge answered nothing at all, twice, is asked anew by a resume. (A batch of the
/// very same requests is answered from the run's store, so the resume must not send that one.)
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn a_resume_asks_anew_when_nothing_was_answered() {
    for way in WAYS {
        for nothing in ["I cannot sort these.", r#"{"items": []}"#] {
            let run = Run::new(way, 3);
            let judge = Arc::new(Judge::new(move |_, _| nothing.to_string()));
            run.attempt(&judge).await;
            assert_eq!(judge.asked().len(), 2, "{way:?}");
            let judge = Arc::new(Judge::sound());
            let (report, _) = run.attempt(&judge).await;
            assert_eq!(judge.asked().len(), 1, "{way:?} {nothing}");
            assert_eq!(judge.asked()[0], run.names, "{way:?} {nothing}");
            assert_eq!(report.ledger.rule_fit().tally(), (0, 3, 0), "{way:?}");
        }
    }
}

/// An item left with two answers is asked again by a resume, alone.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn a_resume_asks_again_about_an_item_with_two_answers() {
    for way in WAYS {
        let run = Run::new(way, 3);
        let judge = Arc::new(Judge::new(|_, items| {
            let mut all: Vec<String> = items.iter().map(|(n, _)| no_fit(*n)).collect();
            // The item is number 2 of the first call and alone in the second.
            all.push(names_rule(items.len().min(2), "ARCH-UNBOUNDED-QUERY-1"));
            list(&all)
        }));
        run.attempt(&judge).await;
        assert_eq!(judge.asked().len(), 3, "{way:?}");
        let judge = Arc::new(Judge::sound());
        let (report, _) = run.attempt(&judge).await;
        assert_eq!(judge.asked(), [vec![run.name(2)]], "{way:?}");
        assert_eq!(report.ledger.rule_fit().tally(), (0, 3, 0), "{way:?}");
    }
}

/// The process is killed while the batch of the second call is running: the resume reads that
/// batch and submits nothing.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn a_second_call_in_flight_when_the_run_was_killed_is_read_not_sent_again() {
    let run = Run::new(Way::Batch, 4);
    let bad = run.name(2);
    let first = Arc::new(Judge::new(move |_, items| all_but(items, &bad)).hanging_from(1));
    run.killed_in_batch(&first).await;
    assert_eq!(first.submitted(), 2);

    let second = Arc::new(Judge::sound());
    second.takes_over(&first);
    let (report, _) = run.attempt(&second).await;
    assert_eq!(second.submitted(), 0, "nothing is sent again");
    assert_eq!(second.asked(), [vec![run.name(2)]], "the batch was read");
    assert_eq!(report.ledger.rule_fit().tally(), (0, 4, 0));
}

/// A recheck has the run's journal and no stage checkpoint: a damaged reply it paid for is read
/// back from there, item by item, and only the damaged item is asked about.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn a_damaged_reply_is_read_back_from_the_journal_too() {
    for way in [Way::Cli, Way::Api] {
        let mut run = Run::new(way, 4);
        run.checkpoints = false;
        let bad = run.name(2);
        let judge = Arc::new(Judge::new(move |_, items| all_but(items, &bad)));
        run.attempt(&judge).await;
        let judge = Arc::new(Judge::sound());
        let (report, summary) = run.attempt(&judge).await;
        assert_eq!(judge.asked(), [vec![run.name(2)]], "{way:?}");
        assert_eq!(report.ledger.rule_fit().tally(), (0, 4, 0), "{way:?}");
        assert_eq!(summary.calls, 1, "{way:?}");
    }
}

/// Both calls answer only the first half of what they were asked, the rest damaged or cut off at
/// the output limit: what either call paid for is read back from the journal, although the part
/// failed, and one item is asked.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn a_failed_part_keeps_what_both_calls_answered() {
    for (way, cut) in [
        (Way::Cli, false),
        (Way::Cli, true),
        (Way::Api, false),
        (Way::Api, true),
    ] {
        let mut run = Run::new(way, 5);
        run.checkpoints = false;
        let judge = Arc::new(Judge::new(move |_, items| {
            let half = items.len().div_ceil(2);
            let answered: Vec<String> = items[..half].iter().map(|(n, _)| no_fit(*n)).collect();
            if cut {
                return format!("{{\"items\": [{}, {{\"n\"", answered.join(", "));
            }
            let rest = items[half..].iter().map(|(n, _)| damaged(*n));
            list(&answered.into_iter().chain(rest).collect::<Vec<_>>())
        }));
        let (report, _) = run.attempt(&judge).await;
        // Five asked, three answered; two asked, one answered.
        assert_eq!(judge.asked().len(), 2, "{way:?} {cut}");
        assert_eq!(not_judged_names(&report), [run.name(5)], "{way:?} {cut}");
        assert!(failed_part(&report).is_some(), "{way:?} {cut}");
        let estimate = crate::run_store::estimate_resume(&run.id).unwrap();
        assert!(
            estimate.calls_to_send_again > 0,
            "{way:?} {cut}: the resume estimate knows a call is owed: {estimate:?}"
        );

        let judge = Arc::new(Judge::sound());
        let (report, _) = run.attempt(&judge).await;
        assert_eq!(judge.asked(), [vec![run.name(5)]], "{way:?} {cut}");
        assert_eq!(report.ledger.rule_fit().tally(), (0, 5, 0), "{way:?} {cut}");
    }
}

/// A rerun of the saved run asks no model: it reads both replies back and ends where the run
/// ended, the item asked twice included.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn a_rerun_reads_both_replies_and_asks_nothing() {
    for way in [Way::Cli, Way::Api] {
        for cured in [true, false] {
            let mut run = Run::new(way, 4);
            let bad = run.name(2);
            let judge = Arc::new(Judge::new(move |before, items| {
                if before == 0 || !cured {
                    all_but(items, &bad)
                } else {
                    whole(items)
                }
            }));
            let (saved, _) = run.attempt(&judge).await;
            assert_eq!(judge.asked().len(), 2);
            run.rerun = true;
            let silent = Arc::new(Judge::new(|_, _| panic!("a rerun never asks a model")));
            let (again, summary) = run.attempt(&silent).await;
            assert_eq!(
                again.ledger.rule_fit().decisions,
                saved.ledger.rule_fit().decisions,
                "{way:?} {cured}"
            );
            assert_eq!(summary.calls, 0);
        }
    }
}

/// The same for a name asked about three times: what the third answer settled stays settled, and
/// what it left open stays open.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn a_rerun_reads_the_third_reply_too() {
    for way in [Way::Cli, Way::Api] {
        for how in NO_USE {
            for cured in [true, false] {
                let mut run = Run::new(way, 4);
                let bad = [run.name(2)];
                let judge = Arc::new(Judge::new(move |before, items| {
                    let bad = if before < 2 || !cured { &bad[..] } else { &[] };
                    no_use(before, items, bad, how)
                }));
                let (saved, _) = run.attempt(&judge).await;
                assert_eq!(judge.asked().len(), 3, "{way:?} {how:?} {cured}");
                run.rerun = true;
                let silent = Arc::new(Judge::new(|_, _| panic!("a rerun never asks a model")));
                let (again, summary) = run.attempt(&silent).await;
                assert_eq!(
                    again.ledger.rule_fit().decisions,
                    saved.ledger.rule_fit().decisions,
                    "{way:?} {how:?} {cured}"
                );
                assert_eq!(summary.calls, 0);
            }
        }
    }
}

/// Answers are matched by name, not by place: with a fit in the second call the row that moves is
/// the one asked about.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn the_second_calls_answer_reaches_the_finding_it_is_about() {
    for way in WAYS {
        let run = Run::new(way, 4);
        let bad = run.name(3);
        let seen = Arc::new(AtomicBool::new(false));
        let judge = Arc::new({
            let (bad, seen) = (bad.clone(), seen.clone());
            Judge::new(move |before, items| {
                if before == 0 {
                    return all_but(items, &bad);
                }
                seen.store(true, Ordering::SeqCst);
                list(&[format!(
                    r#"{{"n": {}, "rule": "ARCH-UNBOUNDED-QUERY-1", "reason": "it has no limit"}}"#,
                    items[0].0
                )])
            })
        });
        let (report, _) = run.attempt(&judge).await;
        assert!(seen.load(Ordering::SeqCst));
        let moved: Vec<&str> = report
            .findings
            .iter()
            .filter(|f| fitted_rule(f).is_some())
            .map(|f| f.rule_id.as_str())
            .collect();
        assert_eq!(moved, [bad.as_str()], "{way:?}");
        assert_eq!(report.findings.len(), 4, "no finding is dropped");
    }
}
