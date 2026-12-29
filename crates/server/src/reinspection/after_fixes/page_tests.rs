use super::*;
use crate::reinspection::after_fixes::evidence::{FileRead, RulesUsed, Verdict};
use crate::reinspection::after_fixes::fixture::{advisory, decided, place, row, Case};
use crate::reinspection::after_fixes::review::{Action, ReviewEvent};
use crate::reinspection::delivered::{RowId, Severity};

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

/// `(place, status, detail)` of every listed problem.
fn details(page: &Page) -> Vec<(&str, &str, &str)> {
    page.problems
        .iter()
        .map(|p| (p.place.as_str(), p.status.as_str(), p.detail.as_str()))
        .collect()
}

#[test]
fn a_problem_that_is_not_confirmed_says_why_and_names_the_place_it_is_about() {
    let first = Case::new()
        .row(row("p1", Severity::High, RULE, ("src/a.ts", 10), SQL))
        .edited("src/a.ts", (10, 1, 10, 1));
    assert_eq!(
        details(&page_of(&first)),
        [(
            "src/a.ts:10",
            "Not confirmed",
            "The file was not read at the final commit."
        )]
    );
    // The first place is gone, and the second was not read.
    let mut second = first.file("src/a.ts", FileRead::InFull, "clean(x)").answer(
        "p1",
        0,
        Verdict::NoLongerPresent,
        "clean(x)",
    );
    second.delivered.rows[0]
        .places
        .push(place(RULE, "src/b.ts", 20, "db.run(raw)"));
    assert_eq!(
        details(&page_of(&second)),
        [(
            "src/a.ts:10",
            "Not confirmed",
            "At src/b.ts:20: The file was not read at the final commit."
        )]
    );
    // With several repositories it names the right one.
    let several = second.file_elsewhere("src/x.ts", "clean(x)");
    assert_eq!(
        details(&page_of(&several))[0].2,
        "At acme/shop src/b.ts:20: The file was not read at the final commit."
    );
}

#[test]
fn a_problem_whose_file_was_removed_says_so() {
    let case = Case::new()
        .row(row("p1", Severity::High, RULE, ("src/a.ts", 10), SQL))
        .removed_file("src/a.ts");
    assert_eq!(
        details(&page_of(&case)),
        [("src/a.ts:10", "Fixed", "The file was removed.")]
    );
}

#[test]
fn three_reasons_are_printed_and_the_others_are_counted() {
    const SQL: &str = "db.query(`SELECT ${term}`)";
    let copies = |n: usize| {
        let text = format!("db.query(QUERY)\n{}", format!("{SQL}\n").repeat(n));
        let case = Case::new()
            .row(row(
                "p1",
                Severity::Critical,
                "ACME-SQL-1",
                ("src/a.ts", 10),
                SQL,
            ))
            .edited("src/a.ts", (10, 1, 10, 1))
            .file("src/a.ts", FileRead::InFull, &text)
            .answer("p1", 0, Verdict::NoLongerPresent, "db.query(QUERY)");
        page_of(&case).problems[0].detail.clone()
    };
    let three = "The same code is in src/a.ts:2. The same code is in src/a.ts:3. The same code is \
                 in src/a.ts:4.";
    assert_eq!(copies(1), "The same code is in src/a.ts:2.");
    assert_eq!(copies(3), three);
    assert_eq!(copies(4), format!("{three} There is 1 more reason."));
    assert_eq!(copies(5), format!("{three} There are 2 more reasons."));
}

#[test]
fn a_status_the_reviewer_set_says_so() {
    let set = |id: &str, status: FixStatus| {
        let open = Reviewed::of(&mixed().verify(), &[]);
        let shown = open.problems.iter().find(|p| p.found.row.0 == id);
        let mark = shown.expect("listed").mark.clone();
        let event = ReviewEvent {
            row: RowId(id.to_string()),
            action: Action::Correct { status, mark },
            reason: "I read the code.".to_string(),
            by: "The owner".to_string(),
            at: "2026-12-21T08:00:00Z".to_string(),
        };
        let reviewed = Reviewed::of(&mixed().verify(), &[event]);
        let now = chrono::DateTime::UNIX_EPOCH;
        let page = build(&reviewed, &names(), now, false, MAIN_ROWS);
        let listed = page.problems.iter().find(|p| p.id == id).expect("listed");
        (listed.status.clone(), listed.detail.clone())
    };
    let own = "Set by the reviewer after reading the code.";
    for (status, word) in [
        (FixStatus::NotConfirmed, "Not confirmed"),
        (FixStatus::StillOpen, "Still open"),
        (FixStatus::Moved, "Moved"),
        (FixStatus::Regressed, "Returned"),
    ] {
        assert_eq!(set("p3", status), (word.to_string(), own.to_string()));
    }
    // A place that is known is more than the sentence.
    let returned = set("p2", FixStatus::Regressed).1;
    assert_eq!(
        returned,
        "Fixed before, and in the code again at src/b.ts:5."
    );
}

#[test]
fn a_report_with_nothing_to_fix_does_not_say_that_everything_is_fixed() {
    assert_eq!(
        page_of(&Case::new()).remaining,
        ["The original report listed no problems."]
    );
    let fixed = Case::new()
        .row(row("p1", Severity::High, RULE, ("src/a.ts", 10), SQL))
        .removed_file("src/a.ts");
    assert_eq!(
        page_of(&fixed).remaining,
        ["Every problem in the original report is fixed."]
    );
}

/// Four problems and one high advisory: the package says 4, and so does the report.
#[test]
fn dependency_advisories_are_counted_apart_as_in_the_package() {
    let lock = ("package-lock.json", 0);
    let high = row("d1", Severity::High, "DEP-AUDIT", lock, "left-pad@1.0.0");
    let case = mixed().row(advisory(high));
    let page = page_of(&case);
    assert_eq!(page.original_counts, page_of(&mixed()).original_counts);
    assert_eq!(page.original_counts[4].count, 4);
    assert_eq!(page.major_counts, page_of(&mixed()).major_counts);
    assert_eq!(
        page.remaining[1..],
        [
            page_of(&mixed()).remaining[1].clone(),
            "The original report lists 1 dependency advisory separately: 0 fixed, 0 open and 1 \
             not confirmed."
                .to_string()
        ]
    );
    // It still has its status, and the reader sees what it is.
    let listed = page.problems.iter().find(|p| p.id == "d1").expect("listed");
    assert_eq!(listed.status, "Not confirmed");
    assert_eq!(
        listed.detail,
        "Dependency advisory. The file was not read at the final commit."
    );
    assert_eq!(page.problems.len(), 4);
}

#[test]
fn a_changed_file_that_is_no_code_is_not_counted() {
    let case = mixed()
        .added_file("logo.png")
        .file_without_text("logo.png", FileRead::NotCode);
    let page = page_of(&case);
    assert_eq!(page.checked[2], "Changed files read in full: 1 of 1.");
    assert_eq!(page.facts.changed_not_read, 0);
}

#[test]
fn a_rule_that_did_not_run_is_named_beside_the_library() {
    let mut case = mixed();
    case.evidence.rules.changed = Some(vec!["ACME-Z-1".to_string()]);
    assert_eq!(
        page_of(&case).checked[3],
        "Rule library: the one of the original inspection (0c0c0c0c0c0c), but 1 rule was not \
         used as before."
    );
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
