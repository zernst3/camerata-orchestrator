//! What tracing an open question stores is for the reviewer: a client package has the text of the
//! finding and nothing of the record, and a finding that turned out to be no fault is not in it.

use super::possible_fp_tests::client_package_text;
use super::support::*;
use crate::trace_questions::record::TRACED_CAPTURE;

#[test]
fn a_client_package_has_nothing_of_the_record_and_no_row_that_is_no_fault() {
    let mut report = crate::release_gate::test_scan_report();
    let record = serde_json::json!({
        "question": "zq-question", "outcome": "fault", "why": "zq-why", "severity_before": "low",
        "suppliers": [{ "repo": "zq-repo", "path": "zq-path", "line": 1, "from": "zq-from",
                        "how": "zq-how", "quote": "zq-quote" }],
    });
    let mut fault = sql_row("src/a.rs", 10);
    let traced = |row: &mut crate::onboard::Finding| {
        let captures = &mut row.captures;
        captures.insert(TRACED_CAPTURE.to_string(), record.to_string());
    };
    traced(&mut fault);
    let mut no_fault = sql_row("src/thrown_out.rs", 20);
    traced(&mut no_fault);
    crate::engine_discard::mark(&mut no_fault, crate::engine_discard::TRACED_NO_FAULT);
    report.findings = vec![fault, sql_row("src/b.rs", 30)];
    report.discarded = vec![no_fault];
    let text = client_package_text(report);
    assert!(text.contains("src/a.rs"));
    for inside in ["zq-", TRACED_CAPTURE, "thrown_out.rs"] {
        assert!(!text.contains(inside), "a client file carries {inside}");
    }
}
