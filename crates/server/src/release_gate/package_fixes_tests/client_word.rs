//! A risk is accepted when the client says so. What the reviewer proposes to accept stays open, is
//! counted as open, is listed as waiting for the client and stays in its Fix and its ticket.

use super::*;

fn two_places() -> ScanReport {
    report_of(vec![
        row(
            "SYN-A-1",
            "src/admin.ts",
            3,
            "critical",
            "The admin page checks no role",
        ),
        row(
            "SYN-A-1",
            "src/users.ts",
            9,
            "high",
            "The user list checks no role",
        ),
    ])
}

fn ignoring_the_critical(confirmed_by_client: bool) -> (Entries, AuditReportJson) {
    let report = two_places();
    let mut decision = wire("Ignored", "Only two people know the address");
    decision.confirmed_by_client = confirmed_by_client;
    let mut all = decided(&report, |f| f.severity == "critical", &decision);
    all.extend(decided(
        &report,
        |f| f.severity == "high",
        &wire("Confirmed", "read it"),
    ));
    written(report, &all)
}

#[test]
fn a_risk_the_client_has_not_confirmed_is_open_everywhere() {
    let (entries, json) = ignoring_the_critical(false);
    let c = &json.counts;
    assert_eq!((c.problems.accepted, c.problems.for_action), (0, 2));
    assert_eq!(c.problems.by_severity.critical, 1);
    assert_eq!(c.review.waiting_for_the_client.problems, 1);
    // It leads the Fix and the ticket.
    let plan = sheet(&entries, v::FIX_PLAN);
    assert_eq!(column(&plan, v::H_SEVERITY)[0], "Critical");
    let covered: usize = column(&plan, v::H_PLACES)
        .iter()
        .map(|n| n.parse::<usize>().unwrap())
        .sum();
    assert_eq!(covered, 2);
    let ticket = tickets(&entries)
        .into_iter()
        .find(|t| t["Place list"].contains("src/admin.ts"))
        .expect("the ticket holds the place");
    assert!(
        ticket["Description"].contains("Needs client confirmation: the reviewer proposes"),
        "{}",
        ticket["Description"]
    );
    // It is listed as waiting, on its row and in the counts of Start here.
    let start = sheet(&entries, v::START_HERE).concat().join("\n");
    assert!(
        start.contains("Needs client confirmation: 1 problem."),
        "{start}"
    );
    let rows = column(&sheet(&entries, v::ALL_PROBLEMS), v::H_DECISION_SO_FAR);
    assert_eq!(
        rows.iter().filter(|d| v::waits_for_the_client(d)).count(),
        1,
        "{rows:?}"
    );
    agrees(&entries, &json);
}

#[test]
fn a_risk_the_client_confirmed_is_accepted_as_before() {
    let (entries, json) = ignoring_the_critical(true);
    let c = &json.counts;
    assert_eq!((c.problems.accepted, c.problems.for_action), (1, 1));
    assert_eq!(c.review.waiting_for_the_client.problems, 0);
    for ticket in tickets(&entries) {
        assert!(!ticket["Description"].contains("Needs client confirmation"));
    }
    agrees(&entries, &json);
}

/// The gate counts the rows itself: a package that calls such a row accepted is refused.
#[test]
fn the_gate_refuses_a_package_that_calls_it_accepted() {
    let (entries, mut json) = ignoring_the_critical(false);
    json.counts.problems.accepted = 1;
    json.counts.problems.for_action = 1;
    assert!(!counts_problems(&entries, &json).is_empty());
}
