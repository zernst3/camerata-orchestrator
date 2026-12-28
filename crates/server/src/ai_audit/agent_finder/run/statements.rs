//! What the agent's statement that a rule's text names the very fault does to the rows after the main
//! place of the problem: its further places, and the engine's row for the whole app.

use std::collections::HashMap;

use camerata_api_types::audit::RuleConvention;

use super::super::reply::{
    FINDER_NAMED_FAULT_CAPTURE, FINDER_PIECE_CAPTURE, FINDER_PROBLEM_CAPTURE,
};
use super::record_of;
use crate::onboard::Finding;

/// Which problem a row is about: the piece it came from and its number there. A further place of a
/// problem has the same one.
type ProblemKey = (String, String);

fn problem_key(f: &Finding) -> Option<ProblemKey> {
    let part = |k: &str| f.captures.get(k).cloned();
    Some((part(FINDER_PIECE_CAPTURE)?, part(FINDER_PROBLEM_CAPTURE)?))
}

/// What the agent's statement that a rule names the very fault ([`Problem::named_by`]) did to the
/// problems of one inspection, for the steps after [`super::mark_named_faults`].
#[derive(Debug, Default)]
pub(super) struct Statements {
    /// The rule that a problem would stand under without the statement, where that is another one: the
    /// statement moved it away from there, or kept it from going there.
    without: HashMap<ProblemKey, String>,
    /// The rule whose fault the statement names, for a problem that stands under it. That one has no
    /// mark at a place of a way that is always wrong, and its further places can be other places.
    named: HashMap<ProblemKey, String>,
}

impl Statements {
    pub(super) fn without_it(&mut self, f: &Finding, rule: &str) {
        if let Some(key) = problem_key(f) {
            self.without.insert(key, rule.to_string());
        }
    }

    pub(super) fn names(&mut self, f: &Finding, rule: &str) {
        if let Some(key) = problem_key(f) {
            self.named.insert(key, rule.to_string());
        }
    }

    /// Mark the further places of a problem one by one, as [`super::mark_named_faults`] does with its main
    /// place: each one, unless it uses a way that is always wrong. That is a fault without a mark.
    pub(super) fn mark_further_places(&self, places: &mut [Finding], records: &[RuleConvention]) {
        for f in places {
            let named = problem_key(f).and_then(|key| self.named.get(&key));
            let Some(rule) = named.filter(|r| f.rule_id.eq_ignore_ascii_case(r)) else {
                continue;
            };
            let is_wrong = record_of(rule, records)
                .is_some_and(|c| crate::conventions::is_at_a_wrong_way(f, c));
            if is_wrong {
                f.captures.remove(FINDER_NAMED_FAULT_CAPTURE);
            } else {
                f.captures
                    .insert(FINDER_NAMED_FAULT_CAPTURE.to_string(), rule.clone());
            }
        }
    }

    /// The rows with each problem under the rule it would stand under without the statement. The row
    /// for the whole app ([`crate::conventions::row_for_the_app`]) goes only when these rows let it go
    /// and the real ones do: a problem that only stands under a rule by the statement speaks there for
    /// its own places, and one that stands elsewhere by it speaks for nothing here.
    pub(super) fn rows_without_it(&self, rows: &[Finding]) -> Vec<Finding> {
        let mut rows = rows.to_vec();
        for f in &mut rows {
            if let Some(rule) = problem_key(f).and_then(|key| self.without.get(&key)) {
                f.captures.remove(FINDER_NAMED_FAULT_CAPTURE);
                f.rule_id.clone_from(rule);
            }
        }
        rows
    }
}
