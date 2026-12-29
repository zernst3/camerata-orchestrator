//! What still looked fixed and was not after the first round (second review of 2026-12-27): code
//! that moved in another shape, answers that prove nothing and rules a row also stands for.

use super::*;
use crate::reinspection::after_fixes::facts::Facts;
use crate::reinspection::after_fixes::fixture::{place, row, Case};
use crate::reinspection::after_fixes::review::Reviewed;
use crate::reinspection::delivered::{DeliveredRow, PlaceRole, Producer};

const SQL: &str = "db.query(`SELECT ${term}`)";
const RULE: &str = "ACME-SQL-1";
const NEW: &str = "db.query(QUERY, [term])";

/// A critical problem at `src/a.ts:10` that quotes `code`. Its line was rewritten, `text` is the
/// file now and the direct check says "gone".
fn rewritten(code: &str, text: &str) -> Case {
    Case::new()
        .row(row("p1", Severity::Critical, RULE, ("src/a.ts", 10), code))
        .edited("src/a.ts", (10, 1, 10, 1))
        .file("src/a.ts", FileRead::InFull, text)
        .answer("p1", 0, Verdict::NoLongerPresent, NEW)
}

/// The report `id` of `rule`, which the later inspection made in other words.
fn report(id: &str, severity: Severity, rule: &str, at: (&str, usize)) -> DeliveredRow {
    row(id, severity, rule, at, "db.query(other)")
}

/// `text` at line `line` of a file whose line 10 is [`NEW`].
fn at_line(line: usize, text: &str) -> String {
    let mut lines = vec![String::new(); line.max(10)];
    lines[9] = NEW.to_string();
    lines[line - 1] = text.to_string();
    lines.join("\n")
}

fn why(problem: &ProblemStatus) -> Why {
    assert_eq!(problem.status, FixStatus::NotConfirmed, "{problem:?}");
    let reasons = problem.reasons();
    assert_eq!(reasons.len(), 1, "{reasons:?}");
    reasons[0].1.clone()
}

/// Every reason, with the line of its original place.
fn all_reasons(problem: &ProblemStatus) -> Vec<(usize, Why)> {
    let reasons = problem.reasons();
    let with_line = |(at, why): (&At, &Why)| (at.line, why.clone());
    reasons.into_iter().map(with_line).collect()
}

fn same_code_in(path: &str, line: usize) -> Why {
    Why::SameCodeIn {
        path: path.to_string(),
        line,
    }
}

fn one_line_in(path: &str, line: usize) -> Why {
    Why::OneLineIn {
        path: path.to_string(),
        line,
    }
}

fn same_rule_in(path: &str, line: usize) -> Why {
    Why::SameRuleIn {
        path: path.to_string(),
        line,
    }
}

/// The owner may call it fixed, with a reason.
fn owner_may_settle(problem: &ProblemStatus) -> bool {
    problem.places.iter().all(PlaceStatus::supports_fixed)
}

fn all_major_fixed(case: &Case) -> bool {
    Facts::of(&Reviewed::of(&case.verify(), &[])).all_major_fixed()
}

// ── 1. The direct check still finds it ───────────────────────────────────

/// `package-lock.json` was replaced by `yarn.lock`, and the check of `left-pad` says `verdict`.
fn lock_file_replaced(by: CheckedBy, verdict: Verdict) -> Case {
    let mut case = Case::new()
        .row(row(
            "p1",
            Severity::High,
            "DEP-AUDIT",
            ("package-lock.json", 0),
            "left-pad@1.0.0",
        ))
        .removed_file("package-lock.json")
        .added_file("yarn.lock")
        .file_without_text("yarn.lock", FileRead::NotCode)
        .answer("p1", 0, verdict, "");
    case.delivered.rows[0].producer = Producer::TokenFree;
    case.evidence.answers[0].by = by;
    case
}

#[test]
fn a_removed_file_is_not_fixed_when_the_direct_check_still_finds_the_problem() {
    for by in [CheckedBy::SameCheckAgain, CheckedBy::Question] {
        let case = lock_file_replaced(by, Verdict::StillPresent);
        let problem = case.only();
        assert_eq!(why(&problem), Why::FileRemovedStillPresent, "{by:?}");
        assert!(!owner_may_settle(&problem), "the check has to run again");
        assert!(!all_major_fixed(&case));
        let answer = problem.places[0].answer.as_ref().expect("the answer");
        assert_eq!(answer.verdict, Verdict::StillPresent, "shown as given");
        // One of two answers is enough: it speaks against a fix.
        let mut two = case.answer("p1", 0, Verdict::NoLongerPresent, "");
        two.evidence.answers.swap(0, 1);
        assert_eq!(why(&two.only()), Why::FileRemovedStillPresent);
        // A run answers "cannot tell" for every removed file, so that says nothing.
        for says_nothing in [Verdict::CannotTell, Verdict::NoLongerPresent] {
            let case = lock_file_replaced(by, says_nothing);
            assert_eq!(case.only().status, FixStatus::Fixed);
        }
    }
    let mut older = lock_file_replaced(CheckedBy::SameCheckAgain, Verdict::StillPresent);
    older.evidence.answers[0].commit = older.original.repos[0].from.clone();
    assert_eq!(older.only().status, FixStatus::Fixed, "another commit");
}

#[test]
fn what_is_still_there_after_its_file_was_removed_has_moved_when_it_was_reported() {
    let case = lock_file_replaced(CheckedBy::SameCheckAgain, Verdict::StillPresent).found(row(
        "n1",
        Severity::High,
        "DEP-AUDIT",
        ("yarn.lock", 0),
        "left-pad@1.0.0",
    ));
    assert_eq!(case.only().status, FixStatus::Moved);
    assert!(case.verify().new_problems.is_empty());
}

// ── 2. Another problem's report on the same line ─────────────────────────

#[test]
fn a_report_of_another_rule_does_not_hide_code_that_moved() {
    // Two rules quote the same code. The block moved to line 90, and only one was reported.
    let case = Case::new()
        .row(row("p1", Severity::Critical, RULE, ("src/a.ts", 10), SQL))
        .row(row("p2", Severity::High, "ACME-Z-1", ("src/a.ts", 11), SQL))
        .edited("src/a.ts", (10, 2, 10, 1))
        .file("src/a.ts", FileRead::InFull, &at_line(90, SQL))
        .answer("p1", 0, Verdict::NoLongerPresent, NEW)
        .answer("p2", 0, Verdict::NoLongerPresent, NEW)
        .found(row("n1", Severity::High, "ACME-Z-1", ("src/a.ts", 90), SQL));
    let problems = case.verify().problems;
    assert_eq!(why(&problems[0]), same_code_in("src/a.ts", 90));
    assert_eq!(why(&problems[1]), Why::Contradicted);
}

#[test]
fn a_report_of_the_same_rule_that_is_another_problem_is_no_code_that_moved() {
    // The other problem has the same rule and the same code, and is still where it was.
    let case = rewritten(SQL, &at_line(10, NEW))
        .row(row("p2", Severity::High, RULE, ("src/b.ts", 5), SQL))
        .edited("src/b.ts", (4, 3, 4, 3))
        .file("src/b.ts", FileRead::InFull, &format!("\n\n\n\n\n{SQL}\n"))
        .found(row("n1", Severity::High, RULE, ("src/b.ts", 6), SQL));
    let statuses: Vec<FixStatus> = case.verify().problems.iter().map(|p| p.status).collect();
    assert_eq!(statuses, [FixStatus::Fixed, FixStatus::StillOpen]);
}

// ── 3. An answer that quotes the old line ────────────────────────────────

#[test]
fn an_answer_that_quotes_the_old_line_shows_no_fix() {
    // The only change is a new line two above the faulty one, which is at line 11 now.
    let guard = "if (!known(term)) return;";
    let quoting = |quote: &str| {
        Case::new()
            .row(row("p1", Severity::Critical, RULE, ("src/a.ts", 10), SQL))
            .edited("src/a.ts", (7, 0, 8, 1))
            .file(
                "src/a.ts",
                FileRead::InFull,
                &format!("{}{guard}\n\n\n{SQL}\n", "\n".repeat(7)),
            )
            .answer("p1", 0, Verdict::NoLongerPresent, quote)
    };
    for old in [
        SQL.to_string(),
        format!("  {SQL}"),
        "SELECT ${term}".to_string(),
        format!("{guard}\n\n\n{SQL}"),
    ] {
        let case = quoting(&old);
        let problem = case.only();
        assert_eq!(why(&problem), Why::CodeUnchanged, "{old:?}");
        assert!(owner_may_settle(&problem));
        assert!(!all_major_fixed(&case));
    }
    assert_eq!(quoting(guard).only().status, FixStatus::Fixed);
}

// ── 4. A new report of the same rule ─────────────────────────────────────

#[test]
fn a_new_report_of_the_same_rule_in_changed_code_is_a_doubt_for_every_place() {
    let moved = |severity: Severity, rule: &str, path: &str| {
        rewritten(SQL, &at_line(10, NEW))
            .added_file("src/n.ts")
            .file("src/n.ts", FileRead::InFull, "db.query(`SELECT ${word}`)")
            .found(report("n1", severity, rule, (path, 1)))
    };
    for severity in [Severity::Critical, Severity::Medium] {
        let case = moved(severity, RULE, "src/n.ts");
        let problem = case.only();
        assert_eq!(why(&problem), same_rule_in("src/n.ts", 1));
        assert!(owner_may_settle(&problem));
        assert!(!all_major_fixed(&case));
        assert_eq!(case.verify().new_problems.len(), 1);
    }
    for (rule, path) in [("ACME-Z-1", "src/n.ts"), (RULE, "src/old.ts")] {
        let other = moved(Severity::Critical, rule, path);
        assert_eq!(other.only().status, FixStatus::Fixed, "{rule} in {path}");
    }
}

#[test]
fn a_report_that_matches_a_problem_of_the_original_report_is_not_a_new_one() {
    let mut matched = report("n1", Severity::High, RULE, ("src/b.ts", 5));
    // Another source found the same line, which is a second place of the same report.
    let mut second = place(RULE, "src/b.ts", 6, "");
    second.role = PlaceRole::Collapsed;
    matched.places.push(second);
    let case = rewritten(SQL, &at_line(10, NEW))
        .row(row(
            "p2",
            Severity::High,
            RULE,
            ("src/b.ts", 5),
            "db.run(raw)",
        ))
        .edited("src/b.ts", (5, 1, 5, 1))
        .file("src/b.ts", FileRead::InFull, "db.run(raw2)")
        .found(matched);
    let seen = case.verify();
    let statuses: Vec<FixStatus> = seen.problems.iter().map(|p| p.status).collect();
    assert_eq!(statuses, [FixStatus::Fixed, FixStatus::StillOpen]);
    assert!(seen.new_problems.is_empty());
}

// ── 5. Short code ────────────────────────────────────────────────────────

#[test]
fn short_code_that_moved_down_in_its_own_file_is_not_fixed() {
    let moved = rewritten("eval(x)", &at_line(40, "eval(x)")).only();
    assert_eq!(why(&moved), same_code_in("src/a.ts", 40));
    assert!(owner_may_settle(&moved));
    // In another file so little code says nothing.
    let elsewhere = rewritten("eval(x)", &at_line(10, NEW))
        .added_file("src/n.ts")
        .file("src/n.ts", FileRead::InFull, "eval(x)");
    assert_eq!(elsewhere.only().status, FixStatus::Fixed);
    // Neither does a file elsewhere that nobody could search.
    let unread = rewritten("eval(x)", &at_line(10, NEW)).added_file("src/n.ts");
    assert_eq!(unread.only().status, FixStatus::Fixed);
}

// ── 6. The other rules of a row ──────────────────────────────────────────

#[test]
fn every_rule_a_row_stands_for_must_have_run() {
    let with_second_rule = || {
        let mut case = rewritten(SQL, &at_line(10, NEW));
        case.delivered.rows[0].also_rules = vec!["ACME-INJ-2".to_string()];
        case
    };
    assert_eq!(with_second_rule().only().status, FixStatus::Fixed);
    let rule = "ACME-INJ-2".to_string();
    let mut off = with_second_rule();
    off.evidence.rules.changed = Some(vec![rule.clone()]);
    assert_eq!(why(&off.only()), Why::RuleChanged { rule: rule.clone() });
    let mut failed = row("x1", Severity::Info, &rule, ("", 0), "");
    failed.kind = "not_assessed".to_string();
    assert_eq!(
        why(&with_second_rule().found(failed).only()),
        Why::RuleNotCompleted { rule }
    );
}

// ── What the search finds ────────────────────────────────────────────────

const THREE: &str = "const term = req.query.term;\ndb.query(`SELECT ${term}`);\nreturn send(rows);";

#[test]
fn one_line_of_three_that_moved_is_not_fixed() {
    let around = |middle: &str, below: &str| {
        let text = THREE.replace("db.query(`SELECT ${term}`);", middle);
        rewritten(
            THREE,
            &format!("{}{text}\n{}{below}", "\n".repeat(9), "\n".repeat(40)),
        )
    };
    // The lines around it are where they were, and that is no move.
    assert_eq!(around(NEW, "").only().status, FixStatus::Fixed);
    let moved = around(NEW, "  db.query(`SELECT ${term}`);\n").only();
    assert_eq!(why(&moved), one_line_in("src/a.ts", 53));
    assert!(owner_may_settle(&moved));
    // In another file, and too short to say anything.
    let other = around(NEW, "").added_file("src/n.ts").file(
        "src/n.ts",
        FileRead::InFull,
        "db.query(`SELECT ${term}`);",
    );
    assert_eq!(why(&other.only()), one_line_in("src/n.ts", 1));
    // A bracket is in every file.
    let bracket = rewritten("if (raw) {\n  run(raw);\n}", &at_line(40, "}"));
    assert_eq!(bracket.only().status, FixStatus::Fixed);
    // Its file is gone: one line can be a common one, so the owner may settle it.
    let removed = Case::new()
        .row(row("p1", Severity::High, RULE, ("src/a.ts", 10), THREE))
        .removed_file("src/a.ts")
        .added_file("src/n.ts")
        .file("src/n.ts", FileRead::InFull, "x\nreturn send(rows);")
        .only();
    assert_eq!(why(&removed), one_line_in("src/n.ts", 2));
    assert!(owner_may_settle(&removed));
}

#[test]
fn a_line_a_formatter_broke_in_several_is_still_the_same_code() {
    let moved = rewritten(
        "db.query(`SELECT ${term}`, options)",
        &at_line(40, "db.query(\n    `SELECT ${term}`,\n    options,\n  )"),
    );
    assert_eq!(why(&moved.only()), same_code_in("src/a.ts", 40));
}

#[test]
fn a_masked_secret_is_found_in_a_file_that_has_it_in_full() {
    let line = format!(
        "const stripe = new Stripe(\"{}\");",
        camerata_secrets::fixtures::stripe_docs_test_key()
    );
    let quoted = crate::onboard::redact::redact_visible_for_client(&line).into_owned();
    assert_ne!(quoted, line, "the report masks it");
    let moved = rewritten(&quoted, &at_line(40, &line)).only();
    assert_eq!(why(&moved), same_code_in("src/a.ts", 40));
}

// ── Every doubt, not only the first ──────────────────────────────────────

#[test]
fn every_copy_and_every_new_report_of_the_rule_is_a_reason() {
    // A harmless copy and a new critical problem of the same rule: the owner must see both.
    let mut text = at_line(40, SQL);
    text.push_str(&format!("\n{SQL} || {SQL}\n\n"));
    let case = rewritten(SQL, &text)
        .added_file("src/m.ts")
        .file("src/m.ts", FileRead::InFull, "db.query(other)")
        .added_file("src/n.ts")
        .file(
            "src/n.ts",
            FileRead::InFull,
            &format!("db.query(other)\n{SQL}"),
        )
        .found(report("n1", Severity::Critical, RULE, ("src/n.ts", 1)))
        .found(report("n2", Severity::Medium, RULE, ("src/m.ts", 1)))
        .found(report("n3", Severity::Medium, RULE, ("src/m.ts", 9)));
    let problem = case.only();
    assert_eq!(
        all_reasons(&problem),
        [
            (10, same_code_in("src/a.ts", 40)),
            (10, same_code_in("src/a.ts", 41)),
            (10, same_code_in("src/n.ts", 2)),
            (10, same_rule_in("src/n.ts", 1)),
            (10, same_rule_in("src/m.ts", 1)),
            (10, same_rule_in("src/m.ts", 9)),
        ]
    );
    assert!(owner_may_settle(&problem));
}

#[test]
fn a_doubt_at_each_of_two_places_is_two_reasons() {
    let mut case = rewritten(SQL, &at_line(40, SQL))
        .edited("src/b.ts", (5, 1, 5, 1))
        .file("src/b.ts", FileRead::InFull, &format!("{NEW}\n\n{SQL}"))
        .answer("p1", 1, Verdict::NoLongerPresent, NEW);
    let mut second = place(RULE, "src/b.ts", 5, SQL);
    second.role = PlaceRole::Collapsed;
    case.delivered.rows[0].places.push(second);
    let reasons = all_reasons(&case.only());
    for at in [10, 5] {
        for copy in [same_code_in("src/a.ts", 40), same_code_in("src/b.ts", 3)] {
            assert!(reasons.contains(&(at, copy.clone())), "{at} {copy:?}");
        }
    }
    assert_eq!(reasons.len(), 4, "{reasons:?}");
}

#[test]
fn every_line_that_moved_is_a_reason_and_a_whole_copy_is_one() {
    let gone = |below: &str| {
        let text = format!("{}{NEW}\n{}{below}", "\n".repeat(9), "\n".repeat(40));
        rewritten(THREE, &text).only()
    };
    let apart = gone("return send(rows);\n\ndb.query(`SELECT ${term}`);\n");
    let reasons = all_reasons(&apart);
    assert_eq!(reasons.len(), 2, "{reasons:?}");
    assert!(reasons.contains(&(10, one_line_in("src/a.ts", 51))));
    assert!(reasons.contains(&(10, one_line_in("src/a.ts", 53))));
    // The lines of a whole copy are not named again.
    assert_eq!(why(&gone(THREE)), same_code_in("src/a.ts", 51));
}

#[test]
fn a_gap_in_the_evidence_hides_no_doubt() {
    // Read in part only, another rule library and the code further down.
    let mut case = rewritten(SQL, &at_line(40, SQL));
    case.evidence.files[0].read = FileRead::InPart;
    case.evidence.rules.changed = Some(vec![RULE.to_string()]);
    let problem = case.only();
    let rule = RULE.to_string();
    assert_eq!(
        all_reasons(&problem),
        [
            (10, Why::RuleChanged { rule }),
            (10, Why::ReadInPart),
            (10, same_code_in("src/a.ts", 40)),
        ]
    );
    assert!(!owner_may_settle(&problem), "the owner fills no gap");
    // The same beside a report that contradicts the direct check.
    let contradicted = rewritten(SQL, &at_line(40, SQL)).found(report(
        "n1",
        Severity::High,
        RULE,
        ("src/a.ts", 10),
    ));
    assert_eq!(
        all_reasons(&contradicted.only()),
        [(10, Why::Contradicted), (10, same_code_in("src/a.ts", 40)),]
    );
}

#[test]
fn a_new_report_of_the_same_rule_without_a_file_is_a_doubt() {
    let with = |rule: &str| {
        rewritten(SQL, &at_line(10, NEW)).found(row("n1", Severity::High, rule, ("", 0), ""))
    };
    let problem = with(RULE).only();
    assert_eq!(why(&problem), Why::SameRuleNoFile);
    assert!(owner_may_settle(&problem));
    assert_eq!(with("ACME-Z-1").only().status, FixStatus::Fixed);
}

#[test]
fn the_owner_may_settle_a_copy_of_the_code_of_a_removed_file() {
    let removed = |read: FileRead| {
        Case::new()
            .row(row("p1", Severity::High, RULE, ("src/a.ts", 10), SQL))
            .removed_file("src/a.ts")
            .added_file("src/n.ts")
            .file("src/n.ts", read, SQL)
            .only()
    };
    let read = removed(FileRead::InFull);
    assert_eq!(why(&read), same_code_in("src/n.ts", 1));
    assert!(owner_may_settle(&read));
    // Not while a changed file was read in part only: that is a gap.
    let part = removed(FileRead::InPart);
    assert_eq!(
        all_reasons(&part),
        [
            (10, Why::FileRemovedRestNotRead),
            (10, same_code_in("src/n.ts", 1)),
        ]
    );
    assert!(!owner_may_settle(&part));
}

#[test]
fn an_answer_that_quotes_the_old_line_with_its_secret_shows_no_fix() {
    let line = format!(
        "const stripe = new Stripe(\"{}\");",
        camerata_secrets::fixtures::stripe_docs_test_key()
    );
    let masked = crate::onboard::redact::redact_visible_for_client(&line).into_owned();
    let case = Case::new()
        .row(row("p1", Severity::High, RULE, ("src/a.ts", 10), &masked))
        .edited("src/a.ts", (7, 0, 8, 1))
        .file("src/a.ts", FileRead::InFull, &at_line(11, &line))
        .answer("p1", 0, Verdict::NoLongerPresent, &line);
    assert_eq!(why(&case.only()), Why::CodeUnchanged);
}

// ── The mark on an answer of the reviewer ────────────────────────────────

#[test]
fn an_answer_that_does_not_know_whether_the_old_code_stands_is_a_doubt() {
    let marked = |mark: Option<bool>| {
        let mut case = rewritten(SQL, &at_line(10, NEW));
        case.evidence.answers[0].old_code_unchanged = mark;
        case
    };
    assert_eq!(marked(Some(false)).only().status, FixStatus::Fixed);
    for (mark, doubt) in [
        (Some(true), Why::CodeUnchanged),
        (None, Why::OldCodeNotKnown),
    ] {
        let case = marked(mark);
        let problem = case.only();
        assert_eq!(why(&problem), doubt);
        assert!(owner_may_settle(&problem));
        assert!(!all_major_fixed(&case));
        // A second answer without the mark does not hide it, in either order.
        for at in [0, 1] {
            let mut two = marked(mark);
            let mut other = two.evidence.answers[0].clone();
            other.old_code_unchanged = Some(false);
            two.evidence.answers.insert(at, other);
            assert_eq!(why(&two.only()), doubt);
        }
    }
    // A check that ran again compares no code, so it has no mark to give.
    let mut again = marked(None);
    again.delivered.rows[0].producer = Producer::TokenFree;
    again.evidence.answers[0].by = CheckedBy::SameCheckAgain;
    assert_eq!(again.only().status, FixStatus::Fixed);
}

#[test]
fn an_answer_saved_without_the_mark_does_not_say_no() {
    let case = rewritten(SQL, &at_line(10, NEW));
    let mut saved = serde_json::to_value(&case.evidence.answers[0]).expect("json");
    assert_eq!(saved["old_code_unchanged"], false);
    let fields = saved.as_object_mut().expect("an answer");
    fields.remove("old_code_unchanged");
    let read: DirectAnswer = serde_json::from_value(saved).expect("it reads");
    assert_eq!(read.old_code_unchanged, None);
}

#[test]
fn the_reviewers_answer_is_handed_over_with_its_mark() {
    use crate::ai_audit::agent_finder::run::scoped::Answered;
    let mut case = rewritten(SQL, &at_line(10, NEW));
    let row = case.delivered.rows[0].id.clone();
    let commit = case.original.repos[0].to.clone();
    let hand_over = |answered: &Answered| DirectAnswer::of_question(&row, 0, &commit, answered);
    let gone = |mark: Option<bool>| Answered::NoLongerPresent {
        path: "src/a.ts".to_string(),
        line: 10,
        code: NEW.to_string(),
        why: "The value is bound.".to_string(),
        old_code_unchanged: mark,
    };
    let why = || "No idea.".to_string();
    let still = Answered::StillPresent {
        path: "src/a.ts".to_string(),
        line: 10,
        code: NEW.to_string(),
        why: why(),
    };
    for (answered, status, reason) in [
        (gone(Some(false)), FixStatus::Fixed, None),
        (
            gone(Some(true)),
            FixStatus::NotConfirmed,
            Some(Why::CodeUnchanged),
        ),
        (
            gone(None),
            FixStatus::NotConfirmed,
            Some(Why::OldCodeNotKnown),
        ),
        (
            Answered::CannotTell { why: why() },
            FixStatus::NotConfirmed,
            Some(Why::CannotTell),
        ),
        (
            Answered::Open { why: why() },
            FixStatus::NotConfirmed,
            Some(Why::NotChecked),
        ),
        (still, FixStatus::StillOpen, None),
    ] {
        case.evidence.answers = hand_over(&answered).into_iter().collect();
        let problem = case.only();
        assert_eq!(problem.status, status, "{answered:?}");
        let reasons = all_reasons(&problem);
        assert_eq!(
            reasons,
            reason.map(|why| (10, why)).into_iter().collect::<Vec<_>>(),
            "{answered:?}"
        );
    }
}
