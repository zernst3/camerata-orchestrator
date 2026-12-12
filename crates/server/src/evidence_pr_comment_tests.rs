//! #1107, PO ruling (b) of comment 7644926187: the review status lines of the evidence comment the
//! Fix tier posts on a client's pull request say "review", never "sign off", and carry no dash.
//! The `Controls satisfied` line is gone: telling a client that named compliance controls are
//! "satisfied" is a framework claim. The evidence record keeps its control mapping; only the line
//! a person reads goes. Internal identifiers (`sign_off`, `is_sign_off_blocked`) stay.

use super::*;
use crate::uow::SignOff;

fn sign_off(note: Option<&str>) -> SignOff {
    SignOff {
        ts: "2026-06-20T01:00:00Z".to_string(),
        by: "zach".to_string(),
        run_id: "r-1".to_string(),
        note: note.map(str::to_string),
    }
}

fn blocked() -> UowEvidenceRecord {
    let mut r = UowEvidenceRecord::new("S-1", "r-1", "2026-06-20T00:00:00Z");
    r.set_scoped_scan(ScopedScanSummary {
        files_scanned: 1,
        total_findings: 1,
        has_critical: true,
        findings: Vec::new(),
    });
    r
}

fn reviewed(note: Option<&str>) -> UowEvidenceRecord {
    let mut r = UowEvidenceRecord::new("S-1", "r-1", "2026-06-20T00:00:00Z");
    r.set_sign_off(&sign_off(note));
    r
}

fn waiting() -> UowEvidenceRecord {
    UowEvidenceRecord::new("S-1", "r-1", "2026-06-20T00:00:00Z")
}

/// The one status line of a rendered comment: the line after the header table.
fn status_line(md: &str) -> &str {
    md.lines()
        .find(|l| {
            l.starts_with(":x:")
                || l.starts_with(":white_check_mark:")
                || l.starts_with(":hourglass:")
        })
        .expect("a review status line")
}

#[test]
fn a_critical_finding_reads_review_blocked() {
    let md = render_pr_markdown(&blocked());
    assert_eq!(
        status_line(&md),
        ":x: **Review blocked:** a critical security finding must be resolved first."
    );
}

#[test]
fn a_reviewed_run_reads_reviewed_by_name_at_time_and_run() {
    let md = render_pr_markdown(&reviewed(None));
    assert_eq!(
        status_line(&md),
        ":white_check_mark: **Reviewed** by `zach` at 2026-06-20T01:00:00Z (run `r-1`)"
    );
}

#[test]
fn a_reviewers_note_follows_as_a_sentence_not_after_a_dash() {
    let md = render_pr_markdown(&reviewed(Some("Looks good")));
    assert_eq!(
        status_line(&md),
        ":white_check_mark: **Reviewed** by `zach` at 2026-06-20T01:00:00Z (run `r-1`). Note: Looks good"
    );
}

#[test]
fn a_run_with_no_review_reads_waiting_for_review_by_the_architect() {
    let md = render_pr_markdown(&waiting());
    assert_eq!(
        status_line(&md),
        ":hourglass: **Waiting for review** by the architect."
    );
}

/// The `Controls satisfied` line is gone; the record still maps the review to its controls.
#[test]
fn the_controls_satisfied_line_is_gone_and_the_record_keeps_its_mapping() {
    for note in [None, Some("Looks good")] {
        let r = reviewed(note);
        let md = render_pr_markdown(&r);
        assert!(!md.to_lowercase().contains("satisfied"), "{md}");
        let kept = r.sign_off.as_ref().expect("the review is recorded");
        assert!(
            !kept.controls.is_empty(),
            "the internal evidence record keeps its control mapping"
        );
    }
}

/// No state of the comment says "sign off" in any form, and no status line has a dash.
#[test]
fn no_state_of_the_comment_says_sign_off_and_no_status_line_has_a_dash() {
    let mut blocked_and_reviewed = blocked();
    blocked_and_reviewed.set_sign_off(&sign_off(Some("Looks good")));
    for r in [
        blocked(),
        reviewed(None),
        reviewed(Some("Looks good")),
        waiting(),
        blocked_and_reviewed,
    ] {
        let md = render_pr_markdown(&r);
        let lower = md.to_lowercase();
        for word in ["signed off", "sign off", "sign-off"] {
            assert!(!lower.contains(word), "{word:?} in {md}");
        }
        let line = status_line(&md);
        assert!(!line.contains(['\u{2014}', '\u{2013}']), "{line}");
    }
}

/// The scoped inspection's summary line names the critical findings that block the review, with
/// no dash in front of them.
#[test]
fn the_scan_summary_says_critical_findings_block_the_review() {
    let md = render_pr_markdown(&blocked());
    let line = md
        .lines()
        .find(|l| l.starts_with("Scanned "))
        .expect("the scoped scan's summary line");
    assert_eq!(
        line,
        "Scanned **1** file(s) in this UoW's diff. Found **1** finding(s), **including CRITICAL \
         findings that block review**."
    );
}
