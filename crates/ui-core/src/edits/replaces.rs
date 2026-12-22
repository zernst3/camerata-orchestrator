//! What a decision replaced (#798), in words.
//!
//! A decision on a moved row whose earlier decision is still waiting as a stale one replaces it.
//! The server records the link either way; the app names it three times: in the request (the
//! stale decision the reviewer saw, which the server checks), in the bar that says the decision
//! was recorded ("It replaces the earlier False positive of 11-05."), and in the detail afterward
//! ("Replaces the earlier Confirmed of 11-05: <reason>."). A group decision's bar adds how many
//! of its rows replaced one.

use camerata_api_types::decisions::{Decision, DecisionState, SeenDecision};
use camerata_api_types::review_view::SiteRow;

use crate::tree::{decision_label, short_date, thousands};

/// Whether a refused decision means the row the reviewer decided on is out of date: the server
/// refused it because the stale decision it named is no longer the one waiting (another tab or
/// person decided or discarded it). The lane then reads its rows again, so the next press sends
/// what the row is now instead of being refused the same way.
pub fn read_again_after(refusal: &str) -> bool {
    refusal == camerata_api_types::decisions::REPLACES_CHANGED_MESSAGE || decided_since(refusal)
}

/// Whether the server refused a decision because the row, or every row of the group, was decided
/// elsewhere after the screen read it (#1713). That decision is kept.
pub fn decided_since(refusal: &str) -> bool {
    refusal == camerata_api_types::decisions::DECIDED_SINCE_MESSAGE
}

/// The decision `row` showed when the reviewer decided it, as the request names it (#1713), so
/// the server refuses it when another is live there since. A row the engine threw out is in no
/// tree, so it shows no decision whether or not it has one: the request then does not say.
pub fn seen_decision(row: &SiteRow) -> Option<SeenDecision> {
    match &row.decision {
        Some(d) => Some(SeenDecision::Decision(d.id.clone())),
        None if row.thrown_out_reason.is_some() => None,
        None => Some(SeenDecision::Undecided),
    }
}

/// What the screen says after a group action when `count` rows kept a decision made elsewhere
/// (another window, another reviewer) after it read them (#1713); `None` when none did.
pub fn kept_elsewhere_sentence(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some(
            "1 row kept its own decision: it was decided elsewhere after this screen read it. \
             The screen shows that decision now."
                .to_string(),
        ),
        n => Some(format!(
            "{} rows kept their own decision: they were decided elsewhere after this screen read \
             them. The screen shows those decisions now.",
            thousands(n)
        )),
    }
}

/// The stale decision waiting on `row`, by id: the one a decision made on it now replaces. A row
/// with a decision of its own shows nothing stale.
pub fn pending_stale_id(row: &SiteRow) -> Option<String> {
    if row.decision.is_some() {
        return None;
    }
    row.stale_decision.as_ref().map(|s| s.id.clone())
}

/// `the earlier False positive of 11-05` (no date when the stamp has none).
fn earlier(state: &DecisionState, decided_at: &str) -> String {
    let date = short_date(decided_at);
    let label = decision_label(state);
    if date.is_empty() {
        format!("the earlier {label}")
    } else {
        format!("the earlier {label} of {date}")
    }
}

/// `It replaces the earlier False positive of 11-05.`
pub fn replaces_sentence(state: &DecisionState, decided_at: &str) -> String {
    format!("It replaces {}.", earlier(state, decided_at))
}

/// What the bar adds after a decision on `before` (the row as the reviewer saw it) was recorded
/// as `recorded`: the sentence naming the decision it replaced, or `None` when it replaced none.
/// A link the row did not show (the screen was older than the store) is still said, in general
/// words, rather than left out.
pub fn recorded_note(before: Option<&SiteRow>, recorded: &Decision) -> Option<String> {
    let replaced = recorded.replaces.as_deref()?;
    match before
        .and_then(|r| r.stale_decision.as_ref())
        .filter(|s| s.id == replaced)
    {
        Some(stale) => Some(replaces_sentence(&stale.state, &stale.decided_at)),
        None => Some("It replaces an earlier decision.".to_string()),
    }
}

/// `3 of them replace an earlier decision.` after a group or stacked decision, or `None` when
/// none did.
pub fn replaced_count_sentence(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some("1 of them replaces an earlier decision.".to_string()),
        n => Some(format!(
            "{} of them replace an earlier decision.",
            thousands(n)
        )),
    }
}

/// What the Queue table's undo bar adds after a decision on `decided` rows, `replaced` of which
/// replaced a stale decision (#1007): the group decision bar's sentence for several rows, and
/// the general words for one (the table does not hold the stale decision's state and date).
/// `None` when none did.
pub fn undo_bar_note(decided: usize, replaced: usize) -> Option<String> {
    match (decided, replaced) {
        (_, 0) => None,
        (0 | 1, _) => Some("It replaces an earlier decision.".to_string()),
        (_, n) => replaced_count_sentence(n),
    }
}

/// The detail's line under a decision that replaced another: `Replaces the earlier Confirmed of
/// 11-05: the status comes from the query string.`, with the earlier reason in full, or `no
/// reason given` when it had none (Confirmed and Tech debt may be recorded without one).
pub fn replaces_line(row: &SiteRow) -> Option<String> {
    let replaced = row.decision.as_ref()?.replaces.as_ref()?;
    let reason = replaced.reason.trim();
    let said = if reason.is_empty() {
        "no reason given.".to_string()
    } else if reason.ends_with(['.', '!', '?']) {
        reason.to_string()
    } else {
        format!("{reason}.")
    };
    Some(format!(
        "Replaces {}: {said}",
        earlier(&replaced.state, &replaced.decided_at)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::batch::TreeUndo;
    use crate::triage::TriageState;

    #[test]
    fn only_the_stale_decision_changed_refusal_reads_the_lane_again() {
        assert!(read_again_after(
            camerata_api_types::decisions::REPLACES_CHANGED_MESSAGE
        ));
        assert!(!read_again_after(
            "a decision on a group always needs a reason"
        ));
        assert!(!read_again_after(""));
    }

    #[test]
    fn the_bar_names_the_decision_it_replaced_by_state_and_date() {
        assert_eq!(
            replaces_sentence(&DecisionState::FalsePositive, "2026-11-05T10:00:00Z"),
            "It replaces the earlier False positive of 11-05."
        );
        assert_eq!(
            replaces_sentence(&DecisionState::Confirmed, "yesterday"),
            "It replaces the earlier Confirmed."
        );
        let bar = TreeUndo::for_site("d", TriageState::Confirmed, 0).with_note(Some(
            replaces_sentence(&DecisionState::FalsePositive, "2026-11-05T10:00:00Z"),
        ));
        assert_eq!(
            bar.message,
            "1 row confirmed. It replaces the earlier False positive of 11-05."
        );
        let plain = TreeUndo::for_site("d", TriageState::Confirmed, 0).with_note(None);
        assert_eq!(plain.message, "1 row confirmed.");
    }

    #[test]
    fn the_queue_tables_bar_uses_the_group_sentence_for_several_rows() {
        assert_eq!(undo_bar_note(3, 0), None);
        assert_eq!(
            undo_bar_note(3, 2).as_deref(),
            Some("2 of them replace an earlier decision.")
        );
        assert_eq!(
            undo_bar_note(1, 1).as_deref(),
            Some("It replaces an earlier decision.")
        );
    }

    #[test]
    fn a_group_bar_adds_how_many_rows_replaced_an_earlier_decision() {
        assert_eq!(replaced_count_sentence(0), None);
        let bar = TreeUndo::for_batch("d", 12, TriageState::Confirmed, 0)
            .with_note(replaced_count_sentence(3));
        assert_eq!(
            bar.message,
            "12 rows confirmed. 3 of them replace an earlier decision."
        );
        assert_eq!(
            replaced_count_sentence(1).as_deref(),
            Some("1 of them replaces an earlier decision.")
        );
    }

    #[test]
    fn nothing_said_here_has_an_em_dash() {
        for text in [
            replaces_sentence(&DecisionState::Ignored, "2026-11-05T10:00:00Z"),
            replaced_count_sentence(2).unwrap(),
        ] {
            assert!(!text.contains('\u{2014}'), "{text}");
        }
    }
}
