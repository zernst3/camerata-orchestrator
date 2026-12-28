//! One test per status and per way a fix can look done when it is not.

use std::collections::BTreeMap;

use super::*;
use crate::fix_record_agreement::RecordClaim;
use crate::reinspection::after_fixes::evidence::CheckedBy;
use crate::reinspection::after_fixes::fixture::{decided, place, row, Case, REPO};
use crate::reinspection::after_fixes::matching::WINDOW;
use crate::reinspection::delivered::{DeliveredList, DeliveredRow, PlaceRole, Producer};
use crate::reinspection::diff_map::DiffMap;
use crate::reinspection::earlier::LinkPurpose;

const SQL: &str = "db.query(`SELECT ${term}`)";
const RULE: &str = "ACME-SQL-1";

/// A critical problem at `src/a.ts:10`, whose line was rewritten.
fn one() -> Case {
    Case::new()
        .row(row("p1", Severity::Critical, RULE, ("src/a.ts", 10), SQL))
        .edited("src/a.ts", (10, 1, 10, 1))
}

/// [`one`], with the file read in full, so that only the answer is missing.
fn read() -> Case {
    one().file("src/a.ts", FileRead::InFull, "db.query(QUERY, [term])")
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

fn now(problem: &ProblemStatus) -> Vec<(String, usize)> {
    let at = problem.now_at();
    at.iter().map(|a| (a.path.clone(), a.line)).collect()
}

// ── Fixed ────────────────────────────────────────────────────────────────

#[test]
fn fixed_needs_the_place_read_in_full_and_the_answer_that_it_is_gone() {
    let case = read().answer("p1", 0, Verdict::NoLongerPresent, "db.query(QUERY, [term])");
    let problem = case.only();
    assert_eq!(problem.status, FixStatus::Fixed);
    assert_eq!(problem.places[0].outcome, PlaceOutcome::Gone);
    assert!(!problem.places[0].code_unchanged);
    assert!(case.verify().new_problems.is_empty());
}

#[test]
fn silence_is_never_fixed() {
    assert_eq!(why(&read().only()), Why::NotChecked);
}

#[test]
fn a_place_that_was_not_read_in_full_is_not_confirmed_whatever_the_answer() {
    let gone = |case: Case| {
        case.answer("p1", 0, Verdict::NoLongerPresent, "db.query(QUERY")
            .only()
    };
    let part = one().file("src/a.ts", FileRead::InPart, "db.query(QUERY, [term])");
    assert_eq!(why(&gone(part)), Why::ReadInPart);
    let none = one().file("src/a.ts", FileRead::NotRead, "db.query(QUERY, [term])");
    assert_eq!(why(&gone(none)), Why::NotRead);
    // No record of the file at all.
    assert_eq!(why(&gone(one())), Why::NotRead);
    // That is one gap. Another changed file without its text is a second one.
    let two = one()
        .added_file("src/c.ts")
        .file_without_text("src/c.ts", FileRead::InFull);
    assert_eq!(whys(&gone(two)), [Why::NotRead, Why::NotSearched]);
}

#[test]
fn an_answer_counts_only_with_code_that_is_there_and_for_the_final_commit() {
    let unsure = read().answer("p1", 0, Verdict::CannotTell, "db.query(QUERY");
    assert_eq!(why(&unsure.only()), Why::CannotTell);
    let invented = read().answer("p1", 0, Verdict::NoLongerPresent, "db.safe(term)");
    assert_eq!(why(&invented.only()), Why::QuoteNotFound);
    let empty = read().answer("p1", 0, Verdict::NoLongerPresent, "  ");
    assert_eq!(why(&empty.only()), Why::QuoteNotFound);
    let mut older = read().answer("p1", 0, Verdict::NoLongerPresent, "db.query(QUERY");
    older.evidence.answers[0].commit = older.original.repos[0].from.clone();
    assert_eq!(why(&older.only()), Why::NotChecked);
    // Two answers that differ say nothing.
    let two = read()
        .answer("p1", 0, Verdict::NoLongerPresent, "db.query(QUERY")
        .answer("p1", 0, Verdict::CannotTell, "db.query(QUERY");
    assert_eq!(why(&two.only()), Why::CannotTell);
}

#[test]
fn a_check_without_a_model_answers_only_for_what_such_a_check_found() {
    let same_check = |producer: Producer| {
        let mut case = read().answer("p1", 0, Verdict::NoLongerPresent, "");
        case.evidence.answers[0].by = CheckedBy::SameCheckAgain;
        case.delivered.rows[0].producer = producer;
        case.only()
    };
    assert_eq!(same_check(Producer::TokenFree).status, FixStatus::Fixed);
    assert_eq!(why(&same_check(Producer::Model)), Why::NotChecked);
}

#[test]
fn a_problem_with_several_places_is_fixed_when_every_place_is() {
    let mut case =
        read()
            .edited("src/b.ts", (4, 1, 4, 1))
            .file("src/b.ts", FileRead::InFull, "clean(x)");
    let mut second = place(RULE, "src/b.ts", 4, "db.run(raw)");
    second.role = PlaceRole::Absorbed;
    case.delivered.rows[0].places.push(second);
    let case = case.answer("p1", 0, Verdict::NoLongerPresent, "db.query(QUERY");
    assert_eq!(why(&case.only()), Why::NotChecked);
    let case = case.answer("p1", 1, Verdict::NoLongerPresent, "clean(x)");
    assert_eq!(case.only().status, FixStatus::Fixed);
}

#[test]
fn a_row_the_problem_carries_counts_too() {
    let mut carried = row("p2", Severity::Low, "ACME-B-1", ("src/a.ts", 10), SQL);
    carried.carried_by = Some(RowId("p1".to_string()));
    let case = read()
        .row(carried)
        .answer("p1", 0, Verdict::NoLongerPresent, "db.query(QUERY");
    assert_eq!(why(&case.only()), Why::NotChecked);
    let case = case.answer("p2", 0, Verdict::StillPresent, "db.query(QUERY");
    assert_eq!(case.only().status, FixStatus::StillOpen);
}

#[test]
fn a_place_is_agreed_not_to_be_fixed_only_when_every_row_there_is() {
    let decision = |kind: Option<&str>| {
        let head = row("p1", Severity::Critical, RULE, ("src/a.ts", 10), SQL);
        let mut second = row("p2", Severity::High, "ACME-B-1", ("src/a.ts", 10), SQL);
        if let Some(kind) = kind {
            second = decided(second, kind, "As decided");
        }
        second.carried_by = Some(RowId("p1".to_string()));
        let accepted = decided(head, "Ignored", "Accepted risk");
        let mut case = read().row(second);
        case.delivered.rows[0] = accepted;
        case.only().decision
    };
    assert_eq!(decision(None), None);
    assert_eq!(decision(Some("Confirmed")).expect("one").kind, "Confirmed");
    assert_eq!(
        decision(Some("TechDebtLater")).expect("one").kind,
        "Ignored"
    );
}

// ── A removed file ───────────────────────────────────────────────────────

fn removed(read: FileRead, text: &str) -> ProblemStatus {
    Case::new()
        .row(row("p1", Severity::High, RULE, ("src/a.ts", 10), SQL))
        .removed_file("src/a.ts")
        .added_file("src/new.ts")
        .file("src/new.ts", read, text)
        .only()
}

#[test]
fn a_removed_file_is_fixed_only_when_its_code_went_nowhere() {
    let gone = removed(FileRead::InFull, "clean(x)");
    assert_eq!(gone.status, FixStatus::Fixed);
    assert_eq!(gone.places[0].outcome, PlaceOutcome::FileRemoved);
    assert_eq!(
        why(&removed(FileRead::InPart, "clean(x)")),
        Why::FileRemovedRestNotRead
    );
    // Cut and pasted, and the inspection said nothing about the new place.
    let pasted = removed(FileRead::InFull, &format!("  {SQL};\n"));
    assert_eq!(
        why(&pasted),
        Why::SameCodeIn {
            path: "src/new.ts".to_string(),
            line: 1,
        }
    );
}

// ── Still open ───────────────────────────────────────────────────────────

#[test]
fn still_open_when_it_is_reported_at_its_place_or_the_answer_says_so() {
    // Another headline, a line off, new spacing: the same problem.
    let again = row("n1", Severity::High, RULE, ("src/a.ts", 12), "other()");
    let reported = read().found(again);
    assert_eq!(reported.only().status, FixStatus::StillOpen);
    assert_eq!(now(&reported.only()), [("src/a.ts".to_string(), 12)]);
    assert!(reported.verify().new_problems.is_empty());

    let answered = read().answer("p1", 0, Verdict::StillPresent, "db.query(QUERY");
    assert_eq!(answered.only().status, FixStatus::StillOpen);
}

#[test]
fn a_line_that_moved_is_followed() {
    // Twenty lines were added above it.
    let case = Case::new()
        .row(row("p1", Severity::Critical, RULE, ("src/a.ts", 10), SQL))
        .edited("src/a.ts", (2, 0, 3, 20))
        .found(row("n1", Severity::Critical, RULE, ("src/a.ts", 30), "x"));
    assert_eq!(case.only().status, FixStatus::StillOpen);
    assert_eq!(now(&case.only()), [("src/a.ts".to_string(), 30)]);
    assert!(case.verify().new_problems.is_empty());

    // A report at the old line number is another problem.
    let other = Case::new()
        .row(row("p1", Severity::Critical, RULE, ("src/a.ts", 10), SQL))
        .edited("src/a.ts", (2, 0, 3, 20))
        .found(row("n1", Severity::Critical, RULE, ("src/a.ts", 10), "x"));
    assert_eq!(other.only().status, FixStatus::NotConfirmed);
    assert_eq!(other.verify().new_problems.len(), 1);
}

#[test]
fn the_window_after_following_a_line_is_three_lines() {
    let at = |line: usize| {
        read()
            .found(row("n1", Severity::High, RULE, ("src/a.ts", line), "x"))
            .only()
            .status
    };
    assert_eq!(at(10 + WINDOW), FixStatus::StillOpen);
    assert_eq!(at(10 - WINDOW), FixStatus::StillOpen);
    assert_eq!(at(10 + WINDOW + 1), FixStatus::NotConfirmed);
    assert_eq!(at(10 - WINDOW - 1), FixStatus::NotConfirmed);
}

#[test]
fn the_headline_never_matches_and_the_rule_always_must() {
    let mut other_rule = row("n1", Severity::High, "ACME-X-9", ("src/a.ts", 10), SQL);
    other_rule.headline = "Made-up problem p1".to_string();
    let case = read().found(other_rule.clone());
    assert_eq!(case.only().status, FixStatus::NotConfirmed);
    assert_eq!(case.verify().new_problems.len(), 1);
    // The original rule named beside another one is enough.
    other_rule.also_rules = vec![RULE.to_string()];
    assert_eq!(read().found(other_rule).only().status, FixStatus::StillOpen);
}

#[test]
fn a_report_against_the_answer_is_not_confirmed() {
    let case = read()
        .answer("p1", 0, Verdict::NoLongerPresent, "db.query(QUERY")
        .found(row("n1", Severity::High, RULE, ("src/a.ts", 10), "x"));
    assert_eq!(why(&case.only()), Why::Contradicted);
}

#[test]
fn of_two_same_lines_the_one_that_is_left_stays_open() {
    let case = Case::new()
        .row(row("p1", Severity::High, RULE, ("src/a.ts", 10), SQL))
        .row(row("p2", Severity::High, RULE, ("src/a.ts", 12), SQL))
        .edited("src/a.ts", (10, 1, 10, 1))
        .file(
            "src/a.ts",
            FileRead::InFull,
            &format!("{}{SQL}", "\n".repeat(11)),
        )
        .answer("p1", 0, Verdict::NoLongerPresent, SQL)
        .found(row("n1", Severity::High, RULE, ("src/a.ts", 12), SQL));
    let statuses: Vec<FixStatus> = case.verify().problems.iter().map(|p| p.status).collect();
    assert_eq!(statuses, [FixStatus::Fixed, FixStatus::StillOpen]);
}

// ── Moved ────────────────────────────────────────────────────────────────

#[test]
fn a_renamed_file_takes_its_problem_with_it() {
    let renamed = || {
        Case::new()
            .row(row("p1", Severity::Critical, RULE, ("src/a.ts", 10), SQL))
            .renamed("src/a.ts", "src/b.ts", &[])
            .file("src/b.ts", FileRead::InFull, SQL)
    };
    let reported = renamed().found(row("n1", Severity::High, RULE, ("src/b.ts", 10), "x"));
    assert_eq!(reported.only().status, FixStatus::Moved);
    assert_eq!(now(&reported.only()), [("src/b.ts".to_string(), 10)]);
    let answered = renamed().answer("p1", 0, Verdict::StillPresent, SQL);
    assert_eq!(answered.only().status, FixStatus::Moved);
    // The new file is the one that must be read.
    let gone = Case::new()
        .row(row("p1", Severity::Critical, RULE, ("src/a.ts", 10), SQL))
        .renamed("src/a.ts", "src/b.ts", &[(10, 1, 10, 1)])
        .file("src/b.ts", FileRead::InFull, "clean(x)")
        .answer("p1", 0, Verdict::NoLongerPresent, "clean(x)");
    assert_eq!(gone.only().status, FixStatus::Fixed);
}

#[test]
fn code_that_went_to_another_file_is_moved_and_not_fixed() {
    let case = read()
        .answer("p1", 0, Verdict::NoLongerPresent, "db.query(QUERY")
        .added_file("src/c.ts")
        .found(row(
            "n1",
            Severity::High,
            RULE,
            ("src/c.ts", 3),
            &format!("   {SQL}"),
        ));
    assert_eq!(case.only().status, FixStatus::Moved);
    assert_eq!(now(&case.only()), [("src/c.ts".to_string(), 3)]);
    assert!(case.verify().new_problems.is_empty());
}

#[test]
fn a_move_nobody_reported_is_not_confirmed() {
    let case = read()
        .answer("p1", 0, Verdict::NoLongerPresent, "db.query(QUERY")
        .added_file("src/c.ts")
        .file("src/c.ts", FileRead::InFull, SQL);
    assert!(matches!(why(&case.only()), Why::SameCodeIn { .. }));
}

#[test]
fn short_code_identifies_nothing() {
    let mut case = read()
        .answer("p1", 0, Verdict::NoLongerPresent, "db.query(QUERY")
        .added_file("src/c.ts")
        .file("src/c.ts", FileRead::InFull, "run()")
        .found(row("n1", Severity::High, RULE, ("src/c.ts", 3), "run()"));
    case.delivered.rows[0].places[0].code = "run()".to_string();
    // It is not matched, so it is a new problem. Of the same rule, so the owner looks at both.
    assert_eq!(
        why(&case.only()),
        Why::SameRuleIn {
            path: "src/c.ts".to_string(),
            line: 3,
        }
    );
    assert_eq!(case.verify().new_problems.len(), 1);
    case.evidence.found.clear();
    assert_eq!(case.only().status, FixStatus::Fixed);
}

#[test]
fn two_places_with_the_same_code_do_not_share_one_new_place() {
    let case = Case::new()
        .row(row("p1", Severity::High, RULE, ("src/a.ts", 10), SQL))
        .row(row("p2", Severity::High, RULE, ("src/b.ts", 10), SQL))
        .removed_file("src/a.ts")
        .removed_file("src/b.ts")
        .added_file("src/c.ts")
        .file("src/c.ts", FileRead::InFull, SQL)
        .found(row("n1", Severity::High, RULE, ("src/c.ts", 3), SQL));
    let problems = case.verify().problems;
    assert_eq!(problems[0].status, FixStatus::Moved);
    let pasted = Why::SameCodeIn {
        path: "src/c.ts".to_string(),
        line: 1,
    };
    assert_eq!(whys(&problems[1]), [Why::CannotTellWhichMoved, pasted]);
}

// ── A copy ───────────────────────────────────────────────────────────────

#[test]
fn a_copy_in_a_second_place_is_a_new_problem_and_the_first_stays_open() {
    let copy = || row("n2", Severity::Critical, RULE, ("src/c.ts", 3), SQL);
    let both = read()
        .added_file("src/c.ts")
        .found(row("n1", Severity::Critical, RULE, ("src/a.ts", 10), SQL))
        .found(copy())
        .verify();
    assert_eq!(both.problems[0].status, FixStatus::StillOpen);
    assert_eq!(both.new_problems.len(), 1);
    assert_eq!(both.new_problems[0].row.0, "n2");
    assert_eq!(both.new_problems[0].copy_of, Some(RowId("p1".to_string())));
    assert!(both.new_problems[0].in_changed_file);

    // The answer alone says that the first is still there: the copy is not where it went.
    let answered = read()
        .answer("p1", 0, Verdict::StillPresent, "db.query(QUERY")
        .found(copy())
        .verify();
    assert_eq!(answered.problems[0].status, FixStatus::StillOpen);
    assert_eq!(answered.new_problems.len(), 1);
}

#[test]
fn a_copy_on_the_same_reported_row_is_not_lost() {
    let mut merged = row("n1", Severity::Critical, RULE, ("src/a.ts", 10), SQL);
    merged.places.push(place(RULE, "src/c.ts", 3, SQL));
    // A second mark beside the matched place is the same place.
    merged.places.push(place("ACME-B-1", "src/a.ts", 11, ""));
    let seen = read().found(merged).verify();
    assert_eq!(seen.problems[0].status, FixStatus::StillOpen);
    let new: Vec<&str> = seen
        .new_problems
        .iter()
        .map(|n| n.at.path.as_str())
        .collect();
    assert_eq!(new, ["src/c.ts"]);
}

// ── Regressed ────────────────────────────────────────────────────────────

#[test]
fn a_fix_on_the_record_that_is_open_again_is_regressed() {
    let open = |claim| {
        read()
            .recorded("p1", claim)
            .found(row("n1", Severity::High, RULE, ("src/a.ts", 10), "x"))
            .only()
    };
    let back = open(RecordClaim::FixedAndMerged);
    assert_eq!(back.status, FixStatus::Regressed);
    assert_eq!(
        back.disagrees.as_deref(),
        Some(
            "The fix record says \"Fixed in Fix 3, Family F-2, merged at 2b2b2b2\" but the \
             re-inspection says \"Still open\"."
        )
    );
    // Never verified as fixed, so it did not come back.
    let never = open(RecordClaim::MergedNotVerified);
    assert_eq!(
        (never.status, never.disagrees),
        (FixStatus::StillOpen, None)
    );
}

#[test]
fn a_fix_record_that_disagrees_or_misses_the_problem_is_held() {
    let gone = || read().answer("p1", 0, Verdict::NoLongerPresent, "db.query(QUERY");
    let agreed = gone().recorded("p1", RecordClaim::FixedAndMerged).only();
    assert_eq!((agreed.status, agreed.disagrees), (FixStatus::Fixed, None));
    let other = gone().recorded("p1", RecordClaim::NotInMergedCode).only();
    assert_eq!(other.status, FixStatus::Fixed);
    assert!(other.disagrees.is_some());
    let missing = gone().recorded("p9", RecordClaim::FixedAndMerged).only();
    assert_eq!(
        missing.disagrees.as_deref(),
        Some("The fix record does not name this problem.")
    );
    assert_eq!(gone().only().disagrees, None, "no fix record at all");
}

// ── New problems ─────────────────────────────────────────────────────────

#[test]
fn a_fix_that_brought_a_new_critical_problem_shows_it() {
    let seen = read()
        .answer("p1", 0, Verdict::NoLongerPresent, "db.query(QUERY")
        .found(row(
            "n1",
            Severity::Critical,
            "ACME-AUTH-1",
            ("src/a.ts", 10),
            "allowAll(request)",
        ))
        .verify();
    assert_eq!(seen.problems[0].status, FixStatus::Fixed);
    let new = &seen.new_problems[0];
    assert_eq!(
        (new.severity, new.copy_of.is_none()),
        (Severity::Critical, true)
    );
    assert!(new.in_changed_file);
}

#[test]
fn what_the_reviewer_ruled_out_and_two_rows_at_one_place_are_not_counted_twice() {
    let mut out = row("n1", Severity::Critical, "ACME-X-1", ("src/z.ts", 5), "x");
    out.list = DeliveredList::RuledOut;
    let head = row("n2", Severity::High, "ACME-X-2", ("src/z.ts", 9), "y");
    let mut carried = row("n3", Severity::Low, "ACME-X-3", ("src/z.ts", 9), "y");
    carried.carried_by = Some(RowId("n2".to_string()));
    let seen = read().found(out).found(head).found(carried).verify();
    let new: Vec<&str> = seen.new_problems.iter().map(|n| n.row.0.as_str()).collect();
    assert_eq!(new, ["n2"]);
    assert!(!seen.new_problems[0].in_changed_file);
}

// ── Rules ────────────────────────────────────────────────────────────────

#[test]
fn a_rule_that_changed_keeps_its_problem_from_being_fixed() {
    let with = |changed: Option<Vec<String>>| {
        let mut case = read().answer("p1", 0, Verdict::NoLongerPresent, "db.query(QUERY");
        case.evidence.rules = RulesUsed {
            digest: "sha256:other".to_string(),
            changed,
        };
        case.only()
    };
    let changed = Why::RuleChanged {
        rule: RULE.to_string(),
    };
    assert_eq!(why(&with(Some(vec![RULE.to_string()]))), changed);
    // Nobody compared the two libraries.
    assert_eq!(why(&with(None)), changed);
    // Switched off this time: the library is the same, the rule did not run.
    let mut off = read().answer("p1", 0, Verdict::NoLongerPresent, "db.query(QUERY");
    off.evidence.rules.changed = Some(vec![RULE.to_string()]);
    assert_eq!(why(&off.only()), changed);
    // Another rule changed, not this one.
    let other = with(Some(vec!["ACME-Z-1".to_string()]));
    assert_eq!(other.status, FixStatus::Fixed);
}

// ── The list and the inputs ──────────────────────────────────────────────

#[test]
fn every_problem_gets_a_status_whatever_its_severity_and_ruled_out_rows_get_none() {
    let mut out = row("p4", Severity::High, RULE, ("src/d.ts", 1), SQL);
    out.list = DeliveredList::RuledOut;
    let case = Case::new()
        .row(row("p1", Severity::Critical, RULE, ("src/a.ts", 1), SQL))
        .row(row("p2", Severity::Medium, RULE, ("src/b.ts", 1), SQL))
        .row(row("p3", Severity::Info, RULE, ("src/c.ts", 0), ""))
        .row(out);
    let seen = case.verify();
    let given: Vec<(&str, Severity)> = seen
        .problems
        .iter()
        .map(|p| (p.row.0.as_str(), p.severity))
        .collect();
    assert_eq!(
        given,
        [
            ("p1", Severity::Critical),
            ("p2", Severity::Medium),
            ("p3", Severity::Low),
        ]
    );
}

#[test]
fn inputs_that_do_not_belong_together_are_refused() {
    let case = one();
    let maps = BTreeMap::from([(REPO.to_string(), case.map())]);
    let run = |original: &EarlierInspection, maps: &BTreeMap<String, DiffMap>| {
        verify(original, &case.delivered, maps, &case.evidence).expect_err("refused")
    };
    let mut monthly = case.original.clone();
    monthly.purpose = LinkPurpose::ChangedCode;
    assert_eq!(run(&monthly, &maps), VerifyRefusal::WrongPurpose);
    let mut other = case.original.clone();
    other.package.0 = "ff".repeat(32);
    assert_eq!(run(&other, &maps), VerifyRefusal::OtherPackage);
    let none = BTreeMap::new();
    assert_eq!(
        run(&case.original, &none),
        VerifyRefusal::NoMap {
            repo: REPO.to_string()
        }
    );
}

#[test]
fn a_problem_with_no_line_is_followed_by_its_file() {
    let case = |found: Option<DeliveredRow>| {
        let mut case = Case::new()
            .row(row("p1", Severity::High, RULE, ("src/a.ts", 0), ""))
            .file("src/a.ts", FileRead::InFull, "clean(x)")
            .answer("p1", 0, Verdict::CannotTell, "clean(x)");
        case.evidence.found.extend(found);
        case.only()
    };
    assert_eq!(why(&case(None)), Why::CannotTell);
    let again = row("n1", Severity::High, RULE, ("src/a.ts", 0), "");
    assert_eq!(case(Some(again)).status, FixStatus::StillOpen);
}
