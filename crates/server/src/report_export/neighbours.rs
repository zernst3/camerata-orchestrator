//! Two rules on the same matter: a line in "What is healthy" that praises one of them never stands
//! alone while the other reports a problem.
//!
//! "A request that places an order has its effect once" and "A webhook event that arrives twice has
//! its effect once" are two rules and one matter. A reader who sees the first praised and the
//! second reported as a problem believes neither. Both are true, so the healthy line stays and
//! names the problem beside it.
//!
//! Whether two rules are neighbours is read from their titles, so a new rule needs nothing here.
//! [`MATTERS`] adds the rules on one matter whose titles use other words. It is about a subject and
//! not about a language, so it seldom grows. No model is asked.

use crate::heading_rule::title_words;
use std::collections::BTreeSet;

/// Rules on one matter that their titles don't show.
const MATTERS: &[&[&str]] = &[
    // The same request, event or job arriving twice.
    &[
        "ARCH-IDEMPOTENCY-KEYS-1",
        "ARCH-WEBHOOK-EVENT-DEDUP-1",
        "ARCH-JOB-SAFE-RERUN-1",
        "UI-DOUBLE-SUBMIT-1",
    ],
];

/// How many words two titles share before they are on one matter. Three are chance: "each",
/// "project" and "test" are in many titles.
const SHARED: usize = 4;

/// The rules that reported a problem, ready to be asked for the neighbours of a clean one.
pub(crate) struct WithProblems<'a> {
    rules: Vec<(&'a str, &'a str, BTreeSet<String>)>,
}

impl<'a> WithProblems<'a> {
    /// `rules`: the id and the title of each rule with a problem.
    pub(crate) fn of(rules: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        Self {
            rules: rules
                .into_iter()
                .map(|(id, title)| (id, title, title_words(title)))
                .collect(),
        }
    }

    /// The rules on the same matter as `rule`, by id and title. At least [`SHARED`] words in
    /// common, and half of the words of the shorter title.
    pub(crate) fn beside(&self, rule: &str, title: &str) -> Vec<(&'a str, &'a str)> {
        let own = title_words(title);
        let listed = |id: &str| {
            MATTERS
                .iter()
                .any(|matter| matter.contains(&rule) && matter.contains(&id))
        };
        self.rules
            .iter()
            .filter(|(id, _, words)| {
                let shared = own.intersection(words).count();
                let shorter = own.len().min(words.len());
                *id != rule && (listed(id) || shared >= SHARED && shared * 2 >= shorter)
            })
            .map(|(id, title, _)| (*id, *title))
            .collect()
    }
}

/// Write on each healthy line the rules on its matter among `found`, the ids of the rules that
/// reported a problem.
pub(crate) fn name_the_neighbours(
    healthy: &mut [super::HealthyRuleJson],
    found: BTreeSet<String>,
    corpus: Option<&camerata_rules::RuleSet>,
) {
    let title = |id: &str| {
        corpus.and_then(|c| c.get_by_id(id)).map_or_else(
            || crate::client_text::plain_rule_name(id),
            |r| r.title.clone(),
        )
    };
    let titles: Vec<(String, String)> = found.into_iter().map(|id| (title(&id), id)).collect();
    let found = WithProblems::of(titles.iter().map(|(t, id)| (id.as_str(), t.as_str())));
    for rule in healthy {
        rule.beside_line = beside_line(&found.beside(&rule.rule_id, &rule.title));
    }
}

/// What a healthy line says of its neighbours with a problem. Empty with none.
pub(crate) fn beside_line(neighbours: &[(&str, &str)]) -> String {
    let named: Vec<String> = neighbours
        .iter()
        .map(|(id, title)| format!("{} ({id})", title.trim_end_matches('.')))
        .collect();
    match named.as_slice() {
        [] => String::new(),
        [one] => format!("A related rule did report a problem: {one}."),
        many => format!("Related rules did report problems: {}.", many.join("; ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORDER: (&str, &str) = (
        "ARCH-IDEMPOTENCY-KEYS-1",
        "A request that moves money or places an order has its effect once, even when it arrives \
         twice",
    );

    #[test]
    fn titles_with_the_same_words_and_listed_rules_are_neighbours() {
        let found = WithProblems::of([
            (
                "SYN-EVENT-1",
                "A webhook event that arrives twice has its effect once",
            ),
            (
                "UI-DOUBLE-SUBMIT-1",
                "Pressing a button twice creates one order, one booking or one invitation",
            ),
            ("SYN-OTHER-1", "Passwords don't travel in a URL"),
            ORDER,
        ]);
        let ids: Vec<&str> = (found.beside(ORDER.0, ORDER.1).iter())
            .map(|(id, _)| *id)
            .collect();
        assert_eq!(ids, ["SYN-EVENT-1", "UI-DOUBLE-SUBMIT-1"]);
        assert_eq!(beside_line(&[]), "");
    }

    /// The titles of the library in force: a change of a title that makes many rules neighbours
    /// shows here. Rules of two languages that say the same count, and seldom run together.
    #[tokio::test]
    async fn few_rules_of_the_library_are_neighbours() {
        let (corpus, _) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
        let rules: Vec<(&str, &str)> = corpus
            .iter()
            .map(|r| (r.id.0.as_str(), r.title.as_str()))
            .collect();
        let found = WithProblems::of(rules.iter().copied());
        let most = rules
            .iter()
            .map(|(id, title)| found.beside(id, title).len())
            .max()
            .unwrap_or(0);
        assert!(rules.len() > 100 && most <= 8, "{most}");
        let events = "ARCH-WEBHOOK-EVENT-DEDUP-1";
        let title = rules.iter().find(|(id, _)| *id == events).unwrap().1;
        assert!(found
            .beside(events, title)
            .iter()
            .any(|(id, _)| *id == ORDER.0));
    }
}
