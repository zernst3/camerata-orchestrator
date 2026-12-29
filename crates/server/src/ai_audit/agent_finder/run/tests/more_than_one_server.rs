//! The rules for an app that runs on more than one server (#1667), one file for each rule so that
//! a rule can be taken out on its own.
//!
//! What is proven here is the same as in `data_kept_together`: the rule is on by default, the
//! finder is sent the words that settle each case and its answer becomes one problem under one
//! rule. No model is called, so how well a real model judges the samples is NOT proven here (that
//! is the test apps' job, #1663).

use std::collections::BTreeSet;

use camerata_rules::RuleKind;

use super::super::super::checklist;
use super::data_kept_together::{
    answer_problem, armed_by_default, block_of, cases, checked_by_code, length_of, review,
    rules_named, shipped, with_an_entry, words_of, Files,
};
use super::*;

/// One rule and what its text, its fix and its samples must hold. The story after this one
/// (`outside_services`) uses it too, with its own folder of samples.
pub(super) struct Spec {
    pub(super) id: &'static str,
    pub(super) kind: RuleKind,
    pub(super) severity: [&'static str; 2],
    /// The folder of its samples, in `tests/fixtures`.
    pub(super) folder: &'static str,
    /// The file name of its samples, before `.ts.txt` and `.py.txt`.
    pub(super) samples: &'static str,
    /// Each case and the words of the default option's directive that settle it.
    pub(super) settled_by: &'static [(&'static str, &'static str)],
    /// Further words the directive must hold.
    pub(super) says: &'static [&'static str],
    /// Words both fixes must hold.
    pub(super) fix: &'static [&'static str],
    /// Parts of the addresses it cites.
    pub(super) sources: &'static [&'static str],
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Spec {
    /// Read at run time, so a sample can change without a new build.
    pub(super) fn bundles(&self) -> [String; 2] {
        ["ts", "py"].map(|language| {
            let path = format!(
                "{}/tests/fixtures/{}/{}.{language}.txt",
                env!("CARGO_MANIFEST_DIR"),
                self.folder,
                self.samples
            );
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
        })
    }

    pub(super) async fn has_its_shape(&self) {
        let corpus = shipped().await;
        let rule = corpus.get_by_id(self.id).expect("the rule ships");
        assert_eq!(rule.domain, "api-layer");
        assert_eq!(rule.kind, Some(self.kind));
        assert!(rule.is_auto_recommended() && !rule.is_opt_in_only());
        assert!(!rule.enforcement.is_ci_enforced(), "read by the finder");
        assert_eq!(rule.min_severity.as_deref(), Some(self.severity[0]));
        assert_eq!(rule.max_severity.as_deref(), Some(self.severity[1]));
        assert!(rule.options.iter().any(|o| o.violates));
        let default = rule.resolved_option(None).expect("a default option");
        assert!(!default.violates);
        let directive = one_line(&default.directive);
        for words in self.says {
            assert!(directive.contains(words), "missing: {words}\n{directive}");
        }
        for option in &rule.options {
            let fix = one_line(option.remediation.as_deref().unwrap_or_default());
            for words in self.fix {
                assert!(
                    fix.contains(words),
                    "{}: missing: {words}\n{fix}",
                    option.id
                );
            }
            let last = fix.trim_end_matches('.').rsplit(". ").next().unwrap();
            assert!(last.starts_with("Verify "), "{}: {last}", option.id);
        }
        for part in self.sources {
            assert!(
                rule.sources.iter().any(|s| s.url.contains(part)),
                "does not cite {part}"
            );
        }
    }

    pub(super) fn has_a_planted_case_and_a_right_twin_for_every_line(&self) {
        let expected: BTreeSet<&str> = self.settled_by.iter().map(|(case, _)| *case).collect();
        assert!(expected.contains("two-right-ways"));
        for bundle in self.bundles() {
            let cases = cases(&bundle);
            assert_eq!(
                cases.keys().map(String::as_str).collect::<BTreeSet<_>>(),
                expected
            );
            for (case, [planted, right]) in &cases {
                assert!(!planted.is_empty() && !right.is_empty(), "{case}");
                assert_ne!(planted, right, "{case}: the twin differs");
                for (path, text) in planted.iter().chain(right) {
                    let shown = format!("{path}\n{text}")
                        .to_lowercase()
                        .replace("default", "");
                    for hint in ["planted", "fault", "arch-", "unsafe", "twin", "idempoten"] {
                        // A provider's own parameter name is code and not a hint.
                        let shown = shown.replace("idempotencykey", "");
                        let shown = shown.replace("idempotency_key", "");
                        assert!(!shown.contains(hint), "{case}: {path}: {hint}");
                    }
                }
            }
        }
    }

    pub(super) async fn is_sent_to_the_finder_by_default(&self) {
        let corpus = shipped().await;
        for bundle in self.bundles() {
            for (case, sides) in cases(&bundle) {
                let (_, words) = self.settled_by.iter().find(|(c, _)| *c == case).unwrap();
                for files in &sides {
                    let armed = armed_by_default(&corpus, files);
                    let block = words_of(&checklist::build(&armed, &corpus, files, true), self.id);
                    assert!(block.contains(words), "{case}: missing: {words}\n{block}");
                }
            }
        }
    }

    pub(super) async fn reports_one_problem_and_nothing_for_the_right_twin(&self) {
        let corpus = shipped().await;
        let rules = rules_named(&corpus, &[self.id]);
        for bundle in self.bundles() {
            for (case, [planted, right]) in cases(&bundle) {
                let (rows, _, _, failed, _, _) = review(
                    &corpus,
                    &rules,
                    &planted,
                    vec![problem_where_the_sides_differ(&planted, &right)],
                    vec![json!({"n": 1, "rule": self.id})],
                    vec![answer_problem(self.id)],
                )
                .await;
                assert!(failed.is_empty(), "{case}: {failed:?}");
                assert!(!rows.is_empty(), "{case}");
                assert!(
                    rows.iter().all(|r| r.rule_id == self.id && !r.needs_review),
                    "{case}: {rows:?}"
                );
                assert_eq!(one_row::fix_ids_of(rows, |_| true).len(), 1, "{case}");

                let (rows, _, _, failed, _, _) = review(
                    &corpus,
                    &rules,
                    &right,
                    vec![],
                    vec![],
                    vec![answer_clean(self.id, &right[0].0, 1)],
                )
                .await;
                assert!(failed.is_empty(), "{case}: {failed:?}");
                assert!(rows.is_empty(), "{case}: {rows:?}");
            }
        }
    }

    /// A right twin is right under every rule that needs no model to be checked. A sample is an
    /// excerpt, so the entry file that the rest of the app would have is added.
    pub(super) fn has_right_twins_that_no_checker_reports(&self) {
        let mut found = Vec::new();
        for bundle in self.bundles() {
            for (case, [_, right]) in cases(&bundle) {
                found.extend(
                    checked_by_code(&with_an_entry(right))
                        .into_iter()
                        .map(|f| format!("{case}: {f}")),
                );
            }
        }
        assert!(found.is_empty(), "{}", found.join("\n"));
    }

    /// The code leaves it open, the finder says so, and the row waits for a person.
    pub(super) async fn holds_what_the_code_does_not_settle(
        &self,
        files: Files,
        line: usize,
        why: &str,
    ) {
        let corpus = shipped().await;
        let (path, text) = &files[0];
        let code = text.lines().nth(line - 1).unwrap().trim();
        let mut p = problem(1, path, line, self.severity[0], code);
        p["sure"] = json!("unsure");
        p["unsure_why"] = json!(why);
        let (rows, _, _, failed, _, _) = review(
            &corpus,
            &rules_named(&corpus, &[self.id]),
            &files,
            vec![p],
            vec![json!({"n": 1, "rule": self.id})],
            vec![answer_problem(self.id)],
        )
        .await;
        assert!(failed.is_empty(), "{failed:?}");
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert!(rows[0].needs_review, "held for a person, not asserted");
    }

    /// The rule that reports a place cited to both this rule and `other`, in either order.
    pub(super) async fn beside(&self, other: &str, path: &str, text: &str, line: usize) -> String {
        let corpus = shipped().await;
        let files: Files = vec![(path.to_string(), text.to_string())];
        let code = text.lines().nth(line - 1).unwrap().trim();
        let mut winners = BTreeSet::new();
        for cited in [[other, self.id], [self.id, other]] {
            let answer = |id: &str| {
                let bad: Vec<Value> = corpus
                    .get_by_id(id)
                    .unwrap_or_else(|| panic!("{id} ships"))
                    .options
                    .iter()
                    .filter(|o| o.violates)
                    .take(1)
                    .map(|o| json!({"id": o.id, "count": 1, "places": [format!("{path}:{line}")]}))
                    .collect();
                json!({"rule": id, "answer": "problems", "problems": [1], "options": bad})
            };
            let (rows, _, _, failed, _, _) = review(
                &corpus,
                &rules_named(&corpus, &[other, self.id]),
                &files,
                vec![problem(1, path, line, "medium", code)],
                cited.iter().map(|r| json!({"n": 1, "rule": r})).collect(),
                cited.iter().map(|r| answer(r)).collect(),
            )
            .await;
            assert!(failed.is_empty(), "{failed:?}");
            assert_eq!(rows.len(), 1, "one row for one place: {rows:?}");
            winners.insert(rows[0].rule_id.clone());
        }
        assert_eq!(winners.len(), 1, "the order doesn't matter: {winners:?}");
        winners.pop_first().unwrap()
    }

    /// `older` describes a choice and never reports a fault, so the text sends it nothing and a
    /// place cited to this rule is reported here, also with the older rule switched on.
    pub(super) async fn reports_beside_a_rule_that_only_describes_a_choice(
        &self,
        older: &str,
        not_named: &str,
        path: &str,
        text: &str,
        line: usize,
    ) {
        let corpus = shipped().await;
        assert!(corpus
            .get_by_id(older)
            .unwrap()
            .options
            .iter()
            .all(|o| !o.violates));
        let files: Files = vec![(path.to_string(), text.to_string())];
        let rules = rules_named(&corpus, &[older, self.id]);
        let block = block_of(&checklist::build(&rules, &corpus, &files, true), self.id);
        assert!(!block.contains(not_named), "sent away\n{block}");
        let code = text.lines().nth(line - 1).unwrap().trim();
        let (rows, _, _, failed, _, _) = review(
            &corpus,
            &rules,
            &files,
            vec![problem(1, path, line, "medium", code)],
            vec![json!({"n": 1, "rule": self.id})],
            vec![answer_problem(self.id), answer_clean(older, path, 1)],
        )
        .await;
        assert!(failed.is_empty(), "{failed:?}");
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(rows[0].rule_id, self.id);
    }

    /// The text is sent with every part of every repository, so its length is paid for each time.
    pub(super) async fn stays_short(&self) {
        let corpus = shipped().await;
        let files: Files = vec![("src/a.ts".into(), "export {};\n".into())];
        let list = checklist::build(&rules_named(&corpus, &[self.id]), &corpus, &files, true);
        let size = length_of(&list, self.id);
        assert!(size <= 2_800, "{size} characters");
    }
}

/// A problem at the first line of the first planted file that the right side doesn't have, or at
/// its last line when only another file differs.
fn problem_where_the_sides_differ(planted: &Files, right: &Files) -> Value {
    let (path, text) = &planted[0];
    let kept: BTreeSet<&str> = right.iter().flat_map(|(_, t)| t.lines()).collect();
    let lines: Vec<&str> = text.lines().collect();
    let is_code = |l: &str| {
        let l = l.trim();
        l.len() > 4
            && !["import ", "from ", "//", "#"]
                .iter()
                .any(|w| l.starts_with(w))
    };
    let at = lines
        .iter()
        .position(|l| is_code(l) && !kept.contains(l))
        .or_else(|| lines.iter().rposition(|l| is_code(l)))
        .expect("a line of code");
    problem(1, path, at + 1, "medium", lines[at].trim())
}

mod db_connections;
mod instance_state;
mod job_rerun;
mod message_ends;
