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

/// A statement on a place of the made-up rule, with an accepted way as its proof.
pub(super) fn correct(path: &str, line: usize, reason: &str) -> Value {
    json!({"path": path, "line": line, "reason": reason, "way": "exception"})
}

/// A statement that quotes the line of `text` that it is about.
fn quoting(path: &str, text: &str, line: usize, reason: &str) -> Value {
    let code = text.lines().nth(line - 1).expect("the line");
    json!({"path": path, "line": line, "reason": reason, "code": code})
}

/// The rows of `rule` with their lines, whoever wrote them.
pub(super) fn rows_of<'a>(r: &'a FinderResult, rule: &str) -> Vec<&'a Finding> {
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
    let said = json!([quoting(path, text, shelves, reason)]);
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
        quoting(path, text, shelves, "The shop has forty shelves."),
        quoting(path, text, sales, "A maker has few sales.")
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
    let shelves_only = json!([quoting(path, text, shelves, "The shop has forty shelves.")]);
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
        quoting(path, text, rooms, "The house has four rooms."),
        quoting(
            path,
            text,
            export,
            "The rows come in batches through a cursor."
        )
    ]);
    let r = inspect_sample(&file, vec![], vec![], answer(both)).await;
    let rows = rows_of(&r, FILTER);
    assert!(
        rows.iter().all(|f| ![rooms, export].contains(&f.line)),
        "{rows:?}"
    );
    assert!(r.0.iter().all(|f| !is_held_row(f)), "{:?}", r.0);

    let one = json!([quoting(path, text, rooms, "The house has four rooms.")]);
    let r = inspect_sample(&file, vec![], vec![], answer(one)).await;
    let rows = rows_of(&r, FILTER);
    assert!(
        rows.iter().any(|f| f.line == export && is_held_row(f)),
        "{rows:?}"
    );
    assert!(rows.iter().all(|f| f.line != rooms), "{rows:?}");
}

pub(super) const RULE: &str = "ACME-ROWS-1";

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
pub(super) fn made_up(security: bool, wrong: &str) -> RuleSet {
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

pub(super) const WRONG: &str = "It is high when a sum is wrong and medium otherwise.";
pub(super) const FILE: &str = "src/a.rs";

/// Inspect a file of 40 lines, where the lines of `ways` use the right way,
/// the exception and the wrong way.
async fn inspect(
    corpus: &RuleSet,
    ways: [&[usize]; 3],
    said: Value,
    problems: &[(usize, &str)],
) -> FinderResult {
    let written: Vec<_> = problems.iter().map(|(l, s)| (*l, *l, *s)).collect();
    inspect_counted(corpus, ways, ways[2].len(), said, &written).await
}

/// [`inspect`], with the number that the agent gives for the wrong way, and for each problem the line that
/// it writes and the line that it quotes.
async fn inspect_counted(
    corpus: &RuleSet,
    ways: [&[usize]; 3],
    count: usize,
    said: Value,
    problems: &[(usize, usize, &str)],
) -> FinderResult {
    let numbers = [ways[0].len(), ways[1].len(), count];
    inspect_ways(corpus, ways, Some(numbers), said, problems).await
}

/// [`inspect_counted`] with a number for each way, or with an answer that names no way at all.
pub(super) async fn inspect_ways(
    corpus: &RuleSet,
    ways: [&[usize]; 3],
    numbers: Option<[usize; 3]>,
    said: Value,
    problems: &[(usize, usize, &str)],
) -> FinderResult {
    let [right, exception, wrong] = numbers.unwrap_or_default();
    let places = |lines: &[usize]| lines.iter().map(|l| at(FILE, *l)).collect::<Vec<_>>();
    let options = json!([
        {"id": "right", "count": right, "places": places(ways[0])},
        {"id": "exception", "count": exception, "places": places(ways[1])},
        {"id": "wrong", "count": wrong, "places": places(ways[2]), "correct_here": said}
    ]);
    let options = if numbers.is_some() {
        options
    } else {
        json!([])
    };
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
            .map(|(n, (line, quoted, severity))| problem(n, FILE, *line, severity, &text(*quoted)))
            .collect(),
        numbered()
            .map(|(n, (_, _, severity))| json!({"n": n, "rule": RULE, "severity": severity}))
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

pub(super) fn held_lines(r: &FinderResult) -> Vec<usize> {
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
        json!([{"path": FILE, "line": 10, "way": "exception"}]),
        json!([{"path": FILE, "line": 10, "reason": "  ", "way": "exception"}]),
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

/// The reason is the agent's word. What takes a place away is a proof that the engine finds: code that
/// stands there, or an accepted way of the rule.
#[tokio::test]
async fn a_statement_needs_a_proof_that_can_be_checked() {
    let corpus = made_up(false, WRONG);
    let ways: [&[usize]; 3] = [&[1, 2, 3], &[], &[10, 20]];
    let text = rust_file(40);
    let line = |n: usize| text.lines().nth(n - 1).unwrap();
    let said = |proof: &Value| {
        let mut one = json!({"path": FILE, "line": 10, "reason": "Only forty shelves."});
        let given = proof.as_object().unwrap().clone();
        one.as_object_mut().unwrap().extend(given);
        json!([one])
    };
    for proof in [
        json!({"code": line(10)}),
        json!({"way": "exception"}),
        json!({"way": "Right", "code": line(10)}),
    ] {
        let r = inspect(&corpus, ways, said(&proof), &[]).await;
        assert_eq!(held_lines(&r), vec![20], "{proof}");
        let notes = &r.5.not_a_problem_notes;
        let note = notes.iter().find(|n| n.contains("Only forty shelves."));
        assert!(!note.expect("a note").contains("still listed"), "{proof}");
    }
    let without = inspect(&corpus, ways, Value::Null, &[]).await;
    for proof in [
        json!({}),
        json!({"code": "", "way": " "}),
        json!({"code": 10, "way": ["exception"]}),
        // Code that stands nowhere, far away or is too short to show anything.
        json!({"code": "const SHELVES: usize = 40;"}),
        json!({"code": line(30)}),
        json!({"code": "run(10)"}),
        // The wrong way itself, and one that the rule doesn't have.
        json!({"way": "wrong"}),
        json!({"way": "small-lists"}),
        // One proof holds and the other one doesn't.
        json!({"way": "exception", "code": line(30)}),
        json!({"way": "wrong", "code": line(10)}),
    ] {
        let r = inspect(&corpus, ways, said(&proof), &[]).await;
        assert_eq!(r.0, without.0, "{proof}");
        assert_eq!(r.5.conventions, without.5.conventions, "{proof}");
        let notes = &r.5.not_a_problem_notes;
        let note = notes.iter().find(|n| n.contains("Only forty shelves."));
        assert!(note.expect("a note").contains("still listed"), "{proof}");
    }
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

    // Where a fault does great harm, a person looks at each place.
    for id in super::super::correct_here::GREAT_HARM {
        let rule = library.get_by_id(id);
        let rule = rule.unwrap_or_else(|| panic!("{id} is not in the library"));
        assert!(keeps(rule), "{id}");
        let is_known = with_a_wrong_way.iter().any(|r| r.id_str() == *id);
        assert!(is_known, "{id} has no way that is always wrong");
    }
    let is_at_least_high =
        |r: &camerata_rules::Rule| matches!(r.min_severity.as_deref(), Some("high" | "critical"));
    let always_high = with_a_wrong_way.iter().filter(|r| is_at_least_high(r));
    let mut names = Vec::new();
    for r in always_high {
        assert!(keeps(r), "{}", r.id_str());
        names.push(r.id_str());
    }
    assert!(names.contains(&"SQL-FK-CASCADE-FINANCIAL-1"), "{names:?}");
}

/// The same for a made-up rule, so the lowest severity counts by itself.
#[tokio::test]
async fn a_rule_whose_lowest_severity_is_high_keeps_its_places() {
    let ways: [&[usize]; 3] = [&[1, 2, 3], &[], &[10]];
    let said = json!([correct(FILE, 10, "Nobody deletes a user.")]);
    for (lowest, stays) in [("high", true), ("medium", false)] {
        let mut corpus = RuleSet::default();
        let mut rule = made_up(false, WRONG).get_by_id(RULE).unwrap().clone();
        rule.min_severity = Some(lowest.to_string());
        corpus.push(rule);
        let r = inspect(&corpus, ways, said.clone(), &[]).await;
        assert_eq!(!held_lines(&r).is_empty(), stays, "{lowest}: {:?}", r.0);
    }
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

/// The agent lists two places under the wrong way, counts one and calls one of them correct. The other one
/// is still a fault, and nobody said anything about it.
#[tokio::test]
async fn a_count_that_is_too_low_loses_no_listed_place() {
    let corpus = made_up(false, WRONG);
    let ways: [&[usize]; 3] = [&[], &[], &[10, 20]];
    let said = || json!([correct(FILE, 10, "Small.")]);
    let without = inspect_counted(&corpus, ways, 1, Value::Null, &[]).await;
    assert_eq!(rows_of(&without, RULE).len(), 1, "{:?}", without.0);
    let r = inspect_counted(&corpus, ways, 1, said(), &[]).await;
    let rows = rows_of(&r, RULE);
    assert_eq!(rows.len(), 1, "{:?}", r.0);
    let row = rows[0];
    assert_eq!((row.severity.as_str(), is_held_row(row)), ("high", true));
    let tells_of_it = row.line == 20 || row.detail.contains("src/a.rs:20");
    assert!(tells_of_it, "{row:?}");

    // Beside the right way the row goes to the place itself, and the right way stays what the app does.
    let ways: [&[usize]; 3] = [&[1, 2], &[3], &[10, 20]];
    let without = inspect_counted(&corpus, ways, 1, Value::Null, &[]).await;
    let r = inspect_counted(&corpus, ways, 1, said(), &[]).await;
    assert_eq!(held_lines(&without), vec![10, 20], "{:?}", without.0);
    assert_eq!(held_lines(&r), vec![20], "{:?}", r.0);
    assert_eq!(
        r.5.conventions[0].observed_option_id,
        without.5.conventions[0].observed_option_id
    );

    // While a problem is cited to the rule, too: the way is still in use at line 20.
    let ways: [&[usize]; 3] = [&[1], &[2], &[10, 20]];
    let r = inspect_counted(&corpus, ways, 1, said(), &[(30, 30, "high")]).await;
    let row = r.0.iter().find(|f| f.line == 30).expect("the problem");
    let without = inspect_counted(&corpus, ways, 1, Value::Null, &[(30, 30, "high")]).await;
    let same = without
        .0
        .iter()
        .find(|f| f.line == 30)
        .expect("the problem");
    let is_deviation = |f: &Finding| matches!(f.kind, Some(FindingKind::Deviation(_)));
    assert_eq!(
        (is_deviation(row), &row.severity),
        (is_deviation(same), &same.severity)
    );
    assert_eq!(held_lines(&without), vec![10, 20], "{:?}", without.0);
    assert_eq!(held_lines(&r), vec![20], "{:?}", r.0);

    // A count of nothing stays one: a statement about one place says nothing of another.
    let ways: [&[usize]; 3] = [&[1, 2], &[], &[10, 20]];
    let without = inspect_counted(&corpus, ways, 0, Value::Null, &[]).await;
    let r = inspect_counted(&corpus, ways, 0, said(), &[]).await;
    let others = |r: &FinderResult| {
        let rows = r.0.iter().filter(|f| f.line != 10);
        rows.cloned().collect::<Vec<_>>()
    };
    assert_eq!(others(&r), others(&without));
}

/// The agent quotes the code of line 12 and writes line 10. The quote decides where a problem stands, so
/// the problem covers line 12 and stays a high fault.
#[tokio::test]
async fn a_problem_whose_line_is_a_little_off_covers_the_place_that_it_quotes() {
    let corpus = made_up(false, WRONG);
    let ways: [&[usize]; 3] = [&[1, 2, 3], &[4], &[12, 20]];
    let said = json!([correct(FILE, 12, "Small.")]);
    for written in [10, 12] {
        let problems = [(written, 12, "high")];
        let without = inspect_counted(&corpus, ways, 2, Value::Null, &problems).await;
        let r = inspect_counted(&corpus, ways, 2, said.clone(), &problems).await;
        assert_eq!(r.0, without.0, "written {written}");
        let row = r.0.iter().find(|f| f.line == 12).expect("the problem");
        assert_eq!(row.kind, Some(FindingKind::Defect));
        let severity = crate::severity_bounds::bounded_severity(row, Some(&corpus));
        assert_eq!(severity, "high");
    }
    // The line that was written counts, too: the quote stands at line 12 and the statement is about line 10.
    let ways: [&[usize]; 3] = [&[1, 2, 3], &[4], &[10, 20]];
    let said = json!([correct(FILE, 10, "Small.")]);
    let problems = [(10, 12, "high")];
    let without = inspect_counted(&corpus, ways, 2, Value::Null, &problems).await;
    let r = inspect_counted(&corpus, ways, 2, said, &problems).await;
    assert_eq!(r.0, without.0);
}

/// A further place of a problem is covered like its first one.
#[tokio::test]
async fn a_further_place_of_a_problem_outweighs_the_statement() {
    let corpus = made_up(false, WRONG);
    let files = [(FILE.to_string(), rust_file(40))];
    let text = |line: usize| files[0].1.lines().nth(line - 1).unwrap().to_string();
    let rows = |said: Value| {
        let mut one = problem(1, FILE, 10, "high", &text(10));
        one["places"] = json!([at(FILE, 20)]);
        let options = json!([
            {"id": "right", "count": 3, "places": [at(FILE, 1), at(FILE, 2), at(FILE, 3)]},
            {"id": "exception", "count": 1, "places": [at(FILE, 4)]},
            {"id": "wrong", "count": 3, "places": [at(FILE, 10), at(FILE, 20), at(FILE, 30)],
                "correct_here": said}
        ]);
        full_script(
            &[(FILE, 40)],
            vec![one],
            vec![json!({"n": 1, "rule": RULE, "severity": "high"})],
            vec![json!({"rule": RULE, "answer": "problems", "problems": [1], "options": options})],
        )
    };
    let rules = [AuditRule::new(RULE, "Do it the right way.")];
    let mut found = Vec::new();
    for said in [Value::Null, json!([correct(FILE, 20, "Small.")])] {
        let agent = ScriptedAgent::new(rows(said));
        found.push(run_with(&agent, &files, &rules, &corpus, &super::options()).await);
    }
    assert_eq!(found[1].0, found[0].0);
    let row = found[1].0.iter().find(|f| f.line == 20).expect("the place");
    assert_eq!(row.kind, Some(FindingKind::Defect));
    let notes = &found[1].5.not_a_problem_notes;
    assert!(
        notes.iter().any(|n| n.contains("still listed")),
        "{notes:?}"
    );
}

/// The statement belongs to a way that is always wrong. Under an accepted way it changes nothing, also not
/// the number of places that follow it.
#[tokio::test]
async fn a_statement_under_an_accepted_way_changes_nothing() {
    let corpus = made_up(false, WRONG);
    let run = |said: Value| {
        let options = json!([
            {"id": "right", "count": 2, "places": [at(FILE, 1), at(FILE, 2)]},
            {"id": "exception", "count": 2, "places": [at(FILE, 3), at(FILE, 4)], "correct_here": said},
            {"id": "wrong", "count": 1, "places": [at(FILE, 10)]}
        ]);
        full_script(
            &[(FILE, 40)],
            vec![],
            vec![],
            vec![
                json!({"rule": RULE, "answer": "clean", "places": [at(FILE, 1)],
                "options": options}),
            ],
        )
    };
    let files = [(FILE.to_string(), rust_file(40))];
    let rules = [AuditRule::new(RULE, "Do it the right way.")];
    let mut found = Vec::new();
    for said in [Value::Null, json!([correct(FILE, 3, "Small.")])] {
        let agent = ScriptedAgent::new(run(said));
        found.push(run_with(&agent, &files, &rules, &corpus, &super::options()).await);
    }
    assert_eq!(found[1].0, found[0].0);
    assert_eq!(found[1].5.conventions, found[0].5.conventions);
}

/// The step between the parts reports the place that one part calls correct.
#[tokio::test]
async fn a_problem_of_the_joints_pass_outweighs_the_statement() {
    let corpus = made_up(false, WRONG);
    let line = |path: &str, n: usize| {
        let files = repo_files();
        let file = files.iter().find(|f| f.0 == path).expect("a file");
        file.1.lines().nth(n - 1).unwrap().to_string()
    };
    let part = |path: &str, lines: usize, options: Value| {
        let answer = json!({"rule": RULE, "answer": "clean", "places": [at(path, 1)],
            "options": options});
        ScriptedAgent::new(full_script(&[(path, lines)], vec![], vec![], vec![answer]))
    };
    let mut found = Vec::new();
    for said in [Value::Null, json!([correct("src/a.rs", 5, "Small.")])] {
        let of_a = json!([
            {"id": "right", "count": 1, "places": [at("src/a.rs", 1)]},
            {"id": "exception", "count": 1, "places": [at("src/a.rs", 2)]},
            {"id": "wrong", "count": 2, "places": [at("src/a.rs", 4), at("src/a.rs", 5)],
                "correct_here": said}
        ]);
        let mut seen = problem(1, "src/a.rs", 5, "high", &line("src/a.rs", 5));
        seen["label"] = json!(RULE);
        let agent = ByPiece::new(vec![
            ("src/a.rs", part("src/a.rs", 6, of_a)),
            ("src/b.rs", part("src/b.rs", 4, json!([]))),
            (
                "joints",
                ScriptedAgent::new(vec![out("problems-1.json", &json!([seen]))]),
            ),
        ]);
        let mut options = super::options();
        options.force_pieces = Some(2);
        let rules = [AuditRule::new(RULE, "Do it the right way.")];
        found.push(run_with(&agent, &repo_files(), &rules, &corpus, &options).await);
    }
    assert_eq!(found[1].0, found[0].0);
    let row = found[1]
        .0
        .iter()
        .find(|f| f.line == 5)
        .expect("the problem");
    assert_eq!(row.kind, Some(FindingKind::Defect));
    let notes = &found[1].5.not_a_problem_notes;
    assert!(
        notes.iter().any(|n| n.contains("still listed")),
        "{notes:?}"
    );
}

/// An answer that says nothing of the ways doesn't count for them, so a statement in it doesn't either.
#[tokio::test]
async fn a_statement_in_an_answer_that_does_not_count_changes_nothing() {
    let corpus = made_up(false, WRONG);
    let files = [(FILE.to_string(), rust_file(40))];
    let rules = [AuditRule::new(RULE, "Do it the right way.")];
    let mut found = Vec::new();
    for said in [
        Value::Null,
        json!([correct(FILE, 10, "Only forty shelves.")]),
    ] {
        let answer = json!({"rule": RULE, "answer": "not_a_problem_here", "place": at(FILE, 1),
            "places": [at(FILE, 1)], "reason": "The list is short.",
            "options": [{"id": "wrong", "count": 1, "places": [at(FILE, 10)], "correct_here": said}]});
        let agent = ScriptedAgent::new(full_script(&[(FILE, 40)], vec![], vec![], vec![answer]));
        found.push(run_with(&agent, &files, &rules, &corpus, &super::options()).await);
    }
    assert_eq!(found[1].0, found[0].0);
    assert_eq!(found[1].5.conventions, found[0].5.conventions);
    let notes = &found[1].5.not_a_problem_notes;
    assert_eq!(notes, &found[0].5.not_a_problem_notes);
    assert!(
        notes.iter().any(|n| n.contains("The list is short.")),
        "{notes:?}"
    );
}

/// The counter-check over many answers: beside the places that the agent calls correct nothing goes,
/// changes its rule or becomes less severe.
#[tokio::test]
async fn only_the_places_that_are_called_correct_go() {
    let corpus = made_up(false, WRONG);
    let mut gone = 0;
    for seed in 0usize..360 {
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
        // The agent can write a line that is off by a few, and quotes the right one.
        let mut problems: Vec<(usize, usize, &str)> = Vec::new();
        for line in [3, 7, 20] {
            if next(3) == 0 {
                let off = [0, 0, 2][next(3)];
                problems.push((line - off, line, ["low", "medium", "high"][next(3)]));
            }
        }
        // It can also count one place too few or two too many.
        let count = match next(4) {
            0 if ways[2].len() > 1 => ways[2].len() - 1,
            1 if !ways[2].is_empty() => ways[2].len() + 2,
            _ => ways[2].len(),
        };
        let said: Vec<Value> = called_correct
            .iter()
            .map(|l| correct(FILE, *l, "Small."))
            .collect();
        let ways: [&[usize]; 3] = [&ways[0], &ways[1], &ways[2]];
        let before = inspect_counted(&corpus, ways, count, Value::Null, &problems).await;
        let after = inspect_counted(&corpus, ways, count, json!(said), &problems).await;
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
                called_correct.contains(&b.line) && !problems.iter().any(|p| p.1 == b.line),
                "{seed}: {b:?} is gone: {:?}",
                after.0
            );
            gone += 1;
        }
    }
    assert!(gone > 50, "{gone}");
}

/// Whether a row only tells which way the app does it.
pub(super) fn is_note(kind: &FindingKind) -> bool {
    matches!(
        kind,
        FindingKind::NoConvention(_) | FindingKind::ConventionObserved(_)
    )
}
