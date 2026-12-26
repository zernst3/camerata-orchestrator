//! The rule fit judge (#616): a model says, for each invented id the engine could not settle,
//! whether one of a short list of library rules genuinely describes its findings.
//!
//! # Where it sits
//!
//! In an inspection, on the final rows and before the group reviewer, so a fitted row is read
//! with its library rule's group ([`fit_invented_rules`] is called at each place the scan calls
//! the group reviewer). In a recheck of a saved run (`camerata inspect --recheck-saved`), before
//! the final checks, and only when the operator passes `--judge-rule-fits`; without the flag the
//! recheck applies the engine's match and the decisions already recorded, and asks nothing.
//!
//! # What a call holds
//!
//! At most [`IDS_PER_CALL`] invented ids. For each: the id, its category, up to
//! [`super::SAMPLE_ROWS`] of its findings (headline and explanation, clipped) and at most
//! [`super::SHORTLIST_SIZE`] library rules (id, title, summary). Ten ids keep a call near eleven
//! thousand input tokens and its reply under a thousand, the size at which every numbered item
//! comes back answered; the duplicate check asks twenty at a time, of items a third the size.
//!
//! # What it never does
//!
//! It never guesses. Every item is judged by itself: an answer that names a rule the item was not
//! shown, is missing, differs from a second answer to the same item or is in another form costs
//! that item alone. It is asked about once more, by itself, with the reason and the rules it may
//! name; the other answers count. A reply that holds no object of the form asked for, or more than
//! one, is asked again whole, once. An id that still has no usable answer, or whose call was
//! stopped by the spend limit, a cost checkpoint, an outage or a cancel, is **not judged**: it
//! stays as found and is listed as a rule candidate marked not judged.
//!
//! An id a call left not judged is a failed part of the run (PO ruling on #695): one
//! [`FAILED_PASS_NAME`] entry, naming the ids,
//! joins the report's failed parts, so the run is incomplete and a client export is refused, like
//! any other failed part. A recheck with `--judge-rule-fits` asks again about exactly the ids
//! left not judged, and the entry goes when every one of them has an answer. A rerun
//! (`--rerun-deterministic`) never asks a model: it reads the replies the saved run holds and
//! leaves any id without one not judged, which is not a failed part (nothing was asked).
//!
//! The model is only ever the project setting or `--rule-fit-model` ([`resolve_rule_fit_model`]);
//! the effort is fixed for the stage ([`camerata_ui_core::scan::RULE_FIT_EFFORT`]). This stage
//! reads no environment variable. Both are recorded with each decision and on the ledger.

mod ask;
mod reply;

use ask::{Asker, Call, Left, Round, Why};

use super::{not_judged, JudgeItem, RuleFitBlock, RuleFitDecision, SHORTLIST_SIZE};
use crate::ai_audit::{stage_model, UsageMeter};
use crate::llm::{LlmPort, LlmRequest, LlmResponse};
use crate::onboard::{ScanReport, SelectedRule};
use crate::stage_telemetry::Stage;

/// The most invented ids one call asks about. See the module docs for why ten. Shared with the
/// run estimate so the two cannot drift apart.
pub const IDS_PER_CALL: usize = camerata_ui_core::scan::RULE_FIT_IDS_PER_CALL;

/// The stage checkpoint's name.
pub const CHECKPOINT_NAME: &str = "rule-fit";

/// The checkpoint of the second round, where an item is asked about alone (see [`ask`]).
const AGAIN_CHECKPOINT_NAME: &str = "rule-fit-again";

/// The name of the failed part a failed judge call leaves on the report.
pub const FAILED_PASS_NAME: &str = "rule fit";

/// Whether `pass` is the rule fit judge's failed part.
pub fn is_failed_pass(pass: &crate::ai_audit::FailedPass) -> bool {
    pass.pass == FAILED_PASS_NAME
}

/// Output tokens budgeted for each id: its number, a rule id or null, and one short reason.
const OUTPUT_TOKENS_PER_ID: u32 = 90;

const MAX_HEADLINE_CHARS: usize = 200;
const MAX_DETAIL_CHARS: usize = 400;
const MAX_SUMMARY_CHARS: usize = 240;
const MAX_REASON_CHARS: usize = 240;

/// The model the judge runs on: the pick (the `--rule-fit-model` flag or the project setting),
/// else [`camerata_api_types::project::RULE_FIT_DEFAULT_MODEL`]. Never the environment.
pub fn resolve_rule_fit_model(pick: Option<&str>) -> String {
    pick.map(str::trim).filter(|m| !m.is_empty()).map_or_else(
        || camerata_api_types::project::RULE_FIT_DEFAULT_MODEL.to_string(),
        str::to_string,
    )
}

/// The system prompt: one question for each item, and what a fit has to mean.
pub fn system_prompt() -> String {
    "You sort findings from a code audit. Each numbered item is a name the finder made up for a \
     problem it found, with up to three of the findings filed under that name and a short list of \
     rules from the audit's rule library. For each item decide whether ONE of the listed rules \
     genuinely describes these findings.\n\n\
     A rule fits only when the findings are what that rule is about: a reviewer who reads the \
     rule would expect to see exactly this kind of problem filed under it. A rule that is only \
     related, that is about the same technology or the same file, or that covers a different \
     problem in the same area is NOT a fit. Do not pick the closest rule: when no listed rule \
     fits, or when you are not sure, answer null. Null is always safe: the findings then stay \
     under their own name. A wrong rule mislabels a finding in a client's report.\n\n\
     Give one short reason, one sentence, for a rule and for null alike.\n\n\
     Answer with one JSON object and nothing else:\n\
     {\"items\": [{\"n\": 1, \"rule\": \"RULE-ID-1\", \"reason\": \"...\"}, \
     {\"n\": 2, \"rule\": null, \"reason\": \"...\"}]}\n\
     Answer every numbered item exactly once, with its number as given. `rule` is one of the \
     rule ids listed under that item, written exactly as listed, or null."
        .to_string()
}

fn clip(text: &str, max: usize) -> String {
    let one: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > max {
        one.chars().take(max.saturating_sub(3)).collect::<String>() + "..."
    } else {
        one
    }
}

fn item_text(n: usize, item: &JudgeItem) -> String {
    let category = if item.id.categories.is_empty() {
        "none".to_string()
    } else {
        item.id
            .categories
            .iter()
            .cloned()
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut out = format!(
        "Item {n}\nName: {}\nCategory: {category}\nFindings under this name: {}\n",
        item.id.id, item.id.rows
    );
    for (i, (_, path, headline, detail)) in item.id.samples.iter().enumerate() {
        out.push_str(&format!(
            "  Finding {}: {} | file: {path}\n    {}\n",
            i + 1,
            clip(headline, MAX_HEADLINE_CHARS),
            clip(detail, MAX_DETAIL_CHARS),
        ));
    }
    out.push_str("Rules:\n");
    for (rule_id, title, summary) in item.rules.iter().take(SHORTLIST_SIZE) {
        out.push_str(&format!(
            "  {rule_id}: {} | {}\n",
            clip(title, MAX_HEADLINE_CHARS),
            clip(summary, MAX_SUMMARY_CHARS)
        ));
    }
    out.push('\n');
    out
}

fn items_prompt(items: &[JudgeItem], nonce: &crate::prompt_frame::FrameNonce) -> String {
    let body: String = items
        .iter()
        .enumerate()
        .map(|(i, item)| item_text(i + 1, item))
        .collect();
    format!(
        "There are {} items below. Say for each which listed rule genuinely describes its \
         findings, or null.\n\n{}",
        items.len(),
        crate::prompt_frame::frame_untrusted(nonce, "finding names and rules", &body)
    )
}

/// Whether `req` is a rule fit judge call (its system prompt is the judge's).
pub fn is_judge_request(req: &LlmRequest) -> bool {
    req.system
        .as_deref()
        .is_some_and(|s| s.starts_with(&system_prompt()))
}

/// The requests for `items` on `model`: `(checkpoint id, the ids asked, the request)` for each
/// call, [`IDS_PER_CALL`] ids at a time in id order. Pure, so the dry run counts exactly the
/// calls the first round of the real run sends.
pub fn plan_calls(
    model: &str,
    items: &[JudgeItem],
    nonce: &crate::prompt_frame::FrameNonce,
) -> Vec<(String, Vec<JudgeItem>, LlmRequest)> {
    items
        .chunks(IDS_PER_CALL)
        .map(|chunk| {
            let prompt = items_prompt(chunk, nonce);
            call(CHECKPOINT_NAME, model, chunk, prompt, nonce)
        })
        .collect()
}

/// The call that asks about `item` alone, after its first answer was refused for `why`: the
/// first call's own question, then the reason and the rules the item may name.
fn repeat_call(
    model: &str,
    item: &JudgeItem,
    why: &str,
    nonce: &crate::prompt_frame::FrameNonce,
) -> Call {
    let item = std::slice::from_ref(item);
    let allowed: Vec<&str> = item[0]
        .rules
        .iter()
        .take(SHORTLIST_SIZE)
        .map(|(rule_id, _, _)| rule_id.as_str())
        .collect();
    let mut prompt = items_prompt(item, nonce);
    prompt.push_str(&format!(
        "\n\nAn earlier answer for this item was refused: {why}. `rule` can only be one of these \
         ids, written exactly like this, or null: {}. Answer again with one JSON object that holds \
         item 1 once, and nothing after it.\n",
        allowed.join(", ")
    ));
    call(AGAIN_CHECKPOINT_NAME, model, item, prompt, nonce)
}

/// The call that asks `prompt` about `items`, named after `round`.
fn call(
    round: &str,
    model: &str,
    items: &[JudgeItem],
    prompt: String,
    nonce: &crate::prompt_frame::FrameNonce,
) -> Call {
    let effort =
        crate::ai_audit::run_stage_effort(camerata_api_types::limits::InspectionStage::RuleFit);
    let id = crate::checkpoint::batch_key(
        round,
        // The model is part of the id: a resume on another model asks again, so a stored
        // decision never names a model that did not give it.
        std::iter::once(model).chain(items.iter().map(|i| i.id.id.as_str())),
    );
    let request = crate::ai_audit::with_stage_effort(
        LlmRequest::new(prompt)
            .with_system(crate::prompt_frame::with_untrusted_clause(
                system_prompt(),
                nonce,
            ))
            .with_max_tokens(crate::ai_audit::staged_max_tokens(
                items.len(),
                OUTPUT_TOKENS_PER_ID,
                effort,
            ))
            .with_temperature(crate::ai_audit::AUDIT_TEMPERATURE)
            .with_model(stage_model(Some(model))),
        Stage::RuleFit,
    );
    (id, items.to_vec(), request)
}

/// What one run of the two steps came to, for the operator's lines.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FitSummary {
    /// Invented ids in the report.
    pub invented_ids: usize,
    /// Ids fitted to a library rule, and the rows that moved with them.
    pub fitted_ids: usize,
    pub fitted_rows: usize,
    /// Ids with no fit (rule candidates) and ids not judged (rule candidates, marked).
    pub no_fit_ids: usize,
    pub not_judged_ids: usize,
    /// Judge calls this run sent (a stored reply read back is not a call).
    pub calls: u64,
    /// The judge's model, when it was asked.
    pub model: Option<String>,
}

impl FitSummary {
    /// The summary of what `report` now records.
    pub fn of(report: &ScanReport, calls: u64, model: Option<String>) -> Self {
        let (fitted_ids, no_fit_ids, not_judged_ids) = report.ledger.rule_fit().tally();
        Self {
            invented_ids: super::invented_ids(&report.findings).len(),
            fitted_ids,
            fitted_rows: report
                .findings
                .iter()
                .filter(|f| super::fitted_rule(f).is_some())
                .count(),
            no_fit_ids,
            not_judged_ids,
            calls,
            model,
        }
    }

    /// The operator's one line.
    pub fn line(&self) -> String {
        format!(
            "rule fit: {} finder-named id(s): {} fitted to a library rule ({} finding(s) moved), \
             {} with no fit, {} not judged; {} judge call(s){}",
            self.invented_ids,
            self.fitted_ids,
            self.fitted_rows,
            self.no_fit_ids,
            self.not_judged_ids,
            self.calls,
            self.model
                .as_deref()
                .map(|m| format!(" on {m}"))
                .unwrap_or_default()
        )
    }
}

/// Both steps over `report`: the engine's match, then the judge for what is left. Records every
/// decision on the ledger, writes the fits on the rows and rebuilds the tree when a row moved.
/// See the module docs for what a failure does (the ids stay not judged, one run note, and a
/// failed part that holds the run until a recheck has asked again). An outage that trips during
/// the judge is the run's stop and is folded into the report and ledger, like the group
/// reviewer's. A scan calls this through [`fit_invented_rules_in_scan`]; a recheck of a saved run
/// calls it directly.
///
/// The model and the spend limit come from `controls`; usage is metered under its own stage
/// ([`Stage::RuleFit`]) on a meter that continues the scan's, and what it spent is folded back
/// into the report's usage and stage telemetry.
#[allow(clippy::too_many_arguments)]
pub async fn fit_invented_rules(
    report: &mut ScanReport,
    llm: &dyn LlmPort,
    controls: &crate::cost_cap::RunControls,
    corpus: Option<&camerata_rules::RuleSet>,
    selected: &[SelectedRule],
    cli_backend: bool,
    batch: bool,
    job: Option<(&crate::jobs::JobStore, &str)>,
    feedback: Option<(&crate::transcript::TranscriptStore, &str)>,
) -> FitSummary {
    let mut block = report.ledger.rule_fit().clone();
    let items = super::settle_by_engine(
        &report.findings,
        &mut block,
        corpus,
        selected,
        Some(&report.ledger),
    );
    if items.is_empty() {
        // Nothing is left to ask: a failed part an earlier attempt left is settled.
        if corpus.is_some() {
            report.failed_passes.retain(|f| !is_failed_pass(f));
        }
        super::finish(report, block);
        return FitSummary::of(report, 0, None);
    }
    let model = controls.rule_fit_model_for();
    let effort =
        crate::ai_audit::run_stage_effort(camerata_api_types::limits::InspectionStage::RuleFit)
            .to_string();
    let prior = report.actual_usage.clone().unwrap_or_default();
    let meter = UsageMeter::continuing(controls.clone(), &prior);
    if let Some((jobs, id)) = job {
        meter.follow_job(jobs, id);
    }
    if let Some(stop) = report
        .ledger
        .cost_cap()
        .and_then(|c| c.checkpoint.as_ref())
        .filter(|c| c.stopped)
    {
        meter.seed_checkpoint_stop(stop);
    }
    let calls_before = meter.snapshot().calls;

    let JudgeRun {
        decisions,
        note,
        replayed,
        failure,
    } = run_judge(
        report,
        llm,
        &meter,
        &model,
        &items,
        cli_backend,
        batch,
        job,
        feedback,
    )
    .await;
    for decision in decisions {
        block.set(decision);
    }
    // A failed call is a failed part of the run until a later run has an answer for every id it
    // left: this run's result replaces the entry an earlier attempt left.
    report.failed_passes.retain(|f| !is_failed_pass(f));
    if let Some(failure) = failure {
        report.failed_passes.push(crate::ai_audit::FailedPass {
            repo: report.repos.join(", "),
            pass: FAILED_PASS_NAME.to_string(),
            reason: format!(
                "{} finder-named id(s) were not judged against the rule library ({}): {}",
                failure.ids.len(),
                names_of(&failure.ids),
                failure.reason
            ),
            files_not_reviewed: 0,
            class: failure.class,
            files: Vec::new(),
            attempts: failure.attempts,
            scope_note: false,
        });
    }
    // A stored reply read back is not a call.
    let calls = meter
        .snapshot()
        .calls
        .saturating_sub(calls_before)
        .saturating_sub(replayed);
    block.calls += calls;
    block.model.clone_from(&model);
    block.effort = effort;

    // What the stage spent joins the scan's usage, run notes and stage telemetry.
    if meter.snapshot().calls > 0 {
        report.actual_usage = Some(meter.snapshot());
    }
    report.ledger.record_runner_notes(meter.notes());
    if let Some(mut cap) = meter.cost_cap_record() {
        // Only the spend joins the record: the ids the limit left unjudged are this stage's own
        // failed part above, so the shared runner's not-run record is not added a second time.
        cap.not_run_passes.clear();
        cap.not_run_stages.clear();
        cap.repos_not_finished.clear();
        cap.checkpoint = None;
        match report.ledger.cost_cap().cloned() {
            Some(mut earlier) => {
                earlier.absorb(cap);
                report.ledger.record_cost_cap(earlier);
            }
            None => report.ledger.record_cost_cap(cap),
        }
    }
    let fresh = meter.stage_telemetry(report.code_lines);
    if !fresh.stages.is_empty() {
        let mut telemetry = report
            .ledger
            .stage_telemetry()
            .cloned()
            .unwrap_or_else(|| fresh.clone());
        for record in &fresh.stages {
            match telemetry
                .stages
                .iter_mut()
                .find(|s| s.stage == record.stage)
            {
                Some(have) => *have = record.clone(),
                None => telemetry.stages.push(record.clone()),
            }
        }
        telemetry
            .stages
            .sort_by_key(|s| Stage::ALL.iter().position(|a| *a == s.stage));
        report.ledger.record_stage_telemetry(telemetry);
        // #584: this stage's models join the run's record, as the group review's do. A run saved
        // before the record existed starts a partial one, so this stage names its model and the
        // export lists the run's other stages as an older run's.
        let mut stages = report
            .ledger
            .model_stages()
            .cloned()
            .unwrap_or_else(crate::stage_models::RecordedStageModels::partial);
        stages.absorb(&fresh);
        report.ledger.record_model_stages(stages);
    }
    if let Some(note) = note {
        report.ledger.record_runner_notes(vec![note]);
    }
    // An outage that tripped during the judge stopped the RUN (#582): folded into the report and
    // ledger as the group reviewer and the duplicate check fold theirs, so nothing is exported,
    // the run exits 6 with the reason in run.json, and a resume asks the judge once more.
    if let Some(outage) = meter.outage_record() {
        report.failed_passes.extend(outage.failed_passes());
        if report.ledger.outage().is_none() {
            report.ledger.record_outage(outage);
        }
    }
    super::finish(report, block);
    FitSummary::of(report, calls, Some(model))
}

/// [`fit_invented_rules`] as a scan's run-wide stage. The judge reads finder-named ids across
/// every repo's rows, like the group reviewer: over an incomplete or stopped scan it does not
/// start and sends nothing, and a resume runs it once over the whole set (#582). The
/// ids stay not judged, which holds the run anyway.
#[allow(clippy::too_many_arguments)]
pub async fn fit_invented_rules_in_scan(
    report: &mut ScanReport,
    llm: &dyn LlmPort,
    controls: &crate::cost_cap::RunControls,
    corpus: Option<&camerata_rules::RuleSet>,
    selected: &[SelectedRule],
    cli_backend: bool,
    batch: bool,
    job: Option<(&crate::jobs::JobStore, &str)>,
    feedback: Option<(&crate::transcript::TranscriptStore, &str)>,
) -> FitSummary {
    if let Some(why) = report.cross_repo_stage_refusal() {
        report.ledger.record_runner_notes(vec![format!(
            "rule fit judge: not started, because this inspection is not complete ({why}); a \
             resume runs it once every repository has finished"
        )]);
        return FitSummary::of(report, 0, None);
    }
    // Boxed: the judge's future is large, and a caller's poll frame would hold a copy of it.
    Box::pin(fit_invented_rules(
        report,
        llm,
        controls,
        corpus,
        selected,
        cli_backend,
        batch,
        job,
        feedback,
    ))
    .await
}

/// What a judge run left undone: the ids a failed call left not judged.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct JudgeFailure {
    /// The ids left not judged by a call that failed or was stopped, in the order asked.
    pub ids: Vec<String>,
    pub class: crate::ai_audit::FailureClass,
    /// Why, in plain words: the one reason, or the first id's when they differ (each id's own
    /// reason is on its decision).
    pub reason: String,
    pub attempts: Vec<crate::ai_audit::AttemptRecord>,
}

/// What a judge run came to.
pub(crate) struct JudgeRun {
    /// A decision for every item: the judge's, or not judged with the reason.
    pub decisions: Vec<RuleFitDecision>,
    /// The run note, when any id was left not judged.
    pub note: Option<String>,
    /// How many calls were answered from the saved run's stored replies.
    pub replayed: u64,
    /// Set when a call failed or was stopped. An id that was never asked about is not a failure.
    pub failure: Option<JudgeFailure>,
}

/// Ask the judge about `items` on `meter`, unless the spend limit or a cost checkpoint stops the
/// stage first.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_judge(
    report: &ScanReport,
    llm: &dyn LlmPort,
    meter: &UsageMeter,
    model: &str,
    items: &[JudgeItem],
    cli_backend: bool,
    batch: bool,
    job: Option<(&crate::jobs::JobStore, &str)>,
    feedback: Option<(&crate::transcript::TranscriptStore, &str)>,
) -> JudgeRun {
    if meter.checkpoint_stopped() || meter.cap_reached() {
        let why = if meter.checkpoint_stopped() {
            "the run is paused at its cost checkpoint".to_string()
        } else {
            meter.stop_cause().to_string()
        };
        let why = format!("the rule fit judge did not run: {why}");
        return JudgeRun {
            decisions: items.iter().map(|i| not_judged(&i.id.id, &why)).collect(),
            note: Some(why.clone()),
            replayed: 0,
            failure: Some(JudgeFailure {
                ids: items.iter().map(|i| i.id.id.clone()).collect(),
                class: crate::ai_audit::FailureClass::SpendLimit,
                reason: why,
                attempts: Vec::new(),
            }),
        };
    }
    let texts: Vec<String> = items
        .iter()
        .flat_map(|i| {
            i.id.samples
                .iter()
                .flat_map(|(_, path, headline, detail)| {
                    [path.clone(), headline.clone(), detail.clone()]
                })
                .chain(
                    i.rules
                        .iter()
                        .flat_map(|(_, title, summary)| [title.clone(), summary.clone()]),
                )
        })
        .collect();
    let avoid: Vec<&str> = texts.iter().map(String::as_str).collect();
    let nonce = crate::prompt_frame::FrameNonce::generate_avoiding(&avoid);

    let asker = Asker {
        llm,
        meter,
        repo: report.repos.join(", "),
        model: model.to_string(),
        effort: crate::ai_audit::run_stage_effort(
            camerata_api_types::limits::InspectionStage::RuleFit,
        )
        .to_string(),
        batch,
        cli_backend,
        job,
        feedback,
    };
    let first = asker
        .ask(
            Round::First,
            plan_calls(model, items, &nonce),
            CHECKPOINT_NAME,
        )
        .await;
    let mut decisions = first.decided;
    let mut open = Open::default();
    // Why the first answer of an id could not be used, by id.
    let mut slips: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    let mut repeats: Vec<Call> = Vec::new();
    for left in first.left {
        if let Why::Slip(why) = &left.why {
            repeats.push(repeat_call(model, &left.item, why, &nonce));
            slips.insert(left.item.id.id, why.clone());
        } else {
            open.add(left, None);
        }
    }
    let again = asker
        .ask(Round::Again, repeats, AGAIN_CHECKPOINT_NAME)
        .await;
    decisions.extend(again.decided);
    for left in again.left {
        let slip = slips.get(&left.item.id.id).map(String::as_str);
        open.add(left, slip);
    }
    decisions.extend(open.ids.iter().map(|(id, why)| not_judged(id, why)));
    JudgeRun {
        decisions,
        note: open.note(),
        replayed: first.replayed + again.replayed,
        failure: open.failure(),
    }
}

/// The ids no round decided, with what the run records about them.
#[derive(Default)]
struct Open {
    /// Every id left not judged, with the reason on its decision.
    ids: Vec<(String, String)>,
    /// The ones a call that failed or was stopped left, each with its reason.
    failed: Vec<(String, String)>,
    /// The first failure's class and attempts.
    first: Option<(
        crate::ai_audit::FailureClass,
        Vec<crate::ai_audit::AttemptRecord>,
    )>,
}

impl Open {
    /// Record `left`. `slip` is why its first answer could not be used, when it was asked twice.
    fn add(&mut self, left: Left, slip: Option<&str>) {
        let id = left.item.id.id;
        let told = |why: &str| match slip {
            Some(slip) => format!("{slip}; asked again alone, {why}"),
            None => why.to_string(),
        };
        let (on_decision, on_part) = match left.why {
            Why::NotStored => {
                let why =
                    "the saved run holds no judge reply for it, and a rerun never asks a model";
                self.ids.push((id, told(why)));
                return;
            }
            Why::Failed {
                class,
                reason,
                attempts,
            } => {
                self.first.get_or_insert((class, attempts));
                let why = told(&reason);
                (format!("the judge's call had no usable answer: {why}"), why)
            }
            Why::Slip(why) => (format!("the judge's answer could not be used: {why}"), why),
            Why::NotFinished(why) => (told(why), told(why)),
        };
        self.ids.push((id.clone(), on_decision));
        self.failed.push((id, on_part));
    }

    /// The run note, when any id was left not judged.
    fn note(&self) -> Option<String> {
        let names: Vec<String> = self.ids.iter().map(|(id, _)| id.clone()).collect();
        let why = self
            .failed
            .first()
            .map(|(_, why)| format!(" ({why})"))
            .unwrap_or_default();
        (!names.is_empty()).then(|| {
            format!(
                "the rule fit judge left {} finder-named id(s) not judged{why}: {}; they stay as \
                 found and are listed as rule candidates, and a recheck with --judge-rule-fits asks \
                 again",
                names.len(),
                names_of(&names)
            )
        })
    }

    fn failure(self) -> Option<JudgeFailure> {
        let (first_id, first_why) = self.failed.first()?;
        let reason = if self.failed.iter().all(|(_, why)| why == first_why) {
            first_why.clone()
        } else {
            format!("for {first_id}, {first_why}")
        };
        let ids = self.failed.iter().map(|(id, _)| id.clone()).collect();
        let (class, attempts) = self.first.unwrap_or_default();
        Some(JudgeFailure {
            ids,
            class,
            reason,
            attempts,
        })
    }
}

/// How many names a line spells out; every one of them is on the run's rule candidate list.
const NAMES_SPELLED_OUT: usize = 10;

fn names_of(ids: &[String]) -> String {
    let mut out = ids
        .iter()
        .take(NAMES_SPELLED_OUT)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    if ids.len() > NAMES_SPELLED_OUT {
        out.push_str(&format!(" and {} more", ids.len() - NAMES_SPELLED_OUT));
    }
    out
}

/// Whether the judge can read `text`: the run's store keeps such a reply as a good one.
pub(crate) fn reads_reply(text: &str) -> bool {
    reply::read(text).is_ok()
}

/// A stand-in for the judge, for scripted models in tests (no network, no spend): when the
/// request is a judge call, a well-formed reply that answers null (no fit) for every item;
/// `None` for any other request. Deterministic, so a resumed run's stored replies match.
pub fn stand_in_reply(system: Option<&str>, prompt: &str) -> Option<String> {
    if !system?.starts_with(&system_prompt()) {
        return None;
    }
    let re = regex::Regex::new(r"(?m)^Item (\d+)$").expect("a static pattern");
    let items: Vec<serde_json::Value> = re
        .captures_iter(prompt)
        .filter_map(|c| c[1].parse::<usize>().ok())
        .map(|n| serde_json::json!({ "n": n, "rule": null, "reason": "no listed rule fits" }))
        .collect();
    Some(serde_json::json!({ "items": items }).to_string())
}

/// [`stand_in_reply`] as a whole response, for a scripted model's `complete`: `Some` when `req` is
/// a judge call (answered "no listed rule fits", at no cost), `None` for any other request. A
/// scripted model that answers only the stages it was written for puts this first, so an
/// inspection it drives is not left with a failed rule fit part.
pub fn stand_in_response(req: &LlmRequest) -> Option<LlmResponse> {
    let text = stand_in_reply(req.system.as_deref(), &req.prompt)?;
    Some(LlmResponse {
        reported_model: None,
        cli_cost_usd: None,
        elapsed_ms: None,
        text,
        model: req.model.clone(),
        backend: "stub".to_string(),
        cost_usd: Some(0.0),
        input_tokens: Some(0),
        output_tokens: Some(0),
        cache_read_input_tokens: 0,
        cache_creation_input_tokens: 0,
        or_cache_discount: None,
        truncated: false,
    })
}

/// The block's record of an older run's ids, for the dry run: how many ids the judge would be
/// asked about and how many calls that is. Reads only.
pub fn plan_line(items: usize, settled: &RuleFitBlock) -> String {
    let (fit, no_fit, _) = settled.tally();
    format!(
        "rule fit: {} finder-named id(s) already decided ({fit} fitted, {no_fit} with no fit); \
         {items} to ask the judge about, {} call(s) at {IDS_PER_CALL} ids a call",
        fit + no_fit,
        super::expected_calls(items)
    )
}
