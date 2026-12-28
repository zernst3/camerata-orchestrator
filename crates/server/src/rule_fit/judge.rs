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
//! At most [`IDS_PER_CALL`] invented ids. The judge is asked in two steps:
//!
//! 1. **Propose** ([`system_prompt`]). For each id: the id, its category, up to
//!    [`super::SAMPLE_ROWS`] of its findings (headline and explanation, clipped) and at most
//!    [`super::SHORTLIST_SIZE`] library rules (id, title, summary), and one more in an app
//!    that is compared with its server. Ten ids keep a call near eleven
//!    thousand input tokens and its reply under a thousand, the size at which every numbered item
//!    comes back answered; the duplicate check asks twenty at a time, of items a third the size.
//! 2. **Check** ([`check_system_prompt`]). For each id with a proposed rule: every one of its
//!    findings, the first [`FULL_PLACES`] with their explanation and code, and the WHOLE text of
//!    that one rule. A title says what a rule is about; only its text says what it does not call a
//!    fault. The check answers covered, named as correct, not covered or not certain, and only
//!    covered files the id under the rule.
//!
//! The rule texts are in a call of their own because that is the cheaper way: a rule's text is
//! about 600 tokens, so the texts of all eight listed rules in the first call would add some
//! 48,000 input tokens for ten ids, and the check sends one text for each id that has a proposal,
//! with its findings and their code near fourteen thousand input tokens for ten ids. An id with no proposal costs nothing more.
//!
//! Where the finder reviewed the place of a finding with the proposed rule and answered that the
//! code follows it, the check is told so, and it files the id there only with words that are in
//! the rule's text ([`super::reply::read_check`]).
//!
//! # What it never does
//!
//! It never guesses. A reply is read item by item ([`super::reply`]): an item that is damaged,
//! cut off or left out, that names a rule it was not shown or that has two answers that do not
//! agree has no answer, and its neighbours keep theirs. Those items alone are asked about once
//! more ([`super::rounds`]). An item that names the same unlisted rule both times has said that
//! none of the listed ones fits, and the run notes the id and the rule. An item that the second
//! reply answered with another unlisted rule or with two answers is asked about a last time, alone.
//! An id that still has no
//! answer, or whose call was stopped by the spend limit, a cost checkpoint, an outage or a cancel
//! is **not judged**: it stays as found and is listed as a rule candidate marked not judged, and
//! the run names it. An answer to a number nobody asked about is ignored, and the run notes it.
//! No finding is dropped by either step.
//!
//! An id the judge left not judged is a failed part of the run (PO ruling on #695): one
//! [`FAILED_PASS_NAME`] entry joins the report's failed parts, so the run is incomplete and a client
//! export is refused, like any other failed part. A recheck with `--judge-rule-fits` asks again about exactly the ids
//! left not judged, and the entry goes when every one of them has an answer. A rerun
//! (`--rerun-deterministic`) never asks a model: it reads the replies the saved run holds and
//! leaves any id without one not judged, which is not a failed part (nothing was asked).
//!
//! The model is only ever the project setting or `--rule-fit-model` ([`resolve_rule_fit_model`]);
//! the effort is fixed for the stage ([`camerata_ui_core::scan::RULE_FIT_EFFORT`]). This stage
//! reads no environment variable. Both are recorded with each decision and on the ledger.

use super::reply::{CORRECT, COVERED, NOT_COVERED, UNSURE};
use super::rounds::{self, Asker};
use super::{not_judged, FitBy, FitOutcome, JudgeItem, ListedRule, RuleFitBlock, RuleFitDecision};
use crate::ai_audit::stage_batch::{StageCtx, StageFeedback, StageMode, StageSettings};
use crate::ai_audit::{stage_model, UsageMeter};
use crate::llm::{LlmPort, LlmRequest, LlmResponse};
use crate::onboard::{ScanReport, SelectedRule};
use crate::stage_telemetry::Stage;

/// The most invented ids one call asks about. See the module docs for why ten. Shared with the
/// run estimate so the two cannot drift apart.
pub const IDS_PER_CALL: usize = camerata_ui_core::scan::RULE_FIT_IDS_PER_CALL;

/// The stage checkpoint's name.
pub const CHECKPOINT_NAME: &str = "rule-fit";

/// The name of the failed part a failed judge call leaves on the report.
pub const FAILED_PASS_NAME: &str = "rule fit";

/// Whether `pass` is the rule fit judge's failed part.
pub fn is_failed_pass(pass: &crate::ai_audit::FailedPass) -> bool {
    pass.pass == FAILED_PASS_NAME
}

/// Output tokens budgeted for each id: its number, a rule id or null, and one short reason.
const OUTPUT_TOKENS_PER_ID: u32 = 90;

/// The same for a check: its number, the verdict, the words of the rule and one short reason.
const OUTPUT_TOKENS_PER_CHECK: u32 = 140;

/// How many findings of an id a check shows with their explanation and code. The others are shown
/// by headline and file, so the answer is about every one of them.
pub const FULL_PLACES: usize = 5;

/// How much explanation and how much code of one finding a check shows.
const MAX_CHECK_DETAIL_CHARS: usize = 1_200;
const MAX_CHECK_CODE_CHARS: usize = 1_200;

const MAX_HEADLINE_CHARS: usize = 200;
const MAX_DETAIL_CHARS: usize = 400;
const MAX_SUMMARY_CHARS: usize = 240;
const MAX_REASON_CHARS: usize = 240;

/// The most ids a run note or a failed part names one by one.
const MAX_NAMED: usize = 20;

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

/// A rule the judge named for an id, still to be checked against the rule's full text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Proposal {
    pub item: JudgeItem,
    pub rule: ListedRule,
}

/// The system prompt of a check: one question for each item, and what each answer means.
pub fn check_system_prompt() -> String {
    format!(
        "You check where the findings of a code audit are filed. Each numbered item is a name the \
         finder made up for a problem it found, the findings filed under that name and ONE rule of \
         the audit's rule library with its full text. That rule was proposed from its title alone. \
         Read its full text and say whether these findings belong under it.\n\n\
         Give one of four answers:\n\
         {COVERED}: the text describes the fault of every finding of the item.\n\
         {CORRECT}: the text names a case like this one as correct, allowed or no fault of this \
         rule.\n\
         {NOT_COVERED}: the text is about something else, or it covers only some of the \
         findings.\n\
         {UNSURE}: you cannot tell from the text and the findings.\n\n\
         Only {COVERED} files the findings under the rule. After any other answer they stay under \
         their own name and nothing is lost, so when you are not sure say so. A shared topic, \
         technology or file is not enough. Do not judge whether a finding is right or how bad it \
         is, only whether the text covers it.\n\n\
         An item can say that a reviewer read the code with this very rule and answered that the \
         code follows it. Then answer {COVERED} only when the text itself gives a clear reason \
         against that answer.\n\n\
         `words` holds the words of the rule's text that decide, copied exactly and not shortened \
         with dots, one sentence at most. `reason` is one short sentence.\n\n\
         Answer with one JSON object and nothing else:\n\
         {{\"items\": [{{\"n\": 1, \"verdict\": \"{COVERED}\", \"words\": \"...\", \
         \"reason\": \"...\"}}, {{\"n\": 2, \"verdict\": \"{NOT_COVERED}\", \"words\": \
         \"\", \"reason\": \"...\"}}]}}\n\
         Answer every numbered item exactly once, with its number as given."
    )
}

pub(super) fn clip(text: &str, max: usize) -> String {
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
    for rule in &item.rules {
        out.push_str(&format!(
            "  {}: {} | {}\n",
            rule.id,
            clip(&rule.title, MAX_HEADLINE_CHARS),
            clip(&rule.summary, MAX_SUMMARY_CHARS)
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

fn check_text(n: usize, proposal: &Proposal) -> String {
    let (id, rule) = (&proposal.item.id, &proposal.rule);
    let mut out = format!(
        "Item {n}\nName: {}\nFindings under this name: {}\n",
        id.id,
        id.places.len()
    );
    for (i, place) in id.places.iter().enumerate() {
        out.push_str(&format!(
            "  Finding {}: {} | file: {}\n",
            i + 1,
            clip(&place.headline, MAX_HEADLINE_CHARS),
            place.path
        ));
        if i < FULL_PLACES {
            out.push_str(&format!(
                "    {}\n",
                clip(&place.detail, MAX_CHECK_DETAIL_CHARS)
            ));
            if !place.code.trim().is_empty() {
                out.push_str(&format!(
                    "    Code: {}\n",
                    clip(&place.code, MAX_CHECK_CODE_CHARS)
                ));
            }
        }
    }
    out.push_str(&format!(
        "Proposed rule: {}: {}\nFull text of the rule:\n{}\n",
        rule.id,
        clip(&rule.title, MAX_HEADLINE_CHARS),
        rule.text.trim()
    ));
    if !rule.answered_clean.is_empty() {
        let findings: Vec<String> = rule.answered_clean.iter().map(usize::to_string).collect();
        out.push_str(&format!(
            "A reviewer read the code that holds finding {} with this rule and answered that the \
             code follows it.\n",
            findings.join(", ")
        ));
    }
    out.push('\n');
    out
}

fn checks_prompt(asked: &[Proposal], nonce: &crate::prompt_frame::FrameNonce) -> String {
    let body: String = asked
        .iter()
        .enumerate()
        .map(|(i, proposal)| check_text(i + 1, proposal))
        .collect();
    format!(
        "There are {} items below. Say for each whether the full text of its rule covers its \
         findings.\n\n{}",
        asked.len(),
        crate::prompt_frame::frame_untrusted(nonce, "findings and rule texts", &body)
    )
}

/// What a call that asks again adds to its prompt. `ask` tells one asking from the next, so no two
/// of them are the same request.
fn asks_again(items: usize, ask: u32) -> String {
    format!(
        "\n\nAn earlier reply held no usable answer for the {items} item(s) above, so they are \
         asked again (time {}). Answer with one JSON object, one answer for every numbered item. \
         Escape every quote inside a reason, keep each reason to one short sentence, and name only \
         a rule listed under the item, or null.\n",
        ask + 1
    )
}

/// The same for a check.
fn checks_again(items: usize, ask: u32) -> String {
    format!(
        "\n\nAn earlier reply held no usable answer for the {items} item(s) above, so they are \
         asked again (time {}). Answer with one JSON object, one answer for every numbered item. \
         Escape every quote inside `words` and `reason`, keep each to one sentence, and give one \
         of the four answers.\n",
        ask + 1
    )
}

/// Whether `req` is a call of the rule fit judge that asks which rule fits.
pub fn is_judge_request(req: &LlmRequest) -> bool {
    req.system
        .as_deref()
        .is_some_and(|s| s.starts_with(&system_prompt()))
}

/// Whether `req` is a call of the rule fit judge that checks proposed rules.
pub fn is_check_request(req: &LlmRequest) -> bool {
    req.system
        .as_deref()
        .is_some_and(|s| s.starts_with(&check_system_prompt()))
}

/// What one call asks.
#[derive(Debug, Clone)]
pub(super) enum Asked {
    /// Which listed rule fits, if any.
    Rules(Vec<JudgeItem>),
    /// Whether the proposed rule's text covers the findings.
    Checks(Vec<Proposal>),
}

impl Asked {
    /// The finder-named ids asked about, in order.
    pub(super) fn ids(&self) -> Vec<&str> {
        match self {
            Self::Rules(items) => items.iter().map(|i| i.id.id.as_str()).collect(),
            Self::Checks(checks) => checks.iter().map(|p| p.item.id.id.as_str()).collect(),
        }
    }

    /// The items at which `wanted` says true.
    pub(super) fn keep(&self, wanted: impl Fn(usize) -> bool) -> Self {
        fn at<T: Clone>(all: &[T], wanted: impl Fn(usize) -> bool) -> Vec<T> {
            all.iter()
                .enumerate()
                .filter(|(i, _)| wanted(*i))
                .map(|(_, t)| t.clone())
                .collect()
        }
        match self {
            Self::Rules(items) => Self::Rules(at(items, wanted)),
            Self::Checks(checks) => Self::Checks(at(checks, wanted)),
        }
    }

    /// The checkpoint key of a call about these. The model is part of it: a resume on another
    /// model asks again, so a stored decision never names a model that did not give it. So is the
    /// rule a check is about, and `named`, the unlisted rules the reply before named: the answer
    /// is read beside them. `question` is the number of a question about the same items as one
    /// before it whose reply is stored: that reply is no answer to this one. The rules listed for
    /// each item are part of it too: that no rule fits is said of the rules that were shown.
    pub(super) fn key(
        &self,
        model: &str,
        named: &std::collections::BTreeMap<String, String>,
        question: Option<u32>,
    ) -> String {
        self.key_of(model, named, question, true)
    }

    /// The key a run of an older build filed the same call under: without the listed rules, and
    /// without the number of the question.
    pub(super) fn older_key(
        &self,
        model: &str,
        named: &std::collections::BTreeMap<String, String>,
    ) -> String {
        self.key_of(model, named, None, false)
    }

    fn key_of(
        &self,
        model: &str,
        named: &std::collections::BTreeMap<String, String>,
        question: Option<u32>,
        with_lists: bool,
    ) -> String {
        let mut parts = vec![model.to_string()];
        let round = match self {
            Self::Rules(items) => {
                parts.extend(items.iter().map(|i| i.id.id.clone()));
                if with_lists {
                    parts.extend(items.iter().map(|i| {
                        let rules: Vec<&str> = i.rules.iter().map(|r| r.id.as_str()).collect();
                        format!("listed {}", rules.join(" "))
                    }));
                }
                "rule-fit"
            }
            Self::Checks(checks) => {
                parts.extend(
                    checks
                        .iter()
                        .flat_map(|p| [p.item.id.id.clone(), p.rule.id.clone()]),
                );
                "rule-fit-check"
            }
        };
        parts.extend(named.iter().map(|(id, rule)| format!("{id} named {rule}")));
        parts.extend(question.map(|n| format!("question {n}")));
        crate::checkpoint::batch_key(round, parts.iter().map(String::as_str))
    }

    /// The output limit of a first call about these.
    pub(super) fn planned_max_tokens(&self) -> u32 {
        let (n, each) = match self {
            Self::Rules(items) => (items.len(), OUTPUT_TOKENS_PER_ID),
            Self::Checks(checks) => (checks.len(), OUTPUT_TOKENS_PER_CHECK),
        };
        crate::ai_audit::staged_max_tokens(
            n,
            each,
            crate::ai_audit::run_stage_effort(camerata_api_types::limits::InspectionStage::RuleFit),
        )
    }

    /// The request that asks `model`. `ask` is how many times these were asked about before: 0
    /// for a first call. `question` is as in [`Self::key`], and in the prompt for the same reason:
    /// a request with the same words is answered with the reply stored for the earlier one.
    pub(super) fn request(
        &self,
        model: &str,
        nonce: &crate::prompt_frame::FrameNonce,
        max_tokens: u32,
        ask: u32,
        question: Option<u32>,
    ) -> LlmRequest {
        let (system, mut prompt) = match self {
            Self::Rules(items) => (system_prompt(), items_prompt(items, nonce)),
            Self::Checks(checks) => (check_system_prompt(), checks_prompt(checks, nonce)),
        };
        if ask > 0 {
            prompt.push_str(&match self {
                Self::Rules(items) => asks_again(items.len(), ask),
                Self::Checks(checks) => checks_again(checks.len(), ask),
            });
        }
        if let Some(n) = question {
            prompt.push_str(&format!(
                "This is question {n} about the same. Give exactly one answer for each item.\n"
            ));
        }
        crate::ai_audit::with_stage_effort(
            LlmRequest::new(prompt)
                .with_system(crate::prompt_frame::with_untrusted_clause(system, nonce))
                .with_max_tokens(max_tokens)
                .with_temperature(crate::ai_audit::AUDIT_TEMPERATURE)
                .with_model(stage_model(Some(model))),
            Stage::RuleFit,
        )
    }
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
        super::finish(report, block, corpus);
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
        notes,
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
                "{} finder-named id(s) were not judged against the rule library: {}. {}",
                failure.ids.len(),
                named(&failure.ids),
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
    if !notes.is_empty() {
        report.ledger.record_runner_notes(notes);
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
    super::finish(report, block, corpus);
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
    /// The ids left not judged by a call that failed, was stopped or gave no usable answer.
    pub ids: Vec<String>,
    pub class: crate::ai_audit::FailureClass,
    /// The first failure, in plain words.
    pub reason: String,
    pub attempts: Vec<crate::ai_audit::AttemptRecord>,
}

/// What a judge run came to.
pub(crate) struct JudgeRun {
    /// A decision for every item: the judge's, or not judged with the reason.
    pub decisions: Vec<RuleFitDecision>,
    /// The run notes: the ids left not judged, and answers to numbers nobody asked about.
    pub notes: Vec<String>,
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
            decisions: items
                .iter()
                .map(|i| RuleFitDecision {
                    proposed: i.proposed.clone().unwrap_or_default(),
                    ..not_judged(&i.id.id, &why)
                })
                .collect(),
            notes: vec![why.clone()],
            replayed: 0,
            failure: Some(JudgeFailure {
                ids: items.iter().map(|i| i.id.id.clone()).collect(),
                class: crate::ai_audit::FailureClass::SpendLimit,
                reason: why,
                attempts: Vec::new(),
            }),
        };
    }
    let effort =
        crate::ai_audit::run_stage_effort(camerata_api_types::limits::InspectionStage::RuleFit);
    let texts: Vec<String> = items
        .iter()
        .flat_map(|i| {
            i.id.places
                .iter()
                .flat_map(|p| {
                    [
                        p.path.clone(),
                        p.headline.clone(),
                        p.detail.clone(),
                        p.code.clone(),
                    ]
                })
                .chain(
                    i.rules
                        .iter()
                        .flat_map(|r| [r.title.clone(), r.summary.clone(), r.text.clone()]),
                )
        })
        .collect();
    let avoid: Vec<&str> = texts.iter().map(String::as_str).collect();
    let nonce = crate::prompt_frame::FrameNonce::generate_avoiding(&avoid);

    let repo = report.repos.join(", ");
    let (chosen, batch_api) =
        crate::ai_audit::stage_batch::mode_and_api(llm, batch && !cli_backend, 1);
    let checkpoint = crate::checkpoint::stage_checkpoint(CHECKPOINT_NAME);
    let ctx = StageCtx {
        repo: &repo,
        model,
        realtime: llm,
        batch: batch_api,
        meter: Some(meter),
        job,
        checkpoint: checkpoint.as_ref(),
        settings: StageSettings::default(),
        feedback: feedback.map(|(store, key)| StageFeedback {
            store,
            key,
            name: "Rule fit",
        }),
    };
    let mode = if matches!(chosen, StageMode::Batch) {
        StageMode::Batch
    } else {
        StageMode::parallel_default(cli_backend)
    };
    let asker = Asker {
        model,
        nonce: &nonce,
        llm,
    };
    let judged = rounds::ask(&asker, items, mode, &ctx).await;

    let mut decisions: Vec<RuleFitDecision> = Vec::with_capacity(items.len());
    let mut left: Vec<String> = Vec::new();
    let mut failed: Vec<String> = Vec::new();
    let mut first: Option<JudgeFailure> = None;
    for item in items {
        let id = &item.id.id;
        if let Some((rule, reason)) = judged.answers.get(id) {
            decisions.push(RuleFitDecision {
                invented_id: id.clone(),
                outcome: if rule.is_none() {
                    FitOutcome::NoFit
                } else {
                    FitOutcome::Fit
                },
                rule_id: rule.clone().unwrap_or_default(),
                proposed: String::new(),
                reason: clip(&crate::client_text::plain(reason), MAX_REASON_CHARS),
                by: FitBy::Model,
                model: model.to_string(),
                effort: effort.to_string(),
            });
            continue;
        }
        let why = judged.left.get(id);
        let reason = why.map_or("the judge gave no answer for it", |l| l.why.as_str());
        decisions.push(RuleFitDecision {
            proposed: judged.proposed.get(id).cloned().unwrap_or_default(),
            ..not_judged(id, reason)
        });
        left.push(id.clone());
        // An id nobody asked about (a rerun without a stored reply) is no failure; any other is.
        if why.is_some_and(|l| l.failed.is_none()) {
            continue;
        }
        failed.push(id.clone());
        first.get_or_insert_with(|| {
            let (class, attempts) = why.and_then(|l| l.failed.clone()).unwrap_or_default();
            JudgeFailure {
                ids: Vec::new(),
                class,
                reason: reason.to_string(),
                attempts,
            }
        });
    }
    let mut notes = Vec::new();
    if !left.is_empty() {
        notes.push(format!(
            "the rule fit judge left {} finder-named id(s) not judged: {}{}; they stay as found \
             and are listed as rule candidates, and a recheck with --judge-rule-fits asks again",
            left.len(),
            named(&left),
            first
                .as_ref()
                .map(|f| format!(" ({})", f.reason))
                .unwrap_or_default()
        ));
    }
    if !judged.unlisted.is_empty() {
        let named_rules: Vec<String> = judged
            .unlisted
            .iter()
            .map(|(id, rule)| format!("{id} (named {rule})"))
            .collect();
        notes.push(format!(
            "the rule fit judge named a rule that was not listed, twice, for {} finder-named \
             id(s): {}; each counts as no listed rule fits",
            named_rules.len(),
            named(&named_rules)
        ));
    }
    let mut unasked = judged.unasked;
    if !unasked.is_empty() {
        unasked.sort_unstable();
        unasked.dedup();
        let numbers: Vec<String> = unasked.iter().map(u64::to_string).collect();
        notes.push(format!(
            "the rule fit judge answered for item(s) nobody asked about (number {}); those \
             answers were ignored",
            named(&numbers)
        ));
    }
    JudgeRun {
        decisions,
        notes,
        replayed: judged.replayed,
        failure: first.map(|f| JudgeFailure { ids: failed, ..f }),
    }
}

/// `names` in one line: the first [`MAX_NAMED`], then how many more. Every one of them is listed
/// with the rule candidates.
fn named(names: &[String]) -> String {
    let mut out = names
        .iter()
        .take(MAX_NAMED)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    if names.len() > MAX_NAMED {
        out.push_str(&format!(" and {} more", names.len() - MAX_NAMED));
    }
    out
}

/// A stand-in for the judge, for scripted models in tests (no network, no spend): when the
/// request is a judge call, a well-formed reply that answers null (no fit) for every item, or
/// "not covered" when it checks proposed rules; `None` for any other request. Deterministic, so a resumed run's stored replies match.
pub fn stand_in_reply(system: Option<&str>, prompt: &str) -> Option<String> {
    let system = system?;
    let check = system.starts_with(&check_system_prompt());
    if !check && !system.starts_with(&system_prompt()) {
        return None;
    }
    let re = regex::Regex::new(r"(?m)^Item (\d+)$").expect("a static pattern");
    let items: Vec<serde_json::Value> = re
        .captures_iter(prompt)
        .filter_map(|c| c[1].parse::<usize>().ok())
        .map(|n| {
            if check {
                serde_json::json!({
                    "n": n, "verdict": NOT_COVERED, "words": "", "reason": "it is about another case"
                })
            } else {
                serde_json::json!({ "n": n, "rule": null, "reason": "no listed rule fits" })
            }
        })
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

/// The reply that gives every check of `prompt` one verdict (tests only).
#[cfg(test)]
pub(crate) fn every_check(prompt: &str, verdict: &str) -> String {
    let items: Vec<serde_json::Value> = prompt
        .lines()
        .filter_map(|l| l.strip_prefix("Item ")?.parse::<usize>().ok())
        .map(|n| {
            serde_json::json!({
                "n": n, "verdict": verdict, "words": "", "reason": "the text says so"
            })
        })
        .collect();
    serde_json::json!({ "items": items }).to_string()
}

/// The block's record of an older run's ids, for the dry run: how many ids the judge would be
/// asked about and how many calls that is. Reads only.
pub fn plan_line(items: usize, settled: &RuleFitBlock) -> String {
    let (fit, no_fit, _) = settled.tally();
    format!(
        "rule fit: {} finder-named id(s) already decided ({fit} fitted, {no_fit} with no fit); \
         {items} to ask the judge about, {} call(s) at {IDS_PER_CALL} ids a call{}",
        fit + no_fit,
        super::expected_calls(items),
        if items > 0 {
            ", and at most as many again to check the rules it names against their full text"
        } else {
            ""
        }
    )
}
