//! A place that uses a way which the rule calls always wrong has a row after every rescan, whatever
//! the files read again do to the way of the repository.

use camerata_rules::{RuleKind, RuleOption};

use super::wrong_ways::rated;
use super::*;
use crate::ai_audit::{agent_finder::reply::FINDER_PROBLEM_CAPTURE, OPEN_QUESTION_RULE};

/// [`counted`], where B is always wrong.
fn b_is_wrong(a: &[&str], b: &[&str]) -> RuleConvention {
    let mut c = counted(a, b);
    c.options[1].violates = true;
    c.wrong_way_severity = Some("high".to_string());
    c
}

fn for_the_app(rows: &[Finding]) -> Vec<&Finding> {
    let is_one = |f: &&Finding| wrong_ways::is_row_for_the_app(f, "b");
    rows.iter().filter(is_one).collect()
}

/// The files with a row of a place that is always wrong.
fn wrong_places(rows: &[Finding]) -> Vec<&str> {
    let rows = rows.iter().filter(|f| conventions::is_wrong_way_row(f));
    let mut paths: Vec<&str> = rows.map(|f| f.path.as_str()).collect();
    paths.sort_unstable();
    paths
}

/// The one row for the whole app stands at a file. That file is mended or deleted, and most of the
/// code still does it the wrong way.
#[test]
fn the_row_for_the_app_moves_when_its_file_is_mended() {
    let before = b_is_wrong(&[], &["1", "2", "3", "4"]);
    assert_eq!(for_the_app(&rows_of(&before))[0].path, "1");
    let mended = b_is_wrong(&["1"], &[]);
    for (now, changed, said) in [
        (Some(&mended), &["1"][..], "3 of the 4 places checked"),
        (None, &[][..], "3 of the 3 places checked"),
    ] {
        let after = rescan(&before, now, &["2", "3", "4"], changed, true);
        assert_eq!(after.rows.len(), 1, "{:?}", after.texts());
        let row = for_the_app(&after.rows)[0];
        assert_eq!((row.path.as_str(), row.severity.as_str()), ("2", "high"));
        assert_eq!(row.kind, Some(FindingKind::Defect));
        assert!(row.detail.contains(said), "{}", row.detail);
    }
}

/// The file with the row for the whole app stays: the row keeps its place and its key, says the
/// counts of today, and no second one comes from the files read again.
#[test]
fn the_row_for_the_app_is_one_with_the_counts_of_today() {
    let before = b_is_wrong(&[], &["1", "2", "3", "4"]);
    let now = b_is_wrong(&["new"], &["new", "new"]);
    let after = rescan(&before, Some(&now), &["1", "2", "3", "4"], &["new"], true);
    let row = for_the_app(&after.rows);
    assert_eq!(row.len(), 1, "{:?}", after.texts());
    assert_eq!(row[0].path, "1");
    assert_eq!(row[0].snippet, for_the_app(&rows_of(&before))[0].snippet);
    let said = &row[0].detail;
    assert!(said.contains("6 of the 7 places checked"), "{said}");
    assert!(!said.contains("4 of the 4"), "{said}");
}

/// Most of the wrong places are mended. The app does not take the wrong way any more, so each place
/// that still does has a row of its own.
#[test]
fn every_place_has_a_row_when_the_app_leaves_the_wrong_way() {
    let mut before = b_is_wrong(&[], &["1", "2", "3", "4"]);
    before.options[1].places[3].checked = false;
    let now = b_is_wrong(&["1", "2"], &[]);
    let after = rescan(&before, Some(&now), &["3", "4"], &["1", "2"], true);
    assert!(for_the_app(&after.rows).is_empty(), "{:?}", after.texts());
    assert_eq!(wrong_places(&after.rows), ["3"], "{:?}", after.texts());
    let row = after.rows.iter().find(|f| f.path == "3").unwrap();
    assert_eq!((row.severity.as_str(), row.needs_review), ("high", true));
    let held = |f: &&Finding| f.rule_id == OPEN_QUESTION_RULE && f.path == "4";
    assert_eq!(after.rows.iter().filter(held).count(), 1);
    // The next rescan keeps them as they are.
    let again = next(&after, None, &["1", "2", "3", "4"], &[]);
    assert_eq!(again.rows.len(), after.rows.len(), "{:?}", again.texts());
}

/// The files read again take the wrong way, the repository another one or none: a row for the whole
/// app would be wrong, and each of the places has its own.
#[test]
fn a_wrong_way_of_the_files_read_again_is_not_said_of_the_app() {
    let now = b_is_wrong(&[], &["n1", "n2"]);
    assert_eq!(for_the_app(&rows_of(&now)).len(), 1);
    let unchanged = ["1", "2", "3", "4", "5"];
    for (before, places) in [
        (b_is_wrong(&unchanged, &[]), vec!["n1", "n2"]),
        (
            b_is_wrong(&["1", "2", "3"], &["4", "5"]),
            vec!["4", "5", "n1", "n2"],
        ),
    ] {
        let after = rescan(&before, Some(&now), &unchanged, &["n1", "n2"], true);
        assert!(for_the_app(&after.rows).is_empty(), "{:?}", after.texts());
        assert_eq!(wrong_places(&after.rows), places, "{:?}", after.texts());
    }
}

/// A problem of the agent said it for the whole app, so there was no other row. Its file is mended.
#[test]
fn a_mended_problem_does_not_take_the_other_wrong_places_along() {
    let before = b_is_wrong(&[], &["1", "2", "3", "4"]);
    let mut prior = ScanManifest::default();
    prior.conventions.insert(REPO.to_string(), vec![before]);
    let now = b_is_wrong(&["1"], &[]);
    let unchanged = ["2", "3", "4"];
    let after = after(&prior, Some(&now), &unchanged, &["1"], vec![], vec![]);
    assert_eq!(for_the_app(&after.rows).len(), 1, "{:?}", after.texts());
}

/// A problem of the agent was judged by the way of the app, which was the wrong one. When the app
/// leaves it, a ruling of the reviewer later still finds the places.
#[test]
fn the_places_keep_their_rows_when_the_reviewer_rules_later() {
    use camerata_api_types::decisions::{StandardChoice, StandardRuling};
    let before = b_is_wrong(&[], &["1", "2", "3", "4"]);
    let mut prior = ScanManifest::default();
    prior.conventions.insert(REPO.to_string(), vec![before]);
    let mut problem = a_problem("4");
    problem.evaluated_option_id = Some("b".to_string());
    problem
        .captures
        .insert(FINDER_PROBLEM_CAPTURE.to_string(), "1".to_string());
    let now = b_is_wrong(&["1", "2"], &[]);
    let changed = ["1", "2"];
    let mut after = after(
        &prior,
        Some(&now),
        &["3", "4"],
        &changed,
        vec![problem],
        vec![],
    );
    assert!(wrong_places(&after.rows).contains(&"3"));
    let ruling = StandardRuling {
        id: "std-1".to_string(),
        repo: REPO.to_string(),
        rule_id: RULE.to_string(),
        choice: StandardChoice::Accept {
            option_id: "a".to_string(),
        },
        reason: String::new(),
        decided_by: "someone".to_string(),
        decided_at: "today".to_string(),
        run_id: "run".to_string(),
        engine_version: "1".to_string(),
        revoked_at: None,
    };
    conventions::resolve(&mut after.rows, &mut after.records, &[ruling]);
    let places = wrong_places(&after.rows);
    assert!(places.contains(&"3"), "{:?}", after.texts());
}

/// A rule whose text names another severity today: the kept row of a wrong place has it.
#[test]
fn a_kept_wrong_place_has_the_severity_that_the_rule_names_today() {
    let mut before = b_is_wrong(&["1", "2", "3"], &["4"]);
    before.wrong_way_severity = Some("low".to_string());
    let corpus = the_rule(false);
    let now = b_is_wrong(&["new"], &[]);
    let after = after_four_of_a(Some(&corpus), before, now);
    let row = after.rows.iter().find(|f| f.path == "4").unwrap();
    assert_eq!(row.severity, "high");
    assert_eq!(after.record().wrong_way_severity.as_deref(), Some("high"));
}

fn the_rule(note_only: bool) -> RuleSet {
    let option = |id: &str, directive: &str, violates| RuleOption {
        id: id.to_string(),
        label: format!("way {id}"),
        directive: directive.to_string(),
        why: "w".to_string(),
        remediation: None,
        finding_headline: None,
        finding_detail: None,
        escalation: None,
        effort: None,
        violates,
    };
    let mut rule = camerata_rules::bare_rule(RULE, "universal");
    rule.kind = Some(RuleKind::Decision);
    rule.note_only = note_only;
    rule.options = vec![
        option("a", "Do it the a way.", false),
        option("b", "It is high when mail is lost.", !note_only),
    ];
    let mut corpus = RuleSet::default();
    corpus.push(rule);
    corpus
}

/// The earlier inspection is from before a wrong place had a row whatever the rest of the code does:
/// the code had no single way, so its wrong places had none. A departure row was a difference in
/// style then.
#[test]
fn the_wrong_places_of_an_older_inspection_get_their_rows() {
    let corpus = the_rule(false);
    let now = b_is_wrong(&["new"], &[]);
    for (mut before, wrong) in [
        (b_is_wrong(&["1", "2"], &["3", "4"]), vec!["3", "4"]),
        (b_is_wrong(&["1", "2", "3"], &["4"]), vec!["4"]),
    ] {
        before.wrong_way_severity = None;
        before.options[1].violates = false;
        let older = before.clone();
        before.options[1].violates = true;
        let mut after = {
            let mut prior = ScanManifest::default();
            let mut kept = rows_of(&older);
            prior.conventions.insert(REPO.to_string(), vec![before]);
            let part = Partition {
                changed: files(&["new"]),
                unchanged_count: 4,
                ..Partition::default()
            };
            let there = files(&["1", "2", "3", "4", "new"]);
            let ways = EarlierWays::of(Some(&prior), REPO, &there, &part).unwrap();
            let mut fresh = rows_of(&now);
            let rows = Rows {
                fresh: &mut fresh,
                kept: &mut kept,
                about_the_repo: &mut Vec::new(),
            };
            ways.join(Some(&corpus), vec![now.clone()], rows);
            kept.append(&mut fresh);
            kept
        };
        after.retain(conventions::is_engine_departure);
        assert_eq!(wrong_places(&after), wrong, "{after:?}");
        for f in &after {
            assert_eq!((f.severity.as_str(), f.needs_review), ("high", true));
        }
    }
}

/// A rule that only notes the way has the words of such a rule after a rescan too, and no place is a
/// departure or a fault.
#[test]
fn a_rule_that_only_notes_keeps_its_words() {
    let noted = |a: &[&str], b: &[&str]| {
        let mut c = counted(a, b);
        c.note_only = true;
        c
    };
    let corpus = the_rule(true);
    let four = ["1", "2", "3", "4"];
    for (now, said) in [
        (noted(&["new"], &[]), "The app uses \"way a\"."),
        (
            noted(&[], &["new"]),
            "4 of the 5 places checked use \"way a\".",
        ),
        (
            noted(&[], &["new", "new", "new"]),
            "The app uses more than one way: \"way a\" (4 places), \"way b\" (3 places).",
        ),
    ] {
        let after = after_four_of_a(Some(&corpus), noted(&four, &[]), now);
        assert_eq!(after.rows.len(), 1, "{:?}", after.texts());
        let text = &after.way().unwrap().detail;
        assert_eq!(*text, format!("{said} {}", crate::note_only::NOTE));
    }
}

/// A listed place that nobody could check is a question of its own and is not counted as checked,
/// in the row about the way as in a full inspection.
#[test]
fn a_place_that_could_not_be_checked_is_not_counted_as_checked() {
    let four = ["1", "2", "3", "4"];
    let mut now = counted(&[], &["new"]);
    now.options[1].places[0].checked = false;
    let before = counted(&four, &[]);
    let after = rescan(&before, Some(&now), &four, &["new"], true);
    let held = |f: &&Finding| f.rule_id == OPEN_QUESTION_RULE && f.path == "new";
    assert_eq!(after.rows.iter().filter(held).count(), 1);
    let way = after.way().unwrap();
    let Some(FindingKind::ConventionObserved(kind)) = &way.kind else {
        panic!("{way:?}");
    };
    assert_eq!((kind.checked_places, kind.open_places), (Some(4), 1));
    let said = "1 place could not be checked and is a question of its own.";
    assert_eq!(way.detail.matches(said).count(), 1, "{}", way.detail);
    let mut loaded = after.rows.clone();
    conventions::complete_observed_rows(&mut loaded, &after.records);
    assert_eq!(loaded, after.rows);
}

/// A file read again that is mended in part does not follow the wrong way on its own, so its review
/// made a row for the wrong place that is left. One row speaks for the whole app, so that place has
/// none beside it, and neither has one that an earlier rescan left there.
#[test]
fn a_file_mended_in_part_adds_no_row_beside_the_one_for_the_app() {
    let before = b_is_wrong(&[], &["1", "1", "2", "2", "3", "3"]);
    let mut now = b_is_wrong(&["3"], &["3"]);
    now.options[1].places.push(CensusPlace {
        path: "3".to_string(),
        line: 99,
        ..CensusPlace::default()
    });
    assert_eq!(wrong_places(&rows_of(&now)), ["3"]);
    let after = rescan(&before, Some(&now), &["1", "2"], &["3"], true);
    assert_eq!(for_the_app(&after.rows).len(), 1, "{:?}", after.texts());
    assert_eq!(after.rows.len(), 1, "{:?}", after.texts());

    let mut left = After {
        records: after.records,
        rows: after.rows,
    };
    let of_its_own = b_is_wrong(&["1", "1", "1"], &["2"]);
    left.rows.extend(rows_of(&of_its_own));
    let again = next(&left, None, &["1", "2", "3"], &[]);
    assert_eq!(for_the_app(&again.rows).len(), 1, "{:?}", again.texts());
    assert_eq!(again.rows.len(), 1, "{:?}", again.texts());
}

/// A problem of the agent under the rule that is about the wrong way takes the place of the row for the
/// whole app. The wrong place of a file read again keeps its own row then.
#[test]
fn a_wrong_place_keeps_its_row_where_no_row_speaks_for_the_app() {
    let before = b_is_wrong(&[], &["1", "1", "2", "2", "3", "3"]);
    let mut prior = ScanManifest::default();
    prior.conventions.insert(REPO.to_string(), vec![before]);
    let mut problem = a_problem("1");
    // At a counted place of the wrong way. One about something else says nothing for the app.
    problem.line = prior.conventions[REPO][0].options[1].places[0].line;
    problem
        .captures
        .insert(FINDER_PROBLEM_CAPTURE.to_string(), "1".to_string());
    let now = b_is_wrong(&["3"], &["3"]);
    let after = after(
        &prior,
        Some(&now),
        &["1", "2"],
        &["3"],
        vec![problem],
        vec![],
    );
    assert!(for_the_app(&after.rows).is_empty(), "{:?}", after.texts());
    assert_eq!(wrong_places(&after.rows), ["3"], "{:?}", after.texts());
}

/// The reviewer named a line that is not in the file, so the row for the whole app names no file and
/// no change of a file takes it along. It goes with the last place of its way.
#[test]
fn the_row_for_the_app_goes_with_the_last_wrong_place() {
    let mut before = b_is_wrong(&[], &["1"]);
    before.options[1].places[0].checked = false;
    let mut rows = rows_of(&before);
    for f in &mut rows {
        (f.path, f.line, f.located) = (String::new(), 0, false);
    }
    assert_eq!(for_the_app(&rows).len(), 1);
    let mended = b_is_wrong(&["1"], &[]);
    let nothing = b_is_wrong(&[], &[]);
    for (now, changed) in [
        (Some(&mended), &["1"][..]),
        (Some(&nothing), &["1"][..]),
        (None, &[][..]),
    ] {
        let mut prior = ScanManifest::default();
        prior
            .conventions
            .insert(REPO.to_string(), vec![before.clone()]);
        let after = after(&prior, now, &["2"], changed, vec![], rows.clone());
        assert!(for_the_app(&after.rows).is_empty(), "{:?}", after.texts());
        let again = next(&after, None, &["1", "2"], &[]);
        assert!(for_the_app(&again.rows).is_empty(), "{:?}", again.texts());
    }
}

const IN_A_TEST: &str = "src/c.test.ts";

/// The rows that a rescan makes for the places of a wrong way have the severity of a full inspection,
/// which rates a place in a test file low and says that it is one.
#[test]
fn a_wrong_place_in_a_test_file_is_low() {
    let mut before = b_is_wrong(&[], &["1", "2", IN_A_TEST, "4"]);
    let severities = |rows: &[Finding]| -> Vec<(String, String, bool)> {
        let wrong = rows.iter().filter(|f| conventions::is_wrong_way_row(f));
        let mut all: Vec<_> = wrong
            .map(|f| (f.path.clone(), f.severity.clone(), f.in_test))
            .collect();
        all.sort();
        all
    };
    let of =
        |path: &str, severity: &str, in_test| (path.to_string(), severity.to_string(), in_test);
    let should = [of("4", "high", false), of(IN_A_TEST, "low", true)];
    let now = b_is_wrong(&["1", "2"], &[]);
    let after = rescan(&before, Some(&now), &[IN_A_TEST, "4"], &["1", "2"], true);
    assert_eq!(severities(&after.rows), should, "{:?}", after.texts());
    let again = next(&after, None, &["1", "2", IN_A_TEST, "4"], &[]);
    assert_eq!(severities(&again.rows), should);

    // The files read again have the way of the app, which is not theirs.
    let right = b_is_wrong(&["1", "2", "5", "6", "7", "8"], &[]);
    let wrong = b_is_wrong(&[], &[IN_A_TEST, "4"]);
    let unchanged = ["1", "2", "5", "6", "7", "8"];
    let after = rescan(&right, Some(&wrong), &unchanged, &[IN_A_TEST, "4"], true);
    assert_eq!(severities(&after.rows), should, "{:?}", after.texts());

    // The rule names another severity today.
    before = b_is_wrong(&["1", "2", "3"], &[IN_A_TEST]);
    before.wrong_way_severity = Some("medium".to_string());
    let mut kept = rated(rows_of(&before));
    let mut prior = ScanManifest::default();
    prior.conventions.insert(REPO.to_string(), vec![before]);
    let there = files(&["1", "2", "3", IN_A_TEST, "new"]);
    let part = Partition {
        changed: files(&["new"]),
        unchanged_count: 4,
        ..Partition::default()
    };
    let ways = EarlierWays::of(Some(&prior), REPO, &there, &part).unwrap();
    let rows = Rows {
        fresh: &mut Vec::new(),
        kept: &mut kept,
        about_the_repo: &mut Vec::new(),
    };
    ways.join(
        Some(&the_rule(false)),
        vec![b_is_wrong(&["new"], &[])],
        rows,
    );
    assert_eq!(severities(&kept), [of(IN_A_TEST, "low", true)]);
}

/// How many places the rows about places that are always wrong tell of.
fn told(after: &After) -> usize {
    let wrong = after
        .rows
        .iter()
        .filter(|f| conventions::is_wrong_way_row(f));
    wrong.map(conventions::stands_for).sum()
}

/// An inspection lists ten places of a way and gives the rest in one row without a file. The kept files
/// have such a row and the files read again need one too: both are there and differ in their text.
#[test]
fn the_rest_of_the_wrong_places_is_told_for_both_halves() {
    let (a, kept, new) = (names("a", 40), names("b", 20), names("c", 20));
    let with_a_rest = |a: &[String], b: &[String]| {
        let mut c = b_is_wrong(&of(a), &of(b));
        listed(&mut c);
        c
    };
    let rests = |after: &After| {
        let rows = after.rows.iter().filter(|f| f.path.is_empty());
        let wrong = rows.filter(|f| conventions::is_wrong_way_row(f));
        wrong.map(|f| f.snippet.clone()).collect::<Vec<_>>()
    };
    let unchanged = |a: &[String]| [a, &kept].concat();

    // The code had no single way, and the files read again take the wrong one.
    let before = with_a_rest(&a[..20], &kept);
    let now = with_a_rest(&[], &new);
    let after = rescan(
        &before,
        Some(&now),
        &of(&unchanged(&a[..20])),
        &of(&new),
        true,
    );
    assert_eq!(told(&after), 40, "{:?}", after.texts());
    let rest = rests(&after);
    assert_eq!(rest.len(), 2, "{rest:?}");
    assert_ne!(rest[0], rest[1]);

    // The app took the wrong way, and the files read again don't.
    let before = with_a_rest(&[], &kept);
    let now = with_a_rest(&a, &new);
    let changed = [a.clone(), new.clone()].concat();
    let after = rescan(&before, Some(&now), &of(&kept), &of(&changed), true);
    assert_eq!(told(&after), 40, "{:?}", after.texts());
    let rest = rests(&after);
    assert_eq!(rest.len(), 2, "{rest:?}");
    assert_ne!(rest[0], rest[1]);
    // Nothing is told twice by the next one.
    let all = [kept.clone(), changed].concat();
    let again = next(&after, None, &of(&all), &[]);
    assert_eq!(told(&again), 40, "{:?}", again.texts());
}
