//! One order: the three things, the most serious problems, the Tasks, the Fix plan and the tickets.

use super::*;

/// Critical problems that differ in who can use them, the committed password first in the report
/// and in the alphabet.
fn urgent() -> ScanReport {
    report_of(vec![
        row(
            "SEC-NO-HARDCODED-SECRETS-1",
            "a/config.ts",
            2,
            "critical",
            "The database password is written in the code",
        ),
        row(
            "SYN-A-1",
            "src/report.ts",
            30,
            "critical",
            "Any signed-in user can read the report of another one",
        ),
        row(
            "SUPABASE-AUTH-EDGE-JWT-1",
            "supabase/functions/members/index.ts",
            12,
            "critical",
            "The function members checks no caller",
        ),
        row(
            "SEC-NO-RAW-SQL-CONCAT-1",
            "src/search.ts",
            8,
            "critical",
            "The search is callable by anybody and builds its SQL from the input",
        ),
        row(
            "SYN-B-1",
            "src/cart.ts",
            7,
            "high",
            "Unauthenticated callers can read the total",
        ),
    ])
}

fn all_confirmed(report: ScanReport) -> (Entries, AuditReportJson) {
    let confirmed = decided(&report, |_| true, &wire("Confirmed", "read it in person"));
    written(report, &confirmed)
}

#[test]
fn what_anybody_can_use_leads_every_list() {
    let (entries, json) = all_confirmed(urgent());
    let plan = column(&sheet(&entries, v::FIX_PLAN), v::H_FIX_ID);
    let three: Vec<&str> = json
        .three_things
        .items
        .iter()
        .map(|i| i.fix_id.as_str())
        .collect();
    assert_eq!(three.len(), 3);
    assert_eq!(three, plan[..3], "the box is the start of the plan");
    let paths: Vec<&str> = json
        .three_things
        .items
        .iter()
        .map(|i| i.path.as_str())
        .collect();
    assert!(paths[..2].contains(&"src/search.ts"), "{paths:?}");
    assert!(
        paths[..2].contains(&"supabase/functions/members/index.ts"),
        "{paths:?}"
    );
    assert_eq!(paths[2], "src/report.ts", "{paths:?}");

    // The tickets and the Tasks follow the plan.
    let tasks = column(&sheet(&entries, v::TASKS), v::H_TASK_ID);
    let of_tickets: Vec<String> = tickets(&entries)
        .iter()
        .map(|t| t["Task id"].clone())
        .collect();
    assert_eq!(tasks, of_tickets);
    agrees(&entries, &json);
}

#[test]
fn each_of_the_three_says_why_it_stands_there() {
    let (_, json) = all_confirmed(urgent());
    for item in &json.three_things.items {
        assert!(
            item.why_here
                .starts_with("Why it stands here: its severity is critical"),
            "{}",
            item.why_here
        );
    }
    assert!(json.three_things.items[0]
        .why_here
        .contains("nobody has to sign in"));
}

#[test]
fn the_order_does_not_depend_on_the_order_of_the_rows() {
    let ids = |report: ScanReport| {
        let (entries, json) = all_confirmed(report);
        (
            column(&sheet(&entries, v::FIX_PLAN), v::H_FIX_ID),
            json.three_things
                .items
                .iter()
                .map(|i| i.fix_id.clone())
                .collect::<Vec<_>>(),
        )
    };
    let mut turned = urgent();
    turned.findings.reverse();
    assert_eq!(ids(urgent()), ids(turned));
}

#[test]
fn the_gate_refuses_a_box_in_another_order_than_the_plan() {
    let (entries, mut json) = all_confirmed(urgent());
    json.three_things.items.swap(0, 2);
    let said = messages(&counts_problems(&entries, &json));
    assert!(said.contains("not in the order of the Fix plan"), "{said}");
}
