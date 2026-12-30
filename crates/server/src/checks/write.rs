//! What saving, answering, finishing and undoing a check write.
//!
//! A check comes with up to two ordinary records: a change of the severity and the decision. They are
//! one step for the reviewer, so they are one request here. The check is written first and named
//! complete last ([`super::CheckStore::complete`]). When a part is refused or cannot be saved, what
//! was written is taken back, the check itself last, so whatever cannot be taken back is still
//! named by it: the row then says that a part is missing and offers to finish or to undo.
//!
//! An undo says on the check that it has begun, takes back the parts and stamps the check last. What
//! stops it in between leaves a row that offers to undo the rest.

// A refusal is the whole response, as in the routes of the decisions and the edits.
#![allow(clippy::result_large_err)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use axum::http::StatusCode;
use axum::response::Response;
use camerata_api_types::checks::record::{
    AnswerGiven, CheckGroup, CheckParts, CheckRecord, CutShort,
};
use camerata_api_types::checks::wire::{
    AnswerCheckReq, AnswerRecorded, CheckRecorded, NewCheckReq, UseCheckAgainReq,
};
use camerata_api_types::checks::{checked, CheckAnswer, CheckQuestion, CheckResult};
use camerata_api_types::decisions::{
    latest_on_row, Decision, DecisionState, NewDecisionReq, RulingScope, Scope, SeenMember,
};
use camerata_api_types::edits::{Edit, EditField};

use super::routes::{refusal, store_refusal};
use super::standing::{severity_of, waiting_with, written_with, RowCheck};
use super::CheckStoreError;
use crate::decisions::routes::{plan_node, refuse_raised, write_node, write_site, NodePlan};
use crate::decisions::{DecisionCtx, DecisionStoreError, Moves};
use crate::edits::routes::{draft_for, rows_of};
use crate::edits::{EditCtx, EditDraft, DEFAULT_EDITOR};
use crate::inspections::NamedEntry;
use crate::kept_review::KeptReview;
use crate::release_gate::holds::hold_set_with;
use crate::release_gate::needs_decision::is_fix_scope;
use crate::AppState;

/// One request on the checks of one project's latest inspection.
pub(super) struct Work<'a> {
    pub state: &'a AppState,
    pub id: &'a str,
    pub latest: NamedEntry,
    pub now: String,
}

/// What was written so far, so it can be taken back.
#[derive(Default)]
struct Written {
    decisions: Vec<String>,
    edits: Vec<String>,
}

/// The parts of one row, by check id.
type Parts = BTreeMap<String, CheckParts>;

fn unprocessable(code: &str, message: impl Into<String>) -> Response {
    refusal(StatusCode::UNPROCESSABLE_ENTITY, code, message)
}

fn conflict(code: &str, message: impl Into<String>) -> Response {
    refusal(StatusCode::CONFLICT, code, message)
}

fn changed() -> Response {
    conflict(
        "check_changed",
        "This check changed since the screen read it, so nothing was recorded. Look again.",
    )
}

fn someone(by: &str) -> String {
    match by.trim() {
        "" => DEFAULT_EDITOR.to_string(),
        by => by.to_string(),
    }
}

impl Work<'_> {
    fn review(&self) -> Result<Arc<KeptReview>, Response> {
        crate::kept_review::review(self.state, self.id, &self.latest.id)
            .ok_or_else(super::routes::no_inspection)
    }

    fn decision_ctx(&self) -> DecisionCtx<'_> {
        DecisionCtx {
            run_id: &self.latest.id,
            engine_version: env!("CARGO_PKG_VERSION"),
            now: &self.now,
        }
    }

    fn edit_ctx(&self) -> EditCtx<'_> {
        EditCtx {
            run_id: &self.latest.id,
            now: &self.now,
        }
    }

    // ── Saving ────────────────────────────────────────────────────────────────────────────

    /// Save the check of `req` with its severity and its Confirmed, on one row or on a group.
    pub(super) async fn save(&self, req: &NewCheckReq) -> Result<CheckRecorded, Response> {
        let question = tidy(&req.question);
        if let Some(why) = question.problem() {
            return Err(unprocessable("check_incomplete", why));
        }
        if req.until.is_some_and(|until| until.severity().is_none()) {
            return Err(unprocessable(
                "check_incomplete",
                "The severity that counts until somebody has checked has to be a severity.",
            ));
        }
        if req.decision.state != DecisionState::Confirmed {
            return Err(unprocessable(
                "check_needs_confirmed",
                "A check belongs to a Confirmed.",
            ));
        }
        let review = self.review()?;
        // One moment for the check and what belongs to it: a check cut short finds its parts by it.
        let decision = NewDecisionReq {
            decided_at: self.now.clone(),
            ..req.decision.clone()
        };
        let (keys, group, plan) = match &decision.scope {
            Scope::Site => {
                let key = decision.key.trim().to_string();
                self.may_have_a_check(&review, &key)?;
                refuse_raised(self.state, self.id, &self.latest.id, &decision)?;
                (vec![key], None, None)
            }
            Scope::Node(node) => {
                if !is_fix_scope(node) {
                    return Err(unprocessable(
                        "check_needs_a_fix",
                        "One check can cover a Fix or a rule group, or a single row.",
                    ));
                }
                // The question is the reason of the group's decision.
                let decision = NewDecisionReq {
                    reason: question.what.clone(),
                    ..decision.clone()
                };
                let plan = plan_node(self.state, self.id, &self.latest, node, &decision).await?;
                let group = CheckGroup {
                    id: String::new(),
                    node_id: node.clone(),
                };
                let covered = plan.covered();
                for key in &covered {
                    if let Some((_, row)) = rows_of(review.sealed(), review.reviewed(), key) {
                        self.is_a_problem(row)?;
                    }
                }
                (covered, Some(group), Some(plan))
            }
        };
        let until = req.until.and_then(CheckResult::severity);
        let drafts = self.severity_drafts(
            &review,
            &keys,
            until,
            camerata_api_types::checks::SEVERITY_DEPENDS,
            &decision.decided_by,
        );
        let checks: Vec<CheckRecord> = keys
            .iter()
            .map(|key| CheckRecord {
                id: String::new(),
                key: key.clone(),
                question: question.clone(),
                group: group.clone(),
                until: req.until.filter(|_| drafts.iter().any(|d| d.key == *key)),
                by: someone(&decision.decided_by),
                at: self.now.clone(),
                run_id: self.latest.id.clone(),
                parts: None,
                answers_given: Vec::new(),
                from_check: None,
                undo_begun_at: None,
                taken_back_at: None,
            })
            .collect();
        self.write(checks, drafts, |state| match &plan {
            None => self.write_row(state, decision),
            Some(plan) => self.write_group(plan),
        })
    }

    /// Write the decision on the row of a check. How severe the row was shown is compared before the
    /// check writes its own severity ([`refuse_raised`]): here that one would look like a change
    /// the reviewer has not seen.
    fn write_row(
        &self,
        state: &AppState,
        decision: NewDecisionReq,
    ) -> Result<camerata_api_types::decisions::DecisionRecorded, Response> {
        let decision = NewDecisionReq {
            seen_severity: None,
            ..decision
        };
        write_site(state, self.id, &self.latest.id, &decision)
    }

    fn write_group(
        &self,
        plan: &NodePlan,
    ) -> Result<camerata_api_types::decisions::DecisionRecorded, Response> {
        write_node(
            self.state,
            self.id,
            &self.latest.id,
            plan,
            self.decision_ctx(),
        )
    }

    /// Refuse a check on a row it would not settle: one that is not there, that is merged into
    /// another or that the export holds for more than needing a decision.
    fn may_have_a_check(&self, review: &KeptReview, key: &str) -> Result<(), Response> {
        let Some((_, row)) = rows_of(review.sealed(), review.reviewed(), key) else {
            return Err(refusal(
                StatusCode::NOT_FOUND,
                "unknown_site",
                "This site is not in the latest inspection.",
            ));
        };
        self.is_a_problem(row)?;
        if crate::report_export::overlay::merged_target(row).is_some() {
            return Err(conflict(
                "check_on_merged",
                "This row is merged into another. Write the check on that one.",
            ));
        }
        let holds = hold_set_with(review.reviewed(), review.corpus());
        let other = holds.reasons.get(key).and_then(|why| {
            why.iter()
                .map(|(reason, _)| *reason)
                .find(|reason| !reason.needs_own_decision())
        });
        match other {
            Some(reason) => Err(conflict(
                "check_on_held",
                format!(
                    "This row is held for another reason: {}. Decide that first, a check does not \
                     settle it.",
                    reason.phrase()
                ),
            )),
            None => Ok(()),
        }
    }

    /// Refuse a check on a row the client's files have no place for one on.
    fn is_a_problem(&self, row: &crate::onboard::Finding) -> Result<(), Response> {
        if crate::report_export::checks::has_a_place(row) {
            return Ok(());
        }
        Err(unprocessable(
            "check_needs_a_problem",
            "A check belongs to a problem. An advisory of a package and a convention have no place \
             for one in the client's files. Decide this one without a check.",
        ))
    }

    /// The change of the severity to `to` for each of `keys` that has another one.
    fn severity_drafts(
        &self,
        review: &KeptReview,
        keys: &[String],
        to: Option<&str>,
        reason: &str,
        by: &str,
    ) -> Vec<EditDraft> {
        let Some(to) = to else {
            return Vec::new();
        };
        keys.iter()
            .filter_map(|key| rows_of(review.sealed(), review.reviewed(), key))
            .filter(|(_, row)| !row.severity.trim().eq_ignore_ascii_case(to))
            .map(|(sealed, row)| {
                draft_for(
                    sealed,
                    row,
                    EditField::Severity,
                    to,
                    reason,
                    by,
                    &self.latest.id,
                )
            })
            .collect()
    }

    /// Write `checks`, then `drafts`, then the decision, and name the checks complete.
    fn write(
        &self,
        checks: Vec<CheckRecord>,
        drafts: Vec<EditDraft>,
        decide: impl FnOnce(
            &AppState,
        )
            -> Result<camerata_api_types::decisions::DecisionRecorded, Response>,
    ) -> Result<CheckRecorded, Response> {
        let checks = self
            .state
            .checks
            .begin(self.id, checks)
            .map_err(|e| store_refusal(&e))?;
        let ids: Vec<String> = checks.iter().map(|c| c.id.clone()).collect();
        let mut written = Written::default();
        let edits = match self.write_edits(drafts, &mut written) {
            Ok(edits) => edits,
            Err(refused) => return Err(self.take_back(&written, &ids, refused)),
        };
        let recorded = match decide(self.state) {
            Ok(recorded) => recorded,
            Err(refused) => return Err(self.take_back(&written, &ids, refused)),
        };
        written.decisions.push(recorded.decision.id.clone());
        let of_row = self.records_of(&recorded.decision);
        let parts = parts_of(&checks, &of_row, &edits);
        if let Err(e) = self.state.checks.complete(self.id, &parts) {
            return Err(self.take_back(&written, &ids, store_refusal(&e)));
        }
        Ok(CheckRecorded {
            checks: ids,
            recorded,
        })
    }

    fn write_edits(
        &self,
        drafts: Vec<EditDraft>,
        written: &mut Written,
    ) -> Result<Vec<Edit>, Response> {
        if drafts.is_empty() {
            return Ok(Vec::new());
        }
        let edits = self
            .state
            .edits
            .record_split(self.id, drafts, self.edit_ctx())
            .map_err(|e| crate::edits::routes::store_refusal(&e))?;
        written.edits.extend(edits.iter().map(|e| e.id.clone()));
        Ok(edits)
    }

    /// The record of each row `decision` was written on, by site key.
    fn records_of(&self, decision: &Decision) -> BTreeMap<String, String> {
        if !decision.is_node_record() {
            return [(decision.key.clone(), decision.id.clone())].into();
        }
        self.state
            .decisions
            .active(self.id)
            .into_iter()
            .filter(|d| d.inherited_from.as_deref() == Some(decision.id.as_str()))
            .map(|d| (d.key, d.id))
            .collect()
    }

    // ── Taking back ───────────────────────────────────────────────────────────────────────

    /// Take back `written` and then the checks `ids`, and answer `why` the save failed. When a part
    /// cannot be taken back the checks stay, so the row says that something is missing.
    fn take_back(&self, written: &Written, ids: &[String], why: Response) -> Response {
        let all = self
            .take_back_parts(written)
            .and_then(|()| self.checks_back(ids));
        match all {
            Ok(()) => why,
            Err(e) => half_written(&e),
        }
    }

    fn checks_back(&self, ids: &[String]) -> Result<(), String> {
        self.state
            .checks
            .take_back(self.id, ids, &self.now)
            .map_err(|e| e.to_string())
    }

    /// Take back the decisions, then the changes of the severity. One that is taken back already
    /// is no failure.
    fn take_back_parts(&self, written: &Written) -> Result<(), String> {
        for decision in &written.decisions {
            match self.state.decisions.revoke(self.id, decision, &self.now) {
                Ok(_) | Err(DecisionStoreError::AlreadyTakenBack(_)) => {}
                Err(e) => return Err(e.to_string()),
            }
        }
        self.state
            .edits
            .discard_all(self.id, &written.edits, &self.now)
            .map_err(|e| e.to_string())
    }

    /// The decisions of `parts`, with a group's own record in place of its rows' when all of them
    /// are among them, and their changes of the severity.
    fn written_of(&self, parts: &[CheckParts]) -> Written {
        let rows: BTreeSet<&str> = parts.iter().filter_map(|p| p.decision.as_deref()).collect();
        let active = self.state.decisions.active(self.id);
        // The groups with a row that is not among them.
        let split: BTreeSet<&str> = active
            .iter()
            .filter(|d| !rows.contains(d.id.as_str()))
            .filter_map(|d| d.inherited_from.as_deref())
            .collect();
        let mut named: BTreeSet<&str> = BTreeSet::new();
        let mut decisions: Vec<String> = Vec::new();
        for d in active.iter().filter(|d| rows.contains(d.id.as_str())) {
            let whole = d.inherited_from.as_deref().filter(|g| !split.contains(g));
            let id = whole.unwrap_or(&d.id);
            if named.insert(id) {
                decisions.push(id.to_string());
            }
        }
        Written {
            decisions,
            edits: parts.iter().filter_map(|p| p.edit.clone()).collect(),
        }
    }

    /// What was written in the moment `at` on the row `key`, for a check or an answer that was cut
    /// short.
    fn found(&self, key: &str, at: &str, state: &DecisionState) -> CheckParts {
        let decision = self
            .state
            .decisions
            .active(self.id)
            .into_iter()
            .find(|d| !d.is_node_record() && d.key == key && written_with(d, at, state))
            .map(|d| d.id);
        let edit = self
            .state
            .edits
            .active(self.id)
            .into_iter()
            .find(|e| e.key == key && e.field == EditField::Severity && e.at == at)
            .map(|e| e.id);
        CheckParts { decision, edit }
    }

    fn parts_of_check(&self, check: &CheckRecord) -> CheckParts {
        check
            .parts
            .clone()
            .unwrap_or_else(|| self.found(&check.key, &check.at, &DecisionState::Confirmed))
    }

    fn parts_of_answer(&self, check: &CheckRecord, answer: &AnswerGiven) -> CheckParts {
        answer
            .parts
            .clone()
            .unwrap_or_else(|| self.found(&check.key, &answer.at, &DecisionState::FalsePositive))
    }

    /// The checks `ids`, each as the project has it now.
    fn named(&self, ids: &[String]) -> Result<Vec<CheckRecord>, Response> {
        let all = self.state.checks.active(self.id);
        let by_id: BTreeMap<&str, &CheckRecord> = all.iter().map(|c| (c.id.as_str(), c)).collect();
        let found: Vec<CheckRecord> = ids
            .iter()
            .filter_map(|id| by_id.get(id.as_str()).map(|c| (*c).clone()))
            .collect();
        if found.is_empty() || found.len() != ids.len() {
            return Err(changed());
        }
        Ok(found)
    }

    /// Undo the checks `ids`, or with `answer` the answers that stand on them. What was cut short says
    /// itself which of the two it is.
    pub(super) fn undo(&self, ids: &[String], answer: bool) -> Result<(), Response> {
        let mut cut = self.named(ids)?.into_iter().map(|c| c.cut_short());
        if answer || cut.all(|c| c.is_some_and(CutShort::is_of_answer)) {
            self.undo_answer(ids)
        } else {
            self.undo_check(ids)
        }
    }

    /// Undo the checks `ids` with everything written with them.
    fn undo_check(&self, ids: &[String]) -> Result<(), Response> {
        let checks = self.named(ids)?;
        let review = self.review()?;
        let answered = |c: &CheckRecord| {
            c.answer().is_some_and(|a| !brought_over(c, a))
                && review
                    .reviewed()
                    .check_on(&c.key)
                    .is_some_and(|r| r.record.id == c.id && !r.is_open())
        };
        if checks.iter().any(answered) {
            return Err(conflict(
                "check_answered",
                "Somebody has answered this check. Undo the answer first.",
            ));
        }
        let parts: Vec<CheckParts> = checks.iter().map(|c| self.parts_of_check(c)).collect();
        self.begin_undo(ids, false)?;
        self.take_back_parts(&self.written_of(&parts))
            .and_then(|()| self.checks_back(ids))
            .map_err(|e| half_undone(&e))
    }

    fn begin_undo(&self, ids: &[String], of_answer: bool) -> Result<(), Response> {
        self.state
            .checks
            .begin_undo(self.id, ids, of_answer, &self.now)
            .map_err(|e| store_refusal(&e))
    }

    /// Undo the answer of the checks `ids`: they are open again. An answer that came with its check
    /// from an earlier inspection was one step with it, so both go and the old decision waits again.
    fn undo_answer(&self, ids: &[String]) -> Result<(), Response> {
        let checks = self.named(ids)?;
        if checks
            .iter()
            .any(|c| c.answer().is_some_and(|a| brought_over(c, a)))
        {
            return self.undo_check(ids);
        }
        let mut parts = Vec::with_capacity(checks.len());
        for check in &checks {
            let Some(answer) = check.answer() else {
                return Err(changed());
            };
            parts.push(self.parts_of_answer(check, answer));
        }
        self.begin_undo(ids, true)?;
        self.take_back_parts(&self.written_of(&parts))
            .and_then(|()| {
                self.state
                    .checks
                    .take_back_answer(self.id, ids, &self.now)
                    .map_err(|e| e.to_string())
            })
            .map_err(|e| half_undone(&e))
    }

    // ── The answer ────────────────────────────────────────────────────────────────────────

    /// Record what somebody found out, for the open checks `req` names.
    pub(super) fn answer(&self, req: &AnswerCheckReq) -> Result<AnswerRecorded, Response> {
        if req.said_by.trim().is_empty() {
            return Err(unprocessable("said_by_required", "Write who said it."));
        }
        let review = self.review()?;
        let checks = self.named(&req.checks)?;
        let open = |c: &CheckRecord| {
            let on = review.reviewed().check_on(&c.key);
            on.is_some_and(|r| r.record.id == c.id && r.is_open())
        };
        if !checks.iter().all(open) {
            return Err(changed());
        }
        let question = &checks[0].question;
        if checks.iter().any(|c| c.question != *question) {
            return Err(unprocessable(
                "not_one_question",
                "These checks do not have the same question.",
            ));
        }
        let Some(answer) = question.answers.get(req.answer) else {
            return Err(unprocessable(
                "unknown_answer",
                "The question has no such answer.",
            ));
        };
        let given = AnswerGiven {
            answer: answer.text.clone(),
            result: answer.result,
            said_by: req.said_by.trim().to_string(),
            note: req.note.trim().to_string(),
            by: someone(&req.by),
            at: self.now.clone(),
            run_id: self.latest.id.clone(),
            parts: None,
            undo_begun_at: None,
            taken_back_at: None,
        };
        self.state
            .checks
            .begin_answer(self.id, &req.checks, &given)
            .map_err(|e| store_refusal(&e))?;
        self.settle(&review, &checks, answer, &given)?;
        Ok(AnswerRecorded {
            checks: req.checks.clone(),
            result: given.result,
        })
    }

    /// Write what the answer `given` means for the rows of `checks`.
    fn settle(
        &self,
        review: &KeptReview,
        checks: &[CheckRecord],
        answer: &CheckAnswer,
        given: &AnswerGiven,
    ) -> Result<(), Response> {
        let ids: Vec<String> = checks.iter().map(|c| c.id.clone()).collect();
        let keys: Vec<String> = checks.iter().map(|c| c.key.clone()).collect();
        let mut written = Written::default();
        let back = |written: &Written, why: Response| {
            let all = self.take_back_parts(written).and_then(|()| {
                self.state
                    .checks
                    .take_back_answer(self.id, &ids, &self.now)
                    .map_err(|e| e.to_string())
            });
            match all {
                Ok(()) => why,
                Err(e) => half_written(&e),
            }
        };
        let drafts = self.severity_drafts(
            review,
            &keys,
            severity_of(given),
            &checked(&answer.text),
            &given.by,
        );
        let edits = match self.write_edits(drafts, &mut written) {
            Ok(edits) => edits,
            Err(refused) => return Err(back(&written, refused)),
        };
        let mut of_row = BTreeMap::new();
        if given.result == CheckResult::NoProblem {
            match self.rule_out(checks, given) {
                Ok(decision) => {
                    written.decisions.push(decision.id.clone());
                    of_row = self.records_of(&decision);
                }
                Err(refused) => return Err(back(&written, refused)),
            }
        }
        let parts = parts_of(checks, &of_row, &edits);
        self.state
            .checks
            .complete_answer(self.id, &parts)
            .map_err(|e| back(&written, store_refusal(&e)))
    }

    /// The False positive of an answer that said "no problem", for the rule it was asked about and
    /// no other. The rows of one group get one decision made on that group: nobody decided them one
    /// by one, so none of them says so.
    fn rule_out(&self, checks: &[CheckRecord], given: &AnswerGiven) -> Result<Decision, Response> {
        let decisions = self.state.decisions.active(self.id);
        let seen = |key: &str| {
            latest_on_row(&decisions, key)
                .map(|d| d.id.clone())
                .unwrap_or_default()
        };
        let first = &checks[0];
        let request = |scope: Scope, key: &str| NewDecisionReq {
            scope,
            key: key.to_string(),
            state: DecisionState::FalsePositive,
            // The question and its answer, both texts of the check the client has read.
            reason: format!("{} {}", first.question.what, given.answer),
            decided_by: given.by.clone(),
            needed_me: None,
            sample_verdict: None,
            except: Vec::new(),
            run_id: self.latest.id.clone(),
            decided_at: self.now.clone(),
            ruling_scope: Some(RulingScope::ThisRule),
            replaces: None,
            seen_members: None,
            seen_severity: None,
            seen_decision: None,
        };
        let group = match (&first.group, checks) {
            (Some(group), [_, _, ..]) => group,
            _ => {
                let req = NewDecisionReq {
                    seen_decision: Some(seen(&first.key)),
                    ..request(Scope::Site, &first.key)
                };
                return write_site(self.state, self.id, &self.latest.id, &req)
                    .map(|done| done.decision);
            }
        };
        let keys: Vec<String> = checks.iter().map(|c| c.key.clone()).collect();
        let req = NewDecisionReq {
            seen_members: Some(
                keys.iter()
                    .map(|key| SeenMember {
                        decision: seen(key),
                        ..SeenMember::undecided(key.clone(), false)
                    })
                    .collect(),
            ),
            ..request(Scope::Node(group.node_id.clone()), "")
        };
        self.state
            .decisions
            .record_node_replacing(
                self.id,
                &group.node_id,
                &keys,
                &[],
                &Moves::default(),
                &req,
                self.decision_ctx(),
            )
            .map(|done| done.node)
            .map_err(|e| crate::decisions::routes::refusal_of(self.state, self.id, &e))
    }

    // ── What was cut short ────────────────────────────────────────────────────────────────

    /// Write what is missing of the checks `ids`. Everything there and only the last step missing:
    /// that step is made. Else what is there is taken back and the whole is written again, so no
    /// row ends with parts of two tries.
    pub(super) async fn finish(&self, ids: &[String]) -> Result<Vec<String>, Response> {
        let checks = self.named(ids)?;
        let review = self.review()?;
        let on = |c: &CheckRecord| -> Option<RowCheck> {
            let row = review.reviewed().check_on(&c.key)?;
            (row.record.id == c.id).then(|| row.clone())
        };
        let first = &checks[0];
        let Some(cut) = on(first).and_then(|r| r.cut_short()) else {
            return Err(changed());
        };
        if !checks
            .iter()
            .all(|c| on(c).is_some_and(|r| r.cut_short() == Some(cut)))
        {
            return Err(changed());
        }
        match cut {
            CutShort::Check => {}
            CutShort::Answer => return self.finish_answer(&review, &checks, ids),
            // A part is gone already, so an undo is finished by undoing the rest.
            CutShort::UndoOfCheck | CutShort::UndoOfAnswer => {
                return self.undo(ids, cut.is_of_answer()).map(|()| ids.to_vec());
            }
        }
        let parts: Vec<CheckParts> = checks.iter().map(|c| self.parts_of_check(c)).collect();
        let whole = checks
            .iter()
            .zip(&parts)
            .all(|(c, p)| p.decision.is_some() && (c.until.is_none() || p.edit.is_some()));
        if whole {
            self.state
                .checks
                .complete(self.id, &by_check(&checks, parts))
                .map_err(|e| store_refusal(&e))?;
            return Ok(ids.to_vec());
        }
        self.take_back_parts(&self.written_of(&parts))
            .and_then(|()| self.checks_back(ids))
            .map_err(|e| half_written(&e))?;
        // Written again as one press on what the project has now.
        let review = self.review()?;
        let decision = match &first.group {
            None => self.site_request(&review, &first.key),
            Some(group) => {
                let keys: BTreeSet<&str> = checks.iter().map(|c| c.key.as_str()).collect();
                self.group_request(&review, &group.node_id, &keys)
            }
        };
        // Rows that asked for a severity all asked for the same one.
        let req = NewCheckReq {
            question: first.question.clone(),
            until: checks.iter().find_map(|c| c.until),
            decision: NewDecisionReq {
                decided_by: first.by.clone(),
                ..decision
            },
        };
        self.save(&req).await.map(|done| done.checks)
    }

    fn finish_answer(
        &self,
        review: &KeptReview,
        checks: &[CheckRecord],
        ids: &[String],
    ) -> Result<Vec<String>, Response> {
        let Some(answers) = checks
            .iter()
            .map(|c| c.answer().filter(|a| a.parts.is_none()).cloned())
            .collect::<Option<Vec<AnswerGiven>>>()
        else {
            return Err(changed());
        };
        let given = &answers[0];
        let found: Vec<CheckParts> = checks
            .iter()
            .zip(&answers)
            .map(|(c, a)| self.parts_of_answer(c, a))
            .collect();
        // The parts of this answer go, and it is given again as it was.
        self.take_back_parts(&self.written_of(&found))
            .and_then(|()| {
                self.state
                    .checks
                    .take_back_answer(self.id, ids, &self.now)
                    .map_err(|e| e.to_string())
            })
            .map_err(|e| half_written(&e))?;
        let again = AnswerGiven {
            at: self.now.clone(),
            ..given.clone()
        };
        self.state
            .checks
            .begin_answer(self.id, ids, &again)
            .map_err(|e| store_refusal(&e))?;
        let answer = CheckAnswer {
            text: again.answer.clone(),
            result: again.result,
        };
        // The severities as they are with the parts gone.
        let _ = review;
        let review = self.review()?;
        self.settle(&review, checks, &answer, &again)?;
        Ok(ids.to_vec())
    }

    /// The Confirmed of the row `key`, as a screen that read it now would ask for it.
    fn site_request(&self, review: &KeptReview, key: &str) -> NewDecisionReq {
        let holds = hold_set_with(review.reviewed(), review.corpus());
        let decisions = self.state.decisions.active(self.id);
        let member = member(key, &decisions, &holds.awaiting_a_ruling, &self.waiting());
        NewDecisionReq {
            scope: Scope::Site,
            key: key.to_string(),
            seen_decision: Some(member.decision),
            replaces: (!member.stale.is_empty()).then_some(member.stale),
            seen_members: None,
            ..self.confirmed()
        }
    }

    /// The Confirmed of the rows `keys` of the group `node`, the others left out.
    fn group_request(
        &self,
        review: &KeptReview,
        node: &str,
        keys: &BTreeSet<&str>,
    ) -> NewDecisionReq {
        let tree = review.reviewed().report().tree.as_ref();
        let members = tree.map(|t| t.batch_members(node)).unwrap_or_default();
        let waiting = self.waiting();
        let holds = hold_set_with(review.reviewed(), review.corpus());
        let decisions = self.state.decisions.active(self.id);
        // A row whose severity was set on this group is covered only when its severity is said.
        let rows = &review.reviewed().report().findings;
        let severities: BTreeMap<&str, &str> = rows
            .iter()
            .map(|f| (f.site_key.as_str(), f.severity.as_str()))
            .collect();
        NewDecisionReq {
            scope: Scope::Node(node.to_string()),
            except: members
                .iter()
                .filter(|m| !keys.contains(m.as_str()))
                .cloned()
                .collect(),
            seen_members: Some(
                members
                    .iter()
                    .map(|m| SeenMember {
                        severity: severities
                            .get(m.as_str())
                            .copied()
                            .unwrap_or("")
                            .to_string(),
                        ..member(m, &decisions, &holds.awaiting_a_ruling, &waiting)
                    })
                    .collect(),
            ),
            ..self.confirmed()
        }
    }

    fn confirmed(&self) -> NewDecisionReq {
        NewDecisionReq {
            scope: Scope::Site,
            key: String::new(),
            state: DecisionState::Confirmed,
            reason: String::new(),
            decided_by: String::new(),
            needed_me: None,
            sample_verdict: None,
            except: Vec::new(),
            run_id: self.latest.id.clone(),
            decided_at: String::new(),
            ruling_scope: None,
            replaces: None,
            seen_members: None,
            seen_severity: None,
            seen_decision: None,
        }
    }

    /// The stale decision that waits on each moved row.
    fn waiting(&self) -> BTreeMap<String, String> {
        crate::kept_review::moved_onto(self.state, self.id, &self.latest.id, None)
            .waiting(&self.state.decisions.list(self.id))
    }

    // ── A new inspection ──────────────────────────────────────────────────────────────────

    /// "Use it again" on a stale decision that has a check: the decision, the severity that came
    /// with it and the check, on the row the code is on now. An answer comes along with the
    /// inspection it was recorded on, unless somebody was taking it back: that is brought to its end
    /// first, and the check comes over open.
    pub(super) fn use_again(&self, req: &UseCheckAgainReq) -> Result<CheckRecorded, Response> {
        let all = self.state.checks.active(self.id);
        let mut decision = NewDecisionReq {
            decided_at: self.now.clone(),
            ..req.decision.clone()
        };
        let mut old = decision
            .replaces
            .as_deref()
            .and_then(|stale| waiting_with(&all, stale))
            .filter(|c| c.id == req.check && c.key != decision.key.trim())
            .cloned()
            .ok_or_else(changed)?;
        let review = self.review()?;
        let key = decision.key.trim().to_string();
        self.may_have_a_check(&review, &key)?;
        if old.cut_short() == Some(CutShort::UndoOfAnswer) {
            self.undo_answer(std::slice::from_ref(&old.id))?;
            old = self.named(std::slice::from_ref(&old.id))?.remove(0);
            let decisions = self.state.decisions.active(self.id);
            let confirmed = decisions
                .iter()
                .find(|d| Some(d.id.as_str()) == old.decision())
                .ok_or_else(changed)?;
            decision.state = confirmed.state.clone();
            decision.reason.clone_from(&confirmed.reason);
            decision.replaces = Some(confirmed.id.clone());
        }
        let Some((sealed, row)) = rows_of(review.sealed(), review.reviewed(), &key) else {
            return Err(changed());
        };
        // The severity that counted on the old row, by the last change of it that stands there.
        let edits = self.state.edits.active(self.id);
        let severity = edits
            .iter()
            .rev()
            .find(|e| e.key == old.key && e.field == EditField::Severity)
            .filter(|e| !row.severity.trim().eq_ignore_ascii_case(e.new.trim()));
        let drafts: Vec<EditDraft> = severity
            .map(|e| {
                draft_for(
                    sealed,
                    row,
                    EditField::Severity,
                    &e.new,
                    &e.reason,
                    &decision.decided_by,
                    &self.latest.id,
                )
            })
            .into_iter()
            .collect();
        let answered = old.answer().cloned();
        let check = CheckRecord {
            id: String::new(),
            key,
            group: None,
            until: severity.and_then(|e| CheckResult::of_severity(&e.new)),
            by: someone(&decision.decided_by),
            at: self.now.clone(),
            run_id: self.latest.id.clone(),
            parts: None,
            // Given again below, once the check itself is whole.
            answers_given: Vec::new(),
            from_check: Some(old.id.clone()),
            undo_begun_at: None,
            taken_back_at: None,
            question: old.question.clone(),
        };
        refuse_raised(self.state, self.id, &self.latest.id, &decision)?;
        let done = self.write(vec![check], drafts, |state| self.write_row(state, decision))?;
        if let Some(answer) = answered {
            // The answer's own parts are the ones just written.
            let brought = AnswerGiven {
                parts: Some(CheckParts {
                    decision: (answer.result == CheckResult::NoProblem)
                        .then(|| done.recorded.decision.id.clone()),
                    edit: None,
                }),
                ..answer
            };
            if let Err(e) = self
                .state
                .checks
                .begin_answer(self.id, &done.checks, &brought)
            {
                let undone = self.undo_check(&done.checks);
                return Err(undone.err().unwrap_or_else(|| store_refusal(&e)));
            }
        }
        Ok(done)
    }
}

/// `question` without blanks around its texts.
fn tidy(question: &CheckQuestion) -> CheckQuestion {
    CheckQuestion {
        what: question.what.trim().to_string(),
        how: question.how.trim().to_string(),
        answers: question
            .answers
            .iter()
            .map(|a| CheckAnswer {
                text: a.text.trim().to_string(),
                result: a.result,
            })
            .collect(),
    }
}

/// Whether `answer` came with `check` from an earlier inspection, and was not given on it.
fn brought_over(check: &CheckRecord, answer: &AnswerGiven) -> bool {
    check.from_check.is_some() && answer.at < check.at
}

/// The row `key` as a screen that read it now shows it.
fn member(
    key: &str,
    decisions: &[Decision],
    held: &BTreeSet<String>,
    waiting: &BTreeMap<String, String>,
) -> SeenMember {
    SeenMember {
        decision: latest_on_row(decisions, key)
            .map(|d| d.id.clone())
            .unwrap_or_default(),
        stale: waiting.get(key).cloned().unwrap_or_default(),
        ..SeenMember::undecided(key, held.contains(key))
    }
}

fn parts_of(checks: &[CheckRecord], decisions: &BTreeMap<String, String>, edits: &[Edit]) -> Parts {
    let parts = checks
        .iter()
        .map(|c| CheckParts {
            decision: decisions.get(&c.key).cloned(),
            edit: edits.iter().find(|e| e.key == c.key).map(|e| e.id.clone()),
        })
        .collect();
    by_check(checks, parts)
}

fn by_check(checks: &[CheckRecord], parts: Vec<CheckParts>) -> Parts {
    checks.iter().map(|c| c.id.clone()).zip(parts).collect()
}

/// A part was written and could not be taken back.
fn half_written(why: &str) -> Response {
    refusal(
        StatusCode::INTERNAL_SERVER_ERROR,
        "half_written",
        format!(
            "Only a part of this could be saved ({why}). The row says what is missing and offers \
             to finish it or to undo it. The export waits until then."
        ),
    )
}

/// An undo that took back a part and could not take back the rest.
fn half_undone(why: &str) -> Response {
    refusal(
        StatusCode::INTERNAL_SERVER_ERROR,
        "half_undone",
        format!(
            "Only a part of this could be undone ({why}). The row offers to undo the rest. The \
             export waits until then."
        ),
    )
}

impl From<&CheckStoreError> for StatusCode {
    fn from(e: &CheckStoreError) -> Self {
        match e {
            CheckStoreError::NotFound(_) => Self::NOT_FOUND,
            CheckStoreError::TakenBack => Self::CONFLICT,
            CheckStoreError::Persist(_) => Self::INTERNAL_SERVER_ERROR,
            CheckStoreError::Corrupt => Self::SERVICE_UNAVAILABLE,
        }
    }
}
