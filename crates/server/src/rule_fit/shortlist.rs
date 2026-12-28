//! The library rules the judge is shown for a finder-named id.
//!
//! A rule's title says how it should be, and a finding says what is wrong, so the two often share
//! no word: ranked by id and title alone, the right rule was left out for more than half of the
//! faults of the library's own cases. The ranking reads the rule's whole text and the names it had
//! before rules were merged. A word few rules use counts more than one that many use. A rule with a
//! long text shares a chance word with almost every finding, so its length counts a little against
//! it. A word of the text of a way that is always wrong counts a little more, because that text says
//! what is wrong, as a finding does.

use std::collections::{BTreeMap, BTreeSet};

use camerata_rules::{Rule, RuleSet};

use super::{allowed_rules, checklist_of, text_words, InventedId, SHORTLIST_SIZE};
use crate::onboard::SelectedRule;

/// Rules with a place of their own, after the [`SHORTLIST_SIZE`] others, on every list of a
/// repository that is checked for them. A fault between two sides of an app is told in the app's own
/// words ("reads `due_date`, the server sends `due_on`"), so no word leads to its rule.
const ALWAYS_LISTED: &[&str] = &[crate::app_server::stage::RULE];

/// How much more a word of a rule's name or title counts than one of its text.
const NAME_WEIGHT: u64 = 2;

/// What a word of a rule counts, in tenths, and what one counts that the text of a way that is always
/// wrong uses. With 11 no fault of the library's own cases loses its rule; with 12 one does.
const WORD_TENTHS: u64 = 10;
const WRONG_WAY_TENTHS: u64 = 11;

/// The words of every library rule, read once for all ids of a run.
pub struct RuleWords<'a> {
    corpus: &'a RuleSet,
    rules: BTreeMap<&'a str, Words>,
    /// How many rules use a word.
    used_by: BTreeMap<String, usize>,
}

struct Words {
    name: BTreeSet<String>,
    /// The words of the ways that are always wrong.
    wrong: BTreeSet<String>,
    all: BTreeSet<String>,
}

impl Words {
    fn of(rule: &Rule) -> Self {
        let mut name = text_words(rule.id_str());
        name.extend(text_words(&rule.title));
        for (old, now) in camerata_rules::merged_ids::MERGED {
            if now.eq_ignore_ascii_case(rule.id_str()) {
                name.extend(text_words(old));
            }
        }
        let mut all = name.clone();
        let decision = [&rule.decision_question, &rule.decision_why];
        let texts = decision.into_iter().flatten().chain([&rule.summary]);
        for text in texts {
            all.extend(text_words(text));
        }
        let mut wrong = BTreeSet::new();
        for option in &rule.options {
            let words = [&option.label, &option.directive, &option.why].map(|t| text_words(t));
            let words: BTreeSet<String> = words.into_iter().flatten().collect();
            if crate::choice_rules::is_fault(rule.id_str(), &option.id, option.violates) {
                wrong.extend(words.iter().cloned());
            }
            all.extend(words);
        }
        Self { name, wrong, all }
    }
}

impl<'a> RuleWords<'a> {
    pub fn of(corpus: &'a RuleSet) -> Self {
        let rules: BTreeMap<&str, Words> =
            corpus.iter().map(|r| (r.id_str(), Words::of(r))).collect();
        let mut used_by: BTreeMap<String, usize> = BTreeMap::new();
        for word in rules.values().flat_map(|w| &w.all) {
            *used_by.entry(word.clone()).or_default() += 1;
        }
        Self {
            corpus,
            rules,
            used_by,
        }
    }

    /// What `word` counts, in hundredths. A whole number, so the order is the same everywhere.
    fn weight(&self, word: &str) -> u64 {
        let used_by = self.used_by.get(word).copied().unwrap_or(1).max(1);
        let share = (self.rules.len() + 1) as f64 / used_by as f64;
        (share.ln() * 100.0).round() as u64
    }

    /// How well the words of `rule` fit `words`, in hundredths. 0 when none is shared.
    fn score(&self, rule: &Rule, words: &BTreeSet<String>) -> u64 {
        let Some(own) = self.rules.get(rule.id_str()) else {
            return 0;
        };
        // In tenths of a hundredth.
        let shared: u64 = own
            .all
            .intersection(words)
            .map(|w| {
                let times = if own.name.contains(w) { NAME_WEIGHT } else { 1 };
                let tenths = if own.wrong.contains(w) {
                    WRONG_WAY_TENTHS
                } else {
                    WORD_TENTHS
                };
                self.weight(w).max(1) * times * tenths
            })
            .sum();
        // The eighth root, by square roots alone, which every machine rounds the same way.
        let length = (own.all.len().max(1) as f64).sqrt().sqrt().sqrt();
        (shared as f64 * 10.0 / length).round() as u64
    }

    /// The library rules the judge is shown for `id`, [`SHORTLIST_SIZE`] or fewer: the allowed rules
    /// whose words fit the id and the headlines of its sample rows best, then the rules of the rows'
    /// own category, then by rule id. Empty when no
    /// allowed rule shares a word and no row names one. The category only
    /// orders the list here: it is worked out from a rule's id alone, which is too coarse to keep a
    /// rule from a judge who reads the rule itself.
    ///
    /// A rule that a sample row names takes the place of the last one when it is not among them.
    /// Each of [`ALWAYS_LISTED`] on the checklist comes after them when it is not, so it takes no
    /// other rule's place. `nothing_to_compare` says that the inspection has no app and server
    /// between which such a fault could be.
    ///
    /// Checklist rules are on the list too (PO ruling on #695): a finding that really belongs to a
    /// rule the inspection reports on must not sit under a made-up name while that rule reads clean.
    pub fn shortlist(
        &self,
        id: &InventedId,
        selected: &[SelectedRule],
        nothing_to_compare: bool,
    ) -> Vec<&'a Rule> {
        let mut words = text_words(&id.id);
        for (_, _, headline, _) in &id.samples {
            words.extend(text_words(headline));
        }
        let allowed = allowed_rules(id, self.corpus);
        let mut scored: Vec<(u64, bool, &Rule)> = allowed
            .iter()
            .filter_map(|r| {
                let score = self.score(r, &words);
                let same_category = crate::ai_audit::categorize_rule_id(r.id_str())
                    .is_some_and(|c| id.categories.contains(&c));
                (score > 0).then_some((score, same_category, *r))
            })
            .collect();
        let wanted = named_in(id);
        let checklist = checklist_of(id, selected);
        let always = !scored.is_empty() && !nothing_to_compare;
        let always = |r: &Rule| {
            let own = r.id_str().to_ascii_uppercase();
            always && ALWAYS_LISTED.contains(&own.as_str()) && checklist.contains(&own)
        };
        scored.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| a.2.id_str().cmp(b.2.id_str()))
        });
        let ranked = scored.into_iter().map(|(_, _, r)| r);
        let mut list: Vec<&Rule> = ranked.take(SHORTLIST_SIZE).collect();
        let is_wanted = |r: &Rule| wanted.contains(&r.id_str().to_ascii_uppercase());
        for rule in allowed.iter().copied().filter(|r| is_wanted(r)) {
            if list.iter().any(|r| r.id_str() == rule.id_str()) {
                continue;
            }
            if list.len() == SHORTLIST_SIZE {
                let Some(last) = list.iter().rposition(|r| !is_wanted(r)) else {
                    break;
                };
                list.remove(last);
            }
            list.push(rule);
        }
        for rule in allowed.into_iter().filter(|r| always(r)) {
            if !list.iter().any(|r| r.id_str() == rule.id_str()) {
                list.push(rule);
            }
        }
        list
    }
}

/// The rules the sample rows of `id` name, by the ids they go by now, upper case. The judge reads
/// these rows, so it may answer with such a rule.
fn named_in(id: &InventedId) -> BTreeSet<String> {
    let texts = id
        .samples
        .iter()
        .flat_map(|(_, _, headline, detail)| [headline, detail]);
    texts
        .flat_map(|t| t.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')))
        .filter(|word| word.contains('-'))
        .map(|word| {
            let word = word.trim_matches('-').to_ascii_uppercase();
            camerata_rules::merged_ids::current_id(&word).to_string()
        })
        .collect()
}
