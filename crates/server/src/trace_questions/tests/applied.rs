//! What a settled question changes on its rows, and what it leaves alone.

use super::super::record::{Outcome, Traced};
use super::support::*;
use crate::ai_audit::agent_finder::reply::{
    FINDER_PROBLEM_CAPTURE, FINDER_SURE_CAPTURE, FINDER_SURE_TWIN_CAPTURE,
    FINDER_UNSURE_WHY_CAPTURE,
};
use crate::cost_cap::RunControls;

const FILES: Files<'_> = &[(JOB, JOB_CODE), ("web/again.ts", UNSAFE_CODE)];

#[tokio::test]
async fn a_fault_keeps_its_place_and_loses_the_doubt() {
    let answer = fault(&[unsafe_one("1-shop/web/again.ts")], "high");
    let after = run(FILES, vec![open_row()], says(&[answer])).await;
    let f = &after.findings[0];
    assert_eq!((f.path.as_str(), f.line), (JOB, 6));
    assert_eq!(f.captures[FINDER_SURE_CAPTURE], "yes");
    assert!(!f.captures.contains_key(FINDER_UNSURE_WHY_CAPTURE));
    assert!(!f.needs_review);
    assert_eq!(
        f.detail,
        "The job deletes any path it is handed \u{2014} It passes the path on unchecked. The value \
         comes from a request from outside at web/again.ts:2: the value it was given there. Anybody \
         can have a file of somebody else deleted."
    );
    let traced = Traced::of(f).unwrap();
    assert_eq!(traced.outcome, Outcome::Fault);
    assert_eq!(traced.severity_before, "medium");
    assert_eq!(traced.reached_by, ["event file/uploaded"]);
    let line = &after.lines[0].rows[0];
    assert_eq!(
        (line.before.as_str(), line.now.as_deref()),
        ("medium", Some("high"))
    );
}

#[tokio::test]
async fn each_row_of_a_question_keeps_the_limits_of_its_own_rule() {
    let mut limited = camerata_rules::bare_rule("LOW-1", "test");
    limited.max_severity = Some("low".to_string());
    let mut corpus = camerata_rules::RuleSet::default();
    corpus.push(limited);
    let mut second = open_row();
    second.rule_id = "LOW-1".to_string();
    second.severity = "low".to_string();
    let rows = || vec![open_row(), second.clone()];
    let of = |answer| {
        let repos = [(SHOP, FILES)];
        let corpus = &corpus;
        let rows = rows();
        async move {
            let agent = says(&[answer]);
            run_with(
                &repos,
                rows,
                agent,
                RunControls::default(),
                Some(corpus),
                0.0,
            )
            .await
        }
    };
    let after = of(fault(&[unsafe_one("1-shop/web/again.ts")], "high")).await;
    let severities = |after: &After| -> Vec<String> {
        after.findings.iter().map(|f| f.severity.clone()).collect()
    };
    assert_eq!(after.lines.len(), 1);
    assert_eq!(severities(&after), ["high", "low"]);
    let after = of(cannot_tell(&[], "high")).await;
    assert_eq!(severities(&after), ["high", "low"]);
    assert!(after.findings[1].detail.contains("This is low if"));
}

#[tokio::test]
async fn a_row_the_answer_is_not_about_stays_open() {
    let other = "export const log = (event) => console.log(event);\n";
    let files: Files<'_> = &[FILES[0], FILES[1], ("src/log.ts", other)];
    let mut second = open_row();
    second.path = "src/log.ts".to_string();
    let answer = fault(&[unsafe_one("1-shop/web/again.ts")], "high");
    let after = run(files, vec![open_row(), second.clone()], says(&[answer])).await;
    assert_eq!(after.lines.len(), 1);
    assert_eq!(after.findings[0].severity, "high");
    assert_eq!(after.findings[1], second);
}

#[tokio::test]
async fn a_row_that_another_source_reported_without_a_doubt_is_never_no_fault() {
    let files: Files<'_> = &[(JOB, JOB_CODE), ("web/finish.ts", SAFE_CODE)];
    let mut row = open_row();
    row.captures
        .insert(FINDER_SURE_TWIN_CAPTURE.to_string(), "yes".to_string());
    let answer = no_fault(&[safe("1-shop/web/finish.ts")]);
    let after = run(files, vec![row.clone()], says(&[answer])).await;
    assert_eq!(after.findings, [row]);
    assert!(after.discarded.is_empty());
}

#[tokio::test]
async fn more_questions_than_a_sheet_holds_go_out_in_batches_and_the_notes_count_the_rows() {
    let mut rows = Vec::new();
    for n in 0..super::super::PER_SHEET + 1 {
        let mut row = open_at(JOB, 6, &format!("Who sends the event is open, reason {n}."));
        row.captures
            .insert(FINDER_PROBLEM_CAPTURE.to_string(), n.to_string());
        rows.push(row);
    }
    let answer = |n| with(fault(&[unsafe_one("1-shop/web/again.ts")], "high"), "n", n);
    let answers: Vec<_> = (1..=super::super::PER_SHEET)
        .map(|n| answer(n.into()))
        .collect();
    let usage = crate::ai_audit::agent_finder::TurnUsage {
        output_tokens: 1,
        ..Default::default()
    };
    let after = run(FILES, rows, says(&answers).with_usage(usage)).await;
    assert!(after.findings.iter().all(|f| f.severity == "high"));
    assert_eq!(after.meter.snapshot().calls, 2);
    let notes = super::super::in_scan::notes(&after.lines);
    assert_eq!(
        notes,
        ["7 findings asked 7 questions. 0 settled by tracing as no problem, 7 confirmed as a fault, \
          0 wait for a check the code cannot answer and 0 stay open as they were."]
    );
}

#[tokio::test]
async fn a_row_settled_as_no_fault_can_be_put_back() {
    let files: Files<'_> = &[(JOB, JOB_CODE), ("web/finish.ts", SAFE_CODE)];
    let answer = no_fault(&[safe("1-shop/web/finish.ts")]);
    let after = run(files, vec![open_row()], says(&[answer])).await;
    let mut report = crate::onboard::ScanReport::gated(&[SHOP.to_string()]);
    report.discarded = after.discarded;
    report.ledger = after.ledger;
    assert!(report.discarded_reconciles());
    let key = report.discarded[0].first_site_key();
    let restored = crate::engine_discard::RestoredKeys::from_keys([key.as_str()]);
    let sealed = report.seal_with_restored(&restored);
    assert_eq!(sealed.findings.len(), 1);
    assert!(sealed.discarded.is_empty());
    let row = &sealed.findings[0];
    assert!(Traced::of(row).is_some());
    assert_eq!(row.severity, "medium");
}
