//! A check and the reviewer report one problem of one rule: one row, and nothing either said is
//! lost. Two problems stay two. The code and every value are made up.

use super::collapse::{collapse_identical, collapse_identical_in, mark_located, CollapseOutcome};
use super::mapping::ToolMap;
use crate::ai_audit::agent_finder::reply::{
    FINDER_END_LINE_CAPTURE, FINDER_NAMED_FAULT_CAPTURE, FINDER_PROBLEM_CAPTURE, FINDER_WHY_CAPTURE,
};
use crate::ai_audit::{resolve_finding_lines, told_line, HEADLINE_SEP};
use crate::conventions::{is_engine_departure, row_range, CONVENTION_PLACE_CAPTURE};
use crate::onboard::evidence_check::{
    verify_evidence, EVIDENCE_UNVERIFIED_CAPTURE, MODEL_WRITTEN_CAPTURE, QUOTE_MOVED_FROM_CAPTURE,
};
use crate::onboard::Finding;

const PATH: &str = "src/forecast.ts";
const SQL: &str = "SEC-NO-RAW-SQL-CONCAT-1";
const SECRETS: &str = "SEC-NO-HARDCODED-SECRETS-1";
const WHY: &str = "Anyone who sends a city name can read the whole table.";

/// Twenty lines; the fourteenth holds what the check matched.
fn file() -> Vec<(String, String)> {
    let text: String = (1..=20)
        .map(|n| format!("    const step{n} = load({n});\n"))
        .collect();
    vec![(PATH.to_string(), text)]
}

fn line_text(n: usize) -> String {
    format!("const step{n} = load({n});")
}

fn check(rule: &str, line: usize) -> Finding {
    Finding {
        repo: "acme/weather".to_string(),
        path: PATH.to_string(),
        line,
        rule_id: rule.to_string(),
        severity: "high".to_string(),
        snippet: line_text(line),
        detail: "The rule in one sentence.".to_string(),
        located: true,
        ..Finding::default()
    }
}

/// The reviewer's row on the lines `from` to `to`, quoting `code`.
fn reviewer(rule: &str, from: usize, to: usize, code: &str) -> Finding {
    let mut f = check(rule, from);
    f.severity = "critical".to_string();
    f.confidence = Some("high".to_string());
    f.snippet = code.to_string();
    f.detail = format!("City names reach the query{HEADLINE_SEP}{WHY}");
    for (key, value) in [
        (MODEL_WRITTEN_CAPTURE, "1".to_string()),
        (FINDER_PROBLEM_CAPTURE, "1".to_string()),
        (FINDER_END_LINE_CAPTURE, to.to_string()),
        (
            FINDER_WHY_CAPTURE,
            "The query is built from text.".to_string(),
        ),
    ] {
        f.captures.insert(key.to_string(), value);
    }
    f
}

/// The reviewer's rows anchored to the file as its own stage does it, then both collapsed.
fn collapsed(checks: Vec<Finding>, reviewers: Vec<Finding>) -> CollapseOutcome {
    collapsed_in(&file(), checks, reviewers)
}

fn collapsed_in(
    files: &[(String, String)],
    checks: Vec<Finding>,
    mut reviewers: Vec<Finding>,
) -> CollapseOutcome {
    mark_located(&mut reviewers, files);
    let mut rows = reviewers;
    rows.extend(checks);
    collapse_identical_in(rows, &ToolMap::builtin(), files)
}

/// Two lines without their indentation: a quote that is not one piece of the file.
fn two_lines(from: usize) -> String {
    format!("{}\n{}", line_text(from), line_text(from + 1))
}

#[test]
fn a_reviewers_row_on_the_checks_line_is_one_row_with_it_however_it_quotes() {
    // The last one leaves the line between two lines out.
    let shortened = format!("{} ... {}", line_text(14), line_text(16));
    for quote in [two_lines(14), line_text(14), shortened] {
        let out = collapsed(vec![check(SQL, 14)], vec![reviewer(SQL, 14, 16, &quote)]);
        assert_eq!(out.rows.len(), 1, "{quote}");
        assert_eq!(out.collapsed.len(), 1, "{quote}");
    }
}

/// Folded into the check's row, an invented quote would be looked for no more, and its severity
/// and its words would reach the client with nobody asked.
#[test]
fn a_reviewers_row_whose_quote_is_not_in_the_file_stays_a_row_and_is_held() {
    let invented = [
        "db.run(sql + city)\ndb.close()".to_string(),
        // One part of it is there, the other is not.
        format!("{} ... db.close(sql + city)", line_text(14)),
        // It is in the file, but not where the row stands.
        two_lines(2),
        String::new(),
    ];
    for quote in &invented {
        for from in [14, 10] {
            let mut rows =
                collapsed(vec![check(SQL, 14)], vec![reviewer(SQL, from, 16, quote)]).rows;
            assert_eq!(rows.len(), 2, "{from}: {quote}");
            assert_eq!(rows[1].severity, "high", "{from}: {quote}");
            verify_evidence(&mut rows, &file(), None);
            let held = |f: &Finding| f.captures.contains_key(EVIDENCE_UNVERIFIED_CAPTURE);
            let quotes = !quote.is_empty() && *quote != two_lines(2);
            assert!(!held(&rows[1]), "{from}: {quote}");
            assert!(held(&rows[0]) || !quotes, "{from}: {quote}");
        }
    }
}

/// A step that has no files at hand joins only what is known to be in them.
#[test]
fn without_the_files_a_quote_that_is_not_located_joins_nothing() {
    let mut rows = vec![reviewer(SQL, 14, 16, &two_lines(14))];
    mark_located(&mut rows, &file());
    rows.push(check(SQL, 14));
    assert_eq!(collapse_identical(rows, &ToolMap::builtin()).rows.len(), 2);
}

#[test]
fn a_reviewers_row_is_one_with_the_only_place_of_the_check_it_covers() {
    let out = collapsed(
        vec![check(SQL, 14)],
        vec![reviewer(SQL, 7, 18, &line_text(7))],
    );
    assert_eq!(out.rows.len(), 1, "seven lines apart, and covered");
    let out = collapsed(
        vec![check(SQL, 14)],
        vec![reviewer(SQL, 7, 9, &line_text(7))],
    );
    assert_eq!(out.rows.len(), 2, "seven lines apart, and not covered");
}

#[test]
fn the_joined_row_keeps_every_place_the_explanation_and_the_higher_severity() {
    let out = collapsed(
        vec![check(SQL, 14)],
        vec![reviewer(SQL, 10, 16, &two_lines(10))],
    );
    let row = &out.rows[0];
    assert_eq!((row.line, row.snippet.as_str()), (14, &*line_text(14)));
    assert_eq!(row.severity, "critical");
    assert!(row.detail.starts_with("The rule in one sentence."));
    assert!(row.detail.ends_with(WHY), "{}", row.detail);
    assert_eq!(row.flagged_by.len(), 1);
    assert_eq!(row.flagged_by[0].line, 10);
    assert_eq!(row.captures[FINDER_END_LINE_CAPTURE], "16");
    assert_eq!(
        row.captures[FINDER_WHY_CAPTURE],
        "The query is built from text."
    );
    assert!(
        !crate::possible_false_positive::is_agent_row(row),
        "it is still the check's row"
    );
}

/// The rows the collapse always joined lost the reviewer's explanation.
#[test]
fn a_reviewers_row_that_quotes_the_line_itself_keeps_its_explanation_too() {
    let out = collapsed(
        vec![check(SQL, 14)],
        vec![reviewer(SQL, 14, 14, &line_text(14))],
    );
    assert_eq!(out.rows.len(), 1);
    assert!(out.rows[0].detail.ends_with(WHY), "{}", out.rows[0].detail);
}

#[test]
fn two_problems_stay_two_rows() {
    let quote = &two_lines(10);
    // Two places of the check, one row over both.
    let out = collapsed(
        vec![check(SQL, 12), check(SQL, 14)],
        vec![reviewer(SQL, 10, 16, quote)],
    );
    assert_eq!(out.rows.len(), 3);
    // Two rows of the reviewer over one place: the check takes in one.
    let mut second = reviewer(SQL, 6, 18, &two_lines(6));
    second
        .captures
        .insert(FINDER_PROBLEM_CAPTURE.to_string(), "2".to_string());
    let out = collapsed(
        vec![check(SQL, 14)],
        vec![reviewer(SQL, 10, 16, quote), second],
    );
    assert_eq!(out.rows.len(), 2);
    // Another rule, a row held for review, another object.
    let on_line = &two_lines(14);
    let other_rule = reviewer("SEC-NO-DISABLED-TLS-1", 14, 16, on_line);
    let mut held = reviewer(SQL, 14, 16, on_line);
    held.needs_review = true;
    let mut other_object = reviewer(SQL, 10, 16, quote);
    other_object
        .captures
        .insert("table".to_string(), "cities".to_string());
    let mut on_orders = check(SQL, 14);
    on_orders
        .captures
        .insert("table".to_string(), "orders".to_string());
    for (check, reviewers) in [
        (check(SQL, 14), other_rule),
        (check(SQL, 14), held),
        (on_orders, other_object),
    ] {
        assert_eq!(collapsed(vec![check], vec![reviewers]).rows.len(), 2);
    }
}

/// The redacted forms a row carries; no value stands here.
const ONE_KEY: &str = "const forecastKey = \"fk_live_\u{2026}ab12 (32 chars)\";";
const OTHER_KEY: &str = "const mapsKey = \"mk_live_\u{2026}cd34 (32 chars)\";";

#[test]
fn two_secrets_are_one_row_only_when_they_are_the_same_credential() {
    let on = |line: usize, code: &str| {
        let mut f = check(SECRETS, line);
        f.snippet = code.to_string();
        f
    };
    let rest = "send(forecast);";
    let text: String = (1..=20)
        .map(|n| match n {
            13 => format!("    {rest}\n"),
            14 => format!("    {ONE_KEY}\n"),
            15 => format!("    {OTHER_KEY}\n"),
            16 => format!("    {rest}\n"),
            _ => format!("    {}\n", line_text(n)),
        })
        .collect();
    let files = [(PATH.to_string(), text)];
    let rows = |from: usize, quote: &str| {
        let reviewers = reviewer(SECRETS, from, 15, quote);
        collapsed_in(&files, vec![on(14, ONE_KEY)], vec![reviewers])
            .rows
            .len()
    };
    let (one, other) = (format!("{rest}\n{ONE_KEY}"), format!("{OTHER_KEY}\n{rest}"));
    let no_key = format!("{}\n{rest}", line_text(12));
    // On one line: the same credential, and a quote that shows none.
    assert_eq!(rows(14, &one), 1);
    assert_eq!(rows(14, &no_key), 1);
    // On covered lines: the same credential only.
    assert_eq!(rows(12, &one), 1);
    assert_eq!(rows(12, &no_key), 2);
    // Another credential, wherever the reviewer puts it.
    assert_eq!(rows(12, &other), 2);
    assert_eq!(rows(14, &other), 2);
}

/// The reviewer's rows as its own stage hands them on: moved to where their quote starts first.
fn collapsed_after_the_move(
    files: &[(String, String)],
    checks: Vec<Finding>,
    mut reviewers: Vec<Finding>,
) -> CollapseOutcome {
    resolve_finding_lines(&mut reviewers, files);
    collapsed_in(files, checks, reviewers)
}

/// How many rows are left of checks on `lines` and one row of the reviewer that names the lines
/// `from` to `to` and quotes two lines from `quoted` on.
fn rows_left(lines: &[usize], (from, to): (usize, usize), quoted: usize) -> usize {
    let checks = lines.iter().map(|&line| check(SQL, line)).collect();
    let reviewers = vec![reviewer(SQL, from, to, &two_lines(quoted))];
    collapsed_after_the_move(&file(), checks, reviewers)
        .rows
        .len()
}

#[test]
fn a_moved_row_is_not_joined_to_the_check_on_the_first_line_of_its_quote() {
    for named in [(2, 4), (20, 20)] {
        assert_eq!(rows_left(&[14], named, 14), 2, "{named:?}");
    }
    // Nor to the check on the line it named, whose code it does not quote.
    assert_eq!(rows_left(&[4], (4, 4), 14), 2);
}

#[test]
fn a_moved_row_is_joined_by_the_lines_it_named() {
    // The quote starts far down inside the named lines and shows the check's line.
    assert_eq!(rows_left(&[11], (5, 18), 11), 1);
    assert_eq!(rows_left(&[12], (5, 18), 11), 1);
    // The quote starts just above the named line.
    assert_eq!(rows_left(&[14], (14, 16), 11), 1);
    // With a check on the named line and one on the quote, either may be meant.
    assert_eq!(rows_left(&[14, 16], (14, 14), 16), 3);
    assert_eq!(rows_left(&[5, 11], (5, 18), 11), 3);
}

/// Two faults of one rule in one function: the check found the one, the reviewer quotes the other.
#[test]
fn a_quote_inside_the_named_lines_that_does_not_show_the_check_is_another_problem() {
    for quoted in [&line_text(12), &two_lines(12)] {
        let reviewers = vec![reviewer(SQL, 10, 16, quoted)];
        let out = collapsed_after_the_move(&file(), vec![check(SQL, 14)], reviewers);
        assert_eq!(out.rows.len(), 2, "{quoted}");
    }
    assert_eq!(rows_left(&[8], (5, 18), 11), 2);
    assert_eq!(rows_left(&[14], (14, 14), 16), 2);
    // The head of the function says nothing against it.
    assert_eq!(rows_left(&[14], (10, 16), 10), 1);
    // A line left out with dots is not shown.
    let gap = format!("{}\n...\n    {}", line_text(12), line_text(15));
    let reviewers = vec![reviewer(SQL, 10, 16, &gap)];
    let out = collapsed_after_the_move(&file(), vec![check(SQL, 14)], reviewers);
    assert_eq!(out.rows.len(), 2);
}

/// Another object is another problem, also on the line a moved row now stands on.
#[test]
fn a_moved_row_about_another_object_stays_apart() {
    let about = |mut f: Finding, table: &str| {
        f.captures.insert("table".to_string(), table.to_string());
        f
    };
    let on_orders = about(check(SQL, 11), "orders");
    let on_cities = about(reviewer(SQL, 5, 18, &two_lines(11)), "cities");
    let out = collapsed_after_the_move(&file(), vec![on_orders], vec![on_cities]);
    assert_eq!(out.rows.len(), 2);
}

#[test]
fn the_joined_row_covers_all_the_lines_a_moved_row_named_and_was_not_moved_itself() {
    let reviewers = vec![reviewer(SQL, 5, 18, &two_lines(11))];
    let rows = collapsed_after_the_move(&file(), vec![check(SQL, 12)], reviewers).rows;
    assert_eq!((rows.len(), rows[0].line), (1, 12));
    assert_eq!(row_range(&rows[0]), (5, 18));
    assert_eq!(told_line(&rows[0]), 12);
    assert!(!rows[0].captures.contains_key(QUOTE_MOVED_FROM_CAPTURE));
    assert_eq!(rows[0].flagged_by[0].line, 11);
}

/// A password leaves no part of itself in a row, so nothing in two rows shows that they are about
/// one. A quote that shows the check's line, and no other place of the check, does.
#[test]
fn a_quote_that_shows_the_checks_line_is_about_its_credential() {
    let password = |name: &str| format!("const {name}Password = \"\u{2026} (14 chars)\";");
    let codes = [ONE_KEY.to_string(), password("mail"), password("report")];
    // The three stand on the lines 14, 15 and 17.
    let text: String = (1..=20)
        .map(|n| match n {
            14 => format!("    {}\n", codes[0]),
            15 => format!("    {}\n", codes[1]),
            17 => format!("    {}\n", codes[2]),
            _ => format!("    {}\n", line_text(n)),
        })
        .collect();
    let files = [(PATH.to_string(), text)];
    let line = |n: usize| files[0].1.lines().nth(n - 1).unwrap().trim().to_string();
    let left =
        |checks: &[usize], named: (usize, usize), quoted: std::ops::RangeInclusive<usize>| {
            let on = |&n: &usize| {
                let mut f = check(SECRETS, n);
                f.snippet = line(n);
                f
            };
            let quote: Vec<String> = quoted.map(line).collect();
            let reviewers = vec![reviewer(SECRETS, named.0, named.1, &quote.join("\n"))];
            collapsed_after_the_move(&files, checks.iter().map(on).collect(), reviewers)
                .rows
                .len()
        };
    for quoted in [15..=16, 13..=15] {
        assert_eq!(left(&[15], (5, 18), quoted.clone()), 1, "{quoted:?}");
        assert_eq!(left(&[15], (15, 16), quoted.clone()), 1, "{quoted:?}");
    }
    // The quote shows two places of the check, or not the line of this one.
    assert_eq!(left(&[15, 17], (5, 18), 15..=17), 3);
    assert_eq!(left(&[15], (5, 18), 5..=6), 2);
    assert_eq!(left(&[15], (5, 18), 17..=18), 2);
}

/// Two rows of one title, named at two lines, whose quotes start at one line.
#[test]
fn two_moved_rows_that_show_two_secrets_stay_two() {
    let text: String = (1..=20)
        .map(|n| match n {
            15 => format!("    {ONE_KEY}\n"),
            16 => format!("    {OTHER_KEY}\n"),
            _ => format!("    {}\n", line_text(n)),
        })
        .collect();
    let files = [(PATH.to_string(), text)];
    let first = format!("{}\n    {ONE_KEY}", line_text(14));
    let second = format!("{}\n...\n    {OTHER_KEY}", line_text(14));
    let rows = vec![
        reviewer(SECRETS, 2, 2, &first),
        reviewer(SECRETS, 20, 20, &second),
    ];
    let mut moved = rows.clone();
    resolve_finding_lines(&mut moved, &files);
    assert!(moved.iter().all(|f| f.line == 14), "{moved:#?}");
    // The step on the finished rows, where a quote with a gap counts as in the file.
    moved.iter_mut().for_each(|f| f.located = true);
    let out = collapse_identical_in(moved, &ToolMap::builtin(), &files);
    assert_eq!(out.rows.len(), 2);
}

/// The engine's own row about a place that departs from the standard of `rule`.
fn note(rule: &str, line: usize) -> Finding {
    let mut f = check(rule, line);
    f.severity = "low".to_string();
    f.detail = "This place uses another way.".to_string();
    f.captures
        .insert(CONVENTION_PLACE_CAPTURE.to_string(), "other".to_string());
    f
}

#[test]
fn the_engines_note_is_no_check_for_a_problem_of_the_reviewer() {
    for quote in [two_lines(14), line_text(14)] {
        let out = collapsed(vec![note(SQL, 14)], vec![reviewer(SQL, 14, 16, &quote)]);
        assert_eq!(out.rows.len(), 2, "{quote}");
    }
    // The look-alike: the row of a check at the same place.
    let out = collapsed(
        vec![check(SQL, 14)],
        vec![reviewer(SQL, 14, 16, &two_lines(14))],
    );
    assert_eq!(out.rows.len(), 1);
}

/// A ruling on the standard removes the engine's row, so the row of a check is never the one that
/// went into it, whatever the two are rated.
#[test]
fn a_check_and_the_engines_note_become_the_row_of_the_check() {
    for (checked, noted) in [("high", "low"), ("low", "high"), ("low", "low")] {
        for note_first in [true, false] {
            let (mut c, mut n) = (check(SQL, 14), note(SQL, 14));
            (c.severity, n.severity) = (checked.to_string(), noted.to_string());
            let rows = if note_first { vec![n, c] } else { vec![c, n] };
            for reviewers in [vec![], vec![reviewer(SQL, 14, 15, &two_lines(14))]] {
                let with_reviewer = !reviewers.is_empty();
                let out = collapsed(rows.clone(), reviewers);
                assert_eq!(out.rows.len(), 1, "{checked} {noted} {note_first}");
                assert!(!is_engine_departure(&out.rows[0]));
                assert!(out.rows[0].detail.starts_with("The rule in one sentence."));
                assert_eq!(out.rows[0].detail.contains(WHY), with_reviewer);
            }
        }
    }
}

/// The row of a check that is one with a fault the rule's text names keeps the mark, so a later merge
/// does not make it one with the engine's row either.
#[test]
fn a_check_that_is_one_with_a_named_fault_stays_beside_the_engines_note() {
    let mut fault = reviewer(SQL, 14, 14, &line_text(14));
    fault
        .captures
        .insert(FINDER_NAMED_FAULT_CAPTURE.to_string(), SQL.to_string());
    let joined = collapsed(vec![check(SQL, 14)], vec![fault]).rows;
    assert_eq!(joined.len(), 1);
    let mut again = joined;
    again.push(note(SQL, 14));
    let out = collapse_identical_in(again, &ToolMap::builtin(), &file());
    assert_eq!(out.rows.len(), 2);
}

/// Of the rules of one group one speaks for a place. When that is the reviewer's rule its row stays,
/// so the engine's note may go into it; when it is the note's, the reviewer's row is kept beside it.
#[test]
fn the_engines_note_goes_only_into_a_problem_that_speaks_for_its_rule() {
    const FIRST: &str = "ARCH-STRICT-LAYERING-1";
    const LATER: &str = "ARCH-SERVICE-DI-1";
    let problem = |rule: &str| reviewer(rule, 14, 14, &line_text(14));
    let out = collapsed(vec![note(LATER, 14)], vec![problem(FIRST)]);
    assert_eq!(out.rows.len(), 1);
    assert_eq!(out.rows[0].rule_id, FIRST);
    assert!(!is_engine_departure(&out.rows[0]));
    let out = collapsed(vec![note(FIRST, 14)], vec![problem(LATER)]);
    assert_eq!(out.rows.len(), 2);
}
