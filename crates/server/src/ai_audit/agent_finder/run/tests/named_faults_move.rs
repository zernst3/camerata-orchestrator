//! What the finder's statement that a rule names the very fault does beyond the problem's main place:
//! the engine's row for the whole app, and the problem's further places.

use super::named_faults::{place, RULE};
use super::named_faults_beside_a_default::{
    after_ruling, cites, corpus_with, rule_of, the_rule, told, NAMES, OTHER, TITLE,
};
use super::*;
use crate::ai_audit::agent_finder::reply::{
    FINDER_NAMED_FAULT_CAPTURE, FINDER_RULE_BY_ITSELF_CAPTURE,
};
use crate::onboard::Finding;
use camerata_api_types::audit::RuleConvention;
use camerata_rules::Rule;

const SECOND: &str = "ACME-ZZZ-1";

fn second() -> Rule {
    let mut r = rule_of(NAMES);
    r.id = camerata_rules::bare_rule(SECOND, "universal").id;
    r
}

/// What the finder counted: the listed lines of each way.
fn ways(right: &[usize], wrong: &[usize], fine: &[usize]) -> Value {
    let list = |id: &str, lines: &[usize]| {
        let places: Vec<Value> = lines.iter().map(|&n| place(n)).collect();
        json!({"id": id, "count": lines.len(), "places": places})
    };
    json!([
        list("services", right),
        list("components", wrong),
        list("one-off", fine)
    ])
}

/// One review of the problem on line 2, with its further places, under both rules.
async fn review(
    further: &[usize],
    citations: Vec<Value>,
    first: Value,
    of_second: Value,
) -> (Vec<Finding>, Vec<RuleConvention>, camerata_rules::RuleSet) {
    let mut corpus = corpus_with(rule_of(NAMES));
    corpus.push(second());
    let cited = |rule: &str| citations.iter().any(|c| c["rule"] == rule);
    let answer = |rule: &str, seen: Value| {
        let (answer, problems) = match cited(rule) {
            true => ("problems", json!([1])),
            false => ("clean", json!([])),
        };
        json!({"rule": rule, "answer": answer, "problems": problems, "options": seen})
    };
    let answers = vec![
        answer(RULE, first),
        answer(SECOND, of_second),
        answer_clean(OTHER, "src/a.rs", 1),
    ];
    let mut p = told("critical");
    p["places"] = further.iter().map(|&n| place(n)).collect();
    let agent = ScriptedAgent::new(full_script(
        &[("src/a.rs", 6), ("src/b.rs", 4)],
        vec![p],
        citations,
        answers,
    ));
    let list = [
        the_rule(),
        AuditRule::new(SECOND, "The second rule."),
        AuditRule::new(OTHER, "Check the caller."),
    ];
    let r = run_with(&agent, &repo_files(), &list, &corpus, &options()).await;
    (r.0, r.5.conventions, corpus)
}

/// The rules with a row that says the whole app takes a wrong way.
fn for_the_app(rows: &[Finding]) -> Vec<&str> {
    rows.iter()
        .filter(|f| f.detail.contains("was judged to follow"))
        .map(|f| f.rule_id.as_str())
        .collect()
}

/// The rows of the problem: rule, line and severity, in the order of the lines.
fn of_the_problem(
    rows: &[Finding],
    corpus: &camerata_rules::RuleSet,
) -> Vec<(String, usize, String)> {
    let mut own: Vec<_> = rows
        .iter()
        .filter(|f| f.detail.starts_with(TITLE) && !crate::engine_discard::is_discarded(f))
        .map(|f| {
            let severity = crate::severity_bounds::bounded_severity(f, Some(corpus));
            (f.rule_id.clone(), f.line, severity)
        })
        .collect();
    own.sort_by_key(|r| r.1);
    own
}

/// The rule that each row of the problem would stand under without the statement, as the rows note it
/// for a later rescan.
fn by_itself(rows: &[Finding]) -> Vec<Option<&str>> {
    let own = rows.iter().filter(|f| f.detail.starts_with(TITLE));
    own.map(|f| f.captures.get(FINDER_RULE_BY_ITSELF_CAPTURE))
        .map(|note| note.map(String::as_str))
        .collect()
}

fn marked(rows: &[Finding]) -> Vec<usize> {
    let mut lines: Vec<usize> = rows
        .iter()
        .filter(|f| f.captures.contains_key(FINDER_NAMED_FAULT_CAPTURE))
        .map(|f| f.line)
        .collect();
    lines.sort_unstable();
    lines
}

/// Most of the code takes the wrong way of the second rule. The statement moves one problem to that
/// rule. The other wrong places have no row of their own, so the row for the whole app stays.
#[tokio::test]
async fn a_problem_that_the_statement_moved_does_not_speak_for_the_whole_app() {
    let first = || ways(&[1, 3, 4, 5], &[], &[2]);
    for (wrong, further, expect) in [
        (&[2, 3, 4, 5][..], &[][..], vec![SECOND]),
        (&[2, 3, 4, 5], &[3], vec![SECOND]),
        // Every place is reported, so there is nothing left to say for the app.
        (&[2, 3, 4, 5], &[3, 4, 5], vec![]),
    ] {
        for said in [None, Some(json!(true))] {
            let c = vec![
                cites(RULE, "critical", None),
                cites(SECOND, "critical", said.clone()),
            ];
            let seen = ways(&[], wrong, &[]);
            let (rows, _, corpus) = review(further, c, first(), seen).await;
            assert_eq!(for_the_app(&rows), expect, "{further:?}, {said:?}");
            assert_eq!(by_itself(&rows), vec![Some(RULE); 1 + further.len()]);
            let main = of_the_problem(&rows, &corpus).remove(0);
            let (rule, severity) = match said {
                Some(_) => (SECOND, "critical"),
                None => (RULE, "medium"),
            };
            assert_eq!(main, (rule.into(), 2, severity.into()), "{further:?}");
        }
    }
}

/// The look-alike: the problem stands under the second rule without the statement too. Its row says
/// it already, so there is no row for the whole app, with and without the statement.
#[tokio::test]
async fn a_problem_that_stood_there_anyway_still_speaks_for_the_whole_app() {
    let of = |said| vec![cites(SECOND, "critical", said)];
    for said in [None, Some(json!(true))] {
        let first = ways(&[1, 2, 3], &[], &[]);
        let seen = ways(&[], &[2, 3, 4, 5], &[]);
        let (rows, _, corpus) = review(&[], of(said), first, seen).await;
        assert_eq!(for_the_app(&rows), Vec::<&str>::new());
        let expect = vec![(SECOND.to_string(), 2, "critical".to_string())];
        assert_eq!(of_the_problem(&rows, &corpus), expect);
        assert_eq!(by_itself(&rows), [None], "cited to one rule, nothing moved");
    }
}

/// The other way round: without the statement the problem leaves the first rule, whose accepted way its
/// place uses, for the second one and speaks for the whole app there. The statement keeps it under the
/// first rule. Then nothing under the second rule says that the app breaks it, so its row stays. It
/// goes when the problem reports every place of the wrong way.
#[tokio::test]
async fn a_problem_that_the_statement_kept_leaves_the_row_for_the_whole_app() {
    for (said, further, rule, expect) in [
        (None, &[][..], SECOND, vec![]),
        (Some(json!(true)), &[], RULE, vec![SECOND]),
        (Some(json!(true)), &[3], RULE, vec![SECOND]),
        (Some(json!(true)), &[3, 4, 5], RULE, vec![]),
    ] {
        let c = vec![
            cites(RULE, "critical", said),
            cites(SECOND, "critical", None),
        ];
        let first = ways(&[], &[], &[2, 3, 4, 5]);
        let seen = ways(&[], &[2, 3, 4, 5], &[]);
        let (rows, _, corpus) = review(further, c, first, seen).await;
        let main = of_the_problem(&rows, &corpus).remove(0);
        assert_eq!(main, (rule.to_string(), 2, "critical".to_string()));
        assert_eq!(for_the_app(&rows), expect, "{rule}, {further:?}");
        assert_eq!(by_itself(&rows), vec![Some(SECOND); 1 + further.len()]);
    }
}

/// The app takes the wrong way everywhere, so the place departs from nothing. The problem is a fault
/// without a mark there. With one the place would leave the count of the wrong way, and after a ruling
/// for the right way the engine would ask for it again.
#[tokio::test]
async fn a_place_of_the_wrong_way_that_departs_from_nothing_gets_no_mark() {
    let counted = json!([{"id": "components", "count": 6, "places": []}]);
    for (seen, expect) in [
        (counted, vec![]),
        (ways(&[], &[2, 3, 4, 5], &[]), vec![]),
        // The look-alike: an accepted way everywhere. There the statement needs its mark.
        (ways(&[], &[], &[2, 3, 4, 5]), vec![2]),
    ] {
        let mut texts = vec![];
        for said in [None, Some(json!(true))] {
            let is_said = said.is_some();
            let c = vec![cites(RULE, "critical", said)];
            let clean = ways(&[1, 2, 3], &[], &[]);
            let (rows, records, corpus) = review(&[], c, seen.clone(), clean).await;
            if is_said {
                assert_eq!(marked(&rows), expect, "{seen}");
                let ruled = after_ruling(&rows, &records, "services");
                let own = vec![(RULE.to_string(), 2, "critical".to_string())];
                assert_eq!(of_the_problem(&ruled, &corpus), own, "{seen}");
            }
            let ruled = after_ruling(&rows, &records, "services");
            texts.push(ruled.iter().filter(|f| f.line == 0).count());
        }
        assert_eq!(texts[0], texts[1], "no place is asked for twice: {seen}");
    }
}

/// Each place of a problem is looked at alone. The main place uses the wrong way and needs no mark; a
/// further place that no way lists gets one and is as severe. The other way round the further place at
/// the wrong way gets none, and the engine doesn't ask for that place again.
#[tokio::test]
async fn the_places_of_one_named_fault_have_one_severity() {
    let counted = json!([
        {"id": "services", "count": 9, "places": [place(1), place(4)]},
        {"id": "components", "count": 1, "places": [place(5)]},
        {"id": "one-off", "count": 1, "places": [place(2)]}
    ]);
    for (seen, further, mark) in [
        (ways(&[1, 4, 5], &[2], &[6]), 3, vec![3]),
        (ways(&[1, 4, 5], &[3], &[2]), 3, vec![2]),
        (counted, 5, vec![2]),
    ] {
        let c = vec![cites(RULE, "critical", Some(json!(true)))];
        let clean = ways(&[1, 2, 3], &[], &[]);
        let (rows, records, corpus) = review(&[further], c, seen.clone(), clean).await;
        assert_eq!(marked(&rows), mark, "{seen}");
        let expect = [2, further].map(|line| (RULE.to_string(), line, "critical".to_string()));
        for rows in [rows.clone(), after_ruling(&rows, &records, "services")] {
            assert_eq!(of_the_problem(&rows, &corpus), expect, "{seen}");
        }
    }
}

/// The statement names the second rule, and the place uses that rule's wrong way without being listed.
/// The problem moves there and stands for the one place that was counted.
#[tokio::test]
async fn a_moved_problem_stands_for_a_counted_place_of_the_wrong_way() {
    let c = vec![
        cites(RULE, "critical", None),
        cites(SECOND, "critical", Some(json!(true))),
    ];
    let first = ways(&[1, 3, 4, 5], &[], &[2]);
    let seen = json!([
        {"id": "services", "count": 4, "places": [place(1), place(3), place(4), place(5)]},
        {"id": "components", "count": 1, "places": []}
    ]);
    let (rows, _, corpus) = review(&[], c, first, seen).await;
    let expect = vec![(SECOND.to_string(), 2, "critical".to_string())];
    assert_eq!(of_the_problem(&rows, &corpus), expect);
    let twice = |f: &Finding| f.detail.contains("more place");
    assert!(!rows.iter().any(twice), "{rows:#?}");
}
