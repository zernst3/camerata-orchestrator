//! The briefs say that what only becomes a fault after a change nobody has made is no problem. The
//! program itself judges nothing by that: a weakness of today that shows only under load, at a
//! certain time or for certain input ships as the finder reported it.

use super::*;

#[tokio::test]
async fn a_weakness_that_shows_only_at_times_ships_as_reported() {
    let cases = [
        "Under load two requests spend the same voucher, because nothing locks the row.",
        "At midnight a token that has expired is accepted for another hour.",
        "For an empty owner id the query returns the orders of every customer.",
        // Only the finder can tell that nobody has made the change; nothing drops the row here.
        "Once somebody adds a second worker, two of them can spend the same voucher.",
    ];
    for what in cases {
        for severity in ["critical", "high", "medium", "low"] {
            let mut p = problem(1, "src/a.rs", 2, severity, "fn item_2() { run(2); }");
            p["what"] = json!(what);
            let agent = ScriptedAgent::new(full_script(
                &[("src/a.rs", 6), ("src/b.rs", 4)],
                vec![p],
                vec![],
                vec![
                    answer_clean("ARCH-ONE-1", "src/a.rs", 1),
                    json!({"rule": "SEC-TWO-1", "answer": "problems", "problems": [1]}),
                ],
            ));
            let rows = run_with(&agent, &repo_files(), &rules(), &corpus(), &options())
                .await
                .0;
            let row = rows.iter().find(|f| f.line == 2).unwrap();
            assert_eq!(row.rule_id, "SEC-TWO-1", "{what}");
            assert!(!crate::engine_discard::is_discarded(row), "{what}");
            // Its words may raise a rating, never lower it.
            let rank = camerata_rules::severity_bounds::severity_rank;
            assert!(rank(&row.severity) <= rank(severity), "{what}: {row:?}");
            assert!(!row.needs_review, "{what}");
        }
    }
}
