use super::*;
use crate::fix_record_agreement::RecordClaim;
use crate::reinspection::after_fixes::claim::{ALL_FIXED, NO_NEW};
use crate::reinspection::after_fixes::evidence::{FileRead, Verdict};
use crate::reinspection::after_fixes::fixture::{advisory, row, Case, TO};
use crate::reinspection::after_fixes::review::{Action, ReviewEvent};
use crate::reinspection::after_fixes::statuses::FixStatus;

const RULE: &str = "ACME-SQL-1";

fn names() -> Names {
    Names {
        client_name: "Example Client Ltd".to_string(),
        brand: Some("Example Agency".to_string()),
        prepared_by: "Example Reviewer".to_string(),
    }
}

fn now() -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::parse_from_rfc3339("2026-12-21T09:30:00Z")
        .expect("a time")
        .into()
}

/// `n` high problems, each in its own file, all fixed.
fn fixed(n: usize) -> Case {
    (0..n).fold(Case::new(), |case, i| {
        let path = format!("src/part{i}.ts");
        let (id, code) = (format!("p{i}"), format!("db.run(raw{i})"));
        case.row(row(&id, Severity::High, RULE, (&path, 10), &code))
            .edited(&path, (10, 1, 10, 1))
            .file(&path, FileRead::InFull, "db.query(QUERY)")
            .answer(&id, 0, Verdict::NoLongerPresent, "db.query(QUERY)")
    })
}

/// The review with every status confirmed.
fn confirmed(case: &Case) -> Reviewed {
    let verification = case.verify();
    let open = Reviewed::of(&verification, &[]);
    let events: Vec<ReviewEvent> = open
        .problems
        .iter()
        .map(|p| ReviewEvent {
            row: p.found.row.clone(),
            action: Action::Confirm {
                mark: p.mark.clone(),
            },
            reason: "Read in person.".to_string(),
            by: "The owner".to_string(),
            at: "2026-12-21T08:00:00Z".to_string(),
        })
        .collect();
    Reviewed::of(&verification, &events)
}

fn page(reviewed: &Reviewed) -> Page {
    build(reviewed, &names(), now(), false, MAIN_ROWS)
}

fn checks(refused: &[Refused]) -> Vec<Check> {
    let mut checks: Vec<Check> = refused.iter().map(|r| r.check).collect();
    checks.sort();
    checks.dedup();
    checks
}

/// What the checks say about a page that was changed after it was built.
fn tampered(case: &Case, change: impl FnOnce(&mut Page)) -> Vec<Check> {
    let reviewed = confirmed(case);
    let mut page = page(&reviewed);
    assert_eq!(check_page(&reviewed, &case.delivered, &page), []);
    change(&mut page);
    checks(&check_page(&reviewed, &case.delivered, &page))
}

#[test]
fn a_status_that_is_not_confirmed_refuses_the_report() {
    let case = fixed(3);
    let open = Reviewed::of(&case.verify(), &[]);
    let refused = check_page(&open, &case.delivered, &page(&open));
    assert_eq!(checks(&refused), [Check::Confirmed]);
    assert_eq!(
        refused[0].message,
        "3 critical or high statuses are not confirmed."
    );
}

#[test]
fn a_disagreement_with_the_fix_record_is_named_until_it_is_settled() {
    let case = fixed(1).recorded("p0", RecordClaim::NotInMergedCode);
    let open = Reviewed::of(&case.verify(), &[]);
    let refused = check_page(&open, &case.delivered, &page(&open));
    assert_eq!(checks(&refused), [Check::Confirmed, Check::FixRecord]);
    assert_eq!(
        refused[1].message,
        "1 status disagrees with the fix record."
    );
    let settled = confirmed(&case);
    assert_eq!(check_page(&settled, &case.delivered, &page(&settled)), []);
}

#[test]
fn the_full_sentence_on_a_page_with_an_open_problem_is_refused() {
    let open = fixed(2).found(row(
        "n1",
        Severity::High,
        "ACME-NEW-1",
        ("src/part0.ts", 40),
        "x",
    ));
    let ruled = format!("At commit 2b2b2b2b2b2b, {ALL_FIXED}, and {NO_NEW}.");
    let checks = tampered(&open, |p| p.claim = vec![ruled.clone()]);
    assert_eq!(checks, [Check::Claim, Check::ChangedCode]);
    let mut part = fixed(2);
    part.evidence.files.pop();
    let checks = tampered(&part, |p| p.claim = vec![ruled.clone()]);
    assert_eq!(checks, [Check::Claim, Check::ChangedCode]);
    // A rule that could not be completed.
    let mut failed = row("x1", Severity::Info, "ACME-Z-1", ("", 0), "");
    failed.kind = "not_assessed".to_string();
    let checks = tampered(&fixed(2).found(failed), |p| p.claim = vec![ruled]);
    assert_eq!(checks, [Check::Claim, Check::ChangedCode]);
}

#[test]
fn an_advisory_counted_as_a_problem_is_refused() {
    let high = row(
        "d1",
        Severity::High,
        "DEP-AUDIT",
        ("old.lock", 0),
        "left-pad@1.0.0",
    );
    let case = fixed(1).row(advisory(high)).removed_file("old.lock");
    let reviewed = confirmed(&case);
    assert!(check_page(&reviewed, &case.delivered, &page(&reviewed)).is_empty());
    let counted = tampered(&case, |p| p.original_counts[1].count = 2);
    assert_eq!(counted, [Check::Facts]);
    // The kept rows say which list it is in.
    let mut other = case.delivered.clone();
    other.rows[1].list = crate::reinspection::delivered::DeliveredList::Findings;
    let refused: Vec<Check> = check_page(&reviewed, &other, &page(&reviewed))
        .into_iter()
        .map(|r| r.check)
        .collect();
    assert_eq!(refused, [Check::Rows]);
}

#[test]
fn counts_that_were_changed_are_refused() {
    let case = fixed(2);
    assert_eq!(tampered(&case, |p| p.facts.major.fixed = 1), [Check::Facts]);
    assert_eq!(
        tampered(&case, |p| p.original_counts[1].count = 1),
        [Check::Facts]
    );
    assert_eq!(
        tampered(&case, |p| p.major_counts[0].count = 9),
        [Check::Facts]
    );
    assert_eq!(tampered(&case, |p| p.remaining.clear()), [Check::Facts]);
}

#[test]
fn a_list_that_misses_repeats_or_changes_a_problem_is_refused() {
    let case = fixed(2);
    assert_eq!(tampered(&case, |p| p.problems.truncate(1)), [Check::Rows]);
    assert_eq!(
        tampered(&case, |p| p.problems[1] = p.problems[0].clone()),
        [Check::Rows]
    );
    assert_eq!(
        tampered(&case, |p| p.problems[0].status = "Still open".to_string()),
        [Check::Rows]
    );
    let new = fixed(2).found(row("n1", Severity::High, "ACME-N-1", ("src/q.ts", 4), "x"));
    assert_eq!(tampered(&new, |p| p.new_problems.clear()), [Check::Rows]);
}

#[test]
fn statuses_of_other_rows_or_another_package_are_refused() {
    let case = fixed(2);
    let reviewed = confirmed(&case);
    let page = page(&reviewed);
    let mut fewer = case.delivered.clone();
    fewer.rows.pop();
    assert_eq!(checks(&check_page(&reviewed, &fewer, &page)), [Check::Rows]);
    let mut other = case.delivered.clone();
    other.package.0 = "ff".repeat(32);
    assert_eq!(checks(&check_page(&reviewed, &other, &page)), [Check::Rows]);
}

#[test]
fn a_banned_phrase_anywhere_is_refused_and_a_quoted_headline_is_not() {
    let case = fixed(1);
    for phrase in super::super::claim::BANNED {
        let checks = tampered(&case, |p| p.confidential = format!("It is {phrase}."));
        assert_eq!(checks, [Check::Wording], "{phrase}");
    }
    let mut quoted = fixed(1);
    quoted.delivered.rows[0].headline = "The session cookie is not marked secure".to_string();
    let reviewed = confirmed(&quoted);
    assert_eq!(
        check_page(&reviewed, &quoted.delivered, &page(&reviewed)),
        []
    );
    quoted.delivered.rows[0].headline = "This part has no critical problems".to_string();
    let reviewed = confirmed(&quoted);
    let refused = check_page(&reviewed, &quoted.delivered, &page(&reviewed));
    assert_eq!(checks(&refused), [Check::Wording]);
}

#[test]
fn another_rule_library_must_be_said_on_the_page() {
    let mut case = fixed(1);
    case.evidence.rules.digest = "sha256:feedfeedfeedfeed".to_string();
    let checks = tampered(&case, |p| {
        p.checked[3] = "Rule library: the same as in the original inspection.".to_string();
    });
    assert_eq!(checks, [Check::Facts, Check::Rules]);
    let mut off = fixed(1);
    off.evidence.rules.changed = Some(vec!["ACME-Z-1".to_string()]);
    let checks = tampered(&off, |p| {
        p.checked[3] = "Rule library: the same as in the original inspection.".to_string();
    });
    assert_eq!(checks, [Check::Facts, Check::Rules]);
}

#[test]
fn a_page_without_its_preparer_or_a_date_is_refused() {
    let case = fixed(1);
    let reviewed = confirmed(&case);
    let nameless = build(&reviewed, &Names::default(), now(), false, MAIN_ROWS);
    assert_eq!(
        checks(&check_page(&reviewed, &case.delivered, &nameless)),
        [Check::Pages]
    );
    assert_eq!(tampered(&case, |p| p.original_date.clear()), [Check::Pages]);
}

fn pdf_pages(pdf: &[u8]) -> Vec<String> {
    match pdf_text(pdf) {
        PdfText::Pages(pages) => pages,
        _ => panic!("the PDF reads back"),
    }
}

#[tokio::test]
async fn the_finished_report_prints_the_claim_and_fits_two_pages_with_25_problems() {
    if !camerata_test_env::typst_on_path_for("the_finished_report_prints_the_claim") {
        return;
    }
    let case = fixed(25);
    let report = release(&confirmed(&case), &case.delivered, &names(), now(), false)
        .await
        .unwrap_or_else(|why| panic!("{why}"));
    let pages = pdf_pages(&report.pdf);
    assert!(pages.len() <= 2, "{} pages", pages.len());
    let text = squeezed(&pages.join("\n"));
    let ruled = format!("At commit {}, {ALL_FIXED}, and {NO_NEW}.", &TO[..12]);
    assert!(text.contains(&squeezed(&ruled)));
    assert!(!text.contains("example:"), "only an example says so");
    let json: Page = serde_json::from_slice(&report.json).expect("the data reads back");
    assert_eq!(json.claim, [ruled]);
}

#[tokio::test]
async fn a_long_list_goes_on_a_marked_annex_page() {
    if !camerata_test_env::typst_on_path_for("a_long_list_goes_on_a_marked_annex_page") {
        return;
    }
    let case = fixed(60);
    let report = release(&confirmed(&case), &case.delivered, &names(), now(), true)
        .await
        .unwrap_or_else(|why| panic!("{why}"));
    let pages = pdf_pages(&report.pdf);
    let annex = pages
        .iter()
        .position(|p| squeezed(p).contains(&squeezed(ANNEX)))
        .expect("an annex");
    assert!(annex <= 2, "the annex starts on page {}", annex + 1);
    let main = squeezed(&pages[..annex].join("\n"));
    assert!(main.contains(&squeezed(ALL_FIXED)));
    assert!(main.contains("preparedandreviewedbyexamplereviewer"));
    assert!(pages
        .iter()
        .all(|p| squeezed(p).contains("example:madefrommade-updata")));
}

#[tokio::test]
async fn a_report_with_every_status_is_made_and_an_unconfirmed_one_is_not() {
    if !camerata_test_env::typst_on_path_for("a_report_with_every_status_is_made") {
        return;
    }
    let case = every_status();
    let statuses: std::collections::BTreeSet<FixStatus> =
        case.verify().problems.iter().map(|p| p.status).collect();
    assert_eq!(statuses.len(), FixStatus::ALL.len());
    let made = release(&confirmed(&case), &case.delivered, &names(), now(), false).await;
    let text = squeezed(&pdf_pages(&made.unwrap_or_else(|why| panic!("{why}")).pdf).join("\n"));
    for status in FixStatus::ALL {
        assert!(text.contains(&squeezed(status.word())), "{status:?}");
    }
    assert!(!text.contains(&squeezed(ALL_FIXED)));

    let open = Reviewed::of(&case.verify(), &[]);
    let refused = release(&open, &case.delivered, &names(), now(), false).await;
    assert!(matches!(refused, Err(ReleaseError::Refused(_))));
}

/// One problem of each status.
fn every_status() -> Case {
    fixed(1)
        .row(row(
            "open",
            Severity::Critical,
            RULE,
            ("src/o.ts", 3),
            "first(x)",
        ))
        .row(row(
            "moved",
            Severity::High,
            RULE,
            ("src/m.ts", 3),
            "second(x)",
        ))
        .row(row(
            "back",
            Severity::High,
            RULE,
            ("src/r.ts", 3),
            "third(x)",
        ))
        .row(row(
            "unclear",
            Severity::High,
            RULE,
            ("src/u.ts", 3),
            "fourth(x)",
        ))
        .renamed("src/m.ts", "src/moved.ts", &[])
        .found(row("n1", Severity::High, RULE, ("src/o.ts", 3), ""))
        .found(row("n2", Severity::High, RULE, ("src/moved.ts", 3), ""))
        .found(row("n3", Severity::High, RULE, ("src/r.ts", 3), ""))
        .recorded("p0", RecordClaim::FixedAndMerged)
        .recorded("open", RecordClaim::MergedNotVerified)
        .recorded("moved", RecordClaim::MergedNotVerified)
        .recorded("back", RecordClaim::FixedAndMerged)
        .recorded("unclear", RecordClaim::NotInMergedCode)
}

/// The gate asks for the owner's word on a medium status whose correction lapsed.
#[test]
fn a_correction_made_on_other_evidence_holds_the_report_back() {
    let mut case = fixed(1);
    case.delivered.rows[0].severity = Severity::Medium;
    let verification = case.verify();
    let event = ReviewEvent {
        row: verification.problems[0].row.clone(),
        action: Action::Correct {
            status: FixStatus::StillOpen,
            mark: crate::reinspection::after_fixes::review::StatusMark("sha256:other".to_string()),
        },
        reason: "I read the code.".to_string(),
        by: "The owner".to_string(),
        at: "2026-12-21T08:00:00Z".to_string(),
    };
    let reviewed = Reviewed::of(&verification, &[event]);
    let refused = check_page(&reviewed, &case.delivered, &page(&reviewed));
    let messages: Vec<&str> = refused.iter().map(|r| r.message.as_str()).collect();
    assert_eq!(
        messages,
        ["1 medium or low status was decided on other evidence and is not confirmed."]
    );
    let untouched = Reviewed::of(&verification, &[]);
    assert!(check_page(&untouched, &case.delivered, &page(&untouched)).is_empty());
}

#[tokio::test]
async fn many_problems_with_many_reasons_still_fit() {
    if !camerata_test_env::typst_on_path_for("many_problems_with_many_reasons_still_fit") {
        return;
    }
    let mut case = fixed(25);
    for (i, file) in case.evidence.files.iter_mut().enumerate() {
        file.text = Some(format!(
            "db.query(QUERY)\n{}",
            format!("db.run(raw{i})\n").repeat(5)
        ));
    }
    let reviewed = confirmed(&case);
    assert!(reviewed
        .problems
        .iter()
        .all(|p| p.found.reasons().len() == 5));
    let report = release(&reviewed, &case.delivered, &names(), now(), false)
        .await
        .unwrap_or_else(|why| panic!("{why}"));
    let text = squeezed(&pdf_pages(&report.pdf).join("\n"));
    assert!(text.contains(&squeezed("There are 2 more reasons.")));
}

/// A client may call a folder by a word that would be ours in a sentence. As a path of the
/// inspection it is printed as it is; anywhere else the same word holds the report back.
#[test]
fn a_word_of_ours_in_a_path_of_the_client_is_no_hit() {
    let path = "homework/hw (problem 3) solution.ts";
    let case = Case::new()
        .row(row("p1", Severity::High, RULE, (path, 10), "db.run(raw)"))
        .edited(path, (10, 1, 10, 1))
        .file(path, FileRead::InFull, "db.query(QUERY)")
        .answer("p1", 0, Verdict::NoLongerPresent, "db.query(QUERY)");
    let reviewed = confirmed(&case);
    let paths = client_paths(&reviewed, &case.delivered);
    let mut page = page(&reviewed);
    assert!(page_text(&page).contains(path), "the path is on the page");
    assert!(checked(&reviewed, &case.delivered, &page, &paths).is_ok());
    page.remaining
        .push("It is the same as (problem 4).".to_string());
    let Err(refused) = checked(&reviewed, &case.delivered, &page, &paths) else {
        panic!("our own word was let through")
    };
    assert!(checks(&refused).contains(&Check::Text), "{refused:?}");
}
