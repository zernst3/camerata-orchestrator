//! The owner's last answer counts, and only for exactly the evidence it was given for (fourth
//! review of 2026-12-27).

use super::*;
use crate::fix_record_agreement::RecordClaim;
use crate::reinspection::after_fixes::evidence::{CheckedBy, DirectAnswer, FileRead, Verdict};
use crate::reinspection::after_fixes::facts::Facts;
use crate::reinspection::after_fixes::fixture::{commit, row, Case, FROM};
use crate::reinspection::delivered::{Producer, Severity};

const RULE: &str = "ACME-SQL-1";
const SQL: &str = "db.query(`SELECT ${term}`)";
const NEW: &str = "db.query(QUERY, [term])";

/// A problem at `src/a.ts:10` whose line was rewritten. The direct check says "gone".
fn rewritten(severity: Severity) -> Case {
    Case::new()
        .row(row("p1", severity, RULE, ("src/a.ts", 10), SQL))
        .edited("src/a.ts", (10, 1, 10, 1))
        .file("src/a.ts", FileRead::InFull, NEW)
        .answer("p1", 0, Verdict::NoLongerPresent, NEW)
        .added_file("src/n.ts")
        .file("src/n.ts", FileRead::InFull, "db.query(other)")
}

/// [`rewritten`] with the new problems `new` of the same rule: severity, file and line.
fn beside(severity: Severity, new: &[(Severity, &str, usize)]) -> Case {
    let mut case = rewritten(severity);
    for (i, (severity, path, line)) in new.iter().enumerate() {
        let id = format!("n{i}-{}", severity.word());
        case = case.found(row(&id, *severity, RULE, (path, *line), "db.query(other)"));
    }
    case
}

fn answer(shown: &Reviewed, action: impl Fn(StatusMark) -> Action) -> ReviewEvent {
    ReviewEvent {
        row: RowId("p1".to_string()),
        action: action(shown.problems[0].mark.clone()),
        reason: "I read the code.".to_string(),
        by: "The owner".to_string(),
        at: "2026-12-21T08:00:00Z".to_string(),
    }
}

/// Add the owner's answer to what `case` shows, as the store does.
fn add(
    case: &Case,
    events: &mut Vec<ReviewEvent>,
    action: impl Fn(StatusMark) -> Action,
) -> Result<(), ReviewRefusal> {
    let seen = case.verify();
    let event = answer(&Reviewed::of(&seen, events), action);
    check(&seen, events, &event)?;
    events.push(event);
    Ok(())
}

fn to(status: FixStatus) -> impl Fn(StatusMark) -> Action {
    move |mark| Action::Correct { status, mark }
}

fn confirm(mark: StatusMark) -> Action {
    Action::Confirm { mark }
}

/// The owner set the problem of `case` to "Fixed" and confirmed it.
fn settled(case: &Case) -> Vec<ReviewEvent> {
    let mut events = Vec::new();
    add(case, &mut events, to(FixStatus::Fixed)).expect("set");
    add(case, &mut events, confirm).expect("confirmed");
    let now = Reviewed::of(&case.verify(), &events);
    assert!(now.waiting().is_empty());
    assert!(Facts::of(&now).all_major_fixed());
    events
}

/// `case` shows other evidence than the one `events` were given for.
fn assert_asks_again(case: &Case, events: &[ReviewEvent]) {
    let now = Reviewed::of(&case.verify(), events);
    assert_ne!(now.problems[0].status, FixStatus::Fixed);
    assert_eq!(now.waiting().len(), 1);
}

// ── 1. A second new problem at the same place ────────────────────────────

#[test]
fn a_second_new_problem_at_the_same_place_asks_the_owner_again() {
    use Severity::{Critical, Medium};
    for (path, line) in [("src/n.ts", 1), ("", 0), ("src/n.ts", 0)] {
        for severity in [Critical, Medium] {
            let one = beside(severity, &[(Medium, path, line)]);
            let events = settled(&one);
            let beside_it = beside(severity, &[(Medium, path, line), (Critical, path, line)]);
            let instead = beside(severity, &[(Critical, path, line)]);
            for other in [&beside_it, &instead] {
                assert_asks_again(other, &events);
            }
            // The owner sees both, although their place is one reason.
            let place = &beside_it.only().places[0];
            let seen: Vec<Severity> = place.new_of_rule.iter().map(|n| n.severity).collect();
            assert_eq!(seen, [Medium, Critical]);
            assert_eq!(beside_it.only().reasons().len(), 1);
        }
    }
}

#[test]
fn only_new_problems_that_are_a_doubt_are_kept_with_the_place() {
    let other_rule = rewritten(Severity::High).found(row(
        "n1",
        Severity::High,
        "ACME-Z-1",
        ("src/n.ts", 1),
        "x",
    ));
    assert!(other_rule.only().places[0].new_of_rule.is_empty());
    let unchanged_file = beside(Severity::High, &[(Severity::High, "src/old.ts", 1)]);
    assert!(unchanged_file.only().places[0].new_of_rule.is_empty());
}

#[test]
fn the_order_of_the_evidence_makes_no_difference() {
    let new = [
        (Severity::Medium, "src/n.ts", 1),
        (Severity::High, "src/n.ts", 9),
        (Severity::Medium, "", 0),
    ];
    let case = beside(Severity::Critical, &new);
    let events = settled(&case);
    let mut turned = beside(Severity::Critical, &new);
    turned.evidence.found.reverse();
    let now = Reviewed::of(&turned.verify(), &events);
    assert_eq!(now.problems[0].status, FixStatus::Fixed);
    assert!(now.waiting().is_empty());
}

// ── 2. "Still open" when a doubt comes and goes ──────────────────────────

#[test]
fn still_open_does_not_go_when_a_doubt_comes_and_goes() {
    for severity in [Severity::Critical, Severity::Medium] {
        let one = beside(severity, &[(Severity::Medium, "src/n.ts", 1)]);
        let two = beside(
            severity,
            &[
                (Severity::Medium, "src/n.ts", 1),
                (Severity::Medium, "src/n.ts", 9),
            ],
        );
        let mut events = settled(&one);
        add(&two, &mut events, to(FixStatus::StillOpen)).expect("worse");
        assert_asks_again(&one, &events);
        // The same when the owner's last answer was to agree that it is not confirmed.
        let mut events = settled(&one);
        add(&two, &mut events, confirm).expect("confirmed");
        assert_asks_again(&one, &events);
        // Without an answer in between, the settled evidence is back and so is the decision.
        let events = settled(&one);
        assert_asks_again(&two, &events);
        let back = Reviewed::of(&one.verify(), &events);
        assert_eq!(back.problems[0].status, FixStatus::Fixed);
        assert!(back.waiting().is_empty());
    }
}

/// Every order of up to five steps: the evidence changes, or the owner answers. The rule: a
/// problem the owner has answered about waits for nobody only when the last answer was given for
/// exactly this evidence, and then it has the status of that answer.
#[test]
fn in_every_order_the_last_answer_counts_and_only_for_its_evidence() {
    struct Walk {
        seen: Vec<Verification>,
        steps: usize,
    }

    /// The evidence and the status of the owner's last answer.
    type Last = Option<(usize, FixStatus)>;

    impl Walk {
        fn go(&mut self, at: usize, events: &mut Vec<ReviewEvent>, last: Last, left: usize) {
            self.steps += 1;
            let now = Reviewed::of(&self.seen[at], events);
            let problem = &now.problems[0];
            let major = problem.found.severity.is_major();
            if let Some((for_evidence, status)) = last {
                let fits = for_evidence == at;
                if fits {
                    assert_eq!(problem.status, status, "{at} {events:#?}");
                }
                // An answer to exactly this is never asked for again.
                let answered = match &events[events.len() - 1].action {
                    Action::Confirm { .. } => true,
                    Action::Correct { .. } => !major,
                    Action::Revoke => false,
                };
                assert!(!(fits && answered && problem.waits()), "{at} {events:#?}");
                if !problem.waits() {
                    assert!(fits, "{at} {events:#?}");
                    let confirmed = events.last().map(|e| &e.action);
                    let is_confirm = matches!(confirmed, Some(Action::Confirm { .. }));
                    assert!(!major || is_confirm, "{at} {events:#?}");
                }
            } else {
                assert_eq!(problem.status, problem.found.status);
                assert_eq!(problem.waits(), major);
            }
            if left == 0 {
                return;
            }
            for other in (0..self.seen.len()).filter(|other| *other != at) {
                self.go(other, events, last, left - 1);
            }
            let mark = || problem.mark.clone();
            let correct = |status| Action::Correct {
                status,
                mark: mark(),
            };
            for action in [
                correct(FixStatus::Fixed),
                correct(FixStatus::StillOpen),
                correct(FixStatus::NotConfirmed),
                Action::Confirm { mark: mark() },
                Action::Revoke,
            ] {
                let status = match &action {
                    Action::Correct { status, .. } => *status,
                    Action::Confirm { .. } | Action::Revoke => problem.status,
                };
                let event = answer(&now, |_| action.clone());
                if check(&self.seen[at], events, &event).is_ok() {
                    events.push(event);
                    self.go(at, events, Some((at, status)), left - 1);
                    events.pop();
                }
            }
        }
    }

    for severity in [Severity::Critical, Severity::Medium] {
        let doubt = (Severity::Medium, "src/n.ts", 1);
        let cases = [
            beside(severity, &[]),
            beside(severity, &[doubt]),
            beside(severity, &[doubt, (Severity::Critical, "src/n.ts", 1)]),
        ];
        let mut walk = Walk {
            seen: cases.iter().map(Case::verify).collect(),
            steps: 0,
        };
        for at in 0..cases.len() {
            walk.go(at, &mut Vec::new(), None, 5);
        }
        assert!(walk.steps > 1_000, "{} steps", walk.steps);
    }
}

// ── 3. Several answers about one place ───────────────────────────────────

/// `case` for a problem that a tool found, with the reviewer's answer changed by `change` and the
/// tool's own answer, in both orders.
fn with_a_tools_answer(change: impl Fn(&mut DirectAnswer)) -> [Case; 2] {
    [false, true].map(|tool_first| {
        let mut case = rewritten(Severity::Medium);
        case.delivered.rows[0].producer = Producer::TokenFree;
        let mut tool = case.evidence.answers[0].clone();
        tool.by = CheckedBy::SameCheckAgain;
        tool.quote = String::new();
        tool.old_code_unchanged = None;
        change(&mut case.evidence.answers[0]);
        case.evidence.answers.insert(usize::from(!tool_first), tool);
        case
    })
}

fn reasons(case: &Case) -> Vec<Why> {
    let problem = case.only();
    let reasons = problem.reasons().into_iter();
    reasons.map(|(_, why)| why.clone()).collect()
}

#[test]
fn the_reviewers_answer_counts_beside_a_tools_in_either_order() {
    type Change = fn(&mut DirectAnswer);
    let rows: [(Change, Option<Why>); 6] = [
        (|_| {}, None),
        (|a| a.old_code_unchanged = None, Some(Why::OldCodeNotKnown)),
        (
            |a| a.old_code_unchanged = Some(true),
            Some(Why::CodeUnchanged),
        ),
        (
            |a| a.quote = "db.safe(term)".to_string(),
            Some(Why::QuoteNotFound),
        ),
        (|a| a.verdict = Verdict::CannotTell, Some(Why::CannotTell)),
        (|a| a.verdict = Verdict::StillPresent, Some(Why::CannotTell)),
    ];
    for (change, reason) in rows {
        for case in with_a_tools_answer(change) {
            assert_eq!(
                reasons(&case),
                reason.clone().into_iter().collect::<Vec<_>>()
            );
            assert_eq!(case.only().places[0].answers.len(), 2, "both are kept");
        }
    }
    // The tool alone: the same code always gives it the same result.
    let [mut alone, _] = with_a_tools_answer(|_| {});
    alone.evidence.answers.remove(0);
    assert_eq!(alone.evidence.answers[0].by, CheckedBy::SameCheckAgain);
    assert_eq!(alone.only().status, FixStatus::Fixed);
}

#[test]
fn a_second_answer_with_code_that_is_not_there_is_a_doubt_in_either_order() {
    for at in [0, 1] {
        let mut case = rewritten(Severity::High);
        let mut invented = case.evidence.answers[0].clone();
        invented.quote = "a.safe(term)".to_string();
        case.evidence.answers.insert(at, invented.clone());
        assert_eq!(reasons(&case), [Why::QuoteNotFound]);
        // One good answer is enough to say that it is still there.
        for answer in &mut case.evidence.answers {
            answer.verdict = Verdict::StillPresent;
        }
        let open = case.only();
        assert_eq!(open.status, FixStatus::StillOpen);
        let shown = open.places[0].answer.as_ref().expect("an answer");
        assert_eq!(shown.quote, NEW);
    }
}

#[test]
fn a_second_answer_that_quotes_the_old_line_is_a_doubt_in_either_order() {
    // The old line is there, one below its place, and the first answer quotes the guard above it.
    let guard = "if (!known(term)) return;";
    for at in [0, 1] {
        let text = format!("{}{guard}\n{SQL}\n", "\n".repeat(9));
        let mut case = Case::new()
            .row(row("p1", Severity::High, RULE, ("src/a.ts", 10), SQL))
            .edited("src/a.ts", (6, 0, 7, 1))
            .file("src/a.ts", FileRead::InFull, &text)
            .answer("p1", 0, Verdict::NoLongerPresent, guard);
        assert_eq!(case.only().status, FixStatus::Fixed);
        let mut second = case.evidence.answers[0].clone();
        second.quote = SQL.to_string();
        case.evidence.answers.insert(at, second);
        assert_eq!(reasons(&case), [Why::CodeUnchanged]);
    }
}

#[test]
fn another_second_answer_asks_the_owner_again() {
    let with = |says: &str| {
        let mut case = beside(Severity::Critical, &[(Severity::Medium, "src/n.ts", 1)]);
        let mut second = case.evidence.answers[0].clone();
        second.says = says.to_string();
        case.evidence.answers.push(second);
        case
    };
    let events = settled(&with("The value is bound."));
    assert_asks_again(&with("The caller checks it."), &events);
    // The same two the other way round are the same evidence.
    let mut turned = with("The value is bound.");
    turned.evidence.answers.reverse();
    let now = Reviewed::of(&turned.verify(), &events);
    assert!(now.waiting().is_empty());
}

// ── What else the mark has to hold ───────────────────────────────────────

/// A removed file has no answer, so nothing but the commit says that the code around a copy is
/// still the code the owner read.
#[test]
fn another_final_commit_asks_the_owner_again() {
    let mut case = Case::new()
        .row(row("p1", Severity::High, RULE, ("src/a.ts", 10), SQL))
        .removed_file("src/a.ts")
        .added_file("src/n.ts")
        .file("src/n.ts", FileRead::InFull, SQL);
    let events = settled(&case);
    case.original.repos[0].to = commit(FROM);
    assert_asks_again(&case, &events);
}

#[test]
fn a_second_line_of_the_fix_record_that_disagrees_is_not_hidden() {
    // Two rows at one place are one problem, and each has its line in the fix record.
    let with = |second: RecordClaim| {
        let mut carried = row("p2", Severity::High, RULE, ("src/a.ts", 10), SQL);
        carried.carried_by = Some(RowId("p1".to_string()));
        rewritten(Severity::Critical)
            .row(carried)
            .answer("p2", 0, Verdict::NoLongerPresent, NEW)
            .recorded("p1", RecordClaim::MergedNotVerified)
            .recorded("p2", second)
    };
    let agreed = with(RecordClaim::MergedNotVerified);
    let mut events = Vec::new();
    add(&agreed, &mut events, confirm).expect("confirmed");
    assert!(Reviewed::of(&agreed.verify(), &events).waiting().is_empty());

    let other = with(RecordClaim::NotInMergedCode);
    let now = Reviewed::of(&other.verify(), &events);
    assert_eq!(now.waiting().len(), 1);
    assert!(now.problems[0].disagreement().is_some());
    // Also for a status the owner set: worse, and then back to fixed.
    let mut events = Vec::new();
    add(&other, &mut events, to(FixStatus::StillOpen)).expect("worse");
    let disagrees =
        |events: &[ReviewEvent]| Reviewed::of(&other.verify(), events).problems[0].disagreement();
    assert_eq!(disagrees(&events), None);
    add(&other, &mut events, to(FixStatus::Fixed)).expect("fixed");
    assert_eq!(
        disagrees(&events).as_deref(),
        Some("The fix record says \"Not requested\" but the re-inspection says \"Fixed\".")
    );
}
