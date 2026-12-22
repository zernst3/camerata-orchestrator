//! The AI rules calibration run (#754): every AI rule over the keyed sample app
//! (`acme-ai-sample`) and the no-AI sample app (`acme-no-ai-sample`), with its result pinned.
//!
//! - **Every AI rule is in the run.** The rules come from the corpus's `ai-app` domain, from
//!   every registered checker answering an `AI-APP-` id and from every registered map check
//!   (`ai_app::registry::CHECK_SLOTS`). A rule with no entry in
//!   `tests/fixtures/ai-calibration/expected.json` fails the run, naming the rule, so a new AI
//!   rule cannot land without its planted finding and its quiet twin.
//! - **Each rule holds its key.** Every planted finding fires as a defect at its line, every
//!   undetermined case is a not-assessed row and never a defect, every negative twin is quiet,
//!   no row lands where nothing is planted, every finding's severity is inside the rule's corpus
//!   bounds and the no-AI sample yields no row at all.
//! - **The scan and the gates agree.** The checkers run in the scan's view (every file) and the
//!   gates' view (the pruned interest walk and its named files); the rows must be the same.
//! - **The result is pinned.** Each rule's fires, not-assessed cases, quiet twins, severity
//!   bounds and whether the scan sends it to a model are compared with `expected.json`, so any
//!   drift fails the build.
//!
//! To write `expected.json` again (a rule added or a case planted on purpose), run this test
//! with `CAMERATA_WRITE_AI_CALIBRATION=1`. It writes only when every rule holds its key, so
//! writing can never pin a miss or a false alarm, and it refuses to write when `CI` is set.
//!
//! No model is called: every AI rule is deterministic (owner clarification on #369).

mod ai_calibration;

use std::collections::{BTreeMap, BTreeSet, HashSet};

use ai_calibration::run::{
    cases_outside_the_run, compare_with_pinned, evaluate, evaluate_awaiting, gate_view_rows, judge,
    map_rows, scan_view_rows, views_disagree, Row, AWAITING_EXTRACTOR,
};
use ai_calibration::{
    ai_rules, ai_sample_root, corpus_rules, expected_path, no_ai_sample_root, planted_cases,
    AiRule, Case, CorpusRule, Expect, AI_DOMAIN,
};
use camerata_checks::arch_checker::{all_checkers, checker_applies};
use serde_json::{json, Value};

const WRITE_SWITCH: &str = "CAMERATA_WRITE_AI_CALIBRATION";

/// Every row the AI rules report on the app at `root`, and every failure found while getting
/// them: the two checker views disagreeing, or the map refused.
fn rows_of(root: &std::path::Path, ai_ids: &HashSet<&str>) -> (Vec<Row>, Vec<String>) {
    let corpus_ids: BTreeSet<String> = corpus_rules().into_iter().map(|r| r.id).collect();
    let mut failures = Vec::new();
    let scan = scan_view_rows(root, ai_ids, &corpus_ids);
    let gate = gate_view_rows(root, ai_ids, &corpus_ids);
    failures.extend(views_disagree(&root.display().to_string(), &scan, &gate));
    let mut rows = scan;
    match map_rows(root, &corpus_ids) {
        Ok(map) => rows.extend(map),
        Err(e) => failures.push(e),
    }
    rows.sort();
    (rows, failures)
}

#[test]
fn every_ai_rule_holds_its_calibration_and_the_pinned_result() {
    let rules = ai_rules();
    assert!(
        !rules.is_empty(),
        "the run found no AI rule; the corpus has an ai-app domain"
    );
    let ai_ids: HashSet<&str> = rules.keys().map(String::as_str).collect();
    let cases = planted_cases(&ai_sample_root());
    let (rows, mut failures) = rows_of(&ai_sample_root(), &ai_ids);
    let (no_ai_rows, no_ai_failures) = rows_of(&no_ai_sample_root(), &ai_ids);
    failures.extend(no_ai_failures);

    let (now, judged) = judge(&rules, &cases, &rows, &no_ai_rows);
    failures.extend(judged);

    if std::env::var_os(WRITE_SWITCH).is_some() {
        assert!(
            std::env::var_os("CI").is_none(),
            "{WRITE_SWITCH} is refused when CI is set"
        );
        assert!(
            failures.is_empty(),
            "not written: a rule breaks its calibration, and writing never pins a miss or a \
             false alarm:\n{}",
            failures.join("\n")
        );
        let pinned = json!({ "rules": now });
        std::fs::create_dir_all(expected_path().parent().expect("a folder"))
            .expect("the folder is made");
        std::fs::write(
            expected_path(),
            serde_json::to_string_pretty(&pinned).expect("serializes") + "\n",
        )
        .expect("expected.json is written");
        return;
    }

    // A missing file reads as no entries, so the failure names each rule rather than the file.
    let pinned: Value = std::fs::read_to_string(expected_path())
        .ok()
        .map(|text| serde_json::from_str(&text).expect("expected.json is JSON"))
        .unwrap_or(Value::Null);
    failures.extend(compare_with_pinned(&now, &pinned));
    assert!(
        failures.is_empty(),
        "the AI rules calibration run failed:\n{}",
        failures.join("\n")
    );
}

/// The no-AI sample is a real test, not an empty one: the AI pattern checkers apply to its files
/// (it has JavaScript and TypeScript), so their silence there is read, not skipped.
#[test]
fn the_ai_checkers_read_the_no_ai_sample() {
    let rules = ai_rules();
    let files = ai_calibration::app_files(&no_ai_sample_root());
    let applying = all_checkers()
        .iter()
        .filter(|c| c.rule_ids().iter().any(|id| rules.contains_key(*id)))
        .filter(|c| checker_applies(c.as_ref(), &files))
        .count();
    assert!(applying > 0, "no AI checker applies to acme-no-ai-sample");
}

/// Every rule of the corpus's `ai-app` domain is in the run.
#[test]
fn the_run_holds_every_rule_of_the_ai_app_domain() {
    let rules = ai_rules();
    let domain: Vec<String> = corpus_rules()
        .into_iter()
        .filter(|r| r.domain == AI_DOMAIN)
        .map(|r| r.id)
        .collect();
    assert!(!domain.is_empty(), "the corpus has no ai-app rule");
    for id in domain {
        assert!(rules.contains_key(&id), "{id} is not in the run");
    }
}

fn made_up_rule(id: &str) -> AiRule {
    AiRule {
        id: id.to_string(),
        corpus: Some(CorpusRule {
            id: id.to_string(),
            domain: AI_DOMAIN.to_string(),
            min_severity: Some("high".to_string()),
            max_severity: Some("critical".to_string()),
        }),
        checker: true,
        map_check: false,
    }
}

fn case(id: &str, rule: &str, file: &str, line: usize, expect: Expect) -> Case {
    Case {
        id: id.to_string(),
        rule_id: Some(rule.to_string()),
        file: file.to_string(),
        line,
        expect,
    }
}

fn row(rule: &str, file: &str, line: usize, grade: &str, severity: &str) -> Row {
    Row {
        rule_id: rule.to_string(),
        file: file.to_string(),
        line,
        grade: grade.to_string(),
        severity: severity.to_string(),
        points_to: Vec::new(),
    }
}

/// Fail closed: a rule the run finds with no pinned entry fails, and the failure names it.
#[test]
fn a_rule_with_no_calibration_entry_fails_naming_the_rule() {
    let mut now = BTreeMap::new();
    now.insert("AI-APP-EXAMPLE-NEW-1".to_string(), json!({ "fires": [] }));
    now.insert("AI-APP-EXAMPLE-OLD-1".to_string(), json!({ "fires": [] }));
    let pinned = json!({ "rules": { "AI-APP-EXAMPLE-OLD-1": { "fires": [] } } });
    let failures = compare_with_pinned(&now, &pinned);
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(
        failures[0].starts_with("AI-APP-EXAMPLE-NEW-1: AI rule with no calibration entry"),
        "{failures:?}"
    );
    // No file at all: every rule is named.
    assert_eq!(compare_with_pinned(&now, &Value::Null).len(), 2);
}

/// A drifted entry and a stale one both fail.
#[test]
fn a_drifted_or_stale_entry_fails() {
    let mut now = BTreeMap::new();
    now.insert(
        "AI-APP-EXAMPLE-1".to_string(),
        json!({ "quiet_twins": ["a"] }),
    );
    let pinned = json!({ "rules": {
        "AI-APP-EXAMPLE-1": { "quiet_twins": ["a", "b"] },
        "AI-APP-EXAMPLE-GONE-1": {},
    }});
    let failures = compare_with_pinned(&now, &pinned);
    assert_eq!(failures.len(), 2, "{failures:?}");
    assert!(failures[0].contains("drifted"), "{failures:?}");
    assert!(failures[1].contains("no longer an AI rule"), "{failures:?}");
}

/// A rule with no planted finding or no twin fails, naming the rule.
#[test]
fn a_rule_with_no_fixtures_fails_naming_the_rule() {
    let rule = made_up_rule("AI-APP-EXAMPLE-1");
    let result = evaluate(&rule, &[], &[], &[]);
    assert_eq!(
        result.failures,
        vec![
            "AI-APP-EXAMPLE-1: has no planted finding in acme-ai-sample".to_string(),
            "AI-APP-EXAMPLE-1: has no quiet twin in acme-ai-sample".to_string(),
        ]
    );
}

/// A corpus rule nothing answers fails: it would be sent to a model or never checked.
#[test]
fn a_corpus_rule_with_no_check_fails() {
    let mut rule = made_up_rule("AI-APP-EXAMPLE-1");
    rule.checker = false;
    let result = evaluate(&rule, &[], &[], &[]);
    assert!(
        result.failures[0].contains("no deterministic check answers it"),
        "{:?}",
        result.failures
    );
}

/// A missed fixture, a twin that fires, an unplanted row, a severity out of bounds, a finding on
/// an undetermined case and a row on the no-AI sample are each a failure naming the rule.
#[test]
fn each_miss_and_false_alarm_is_named() {
    let id = "AI-APP-EXAMPLE-1";
    let rule = made_up_rule(id);
    let cases = vec![
        case("fires", id, "a.ts", 3, Expect::Finding),
        case("missed", id, "b.ts", 4, Expect::Finding),
        case("twin", id, "c.ts", 5, Expect::NoFinding),
        case("unsure", id, "d.ts", 6, Expect::NotDetermined),
    ];
    let rows = vec![
        row(id, "a.ts", 3, "defect", "medium"),
        row(id, "c.ts", 5, "defect", "high"),
        row(id, "d.ts", 6, "not_assessed", "info"),
        row(id, "d.ts", 9, "defect", "high"),
    ];
    let no_ai = vec![row(id, "web/src/chat.ts", 2, "defect", "high")];
    let result = evaluate(&rule, &cases, &rows, &no_ai);
    let joined = result.failures.join("\n");
    for expected in [
        "missed its fixture missed at b.ts:4",
        "fired on its twin twin",
        "reported a finding on undetermined case unsure",
        "reported an unplanted row at c.ts:5",
        "reported an unplanted row at d.ts:9",
        "reported severity medium at a.ts:3",
        "on acme-no-ai-sample",
    ] {
        assert!(joined.contains(expected), "{expected}:\n{joined}");
    }
    assert!(
        result.failures.iter().all(|f| f.starts_with(id)),
        "{joined}"
    );
    assert_eq!(result.fires.len(), 1);
    assert_eq!(result.not_assessed.len(), 1);
    assert!(result.quiet_twins.is_empty());
}

/// A rule that holds every case reports no failure, and lists what it did.
#[test]
fn a_rule_that_holds_its_key_passes() {
    let id = "AI-APP-EXAMPLE-1";
    let rule = made_up_rule(id);
    let cases = vec![
        case("fires", id, "a.ts", 3, Expect::Finding),
        case("twin", id, "c.ts", 5, Expect::NoFinding),
        case("unsure", id, "d.ts", 6, Expect::NotDetermined),
    ];
    let rows = vec![
        row(id, "a.ts", 3, "defect", "critical"),
        row(id, "d.ts", 6, "not_determined", ""),
        row("AI-APP-OTHER-1", "c.ts", 5, "defect", "high"),
    ];
    let result = evaluate(&rule, &cases, &rows, &[]);
    assert!(result.failures.is_empty(), "{:?}", result.failures);
    assert_eq!(result.quiet_twins, vec!["twin".to_string()]);
}

/// The scan's view and the gates' view must report the same rows; a difference fails, naming
/// the app.
#[test]
fn views_that_disagree_fail() {
    let id = "AI-APP-EXAMPLE-1";
    let scan = vec![row(id, "a.ts", 3, "defect", "high")];
    assert!(views_disagree("acme-x", &scan, &scan).is_none());
    let failure = views_disagree("acme-x", &scan, &[]).expect("a failure");
    assert!(
        failure.starts_with("acme-x: the scan's view and the gates' view disagree"),
        "{failure}"
    );
}

/// A planted case is answered by exactly one row of its rule: a second row at a planted line
/// (the switch and the key reported twice on one line, say) fails, naming the case.
#[test]
fn a_second_row_at_a_planted_line_fails() {
    let id = "AI-APP-EXAMPLE-1";
    let rule = made_up_rule(id);
    let cases = vec![
        case("fires", id, "a.ts", 3, Expect::Finding),
        case("twin", id, "c.ts", 5, Expect::NoFinding),
        case("unsure", id, "d.ts", 6, Expect::NotDetermined),
    ];
    let rows = vec![
        row(id, "a.ts", 3, "defect", "high"),
        row(id, "a.ts", 3, "defect", "critical"),
        row(id, "d.ts", 6, "not_assessed", "info"),
        row(id, "d.ts", 6, "not_assessed", "info"),
    ];
    let result = evaluate(&rule, &cases, &rows, &[]);
    let joined = result.failures.join("\n");
    assert!(
        joined.contains("AI-APP-EXAMPLE-1: reported 2 rows on its fixture fires at a.ts:3"),
        "{joined}"
    );
    assert!(
        joined.contains(
            "AI-APP-EXAMPLE-1: reported 2 rows on its undetermined case unsure at d.ts:6"
        ),
        "{joined}"
    );
}

/// A key case naming a rule that is not in the run fails, naming the case and the rule.
#[test]
fn a_key_case_naming_a_rule_outside_the_run_fails() {
    let cases = vec![
        case(
            "typo-case",
            "AI-APP-EXAMPLE-TYPO-1",
            "a.ts",
            3,
            Expect::Finding,
        ),
        Case {
            id: "entry-case".to_string(),
            rule_id: None,
            file: "b.ts".to_string(),
            line: 1,
            expect: Expect::Entry,
        },
    ];
    let failures = cases_outside_the_run(&cases, &BTreeMap::new());
    assert_eq!(
        failures,
        vec![
            "typo-case: names rule AI-APP-EXAMPLE-TYPO-1, which is not an AI rule in this build"
                .to_string()
        ]
    );
    let mut rules = BTreeMap::new();
    rules.insert(
        "AI-APP-EXAMPLE-TYPO-1".to_string(),
        made_up_rule("AI-APP-EXAMPLE-TYPO-1"),
    );
    assert!(cases_outside_the_run(&cases, &rules).is_empty());
    // The run itself judges the key: the case fails there too, and so the write switch refuses.
    let (_, failures) = judge(&BTreeMap::new(), &cases, &[], &[]);
    assert_eq!(
        failures,
        vec![
            "typo-case: names rule AI-APP-EXAMPLE-TYPO-1, which is not an AI rule in this build"
                .to_string()
        ]
    );
}

/// The run carries each rule's own failures, and pins an entry for every rule it judges.
#[test]
fn the_run_carries_each_rules_failures() {
    let mut rules = BTreeMap::new();
    rules.insert(
        "AI-APP-EXAMPLE-1".to_string(),
        made_up_rule("AI-APP-EXAMPLE-1"),
    );
    let (now, failures) = judge(&rules, &[], &[], &[]);
    assert!(now.contains_key("AI-APP-EXAMPLE-1"), "{now:?}");
    assert_eq!(
        failures,
        vec![
            "AI-APP-EXAMPLE-1: has no planted finding in acme-ai-sample".to_string(),
            "AI-APP-EXAMPLE-1: has no quiet twin in acme-ai-sample".to_string(),
        ]
    );
}

/// A map check's case whose fact no extractor fills yet waits: a coverage note in its file and no
/// finding is honest, silence fails, a finding fails and a case that holds its key must leave the
/// list.
#[test]
fn a_case_waiting_for_its_extractor_is_noted_and_never_silent() {
    let id = "AI-APP-EXAMPLE-1";
    let mut rule = made_up_rule(id);
    rule.checker = false;
    rule.map_check = true;
    let cases = vec![
        case("fires", id, "a.ts", 3, Expect::Finding),
        case("twin", id, "c.ts", 5, Expect::NoFinding),
    ];
    let waiting = [("fires", 7), ("twin", 7)];
    let judged = |rows: &[Row]| evaluate_awaiting(&rule, &cases, rows, &[], &waiting);

    let noted = judged(&[
        row(id, "a.ts", 8, "not_determined", ""),
        row(id, "c.ts", 9, "not_determined", ""),
        row(id, "z.ts", 1, "not_determined", ""),
    ]);
    assert!(noted.failures.is_empty(), "{:?}", noted.failures);
    assert_eq!(
        noted.awaiting,
        vec![("fires".to_string(), 7), ("twin".to_string(), 7)]
    );
    assert_eq!(noted.other_notes, vec!["a.ts:8", "c.ts:9", "z.ts:1"]);

    let settled = judged(&[row(id, "a.ts", 3, "defect", "high")]).failures;
    assert_eq!(settled.len(), 2, "{settled:?}");
    assert!(settled
        .iter()
        .all(|f| f.contains("AWAITING_EXTRACTOR (#7)")));

    let elsewhere = judged(&[
        row(id, "a.ts", 8, "defect", "high"),
        row(id, "c.ts", 9, "not_determined", ""),
    ])
    .failures
    .join("\n");
    assert!(elsewhere.contains("silent on fires"), "{elsewhere}");
    assert!(elsewhere.contains("unplanted row at a.ts:8"), "{elsewhere}");
}

/// A coverage note where nothing is planted is pinned for a map check only; an undecided row of a
/// pattern checker there is still a failure.
#[test]
fn an_unplanted_coverage_note_is_pinned_for_a_map_check_only() {
    let id = "AI-APP-EXAMPLE-1";
    let mut rule = made_up_rule(id);
    let rows = [row(id, "z.ts", 1, "not_determined", "")];
    let failures = evaluate(&rule, &[], &rows, &[]).failures.join("\n");
    assert!(failures.contains("unplanted row at z.ts:1"), "{failures}");
    rule.map_check = true;
    let result = evaluate(&rule, &[], &rows, &[]);
    assert_eq!(result.other_notes, vec!["z.ts:1"]);
    assert!(!result.failures.join("\n").contains("unplanted"));
}

/// Every case on the waiting list is a rule case of a map check in the key.
#[test]
fn the_waiting_list_names_map_check_cases_of_the_key() {
    let rules = ai_rules();
    let cases = planted_cases(&ai_sample_root());
    for (id, _) in AWAITING_EXTRACTOR {
        let rule = cases
            .iter()
            .find(|c| c.id == *id)
            .and_then(|c| c.rule_id.as_deref())
            .unwrap_or_else(|| panic!("{id} is not a rule case of the key"));
        assert!(rules[rule].map_check, "{id}: {rule} is no map check");
    }
}
