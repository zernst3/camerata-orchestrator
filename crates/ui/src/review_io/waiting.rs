//! Decisions of the one table that the server did not answer (#1624).
//!
//! The table sends a decision itself and shows the server's own record on the row. When there is
//! no answer the decision is not lost: the project's queue takes it over
//! ([`camerata_ui_core::decision_queue`]), and the row shows it under an id of its own until the
//! store has it. [`super::HttpReviewSource`] asks the queue at every decision, every undo and every
//! page of rows, so every way to decide a row is covered: the keys, the side pane, the code viewer
//! and the stacked view.

use std::collections::HashMap;

use camerata_api_types::decisions::{DecisionRecorded, NewDecisionReq, RevokeResp};
use camerata_api_types::review_view::{DecisionView, QueueView, SiteRow};
use camerata_ui_core::decision_queue::{waiting_key, waiting_record};
use camerata_ui_core::decisions::asked_for;

use super::{HttpReviewSource, ReviewSourceError};

/// The decision each waiting row shows; `None` for a row that was taken back.
pub type WaitingRows = HashMap<String, Option<DecisionView>>;

/// Where the decisions wait that the server did not answer.
pub trait WaitingDecisions {
    /// Take over a decision on one row. `sent`: it was sent and not answered. `false` when it
    /// cannot wait, and nothing was taken over.
    fn keep(&self, req: &NewDecisionReq, sent: bool) -> bool;
    /// Take over the undo of a stored record that was sent and not answered.
    fn keep_undo(&self, decision_id: &str) -> bool;
    /// Undo on a waiting decision: the row shows what it showed before it.
    fn undo(&self, key: &str);
    /// Back to Unresolved for a row whose decision waits.
    fn unresolve(&self, key: &str);
    fn rows(&self) -> WaitingRows;
    /// Whether the row is decided as far as the queue knows, waiting or stored.
    fn decided(&self, key: &str) -> bool;
    /// The record in force on the row as the queue last read or stored it; blank for none.
    fn stored_on(&self, key: &str) -> String;
    /// Whether the queue is being sent. When it has been, it asks the page to read again.
    fn busy(&self) -> bool;
}

/// How long a decision may go without an answer before the server counts as away.
const ANSWER_LIMIT: std::time::Duration = std::time::Duration::from_secs(60);

const TAKEN_BACK_UNREAD: &str =
    "The store has taken this decision and the row has not been read again yet. Try once more in a \
     moment.";

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

impl HttpReviewSource {
    pub(super) async fn decide(
        &self,
        mut req: NewDecisionReq,
    ) -> Result<DecisionRecorded, ReviewSourceError> {
        let waiting = self.waiting.as_ref().filter(|_| asked_for(&req).is_some());
        if let Some(waiting) = waiting {
            if req.decided_at.is_empty() {
                req.decided_at = now();
            }
            if waiting.rows().contains_key(&req.key) && waiting.keep(&req, false) {
                return Ok(recorded(&req));
            }
        }
        // The row still shows the decision that waited, and the store has taken it since.
        if let Some(key) = req.seen_decision.as_deref().and_then(waiting_key) {
            let stored = self.waiting.as_ref().map(|w| w.stored_on(key));
            req.seen_decision = stored;
        }
        let answer = self.post_json_within("decisions", &req, ANSWER_LIMIT).await;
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
        if let (Some(key), Some(waiting)) = (waiting_key(decision_id), &self.waiting) {
            if waiting.rows().contains_key(key) {
                waiting.undo(key);
                return Ok(taken_back(decision_id));
            }
            id = waiting.stored_on(key);
            if id.is_empty() {
                return Err(ReviewSourceError::refused(TAKEN_BACK_UNREAD));
            }
        }
        let body = camerata_api_types::decisions::RevokeReq::default();
        let answer = self
            .post_json_within(&format!("decisions/{id}/revoke"), &body, ANSWER_LIMIT)
            .await;
        match answer {
            Err(e) if e.unanswered && self.waiting.as_ref().is_some_and(|w| w.keep_undo(&id)) => {
                Ok(taken_back(&id))
            }
            answer => answer,
        }
    }

    fn waiting_rows(&self) -> WaitingRows {
        self.waiting.as_ref().map(|w| w.rows()).unwrap_or_default()
    }

    /// `rows` as the reviewer left them: a waiting decision is on its row.
    pub(super) fn with_waiting<'a>(&self, rows: impl IntoIterator<Item = &'a mut SiteRow>) {
        let waiting = self.waiting_rows();
        if waiting.is_empty() {
            return;
        }
        for row in rows {
            if let Some(decision) = waiting.get(&row.site_key) {
                row.decision.clone_from(decision);
            }
        }
    }

    pub(super) fn queue_with_waiting(&self, mut view: QueueView) -> QueueView {
        let rows = view.escalated.iter_mut().chain(view.below.iter_mut());
        self.with_waiting(rows.map(|r| &mut r.site));
        view
    }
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
