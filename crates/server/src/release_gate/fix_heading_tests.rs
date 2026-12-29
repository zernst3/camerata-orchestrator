//! A fix stands beside the heading it answers (#1772). In every file of the package:
//!
//! * a text written for another place names that place, and a critical or high place always says
//!   something about what to do;
//! * where several rows stand at one place, the heading and the text that leads "What to do" come
//!   from the same fault, and a text for another rule there names that rule;
//! * the release gate refuses a package where that does not hold.
//!
//! Synthetic rows only.

use std::collections::BTreeMap;

use camerata_api_types::review::EscalationState;
use serde_json::Value;

use super::tasks_tests::{inspection, tickets};
use super::tests::{client_options, scan_report};
use super::*;
use crate::onboard::{Finding, ScanReport};
use crate::xlsx_export::vocabulary as v;

const REPO: &str = "acme/portal";
const AUDIT: &str = "SQL-PRIVILEGED-WRITE-AUDIT-1";
const AUTHZ: &str = "SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1";
const AUDIT_TITLE: &str = "A privileged write (a role grant, a permission change, a financial \
                           adjustment, an admin override) leaves an append-only audit-log entry, \
                           not just the mutated row";
const HEADING: &str = "The database function confirm_booking has no authorization check";
const AUDIT_FIX: &str = "Insert a row into audit_log in the same transaction.";
const AUTHZ_FIX: &str = "Compare auth.uid() with the owner of the booking before the update.";

/// The title and the standard fix these tests are written for. The words of a heading, a title and
/// a fix decide here which text answers which problem, and the library's own words are rewritten
/// from time to time, so the tests bring their own.
const TEXTS: [(&str, &str, &str); 3] = [
    (
        AUDIT,
        AUDIT_TITLE,
        "In the same transaction as the privileged action, insert a row into an append-only \
         audit-log table with the acting user, the action and the values before and after it.",
    ),
    (
        AUTHZ,
        "A SECURITY DEFINER function that writes data and can be called by \
         anon/public/authenticated must check caller identity/role/ownership before writing",
        "Add a server-side authorization check as the FIRST statement in the function body, \
         before any write, and raise an exception when the caller does not own the row.",
    ),
    (
        SERVER,
        "Authorization on the server; UI renders permission hints",
        "Add the check to the server endpoint or function that performs the action: take the \
         caller's identity from the session, look up the role or permission there and refuse the \
         request when it is missing. Verify by calling the endpoint directly as a user without the \
         permission and confirming that it is refused.",
    ),
];

/// The library, with the texts of [`TEXTS`] on three of its rules.
pub(super) async fn library() -> camerata_rules::RuleSet {
    let (corpus, errors) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "{errors:?}");
    let mut set = camerata_rules::RuleSet::default();
    let mut found = 0;
    for rule in corpus.iter() {
        let mut rule = rule.clone();
        if let Some((_, title, fix)) = TEXTS.iter().find(|(id, ..)| *id == rule.id.0) {
            rule.title = title.to_string();
            let default = rule.default_option.clone();
            let option = rule
                .options
                .iter_mut()
                .find(|o| Some(&o.id) == default.as_ref());
            option.expect("the default option").remediation = Some(fix.to_string());
            found += 1;
        }
        set.push(rule);
    }
    assert_eq!(found, TEXTS.len(), "a rule of these tests left the library");
    set
}

/// An escalated problem of `rule` with its own `heading` and, when given, its own fix text.
pub(super) fn problem(
    rule: &str,
    path: &str,
    line: usize,
    severity: &str,
    heading: &str,
    fix: Option<&str>,
) -> Finding {
    let mut f = Finding {
        repo: REPO.to_string(),
        path: path.to_string(),
        line,
        rule_id: rule.to_string(),
        severity: severity.to_string(),
        snippet: format!("statement {line} of {path}"),
        detail: format!(
            "{heading}{}Anyone can reach it.",
            crate::ai_audit::HEADLINE_SEP
        ),
        effort: Some("low".to_string()),
        fix_specific: fix.map(str::to_string),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        located: true,
        ..Finding::default()
    };
    f.review.escalation_state = EscalationState::Escalated;
    f
}

pub(super) fn report_of(findings: Vec<Finding>) -> ScanReport {
    let mut report = scan_report();
    report.provenance.audited_rule_ids = findings.iter().map(|f| f.rule_id.clone()).collect();
    report.findings = findings;
    crate::rule_fit::judge_every_id_no_fit(&mut report);
    report
}

/// The package of `report` and its files as the zip holds them.
pub(super) fn built(
    report: ScanReport,
    corpus: Option<&camerata_rules::RuleSet>,
) -> (ProductPackage, BTreeMap<String, Vec<u8>>) {
    let package = super::tests::package_of(report, corpus, &client_options());
    let bytes = zip_package(&package, b"%PDF-1.7 stand-in for the gate tests").expect("the zip");
    let entries = read_zip_entries(&bytes).expect("the zip reads");
    (package, entries)
}

fn escalated_at(package: &ProductPackage, line: usize) -> crate::report_export::EscalatedSiteJson {
    package
        .report_json
        .escalations
        .items
        .iter()
        .find(|i| i.line == line)
        .expect("the place is listed")
        .clone()
}

pub(super) fn sheet_column(package: &ProductPackage, sheet: &str, header: &str) -> Vec<String> {
    let grid = xlsx_sheet_grid(&package.xlsx, sheet).expect("the sheet reads");
    let head = grid
        .iter()
        .position(|r| r.iter().any(|c| c == header))
        .expect("the header row");
    let at = grid[head].iter().position(|c| c == header).unwrap();
    grid[head + 1..]
        .iter()
        .map(|r| r.get(at).cloned().unwrap_or_default())
        .collect()
}

fn json_row<'a>(doc: &'a Value, rule: &str, line: u64) -> &'a Value {
    doc["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["rule_id"] == rule && r["line"] == line)
        .expect("the row")
}

// ── A text written for another place (2a) ───────────────────────────────────────────────

const OWN_RULE: &str = "AI-CUSTOM-RULE-1";
const NO_FIX: &str = "No fix was written for this place in this inspection. Start from the \
                      explanation of the problem on the All problems sheet.";

/// Two places of one group where only the second has a fix text: the first says which place the
/// text was written for.
#[test]
fn a_fix_written_for_another_place_names_that_place() {
    let (package, _) = built(
        report_of(vec![
            problem(OWN_RULE, "src/a.ts", 3, "high", "Orders are read raw", None),
            problem(
                OWN_RULE,
                "src/b.ts",
                9,
                "critical",
                "Invoices are read raw",
                Some("Wrap the invoice query in safe_read."),
            ),
        ]),
        None,
    );
    let borrowed = escalated_at(&package, 3);
    assert_eq!(
        borrowed.what_to_do,
        "Written for src/b.ts:9: Wrap the invoice query in safe_read."
    );
    assert_eq!(
        escalated_at(&package, 9).what_to_do,
        "Wrap the invoice query in safe_read."
    );
}

/// No text anywhere: the place says so and never stands there with nothing.
#[test]
fn a_critical_or_high_place_never_has_an_empty_what_to_do() {
    let (package, _) = built(
        report_of(vec![
            problem(OWN_RULE, "src/a.ts", 3, "high", "Orders are read raw", None),
            problem(
                "AI-OTHER-RULE-1",
                "src/c.ts",
                5,
                "critical",
                "Keys are logged",
                None,
            ),
        ]),
        None,
    );
    for line in [3, 5] {
        let item = escalated_at(&package, line);
        assert_eq!(item.what_to_do, NO_FIX, "{}", item.headline);
        assert!(!item.what_to_do_segments.is_empty());
    }
}

// ── Several rows at one place (2b) ──────────────────────────────────────────────────────

/// The example of #1772: the heading names the missing authorization check, its row belongs to
/// the rule on audit records, and the fix for the check is on a second row at the place.
fn two_rows_at_one_place() -> ScanReport {
    report_of(vec![
        problem(
            AUDIT,
            "db/booking.sql",
            40,
            "high",
            HEADING,
            Some(AUDIT_FIX),
        ),
        problem(
            AUTHZ,
            "db/booking.sql",
            40,
            "high",
            "Any caller can confirm any booking",
            Some(AUTHZ_FIX),
        ),
    ])
}

/// The title of a rule of the library, which is how a text names the problem it answers.
fn title(corpus: &camerata_rules::RuleSet, rule: &str) -> String {
    corpus.get_by_id(rule).expect("the rule").title.clone()
}

/// Two texts under one name each: the row's own first, then the one for the other rule.
fn both_named(own: (&str, &str), other: (&str, &str)) -> String {
    format!(
        "Flagged as {}: {}\n\nAlso flagged as {}: {}",
        own.0, own.1, other.0, other.1
    )
}

/// The heading may be about the other rule at the place. The words cannot settle it, so both texts
/// are printed and each says which problem it answers, the first one too.
#[tokio::test]
async fn a_heading_that_may_be_another_rules_prints_both_fixes_and_names_both() {
    let corpus = library().await;
    let (package, _) = built(two_rows_at_one_place(), Some(&corpus));
    let item = escalated_at(&package, 40);
    assert!(item.headline.starts_with(HEADING), "{}", item.headline);
    let both = both_named(
        (AUDIT_TITLE, AUDIT_FIX),
        (&title(&corpus, AUTHZ), AUTHZ_FIX),
    );
    assert_eq!(item.what_to_do, both.replace("\n\n", " "));
}

#[tokio::test]
async fn the_workbook_the_json_and_the_csv_name_both_fixes_too() {
    let corpus = library().await;
    let (package, entries) = built(two_rows_at_one_place(), Some(&corpus));
    let authz_title = title(&corpus, AUTHZ);
    let both = both_named((AUDIT_TITLE, AUDIT_FIX), (&authz_title, AUTHZ_FIX));

    let doc = inspection(&entries);
    let row = json_row(&doc, AUDIT, 40);
    assert!(row["headline"].as_str().unwrap().starts_with(HEADING));
    assert_eq!(row["fix_specific"], both.as_str(), "json/inspection.json");
    // The standard text follows the same order, and both of its parts are named.
    let standard = row["fix"].as_str().unwrap();
    assert!(
        standard.starts_with(&format!("Flagged as {AUDIT_TITLE}: "))
            && standard.contains(&format!("\n\nAlso flagged as {authz_title}: ")),
        "{standard}"
    );

    let what = sheet_column(&package, v::ALL_PROBLEMS, v::H_WHAT_TO_DO_HERE);
    assert_eq!(what[0], both, "All problems: each text once, each named");

    let csv = String::from_utf8(entries["csv/all-findings.csv"].clone()).unwrap();
    assert!(
        csv.contains(&both),
        "csv/all-findings.csv carries the same text"
    );

    let with_both: Vec<String> = tickets(&entries)
        .iter()
        .map(|t| t["Description"].clone())
        .filter(|t| t.contains(AUDIT_FIX) && t.contains(AUTHZ_FIX))
        .collect();
    for text in &with_both {
        for (name, fix) in [(AUDIT_TITLE, AUDIT_FIX), (authz_title.as_str(), AUTHZ_FIX)] {
            let at = text.find(fix).unwrap();
            assert!(text[..at].ends_with(&format!("{name}: ")), "{text}");
        }
    }
}

// ── A heading in other words than its rule's title ──────────────────────────────────────

const SERVER: &str = "ARCH-SERVER-AUTHZ-1";
/// Right for its row, and it shares no word with the title of its rule and three with the title of
/// the audit rule.
const ADMIN_HEADING: &str = "Any signed-in user can grant themselves the admin role";
const RECORD_HEADING: &str = "The role change leaves no record";

/// The permission check with `own` as its fix, and a missing audit record with `record` as its
/// fix, on one line.
fn a_heading_in_other_words(own: Option<&str>, record: &str) -> ScanReport {
    report_of(vec![
        problem(SERVER, "db/roles.sql", 12, "critical", ADMIN_HEADING, own),
        problem(
            AUDIT,
            "db/roles.sql",
            12,
            "high",
            RECORD_HEADING,
            Some(record),
        ),
    ])
}

/// The words of a heading never put another rule's text before the one written for the row.
#[tokio::test]
async fn a_heading_in_other_words_than_its_rule_keeps_its_own_fix() {
    let corpus = library().await;
    let own = "Check on the server that the caller is an admin before the role is changed.";
    let (package, entries) = built(
        a_heading_in_other_words(Some(own), AUDIT_FIX),
        Some(&corpus),
    );

    let item = escalated_at(&package, 12);
    assert!(item.headline.starts_with(ADMIN_HEADING));
    assert_eq!(item.what_to_do, own, "the short list");

    let doc = inspection(&entries);
    assert_eq!(json_row(&doc, SERVER, 12)["fix_specific"], own);
    assert_eq!(json_row(&doc, AUDIT, 12)["fix_specific"], AUDIT_FIX);

    let what = sheet_column(&package, v::ALL_PROBLEMS, v::H_WHAT_TO_DO_HERE);
    assert_eq!(
        what[0],
        both_named((&title(&corpus, SERVER), own), (AUDIT_TITLE, AUDIT_FIX)),
        "All problems prints both texts of the place and names both"
    );
}

/// The same when the fix has none of the heading's words and the other rule's fix has several: both
/// are printed, the row's own first, and no text stands there without a name.
#[tokio::test]
async fn a_fix_in_other_words_than_its_heading_stays_first() {
    let corpus = library().await;
    let own = "Call requireOwner() first.";
    let record = "Insert a row into audit_log with the admin who granted the role.";
    let (package, entries) = built(a_heading_in_other_words(Some(own), record), Some(&corpus));
    let both = both_named((&title(&corpus, SERVER), own), (AUDIT_TITLE, record));
    assert_eq!(
        escalated_at(&package, 12).what_to_do,
        both.replace("\n\n", " ")
    );
    let doc = inspection(&entries);
    assert_eq!(json_row(&doc, SERVER, 12)["fix_specific"], both.as_str());
}

/// A row with only its rule's own fix keeps it under its heading: the other rule's text, which is
/// written for its own row, is not printed in its place.
#[tokio::test]
async fn the_fix_of_the_rows_rule_stays_when_none_was_written_for_the_row() {
    let corpus = library().await;
    let (package, _) = built(a_heading_in_other_words(None, AUDIT_FIX), Some(&corpus));
    let item = escalated_at(&package, 12);
    assert!(
        item.what_to_do
            .starts_with("Add the check to the server endpoint or function"),
        "{}",
        item.what_to_do
    );
}

/// A long first fix never pushes the second one out of the short list.
#[tokio::test]
async fn the_short_list_shows_a_part_of_both_fixes() {
    let corpus = library().await;
    let own = format!(
        "Call requireOwner() {}first. Then test it.",
        "again and ".repeat(60)
    );
    let record = "Insert a row into audit_log with the admin who granted the role.";
    let (package, _) = built(a_heading_in_other_words(Some(&own), record), Some(&corpus));
    let said = escalated_at(&package, 12).what_to_do;
    assert!(said.contains(": Call requireOwner() again"), "{said}");
    assert!(
        said.ends_with(&format!("Also flagged as {AUDIT_TITLE}: {record}")),
        "{said}"
    );
}

/// No second row: the rule the heading may be about is one the problem cites, so its standard fix
/// stands beside the row's own.
#[tokio::test]
async fn a_cited_rule_answers_the_heading_when_no_second_row_does() {
    let corpus = library().await;
    let mut only = problem(
        AUDIT,
        "db/booking.sql",
        40,
        "high",
        HEADING,
        Some(AUDIT_FIX),
    );
    only.also_matches = vec![AUTHZ.to_string()];
    let (package, _) = built(report_of(vec![only]), Some(&corpus));
    let item = escalated_at(&package, 40);
    assert!(
        item.what_to_do.contains("authorization check"),
        "{}",
        item.what_to_do
    );
}

/// A heading that answers its own rule keeps its own fix, whatever else stands at the place.
#[tokio::test]
async fn a_row_whose_heading_is_its_own_rules_is_left_alone() {
    let corpus = library().await;
    let mut report = two_rows_at_one_place();
    report.findings[0].detail = format!(
        "The privileged change of a role leaves no audit log entry{}No record is kept.",
        crate::ai_audit::HEADLINE_SEP
    );
    let (_, entries) = built(report, Some(&corpus));
    let doc = inspection(&entries);
    assert_eq!(json_row(&doc, AUDIT, 40)["fix_specific"], AUDIT_FIX);
    assert_eq!(json_row(&doc, AUTHZ, 40)["fix_specific"], AUTHZ_FIX);
}

/// A fix the reviewer wrote is theirs: nothing is put before it.
#[tokio::test]
async fn a_fix_the_reviewer_wrote_stays_as_written() {
    let corpus = library().await;
    let mut report = two_rows_at_one_place();
    report.assign_site_keys();
    let key = crate::report_export::finding_key(&report.findings[0]);
    let sealed = report.seal();
    let edit = camerata_api_types::edits::Edit {
        id: "edit-000001".to_string(),
        key,
        field: camerata_api_types::edits::EditField::Fix,
        old: AUDIT_FIX.to_string(),
        new: "Do what the reviewer says.".to_string(),
        reason: "the wording was wrong".to_string(),
        by: "reviewer".to_string(),
        at: "2026-12-22T10:00:00Z".to_string(),
        run_id: "insp-1".to_string(),
        fingerprint_at_edit: camerata_api_types::fingerprint::fingerprint(
            AUDIT,
            &sealed.findings[0].snippet,
        ),
        stale: false,
        discarded_at: None,
        reapplied_from: None,
        group: None,
        group_node: None,
    };
    let reviewed = crate::report_export::apply_overlay(&sealed, &[], &[edit], &[]);
    let json = crate::report_export::build_report_json(&reviewed, Some(&corpus), &client_options());
    let item = json
        .escalations
        .items
        .iter()
        .find(|i| i.line == 40)
        .unwrap();
    assert_eq!(item.what_to_do, "Do what the reviewer says.");
}

// ── The same two faults in the workbook and the tickets (2c) ────────────────────────────

/// All problems prints one row for a place. The text of the row that heads it leads; the text of
/// another rule at the place names that rule.
#[test]
fn a_text_for_another_rule_at_the_place_names_that_rule() {
    let (package, _) = built(
        report_of(vec![
            problem(
                "AI-LEAKED-KEY-1",
                "src/a.ts",
                3,
                "critical",
                "A key is logged",
                Some("Remove the key from the log line."),
            ),
            problem(
                "AI-MISSING-LIMIT-1",
                "src/a.ts",
                3,
                "high",
                "The route has no rate limit",
                Some("Add a limit of ten calls a minute."),
            ),
        ]),
        None,
    );
    let headings = sheet_column(&package, v::ALL_PROBLEMS, v::H_PROBLEM);
    let what = sheet_column(&package, v::ALL_PROBLEMS, v::H_WHAT_TO_DO_HERE);
    assert!(
        headings[0].starts_with("A key is logged"),
        "{}",
        headings[0]
    );
    assert!(
        what[0].starts_with("Flagged as ")
            && what[0].contains(": Remove the key from the log line.\n\nAlso flagged as "),
        "{}",
        what[0]
    );
    assert!(
        what[0].ends_with(": Add a limit of ten calls a minute."),
        "{}",
        what[0]
    );
}

/// A problem with no fix text says so on All problems too, where a critical or high one stood
/// with an empty cell.
#[test]
fn the_workbook_says_when_a_critical_or_high_place_has_no_fix_text() {
    let (package, _) = built(
        report_of(vec![problem(
            OWN_RULE,
            "src/a.ts",
            3,
            "high",
            "Orders are read raw",
            None,
        )]),
        None,
    );
    let what = sheet_column(&package, v::ALL_PROBLEMS, v::H_WHAT_TO_DO_HERE);
    assert_eq!(what[0], NO_FIX);
}

/// A place taken out of a merged row of a saved run carries the text written for the row it came
/// from, which names that place.
#[test]
fn a_place_split_from_a_merged_row_names_the_place_its_text_was_written_for() {
    let mut host = problem(
        OWN_RULE,
        "src/b.ts",
        9,
        "high",
        "Invoices are read raw",
        Some("Wrap the invoice query in safe_read."),
    );
    host.also_locations = vec![crate::onboard::MergedLocation {
        repo: REPO.to_string(),
        path: "src/a.ts".to_string(),
        line: 3,
        rule_id: OWN_RULE.to_string(),
        snippet: "select * from orders".to_string(),
        severity: "high".to_string(),
        headline: "Orders are read raw".to_string(),
        consequence: false,
    }];
    let mut report = report_of(vec![host]);
    assert_eq!(
        crate::review_tree::unfold_also_locations(&mut report.findings),
        1,
        "anti-vacuity: the place is a row of its own"
    );
    let (package, entries) = built(report, None);
    let named = "Written for src/b.ts:9: Wrap the invoice query in safe_read.";
    assert_eq!(escalated_at(&package, 3).what_to_do, named);
    let doc = inspection(&entries);
    assert_eq!(json_row(&doc, OWN_RULE, 3)["fix_specific"], named);
    assert_eq!(
        json_row(&doc, OWN_RULE, 9)["fix_specific"],
        "Wrap the invoice query in safe_read."
    );
}

// ── The gate (3) ────────────────────────────────────────────────────────────────────────

fn gate_messages(package: ProductPackage) -> String {
    match release(package) {
        Err(ReleaseError::Blocked(failure)) => failure
            .report
            .problems()
            .map(|(_, p)| format!("{} | {} | {}\n", p.file, p.location, p.message))
            .collect(),
        Err(other) => panic!("not the gate: {other}"),
        Ok(_) => String::new(),
    }
}

/// Two problems the reviewer escalated, each with its own fix, and the package the gate lets out.
fn two_places() -> ProductPackage {
    let (package, _) = built(
        report_of(vec![
            problem(
                OWN_RULE,
                "src/a.ts",
                3,
                "medium",
                "Orders are read raw",
                Some("Wrap the order query in safe_read."),
            ),
            problem(
                OWN_RULE,
                "src/b.ts",
                9,
                "medium",
                "Invoices are read raw",
                Some("Wrap the invoice query in safe_read."),
            ),
        ]),
        None,
    );
    package
}

/// The PDF marks code in a heading and the files do not. It is the same heading.
#[test]
fn a_heading_with_code_in_it_is_the_heading_of_its_row() {
    let heading = "Orders are read with `raw_query`";
    let fix = Some("Wrap the order query in safe_read.");
    let row = problem(OWN_RULE, "src/a.ts", 3, "medium", heading, fix);
    let (package, _) = built(report_of(vec![row]), None);
    let listed = &package.report_json.escalations.items[0].headline;
    assert!(listed.contains("`raw_query`"), "anti-vacuity: {listed}");
    let rows: Value = serde_json::from_slice(&package.findings_json).unwrap();
    let kept = rows["findings"][0]["headline"].as_str().unwrap();
    assert!(kept.contains("raw_query") && !kept.contains('`'), "{kept}");
    assert_eq!(gate_messages(package), "");
}

/// The PDF's list with the texts of the two places swapped: each stands under the other's
/// heading. The gate reads the rows of the package itself, so it is refused.
#[test]
fn the_gate_refuses_a_fix_printed_under_another_places_heading() {
    let clean = gate_messages(two_places());
    assert_eq!(clean, "", "anti-vacuity: the untouched package is released");

    let mut package = two_places();
    package.report_json.escalations.items[0].what_to_do =
        "Wrap the invoice query in safe_read.".to_string();
    let found = gate_messages(package);
    assert!(
        found.contains("Orders are read raw") && found.contains("another"),
        "{found}"
    );
}

/// And so is a heading with nothing under it.
#[test]
fn the_gate_refuses_a_listed_problem_with_no_fix() {
    let mut package = two_places();
    package.report_json.escalations.items[0].what_to_do = String::new();
    package.report_json.escalations.items[0].what_to_do_segments = Vec::new();
    let found = gate_messages(package);
    assert!(found.contains("Orders are read raw"), "{found}");
}

/// The rows of the package with another rule's fix put before the one written for the row, the
/// same in every file: comparing the files with each other cannot find it. The gate holds them
/// against the fixes as they were written.
#[tokio::test]
async fn the_gate_refuses_a_fix_that_moved_behind_another_rules() {
    let corpus = library().await;
    let own = "Call requireOwner() first.";
    let build = || {
        built(
            a_heading_in_other_words(Some(own), AUDIT_FIX),
            Some(&corpus),
        )
        .0
    };
    // The reviewer's decisions on the serious problems are a step of its own.
    let others = gate_messages(build())
        .lines()
        .filter(|m| !m.contains("no reviewer decision is recorded for it"))
        .count();
    assert_eq!(others, 0, "anti-vacuity: nothing else stops the package");

    let moved = format!(
        "{AUDIT_FIX}\n\nAlso flagged as {}: {own}",
        title(&corpus, SERVER)
    );
    let mut package = build();
    let mut doc: Value = serde_json::from_slice(&package.findings_json).unwrap();
    for row in doc["findings"].as_array_mut().unwrap() {
        if row["rule_id"] == SERVER {
            row["fix_specific"] = moved.as_str().into();
        }
    }
    package.findings_json = serde_json::to_vec(&doc).unwrap();
    let found = gate_messages(package);
    assert!(
        found.contains("no longer opens with the fix written for it"),
        "{found}"
    );

    let mut package = build();
    let item = package
        .report_json
        .escalations
        .items
        .iter_mut()
        .find(|i| i.line == 12)
        .unwrap();
    item.what_to_do = AUDIT_FIX.to_string();
    let found = gate_messages(package);
    assert!(
        found.contains("no longer opens with the fix written for it"),
        "{found}"
    );
}

/// The gate's messages but for the reviewer's decisions, which are a step of its own.
fn messages_on_fixes(package: ProductPackage) -> String {
    gate_messages(package)
        .lines()
        .filter(|m| !m.contains("no reviewer decision is recorded for it"))
        .collect::<Vec<_>>()
        .join("\n")
}

const SECOND_HEADING: &str = "The export of the orders is open too";

/// Two problems of one rule on one line: the inspection's with a fix, and one the reviewer added
/// with none.
fn one_with_a_fix_and_one_without(rule: &str, severities: [&str; 2]) -> ScanReport {
    let mut added = problem(rule, "src/a.ts", 3, severities[1], SECOND_HEADING, None);
    added.snippet = "exportOrders()".to_string();
    added.captures.insert(
        crate::report_export::overlay::PROVENANCE_CAPTURE.to_string(),
        crate::report_export::overlay::REVIEWER_PROVENANCE.to_string(),
    );
    report_of(vec![
        problem(
            rule,
            "src/a.ts",
            3,
            severities[0],
            "Orders are read raw",
            Some("Wrap the order query in safe_read."),
        ),
        added,
    ])
}

/// The gate holds each row against its own fix: a row that never had one moved nothing, whichever
/// of the two heads the place and with or without a fix of the rule itself.
#[tokio::test]
async fn a_second_problem_of_the_rule_with_no_fix_of_its_own_is_released() {
    let corpus = library().await;
    let mut refused = Vec::new();
    for rule in [OWN_RULE, SERVER] {
        for severities in [["medium", "medium"], ["high", "medium"], ["medium", "high"]] {
            let (package, entries) = built(
                one_with_a_fix_and_one_without(rule, severities),
                Some(&corpus),
            );
            let doc = inspection(&entries);
            assert_eq!(doc["findings"].as_array().unwrap().len(), 2, "both rows");
            let found = messages_on_fixes(package);
            if !found.is_empty() {
                refused.push(format!("{rule} {severities:?}:\n{found}"));
            }
        }
    }
    assert!(refused.is_empty(), "{}", refused.join("\n"));
}

/// Where the row without a fix heads the place, both lists say that the text is the other one's.
#[tokio::test]
async fn the_fix_of_a_second_problem_is_not_printed_as_the_headings_own() {
    let corpus = library().await;
    let report = one_with_a_fix_and_one_without(OWN_RULE, ["medium", "high"]);
    let (package, _) = built(report, Some(&corpus));
    let headings = sheet_column(&package, v::ALL_PROBLEMS, v::H_PROBLEM);
    assert!(headings[0].starts_with(SECOND_HEADING), "{headings:?}");
    let what = sheet_column(&package, v::ALL_PROBLEMS, v::H_WHAT_TO_DO_HERE);
    let list = escalated_at(&package, 3).what_to_do;
    assert_eq!(what[0], list, "the sheet and the PDF");
    assert_eq!(
        what[0],
        "Written for another problem of this rule: Wrap the order query in safe_read."
    );
}

/// And the row that has one is still held, beside the one that has none.
#[tokio::test]
async fn the_gate_still_holds_the_row_with_the_fix() {
    let corpus = library().await;
    let report = one_with_a_fix_and_one_without(OWN_RULE, ["medium", "medium"]);
    let (mut package, _) = built(report, Some(&corpus));
    let mut doc: Value = serde_json::from_slice(&package.findings_json).unwrap();
    for row in doc["findings"].as_array_mut().unwrap() {
        let heading = row["headline"].as_str().unwrap();
        if heading.starts_with("Orders are read raw") {
            row["fix_specific"] = "Do something else.".into();
        }
    }
    package.findings_json = serde_json::to_vec(&doc).unwrap();
    let found = messages_on_fixes(package);
    let told: Vec<&str> = found
        .lines()
        .filter(|m| m.contains("no longer opens with the fix written for it"))
        .collect();
    assert_eq!(told.len(), 1, "{found}");
    assert!(told[0].contains("Orders are read raw"), "{found}");
}

/// Three rows at one place: the first has two named fixes, and the third is of the first one's rule
/// with a text of its own, which joins the first text under the same name.
#[tokio::test]
async fn a_third_row_of_the_same_rule_at_the_place_is_released() {
    let corpus = library().await;
    let record = "Insert a row into audit_log with the admin who granted the role.";
    let mut report = a_heading_in_other_words(Some("Call requireOwner() first."), record);
    let mut third = problem(
        SERVER,
        "db/roles.sql",
        12,
        "high",
        "The role list is open to everyone",
        Some("Limit the list to owners."),
    );
    third.snippet = "listRoles()".to_string();
    report.findings.push(third);
    let (package, _) = built(report, Some(&corpus));
    let what = sheet_column(&package, v::ALL_PROBLEMS, v::H_WHAT_TO_DO_HERE);
    assert_eq!(
        what[0],
        both_named(
            (
                &title(&corpus, SERVER),
                "Call requireOwner() first.\n\nLimit the list to owners."
            ),
            (AUDIT_TITLE, record)
        )
    );
    assert_eq!(messages_on_fixes(package), "");
}
