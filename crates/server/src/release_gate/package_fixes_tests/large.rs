//! The eight points together over a package of thousands of rows: what holds for five rows holds
//! for all of them, and nothing disappears.

use super::*;

const QUESTION: &str = "AI-OPEN-QUESTION";

/// 3,000 rows of a hundred rules in 300 files. Every tenth row is an open question about its own
/// file, every tenth is an acceptance the client has not confirmed.
fn thousands() -> (ScanReport, HashMap<String, DispositionWire>) {
    let severity = ["critical", "high", "medium", "low"];
    let rows = (0..3_000_usize)
        .map(|n| match n % 10 {
            0 => Finding {
                needs_review: true,
                ..row(
                    QUESTION,
                    &format!("src/asked/{n}.ts"),
                    0,
                    severity[1 + n % 3],
                    &format!("The job number {n} may run twice"),
                )
            },
            _ => row(
                &format!("SYN-RULE-{}", n % 100),
                &format!("src/area{}/{}.ts", n % 30, n % 300),
                n + 1,
                severity[n % 4],
                &format!("The value number {n} is not checked"),
            ),
        })
        .collect();
    let report = report_of(rows);
    let mut decisions = decided(
        &report,
        |f| f.rule_id != QUESTION && f.line % 10 != 2,
        &wire("Confirmed", "read it"),
    );
    decisions.extend(decided(
        &report,
        |f| f.rule_id != QUESTION && f.line % 10 == 2,
        &wire("Ignored", "a small risk"),
    ));
    (report, decisions)
}

#[test]
fn thousands_of_rows_keep_every_point() {
    let (report, decisions) = thousands();
    let (entries, json) = written(report, &decisions);
    agrees(&entries, &json);

    // Every row is in the package once, with its severity and its decision.
    let inspected = inspection(&entries);
    let rows = inspected["findings"].as_array().unwrap();
    assert_eq!(rows.len(), 3_000);
    let with = |key: &str, is: &str| rows.iter().filter(|r| r[key] == is).count();
    assert_eq!(with("rule_id", QUESTION), 300);
    assert_eq!(with("bucket", "accepted"), 0, "no risk is accepted yet");

    // 1: no question is on a ticket.
    let tickets = tickets(&entries);
    assert!(tickets.len() > 50, "{}", tickets.len());
    for t in &tickets {
        assert!(!t["Labels"].contains("ai-open-question"), "{t:?}");
        assert!(!t["Place list"].contains("src/asked/"), "{t:?}");
        assert!(!t["Estimate"].contains("per place"), "{t:?}");
    }
    assert_eq!(json.counts.problems.needs_decision, 300);

    // 5: what waits for the client is open and on a ticket.
    assert_eq!(json.counts.review.waiting_for_the_client.problems, 300);
    assert_eq!(json.counts.problems.accepted, 0);

    // 4: the plan and the tickets are in one order.
    let plan = sheet(&entries, v::FIX_PLAN);
    let mut of_the_plan = column(&plan, v::H_TASK_ID);
    of_the_plan.dedup();
    let mut seen = std::collections::BTreeSet::new();
    of_the_plan.retain(|id| seen.insert(id.clone()));
    let of_the_tickets: Vec<String> = tickets.iter().map(|t| t["Task id"].clone()).collect();
    assert_eq!(of_the_plan, of_the_tickets);

    // 3: no cell of either column is empty.
    for name in [v::H_WHAT_TO_DO, v::H_GENERAL_ADVICE] {
        assert!(column(&plan, name).iter().all(|c| !c.is_empty()), "{name}");
    }
}
