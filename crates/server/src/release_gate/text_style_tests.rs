//! The gate's text-style check: a planted em dash, en dash or multiplication sign is refused in
//! every kind of client file, and a clean package passes. Built like the secrets tests: a real
//! package around a stand-in PDF, and the archive checks over a real zip.

use crate::client_text::ClientPaths;
use std::collections::BTreeMap;

use serde_json::{json, Value};

use super::sweeps::Member;
use super::tests::{
    internal_package, package, plant, rewrite_xlsx_part, rezip, typst_on_path, Surface,
};
use super::*;

const EM: &str = "\u{2014}";
const EN: &str = "\u{2013}";
const TIMES: &str = "\u{00D7}";

fn planted_text(character: &str) -> String {
    format!("Messages readable by everyone {character} the select policy")
}

fn style_problems(report: &GateReport) -> Vec<&Problem> {
    report
        .checks
        .iter()
        .filter(|o| o.check == CheckId::ClientTextStyle)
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

#[test]
fn a_clean_package_clears_the_text_style_check() {
    let released = release(package()).expect("a clean package must clear the gate");
    assert!(released.report.is_clean());
    assert!(
        released.report.check_names().contains(&"client text style"),
        "the check must be one of the checks that ran: {:?}",
        released.report.check_names()
    );
    assert!(style_problems(&released.report).is_empty());
}

#[test]
fn each_banned_character_planted_on_each_surface_is_refused_with_its_place() {
    for character in [EM, EN, TIMES] {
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
            (Surface::DatasetJson, "json/deviations.json", "$[0].detail"),
            (
                Surface::DatasetCsv,
                "csv/conventions.csv",
                "row 1, column \"detail\"",
            ),
            (
                Surface::XlsxSharedString,
                "acme-inspection-findings.xlsx",
                "shared string #",
            ),
            (Surface::Readme, "README.txt", "line "),
        ] {
            let mut pkg = package();
            plant_prose(&mut pkg, surface, &planted_text(character));
            let failure = failure_of(pkg);
            let problems = style_problems(&failure.report);
            let hit = problems
                .iter()
                .find(|p| p.file == file && p.location.starts_with(location))
                .unwrap_or_else(|| {
                    panic!(
                        "{surface:?} {character:?}: no problem at {file} {location}: {problems:?}"
                    )
                });
            assert!(
                hit.message.contains("U+"),
                "the message names the character: {}",
                hit.message
            );
            assert_eq!(
                hit.evidence.as_deref().map(|e| e.contains(character)),
                Some(true),
                "{surface:?}: the evidence shows the place: {hit:?}"
            );
        }
    }
}

/// An edit to one member of a released package.
type Edit = Box<dyn Fn(&mut BTreeMap<String, Vec<u8>>)>;

/// The released clean package's members, edited in one place and zipped again.
fn clean_entries() -> BTreeMap<String, Vec<u8>> {
    let released = release(package()).expect("clean");
    read_zip_entries(&released.bytes).expect("zip")
}

#[test]
fn an_audit_of_a_zip_refuses_a_banned_character_in_every_member_kind() {
    let cases: Vec<(&str, Edit)> = vec![
        (
            "README.txt",
            Box::new(|e| {
                let readme = e.get_mut("README.txt").expect("README");
                readme.extend_from_slice(format!("\nExtra: {}\n", planted_text(EM)).as_bytes());
            }),
        ),
        (
            "manifest.json",
            Box::new(|e| {
                let mut manifest: Value =
                    serde_json::from_slice(&e["manifest.json"]).expect("manifest");
                manifest["note"] = json!(planted_text(EM));
                e.insert(
                    "manifest.json".to_string(),
                    serde_json::to_vec_pretty(&manifest).expect("serializes"),
                );
            }),
        ),
        (
            "json/decisions.json",
            Box::new(|e| {
                e.insert(
                    "json/decisions.json".to_string(),
                    serde_json::to_vec(&json!({ "note": planted_text(EM) })).expect("serializes"),
                );
            }),
        ),
        (
            "csv/tickets.csv",
            Box::new(|e| {
                let csv = e.get_mut("csv/tickets.csv").expect("tickets");
                csv.extend_from_slice(format!("\"{}\"\n", planted_text(EM)).as_bytes());
            }),
        ),
        (
            "json/coverage.json",
            Box::new(|e| {
                e.insert(
                    "json/coverage.json".to_string(),
                    serde_json::to_vec(&json!([{ "title": planted_text(EM) }])).expect("json"),
                );
            }),
        ),
        (
            "acme-inspection-findings.xlsx",
            Box::new(|e| {
                let name = "acme-inspection-findings.xlsx";
                let escaped = planted_text(EM);
                let edited = rewrite_xlsx_part(&e[name], "xl/sharedStrings.xml", |xml| {
                    xml.replacen("</sst>", &format!("<si><t>{escaped}</t></si></sst>"), 1)
                });
                e.insert(name.to_string(), edited);
            }),
        ),
    ];
    for (file, edit) in cases {
        let mut entries = clean_entries();
        edit(&mut entries);
        let report = audit_zip(&rezip(&entries), None);
        let problems = style_problems(&report);
        assert!(
            problems.iter().any(|p| p.file == file),
            "{file}: no text-style problem: {problems:?}"
        );
    }
}

#[test]
fn an_audit_of_a_zip_refuses_a_banned_character_in_the_pdf_text() {
    let entries = clean_entries();
    let bytes = rezip(&entries);
    let clean = audit_zip(&bytes, Some("A clean page of text, with a: colon."));
    assert!(style_problems(&clean).is_empty());
    let report = audit_zip(&bytes, Some(&format!("Page one\n{}\n", planted_text(EN))));
    let problems = style_problems(&report);
    assert!(
        problems.iter().any(|p| p.file.ends_with(".pdf")),
        "no problem on the PDF: {problems:?}"
    );
}

#[test]
fn a_member_with_many_hits_reports_the_first_few_and_the_count() {
    let mut entries = clean_entries();
    let many = (0..40)
        .map(|i| format!("entry {i} {EM} text"))
        .collect::<Vec<_>>()
        .join("\n");
    entries.insert("README.txt".to_string(), many.into_bytes());
    let report = audit_zip(&rezip(&entries), None);
    let problems: Vec<_> = style_problems(&report)
        .into_iter()
        .filter(|p| p.file == "README.txt")
        .collect();
    assert_eq!(problems.len(), 6, "five places and the count: {problems:?}");
    assert!(problems
        .iter()
        .any(|p| p.message.contains("35 more") && p.message.contains("40 in all")));
}

#[test]
fn the_pdf_only_route_refuses_a_banned_character_in_its_data() {
    let data = serde_json::to_string(&json!({ "headline": planted_text(EM) })).expect("json");
    let failure = check_pdf_data("acme", &data).expect_err("a banned character blocks the route");
    assert!(!style_problems(&failure.report).is_empty());
    assert!(check_pdf_data("acme", "{\"headline\": \"clean\"}").is_ok());
}

#[tokio::test]
async fn a_compiled_pdf_with_a_banned_character_in_its_text_is_found() {
    if !typst_on_path() {
        eprintln!("skipping a_compiled_pdf_with_a_banned_character_in_its_text_is_found: no typst");
        return;
    }
    let clean = package();
    let clean_pdf = crate::report_export::compile_pdf_from_data(
        &crate::release_gate::ReleaseAssembly::for_tests(),
        &clean.data_json,
    )
    .await
    .expect("a clean package compiles");
    assert!(
        text_style::pdf_problems("report.pdf", &clean_pdf, &ClientPaths::default()).is_empty(),
        "the shipped template must carry none of the characters in what it renders"
    );
    // The confidentiality line is printed at the foot of every page, so a character in it is in
    // the rendered text.
    let mut data: Value = serde_json::from_str(&clean.data_json).expect("data parses");
    let line = data["confidentiality"]["line"]
        .as_str()
        .unwrap_or("")
        .to_string();
    data["confidentiality"]["line"] = json!(format!("{line} {}", planted_text(EM)));
    let dirty_pdf = crate::report_export::compile_pdf_from_data(
        &crate::release_gate::ReleaseAssembly::for_tests(),
        &data.to_string(),
    )
    .await
    .expect("compiles");
    let problems = text_style::pdf_problems("report.pdf", &dirty_pdf, &ClientPaths::default());
    assert!(
        problems.iter().any(|p| p.location.starts_with("page ")),
        "the extracted text carries the planted character: {problems:?}"
    );
}

// ---- the engine talking to itself in a headline -------------------------------------------------

#[test]
fn a_client_headline_that_opens_with_the_engines_own_note_is_refused() {
    for headline in [
        "This rule's own evaluation evidence reads \"x\", which appears to negate the rule.",
        "Borderline: the policy on messages is open.",
        "Needs review (uncited, no grounded citation found): Member documents are public.",
        "needs review: lower case counts too",
    ] {
        let mut pkg = package();
        let mut doc: Value = serde_json::from_slice(&pkg.findings_json).expect("parses");
        doc["findings"] = json!([{ "rule_id": "SEC-X-1", "headline": headline }]);
        pkg.findings_json = serde_json::to_vec_pretty(&doc).expect("serializes");
        let failure = failure_of(pkg);
        let problems = style_problems(&failure.report);
        assert!(
            problems
                .iter()
                .any(|p| p.file == "json/inspection.json" && p.location == "$.findings[0].headline"),
            "{headline}: {problems:?}"
        );
    }
}

#[test]
fn a_rule_id_standing_as_its_own_headline_is_refused() {
    let mut pkg = package();
    let mut data: Value = serde_json::from_str(&pkg.data_json).expect("data parses");
    data["a_group_added_tomorrow"] = json!({
        "rule_id": "AI-PUBLIC-STORAGE-BUCKET",
        "headline": "AI-PUBLIC-STORAGE-BUCKET: AI-PUBLIC-STORAGE-BUCKET (1 site)",
    });
    pkg.data_json = data.to_string();
    let failure = failure_of(pkg);
    let problems = style_problems(&failure.report);
    assert!(
        problems
            .iter()
            .any(|p| p.location.ends_with(".headline") && p.message.contains("rule id")),
        "{problems:?}"
    );
}

#[test]
fn a_plain_headline_passes() {
    let mut pkg = package();
    let mut doc: Value = serde_json::from_slice(&pkg.findings_json).expect("parses");
    doc["findings"] = json!([{ "rule_id": "SEC-X-1", "headline": "The messages table is readable by everyone." }]);
    pkg.findings_json = serde_json::to_vec_pretty(&doc).expect("serializes");
    let failure = failure_of(pkg);
    assert!(
        style_problems(&failure.report)
            .iter()
            .all(|p| !p.location.ends_with(".headline")),
        "a plain headline is not a text-style problem"
    );
}

// ---- "whole file", never "line 0" ---------------------------------------------------------------

#[test]
fn a_whole_file_problem_printed_as_line_zero_is_refused_in_every_kind_of_file() {
    for text in [
        "supabase-portal-fixture / .env.production, line 0",
        "`.env.production:0` is marked as an outlier",
        "SEC-NO-SECRET-FILE-1 @ .env.production:0",
    ] {
        for surface in [
            Surface::DataJson,
            Surface::FindingsJson,
            Surface::DatasetJson,
            Surface::DatasetCsv,
            Surface::XlsxSharedString,
            Surface::Readme,
        ] {
            let mut pkg = package();
            plant_prose(&mut pkg, surface, text);
            let failure = failure_of(pkg);
            let problems = style_problems(&failure.report);
            assert!(
                problems.iter().any(|p| p.message.contains("whole file")),
                "{surface:?} {text:?}: {problems:?}"
            );
        }
    }
}

#[test]
fn a_real_line_number_and_a_time_are_not_a_whole_file_problem() {
    for text in [
        "src/main.rs:10 and line 10 and line 01 and 10:05 and a 1:0 ratio",
        "baseline 0 and outline 0 are not places",
    ] {
        let mut pkg = package();
        plant(&mut pkg, Surface::Readme, text);
        let released = release(pkg);
        let report = match &released {
            Ok(z) => &z.report,
            Err(ReleaseError::Blocked(f)) => &f.report,
            Err(other) => panic!("{other}"),
        };
        let readme_problems: Vec<_> = style_problems(report)
            .into_iter()
            .filter(|p| p.file == "README.txt")
            .collect();
        assert!(readme_problems.is_empty(), "{text}: {readme_problems:?}");
    }
}

#[test]
fn an_internal_package_is_not_held_to_the_client_text_style() {
    // The operator's own review package carries engine notes and discarded rows verbatim; it is
    // not a client file. The same planted text refuses a client package.
    let mut internal = internal_package();
    plant(&mut internal, Surface::Readme, &planted_text(EM));
    let released = release_internal(internal).expect("an internal package is not a client file");
    assert!(style_problems(&released.report).is_empty());
    let mut client = package();
    plant(&mut client, Surface::Readme, &planted_text(EM));
    assert!(!style_problems(&failure_of(client).report).is_empty());
}

// ---- the client's own code is not ours to rewrite, so the gate does not scan it ------------------

fn code_with_a_dash() -> String {
    format!("a {{ margin:0; }} // {EM} the client's own comment")
}

#[test]
fn a_verbatim_code_field_is_not_held_to_the_text_style_in_json() {
    let code = code_with_a_dash();
    let doc = json!({ "findings": [{
        "detail": "plain",
        "snippet": code,
        "also_locations": [{ "snippet": code }]
    }]});
    assert!(
        text_style::json_problems("json/inspection.json", &doc, &ClientPaths::default()).is_empty()
    );
    // The same text in any other field is refused.
    let doc = json!({ "findings": [{ "detail": code }] });
    assert!(
        !text_style::json_problems("json/inspection.json", &doc, &ClientPaths::default())
            .is_empty()
    );
}

#[test]
fn a_verbatim_code_column_is_not_held_to_the_text_style_in_csv() {
    let code = code_with_a_dash();
    let csv_of = |header: [&str; 2], row: [&str; 2]| {
        let mut w = csv::Writer::from_writer(Vec::new());
        w.write_record(header).expect("header");
        w.write_record(row).expect("row");
        w.into_inner().expect("csv")
    };
    let clean = csv_of(["snippet", "detail"], [&code, "plain"]);
    assert!(
        text_style::csv_problems("csv/all-findings.csv", &clean, &ClientPaths::default())
            .is_empty()
    );
    let dirty = csv_of(["snippet", "detail"], ["plain", &code]);
    assert!(
        !text_style::csv_problems("csv/all-findings.csv", &dirty, &ClientPaths::default())
            .is_empty()
    );
}

#[test]
fn a_verbatim_code_column_is_not_held_to_the_text_style_in_the_workbook() {
    let code = code_with_a_dash();
    // Two columns, "Code seen" first and "Detail" second; `code_in` says which holds the code.
    let book = |code_under_code_seen: bool| {
        let mut wb = rust_xlsxwriter::Workbook::new();
        let ws = wb.add_worksheet();
        ws.write_string(0, 0, "Code seen").expect("header");
        ws.write_string(0, 1, "Detail").expect("header");
        let (first, second) = if code_under_code_seen {
            (code.as_str(), "plain")
        } else {
            ("plain", code.as_str())
        };
        ws.write_string(1, 0, first).expect("cell");
        ws.write_string(1, 1, second).expect("cell");
        wb.save_to_buffer().expect("workbook")
    };
    // In the code column the text is the client's; in another column it is ours.
    assert!(text_style::xlsx_problems("w.xlsx", &book(true), &ClientPaths::default()).is_empty());
    assert!(!text_style::xlsx_problems("w.xlsx", &book(false), &ClientPaths::default()).is_empty());
}

#[test]
fn only_a_tables_header_row_opens_a_verbatim_code_column_in_the_workbook() {
    let code = code_with_a_dash();
    // A term cell that reads "Code seen" far down a sheet (the Glossary defines that word) is not
    // a column header: the cells below it are our prose.
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet();
    ws.write_string(0, 0, "Term").expect("header");
    ws.write_string(1, 0, "Fix").expect("term");
    ws.write_string(20, 0, "Code seen").expect("term");
    ws.write_string(21, 0, code.as_str()).expect("cell");
    let glossary_like = wb.save_to_buffer().expect("workbook");
    assert!(
        !text_style::xlsx_problems("w.xlsx", &glossary_like, &ClientPaths::default()).is_empty()
    );
    // A header on the third row (All source rows opens with two lines of its own) still counts.
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet();
    ws.write_string(0, 0, "Raw record").expect("note");
    ws.write_string(2, 0, "Code seen").expect("header");
    ws.write_string(3, 0, code.as_str()).expect("cell");
    let source_rows = wb.save_to_buffer().expect("workbook");
    assert!(text_style::xlsx_problems("w.xlsx", &source_rows, &ClientPaths::default()).is_empty());
}

/// Plant `text` on a surface, in a field that is prose (a dataset's `snippet` is the client's code
/// and is not held to the text style, so the datasets get a `detail` here).
fn plant_prose(pkg: &mut ProductPackage, surface: Surface, text: &str) {
    let name = match surface {
        Surface::DatasetJson => "deviations",
        Surface::DatasetCsv => "conventions",
        other => return plant(pkg, other, text),
    };
    let json = serde_json::to_vec(&json!([{ "detail": text }])).expect("serializes");
    let mut writer = csv::Writer::from_writer(Vec::new());
    writer.write_record(["detail"]).expect("header");
    writer.write_record([text]).expect("row");
    let csv = writer.into_inner().expect("csv bytes");
    for (path, bytes) in pkg.datasets.iter_mut() {
        if *path == format!("json/{name}.json") {
            *bytes = json.clone();
        } else if *path == format!("csv/{name}.csv") {
            *bytes = csv.clone();
        }
    }
}

#[test]
fn css_with_a_zero_is_not_a_whole_file_problem() {
    let mut pkg = package();
    plant(
        &mut pkg,
        Surface::Readme,
        "a { margin:0; } and main.rs:10 and 1:0",
    );
    let report = match release(pkg) {
        Ok(z) => z.report,
        Err(ReleaseError::Blocked(f)) => f.report,
        Err(other) => panic!("{other}"),
    };
    let readme: Vec<_> = style_problems(&report)
        .into_iter()
        .filter(|p| p.file == "README.txt")
        .collect();
    assert!(readme.is_empty(), "{readme:?}");
}

/// Each kind of word that means something inside Camerata only, as a client met it.
const ENGINE_WORDS: [&str; 6] = [
    "Any visitor reads the orders (problem 4).",
    "Possible logging of a secret. [Grounded to SEC-X-1.]",
    "Unused import (found by eslint during this inspection; not yet part of the CI pipeline).",
    "Camerata.security.taint log secret js",
    "Nothing was found in non_github/orders.",
    "Built with Camerata 0.0.0.",
];

#[test]
fn each_word_of_the_engine_planted_on_each_surface_is_refused() {
    for word in ENGINE_WORDS {
        for (surface, file) in [
            (Surface::DataJson, "PDF data (data.json)"),
            (Surface::FindingsJson, "json/inspection.json"),
            (Surface::DatasetJson, "json/deviations.json"),
            (Surface::DatasetCsv, "csv/conventions.csv"),
            (Surface::XlsxSharedString, "acme-inspection-findings.xlsx"),
            (Surface::Readme, "README.txt"),
        ] {
            let mut pkg = package();
            plant_prose(&mut pkg, surface, word);
            let failure = failure_of(pkg);
            let problems = style_problems(&failure.report);
            assert!(
                problems.iter().any(|p| p.file == file),
                "{surface:?}: {word:?} is not refused: {problems:?}"
            );
        }
    }
}

/// Words about the client's own code and names of the client's own files never hold an export.
#[test]
fn the_clients_own_pipeline_and_file_names_are_not_words_of_the_engine() {
    for text in [
        "The browser tests are not yet part of the CI pipeline.",
        "The answer stands in exams/week 2 (problem 3).md.",
    ] {
        for surface in [
            Surface::DataJson,
            Surface::FindingsJson,
            Surface::DatasetCsv,
            Surface::XlsxSharedString,
            Surface::Readme,
        ] {
            let mut pkg = package();
            plant_prose(&mut pkg, surface, text);
            let report = match release(pkg) {
                Ok(z) => z.report,
                Err(ReleaseError::Blocked(f)) => f.report,
                Err(other) => panic!("{other}"),
            };
            let problems = style_problems(&report);
            assert!(problems.is_empty(), "{surface:?}: {text:?}: {problems:?}");
        }
    }
}

#[test]
fn code_marks_are_refused_where_nothing_sets_the_code() {
    let text = "Bind the value with `db.query(text, [name])` instead.";
    for (surface, refused) in [
        (Surface::DatasetJson, true),
        (Surface::DatasetCsv, true),
        // The template sets these as code.
        (Surface::DataJson, false),
    ] {
        let mut pkg = package();
        plant_prose(&mut pkg, surface, text);
        let report = match release(pkg) {
            Ok(z) => z.report,
            Err(ReleaseError::Blocked(f)) => f.report,
            Err(other) => panic!("{other}"),
        };
        let found = style_problems(&report)
            .iter()
            .any(|p| p.message.contains("backticks"));
        assert_eq!(found, refused, "{surface:?}: {:?}", style_problems(&report));
    }
}

#[test]
fn code_marks_in_a_cell_of_the_workbook_are_refused() {
    let mut pkg = package();
    pkg.xlsx = rewrite_xlsx_part(&pkg.xlsx, "xl/sharedStrings.xml", |xml| {
        assert!(xml.contains("<t>Problem</t>"), "anti-vacuity");
        xml.replace("<t>Problem</t>", "<t>Problem in `db.query`</t>")
    });
    let failure = failure_of(pkg);
    let problems = style_problems(&failure.report);
    assert!(
        problems
            .iter()
            .any(|p| p.location.starts_with("sheet") && p.message.contains("backticks")),
        "{problems:?}"
    );
}

/// The names come from the paths of the package's own JSON. A path that opens with one of its
/// repositories under our owner is our leak and no folder of the client's.
#[test]
fn the_names_of_a_package_are_the_paths_in_its_json() {
    let doc = json!({
        "repos": ["orders"],
        "findings": [
            {"repo": "orders", "path": "src/hw (problem 3)-old.rs", "detail": "a (problem 9)"},
            {"repo": "orders", "also_locations": [{"file": "non_github/a.rs"}]},
        ],
        "other": {"client_suppression_places": ["src/ex (problem 6):12"]},
    });
    let bytes = doc.to_string();
    let names = text_style::client_paths(&[bytes.as_bytes(), b"not json"]);
    let found = text_style::json_problems("json/inspection.json", &doc, &names);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].location.ends_with("detail"), "{found:?}");

    let leak = json!({"repo": "orders", "path": "non_github/orders/src/a.rs"});
    let names = text_style::client_paths(&[leak.to_string().as_bytes()]);
    assert!(names.is_empty());
    assert_eq!(
        text_style::json_problems("json/inspection.json", &leak, &names).len(),
        1
    );
}

/// A text searched in one file is not judged by it in the next when the names of the client's
/// files differ, whichever comes first.
#[test]
fn a_word_excused_by_the_names_of_one_file_is_still_found_with_the_names_of_another() {
    let text = "Look at src/hw (problem 3) of the course.";
    let (one, two) = (json!([text]).to_string(), json!([text, 1]).to_string());
    let (one, two) = (one.as_bytes(), two.as_bytes());
    let named = ClientPaths::of(["src/hw (problem 3)"]);
    let unnamed = ClientPaths::default();
    let found =
        |bytes, names: &ClientPaths| text_style::json_bytes_problems("a.json", bytes, names);
    let expected = found(one, &unnamed);
    assert_eq!(expected.len(), 1, "{expected:?}");
    let readings = reading::Readings::default();
    let members = [Member::new("one.json", one), Member::new("two.json", two)];
    for (first, second) in [(one, two), (two, one)] {
        let _pass = reading::Pass::over(&members.each_ref(), &readings);
        assert_eq!(found(first, &named), []);
        assert_eq!(found(second, &unnamed), expected);
        assert_eq!(found(first, &named), []);
    }
}

/// A kept answer stands for the names it was found with. When `json/inspection.json` names other
/// files in the next pass, the files that did not change are read again.
#[test]
fn an_answer_found_with_other_names_of_the_clients_files_is_not_taken() {
    let text = json!(["Look at src/hw (problem 3) of the course."]).to_string();
    let members = [Member::new("one.json", text.as_bytes())];
    let sweeps = sweeps::Sweeps::default();
    let found = |names: &ClientPaths| {
        text_style::archive_problems(&members, None, &BTreeMap::new(), names, &sweeps).len()
    };
    let named = ClientPaths::of(["src/hw (problem 3)"]);
    assert_eq!(found(&named), 0);
    assert_eq!(found(&ClientPaths::default()), 1);
    assert_eq!(found(&named), 0);
}
