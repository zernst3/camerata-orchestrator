#![allow(clippy::unwrap_used)]
//! What a client reads in the package, over a saved inspection that holds everything a full test
//! by hand found in one: words that mean something inside Camerata only, texts cut in the middle,
//! a heading that contradicts its text, Tasks titled by a rule and columns without a value.

use std::collections::BTreeMap;

use camerata_api_types::review::EscalationState;
use camerata_server::decisions::{
    DecisionCtx, DecisionState, DecisionStore, NewDecisionReq, Scope,
};
use camerata_server::onboard::{AuditedRef, CoverageNote, Finding, ScanReport};
use camerata_server::release_gate::{
    audit_zip, build_product_package, read_zip_entries, release, xlsx_sheet_grid,
};
use camerata_server::report_export::{apply_overlay, finding_key, ReportOptions};
use serde_json::Value;

const REPO: &str = "non_github/orders";
const LOG_RULE: &str = "camerata.security.taint-log-secret-js";
const OWNER_RULE: &str = "ARCH-SERVER-AUTHZ-1";
const INPUT_RULE: &str = "ARCH-BOUNDARY-VALIDATION-1";

/// The last words of the longest text to do, which a cut loses.
const LAST_STEP: &str = "and run the report once more with a name that holds a quote";
/// The last words of a headline with no sentence end.
const LAST_WORDS: &str = "so a visitor who writes a quote into the search field reads every order";

fn finding(rule: &str, path: &str, line: usize, severity: &str, detail: &str) -> Finding {
    Finding {
        repo: REPO.to_string(),
        path: path.to_string(),
        line,
        rule_id: rule.to_string(),
        severity: severity.to_string(),
        snippet: format!("call{line}(order)"),
        detail: detail.to_string(),
        confidence: Some("high".to_string()),
        effort: Some("low".to_string()),
        ..Finding::default()
    }
}

fn saved_findings() -> Vec<Finding> {
    // As a build before this one saved the row of a tool.
    let mut log = finding(
        LOG_RULE,
        "src/log.js",
        4,
        "medium",
        "Possible logging of a secret. Mask the value before logging it. [Grounded to \
         SEC-NO-SENSITIVE-DATA-IN-LOGS-1.] (found by semgrep during this inspection; not yet \
         part of the CI pipeline).",
    );
    log.preview = true;
    log.preview_tool = Some("semgrep".to_string());

    let mut input = finding(
        INPUT_RULE,
        "src/search.js",
        12,
        "critical",
        &format!(
            "The search builds its query from the text of the visitor, without a placeholder, and \
             passes it to `db.query` with the rights of the owner of the table, which no other \
             part of the code does, and nothing in the route checks the text before, {LAST_WORDS}"
        ),
    );
    input.fix_specific = Some(format!(
        "Pass the text of the visitor as a value and never as a part of the query. Write the \
         query with a placeholder, such as `db.query(text, [name])`, in the search and in the \
         count beside it. Give the route a database user that may read the orders of one \
         customer only. Add a test that searches for a name with a quote and expects no result. \
         Look for the same pattern in the export, which copies the query of the search. Then \
         deploy the change, {LAST_STEP}."
    ));

    // The reviewer reads it in person, so the PDF lists it with what to do.
    input.review.escalation_state = EscalationState::Escalated;

    let owner = |path: &str, line, severity| {
        let mut row = finding(
            OWNER_RULE,
            path,
            line,
            severity,
            "The `order` route checks no owner (problem 4). Any signed-in customer reads the \
             orders of another in non_github/orders.",
        );
        row.fix_specific = Some("Compare the customer of the order with the session.".to_string());
        row
    };
    vec![
        log,
        input,
        owner("src/orders.js", 20, "high"),
        owner("src/refunds.js", 31, "medium"),
    ]
}

fn report() -> ScanReport {
    let mut report = ScanReport::gated(&[REPO.to_string()]);
    report.gated = false;
    report.message = None;
    report.files_scanned = 9;
    report.code_lines = 900;
    report.findings = saved_findings();
    report.coverage_notes = vec![CoverageNote {
        tool: "rule-texts".to_string(),
        message: "3 places that eslint reported left out, because the rule text calls such code \
                  correct."
            .to_string(),
        repo: Some(REPO.to_string()),
        tool_failed: false,
    }];
    report.provenance.audited_refs = vec![AuditedRef {
        repo: REPO.to_string(),
        sha: Some("abcdef1234567890".to_string()),
        branch: Some("main".to_string()),
        ..AuditedRef::default()
    }];
    report.provenance.camerata_version = "0.0.0".to_string();
    report.provenance.started_at = "2026-11-02T10:00:00Z".to_string();
    report.provenance.finished_at = "2026-11-02T10:05:00Z".to_string();
    report
}

/// The package with every problem but the tool's confirmed through the decision store, as the app does.
async fn package(report: ScanReport) -> BTreeMap<String, Vec<u8>> {
    let store = DecisionStore::new();
    let ctx = || DecisionCtx {
        run_id: "run",
        engine_version: "0.0.0",
        now: "2026-11-03T10:00:00Z",
    };
    for f in report.findings.iter().filter(|f| f.rule_id != LOG_RULE) {
        // The two places of one rule are decided with a group each: the rule's and the Fix's.
        let group = match f.path.as_str() {
            "src/orders.js" => Some(format!("sub:{OWNER_RULE}/0")),
            "src/refunds.js" => Some(format!("rule:{OWNER_RULE}")),
            _ => None,
        };
        let key = finding_key(f);
        let request = NewDecisionReq {
            seen_severity: None,
            scope: group.clone().map_or(Scope::Site, Scope::Node),
            key: group.clone().unwrap_or_else(|| key.clone()),
            state: DecisionState::Confirmed,
            reason: "read in person in `non_github/orders`".to_string(),
            decided_by: String::new(),
            needed_me: None,
            sample_verdict: None,
            except: Vec::new(),
            seen_decision: None,
            seen_members: None,
            run_id: String::new(),
            decided_at: String::new(),
            ruling_scope: None,
            replaces: None,
        };
        match group {
            Some(group) => {
                let decided = store.record_node("project", &group, &[key], &request, ctx());
                decided.unwrap();
            }
            None => {
                store.record_site("project", &request, ctx()).unwrap();
            }
        }
    }
    let reviewed = apply_overlay(&report.seal(), &store.list("project"), &[], &[]);
    let options = ReportOptions {
        client_name: "Example Client".to_string(),
        project_title: "Example".to_string(),
        expected_repos: vec![REPO.to_string()],
        ..ReportOptions::default()
    };
    let corpus = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path())
        .await
        .0;
    let built = build_product_package(&reviewed, Some(&corpus), &options)
        .await
        .unwrap_or_else(|e| panic!("the package is built: {e:#}"));
    let released = release(built).unwrap_or_else(|e| panic!("the package is released: {e}"));
    read_zip_entries(&released.bytes).unwrap()
}

fn entry<'a>(files: &'a BTreeMap<String, Vec<u8>>, suffix: &str) -> &'a [u8] {
    files
        .iter()
        .find(|(name, _)| name.ends_with(suffix))
        .map(|(_, bytes)| bytes.as_slice())
        .unwrap_or_else(|| panic!("no {suffix} in {:?}", files.keys()))
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn pdf_text(files: &BTreeMap<String, Vec<u8>>) -> String {
    one_line(&pdf_extract::extract_text_from_mem(entry(files, ".pdf")).unwrap())
}

const SHEETS: [&str; 6] = [
    "All problems",
    "Fix plan",
    "Tasks",
    "Not checked",
    "All source rows",
    "Reviewer decisions",
];

fn grid(files: &BTreeMap<String, Vec<u8>>, sheet: &str) -> Vec<Vec<String>> {
    xlsx_sheet_grid(entry(files, ".xlsx"), sheet).unwrap()
}

fn column(grid: &[Vec<String>], header: &str) -> Vec<String> {
    let at = grid[0]
        .iter()
        .position(|h| h == header)
        .unwrap_or_else(|| panic!("no column {header} in {:?}", grid[0]));
    grid.iter()
        .skip(1)
        .map(|r| r.get(at).cloned().unwrap_or_default())
        .collect()
}

/// Every text of the package a person reads, by the file and sheet it stands in.
fn texts(files: &BTreeMap<String, Vec<u8>>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::from([("the PDF".to_string(), pdf_text(files))]);
    for sheet in SHEETS {
        let cells: Vec<String> = grid(files, sheet).into_iter().flatten().collect();
        out.insert(sheet.to_string(), one_line(&cells.join(" | ")));
    }
    for (name, bytes) in files {
        if !name.ends_with(".pdf") && !name.ends_with(".xlsx") {
            out.insert(name.clone(), one_line(&String::from_utf8_lossy(bytes)));
        }
        out.insert(format!("the name {name}"), name.clone());
    }
    out
}

#[tokio::test]
async fn the_package_holds_no_word_that_means_something_inside_camerata_only() {
    if !camerata_test_env::typst_on_path() {
        return;
    }
    let files = package(report()).await;
    for (place, text) in texts(&files) {
        for word in [
            "(problem 4)",
            "[Grounded to",
            "part of the CI pipeline",
            "found by semgrep during this inspection",
            "Camerata.security",
            "non_github",
            "Camerata 0.0.0",
            "camerata 0.0.0",
        ] {
            assert!(!text.contains(word), "{place} says {word}: {text}");
        }
        if !place.ends_with(".sarif") {
            assert!(!text.contains('`'), "{place} holds code marks: {text}");
        }
    }
    // The texts themselves are there.
    let all = texts(&files);
    assert!(all["All problems"].contains("Mask the value before logging it."));
    assert!(all["All problems"].contains("Secret written to a log"));
    assert!(all["the PDF"].contains("The order route checks no owner"));
    assert_eq!(column(&grid(&files, "All problems"), "Repo")[0], "orders");
}

#[tokio::test]
async fn a_tool_that_left_places_out_is_not_headed_as_one_that_did_not_run() {
    if !camerata_test_env::typst_on_path() {
        return;
    }
    let files = package(report()).await;
    let gaps = grid(&files, "Not checked");
    let row = gaps
        .iter()
        .find(|r| r.iter().any(|c| c.contains("eslint reported left out")))
        .expect("the row of the places left out");
    assert_eq!(row[0], "Tools ran, places left out");
}

#[tokio::test]
async fn the_text_of_a_critical_or_high_problem_is_printed_to_its_end() {
    if !camerata_test_env::typst_on_path() {
        return;
    }
    let files = package(report()).await;
    let pdf = pdf_text(&files);
    assert!(pdf.contains(LAST_STEP), "the PDF: {pdf}");
    assert!(pdf.contains(LAST_WORDS), "the PDF: {pdf}");
    let problems = grid(&files, "All problems");
    let headlines = column(&problems, "Problem");
    assert!(
        headlines.iter().any(|h| h.contains(LAST_WORDS)),
        "{headlines:?}"
    );
    for h in &headlines {
        assert!(!h.ends_with("..."), "{h}");
    }
}

#[tokio::test]
async fn every_task_is_titled_by_the_fault_on_every_surface() {
    if !camerata_test_env::typst_on_path() {
        return;
    }
    let files = package(report()).await;
    let inspection: Value = serde_json::from_slice(entry(&files, "json/inspection.json")).unwrap();
    let titles: Vec<&str> = inspection["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles.len(), 3, "{titles:?}");
    // The two places of one rule share their headline.
    let shared = "The order route checks no owner";
    assert!(titles.contains(&shared), "{titles:?}");
    assert!(
        titles.contains(&"Possible logging of a secret"),
        "{titles:?}"
    );
    assert!(
        titles
            .iter()
            .any(|t| t.starts_with("The search builds its query")),
        "{titles:?}"
    );
    assert!(column(&grid(&files, "Tasks"), "Task").contains(&shared.to_string()));
    assert!(pdf_text(&files).contains(shared));
    let tickets = String::from_utf8(entry(&files, "csv/tickets.csv").to_vec()).unwrap();
    assert!(tickets.contains(shared), "{tickets}");
}

#[tokio::test]
async fn a_column_without_a_value_is_left_out() {
    if !camerata_test_env::typst_on_path() {
        return;
    }
    let files = package(report()).await;
    for (sheet, headers) in [
        (
            "All problems",
            &["Also found at", "Carried from", "Merged into"][..],
        ),
        ("Fix plan", &["Same change in"][..]),
        ("Reviewer decisions", &["Carrier", "Merged into"][..]),
    ] {
        let grid = grid(&files, sheet);
        for header in headers {
            assert!(
                !grid[0].contains(&header.to_string()),
                "{sheet} has an empty column {header}"
            );
        }
    }
    // The columns after one that was left out still hold their own values.
    let problems = grid(&files, "All problems");
    let ids = column(&problems, "Rule ids");
    assert!(ids.iter().any(|id| id.contains(INPUT_RULE)), "{ids:?}");
}

/// `files` as a zip, with `text` added to one of them.
fn zipped_with(files: &BTreeMap<String, Vec<u8>>, member: &str, text: &str) -> Vec<u8> {
    use std::io::Write;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for (name, bytes) in files {
        zip.start_file(name.as_str(), options).unwrap();
        zip.write_all(bytes).unwrap();
        if name.ends_with(member) {
            zip.write_all(text.as_bytes()).unwrap();
        }
    }
    zip.finish().unwrap().into_inner()
}

/// The package's own release check finds every one of these words, should one come back.
#[tokio::test]
async fn the_release_check_refuses_a_package_with_a_word_of_the_engine() {
    if !camerata_test_env::typst_on_path() {
        return;
    }
    let files = package(report()).await;
    let refused = |text: &str| -> Vec<String> {
        audit_zip(&zipped_with(&files, "README.txt", text), None)
            .problems()
            .filter(|(check, _)| check.label() == "client text style")
            .map(|(_, p)| format!("{}: {}", p.file, p.message))
            .collect()
    };
    assert_eq!(refused("\nNothing else.\n"), Vec::<String>::new());
    for word in [
        "The route checks no owner (problem 4).",
        "[Grounded to SEC-X-1.]",
        "found by semgrep during this inspection; not yet part of the CI pipeline",
        "Camerata.security.taint log secret js",
        "non_github/orders",
        "Camerata 0.0.0",
    ] {
        let found = refused(&format!("\n{word}\n"));
        assert!(
            found.iter().any(|p| p.starts_with("README.txt")),
            "{word}: {found:?}"
        );
    }
}

/// The places of one Fix, decided with two groups, are one number in one wording.
#[tokio::test]
async fn how_the_places_of_a_fix_were_reviewed_is_said_once() {
    if !camerata_test_env::typst_on_path() {
        return;
    }
    let files = package(report()).await;
    let cells = column(&grid(&files, "Fix plan"), "Reviewed by");
    assert!(
        cells.contains(&"2 reviewed with others like it".to_string()),
        "{cells:?}"
    );
}

/// The PDF of a small package: no page with a line or two on it, and the name at the end stands
/// with the disclaimer.
#[tokio::test]
async fn no_page_of_the_pdf_stands_almost_empty() {
    if !camerata_test_env::typst_on_path() {
        return;
    }
    let files = package(report()).await;
    let pages = pdf_extract::extract_text_from_mem_by_pages(entry(&files, ".pdf")).unwrap();
    for (i, page) in pages.iter().enumerate() {
        let words = page.split_whitespace().count();
        assert!(words >= 80, "page {} holds {words} words: {page}", i + 1);
    }
    let last = one_line(pages.last().unwrap());
    assert!(last.contains("by: ") && last.contains("advisory architectural"));
}
