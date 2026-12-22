//! Whether a site decision was made on the row as it is now (#1713).
//!
//! Two windows can be open on one project. A request says which decision its screen showed on the
//! row ([`NewDecisionReq::seen_decision`]); when another one is live there since, the request is
//! refused and the decision that is there is kept.

use super::{effective_by_key, Decision, DecisionStore, NewDecisionReq};
use camerata_api_types::decisions::SeenDecision;

/// What the store holds against what the screen showed.
pub(super) enum Seen {
    /// The screen showed what is there, or it does not say, or nothing is live there any more.
    UpToDate,
    /// The same request again (its first answer was lost on the way): the record it made.
    SentAgain(Box<Decision>),
    /// Another decision is live on the row since.
    DecidedSince,
}

/// Compare `req`, a decision on the site `key`, with the live decisions.
pub(super) fn check(decisions: &[Decision], key: &str, req: &NewDecisionReq) -> Seen {
    let Some(seen) = &req.seen_decision else {
        return Seen::UpToDate;
    };
    // The decision the screens show on the row, worked out by the function they use.
    let live = effective_by_key(decisions);
    let Some(there) = live.get(key) else {
        return Seen::UpToDate;
    };
    if matches!(seen, SeenDecision::Decision(id) if *id == there.id) {
        return Seen::UpToDate;
    }
    let same_request = there.inherited_from.is_none()
        && !req.decided_at.trim().is_empty()
        && there.decided_at == req.decided_at.trim()
        && there.state == req.state
        && there.reason == req.reason.trim();
    if same_request {
        return Seen::SentAgain(Box::new((*there).clone()));
    }
    Seen::DecidedSince
}

impl DecisionStore {
    /// Whether the row `req` decides holds a decision its screen did not show.
    pub(super) fn decided_since(&self, project_id: &str, req: &NewDecisionReq) -> bool {
        matches!(
            check(&self.active(project_id), req.key.trim(), req),
            Seen::DecidedSince
        )
    }
}
