//! #487: the gate's `framework_claim_words` check. A word of the framework wording contract
//! planted in any client file refuses the package, naming the file, the place and the word; the
//! client's own names and quoted code do not.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use super::framework_claims::{
    csv_problems, owned_names, owned_names_of, pdf_problems_of, text_problems, xlsx_problems,
    ClaimContext, OWNED_KEYS,
};
use super::tests::{
    client_options, package, package_of, plant, rewrite_xlsx_part, rezip, scan_report, Surface,
};
use super::text_style::PdfText;
use super::*;

fn claim_problems(report: &GateReport) -> Vec<&Problem> {
    report
        .checks
        .iter()
        .filter(|o| o.check == CheckId::FrameworkClaimWords)
        .flat_map(|o| o.problems.iter())
        .collect()
}

fn failure_of(package: ProductPackage) -> GateFailure {
    match release(package) {
        Err(ReleaseError::Blocked(failure)) => failure,
        Err(other) => panic!("expected the gate to block, got {other}"),
        Ok(_) => panic!("expected the gate to block, but the package was released"),
    }
}

fn clean_entries() -> BTreeMap<String, Vec<u8>> {
    let released = release(package()).expect("clean");
    read_zip_entries(&released.bytes).expect("zip")
}

const WORKBOOK: &str = "acme-inspection-findings.xlsx";

#[test]
fn a_clean_package_clears_the_framework_wording_check_and_lists_it() {
    let released = release(package()).expect("a clean package must clear the gate");
    assert!(released.report.is_clean());
    assert!(
        released
            .report
            .check_names()
            .contains(&"framework claim words"),
        "{:?}",
        released.report.check_names()
    );
    let names: Vec<_> = released.report.checks.iter().map(|o| o.check).collect();
    let style = names.iter().position(|c| *c == CheckId::ClientTextStyle);
    let claims = names
        .iter()
        .position(|c| *c == CheckId::FrameworkClaimWords);
    assert_eq!(
        claims,
        style.map(|s| s + 1),
        "it runs in the text style family, straight after the text style check"
    );
    assert_eq!(
        serde_json::to_value(CheckId::FrameworkClaimWords).expect("serializes"),
        json!("framework_claim_words")
    );
}

#[test]
fn certified_planted_on_each_surface_is_refused_naming_the_file_and_the_word() {
    for (surface, file, location) in [
        (
            Surface::DataJson,
            "PDF data (data.json)",
            "$.a_field_added_tomorrow.note",
        ),
        (
            Surface::FindingsJson,
            "json/inspection.json",
            "$.a_field_added_tomorrow",
        ),
        (Surface::Readme, "README.txt", "line "),
        (Surface::XlsxSharedString, WORKBOOK, "shared string #"),
    ] {
        let mut pkg = package();
        plant(&mut pkg, surface, "The vendor is certified for this.");
        let failure = failure_of(pkg);
        let problems = claim_problems(&failure.report);
        let hit = problems
            .iter()
            .find(|p| p.file == file && p.location.starts_with(location))
            .unwrap_or_else(|| {
                panic!("{surface:?}: no problem at {file} {location}: {problems:?}")
            });
        assert!(
            hit.message.contains("\"certified\""),
            "the message names the word: {}",
            hit.message
        );
        assert_eq!(
            hit.evidence.as_deref().map(|e| e.contains("certified")),
            Some(true),
            "{hit:?}"
        );
    }
}

#[test]
fn certified_in_a_workbook_cell_is_refused_with_the_sheet_and_cell() {
    let mut entries = clean_entries();
    let edited = rewrite_xlsx_part(&entries[WORKBOOK], "xl/sharedStrings.xml", |xml| {
        // The first shared string is one a cell points at: replace its text.
        let open = xml.find("<si>").expect("a shared string");
        let close = open + xml[open..].find("</si>").expect("closed");
        format!(
            "{}<si><t>Certified by the reviewer</t>{}",
            &xml[..open],
            &xml[close..]
        )
    });
    entries.insert(WORKBOOK.to_string(), edited);
    let report = audit_zip(&rezip(&entries), None);
    let problems = claim_problems(&report);
    assert!(
        problems.iter().any(|p| p.file == WORKBOOK
            && p.location.starts_with("sheet ")
            && p.location.contains(" cell ")),
        "{problems:?}"
    );
}

#[test]
fn certified_in_the_pdf_text_is_refused_naming_the_pdf() {
    let bytes = rezip(&clean_entries());
    let clean = audit_zip(&bytes, Some("A clean page. The Fix was approved."));
    assert!(
        claim_problems(&clean).is_empty(),
        "{:?}",
        claim_problems(&clean)
    );
    let report = audit_zip(&bytes, Some("Page one\nThis product is certified.\n"));
    let problems = claim_problems(&report);
    assert!(
        problems
            .iter()
            .any(|p| p.file.ends_with(".pdf") && p.message.contains("\"certified\"")),
        "{problems:?}"
    );
}

#[test]
fn a_csv_cell_and_a_json_field_of_a_dataset_are_refused() {
    for (member, edit) in [("csv/tickets.csv", "csv"), ("json/coverage.json", "json")] {
        let mut entries = clean_entries();
        match edit {
            "csv" => entries
                .get_mut(member)
                .expect("tickets")
                .extend_from_slice(b"\"The setup is compliant\"\n"),
            _ => {
                entries.insert(
                    member.to_string(),
                    serde_json::to_vec(&json!([{ "title": "The setup is compliant" }]))
                        .expect("json"),
                );
            }
        }
        let report = audit_zip(&rezip(&entries), None);
        assert!(
            claim_problems(&report).iter().any(|p| p.file == member),
            "{member}: {:?}",
            claim_problems(&report)
        );
    }
}

#[test]
fn a_phrase_word_in_a_sentence_naming_a_framework_is_refused_and_elsewhere_allowed() {
    let mut pkg = package();
    plant(
        &mut pkg,
        Surface::FindingsJson,
        "The chat feature meets Article 50 of the EU AI Act.",
    );
    let failure = failure_of(pkg);
    let problems = claim_problems(&failure.report);
    assert!(
        problems
            .iter()
            .any(|p| p.message.contains("\"meets\"") && p.message.contains("names EU AI Act")),
        "{problems:?}"
    );

    let mut pkg = package();
    plant(
        &mut pkg,
        Surface::FindingsJson,
        "The Fix was approved. It relates to EU AI Act, Article 50.",
    );
    let report = match release(pkg) {
        Ok(released) => released.report,
        Err(ReleaseError::Blocked(failure)) => failure.report,
        Err(other) => panic!("{other}"),
    };
    assert!(
        claim_problems(&report).is_empty(),
        "{:?}",
        claim_problems(&report)
    );
}

#[test]
fn the_clients_own_names_and_quoted_code_are_not_claims() {
    let mut entries = clean_entries();
    let mut doc: Value = serde_json::from_slice(&entries["json/inspection.json"]).expect("json");
    doc["provenance"]["client_name"] = json!("Compliance Partners Ltd");
    doc["findings"] = json!([{
        "rule_id": "SEC-X-1",
        "headline": "Secrets are logged.",
        "repo": "acme/certified-api",
        "path": "src/compliance/handler.ts",
        "snippet": "if (user.certified) { log(user) }",
    }]);
    entries.insert(
        "json/inspection.json".to_string(),
        serde_json::to_vec_pretty(&doc).expect("json"),
    );
    entries.get_mut("README.txt").expect("readme").extend_from_slice(
        b"\nPrepared for Compliance Partners Ltd. See src/compliance/handler.ts in acme/certified-api.\n",
    );
    entries
        .get_mut("csv/tickets.csv")
        .expect("tickets")
        .extend_from_slice(b"\"src/compliance/handler.ts:12\"\n");
    let report = audit_zip(
        &rezip(&entries),
        Some("Page 3\nThe handler at src/compliance/\nhandler.ts logs secrets.\n"),
    );
    assert!(
        claim_problems(&report).is_empty(),
        "{:?}",
        claim_problems(&report)
    );

    // The same word in our own prose is still refused, even beside an owned name.
    entries
        .get_mut("README.txt")
        .expect("readme")
        .extend_from_slice(b"\nThe compliance of src/compliance/handler.ts is shown.\n");
    let report = audit_zip(&rezip(&entries), None);
    let problems = claim_problems(&report);
    assert_eq!(
        problems.iter().filter(|p| p.file == "README.txt").count(),
        1,
        "{problems:?}"
    );
}

#[test]
fn the_owned_keys_are_read_at_any_depth_and_nothing_else_is() {
    let doc = json!({
        "provenance": { "client_name": "Compliance Partners", "repos": ["acme/a", "acme/b"] },
        "findings": [{ "path": "src/x.ts", "headline": "certified", "place_subject": "certify-lib" }],
        "tasks": [{ "steps": [{ "file": "lib/y.rs" }] }],
    });
    let mut names = super::framework_claims::owned_names(&doc);
    names.sort();
    assert_eq!(
        names,
        [
            "Compliance Partners",
            "acme/a",
            "acme/b",
            "certify-lib",
            // The folders of the paths are names too.
            "lib",
            "lib/y.rs",
            "src",
            "src/x.ts"
        ]
    );
    assert!(OWNED_KEYS.contains(&"client_name") && !OWNED_KEYS.contains(&"headline"));
}

#[test]
fn an_allowlisted_published_name_in_a_client_file_passes() {
    let mut entries = clean_entries();
    entries
        .get_mut("README.txt")
        .expect("readme")
        .extend_from_slice(b"\nSource: Rust API Guidelines, Casing conforms to RFC 430.\n");
    let report = audit_zip(&rezip(&entries), None);
    assert!(
        claim_problems(&report).is_empty(),
        "{:?}",
        claim_problems(&report)
    );
}

#[test]
fn the_pdf_only_route_refuses_a_contract_word_in_its_data() {
    let data = serde_json::to_string(&json!({ "headline": "Fully compliant." })).expect("json");
    let failure = check_pdf_data("acme", &data).expect_err("a contract word blocks the route");
    assert!(!claim_problems(&failure.report).is_empty());
    assert!(check_pdf_data("acme", "{\"headline\": \"clean\"}").is_ok());
}

#[test]
fn a_member_with_many_hits_reports_the_first_few_and_the_count() {
    let mut entries = clean_entries();
    let many = (0..12)
        .map(|i| format!("entry {i} is certified"))
        .collect::<Vec<_>>()
        .join("\n");
    entries.insert("README.txt".to_string(), many.into_bytes());
    let report = audit_zip(&rezip(&entries), None);
    let problems: Vec<_> = claim_problems(&report)
        .into_iter()
        .filter(|p| p.file == "README.txt")
        .collect();
    assert_eq!(problems.len(), 6, "five places and the count: {problems:?}");
    assert!(problems.iter().any(|p| p.location == "line 1"));
    assert!(problems
        .iter()
        .any(|p| p.message.contains("7 more") && p.message.contains("12 in all")));
}

#[test]
fn an_unreadable_registry_refuses_rather_than_passes() {
    let ctx = ClaimContext::with_registry(Err("broken".to_string()), &[]);
    let entries = clean_entries();
    let problems = super::framework_claims::archive_problems(
        &super::sweeps::Member::all(&entries),
        None,
        &BTreeMap::new(),
        &ctx,
        &super::sweeps::Sweeps::default(),
    );
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].message.contains("could not be checked"),
        "{problems:?}"
    );
}

#[test]
fn the_shipped_fixed_texts_hold_no_contract_word() {
    // The texts every client package carries whatever its rows: the PDF footer, the report
    // disclaimer, the model stage glossary entry.
    let template = include_str!("../../templates/audit_report.typ");
    let registry = camerata_rules::FrameworkRegistry::bundled().expect("registry");
    for line in template
        .lines()
        .filter(|l| l.contains("inspection report ("))
    {
        assert_eq!(
            camerata_rules::framework_claim_hits(line, &registry),
            Vec::new(),
            "{line}"
        );
    }
    for text in [
        crate::report_export::AUDIT_REPORT_DISCLAIMER,
        crate::report_export::AUDIT_REPORT_DISCLAIMER_MULTI,
    ] {
        assert_eq!(
            camerata_rules::framework_claim_hits(text, &registry),
            Vec::new(),
            "{text}"
        );
    }
}

#[test]
fn an_identifier_field_is_not_wording_but_the_same_word_in_a_label_is() {
    let mut entries = clean_entries();
    let mut doc: Value = serde_json::from_slice(&entries["json/inspection.json"]).expect("json");
    doc["tree"]["nodes"] = json!([{
        "id": "cat:arch-conformance",
        "parent": "cat:arch-conformance",
        "rule_id": "ORCH-CONFORMANCE-1",
        "label": "Architecture",
    }]);
    entries.insert(
        "json/inspection.json".to_string(),
        serde_json::to_vec_pretty(&doc).expect("json"),
    );
    entries
        .get_mut("csv/tickets.csv")
        .expect("tickets")
        .extend_from_slice(b"\"Architecture\"\n");
    let report = audit_zip(&rezip(&entries), None);
    assert!(
        claim_problems(&report).is_empty(),
        "{:?}",
        claim_problems(&report)
    );

    doc["tree"]["nodes"][0]["label"] = json!("Arch conformance");
    entries.insert(
        "json/inspection.json".to_string(),
        serde_json::to_vec_pretty(&doc).expect("json"),
    );
    let report = audit_zip(&rezip(&entries), None);
    let problems = claim_problems(&report);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(problems[0].location, "$.tree.nodes[0].label");
    for (name, is_id) in [
        ("id", true),
        ("parent", true),
        ("rule_id", true),
        ("Group id", true),
        ("Parent group id", true),
        ("Fix ids", true),
        ("label", false),
        ("headline", false),
        ("idea", false),
        ("valid", false),
    ] {
        assert_eq!(
            super::framework_claims::is_identifier_field(name),
            is_id,
            "{name}"
        );
    }
}

/// A client name that ends with a contract word excuses that word up to its last letter.
#[test]
fn a_client_name_that_ends_with_a_contract_word_is_not_a_claim() {
    let ctx = ClaimContext::new(&["Acme Certified".to_string()]);
    assert!(
        text_problems("README.txt", "Prepared for Acme Certified.", &ctx).is_empty(),
        "the client's own name"
    );
    assert_eq!(
        text_problems("README.txt", "Prepared for Acme. It is certified.", &ctx).len(),
        1,
        "the word in our own sentence is still refused"
    );
}

/// Only a client name that holds a contract word excuses anything. "Certi fied Labs" holds none,
/// though with its spaces removed it reads as our own "Certified Labs".
#[test]
fn a_client_name_without_a_contract_word_excuses_nothing() {
    let ctx = ClaimContext::new(&["Certi fied Labs".to_string()]);
    let problems = text_problems("README.txt", "This is Certified Labs work.", &ctx);
    assert_eq!(problems.len(), 1, "{problems:?}");
}

/// A name held as an object under an owned key (a repo listed with its fields) is read too, and
/// only the strings under owned keys are names.
#[test]
fn an_owned_name_held_in_an_object_is_read() {
    let doc = json!({
        "provenance": { "client_name": "Example Client Ltd" },
        "repos": [{ "name": "acme/certified-api", "branch": "main" }],
        "summary": { "headline": "Certified Co" },
    });
    assert_eq!(
        owned_names(&doc),
        ["Example Client Ltd", "acme/certified-api", "main"]
    );
}

/// The names of several documents, together, sorted and once each; a document that is not JSON
/// gives none.
#[test]
fn the_names_of_several_documents_are_read_together() {
    let names = owned_names_of(&[
        br#"{"provenance":{"client_name":"Example Client Ltd"},"repo":"acme/certified-api"}"#,
        b"not json",
        br#"{"findings":[{"repo":"acme/certified-api","path":"src/a.ts"}]}"#,
    ]);
    assert_eq!(
        names,
        [
            "Example Client Ltd",
            "acme/certified-api",
            "src",
            "src/a.ts"
        ]
    );
}

fn locations(problems: &[Problem]) -> Vec<String> {
    problems.iter().map(|p| p.location.clone()).collect()
}

/// A plain text hit names its line, counted from one.
#[test]
fn a_hit_in_plain_text_names_its_line() {
    let problems = text_problems(
        "README.txt",
        "One.\nTwo.\nIt is certified.\n",
        &ClaimContext::new(&[]),
    );
    assert_eq!(locations(&problems), ["line 3"]);
}

/// Up to five hits of one word are each named; only a sixth adds the line counting the rest.
#[test]
fn the_rest_line_comes_only_past_the_cap() {
    let ctx = ClaimContext::new(&[]);
    let five = "It is certified.\n".repeat(5);
    let problems = text_problems("README.txt", &five, &ctx);
    assert_eq!(problems.len(), 5, "{problems:?}");
    assert!(problems
        .iter()
        .all(|p| p.location != "(the rest of the file)"));

    let six = "It is certified.\n".repeat(6);
    let problems = text_problems("README.txt", &six, &ctx);
    assert_eq!(problems.len(), 6, "{problems:?}");
    assert_eq!(problems[5].location, "(the rest of the file)");
    assert!(problems[5].message.contains("1 more forms"), "{problems:?}");
}

/// In a CSV, an id column, a quoted code column and the code inside a cell that holds JSON are
/// the client's own text; a word in our own column is refused.
#[test]
fn a_csv_skips_ids_quoted_code_and_code_inside_a_json_cell() {
    let ctx = ClaimContext::new(&[]);
    let csv = "site_id,snippet,headline,detail\n\
               acme-certified-1,if (user.certified) {},Secrets are logged.,\"{\"\"snippet\"\":\"\"user.certified\"\",\"\"note\"\":\"\"kept\"\"}\"\n\
               acme-certified-2,user.certified = true,Keys are kept.,\"[{\"\"snippet\"\":\"\"certified\"\"}]\"\n";
    assert_eq!(
        locations(&csv_problems("csv/tickets.csv", csv.as_bytes(), &ctx)),
        Vec::<String>::new()
    );

    let ours = csv.replace("Keys are kept.", "It is certified.");
    assert_eq!(
        locations(&csv_problems("csv/tickets.csv", ours.as_bytes(), &ctx)),
        ["row 2, column \"headline\""]
    );
}

/// A workbook sheet with a quoted code column and an id column under a header in the top rows.
/// The cells under those headers are the client's own; the header text itself is read, and only
/// the top three rows hold headers (a cell reading "ids" lower down hides nothing).
fn a_workbook_with_quoted_code() -> Vec<u8> {
    let mut book = rust_xlsxwriter::Workbook::new();
    let sheet = book.add_worksheet();
    sheet.set_name("Problems").expect("a sheet name");
    let rows: &[&[&str]] = &[
        &["Headline", "Code seen", "Rule id", "Certified id"],
        &[
            "Secrets are logged.",
            "if (user.certified) {}",
            "ACME-CERTIFIED-1",
            "",
        ],
        &[
            "Keys are kept.",
            "user.certified = true",
            "ACME-CERTIFIED-2",
            "",
        ],
        &["ids", "", "", ""],
        &["", "", "", ""],
        &["It is certified.", "", "", ""],
    ];
    for (r, row) in rows.iter().enumerate() {
        for (c, text) in row.iter().enumerate() {
            if !text.is_empty() {
                sheet
                    .write_string(r as u32, c as u16, *text)
                    .expect("a cell");
            }
        }
    }
    book.save_to_buffer().expect("a workbook")
}

#[test]
fn a_workbook_skips_the_cells_under_a_quoted_code_or_id_header_and_nothing_else() {
    let problems = xlsx_problems(
        "acme.xlsx",
        &a_workbook_with_quoted_code(),
        &ClaimContext::new(&[]),
    );
    let mut at = locations(&problems);
    at.sort();
    assert_eq!(
        at,
        [
            "sheet \"Problems\" cell A6".to_string(),
            "sheet \"Problems\" cell D1".to_string(),
        ],
        "{problems:?}"
    );
}

/// The compiled PDF's text is read page by page; text that cannot be read refuses, and a stand-in
/// is not judged.
#[test]
fn the_pdf_is_read_page_by_page() {
    let ctx = ClaimContext::new(&[]);
    let pages = PdfText::Pages(vec![
        "A clean page.".to_string(),
        "It is certified.".to_string(),
    ]);
    assert_eq!(
        locations(&pdf_problems_of("acme.pdf", &pages, &ctx)),
        ["page 2"]
    );
    let unreadable = PdfText::Unreadable("no text layer".to_string());
    assert_eq!(
        locations(&pdf_problems_of("acme.pdf", &unreadable, &ctx)),
        ["PDF text"]
    );
    assert!(pdf_problems_of("acme.pdf", &PdfText::NotJudged, &ctx).is_empty());
}

// ── Engine-written and rule text a real package prints (#487 round 1) ─────────────────────────

/// A three-repo report: `findings` in `acme/a`, each of their rules run in all three repos,
/// clean in `acme/b` and judged not a problem in `acme/c`, so the Patterns across services row of
/// each rule keeps a violated, a clean and a not reviewed cell.
fn three_repo_report(findings: Vec<crate::onboard::Finding>) -> crate::onboard::ScanReport {
    use crate::scan_ledger::RuleTier;
    let repos = ["acme/a", "acme/b", "acme/c"];
    let mut r = scan_report();
    r.repos = repos.iter().map(ToString::to_string).collect();
    let template = r.provenance.audited_refs[0].clone();
    r.provenance.audited_refs = repos
        .iter()
        .map(|repo| crate::onboard::AuditedRef {
            repo: (*repo).to_string(),
            ..template.clone()
        })
        .collect();
    let rules: Vec<String> = findings.iter().map(|f| f.rule_id.clone()).collect();
    r.provenance.audited_rule_ids = rules.clone();
    for rule in &rules {
        r.ledger
            .record_rule("acme/a", rule, RuleTier::Semantic, true, None, 5, 1);
        r.ledger
            .record_rule("acme/b", rule, RuleTier::Semantic, true, None, 5, 0);
        r.ledger.note_not_a_problem_rule("acme/c", rule.clone());
        r.ledger
            .record_rule("acme/c", rule, RuleTier::Semantic, true, None, 5, 0);
    }
    r.findings = findings;
    r.refresh_patterns_across_services();
    r
}

fn finding_in_a(rule: &str) -> crate::onboard::Finding {
    crate::onboard::Finding {
        repo: "acme/a".to_string(),
        path: "src/db.rs".to_string(),
        line: 12,
        rule_id: rule.to_string(),
        severity: "medium".to_string(),
        snippet: "let x = 1;".to_string(),
        detail: "the rule is broken here".to_string(),
        ..crate::onboard::Finding::default()
    }
}

/// The Patterns across services cell of a rule judged not a problem in one repo says why it is
/// not reviewed; the package carrying it is released.
#[test]
fn a_patterns_row_with_a_judged_not_a_problem_cell_is_released() {
    let report = three_repo_report(vec![finding_in_a("SEC-NO-RAW-SQL-CONCAT-1")]);
    assert_eq!(report.patterns_across_services.rows.len(), 1);
    let released = match release(package_of(report, None, &client_options())) {
        Ok(released) => released,
        Err(ReleaseError::Blocked(failure)) => {
            panic!(
                "refused: {:?}",
                failure.report.problems().collect::<Vec<_>>()
            )
        }
        Err(other) => panic!("{other}"),
    };
    let entries = read_zip_entries(&released.bytes).expect("zip");
    let cells = super::archive::xlsx_cells(&entries[WORKBOOK]).expect("the workbook");
    assert!(
        cells.iter().any(|c| c
            .text
            .contains("judged the rule's wording unmet here but not a problem")),
        "anti-vacuity: the cell's reason is on the Patterns across services sheet"
    );
}

/// A package with a finding under SEC-NO-SENSITIVE-DATA-IN-LOGS-1 (its reworded text printed)
/// and one under ORCH-CONFORMANCE-1 (its id printed in rule lists, citations and the coverage
/// files), exported with the bundled corpus as the export routes do, is released: a contract
/// word inside a whole rule id of the bundled corpus is an identifier, not a claim.
#[tokio::test]
async fn findings_under_the_reworded_rules_and_orch_conformance_are_released() {
    let corpus =
        camerata_rules::load_corpus(std::path::Path::new(camerata_rules::DEFAULT_CORPUS_PATH))
            .await
            .expect("the bundled corpus loads");
    let mut report = scan_report();
    let rules = ["SEC-NO-SENSITIVE-DATA-IN-LOGS-1", "ORCH-CONFORMANCE-1"];
    report.findings = rules
        .iter()
        .map(|rule| crate::onboard::Finding {
            repo: "acme/portal".to_string(),
            ..finding_in_a(rule)
        })
        .collect();
    report.provenance.audited_rule_ids = rules.iter().map(ToString::to_string).collect();
    let released = match release(package_of(report, Some(&corpus), &client_options())) {
        Ok(released) => released,
        Err(ReleaseError::Blocked(failure)) => {
            panic!("refused: {:?}", claim_problems(&failure.report))
        }
        Err(other) => panic!("{other}"),
    };
    // Anti-vacuity: the id is printed, and so is the rule's own title from the corpus.
    let entries = read_zip_entries(&released.bytes).expect("zip");
    let coverage = String::from_utf8_lossy(&entries["json/coverage.json"]).into_owned();
    assert!(coverage.contains("ORCH-CONFORMANCE-1"), "{coverage}");
    let cells = super::archive::xlsx_cells(&entries[WORKBOOK]).expect("the workbook");
    assert!(cells.iter().any(|c| c
        .text
        .contains("Changes written by a coding agent are checked by a tool or a person")));
}

/// A group named after our own category `arch-conformance` prints that id in the findings files, the
/// workbook and the ticket labels: a whole occurrence of it is an identifier. The words written
/// as wording, and a longer token that only contains the id, are still refused.
#[test]
fn a_category_id_is_excused_as_a_whole_and_its_words_are_read() {
    let ctx = ClaimContext::new(&[]);
    let hits = |cell: &str| {
        let csv = format!("group,Notes\n{cell},kept\n");
        csv_problems("csv/all-findings.csv", csv.as_bytes(), &ctx).len()
    };
    for id in [
        "sub:ai/arch-conformance/2",
        "Model-named: arch-conformance",
        "arch-conformance",
    ] {
        assert_eq!(hits(id), 0, "{id}");
    }
    for wording in [
        "Arch conformance",
        "Full conformance",
        "arch-conformance-proven",
        "Model-named: arch-conformance and certified",
    ] {
        assert_eq!(hits(wording), 1, "{wording}");
    }
    let labels = "Title,Labels\nA ticket,\"camerata,arch-conformance\"\n";
    assert!(csv_problems("csv/tickets.csv", labels.as_bytes(), &ctx).is_empty());
}

/// In a ticket's Labels cell only a label that is a bundled rule id (in the lower case the ticket
/// writer gives it) is excused; any other label, and the same id written elsewhere in other
/// case, is read.
#[test]
fn a_rule_id_label_is_excused_and_every_other_label_is_read() {
    assert!(crate::xlsx_export::tickets::TICKET_HEADERS
        .contains(&super::framework_claims::TICKET_LABELS_HEADER));
    let ctx = ClaimContext::new(&[]);
    let csv = "Title,Labels\nA ticket,\"camerata,orch-conformance-1,certified\"\n";
    let problems = csv_problems("csv/tickets.csv", csv.as_bytes(), &ctx);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].message.contains("\"certified\""),
        "{problems:?}"
    );
    let csv = "Title,Labels\nA ticket,\"camerata,orch-conformance-1x\"\n";
    assert_eq!(
        csv_problems("csv/tickets.csv", csv.as_bytes(), &ctx).len(),
        1
    );
    let csv = "Title,Notes\nA ticket,orch-conformance-1\n";
    assert_eq!(
        csv_problems("csv/tickets.csv", csv.as_bytes(), &ctx).len(),
        1
    );
    let csv = "Title,Notes\nA ticket,ORCH-CONFORMANCE-1\n";
    assert!(csv_problems("csv/tickets.csv", csv.as_bytes(), &ctx).is_empty());
}

/// A repository called only a contract word (`compliance`) excuses the word in a name field (a
/// JSON string under an owned key, a cell under a name column, a text that is the name and
/// nothing else) and, in prose, only where the name is written in code form. Anywhere else in
/// prose it reads as the claim, so the refusal names the word, the name and the fix (PO ruling on
/// #487).
#[test]
fn a_name_that_is_only_a_contract_word_is_excused_in_name_fields_only() {
    use super::framework_claims::json_bytes_problems;
    let ctx = ClaimContext::new(&["compliance".to_string()]);
    let doc = json!({
        "repo": "compliance",
        "findings": [{ "repo": "compliance", "place": "compliance" }],
        "summary": "1 place in compliance",
    });
    let problems = json_bytes_problems("json/inspection.json", doc.to_string().as_bytes(), &ctx);
    assert_eq!(
        locations(&problems),
        ["$.summary"],
        "only the sentence is refused: {problems:?}"
    );
    let why = &problems[0].message;
    for part in [
        "\"compliance\"",
        "only a contract word",
        "excused in name fields, not in a sentence",
        "code form, `compliance`",
        "If the package wrote it, the app cannot change it",
    ] {
        assert!(why.contains(part), "the refusal says {part:?}: {why}");
    }

    let csv = "repo,Notes\ncompliance,see the compliance repo\n";
    let problems = csv_problems("csv/all-findings.csv", csv.as_bytes(), &ctx);
    assert_eq!(
        locations(&problems),
        ["row 1, column \"Notes\""],
        "{problems:?}"
    );

    for (text, refused) in [
        ("Fixed in `compliance` first.", false),
        ("Fixed in compliance first.", true),
        // Code form excuses the name, not a longer span that holds it.
        ("Run `compliance checks` first.", true),
        // The name is the client's spelling: another case is our own word.
        ("`Compliance`", true),
    ] {
        assert_eq!(
            !text_problems("README.txt", text, &ctx).is_empty(),
            refused,
            "{text:?}"
        );
    }
}

/// A name that holds a contract word and more besides is still excused wherever it is, as a whole
/// occurrence: `compliance-service` and `/api/compliance/` are not bare.
#[test]
fn a_name_that_only_contains_a_contract_word_is_excused_in_prose() {
    let ctx = ClaimContext::new(&[
        "acme/compliance-service".to_string(),
        "src/api/compliance/export.ts".to_string(),
    ]);
    let text = "See acme/compliance-service and src/api/compliance/export.ts.";
    assert!(text_problems("README.txt", text, &ctx).is_empty());
    assert_eq!(
        text_problems(
            "README.txt",
            "See acme/compliance-service for compliance.",
            &ctx
        )
        .len(),
        1,
        "the word outside the name is still refused"
    );
}

/// A client called only a contract word ("Compliance") is refused where the package names the
/// client in a sentence, and the refusal says to give the fuller name in the app; that name,
/// holding more than the word, is released.
#[test]
fn a_client_called_only_a_contract_word_is_refused_with_the_fix_in_the_app() {
    let mut options = client_options();
    options.client_name = "Compliance".to_string();
    let failure = failure_of(package_of(scan_report(), None, &options));
    let problems = claim_problems(&failure.report);
    assert!(!problems.is_empty());
    for p in problems
        .iter()
        .filter(|p| p.location != "(the rest of the file)")
    {
        assert!(
            p.message.contains("the client's name \"Compliance\"")
                && p.message
                    .contains("in the inspection's settings (Client name)")
                && p.message.contains("\"Compliance Ltd\""),
            "{p:?}"
        );
    }
    options.client_name = "Compliance Ltd".to_string();
    if let Err(ReleaseError::Blocked(failure)) = release(package_of(scan_report(), None, &options))
    {
        panic!(
            "refused: {:?}",
            failure.report.problems().collect::<Vec<_>>()
        );
    }
}

/// Found by the Typst experiment on PR 1055: a finding in `src/compliance/session_handler.rs` is
/// shown by its folder too ("src/compliance (1)" on the Fix plan sheet and in the PDF's folder
/// patterns). A folder of one of the client's paths is the client's own name, so the package is
/// released.
#[test]
fn a_finding_in_a_folder_named_with_a_contract_word_is_released() {
    let mut report = scan_report();
    report.findings[0].path = "src/compliance/session_handler.rs".to_string();
    report.findings[0].snippet = "log::info!(\"compliance token {}\", token);".to_string();
    if let Err(ReleaseError::Blocked(failure)) =
        release(package_of(report, None, &client_options()))
    {
        panic!(
            "refused: {:?}",
            failure.report.problems().collect::<Vec<_>>()
        );
    }
    let names = owned_names(&json!({ "path": "src/compliance/session_handler.rs" }));
    assert_eq!(
        names,
        ["src", "src/compliance", "src/compliance/session_handler.rs"],
        "a path's folders are the client's names too"
    );
}

/// A cell under a name column (repo, file, path or branch, case ignored) is a name field even
/// when it holds more than one name: the bare name `compliance` in "compliance, acme/web" under
/// Repository is excused, and the same cell under another column is refused.
#[test]
fn a_cell_under_a_name_column_is_a_name_field() {
    let ctx = ClaimContext::new(&["compliance".to_string()]);
    for header in ["Repository", "repo", "File", "Path", "Branch"] {
        let csv = format!("{header},Notes\n\"compliance, acme/web\",ok\n");
        assert!(
            csv_problems("csv/x.csv", csv.as_bytes(), &ctx).is_empty(),
            "{header}"
        );
    }
    let csv = "Notes,Repository\n\"compliance, acme/web\",acme/web\n";
    assert_eq!(
        locations(&csv_problems("csv/x.csv", csv.as_bytes(), &ctx)),
        ["row 1, column \"Notes\""]
    );
}

/// A JSON string under an owned key, or anywhere below one, is a name field even when it holds
/// more than the bare name; the same text under any other key is prose.
#[test]
fn a_string_under_an_owned_key_is_a_name_field_at_any_depth() {
    use super::framework_claims::json_bytes_problems;
    let ctx = ClaimContext::new(&["compliance".to_string()]);
    let doc = json!({
        "place_subject": "compliance, acme/web",
        "audited_refs": [{ "note": "compliance at abcdef1" }],
        "summary": "compliance, acme/web",
    });
    let problems = json_bytes_problems("json/inspection.json", doc.to_string().as_bytes(), &ctx);
    assert_eq!(locations(&problems), ["$.summary"], "{problems:?}");
}

/// The client's name is read wherever `client_name` sits, inside arrays too.
#[test]
fn the_client_name_is_read_inside_arrays() {
    use super::framework_claims::client_names;
    let doc = json!({
        "reports": [{ "client_name": "Compliance" }, { "client_name": "Example Client Ltd" }],
    });
    assert_eq!(client_names(&doc), ["Compliance", "Example Client Ltd"]);
}
