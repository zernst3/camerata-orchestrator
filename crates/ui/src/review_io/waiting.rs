//! Decisions of the one table that the server did not answer (#1624).
//!
//! The table sends a decision itself and shows the server's own record on the row. When there is
//! no answer the decision is not lost: the project's queue takes it over
//! ([`camerata_ui_core::decision_queue`]), and the row shows it under an id of its own until the
//! store has it. [`super::HttpReviewSource`] asks the queue at every decision, every undo and every
//! page of rows, so every way to decide a row is covered: the keys, the side pane, the code viewer
//! and the stacked view.

use std::rc::Rc;

use camerata_api_types::decisions::{DecisionRecorded, NewDecisionReq, RevokeResp};
use camerata_api_types::review_view::{QueueView, SiteRow};
use camerata_ui_core::decision_queue::{waiting_key, waiting_record};
use camerata_ui_core::decisions::asked_for;
use camerata_ui_core::tree::after_decision::{put_waiting, Waits};

use super::{HttpReviewSource, ReviewSourceError};

/// Where the decisions wait that the server did not answer.
pub trait WaitingDecisions {
    /// Whether they are decisions of this project. Another window can open another project on the
    /// same server: a decision never waits among those of another one.
    fn is_of(&self, project_id: &str) -> bool;
    /// Take over a decision on one row. `sent`: it was sent and not answered. `false` when it
    /// cannot wait, and nothing was taken over.
    fn keep(&self, req: &NewDecisionReq, sent: bool) -> bool;
    /// Take over the undo of a stored record that was sent and not answered.
    fn keep_undo(&self, decision_id: &str) -> bool;
    /// Undo on a waiting decision: the row shows what it showed before it.
    fn undo(&self, key: &str);
    /// Back to Unresolved for a row whose decision waits.
    fn unresolve(&self, key: &str);
    fn rows(&self) -> Waits;
    /// Whether the row is decided as far as the queue knows, waiting or stored.
    fn decided(&self, key: &str) -> bool;
    /// The record the queue stored on the row, while it is the one in force. `None` when the row's
    /// waiting decision gave way to a newer one.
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

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

impl HttpReviewSource {
    fn kept(&self) -> Option<&Rc<dyn WaitingDecisions>> {
        self.waiting.as_ref().filter(|w| w.is_of(&self.project_id))
    }

    pub(super) async fn decide(
        &self,
        mut req: NewDecisionReq,
    ) -> Result<DecisionRecorded, ReviewSourceError> {
        let waiting = self.kept().filter(|_| asked_for(&req).is_some());
        if let Some(waiting) = waiting {
            if req.decided_at.is_empty() {
                req.decided_at = now();
            }
            if waiting.rows().rows.contains_key(&req.key) && waiting.keep(&req, false) {
                return Ok(recorded(&req));
            }
        }
        // The row still shows the decision that waited, and the store has taken it since. When it
        // gave way instead, the reviewer has not seen what is on the row now.
        if let Some(key) = req.seen_decision.as_deref().and_then(waiting_key) {
            let stored = self.kept().and_then(|w| w.stored_on(key));
            req.seen_decision = Some(stored.ok_or_else(gave_way)?);
        }
        let answer = self.post_json("decisions", &req).await;
        match answer {
            Err(e) if e.unanswered && waiting.is_some_and(|w| w.keep(&req, true)) => {
                Ok(recorded(&req))
            }
            answer => answer,
        }
    }

    pub(super) async fn take_back(
        &self,
        decision_id: &str,
    ) -> Result<RevokeResp, ReviewSourceError> {
        let mut id = decision_id.to_string();
        if let (Some(key), Some(waiting)) = (waiting_key(decision_id), self.kept()) {
            if waiting.rows().rows.contains_key(key) {
                waiting.undo(key);
                return Ok(taken_back(decision_id));
            }
            id = waiting.stored_on(key).ok_or_else(gave_way)?;
        }
        let body = camerata_api_types::decisions::RevokeReq::default();
        let answer = self
            .post_json(&format!("decisions/{id}/revoke"), &body)
            .await;
        match answer {
            Err(e) if e.unanswered && self.kept().is_some_and(|w| w.keep_undo(&id)) => {
                Ok(taken_back(&id))
            }
            answer => answer,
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
    DecisionRecorded {
        decision: waiting_record(req),
        inherited_count: 0,
        replaced: 0,
    }
}

fn taken_back(id: &str) -> RevokeResp {
    RevokeResp {
        revoked: vec![id.to_string()],
        revoked_at: now(),
    }
}
