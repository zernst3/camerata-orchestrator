use super::*;
use crate::fix_record_agreement::RecordClaim;
use crate::reinspection::after_fixes::evidence::{FileRead, Verdict};
use crate::reinspection::after_fixes::fixture::{row, Case};
use crate::reinspection::after_fixes::AfterFixes;
use crate::reinspection::delivered::Severity;

const RULE: &str = "ACME-SQL-1";
const SQL: &str = "db.query(`SELECT ${term}`)";

/// A fixed critical problem (`p1`), a high one nobody checked (`p2`) and an open low one (`p3`).
fn case() -> Case {
    Case::new()
        .row(row("p1", Severity::Critical, RULE, ("src/a.ts", 10), SQL))
        .row(row(
            "p2",
            Severity::High,
            RULE,
            ("src/b.ts", 5),
            "db.run(raw)",
        ))
        .row(row("p3", Severity::Low, RULE, ("src/c.ts", 7), "x"))
        .edited("src/a.ts", (10, 1, 10, 1))
        .file("src/a.ts", FileRead::InFull, "db.query(QUERY)")
        .answer("p1", 0, Verdict::NoLongerPresent, "db.query(QUERY)")
        .found(row("n3", Severity::Low, RULE, ("src/c.ts", 7), "x"))
}

fn event(id: &str, action: Action, reason: &str) -> ReviewEvent {
    ReviewEvent {
        row: RowId(id.to_string()),
        action,
        reason: reason.to_string(),
        by: "The owner".to_string(),
        at: "2026-12-21T08:00:00Z".to_string(),
    }
}

/// Adds events the way the store does: only what [`check`] lets through.
struct Review {
    verification: Verification,
    events: Vec<ReviewEvent>,
}

impl Review {
    fn of(case: &Case) -> Self {
        Self {
            verification: case.verify(),
            events: Vec::new(),
        }
    }

    fn now(&self) -> Reviewed {
        Reviewed::of(&self.verification, &self.events)
    }

    fn problem(&self, id: &str) -> ReviewedProblem {
        let now = self.now();
        now.problems
            .into_iter()
            .find(|p| p.found.row.0 == id)
            .expect("the problem")
    }

    fn add(&mut self, event: ReviewEvent) -> Result<(), ReviewRefusal> {
        check(&self.verification, &self.events, &event)?;
        self.events.push(event);
        Ok(())
    }

    fn confirm(&mut self, id: &str) -> Result<(), ReviewRefusal> {
        let mark = self.problem(id).mark;
        self.add(event(id, Action::Confirm { mark }, ""))
    }

    fn correct(&mut self, id: &str, status: FixStatus) -> Result<(), ReviewRefusal> {
        let mark = self.problem(id).mark;
        self.add(event(
            id,
            Action::Correct { status, mark },
            "I read the code.",
        ))
    }

    fn waiting(&self) -> Vec<String> {
        let now = self.now();
        now.waiting()
            .iter()
            .map(|p| p.found.row.0.clone())
            .collect()
    }
}

#[test]
fn every_critical_and_high_status_waits_until_it_is_confirmed() {
    let mut review = Review::of(&case());
    assert_eq!(review.waiting(), ["p1", "p2"]);
    review.confirm("p1").expect("confirmed");
    assert_eq!(review.waiting(), ["p2"]);
    review
        .confirm("p2")
        .expect("a status that is not confirmed by evidence can be accepted");
    assert!(review.waiting().is_empty());
    let who = review.problem("p1").confirmed.expect("confirmed");
    assert_eq!(
        (who.by.as_str(), who.at.as_str()),
        ("The owner", "2026-12-21T08:00:00Z")
    );

    review
        .add(event("p1", Action::Revoke, ""))
        .expect("revoked");
    assert_eq!(review.waiting(), ["p1"]);
    assert_eq!(
        review.add(event("p1", Action::Revoke, "")),
        Err(ReviewRefusal::NotConfirmed)
    );
    // Nothing was taken out of the list of events.
    assert_eq!(review.events.len(), 3);
}

#[test]
fn a_confirmation_ends_when_the_status_or_its_evidence_changes() {
    let mut review = Review::of(&case());
    review.confirm("p1").expect("confirmed");
    review.confirm("p2").expect("confirmed");
    // Another run of the same case, where the file of p1 was read in part only.
    let mut other = case();
    other.evidence.files[0].read = FileRead::InPart;
    review.verification = other.verify();
    assert_eq!(review.waiting(), ["p1"]);

    review.correct("p2", FixStatus::StillOpen).expect("worse");
    assert_eq!(review.waiting(), ["p1", "p2"]);
}

#[test]
fn a_confirmation_ends_when_only_its_evidence_changes() {
    let mut review = Review::of(&case());
    review.confirm("p1").expect("confirmed");
    // The direct check ran again. It quotes other code, and p1 is still fixed.
    let mut other = case();
    other.evidence.answers[0].quote = "db.query(".to_string();
    review.verification = other.verify();
    assert_eq!(review.problem("p1").status, FixStatus::Fixed);
    assert_eq!(review.waiting(), ["p1", "p2"]);
}

#[test]
fn a_correction_the_evidence_no_longer_carries_ends() {
    let contradicted = || case().found(row("n1", Severity::Critical, RULE, ("src/a.ts", 11), "y"));
    let mut review = Review::of(&contradicted());
    review.correct("p1", FixStatus::Fixed).expect("settled");
    assert_eq!(review.problem("p1").status, FixStatus::Fixed);
    // Found again, and this time nobody read the file in full.
    let mut other = contradicted();
    other.evidence.files[0].read = FileRead::InPart;
    review.verification = other.verify();
    assert_eq!(review.problem("p1").status, FixStatus::NotConfirmed);
    assert!(!review.problem("p1").corrected);
    // The refusal names the gap, and not the contradiction the owner could settle.
    assert_eq!(
        review.correct("p1", FixStatus::Fixed),
        Err(ReviewRefusal::NotProven(
            "Only a part of the file was read at the final commit.".to_string()
        ))
    );
}

#[test]
fn a_problem_found_in_its_old_file_did_not_move() {
    let mut review = Review::of(&case());
    let refused = review.correct("p3", FixStatus::Moved);
    assert_eq!(refused, Err(ReviewRefusal::NotMoved));
    // Nothing was found for p1, so the owner may know better.
    review.correct("p1", FixStatus::Moved).expect("moved");
    // A later look finds it where it was: the old correction no longer holds.
    let mut other = case().found(row("n1", Severity::High, RULE, ("src/a.ts", 10), "y"));
    other.evidence.answers.clear();
    review.verification = other.verify();
    assert_eq!(review.problem("p1").status, FixStatus::StillOpen);
}

#[test]
fn a_confirmation_of_what_is_no_longer_shown_is_refused() {
    let mut review = Review::of(&case());
    let old = review.problem("p1").mark;
    review.correct("p1", FixStatus::StillOpen).expect("worse");
    let late = event("p1", Action::Confirm { mark: old }, "");
    assert_eq!(review.add(late), Err(ReviewRefusal::StatusChanged));
}

#[test]
fn a_correction_needs_a_reason_and_may_not_invent_a_fix() {
    let mut review = Review::of(&case());
    let mark = review.problem("p1").mark;
    let to = |status| Action::Correct {
        status,
        mark: mark.clone(),
    };
    assert_eq!(
        review.add(event("p1", to(FixStatus::StillOpen), " ")),
        Err(ReviewRefusal::NoReason)
    );
    assert_eq!(
        review.correct("p1", FixStatus::Fixed),
        Err(ReviewRefusal::SameStatus)
    );
    // Nobody read or checked p2, and p3 was found again.
    assert_eq!(
        review.correct("p2", FixStatus::Fixed),
        Err(ReviewRefusal::NotProven(
            "The file was not read at the final commit.".to_string()
        ))
    );
    assert_eq!(
        review.correct("p3", FixStatus::Fixed),
        Err(ReviewRefusal::NotProven(
            "The problem was found at the final commit.".to_string()
        ))
    );
    // Back to what the evidence says.
    review.correct("p1", FixStatus::StillOpen).expect("worse");
    assert!(review.problem("p1").corrected);
    review.correct("p1", FixStatus::Fixed).expect("proven");
    assert!(!review.problem("p1").corrected);
}

#[test]
fn a_contradiction_the_owner_settles_as_fixed_leaves_the_report_as_a_new_problem() {
    let mut review =
        Review::of(&case().found(row("n1", Severity::Critical, RULE, ("src/a.ts", 11), "y")));
    assert_eq!(review.problem("p1").status, FixStatus::NotConfirmed);
    assert!(review.now().new_problems().is_empty());
    review
        .correct("p1", FixStatus::Fixed)
        .expect("read and answered");
    let now = review.now();
    let new: Vec<&str> = now
        .new_problems()
        .iter()
        .map(|n| n.row.0.as_str())
        .collect();
    assert_eq!(new, ["n1"]);
}

#[test]
fn a_status_the_fix_record_disagrees_with_is_confirmed_with_a_reason_only() {
    let mut review = Review::of(
        &case()
            .recorded("p1", RecordClaim::NotInMergedCode)
            .recorded("p2", RecordClaim::NotInMergedCode),
    );
    assert_eq!(review.confirm("p1"), Err(ReviewRefusal::Disagrees));
    review.confirm("p2").expect("no disagreement");
    let mark = review.problem("p1").mark;
    review
        .add(event(
            "p1",
            Action::Confirm { mark },
            "Fixed by another change.",
        ))
        .expect("settled");
    assert!(review.waiting().is_empty());
}

#[test]
fn a_name_and_a_listed_problem_are_needed() {
    let mut review = Review::of(&case());
    let mark = review.problem("p1").mark;
    let mut nameless = event("p1", Action::Confirm { mark }, "");
    nameless.by = " ".to_string();
    assert_eq!(review.add(nameless), Err(ReviewRefusal::NoName));
    assert_eq!(
        review.add(event("p9", Action::Revoke, "")),
        Err(ReviewRefusal::UnknownProblem)
    );
}

#[test]
fn what_is_saved_reads_back_and_gives_the_same_review() {
    let mut review = Review::of(&case().recorded("p1", RecordClaim::FixedAndMerged));
    review.confirm("p1").expect("confirmed");
    review.correct("p2", FixStatus::StillOpen).expect("worse");
    let kept = AfterFixes {
        verification: review.verification.clone(),
        events: review.events.clone(),
    };
    let saved = serde_json::to_string(&kept).expect("saves");
    let read: AfterFixes = serde_json::from_str(&saved).expect("reads back");
    assert_eq!(read, kept);
    assert_eq!(read.reviewed(), review.now());
}

/// `p3`, medium here, whose file was rewritten and has the old code at line 40.
fn with_a_copy() -> Case {
    let text = format!("{}const x = send(raw);\n", "\n".repeat(39));
    let mut case = Case::new()
        .row(row(
            "p3",
            Severity::Medium,
            RULE,
            ("src/c.ts", 7),
            "send(raw);",
        ))
        .edited("src/c.ts", (7, 1, 7, 1))
        .file("src/c.ts", FileRead::InFull, &format!("send(clean);{text}"))
        .answer("p3", 0, Verdict::NoLongerPresent, "send(clean);");
    case.delivered.rows[0].severity = Severity::Medium;
    case
}

fn new_report(case: Case, severity: Severity) -> Case {
    case.added_file("src/n.ts")
        .file("src/n.ts", FileRead::InFull, "push(other)")
        .found(row("n1", severity, RULE, ("src/n.ts", 1), "push(other)"))
}

/// The reviewer's example: the copy the owner read is gone, and a new critical problem of the same
/// rule came instead.
#[test]
fn fixed_by_the_owner_ends_when_another_doubt_comes() {
    let mut review = Review::of(&with_a_copy());
    assert!(review.waiting().is_empty(), "a medium one waits for nobody");
    review.correct("p3", FixStatus::Fixed).expect("settled");
    assert_eq!(review.problem("p3").status, FixStatus::Fixed);
    assert!(review.waiting().is_empty());

    // The same evidence again: the decision holds.
    review.verification = with_a_copy().verify();
    assert_eq!(review.problem("p3").status, FixStatus::Fixed);

    let mut other = new_report(with_a_copy(), Severity::Critical);
    other.evidence.files[0].text = Some("send(clean);".to_string());
    review.verification = other.verify();
    let lapsed = review.problem("p3");
    assert_eq!(lapsed.status, FixStatus::NotConfirmed);
    assert!(!lapsed.corrected && lapsed.lapsed);
    // The owner is asked, whatever the severity, and may decide again.
    assert_eq!(review.waiting(), ["p3"]);
    review.correct("p3", FixStatus::Fixed).expect("settled");
    assert_eq!(review.problem("p3").status, FixStatus::Fixed);
    assert!(review.waiting().is_empty());
}

#[test]
fn a_confirmed_correction_ends_when_a_second_doubt_joins_the_first() {
    let critical = |mut case: Case| {
        case.delivered.rows[0].severity = Severity::Critical;
        case
    };
    let mut review = Review::of(&critical(with_a_copy()));
    review.correct("p3", FixStatus::Fixed).expect("settled");
    review.confirm("p3").expect("confirmed");
    assert!(review.waiting().is_empty());
    // The first doubt is as it was.
    review.verification = critical(new_report(with_a_copy(), Severity::High)).verify();
    assert_eq!(review.problem("p3").status, FixStatus::NotConfirmed);
    assert_eq!(review.waiting(), ["p3"]);
}

/// The other way round: the owner's "Still open" doesn't turn into "Fixed" unseen either.
#[test]
fn a_worse_status_the_owner_set_does_not_disappear_unseen() {
    let fixed = |quote: &str| {
        let mut case = with_a_copy();
        case.evidence.files[0].text = Some("send(clean); // checked".to_string());
        case.evidence.answers[0].quote = quote.to_string();
        case
    };
    let mut review = Review::of(&fixed("send(clean);"));
    assert_eq!(review.problem("p3").status, FixStatus::Fixed);
    review.correct("p3", FixStatus::StillOpen).expect("worse");
    review.verification = fixed("send(clean); // checked").verify();
    assert_eq!(review.problem("p3").status, FixStatus::Fixed);
    assert_eq!(review.waiting(), ["p3"]);
    review.confirm("p3").expect("confirmed");
    assert!(review.waiting().is_empty());
    review
        .add(event("p3", Action::Revoke, ""))
        .expect("revoked");
    assert_eq!(review.waiting(), ["p3"]);
}

#[test]
fn a_correction_of_what_is_no_longer_shown_is_refused() {
    let mut review = Review::of(&case());
    let mark = review.problem("p1").mark;
    review.correct("p1", FixStatus::StillOpen).expect("worse");
    let status = FixStatus::NotConfirmed;
    let late = event("p1", Action::Correct { status, mark }, "I read the code.");
    assert_eq!(review.add(late), Err(ReviewRefusal::StatusChanged));
}
