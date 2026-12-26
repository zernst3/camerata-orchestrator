use super::*;
use crate::reinspection::after_fixes::evidence::{FileRead, RulesUsed, Verdict};
use crate::reinspection::after_fixes::fixture::{decided, row, Case};
use crate::reinspection::delivered::Severity;

const RULE: &str = "ACME-SQL-1";
const SQL: &str = "db.query(`SELECT ${term}`)";

fn names() -> Names {
    Names {
        client_name: "Example Client Ltd".to_string(),
        brand: Some("Example Agency".to_string()),
        prepared_by: "Example Reviewer".to_string(),
    }
}

fn page_of(case: &Case) -> Page {
    let reviewed = Reviewed::of(&case.verify(), &[]);
    let now = chrono::DateTime::parse_from_rfc3339("2026-12-21T09:30:00Z").expect("a time");
    build(&reviewed, &names(), now.into(), false, MAIN_ROWS)
}

/// A high problem that moved, a critical one the client accepted, a fixed high one and an open
/// medium one planned for later.
fn mixed() -> Case {
    Case::new()
        .row(row("p1", Severity::High, RULE, ("src/a.ts", 10), SQL))
        .row(decided(
            row(
                "p2",
                Severity::Critical,
                RULE,
                ("src/b.ts", 5),
                "db.run(raw)",
            ),
            "Ignored",
            "Accepted risk",
        ))
        .row(row(
            "p3",
            Severity::High,
            RULE,
            ("src/c.ts", 7),
            "third(x, y)",
        ))
        .row(decided(
            row("p4", Severity::Medium, RULE, ("src/d.ts", 9), "fourth(x)"),
            "TechDebtLater",
            "Fix later",
        ))
        .renamed("src/a.ts", "src/z.ts", &[])
        .edited("src/c.ts", (7, 1, 7, 1))
        .file("src/c.ts", FileRead::InFull, "clean(x)")
        .answer("p3", 0, Verdict::NoLongerPresent, "clean(x)")
        .found(row("n1", Severity::High, RULE, ("src/z.ts", 10), "x"))
        .found(row("n2", Severity::Critical, RULE, ("src/b.ts", 5), "x"))
}

#[test]
fn the_page_lists_every_critical_and_high_problem_once_the_open_ones_first() {
    let page = page_of(&mixed());
    let listed: Vec<(&str, &str, &str, &str, &str)> = page
        .problems
        .iter()
        .map(|p| {
            (
                p.id.as_str(),
                p.severity.as_str(),
                p.status.as_str(),
                p.detail.as_str(),
                p.decision.as_str(),
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            (
                "p2",
                "critical",
                "Still open",
                "At src/b.ts:5.",
                "Accepted risk"
            ),
            ("p1", "high", "Moved", "Still open, now at src/z.ts:10.", ""),
            ("p3", "high", "Fixed", "", ""),
        ]
    );
    assert_eq!(page.problems[0].headline, "Made-up problem p2");
    assert_eq!(page.problems[0].place, "src/b.ts:5");
}

#[test]
fn the_page_states_the_original_counts_what_remains_and_who_prepared_it() {
    let page = page_of(&mixed());
    let counts: Vec<usize> = page.original_counts.iter().map(|c| c.count).collect();
    assert_eq!(counts, [1, 2, 1, 0, 4]);
    assert_eq!(
        page.remaining,
        [
            "1 medium or low problem in the original report: 0 fixed, 0 open and 1 not \
             confirmed.",
            "The 3 problems of any severity not shown as fixed: 1 to be fixed, 1 planned for \
             later and 1 accepted by the client.",
        ]
    );
    assert_eq!(page.original_date, "November 2, 2026");
    assert_eq!(page.final_date, "December 20, 2026");
    assert_eq!(page.repos[0].final_commit, "2b2b2b2b2b2b");
    assert_eq!(
        page.prepared,
        "Prepared and reviewed by Example Reviewer on December 21, 2026."
    );
    assert!(page.checked[3].starts_with("Rule library: the same"));
    assert_eq!(page.checked[2], "Changed files read in full: 1 of 1.");
}

#[test]
fn another_rule_library_is_named_on_the_page() {
    let mut case = mixed();
    case.evidence.rules = RulesUsed {
        digest: "sha256:feedfeedfeedfeed".to_string(),
        changed: None,
    };
    let page = page_of(&case);
    assert_eq!(
        page.checked[3],
        "Rule library: feedfeedfeed (not the one of the original inspection, 0c0c0c0c0c0c)."
    );
    assert!(page.claim.join(" ").contains("did not use the rules"));
}

#[test]
fn a_new_problem_says_whether_its_file_changed_and_whether_it_is_a_copy() {
    let page = page_of(
        &mixed()
            .found(row("n3", Severity::High, RULE, ("src/c.ts", 90), "new(x)"))
            .found(row(
                "n4",
                Severity::Critical,
                RULE,
                ("src/q.ts", 2),
                "db.run(raw)",
            ))
            .found(row("n5", Severity::Low, RULE, ("src/q.ts", 40), "small(x)")),
    );
    let listed: Vec<(&str, &str)> = page
        .new_problems
        .iter()
        .map(|n| (n.place.as_str(), n.detail.as_str()))
        .collect();
    assert_eq!(
        listed,
        [
            (
                "src/q.ts:2",
                "In a file that did not change. The same code as a problem in the original \
                 report."
            ),
            ("src/c.ts:90", "In a file that changed."),
        ]
    );
    assert!(page
        .remaining
        .contains(&"The inspection also found 1 new medium or low problem.".to_string()));
}

#[test]
fn a_medium_problem_found_again_as_critical_is_listed_and_counted() {
    let page = page_of(&mixed().found(row("n6", Severity::Critical, RULE, ("src/d.ts", 9), "x")));
    let listed: Vec<(&str, &str, &str)> = page
        .new_problems
        .iter()
        .map(|n| (n.severity.as_str(), n.place.as_str(), n.detail.as_str()))
        .collect();
    assert_eq!(
        listed,
        [(
            "critical",
            "src/d.ts:9",
            "In a file that did not change. Matched to a problem that the original report lists \
             as medium."
        )]
    );
    assert_eq!(page.facts.new.critical, 1);
}
