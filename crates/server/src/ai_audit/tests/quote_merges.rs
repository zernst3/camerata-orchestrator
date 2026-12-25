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
    assert_eq!(end_after(15, 15), "15");
    // They stand apart: as many lines, from the new line.
    assert_eq!(end_after(2, 4), "13");
    assert_eq!(end_after(30, 39), "20");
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
