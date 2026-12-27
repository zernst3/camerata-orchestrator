//! Rules that never report a fault and only note which way the app does it (`note_only = true` in
//! the rule file, [`camerata_rules::Rule::note_only`]).
//!
//! # What becomes of a real fault that is filed under such a rule
//!
//! It never vanishes and it never stands under the rule:
//!
//! 1. It moves to the next library rule it was cited to that it belongs under. With none, it gets
//!    an `AI-` id of its own, as every problem that fits no rule does.
//! 2. It keeps the severity its own text got. What the rule says about severity (a rating given
//!    for the rule, its maximum) counts no more, because the rule rates habits and not harm.
//! 3. When it was written from the rule (the rule's id is its label), it is held for a person: only
//!    a person can tell a harm at the place from the use of another way.
//! 4. One thing is refused: a problem of medium or low of which the reviewer itself says that the
//!    place only uses another way. It is marked [`crate::engine_discard::ACCEPTED_WAY`], kept with
//!    the thrown out rows and counted.
//!
//! The agent finder does this itself where it settles the rule of each problem
//! (`agent_finder::run`). [`move_faults_off`] is the backstop behind it, and what the older finder
//! uses: after it no row but the note is left under a note-only rule.

use std::collections::HashSet;

use camerata_api_types::audit::FindingKind;
use camerata_rules::rule_names::MADE_UP_MARK;
use camerata_rules::RuleSet;

use crate::ai_audit::agent_finder::reply::FINDER_UNSURE_WHY_CAPTURE;
use crate::onboard::Finding;
use crate::scan_routing::AuditRule;

/// What a person reads on a problem that was filed under a note-only rule and is held.
pub const HELD: &str = "It was reported under a rule that only notes which way the app does \
                        something. Decide whether this names a harm at this place or only the use \
                        of another way.";

/// What the note of such a rule says about itself.
pub const NOTE: &str = "This only notes how the app does it. Each way is right, so nothing has to \
                        change.";

/// The note-only rules of `corpus`, upper case.
pub fn ids(corpus: &RuleSet) -> HashSet<String> {
    corpus
        .iter()
        .filter(|r| r.note_only)
        .map(|r| r.id_str().to_ascii_uppercase())
        .collect()
}

/// The note-only rules among the rules of a run, upper case.
pub fn ids_of(rules: &[AuditRule]) -> HashSet<String> {
    rules
        .iter()
        .filter(|r| r.choice.as_ref().is_some_and(|c| c.note_only))
        .map(|r| r.id.to_ascii_uppercase())
        .collect()
}

/// Whether `rule` is one of `ids`.
pub fn holds(ids: &HashSet<String>, rule: &str) -> bool {
    !ids.is_empty() && ids.contains(&rule.trim().to_ascii_uppercase())
}

/// Whether the row informs and reports nothing wrong.
fn informs(f: &Finding) -> bool {
    match f.kind {
        Some(
            FindingKind::ConventionObserved(_)
            | FindingKind::NoConvention(_)
            | FindingKind::NotAssessed(_),
        ) => true,
        Some(FindingKind::Defect | FindingKind::Deviation(_)) | None => false,
    }
}

/// Hold `f` for a person, with [`HELD`] unless it says already why it is held.
pub fn hold(f: &mut Finding) {
    f.needs_review = true;
    f.captures
        .entry(FINDER_UNSURE_WHY_CAPTURE.to_string())
        .or_insert_with(|| HELD.to_string());
}

/// Move every row that reports something off the rules of `ids` (see the module docs) and take
/// those rules off the lists of further rules and places of every row. Returns how many rows
/// moved. A row the engine threw out stays as it is.
pub fn move_faults_off(rows: &mut [Finding], ids: &HashSet<String>) -> usize {
    let mut moved = 0;
    if ids.is_empty() {
        return moved;
    }
    for f in rows.iter_mut() {
        if informs(f) || crate::engine_discard::is_discarded(f) {
            continue;
        }
        f.also_matches.retain(|r| !holds(ids, r));
        if holds(ids, &f.rule_id) {
            moved += 1;
            if f.also_matches.is_empty() {
                f.rule_id = format!("{MADE_UP_MARK}{}", f.rule_id.to_ascii_uppercase());
                hold(f);
            } else {
                f.rule_id = f.also_matches.remove(0);
            }
            f.evaluated_option_id = None;
        }
        let own = f.rule_id.clone();
        for l in f
            .also_locations
            .iter_mut()
            .filter(|l| holds(ids, &l.rule_id))
        {
            l.rule_id.clone_from(&own);
        }
    }
    moved
}

/// Give the information rows of the rules of `ids` their own words: the general ones ask for a
/// decision or announce that departures will be reported, and neither holds here.
pub fn word_notes(rows: &mut [Finding], ids: &HashSet<String>) {
    for f in rows.iter_mut().filter(|f| holds(ids, &f.rule_id)) {
        let text = match &f.kind {
            Some(FindingKind::ConventionObserved(k)) => {
                let others = k.other_places;
                match (k.checked_places, others) {
                    (Some(all), 1..) => format!(
                        "{} of the {all} places checked use \"{}\". {NOTE}",
                        all.saturating_sub(others),
                        k.convention_label
                    ),
                    (_, 1..) => {
                        format!("Most places checked use \"{}\". {NOTE}", k.convention_label)
                    }
                    (_, 0) => {
                        format!("The app uses \"{}\". {NOTE}", k.convention_label)
                    }
                }
            }
            Some(FindingKind::NoConvention(k)) => {
                let ways: Vec<String> = k
                    .observed_options
                    .iter()
                    .filter(|o| o.sites != Some(0))
                    .map(|o| match o.sites {
                        Some(1) => format!("\"{}\" (1 place)", o.label),
                        Some(n) => format!("\"{}\" ({n} places)", o.label),
                        None => format!("\"{}\"", o.label),
                    })
                    .collect();
                format!(
                    "The app uses more than one way: {}. {NOTE}",
                    ways.join(", ")
                )
            }
            _ => continue,
        };
        f.detail = text;
        crate::onboard::redact::redact_finding(f);
    }
}

#[cfg(test)]
#[path = "note_only/tests.rs"]
mod tests;
