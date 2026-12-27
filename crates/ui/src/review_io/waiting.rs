//! Decisions of the one table that the server did not answer (#1624).
//!
//! The table sends a decision itself and shows the server's own record on the row. When there is
//! no answer the decision is not lost: the project's queue takes it over
//! ([`camerata_ui_core::decision_queue`]), and the row shows it under an id of its own until the
//! store has it. [`super::HttpReviewSource`] asks the queue at every decision, every undo and every
//! page of rows, so every way to decide is covered: the keys, the side pane, the code viewer, the
//! stacked view, a group, a merge, a row put back and a correction of the Engine Check.

use std::rc::Rc;

use camerata_api_types::decisions::{
    ApplyKeptReq, Decision, DecisionRecorded, KeptRow, NewDecisionReq, RevokeReq, RevokeResp,
};
use camerata_api_types::review_view::{QueueView, SiteRow};
use camerata_ui_core::decision_queue::{waiting_key, waiting_record, Moments};
use camerata_ui_core::tree::after_decision::{put_waiting, Waits};

use super::{HttpReviewSource, ReviewSourceError};

/// Where the decisions wait that the server did not answer.
pub trait WaitingDecisions {
    /// Whether they are decisions of this project. Another window can open another project on the
    /// same server: a decision never waits among those of another one.
    fn is_of(&self, project_id: &str) -> bool;
    /// Take over a decision. `sent`: it was sent and not answered, and then every decision waits.
    /// Not sent it takes the place of one that waits on the same row; `false` when it cannot, and
    /// nothing was taken over.
    fn keep(&self, req: &NewDecisionReq, sent: bool) -> bool;
    /// Take over the undo of a stored record that was sent and not answered; with `whole_row` of
    /// everything on its row.
    fn keep_undo(&self, decision_id: &str, whole_row: bool);
    /// Take over an apply to kept rows that was sent and not answered.
    fn keep_apply(&self, decision_id: &str, req: &ApplyKeptReq);
    /// What to say when `req` would go over a decision that waits and that the store does not have
    /// yet; `None` when nothing is in its way.
    fn in_the_way(&self, req: &NewDecisionReq) -> Option<&'static str>;
    /// Name the stored records in what `req` says its screen showed, and leave the rows out of a
    /// group decision whose own decision waits.
    fn prepare(&self, req: &mut NewDecisionReq);
    /// The server took `req` as `done`: one on the same row or group that it had refused is over.
    fn stored(&self, req: &NewDecisionReq, done: &Decision);
    /// The server answered an apply to kept rows with `done`: one it had refused is over.
    fn applied(&self, done: &Decision);
    /// The server took the records of `done` back.
    fn taken_back(&self, done: &RevokeResp);
    /// Undo on a waiting decision, by its row or its group: the rows show what they showed before
    /// it, or nothing with `whole_row`. `false` when none of that name waits.
    fn undo(&self, name: &str, whole_row: bool) -> bool;
    /// What to say of an undo on the row alone when a decision that waits as it was sent, a
    /// group's for example, writes it; `None` when none does.
    fn part_of_an_ask(&self, key: &str) -> Option<&'static str>;
    fn rows(&self) -> Waits;
    /// Whether the row is decided as far as the queue knows, waiting or stored.
    fn decided(&self, key: &str) -> bool;
    /// The record the queue stored on the row, or for the group, while it is the one in force.
    /// `None` when the row's waiting decision gave way to a newer one.
    fn stored_on(&self, key: &str) -> Option<String>;
    /// Whether the queue is being sent. When it has been, it asks the page to read again.
    fn busy(&self) -> bool;
    /// The page wants to read again while the queue is busy: it is told to as soon as the server
    /// answers a read, also while a decision still waits.
    fn read_soon(&self);
}

/// How long a write may go without an answer before the server counts as away. An export waits for
/// every write, so none may hang.
pub(super) const ANSWER_LIMIT: std::time::Duration =
    std::time::Duration::from_secs(if cfg!(test) { 5 } else { 60 });

/// The moment a decision is made, as it is sent.
pub fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// The same for `req`, with a second of its own: the server knows a decision by its moment, and
/// takes the same one made again after its undo for the one that was taken back.
fn moment_of(req: &NewDecisionReq) -> String {
    static GIVEN: std::sync::Mutex<Option<Moments>> = std::sync::Mutex::new(None);
    let now = chrono::Utc::now();
    let mut given = GIVEN.lock().unwrap_or_else(|e| e.into_inner());
    let at = given.get_or_insert_default().of(req, now.timestamp());
    let at = chrono::DateTime::from_timestamp(at, 0).unwrap_or(now);
    at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

impl HttpReviewSource {
    fn kept(&self) -> Option<&Rc<dyn WaitingDecisions>> {
        self.waiting.as_ref().filter(|w| w.is_of(&self.project_id))
    }

    pub(super) async fn decide(
        &self,
        mut req: NewDecisionReq,
    ) -> Result<DecisionRecorded, ReviewSourceError> {
        // The moment it was made says later whether the store has it already.
        if req.decided_at.is_empty() {
            req.decided_at = moment_of(&req);
        }
        let Some(waiting) = self.kept() else {
            return self.post_json("decisions", &req).await;
        };
        waiting.prepare(&mut req);
        if let Some(why) = waiting.in_the_way(&req) {
            return Err(ReviewSourceError::refused(why));
        }
        if waiting.rows().rows.contains_key(&req.key) && waiting.keep(&req, false) {
            return Ok(recorded(&req));
        }
        // The row still shows a decision that waited and that the store does not have: it gave
        // way, so the reviewer has not seen what is on the row now.
        if req
            .seen_decision
            .as_deref()
            .is_some_and(|s| waiting_key(s).is_some())
        {
            return Err(gave_way());
        }
        let answer: Result<DecisionRecorded, _> = self.post_json("decisions", &req).await;
        match answer {
            Err(e) if e.unanswered && waiting.keep(&req, true) => Ok(recorded(&req)),
            Ok(done) => {
                waiting.stored(&req, &done.decision);
                Ok(done)
            }
            refused => refused,
        }
    }

    pub(super) async fn take_back(
        &self,
        decision_id: &str,
        whole_row: bool,
    ) -> Result<RevokeResp, ReviewSourceError> {
        let mut id = decision_id.to_string();
        if let (Some(name), Some(waiting)) = (waiting_key(decision_id), self.kept()) {
            if waiting.undo(name, whole_row) {
                return Ok(taken_back(decision_id));
            }
            if let Some(why) = waiting.part_of_an_ask(name) {
                return Err(ReviewSourceError::refused(why));
            }
            id = waiting.stored_on(name).ok_or_else(gave_way)?;
        }
        let body = RevokeReq {
            whole_row,
            ..RevokeReq::default()
        };
        let answer: Result<RevokeResp, _> = self
            .post_json(&format!("decisions/{id}/revoke"), &body)
            .await;
        match (answer, self.kept()) {
            (Err(e), Some(waiting)) if e.unanswered => {
                waiting.keep_undo(&id, whole_row);
                Ok(taken_back(&id))
            }
            (Ok(done), Some(waiting)) => {
                waiting.taken_back(&done);
                Ok(done)
            }
            (answer, _) => answer,
        }
    }

    pub(super) async fn apply(
        &self,
        decision_id: &str,
        seen: Vec<KeptRow>,
    ) -> Result<usize, ReviewSourceError> {
        let rows = seen.len();
        let req = ApplyKeptReq {
            fix: None,
            seen: Some(seen),
            decided_at: now(),
        };
        let path = format!("decisions/{decision_id}/apply-to-kept");
        let answer: Result<DecisionRecorded, _> = self.post_json(&path, &req).await;
        match (answer, self.kept()) {
            (Err(e), Some(waiting)) if e.unanswered => {
                waiting.keep_apply(decision_id, &req);
                Ok(rows)
            }
            (Ok(done), Some(waiting)) => {
                waiting.applied(&done.decision);
                Ok(done.inherited_count)
            }
            (answer, _) => answer.map(|done| done.inherited_count),
        }
    }

    /// `rows` as the reviewer left them: a waiting decision is on its row.
    pub(super) fn with_waiting<'a>(&self, rows: impl IntoIterator<Item = &'a mut SiteRow>) {
        let waiting = self.kept().map(|w| w.rows().rows).unwrap_or_default();
        if waiting.is_empty() {
            return;
        }
        for row in rows {
            if let Some(decision) = waiting.get(&row.site_key) {
                put_waiting(row, decision);
            }
        }
    }

    pub(super) fn queue_with_waiting(&self, mut view: QueueView) -> QueueView {
        let rows = view.escalated.iter_mut().chain(view.below.iter_mut());
        self.with_waiting(rows.map(|r| &mut r.site));
        view
    }
}

/// The answer to a press on a decision that gave way: the page reads the row again on it.
fn gave_way() -> ReviewSourceError {
    ReviewSourceError::refused(camerata_api_types::decisions::DECISION_CHANGED_MESSAGE)
}

fn recorded(req: &NewDecisionReq) -> DecisionRecorded {
    let members = req.seen_members.iter().flatten();
    DecisionRecorded {
        decision: waiting_record(req),
        inherited_count: members.filter(|m| !req.except.contains(&m.key)).count(),
        replaced: 0,
        kept: Vec::new(),
    }
}

fn taken_back(id: &str) -> RevokeResp {
    RevokeResp {
        revoked: vec![id.to_string()],
        revoked_at: now(),
        decided_since: Vec::new(),
    }
}
