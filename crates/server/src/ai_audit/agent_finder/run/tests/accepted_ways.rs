//! Notes at accepted ways: under a rule that describes a choice, a place that uses another accepted
//! way than the rule's default is right when nobody chose the default and most of the code does not
//! follow it. Everything else keeps its row: a way that is always wrong, a way that has a limit, a
//! departure from what most of the code does or from a way that a person chose.

use super::*;
use crate::onboard::Finding;
use camerata_api_types::audit::{PlaceStatus, StandardSource};
use camerata_rules::{RuleKind, RuleOption};

const RULE: &str = "ACME-LOGIN-CHECK-1";

fn way(id: &str, violates: bool) -> RuleOption {
    RuleOption {
        id: id.into(),
        label: format!("way {id}"),
        directive: format!("Check the login the {id} way."),
        why: "w".into(),
        remediation: None,
        finding_headline: None,
        finding_detail: None,
        escalation: None,
        effort: None,
        violates,
    }
}

/// A rule about login checks: two accepted ways beside the default, and no check at all, which is
/// always wrong.
fn corpus_of(kind: RuleKind) -> camerata_rules::RuleSet {
    let mut set = camerata_rules::RuleSet::default();
    let mut r = camerata_rules::bare_rule(RULE, "universal");
    r.options = vec![
        way("central", false),
        way("per-route", false),
        way("proxy", false),
        way("none", true),
    ];
    r.default_option = Some("central".into());
    r.kind = Some(kind);
    set.push(r);
    set
}

fn at(line: usize) -> Value {
    json!({"path": "src/a.rs", "line": line})
}

/// Three places of the default, two of another accepted way and one with no check at all.
fn a_mix_with_a_fault() -> Value {
    json!([
        {"id": "central", "count": 3, "places": [at(1), at(2), at(3)]},
        {"id": "per-route", "count": 2, "places": [at(4), at(5)]},
        {"id": "none", "count": 1, "places": [at(6)]}
    ])
}

/// Three places of the default and three of two other accepted ways.
fn a_mix_of_accepted_ways() -> Value {
    json!([
        {"id": "central", "count": 3, "places": [at(1), at(2), at(3)]},
        {"id": "per-route", "count": 2, "places": [at(4), at(5)]},
        {"id": "proxy", "count": 1, "places": [at(6)]}
    ])
}

async fn inspect(kind: RuleKind, seen: Value, chosen: Option<&str>) -> FinderResult {
    let agent = ScriptedAgent::new(full_script(
        &[("src/a.rs", 6), ("src/b.rs", 4)],
        vec![],
        vec![],
        vec![json!({"rule": RULE, "answer": "clean", "places": [at(1)], "options": seen})],
    ));
    let mut opts = options();
    if let Some(way) = chosen {
        opts.chosen_options.insert(RULE.into(), way.into());
    }
    let directive = format!("Check the login the {} way.", chosen.unwrap_or("central"));
    let rules = [AuditRule::new(RULE, directive)];
    run_with(&agent, &repo_files(), &rules, &corpus_of(kind), &opts).await
}

/// The lines of the rows that say a place departs.
fn departing(rows: &[Finding]) -> Vec<usize> {
    lines_of(rows, |k| matches!(k, FindingKind::Deviation(_)))
}

/// The lines of the rows that say a place is wrong: the way it uses is always wrong, so it is a
/// fault and no difference in style.
fn wrong(rows: &[Finding]) -> Vec<usize> {
    lines_of(rows, |k| matches!(k, FindingKind::Defect))
}

fn lines_of(rows: &[Finding], is: fn(&FindingKind) -> bool) -> Vec<usize> {
    let mut lines: Vec<usize> = rows
        .iter()
        .filter(|f| f.rule_id == RULE && f.kind.as_ref().is_some_and(is))
        .map(|f| f.line)
        .collect();
    lines.sort_unstable();
    lines
}

#[tokio::test]
async fn a_place_with_another_accepted_way_gets_no_note_when_only_the_default_speaks_against_it() {
    let r = inspect(RuleKind::DecisionWithFloor, a_mix_with_a_fault(), None).await;
    let c = &r.5.conventions[0];
    assert_eq!(c.standard.source, StandardSource::RuleDefault);
    // The place with no login check stays. It is the security weakness of the rule.
    assert_eq!(wrong(&r.0), vec![6], "{:?}", r.0);
    assert!(departing(&r.0).is_empty(), "{:?}", r.0);
    // The record still knows where the other way is used.
    let other = c.options.iter().find(|o| o.option_id == "per-route");
    let other = other.expect("the other way");
    assert_eq!((other.count, other.places.len()), (Some(2), 2));
    assert!(other
        .places
        .iter()
        .all(|p| p.status == PlaceStatus::Departs && p.checked));
}

/// The report says how the code does it, in numbers, and never that the default is followed.
#[tokio::test]
async fn a_mix_of_accepted_ways_is_one_row_that_names_the_ways() {
    let r = inspect(RuleKind::DecisionWithFloor, a_mix_of_accepted_ways(), None).await;
    assert_eq!(kinds_of(&r.0, RULE), vec!["no_convention"], "{:?}", r.0);
    let row = r.0.iter().find(|f| f.rule_id == RULE).unwrap();
    let Some(FindingKind::NoConvention(kind)) = &row.kind else {
        panic!("{row:?}");
    };
    let used: Vec<(&str, Option<usize>)> = kind
        .observed_options
        .iter()
        .map(|o| (o.option_id.as_str(), o.sites))
        .collect();
    assert_eq!(
        used,
        vec![
            ("central", Some(3)),
            ("per-route", Some(2)),
            ("proxy", Some(1))
        ]
    );
    assert!(row.detail.contains("6 places checked"), "{}", row.detail);
    assert!(!row.detail.contains("follows"), "{}", row.detail);
}

/// Places that were counted and not listed make one row with no location. It goes for an accepted
/// way and stays for a way that is always wrong.
#[tokio::test]
async fn counted_places_follow_the_same_line() {
    for (id, expect) in [("per-route", 0), ("none", 1)] {
        let seen = json!([
            {"id": "central", "count": 3, "places": [at(1)]},
            {"id": id, "count": 4, "places": []}
        ]);
        let r = inspect(RuleKind::DecisionWithFloor, seen, None).await;
        assert_eq!(wrong(&r.0).len(), expect, "{id}: {:?}", r.0);
        assert!(departing(&r.0).is_empty(), "{id}: {:?}", r.0);
    }
}

#[tokio::test]
async fn a_departure_from_what_most_of_the_code_does_stays() {
    let seen = json!([
        {"id": "per-route", "count": 5, "places": [at(1), at(2)]},
        {"id": "proxy", "count": 1, "places": [at(6)]}
    ]);
    let r = inspect(RuleKind::DecisionWithFloor, seen, None).await;
    assert_eq!(r.5.conventions[0].standard.source, StandardSource::Observed);
    assert_eq!(departing(&r.0), vec![6]);
    let row = r.0.iter().find(|f| f.line == 6).unwrap();
    assert_eq!(row.severity, "low");
    assert_eq!(
        row.detail,
        "This place uses \"way proxy\". Most of the code follows \"way per-route\"."
    );
}

#[tokio::test]
async fn a_departure_from_a_way_the_project_chose_stays() {
    let r = inspect(
        RuleKind::DecisionWithFloor,
        a_mix_of_accepted_ways(),
        Some("per-route"),
    )
    .await;
    assert_eq!(
        r.5.conventions[0].standard.source,
        StandardSource::EarlierChoice
    );
    assert_eq!(departing(&r.0), vec![1, 2, 3, 6], "{:?}", r.0);
}

/// A reviewer who accepts the default chose it, so the places come back as departures.
#[tokio::test]
async fn a_reviewer_who_accepts_the_default_gets_the_departures() {
    use camerata_api_types::decisions::{StandardChoice, StandardRuling};
    let r = inspect(RuleKind::DecisionWithFloor, a_mix_with_a_fault(), None).await;
    let (mut rows, mut records) = (r.0, r.5.conventions);
    let ruling = StandardRuling {
        id: "r1".into(),
        repo: REPO.into(),
        rule_id: RULE.into(),
        choice: StandardChoice::Accept {
            option_id: "central".into(),
        },
        reason: String::new(),
        decided_by: "a reviewer".into(),
        decided_at: "2026-01-02T03:04:05Z".into(),
        run_id: "run-1".into(),
        engine_version: "e1".into(),
        revoked_at: None,
    };
    crate::conventions::resolve(&mut rows, &mut records, &[ruling]);
    assert_eq!(departing(&rows), vec![4, 5], "{rows:?}");
    assert_eq!(wrong(&rows), vec![6], "{rows:?}");
}

/// A rule with no right way of its own and a mix in the code has no standard. The place that is always
/// wrong has its row all the same, beside the one row that names the ways, and every later ruling
/// leaves it there.
#[tokio::test]
async fn a_place_that_is_always_wrong_has_a_row_without_a_standard_and_under_every_ruling() {
    use camerata_api_types::decisions::{StandardChoice, StandardRuling};
    let r = inspect(RuleKind::Decision, a_mix_with_a_fault(), None).await;
    let (mut rows, mut records) = (r.0, r.5.conventions);
    assert_eq!(records[0].standard.option_id, None);
    assert_eq!(wrong(&rows), vec![6], "{rows:?}");
    assert!(departing(&rows).is_empty(), "{rows:?}");
    assert!(!rows.iter().any(crate::engine_discard::is_discarded));
    let told = rows.iter().find(|f| f.line == 6).unwrap().detail.clone();
    assert_eq!(
        told,
        "This place uses \"way none\". That is a fault in every app, whatever the rest of the code \
         does."
    );
    assert!(kinds_of(&rows, RULE).contains(&"no_convention"), "{rows:?}");
    let accept = |id: &str| StandardChoice::Accept {
        option_id: id.into(),
    };
    for (n, (choice, others)) in [
        (StandardChoice::LeaveToClient, vec![]),
        (accept("central"), vec![4, 5]),
        (accept("per-route"), vec![1, 2, 3]),
        (StandardChoice::LeaveToClient, vec![]),
    ]
    .into_iter()
    .enumerate()
    {
        let ruling = StandardRuling {
            id: format!("r{n}"),
            repo: REPO.into(),
            rule_id: RULE.into(),
            choice,
            reason: String::new(),
            decided_by: "a reviewer".into(),
            decided_at: "2026-01-02T03:04:05Z".into(),
            run_id: "run-1".into(),
            engine_version: "e1".into(),
            revoked_at: None,
        };
        crate::conventions::resolve(&mut rows, &mut records, &[ruling]);
        assert_eq!(wrong(&rows), vec![6], "ruling {n}: {rows:?}");
        assert_eq!(departing(&rows), others, "ruling {n}: {rows:?}");
    }
}

/// A problem that the agent filed under another rule and cited to this one stands at the place that
/// is always wrong. It is the one row there, asserted, as severe as the agent rated it by the texts.
#[tokio::test]
async fn a_problem_of_another_rule_at_a_wrong_place_is_the_only_row_there() {
    for rated in ["low", "medium", "critical"] {
        let mut corpus = camerata_rules::RuleSet::default();
        for mut rule in corpus_of(RuleKind::DecisionWithFloor).iter().cloned() {
            rule.options[1].directive = "Check it. It is high for a payment, low otherwise.".into();
            rule.max_severity = Some("high".into());
            corpus.push(rule);
        }
        corpus.push(camerata_rules::bare_rule("SEC-TWO-1", "universal"));
        let mut p = problem(1, "src/a.rs", 6, rated, "fn item_6() { run(6); }");
        p["title"] = json!("Anyone can cancel an order");
        let agent = ScriptedAgent::new(full_script(
            &[("src/a.rs", 6), ("src/b.rs", 4)],
            vec![p],
            vec![],
            vec![
                json!({"rule": RULE, "answer": "problems", "problems": [1],
                       "options": a_mix_with_a_fault()}),
                json!({"rule": "SEC-TWO-1", "answer": "problems", "problems": [1]}),
            ],
        ));
        let rules = [
            AuditRule::new(RULE, "Check the login the central way."),
            AuditRule::new("SEC-TWO-1", "Check the caller."),
        ];
        let rows = run_with(&agent, &repo_files(), &rules, &corpus, &options())
            .await
            .0;
        let there: Vec<_> = rows.iter().filter(|f| f.line == 6).collect();
        assert_eq!(there.len(), 1, "{rated}: {there:?}");
        assert_eq!(there[0].rule_id, "SEC-TWO-1", "{rated}: {there:?}");
        assert_eq!(there[0].severity, rated, "{rated}: {there:?}");
        assert!(!there[0].needs_review, "{rated}: {there:?}");
        assert!(there[0].detail.contains("Anyone can cancel an order"));
        assert!(there[0].also_matches.contains(&RULE.to_string()));
    }
}

/// The agent quotes the place that is always wrong and names a line near it. Lines of a model drift,
/// so the quote decides: the place has one row, the agent's own, with the severity it gave.
#[tokio::test]
async fn a_problem_whose_line_is_off_is_the_only_row_at_the_wrong_place() {
    for (line, filed_under, rated) in [
        (5, RULE, "low"),
        (4, RULE, "medium"),
        (5, "SEC-TWO-1", "low"),
        (4, "SEC-TWO-1", "critical"),
    ] {
        let what = format!("line {line}, {filed_under}, {rated}");
        let mut corpus = corpus_of(RuleKind::DecisionWithFloor);
        corpus.push(camerata_rules::bare_rule("SEC-TWO-1", "universal"));
        let mut p = problem(1, "src/a.rs", line, rated, "fn item_6() { run(6); }");
        p["title"] = json!("Anyone can cancel an order");
        let of_the_other = if filed_under == RULE {
            json!({"rule": "SEC-TWO-1", "answer": "clean", "places": [at(1)]})
        } else {
            json!({"rule": "SEC-TWO-1", "answer": "problems", "problems": [1]})
        };
        let agent = ScriptedAgent::new(full_script(
            &[("src/a.rs", 6), ("src/b.rs", 4)],
            vec![p],
            vec![],
            vec![
                json!({"rule": RULE, "answer": "problems", "problems": [1],
                       "options": a_mix_with_a_fault()}),
                of_the_other,
            ],
        ));
        let rules = [
            AuditRule::new(RULE, "Check the login the central way."),
            AuditRule::new("SEC-TWO-1", "Check the caller."),
        ];
        let rows = run_with(&agent, &repo_files(), &rules, &corpus, &options())
            .await
            .0;
        let there: Vec<_> = rows.iter().filter(|f| f.line == 6).collect();
        assert_eq!(there.len(), 1, "{what}: {there:?}");
        assert_eq!(there[0].severity, rated, "{what}: {there:?}");
        assert!(!there[0].needs_review, "{what}: {there:?}");
        assert!(there[0].detail.contains("Anyone can cancel an order"));
        assert!(rows.iter().all(|f| f.line != line), "{what}: {rows:?}");
    }
}

/// Most of the code takes the way that is always wrong, and the one problem of the agent is filed under
/// another rule. The report still says that the way is used at the other places.
#[tokio::test]
async fn a_problem_of_another_rule_does_not_hide_that_the_whole_app_is_wrong() {
    // The wrong places of the app, and the line of the row that speaks for all of them.
    for (places, expect) in [(vec![3, 4, 5, 6], vec![4]), (vec![3], vec![])] {
        let listed: Vec<Value> = places.iter().map(|line| at(*line)).collect();
        let seen = json!([{"id": "none", "count": places.len(), "places": listed}]);
        let mut corpus = corpus_of(RuleKind::DecisionWithFloor);
        // The other rule makes the problem more severe, so it is filed there.
        let mut second = camerata_rules::bare_rule("SEC-TWO-1", "universal");
        second.min_severity = Some("high".into());
        corpus.push(second);
        let mut p = problem(1, "src/a.rs", 3, "medium", "fn item_3() { run(3); }");
        p["title"] = json!("Anyone can cancel an order");
        let agent = ScriptedAgent::new(full_script(
            &[("src/a.rs", 6), ("src/b.rs", 4)],
            vec![p],
            vec![],
            vec![
                json!({"rule": RULE, "answer": "problems", "problems": [1],
                       "options": seen}),
                json!({"rule": "SEC-TWO-1", "answer": "problems", "problems": [1]}),
            ],
        ));
        let rules = [
            AuditRule::new(RULE, "Check the login the central way."),
            AuditRule::new("SEC-TWO-1", "Check the caller."),
        ];
        let rows = run_with(&agent, &repo_files(), &rules, &corpus, &options())
            .await
            .0;
        assert_eq!(rows.iter().filter(|f| f.line == 3).count(), 1, "{rows:?}");
        assert_eq!(wrong(&rows), expect, "{rows:?}");
    }
}

/// Most of the app takes the wrong way and nobody looked at how serious the places are. When the text
/// of the rule names more than one severity, the row for the whole app waits for a person. It stays in
/// the table and keeps its severity.
#[tokio::test]
async fn the_row_for_the_app_waits_when_the_text_of_its_rule_names_several_severities() {
    let (library, _) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    let expected = [
        // Limits that are missing only on uploads by the staff are low.
        ("ARCH-REQUEST-LIMITS-1", "src/a.rs", true),
        // An ordinary database query in an async function is medium.
        ("PYTHON-NO-BLOCKING-IO-ASYNC-1", "src/a.py", true),
        // These name high and nothing else.
        ("ARCH-WORKFLOW-ONE-PATH-1", "src/a.rs", false),
        ("CICD-PRIVILEGED-DEPLOY-GATE-1", "src/a.rs", false),
    ];
    let mut found = Vec::new();
    for (rule, file, _) in expected {
        let real = library.get_by_id(rule).expect(rule).clone();
        let wrong_way = real.options.iter().find(|o| o.violates).expect(rule);
        let at = |line: usize| json!({"path": file, "line": line});
        let seen = json!([{"id": wrong_way.id, "count": 3, "places": [at(3), at(4), at(5)]}]);
        let directive = real.options[0].directive.clone();
        let mut corpus = camerata_rules::RuleSet::default();
        corpus.push(real);
        let agent = ScriptedAgent::new(full_script(
            &[(file, 6), ("src/b.rs", 4)],
            vec![],
            vec![],
            vec![json!({"rule": rule, "answer": "clean", "places": [at(1)], "options": seen})],
        ));
        let rules = [AuditRule::new(rule, directive)];
        let mut files = repo_files();
        files[0].0 = file.to_string();
        let rows = run_with(&agent, &files, &rules, &corpus, &options())
            .await
            .0;
        let faults: Vec<&Finding> = (rows.iter())
            .filter(|f| f.kind == Some(FindingKind::Defect))
            .collect();
        let [row] = faults[..] else {
            panic!("{rule}: {rows:?}");
        };
        assert_eq!((row.line, row.severity.as_str()), (3, "high"), "{rule}");
        let why = row
            .captures
            .get(crate::ai_audit::agent_finder::reply::FINDER_UNSURE_WHY_CAPTURE);
        assert_eq!(why.is_some(), row.needs_review, "{rule}: {why:?}");
        found.push((rule, file, row.needs_review));
    }
    assert_eq!(found, expected);
}

/// The agent says that the place only uses another way, and it cites the problem to the rule on the
/// choice and to one that names a fault. The two contradict each other, so a person decides.
#[tokio::test]
async fn a_mere_other_way_is_no_asserted_fault_under_a_second_rule() {
    for (says_so, held) in [(true, true), (false, false)] {
        for cited_first in [RULE, "SEC-TWO-1"] {
            let mut corpus = corpus_of(RuleKind::Decision);
            let mut second = camerata_rules::bare_rule("SEC-TWO-1", "universal");
            second.min_severity = Some("medium".into());
            corpus.push(second);
            let mut p = problem(1, "src/a.rs", 4, "low", "fn item_4() { run(4); }");
            p["label"] = json!(cited_first);
            p["title"] = json!("The route checks the login itself");
            p["only_another_way"] = json!(says_so);
            let agent = ScriptedAgent::new(full_script(
                &[("src/a.rs", 6), ("src/b.rs", 4)],
                vec![p],
                vec![],
                vec![
                    json!({"rule": RULE, "answer": "problems", "problems": [1],
                           "options": a_mix_of_accepted_ways()}),
                    json!({"rule": "SEC-TWO-1", "answer": "problems", "problems": [1]}),
                ],
            ));
            let rules = [
                AuditRule::new(RULE, "Check the login the central way."),
                AuditRule::new("SEC-TWO-1", "Check the caller."),
            ];
            let rows = run_with(&agent, &repo_files(), &rules, &corpus, &options())
                .await
                .0;
            let row = rows.iter().find(|f| f.rule_id == "SEC-TWO-1");
            let row = row.unwrap_or_else(|| panic!("{cited_first}: {rows:?}"));
            assert_eq!(row.needs_review, held, "{cited_first}: {row:?}");
        }
    }
}

/// A rule with one right way and exceptions is no choice: its default is what the library says is
/// right, so a place that does it otherwise keeps its row.
#[tokio::test]
async fn a_rule_with_one_right_way_keeps_its_rows() {
    let r = inspect(RuleKind::DefaultWithExceptions, a_mix_with_a_fault(), None).await;
    assert_eq!(departing(&r.0), vec![4, 5], "{:?}", r.0);
    assert_eq!(wrong(&r.0), vec![6], "{:?}", r.0);
}

/// Before and after, side by side: the only rows that go are the low notes at accepted ways.
#[tokio::test]
async fn nothing_but_the_low_notes_at_accepted_ways_goes() {
    let r = inspect(RuleKind::DecisionWithFloor, a_mix_with_a_fault(), None).await;
    let c = &r.5.conventions[0];
    let before = crate::conventions::departure_rows(c, &[]);
    assert_eq!(before.len(), 3);
    for row in before {
        let kept =
            r.0.iter()
                .any(|f| f.rule_id == RULE && f.line == row.line && f.snippet == row.snippet);
        let note_at_an_accepted_way = [4, 5].contains(&row.line);
        assert_eq!(kept, !note_at_an_accepted_way, "{row:?}");
        assert_eq!(row.severity, "low");
    }
}

/// A problem of another rule covers accepted places and one that is always wrong. The row for the
/// accepted ones goes, the always wrong place keeps one, at its own line.
#[tokio::test]
async fn a_place_that_is_always_wrong_keeps_its_row_beside_accepted_ones() {
    let mut long = problem(1, "src/a.rs", 4, "medium", "fn item_4() { run(4); }");
    long["end_line"] = json!(6);
    long["title"] = json!("The routes are long");
    for (chosen, expect) in [(None, vec![]), (Some("proxy"), vec![1, 2, 3, 4])] {
        let agent = ScriptedAgent::new(full_script(
            &[("src/a.rs", 6), ("src/b.rs", 4)],
            vec![long.clone()],
            vec![],
            vec![
                json!({"rule": RULE, "answer": "problems", "problems": [1],
                       "options": a_mix_with_a_fault()}),
                json!({"rule": "SEC-TWO-1", "answer": "problems", "problems": [1]}),
            ],
        ));
        let mut opts = options();
        if let Some(way) = chosen {
            opts.chosen_options.insert(RULE.into(), way.into());
        }
        let rules = [
            AuditRule::new(
                RULE,
                format!("Check the login the {} way.", chosen.unwrap_or("central")),
            ),
            AuditRule::new("SEC-TWO-1", "Check the caller."),
        ];
        // The plain rule is the stricter one, so the problem stands under it.
        let mut corpus = camerata_rules::RuleSet::default();
        for mut rule in corpus_of(RuleKind::DecisionWithFloor).iter().cloned() {
            rule.max_severity = Some("medium".into());
            corpus.push(rule);
        }
        corpus.push(camerata_rules::bare_rule("SEC-TWO-1", "universal"));
        let rows = run_with(&agent, &repo_files(), &rules, &corpus, &opts)
            .await
            .0;
        assert!(
            rows.iter().any(|f| f.rule_id == "SEC-TWO-1" && f.line == 4),
            "{rows:?}"
        );
        assert_eq!(departing(&rows), expect, "{chosen:?}: {rows:?}");
        assert_eq!(wrong(&rows), vec![6], "{chosen:?}: {rows:?}");
        let wrong = rows.iter().find(|f| f.rule_id == RULE && f.line == 6);
        let wrong = wrong.expect("the always wrong place");
        assert_eq!(wrong.snippet, "fn item_6() { run(6); }");
        assert!(wrong.detail.contains("way none"), "{}", wrong.detail);
    }
}

/// The row of the count at a place that is always wrong starts at the highest severity that the
/// rule's text names, as far as the rule allows it, and waits for a person. The case that is rated
/// often stands beside an accepted way.
#[tokio::test]
async fn the_row_at_an_always_wrong_place_starts_at_the_highest_severity_of_the_text() {
    for (max, severity) in [(None, "high"), (Some("medium"), "medium")] {
        let mut corpus = camerata_rules::RuleSet::default();
        for mut rule in corpus_of(RuleKind::DecisionWithFloor).iter().cloned() {
            rule.options[1].directive = "Check it. It is high for a payment, low otherwise.".into();
            rule.max_severity = max.map(str::to_string);
            corpus.push(rule);
        }
        let agent = ScriptedAgent::new(full_script(
            &[("src/a.rs", 6), ("src/b.rs", 4)],
            vec![],
            vec![],
            vec![json!({"rule": RULE, "answer": "clean", "places": [at(1)],
                       "options": a_mix_with_a_fault()})],
        ));
        let rules = [AuditRule::new(RULE, "Check the login the central way.")];
        let result = run_with(&agent, &repo_files(), &rules, &corpus, &options()).await;
        let row = result
            .0
            .iter()
            .find(|f| f.rule_id == RULE && f.line == 6)
            .expect("the place that is always wrong");
        assert_eq!(row.severity, severity, "{row:?}");
        assert!(!matches!(row.kind, Some(FindingKind::Deviation(_))));
        assert!(row.needs_review, "{row:?}");
    }
}

/// A way with a limit is not right wherever it is used, so its places keep their rows under a rule's
/// default as well.
#[test]
fn a_way_with_a_limit_keeps_its_row_under_a_default() {
    const POOL: &str = "RUST-SQLX-CONNECTION-POOL-SIZED-1";
    const LIMITED: &str = "create-connection-per-query";
    let option = |id: &str, line: usize| camerata_api_types::audit::OptionCensus {
        option_id: id.into(),
        label: format!("way {id}"),
        violates: false,
        count: Some(1),
        places: vec![camerata_api_types::audit::CensusPlace {
            path: "src/a.rs".into(),
            line,
            text: format!("fn item_{line}() {{ run({line}); }}"),
            checked: true,
            ..Default::default()
        }],
    };
    let c = camerata_api_types::audit::RuleConvention {
        repo: REPO.into(),
        rule_id: POOL.into(),
        options: vec![
            option("pool", 1),
            option("one-shared", 2),
            option(LIMITED, 3),
        ],
        standard: camerata_api_types::audit::StandardState {
            source: StandardSource::RuleDefault,
            option_id: Some("pool".into()),
            ..Default::default()
        },
        ..Default::default()
    };
    let kept: Vec<usize> = crate::conventions::departure_rows(&c, &[])
        .iter()
        .filter(|f| !crate::conventions::only_differs_from_default(&c, f))
        .map(|f| f.line)
        .collect();
    assert_eq!(kept, vec![3]);
}

/// The row that names the ways in use says that the rule found nothing else. With a problem under
/// the rule there is no such row.
#[tokio::test]
async fn a_mix_with_a_problem_of_the_rule_is_not_called_undecided() {
    let mut p = problem(1, "src/b.rs", 2, "high", "fn item_2() { run(2); }");
    p["label"] = json!(RULE);
    let agent = ScriptedAgent::new(full_script(
        &[("src/a.rs", 6), ("src/b.rs", 4)],
        vec![p],
        vec![],
        vec![json!({"rule": RULE, "answer": "problems", "problems": [1],
                    "options": a_mix_of_accepted_ways()})],
    ));
    let rules = [AuditRule::new(RULE, "Check the login the central way.")];
    let corpus = corpus_of(RuleKind::DecisionWithFloor);
    let rows = run_with(&agent, &repo_files(), &rules, &corpus, &options())
        .await
        .0;
    assert!(
        rows.iter()
            .any(|f| f.rule_id == RULE && f.path == "src/b.rs"),
        "{rows:?}"
    );
    assert!(
        !kinds_of(&rows, RULE).contains(&"no_convention"),
        "{rows:?}"
    );
}

/// The same inspection of a rule that has no default at all.
async fn inspect_without_a_default(seen: Value) -> FinderResult {
    let mut rule = corpus_of(RuleKind::DecisionWithFloor)
        .get_by_id(RULE)
        .expect("the rule")
        .clone();
    rule.default_option = None;
    let mut corpus = camerata_rules::RuleSet::default();
    corpus.push(rule);
    let agent = ScriptedAgent::new(full_script(
        &[("src/a.rs", 6), ("src/b.rs", 4)],
        vec![],
        vec![],
        vec![json!({"rule": RULE, "answer": "clean", "places": [at(1)], "options": seen})],
    ));
    let rules = [AuditRule::new(RULE, "Check the login on the server.")];
    run_with(&agent, &repo_files(), &rules, &corpus, &options()).await
}

/// A rule with no default takes the way with the most places for its standard, also when that is
/// less than two thirds of them. Nobody chose that way either, so the same line is drawn.
#[tokio::test]
async fn the_most_common_way_speaks_against_no_accepted_way() {
    let r = inspect_without_a_default(a_mix_with_a_fault()).await;
    assert_eq!(
        r.5.conventions[0].standard.source,
        StandardSource::MostCommon
    );
    assert_eq!(wrong(&r.0), vec![6], "{:?}", r.0);
    assert!(departing(&r.0).is_empty(), "{:?}", r.0);

    let r = inspect_without_a_default(a_mix_of_accepted_ways()).await;
    assert_eq!(kinds_of(&r.0, RULE), vec!["no_convention"], "{:?}", r.0);
    let row = r.0.iter().find(|f| f.rule_id == RULE).unwrap();
    assert!(!row.detail.contains("follows"), "{}", row.detail);
}

/// A place listed under two ways is right when one of them is the way the code follows. A way that
/// is always wrong is reported at such a place all the same.
#[tokio::test]
async fn a_place_that_the_followed_way_lists_too_is_no_departure_from_it() {
    for (other, departs, is_wrong) in [("proxy", vec![6], vec![]), ("none", vec![], vec![2, 6])] {
        let seen = json!([
            {"id": "per-route", "count": 5, "places": [at(1), at(2)]},
            {"id": other, "count": 2, "places": [at(2), at(6)]}
        ]);
        let r = inspect(RuleKind::DecisionWithFloor, seen, None).await;
        assert_eq!(r.5.conventions[0].standard.source, StandardSource::Observed);
        assert_eq!(departing(&r.0), departs, "{other}: {:?}", r.0);
        assert_eq!(wrong(&r.0), is_wrong, "{other}: {:?}", r.0);
    }
}

/// A listed place that is not in the file is a question. Nobody saw how it does it, so it is not
/// among the places that do it another way, and nothing says that there is no exception.
#[tokio::test]
async fn a_place_kept_as_a_question_is_not_counted_as_done_another_way() {
    let seen = json!([
        {"id": "per-route", "count": 5, "places": [at(1), at(2)]},
        {"id": "proxy", "count": 1, "places": [at(99)]}
    ]);
    let r = inspect(RuleKind::DecisionWithFloor, seen, None).await;
    let questions =
        r.0.iter()
            .filter(|f| f.rule_id == crate::ai_audit::OPEN_QUESTION_RULE && f.line == 99);
    assert_eq!(questions.count(), 1, "{:?}", r.0);
    let row = r.0.iter().find(|f| f.rule_id == RULE).expect("its row");
    assert!(!row.detail.contains("another way"), "{}", row.detail);
    assert!(
        row.detail
            .contains("1 place could not be checked and is a question of its own."),
        "{}",
        row.detail
    );
    assert!(
        !row.detail.contains("consistently") && !row.detail.contains("Zero violations"),
        "{}",
        row.detail
    );
    let Some(FindingKind::ConventionObserved(kind)) = &row.kind else {
        panic!("{row:?}");
    };
    assert_eq!(
        (kind.other_places, kind.open_places, kind.checked_places),
        (0, 1, Some(5))
    );
}

/// The same beside a departure: "N of M places" speaks about the places somebody looked at.
#[tokio::test]
async fn the_places_of_a_departure_do_not_count_a_question() {
    let seen = json!([
        {"id": "central", "count": 3, "places": [at(1), at(2), at(3)]},
        {"id": "proxy", "count": 2, "places": [at(6), at(99)]}
    ]);
    let r = inspect(RuleKind::DefaultWithExceptions, seen, None).await;
    assert_eq!(departing(&r.0), vec![6], "{:?}", r.0);
    let row = r.0.iter().find(|f| f.line == 6).unwrap();
    let Some(FindingKind::Deviation(kind)) = &row.kind else {
        panic!("{row:?}");
    };
    assert_eq!(
        (
            kind.deviating_sites,
            kind.following_sites,
            kind.assessed_sites
        ),
        (1, Some(3), Some(4))
    );
}
