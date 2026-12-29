//! Places that the agent lists under a way that is always wrong while it counts nothing at all.
//!
//! The agent gives a number and up to ten places for each way of a rule. When every number of a rule is
//! 0, nobody seems to do the thing, and the convention step passes over the rule. The listed places would
//! go with it, and no one would hear of them. So the places are counted then.

use std::collections::{HashMap, HashSet};

use super::super::checklist::{OptionCount, Place};
use super::correct_here::counts;
use super::PieceReport;

/// Count the listed places of each rule for which all parts together count 0, when a place is listed
/// under a way that is always wrong. A rule with any other number stays as the agent wrote it: its places
/// have their rows, and a number that is too low can be meant for the ways that have none.
pub(super) fn count_when_all_say_nothing(
    reports: &mut [PieceReport],
    corpus: &camerata_rules::RuleSet,
) {
    let mut of_all: HashMap<String, usize> = HashMap::new();
    let mut lists_a_fault: HashSet<String> = HashSet::new();
    let answers = (reports.iter().flat_map(|r| &r.effective)).filter(|a| counts(&a.state));
    for a in answers {
        let rule = a.rule.to_ascii_uppercase();
        let Some(known) = corpus.get_by_id(&rule) else {
            continue;
        };
        for o in &a.options {
            // The agent can name a way that the rule doesn't have. Its number counts for nothing.
            let Some(way) = known.options.iter().find(|w| w.id == o.id) else {
                continue;
            };
            *of_all.entry(rule.clone()).or_default() += o.count;
            if !o.places.is_empty()
                && crate::choice_rules::is_fault(known.id_str(), &way.id, way.violates)
            {
                lists_a_fault.insert(rule.clone());
            }
        }
    }
    for a in reports.iter_mut().flat_map(|r| &mut r.effective) {
        let rule = a.rule.to_ascii_uppercase();
        if lists_a_fault.contains(&rule) && of_all.get(&rule) == Some(&0) {
            for o in &mut a.options {
                o.count = listed(o);
            }
        }
    }
}

/// How many places are listed, each once.
fn listed(o: &OptionCount) -> usize {
    let is_first = |(i, p): &(usize, &Place)| !o.places[..*i].contains(p);
    o.places.iter().enumerate().filter(is_first).count()
}
