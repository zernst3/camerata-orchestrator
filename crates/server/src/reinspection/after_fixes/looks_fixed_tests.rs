//! What looks fixed and is not: code that was only moved, code nobody touched, and rules that did
//! not run. Each of these once came out as Fixed (review of 2026-12-27).

use super::*;
use crate::reinspection::after_fixes::facts::Facts;
use crate::reinspection::after_fixes::fixture::{row, Case, OTHER, RULES};
use crate::reinspection::after_fixes::review::Reviewed;
use crate::reinspection::delivered::{DeliveredRow, Producer};

const SQL: &str = "db.query(`SELECT ${term}`)";
const RULE: &str = "ACME-SQL-1";
const NEW: &str = "db.query(QUERY, [term])";

/// A critical problem at `src/a.ts:10`.
fn problem() -> Case {
    Case::new().row(row("p1", Severity::Critical, RULE, ("src/a.ts", 10), SQL))
}

/// [`problem`] with its line rewritten, `text` as the file now and the answer "gone".
fn gone_with(text: &str) -> Case {
    problem()
        .edited("src/a.ts", (10, 1, 10, 1))
        .file("src/a.ts", FileRead::InFull, text)
        .answer("p1", 0, Verdict::NoLongerPresent, NEW)
}

/// The file of [`problem`] was removed, and `src/new.ts` is new with `text`.
fn removed_with(text: &str) -> Case {
    problem()
        .removed_file("src/a.ts")
        .added_file("src/new.ts")
        .file("src/new.ts", FileRead::InFull, text)
}

/// Every reason in order.
fn whys(problem: &ProblemStatus) -> Vec<Why> {
    let reasons = problem.reasons();
    reasons.into_iter().map(|(_, why)| why.clone()).collect()
}

fn why(problem: &ProblemStatus) -> Why {
    assert_eq!(problem.status, FixStatus::NotConfirmed, "{problem:?}");
    let reasons = problem.reasons();
    assert_eq!(reasons.len(), 1, "{reasons:?}");
    reasons[0].1.clone()
}

fn same_code_in(path: &str, line: usize) -> Why {
    Why::SameCodeIn {
        path: path.to_string(),
        line,
    }
}

fn facts(case: &Case) -> Facts {
    Facts::of(&Reviewed::of(&case.verify(), &[]))
}

/// The owner may call it fixed, with a reason.
fn owner_may_settle(problem: &ProblemStatus) -> bool {
    problem.places.iter().all(PlaceStatus::supports_fixed)
}

// ── Moved ────────────────────────────────────────────────────────────────

#[test]
fn a_line_that_moved_down_in_its_own_file_is_not_fixed() {
    let nine = "\n".repeat(9);
    let moved = gone_with(&format!("{nine}{NEW}\nother()\n  {SQL};\n")).only();
    assert_eq!(why(&moved), same_code_in("src/a.ts", 12));
    assert!(owner_may_settle(&moved), "it was read and answered");
    let clean = gone_with(&format!("{nine}{NEW}\nother()\n")).only();
    assert_eq!(clean.status, FixStatus::Fixed);
}

#[test]
fn code_over_several_lines_is_found_with_other_spacing() {
    let mut case = gone_with(&format!("{NEW}\nif (x) {{\n      run(\n  raw)\n}}\n"));
    case.delivered.rows[0].places[0].code = "run(\n    raw)".to_string();
    assert_eq!(why(&case.only()), same_code_in("src/a.ts", 3));
}

#[test]
fn a_guard_above_the_line_can_fix_it() {
    // The line itself is as it was, one below its old place.
    let guarded = problem()
        .edited("src/a.ts", (9, 0, 10, 1))
        .file(
            "src/a.ts",
            FileRead::InFull,
            &format!("{}if (!known(term)) return;\n{SQL}\n", "\n".repeat(9)),
        )
        .answer(
            "p1",
            0,
            Verdict::NoLongerPresent,
            "if (!known(term)) return;",
        )
        .only();
    assert_eq!(guarded.status, FixStatus::Fixed);
}

#[test]
fn code_that_went_to_another_repository_is_not_fixed() {
    let nowhere = gone_with(NEW).file_elsewhere("src/x.ts", "clean(x)");
    assert_eq!(nowhere.only().status, FixStatus::Fixed);
    let pasted = gone_with(NEW).file_elsewhere("src/x.ts", SQL);
    assert_eq!(
        why(&pasted.only()),
        same_code_in(&format!("{OTHER} src/x.ts"), 1)
    );
    let removed = removed_with("clean(x)").file_elsewhere("src/x.ts", SQL);
    assert_eq!(
        why(&removed.only()),
        same_code_in(&format!("{OTHER} src/x.ts"), 1)
    );
    // Of the other repository, too, every changed file must have been read.
    let mut part = removed_with("clean(x)").file_elsewhere("src/x.ts", "clean(x)");
    part.evidence.files.last_mut().expect("it").read = FileRead::InPart;
    assert_eq!(why(&part.only()), Why::FileRemovedRestNotRead);
}

#[test]
fn a_removed_file_with_too_little_code_to_look_for_is_not_confirmed() {
    for code in ["", "run()"] {
        let mut case = removed_with("run()");
        case.delivered.rows[0].places[0].code = code.to_string();
        let problem = case.only();
        assert_eq!(why(&problem), Why::FileRemovedShortCode, "{code:?}");
        assert!(owner_may_settle(&problem));
    }
}

#[test]
fn a_changed_file_that_could_not_be_searched_leaves_a_doubt() {
    let removed = problem()
        .removed_file("src/a.ts")
        .added_file("src/new.ts")
        .file_without_text("src/new.ts", FileRead::InFull);
    assert_eq!(why(&removed.only()), Why::NotSearched);
    assert!(!owner_may_settle(&removed.only()), "a gap is not settled");
    // Nobody read the new file, and nobody handed it in.
    let unread = gone_with(NEW).added_file("src/new.ts");
    assert_eq!(why(&unread.only()), Why::NotSearched);
    // An image has no code to look for.
    let image = gone_with(NEW)
        .added_file("logo.png")
        .file_without_text("logo.png", FileRead::NotCode);
    assert_eq!(image.only().status, FixStatus::Fixed);
}

#[test]
fn a_removed_file_and_a_new_report_of_its_rule_in_changed_code_is_not_confirmed() {
    let report = |path: &str, rule: &str| {
        removed_with("db.query(other)").found(row(
            "n1",
            Severity::Critical,
            rule,
            (path, 3),
            "db.query(other)",
        ))
    };
    let renamed = report("src/new.ts", RULE).only();
    assert_eq!(
        why(&renamed),
        Why::FileRemovedSameRule {
            path: "src/new.ts".to_string(),
            line: 3,
        }
    );
    assert!(owner_may_settle(&renamed));
    // Of another rule, or in a file nobody changed: not the code that was removed.
    for other in [report("src/new.ts", "ACME-Z-1"), report("src/old.ts", RULE)] {
        assert_eq!(other.only().status, FixStatus::Fixed);
    }
}

#[test]
fn a_report_that_belongs_to_another_problem_is_no_sign_of_a_move() {
    let case = removed_with("clean(x)")
        .row(row(
            "p2",
            Severity::High,
            RULE,
            ("src/b.ts", 5),
            "db.run(raw)",
        ))
        .edited("src/b.ts", (5, 1, 5, 1))
        .file("src/b.ts", FileRead::InFull, "db.run(raw2)")
        .found(row("n1", Severity::High, RULE, ("src/b.ts", 5), "x"));
    let statuses: Vec<FixStatus> = case.verify().problems.iter().map(|p| p.status).collect();
    assert_eq!(statuses, [FixStatus::Fixed, FixStatus::StillOpen]);
}

// ── Not touched ──────────────────────────────────────────────────────────

#[test]
fn code_nobody_touched_is_not_fixed_by_an_answer_alone() {
    let untouched = problem().file("src/a.ts", FileRead::InFull, SQL).answer(
        "p1",
        0,
        Verdict::NoLongerPresent,
        SQL,
    );
    let found = untouched.only();
    assert_eq!(why(&found), Why::CodeUnchanged);
    // The fix can be in another file, which the owner may say.
    assert!(owner_may_settle(&found));
    // The same line under another rule: a new problem, and the old one is not fixed.
    let seen = untouched
        .found(row("n1", Severity::High, "ACME-Z-1", ("src/a.ts", 10), SQL))
        .verify();
    assert_eq!(why(&seen.problems[0]), Why::CodeUnchanged);
    assert_eq!(seen.new_problems.len(), 1);
}

#[test]
fn a_problem_of_a_whole_file_is_untouched_when_the_file_is() {
    let whole = |edited: bool| {
        let mut case = Case::new()
            .row(row("p1", Severity::High, RULE, ("src/a.ts", 0), ""))
            .file("src/a.ts", FileRead::InFull, NEW)
            .answer("p1", 0, Verdict::NoLongerPresent, NEW);
        if edited {
            case = case.edited("src/a.ts", (80, 1, 80, 1));
        }
        case.only()
    };
    assert_eq!(why(&whole(false)), Why::CodeUnchanged);
    assert_eq!(whole(true).status, FixStatus::Fixed);
}

// ── Rules ────────────────────────────────────────────────────────────────

/// The row that says that `rule` could not be completed.
fn not_completed(rule: &str) -> DeliveredRow {
    let mut row = row("x1", Severity::Info, rule, ("", 0), "");
    row.kind = "not_assessed".to_string();
    row
}

#[test]
fn a_rule_that_could_not_be_completed_is_kept_and_fixes_nothing() {
    let own = gone_with(NEW).found(not_completed(RULE));
    let problem = own.only();
    assert_eq!(
        why(&problem),
        Why::RuleNotCompleted {
            rule: RULE.to_string()
        }
    );
    assert!(!owner_may_settle(&problem));
    assert_eq!(own.verify().not_completed, [RULE]);
    // Another rule: the problem is fixed, and nobody knows whether that rule has new ones.
    let other = gone_with(NEW).found(not_completed("ACME-Z-1"));
    assert_eq!(other.only().status, FixStatus::Fixed);
    assert!(other.verify().new_problems.is_empty());
    assert!(facts(&gone_with(NEW)).no_new_major());
    let facts = facts(&other);
    assert_eq!(facts.rules_not_completed, 1);
    assert!(facts.all_major_fixed() && !facts.no_new_major());
}

#[test]
fn a_rule_that_was_switched_off_takes_the_second_half_away() {
    let mut case = gone_with(NEW);
    case.evidence.rules.changed = Some(vec!["ACME-Z-1".to_string()]);
    assert_eq!(case.evidence.rules.digest, RULES, "the library is the same");
    let facts = facts(&case);
    assert!(facts.all_major_fixed() && !facts.no_new_major());
    assert_eq!((facts.same_rules, facts.rules_changed), (false, 1));
}

#[test]
fn a_changed_rule_is_named_before_a_contradiction() {
    let reported = |rules: Option<Vec<String>>| {
        let mut case = gone_with(NEW).found(row("n1", Severity::High, RULE, ("src/a.ts", 10), "x"));
        case.evidence.rules.changed = rules;
        case.only()
    };
    assert_eq!(why(&reported(Some(Vec::new()))), Why::Contradicted);
    let changed = reported(Some(vec![RULE.to_string()]));
    let rule = RULE.to_string();
    assert_eq!(
        whys(&changed),
        [Why::RuleChanged { rule }, Why::Contradicted]
    );
    assert!(!owner_may_settle(&changed));
}

// ── Answers ──────────────────────────────────────────────────────────────

#[test]
fn a_quote_too_short_to_prove_anything_proves_nothing() {
    let quoted = |quote: &str| {
        let case = problem().edited("src/a.ts", (10, 1, 10, 1));
        case.file("src/a.ts", FileRead::InFull, NEW)
            .answer("p1", 0, Verdict::NoLongerPresent, quote)
            .only()
    };
    assert_eq!(why(&quoted(")")), Why::QuoteNotFound);
    assert_eq!(why(&quoted("db.quer")), Why::QuoteNotFound);
    assert_eq!(quoted("db.query").status, FixStatus::Fixed);
}

#[test]
fn a_fixed_package_is_shown_as_fixed_although_a_lock_file_is_no_code() {
    let bumped = |by_the_same_check: bool| {
        let mut case = Case::new()
            .row(row(
                "p1",
                Severity::High,
                "DEP-AUDIT",
                ("package-lock.json", 0),
                "left-pad@1.0.0",
            ))
            .edited("package-lock.json", (40, 1, 40, 1))
            .file_without_text("package-lock.json", FileRead::NotCode)
            .answer("p1", 0, Verdict::NoLongerPresent, "");
        case.delivered.rows[0].producer = Producer::TokenFree;
        if by_the_same_check {
            case.evidence.answers[0].by = CheckedBy::SameCheckAgain;
        }
        case.only()
    };
    assert_eq!(bumped(true).status, FixStatus::Fixed);
    assert_eq!(why(&bumped(false)), Why::NotRead);
}

#[test]
fn a_contradiction_in_a_file_read_in_part_is_not_for_the_owner_to_settle() {
    let read = |read: FileRead| {
        problem()
            .edited("src/a.ts", (10, 1, 10, 1))
            .file("src/a.ts", read, NEW)
            .answer("p1", 0, Verdict::NoLongerPresent, NEW)
            .found(row("n1", Severity::High, RULE, ("src/a.ts", 10), "x"))
            .only()
    };
    assert!(owner_may_settle(&read(FileRead::InFull)));
    for (part, gap) in [
        (FileRead::InPart, Why::ReadInPart),
        (FileRead::NotRead, Why::NotRead),
    ] {
        assert_eq!(whys(&read(part)), [Why::Contradicted, gap]);
        assert!(!owner_may_settle(&read(part)));
    }
}

#[test]
fn a_new_problem_beside_a_matched_one_is_listed() {
    // Another row two lines below the matched one, and critical.
    let seen = problem()
        .found(row("n1", Severity::Critical, RULE, ("src/a.ts", 10), "x"))
        .found(row(
            "n2",
            Severity::Critical,
            "ACME-Z-1",
            ("src/a.ts", 12),
            "y",
        ))
        .verify();
    let new: Vec<&str> = seen.new_problems.iter().map(|n| n.row.0.as_str()).collect();
    assert_eq!(new, ["n2"]);
}

// ── Two ends of the app ──────────────────────────────────────────────────

/// The difference between a call and its server can end or stay without a change at the call. What
/// was read at one end settles nothing alone; the owner can, after reading both.
#[test]
fn a_problem_between_two_parts_of_the_app_is_not_fixed_by_a_look_at_one() {
    for rule in ["ARCH-APP-SERVER-AGREE-1", "arch-app-database-agree-1"] {
        let of = |own: &str, also: Option<&str>| {
            let mut head = row("p1", Severity::Critical, own, ("src/a.ts", 10), SQL);
            head.also_rules = also.map(str::to_string).into_iter().collect();
            Case::new()
                .row(head)
                .edited("src/a.ts", (10, 1, 10, 1))
                .file(
                    "src/a.ts",
                    FileRead::InFull,
                    &format!("{}{NEW}\n", "\n".repeat(9)),
                )
                .answer("p1", 0, Verdict::NoLongerPresent, NEW)
                .only()
        };
        for problem in [of(rule, None), of(RULE, Some(rule))] {
            assert_eq!(why(&problem), Why::OtherEndNotCompared);
            assert!(owner_may_settle(&problem));
        }
    }
    assert_eq!(gone_with(NEW).only().status, FixStatus::Fixed);
}

/// Where a check still sees it, it is open, whichever end that is.
#[test]
fn a_problem_between_two_parts_that_is_still_seen_is_open() {
    let rule = "ARCH-APP-SERVER-AGREE-1";
    let case = Case::new()
        .row(row("p1", Severity::High, rule, ("src/a.ts", 10), SQL))
        .edited("src/a.ts", (10, 1, 10, 1))
        .file(
            "src/a.ts",
            FileRead::InFull,
            &format!("{}{NEW}\n", "\n".repeat(9)),
        )
        .answer("p1", 0, Verdict::StillPresent, NEW);
    assert_eq!(case.only().status, FixStatus::StillOpen);
}

/// The file of one end was deleted. Nobody looked at the other end, so that is no fix by itself.
#[test]
fn a_deleted_file_settles_no_problem_between_two_parts_of_the_app() {
    let of = |rule: &str| {
        Case::new()
            .row(row("p1", Severity::High, rule, ("src/a.ts", 10), SQL))
            .removed_file("src/a.ts")
            .only()
    };
    assert_eq!(of(RULE).status, FixStatus::Fixed);
    assert_eq!(
        why(&of("ARCH-APP-SERVER-AGREE-1")),
        Why::OtherEndNotCompared
    );
}
