//! A finding that moves to the line its quote of several lines starts on: what happens to its end
//! line, to its key, and to another finding that already stands there.

use super::*;
use crate::ai_audit::agent_finder::reply::FINDER_END_LINE_CAPTURE;
use crate::review_tree::{collapse_and_group, collapse_identical, mark_located, ToolMap};

const PATH: &str = "src/bookings.ts";
const WHOLE: &str = "\
export async function archiveBooking(id: string) {
  const booking = await bookings.find(id);
  await archive.store(booking);
  await mailer.tellTheOwner(booking);
  await bookings.remove(id);
}";

/// The file: `WHOLE` stands on the lines 11 to 16.
fn files() -> Vec<(String, String)> {
    let before = "// nothing to see here\n".repeat(10);
    vec![(PATH.to_string(), format!("{before}{WHOLE}\n"))]
}

fn cited(line: usize, quote: &str, title: &str) -> Finding {
    let mut f = site_finding("AI-NO-OWNER-CHECK", PATH, line, "high", quote);
    f.detail = format!("{title}{HEADLINE_SEP}{title}, in full.");
    f
}

/// The steps every tier runs on the rows a model wrote.
fn merged(rows: &[Finding]) -> Vec<Finding> {
    let mut rows = rows.to_vec();
    resolve_finding_lines(&mut rows, &files());
    dedup_findings_keep_max_severity(&mut rows);
    mark_located(&mut rows, &files());
    collapse_identical(rows, &ToolMap::builtin()).rows
}

#[test]
fn two_findings_that_only_now_stand_on_one_line_stay_two() {
    // One finding cites the line at fault and quotes the function, the other is about its head.
    let gap =
        "export async function archiveBooking(id: string) {\n...\n  await bookings.remove(id);";
    let head = "export async function archiveBooking(id: string) {";
    for quote in [WHOLE, gap] {
        let rows = [
            cited(24, quote, "The booking is removed before the mail is out"),
            cited(11, head, "Anybody may archive a booking"),
        ];
        for order in [[0, 1], [1, 0]] {
            let rows = order.map(|i| rows[i].clone());
            let after = merged(&rows);
            assert_eq!(after.len(), 2, "{after:#?}");
            assert!(after.iter().all(|f| f.line == 11), "both start at line 11");
            // The grouping that follows links rows and keeps each.
            assert_eq!(collapse_and_group(after, &files()).len(), 2);
        }
    }
}

#[test]
fn the_same_quote_told_at_two_lines_is_one_finding() {
    let rows = [
        cited(24, WHOLE, "Anybody may archive a booking"),
        cited(2, WHOLE, "Anybody may archive a booking"),
    ];
    let after = merged(&rows);
    assert_eq!(after.len(), 1, "{after:#?}");
    assert_eq!(after[0].line, 11);
}

#[test]
fn two_findings_with_one_quote_and_two_titles_stay_two() {
    // Both quote the whole function, so both now stand at its first line. The lines the model
    // named are far apart, or close to each other.
    let gap =
        "export async function archiveBooking(id: string) {\n...\n  await bookings.remove(id);";
    for quote in [WHOLE, gap] {
        for told in [[24, 2], [24, 26], [2, 24]] {
            let rows = [
                cited(told[0], quote, "Anybody may archive a booking"),
                cited(
                    told[1],
                    quote,
                    "The booking is removed before the mail is out",
                ),
            ];
            let after = merged(&rows);
            assert_eq!(after.len(), 2, "{told:?}: {after:#?}");
            for (row, old) in after.iter().zip(&rows) {
                assert_eq!((row.line, &row.detail), (11, &old.detail));
            }
        }
        // The same line named twice is one finding, as it is for every other quote.
        let same = [cited(24, quote, "One title"), cited(24, quote, "Another")];
        assert_eq!(merged(&same).len(), 1);
    }
}

#[test]
fn a_moved_finding_still_joins_the_row_of_a_check_that_it_stood_near() {
    const RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";
    let head = "export async function archiveBooking(id: string) {";
    let mut check = site_finding(RULE, PATH, 11, "high", head);
    check.detail = "The query is built from text.".to_string();
    let mut model = cited(8, WHOLE, "Anybody may archive a booking");
    model.rule_id = RULE.to_string();
    model.captures.insert(
        crate::onboard::evidence_check::MODEL_WRITTEN_CAPTURE.to_string(),
        "yes".to_string(),
    );
    assert_eq!(merged(&[check, model]).len(), 1);
}

#[test]
fn a_finding_inside_the_lines_it_quotes_keeps_its_line_and_what_hangs_on_it() {
    let mut f = cited(15, WHOLE, "The booking is removed before the mail is out");
    f.captures
        .insert(FINDER_END_LINE_CAPTURE.to_string(), "15".to_string());
    let mut rows = vec![f.clone()];
    resolve_finding_lines(&mut rows, &files());
    assert_eq!(rows, [f], "nothing about the row changes");
    // The writer of the fix is shown the code around the line the model named.
    let shown = fix_context_window(&files(), PATH, rows[0].line, 1);
    assert!(
        shown.contains("15:   await bookings.remove(id);"),
        "{shown}"
    );
    // The row of a check on that line is the same finding.
    let check = site_finding(
        "AI-NO-OWNER-CHECK",
        PATH,
        15,
        "high",
        "await bookings.remove(id);",
    );
    let after = merged(&[check, rows.remove(0)]);
    assert_eq!((after.len(), after[0].line), (1, 15), "{after:#?}");
}

#[test]
fn the_end_line_moves_with_the_line() {
    let end_after = |line: usize, end: usize| {
        let mut f = cited(line, WHOLE, "Anybody may archive a booking");
        f.captures
            .insert(FINDER_END_LINE_CAPTURE.to_string(), end.to_string());
        let mut rows = vec![f];
        resolve_finding_lines(&mut rows, &files());
        assert_eq!(rows[0].line, 11);
        rows[0].captures[FINDER_END_LINE_CAPTURE].clone()
    };
    // The named lines and the quoted ones (11 to 16) overlap: the end stays.
    assert_eq!(end_after(5, 40), "40");
    assert_eq!(end_after(5, 12), "12");
    assert_eq!(end_after(10, 11), "11");
    // They stand apart: as many lines, from the new line.
    assert_eq!(end_after(2, 4), "13");
    assert_eq!(end_after(30, 39), "20");
}

#[test]
fn the_lines_a_finding_names_around_its_quote_stay_its_lines() {
    let lines_after = |line: usize, end: usize, quote: &str| {
        let mut f = cited(line, quote, "Anybody may archive a booking");
        f.captures
            .insert(FINDER_END_LINE_CAPTURE.to_string(), end.to_string());
        let mut rows = vec![f];
        resolve_finding_lines(&mut rows, &files());
        (rows[0].line, crate::conventions::row_range(&rows[0]))
    };
    // The quote starts inside the named lines: the finding stands at the quote, and still covers
    // everything the model named.
    assert_eq!(lines_after(5, 40, WHOLE), (11, (5, 40)));
    assert_eq!(lines_after(10, 11, WHOLE), (11, (10, 11)));
    // Of a quote of one line too.
    let line = "  await bookings.remove(id);";
    assert_eq!(lines_after(5, 40, line), (15, (5, 40)));
    // The named lines are somewhere else, so they say nothing about the finding.
    assert_eq!(lines_after(2, 4, WHOLE), (11, (11, 13)));
    // Nor does an altered quote move anything.
    let altered = WHOLE.replace("find(id)", "all()");
    assert_eq!(lines_after(5, 40, &altered), (5, (5, 40)));
}

#[test]
fn a_finding_has_the_same_key_whatever_line_the_model_named() {
    let keyed = |line: usize| {
        let mut rows = merged(&[cited(line, WHOLE, "Anybody may archive a booking")]);
        crate::inspections::backfill_site_keys(&mut rows);
        (rows[0].site_key.clone(), rows[0].line)
    };
    assert!(!keyed(11).0.is_empty());
    assert_eq!(keyed(24), keyed(11));
}

#[test]
fn two_findings_that_quote_one_function_and_name_lines_inside_it_stay_two() {
    let told = |line: usize, title: &str| {
        let mut f = cited(line, WHOLE, title);
        f.captures.insert(
            crate::onboard::evidence_check::MODEL_WRITTEN_CAPTURE.to_string(),
            "yes".to_string(),
        );
        f
    };
    let access = "Anybody may archive a booking";
    let order = "The booking is removed before the mail is out";
    assert_eq!(merged(&[told(13, access), told(15, order)]).len(), 2);
    assert_eq!(merged(&[told(13, access), told(15, access)]).len(), 1);
}

/// The finder wrote two problems, each with its number and title, on one line with one quote. They
/// stay two rows, also when a check or a tool reports the line under the same rule and could join
/// each of them. The same title told twice is one.
#[test]
fn two_problems_of_the_finder_on_one_line_stay_two_beside_any_other_row() {
    use crate::ai_audit::agent_finder::reply::{FINDER_PIECE_CAPTURE, FINDER_PROBLEM_CAPTURE};
    const RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";
    const HEAD: &str = "export async function archiveBooking(id: string) {";
    let problem = |n: &str, severity: &str, title: &str| {
        let mut f = cited(11, HEAD, title);
        f.rule_id = RULE.to_string();
        f.severity = severity.to_string();
        for (key, value) in [
            (FINDER_PIECE_CAPTURE, "acme/app#1"),
            (FINDER_PROBLEM_CAPTURE, n),
            (crate::onboard::evidence_check::MODEL_WRITTEN_CAPTURE, "yes"),
        ] {
            f.captures.insert(key.to_string(), value.to_string());
        }
        f
    };
    let mut check = site_finding(RULE, PATH, 11, "high", HEAD);
    check.detail = "The query is built from text.".to_string();
    let mut tool = check.clone();
    tool.preview = true;
    tool.preview_tool = Some("semgrep".to_string());
    let titles = [
        "Anybody may archive a booking",
        "The mail goes out too late",
    ];
    for third in [None, Some(check), Some(tool)] {
        for order in [[0, 1, 2], [0, 2, 1], [2, 1, 0], [1, 2, 0]] {
            let rows = [
                Some(problem("1", "medium", titles[0])),
                Some(problem("2", "critical", titles[1])),
                third.clone(),
            ];
            // The finder's own rows go through the first step alone, as in an inspection.
            let mut own: Vec<Finding> = rows[..2].iter().flatten().cloned().collect();
            dedup_findings_keep_max_severity(&mut own);
            assert_eq!(own.len(), 2, "{own:#?}");
            let mut all: Vec<Finding> = order.iter().filter_map(|i| rows[*i].clone()).collect();
            mark_located(&mut all, &files());
            let after = collapse_identical(all, &ToolMap::builtin()).rows;
            assert_eq!(after.len(), 2, "{order:?}: {after:#?}");
            for title in titles {
                let holds = after.iter().filter(|f| f.detail.contains(title)).count();
                assert_eq!(holds, 1, "{order:?}: {title}");
            }
        }
    }
    let again = [
        problem("1", "medium", titles[0]),
        problem("2", "critical", titles[0]),
    ];
    let after = merged(&again);
    assert_eq!(after.len(), 1, "{after:#?}");
    assert_eq!(after[0].severity, "critical");
    // One problem told twice, with other signs around the words. Another word or another sign of the
    // code is another problem.
    let told =
        |a: &str, b: &str| merged(&[problem("1", "medium", a), problem("2", "critical", b)]).len();
    for (a, b) in [
        (
            "The \u{201c}orders\u{201d} have no owner check.",
            "the 'orders'  have no owner check",
        ),
        (
            "Anyone can read it: no login!",
            "Anyone can read it, no login",
        ),
        (
            "No owner check (orders) - all rows",
            "No owner check orders \u{2013} all rows",
        ),
        ("No check in `load`", "No check in load"),
    ] {
        assert_eq!(told(a, b), 1, "{a} / {b}");
    }
    for (a, b) in [
        (
            "The orders have no owner check",
            "The orders have no login check",
        ),
        ("Lets in role == admin", "Lets in role != admin"),
        ("Checks isOwner", "Checks !isOwner"),
        ("No limit for a", "No limit for a b"),
    ] {
        assert_eq!(told(a, b), 2, "{a} / {b}");
    }
}

/// How many rows are left of two problems of the finder on one line with one quote.
fn rows_of(first: &str, second: &str) -> usize {
    use crate::ai_audit::agent_finder::reply::FINDER_PROBLEM_CAPTURE;
    let rows = [("1", first), ("2", second)].map(|(n, title)| {
        let mut f = cited(12, "const booking = await bookings.find(id);", title);
        f.captures
            .insert(FINDER_PROBLEM_CAPTURE.to_string(), n.to_string());
        f
    });
    merged(&rows).len()
}

#[test]
fn two_titles_that_differ_in_a_sign_are_two_problems() {
    for (first, second) in [
        (
            "Falls back to `{}` when the read fails",
            "Falls back to `[]` when the read fails",
        ),
        ("Splits the amount at ','", "Splits the amount at '.'"),
        ("Accepts '(' in the path", "Accepts ')' in the path"),
        ("Accepts '?' in the path", "Accepts '!' in the path"),
        ("Accepts ( in the path", "Accepts ) in the path"),
        (
            "Returns total - discount as the price",
            "Returns total discount as the price",
        ),
        ("Compares the id with ''", "Compares the id with ' '"),
        ("Allows role == admin", "Allows role != admin"),
        ("Runs when !isOwner", "Runs when isOwner"),
        ("Stops at n <= 1", "Stops at n < 1"),
        ("Returns -1 for no user", "Returns 1 for no user"),
        ("Commits the .env file", "Commits the env file"),
        ("Reads a.b from the reply", "Reads ab from the reply"),
        (
            "Orders: read without a login",
            "Orders: changed without a login",
        ),
    ] {
        assert_eq!(rows_of(first, second), 2, "{first} / {second}");
    }
}

#[test]
fn one_title_with_other_punctuation_is_one_problem() {
    for (first, second) in [
        (
            "Anybody may archive a booking",
            "Anybody may archive a booking.",
        ),
        (
            "Anybody may \"archive\" a booking",
            "Anybody may \u{201c}archive\u{201d} a booking!",
        ),
        (
            "Splits the amount at ','",
            "Splits the amount at \u{2018},\u{2019}.",
        ),
        ("Falls back to `{}`", "Falls back to '{}'."),
        ("Falls back to `{}`,", "Falls back to `{}`"),
        (
            "The mail is late - nobody is told",
            "The mail is late \u{2013} nobody is told",
        ),
        (
            "Archives a booking (anybody may)",
            "Archives a booking, anybody may",
        ),
        (
            "\u{8ab0}\u{3067}\u{3082}\u{4e88}\u{7d04}\u{3092}\u{6d88}\u{305b}\u{308b}",
            "\u{8ab0}\u{3067}\u{3082}\u{4e88}\u{7d04}\u{3092}\u{6d88}\u{305b}\u{308b}\u{3002}",
        ),
    ] {
        assert_eq!(rows_of(first, second), 1, "{first} / {second}");
    }
}
