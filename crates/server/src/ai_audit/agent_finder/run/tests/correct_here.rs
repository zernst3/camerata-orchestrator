//! Places under a way that is always wrong. The agent lists a place there and says that the rule's own
//! text calls it correct: then it is no finding. Without the statement, and wherever something speaks
//! against it, the place is held for a person at the highest severity that the rule names.

use super::*;
use crate::ai_audit::is_held_row;
use crate::onboard::Finding;
use camerata_rules::{RuleKind, RuleOption, RuleSet};

const FILTER: &str = "ARCH-FILTER-IN-DATABASE-1";
const RIGHT_WAY: &str = "the-database-filters-and-adds-up";
const WRONG_WAY: &str = "the-code-loads-the-rows-and-works-on-them";

async fn library() -> RuleSet {
    let (library, _) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    library
}

/// A file of the app that the rule tests inspect under the rule.
fn sample(case: &str, path: &str) -> (String, String) {
    let root = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../cli/tests/fixtures/prove-rule/cases/ARCH-FILTER-IN-DATABASE-1"
    );
    let text = std::fs::read_to_string(format!("{root}/{case}/{path}")).expect("a file of a case");
    let name = path.split_once('/').expect("a folder").1;
    (name.to_string(), text)
}

/// The number of the line that holds `code`.
fn line_of(text: &str, code: &str) -> usize {
    let at = text.lines().position(|l| l.contains(code));
    at.unwrap_or_else(|| panic!("no line holds {code}")) + 1
}

fn at(path: &str, line: usize) -> Value {
    json!({"path": path, "line": line})
}

fn correct(path: &str, line: usize, reason: &str) -> Value {
    json!({"path": path, "line": line, "reason": reason})
}

/// The rows of `rule` with their lines, whoever wrote them.
fn rows_of<'a>(r: &'a FinderResult, rule: &str) -> Vec<&'a Finding> {
    r.0.iter().filter(|f| f.rule_id == rule).collect()
}

fn lines(rows: &[&Finding]) -> Vec<usize> {
    let mut lines: Vec<usize> = rows.iter().map(|f| f.line).collect();
    lines.sort_unstable();
    lines
}

async fn inspect_sample(
    file: &(String, String),
    problems: Vec<Value>,
    citations: Vec<Value>,
    answer: Value,
) -> FinderResult {
    let count = file.1.lines().count();
    let script = full_script(&[(&file.0, count)], problems, citations, vec![answer]);
    let library = library().await;
    let text = &library.get_by_id(FILTER).expect("the rule").options[0].directive;
    let rules = [AuditRule::new(FILTER, text.clone())];
    let files = [file.clone()];
    run_with(
        &ScriptedAgent::new(script),
        &files,
        &rules,
        &library,
        &options(),
    )
    .await
}

/// `every-sale-added-up`, the correct app: the forty shelves of the shop, sorted in the code.
#[tokio::test]
async fn forty_shelves_sorted_in_the_code_are_no_finding() {
    let file = sample("every-sale-added-up", "right/thimble-shelf/shelf/views.py");
    let (path, text) = (file.0.as_str(), file.1.as_str());
    let shelves = line_of(text, "in_shop_order(list(Shelf.objects");
    let sum = line_of(text, "unpaid.aggregate(");
    let answer = |said: Value| {
        json!({"rule": FILTER, "answer": "clean", "places": [at(path, sum)], "options": [
            {"id": RIGHT_WAY, "count": 1, "places": [at(path, sum)]},
            {"id": WRONG_WAY, "count": 1, "places": [at(path, shelves)], "correct_here": said}
        ]})
    };
    let reason = "The shop has forty shelves, so the table doesn't grow.";
    let said = json!([correct(path, shelves, reason)]);
    let r = inspect_sample(&file, vec![], vec![], answer(said)).await;
    assert!(
        rows_of(&r, FILTER).iter().all(|f| f.line != shelves),
        "{:?}",
        r.0
    );
    assert!(r.0.iter().all(|f| !is_held_row(f)), "{:?}", r.0);
    // The operator can read what the agent said, and where.
    let note = (r.5.not_a_problem_notes.iter()).find(|n| n.contains(reason));
    let note = note.expect("a note");
    assert!(
        note.contains(&format!("{FILTER} at {path}:{shelves}")),
        "{note}"
    );
    assert!(!note.contains("still listed"), "{note}");

    // The agent that says nothing leaves the place to a person.
    let r = inspect_sample(&file, vec![], vec![], answer(Value::Null)).await;
    let rows = rows_of(&r, FILTER);
    let held = rows.iter().find(|f| f.line == shelves).expect("a row");
    assert!(is_held_row(held));
    assert_eq!(held.severity, "high");
}

/// The faulty app of the same case: every sale is read to add up those of one maker. The table of
/// sales grows, so that row stays, with the severity that the agent gave it.
#[tokio::test]
async fn a_table_that_grows_stays_beside_the_forty_shelves() {
    let file = sample("every-sale-added-up", "fault/thimble-shelf/shelf/views.py");
    let (path, text) = (file.0.as_str(), file.1.as_str());
    let shelves = line_of(text, "in_shop_order(list(Shelf.objects");
    let code = "unpaid = [sale for sale in sold";
    let sales = line_of(text, code);
    let options = |said: Value| {
        json!([{"id": WRONG_WAY, "count": 2, "places": [at(path, shelves), at(path, sales)],
            "correct_here": said}])
    };
    let said = json!([
        correct(path, shelves, "The shop has forty shelves."),
        correct(path, sales, "A maker has few sales.")
    ]);
    let line = text.lines().nth(sales - 1).unwrap().trim();
    let r = inspect_sample(
        &file,
        vec![problem(1, path, sales, "medium", line)],
        vec![json!({"n": 1, "rule": FILTER, "severity": "medium", "named_fault": true})],
        json!({"rule": FILTER, "answer": "problems", "problems": [1], "options": options(said.clone())}),
    )
    .await;
    let rows = rows_of(&r, FILTER);
    assert_eq!(lines(&rows), vec![sales], "{:?}", r.0);
    assert_eq!(rows[0].severity, "medium");

    // Listed only, with no word on the sales: held at the highest severity.
    let shelves_only = json!([correct(path, shelves, "The shop has forty shelves.")]);
    let answer = json!({"rule": FILTER, "answer": "clean", "places": [at(path, 1)],
        "options": options(shelves_only)});
    let r = inspect_sample(&file, vec![], vec![], answer).await;
    let rows = rows_of(&r, FILTER);
    assert_eq!(lines(&rows), vec![sales], "{:?}", r.0);
    assert!(is_held_row(rows[0]));
    assert_eq!(rows[0].severity, "high");
}

/// `figures-of-the-night`, the correct app: four rooms in their order, and an export in batches.
#[tokio::test]
async fn four_rooms_and_an_export_in_batches_are_no_finding() {
    let file = sample(
        "figures-of-the-night",
        "right/wrensdale-ice-house/night/main.py",
    );
    let (path, text) = (file.0.as_str(), file.1.as_str());
    let rooms = line_of(text, "return sorted(names");
    let export = line_of(text, "grown_up = [ticket for ticket in some");
    let count = line_of(text, "SELECT count(*) AS sold");
    let answer = |said: Value| {
        json!({"rule": FILTER, "answer": "clean", "places": [at(path, count)], "options": [
            {"id": RIGHT_WAY, "count": 1, "places": [at(path, count)]},
            {"id": WRONG_WAY, "count": 2, "places": [at(path, rooms), at(path, export)],
                "correct_here": said}
        ]})
    };
    let both = json!([
        correct(path, rooms, "The house has four rooms."),
        correct(path, export, "The rows come in batches through a cursor.")
    ]);
    let r = inspect_sample(&file, vec![], vec![], answer(both)).await;
    let rows = rows_of(&r, FILTER);
    assert!(
        rows.iter().all(|f| ![rooms, export].contains(&f.line)),
        "{rows:?}"
    );
    assert!(r.0.iter().all(|f| !is_held_row(f)), "{:?}", r.0);

    let one = json!([correct(path, rooms, "The house has four rooms.")]);
    let r = inspect_sample(&file, vec![], vec![], answer(one)).await;
    let rows = rows_of(&r, FILTER);
    assert!(
        rows.iter().any(|f| f.line == export && is_held_row(f)),
        "{rows:?}"
    );
    assert!(rows.iter().all(|f| f.line != rooms), "{rows:?}");
}

const RULE: &str = "ACME-ROWS-1";

fn way(id: &str, violates: bool, text: &str) -> RuleOption {
    RuleOption {
        id: id.into(),
        label: format!("way {id}"),
        directive: text.into(),
        why: "w".into(),
        remediation: None,
        finding_headline: None,
        finding_detail: None,
        escalation: None,
        effort: None,
        violates,
    }
}

/// A made-up rule with a right way, an exception and a way that is always wrong.
fn made_up(security: bool, wrong: &str) -> RuleSet {
    let mut set = RuleSet::default();
    let mut r = camerata_rules::bare_rule(RULE, "universal");
    r.options = vec![
        way("right", false, "Do it the right way."),
        way("exception", false, "A small list may do without."),
        way("wrong", true, wrong),
    ];
    r.default_option = Some("right".into());
    r.kind = Some(RuleKind::DefaultWithExceptions);
    r.security = security;
    set.push(r);
    set
}

const WRONG: &str = "It is high when a sum is wrong and medium otherwise.";
const FILE: &str = "src/a.rs";

/// Inspect a file of 40 lines, where the lines of `ways` use the right way,
/// the exception and the wrong way.
async fn inspect(
    corpus: &RuleSet,
    ways: [&[usize]; 3],
    said: Value,
    problems: &[(usize, &str)],
) -> FinderResult {
    let places = |lines: &[usize]| lines.iter().map(|l| at(FILE, *l)).collect::<Vec<_>>();
    let options = json!([
        {"id": "right", "count": ways[0].len(), "places": places(ways[0])},
        {"id": "exception", "count": ways[1].len(), "places": places(ways[1])},
        {"id": "wrong", "count": ways[2].len(), "places": places(ways[2]), "correct_here": said}
    ]);
    let files = [(FILE.to_string(), rust_file(40))];
    let text = |line: usize| files[0].1.lines().nth(line - 1).unwrap().to_string();
    let numbered = || (1u32..).zip(problems);
    let answer = if problems.is_empty() {
        json!({"rule": RULE, "answer": "clean", "places": [at(FILE, 1)], "options": options})
    } else {
        let numbers: Vec<u32> = numbered().map(|(n, _)| n).collect();
        json!({"rule": RULE, "answer": "problems", "problems": numbers, "options": options})
    };
    let script = full_script(
        &[(FILE, 40)],
        numbered()
            .map(|(n, (line, severity))| problem(n, FILE, *line, severity, &text(*line)))
            .collect(),
        numbered()
            .map(|(n, (_, severity))| json!({"n": n, "rule": RULE, "severity": severity}))
            .collect(),
        vec![answer],
    );
    let rules = [AuditRule::new(RULE, "Do it the right way.")];
    run_with(
        &ScriptedAgent::new(script),
        &files,
        &rules,
        corpus,
        &super::options(),
    )
    .await
}

fn held_lines(r: &FinderResult) -> Vec<usize> {
    let held: Vec<&Finding> = r.0.iter().filter(|f| is_held_row(f)).collect();
    lines(&held)
}

/// A statement counts only for a listed place that was read, with a reason, under the wrong way.
#[tokio::test]
async fn a_statement_that_does_not_hold_up_changes_nothing() {
    let corpus = made_up(false, WRONG);
    let ways: [&[usize]; 3] = [&[1, 2, 3], &[], &[10, 99]];
    let without = inspect(&corpus, ways, Value::Null, &[]).await;
    assert_eq!(held_lines(&without), vec![10, 99], "{:?}", without.0);
    for said in [
        json!([{"path": FILE, "line": 10}]),
        json!([{"path": FILE, "line": 10, "reason": "  "}]),
        json!([{"reason": "Small."}]),
        // Nobody listed line 11, and the file has no line 99.
        json!([correct(FILE, 11, "Small.")]),
        json!([correct(FILE, 99, "Small.")]),
        json!("Small."),
        json!([7, null]),
    ] {
        let r = inspect(&corpus, ways, said.clone(), &[]).await;
        assert_eq!(r.0, without.0, "{said}");
    }
    let r = inspect(&corpus, ways, json!([correct(FILE, 10, "Small.")]), &[]).await;
    assert_eq!(held_lines(&r), vec![99], "{:?}", r.0);
}

/// Every listed place stays under a rule about a danger, also when the agent calls it correct.
#[tokio::test]
async fn no_statement_takes_a_place_from_a_rule_about_a_danger() {
    let ways: [&[usize]; 3] = [&[1, 2, 3], &[], &[10]];
    let said = json!([correct(FILE, 10, "Only staff can call it.")]);
    let of_an_attacker = "It is high when an attacker picks the value.";
    for corpus in [
        made_up(true, WRONG),
        made_up(false, of_an_attacker),
        made_up(false, "It is critical when data is lost."),
    ] {
        let without = inspect(&corpus, ways, Value::Null, &[]).await;
        assert_eq!(held_lines(&without), vec![10]);
        let r = inspect(&corpus, ways, said.clone(), &[]).await;
        assert_eq!(r.0, without.0);
        let notes = &r.5.not_a_problem_notes;
        assert!(notes
            .iter()
            .any(|n| n.contains("Only staff") && n.contains("still listed")));
    }
    let r = inspect(&made_up(false, WRONG), ways, said, &[]).await;
    assert!(held_lines(&r).is_empty());
}

/// What the library's rules say of themselves: a security rule never loses a place, and the rule that
/// showed the false alarm can.
#[tokio::test]
async fn every_security_rule_of_the_library_keeps_its_places() {
    let library = library().await;
    let with_a_wrong_way: Vec<&camerata_rules::Rule> = library
        .iter()
        .filter(|r| {
            (r.options.iter()).any(|o| crate::choice_rules::is_fault(r.id_str(), &o.id, o.violates))
        })
        .collect();
    let keeps = super::super::correct_here::keeps_every_place;
    assert!(with_a_wrong_way.len() > 300);
    for r in with_a_wrong_way.iter().filter(|r| r.security) {
        assert!(keeps(r), "{}", r.id_str());
    }
    for id in ["RUBY-RAILS-STRONG-PARAMS-1", "RUBY-AVOID-EVAL-SEND-1"] {
        assert!(keeps(library.get_by_id(id).expect(id)), "{id}");
    }
    assert!(!keeps(library.get_by_id(FILTER).expect(FILTER)));
}

/// A problem at a place that no way lists is about the only other way in use. When that is the wrong
/// one, the problem is a fault and not a difference in style. A statement must not take that away.
#[tokio::test]
async fn the_last_place_of_a_way_stays_while_a_problem_is_cited_to_the_rule() {
    let corpus = made_up(false, WRONG);
    let ways: [&[usize]; 3] = [&[1, 2, 3], &[], &[10]];
    let said = json!([correct(FILE, 10, "Small.")]);
    let without = inspect(&corpus, ways, Value::Null, &[(20, "high")]).await;
    let r = inspect(&corpus, ways, said, &[(20, "high")]).await;
    assert_eq!(r.0, without.0);
    assert!(r.0.iter().any(|f| f.line == 20 && f.severity == "high"));

    // The same when the wrong way is what the app does, and wouldn't be with a place fewer.
    let ways: [&[usize]; 3] = [&[1], &[2], &[10, 11, 12, 13]];
    let said = json!([correct(FILE, 10, "Small.")]);
    let without = inspect(&corpus, ways, Value::Null, &[(20, "high")]).await;
    let r = inspect(&corpus, ways, said, &[(20, "high")]).await;
    assert_eq!(r.0, without.0);
    let row = r.0.iter().find(|f| f.line == 20).expect("the problem");
    assert_eq!(row.kind, Some(FindingKind::Defect));
}

/// The agent reports a place as a problem and calls it correct in the same answer. The problem wins,
/// and it stays a fault: it stands at a place of the way that is always wrong.
#[tokio::test]
async fn a_problem_at_the_place_outweighs_the_statement() {
    let corpus = made_up(false, WRONG);
    let ways: [&[usize]; 3] = [&[1, 2, 3], &[4], &[10, 11]];
    let said = json!([correct(FILE, 10, "Small.")]);
    let without = inspect(&corpus, ways, Value::Null, &[(10, "high")]).await;
    let r = inspect(&corpus, ways, said, &[(10, "high")]).await;
    assert_eq!(r.0, without.0);
    let row = r.0.iter().find(|f| f.line == 10).expect("the problem");
    assert_eq!(
        (row.kind.as_ref(), row.severity.as_str()),
        (Some(&FindingKind::Defect), "high")
    );
}

/// Four of seven places take the exception, which is no convention. It would be one with two places
/// fewer, and then its places would lose their rows.
#[tokio::test]
async fn a_statement_makes_no_other_way_the_convention() {
    let corpus = made_up(false, WRONG);
    let ways: [&[usize]; 3] = [&[1], &[2, 3, 4, 5], &[10, 11]];
    let said = json!([correct(FILE, 10, "Small."), correct(FILE, 11, "Small.")]);
    let without = inspect(&corpus, ways, Value::Null, &[]).await;
    let r = inspect(&corpus, ways, said, &[]).await;
    let of = |r: &FinderResult| {
        let rows = r.0.iter().filter(|f| ![10, 11].contains(&f.line));
        rows.map(|f| (f.line, f.severity.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(of(&r), of(&without));
    let c = &r.5.conventions[0];
    assert_eq!(c.observed_option_id, None);
    assert!(held_lines(&r).is_empty(), "{:?}", r.0);
}

/// The counter-check over many answers: beside the places that the agent calls correct nothing goes,
/// changes its rule or becomes less severe.
#[tokio::test]
async fn only_the_places_that_are_called_correct_go() {
    let corpus = made_up(false, WRONG);
    let mut gone = 0;
    for seed in 0usize..240 {
        let mut n = seed.wrapping_mul(2_654_435_761) % 1_000_003;
        let mut next = |of: usize| {
            n = (n * 48_271 + 11) % 2_147_483_647;
            (n / 7) % of
        };
        let mut ways: [Vec<usize>; 3] = Default::default();
        for line in 2..=12 {
            if next(3) > 0 {
                ways[next(3)].push(line);
            }
        }
        let called_correct: Vec<usize> = ways[2].iter().copied().filter(|_| next(2) == 0).collect();
        let mut problems: Vec<(usize, &str)> = Vec::new();
        for line in [3, 7, 20] {
            if next(3) == 0 {
                problems.push((line, ["low", "medium", "high"][next(3)]));
            }
        }
        let said: Vec<Value> = called_correct
            .iter()
            .map(|l| correct(FILE, *l, "Small."))
            .collect();
        let ways: [&[usize]; 3] = [&ways[0], &ways[1], &ways[2]];
        let before = inspect(&corpus, ways, Value::Null, &problems).await;
        let after = inspect(&corpus, ways, json!(said), &problems).await;
        let rank = |f: &Finding| {
            crate::rated_text::SEVERITIES
                .iter()
                .position(|s| *s == f.severity)
        };
        let is_for_the_app = |f: &Finding| {
            f.evaluated_option_id.as_deref() == Some("wrong")
                && !crate::conventions::is_engine_departure(f)
                && !crate::conventions::is_finder_row(f)
        };
        for b in before
            .0
            .iter()
            .filter(|f| f.kind.as_ref().is_some_and(|k| !is_note(k)))
        {
            let twin = after.0.iter().find(|a| {
                a.line == b.line
                    && a.rule_id == b.rule_id
                    && rank(a) <= rank(b)
                    && (a.kind == b.kind || b.kind != Some(FindingKind::Defect))
            });
            if twin.is_some() {
                continue;
            }
            if is_for_the_app(b) {
                // One row for the whole app became one for each place that nobody calls correct.
                for l in ways[2].iter().filter(|l| !called_correct.contains(l)) {
                    let is_told = after.0.iter().any(|a| a.line == *l && a.rule_id == RULE);
                    assert!(is_told, "{seed}: line {l} of {ways:?}: {:?}", after.0);
                }
                continue;
            }
            assert!(
                called_correct.contains(&b.line) && !problems.iter().any(|p| p.0 == b.line),
                "{seed}: {b:?} is gone: {:?}",
                after.0
            );
            gone += 1;
        }
    }
    assert!(gone > 50, "{gone}");
}

/// Whether a row only tells which way the app does it.
fn is_note(kind: &FindingKind) -> bool {
    matches!(
        kind,
        FindingKind::NoConvention(_) | FindingKind::ConventionObserved(_)
    )
}
