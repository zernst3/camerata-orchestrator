//! The severity of a row that a rescan keeps from an earlier inspection (#1839).
//!
//! The words in a row and its place give it a severity after its reviewer did: the wording floors
//! and ceilings of [`super::severity_rules`], then the bounds of its rule. "Rescan changes" does
//! not ask about an unchanged file again, so without this its row would keep what the code of the
//! earlier inspection made of it. [`settle_kept_rows`] takes back what the code did, as far as the
//! row's own notes tell it, and does it again as the code is now. No model is asked, and nothing
//! a reviewer said is changed. The bounds of the rules run on every row of a scan afterwards.
//!
//! A row is left alone where that cannot be told: the text it was rated by was written again since
//! (the Engine finder's rows), a person set its severity, or it never went through these rules.

use camerata_api_types::audit::FindingKind;
use camerata_rules::severity_bounds::{adjustment_move, classify_adjustment};

use super::severity_rules::{
    apply_severity_calibration_rules, apply_severity_ceiling_rules, floor_may_apply,
    is_agent_finder_row, only_asks,
};
use crate::follow_reviewers::HELD_NOTE_PREFIX;
use crate::onboard::Finding;
use crate::severity_bounds::{recorded_adjustments, SEVERITY_ADJUSTMENTS_CAPTURE};

/// How the notes of the wording floors and ceilings begin after their move.
const FLOOR_WHY: &str = "Severity floor";
const CEILING_WHY: [&str; 2] = ["Severity ceiling", "Severity cap:"];
/// How the note of the test file ceiling begins.
const TEST_FILE_WHY: &str = "Severity ceiling: this row is in a test file";

/// Give each of `rows`, kept from an earlier inspection, the severity today's code gives it.
/// Returns how many changed.
pub(crate) fn settle_kept_rows(rows: &mut [Finding]) -> usize {
    let mut changed = 0;
    for f in rows.iter_mut() {
        if let Some(settled) = settled(f) {
            *f = settled;
            changed += 1;
        }
    }
    changed
}

/// Whether the wording rules rate a row like `f` when it is found.
fn is_rated_by_its_words(f: &Finding) -> bool {
    use camerata_api_types::edits::EditField;
    let set_by_a_person =
        crate::report_export::overlay::reviewer_edited_field(f, EditField::Severity);
    let own_words = match &f.kind {
        None | Some(FindingKind::Defect) => true,
        // A departure row is made from the places of a way, after the wording rules.
        Some(FindingKind::Deviation(_)) => is_agent_finder_row(f) || super::stage1_of(f).is_some(),
        Some(
            FindingKind::ConventionObserved(_)
            | FindingKind::NoConvention(_)
            | FindingKind::NotAssessed(_),
        ) => false,
    };
    !f.preview && !set_by_a_person && own_words
}

/// What the code did to a row's severity, read back from its notes.
struct Undone {
    /// The severity before all of it.
    severity: String,
    /// The severity the wording rules left.
    after_wording: String,
    /// The notes that stay: what a reviewer or a merge did.
    kept: Vec<String>,
    /// The reasons of the wording rules among what is taken back, the last one first.
    wording: Vec<String>,
}

fn undo(f: &Finding) -> Undone {
    let mut notes = recorded_adjustments(f);
    let mut severity = f.severity.clone();
    let mut after_wording = None;
    let mut wording = Vec::new();
    let mut held = Vec::new();
    while let Some(note) = notes.pop() {
        // Says that a severity was not moved.
        if note.starts_with(HELD_NOTE_PREFIX) {
            held.push(note);
            continue;
        }
        let of_the_code = adjustment_move(&note)
            .filter(|(_, to)| to.eq_ignore_ascii_case(&severity))
            .and_then(|(from, _)| {
                if classify_adjustment(&note).is_some() {
                    return Some((from.to_string(), None));
                }
                let why = note.split_once(": ").map_or("", |(_, why)| why);
                let words = why.starts_with(FLOOR_WHY)
                    || CEILING_WHY.iter().any(|start| why.starts_with(start));
                words.then(|| (from.to_string(), Some(why.to_string())))
            });
        let Some((from, why)) = of_the_code else {
            notes.push(note);
            break;
        };
        if let Some(why) = why {
            after_wording.get_or_insert_with(|| severity.clone());
            wording.push(why);
        }
        severity = from;
    }
    notes.extend(held.into_iter().rev());
    Undone {
        after_wording: after_wording.unwrap_or_else(|| severity.clone()),
        severity,
        kept: notes,
        wording,
    }
}

/// Whether today's code would not make the move of `why` on `f`, whatever the row's text says.
fn is_ruled_out_today(f: &Finding, why: &str) -> bool {
    if why.starts_with(FLOOR_WHY) {
        !floor_may_apply(f) || only_asks(f)
    } else {
        why.starts_with(TEST_FILE_WHY) && super::is_test_rule_row(f)
    }
}

/// `f` as today's code rates it. `None` when that is what it has.
fn settled(f: &Finding) -> Option<Finding> {
    if !is_rated_by_its_words(f) {
        return None;
    }
    let undone = undo(f);
    // Only the Agent finder's rows keep the words they were rated by.
    let same_words = is_agent_finder_row(f);
    let ruled_out = undone.wording.iter().all(|why| is_ruled_out_today(f, why));
    if !same_words && (undone.wording.is_empty() || !ruled_out) {
        return None;
    }
    let was_test_file = undone
        .wording
        .iter()
        .any(|why| why.starts_with(TEST_FILE_WHY));
    let mut row = Finding {
        severity: undone.severity.clone(),
        in_test: f.in_test && !was_test_file,
        needs_review: f.needs_review && !(was_test_file && !is_held_otherwise(f)),
        calibration_rationale: f.calibration_rationale.clone().filter(|said| {
            !undone
                .wording
                .iter()
                .any(|why| is_the_same_reason(said, why))
        }),
        ..f.clone()
    };
    if undone.kept.is_empty() {
        row.captures.remove(SEVERITY_ADJUSTMENTS_CAPTURE);
    } else {
        let kept = undone.kept.join("\n");
        row.captures
            .insert(SEVERITY_ADJUSTMENTS_CAPTURE.to_string(), kept);
    }
    let rated = apply_severity_ceiling_rules(apply_severity_calibration_rules(vec![row]))
        .pop()
        .expect("one row in, one row out");
    let same =
        rated.severity.eq_ignore_ascii_case(&undone.after_wording) && rated.in_test == f.in_test;
    (!same).then_some(rated)
}

/// Whether something else than the test file ceiling holds `f` for a decision.
fn is_held_otherwise(f: &Finding) -> bool {
    use super::agent_finder::reply::FINDER_SURE_CAPTURE;
    let sure = |c: &str| c.eq_ignore_ascii_case("high");
    f.confidence.as_deref().is_some_and(|c| !sure(c))
        || f.captures
            .get(FINDER_SURE_CAPTURE)
            .is_some_and(|sure| sure == "unsure")
        || f.captures
            .contains_key(crate::follow_reviewers::SEVERITY_HOLD_DETAIL_CAPTURE)
        || f.captures
            .contains_key(crate::onboard::evidence_check::EVIDENCE_UNVERIFIED_CAPTURE)
}

/// Whether the rationale `said` is the reason `why` of a note, which is one line and may be cut.
fn is_the_same_reason(said: &str, why: &str) -> bool {
    let said: Vec<&str> = said.split_whitespace().collect();
    said.join(" ").starts_with(why.trim_end_matches("..."))
}

#[cfg(test)]
#[path = "carried_severity_tests.rs"]
mod tests;
