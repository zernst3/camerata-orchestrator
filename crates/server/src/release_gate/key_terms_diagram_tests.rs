//! The Key terms diagram (#743): the PDF's Key terms page and the top of the Glossary sheet draw
//! how a Task, its Fixes, their problems and each problem's place nest, with the package's own
//! counts, and the release gate holds both to its recount. Real packages built through
//! `assemble_package` around a stand-in PDF, like the gate's other tests. Synthetic rows only.

use std::collections::BTreeMap;

use serde_json::Value;

use super::consistency::{counts_problems, package_stem};
use super::counts_tests::{entries_of, messages, package_for};
use super::tests::{mixed_package, rewrite_xlsx_part, scan_report};
use crate::report_export::AuditReportJson;
use crate::xlsx_export::vocabulary as v;

type Entries = BTreeMap<String, Vec<u8>>;

fn xlsx_name(entries: &Entries) -> String {
    camerata_api_types::package_paths::workbook_name(
        &package_stem(entries).expect("the package has one PDF"),
    )
}

/// The diagram as the PDF data carries it, read as JSON (what the template reads).
fn pdf_diagram(report: &AuditReportJson) -> Value {
    serde_json::to_value(report).expect("the PDF data serializes")["key_terms_diagram"].clone()
}

fn number(value: &Value) -> usize {
    value
        .as_u64()
        .unwrap_or_else(|| panic!("{value:?} is not a count")) as usize
}

/// The terms of the diagram's boxes in reading order, each box before the boxes inside it.
fn flattened(b: &Value, depth: usize, out: &mut Vec<(usize, String)>) {
    out.push((depth, b["term"].as_str().unwrap_or_default().to_string()));
    for inner in b["inside"].as_array().into_iter().flatten() {
        flattened(inner, depth + 1, out);
    }
}

#[test]
fn the_pdf_data_carries_the_diagram_counts_equal_to_the_cover() {
    let (_, report) = entries_of(mixed_package());
    let c = &report.counts;
    let stats = &report.cover.stats;
    let cover_tasks = stats.critical + stats.high + stats.medium + stats.low;
    assert!(
        cover_tasks >= 2,
        "anti-vacuity: the cover states {cover_tasks} Tasks"
    );
    assert!(c.problems.total > c.fixes.to_do, "anti-vacuity: {c:?}");

    let diagram = pdf_diagram(&report);
    assert!(
        diagram.is_object(),
        "the PDF data has no key_terms_diagram: {diagram:?}"
    );
    let counts = &diagram["counts"];
    assert_eq!(number(&counts["tasks"]), cover_tasks, "{diagram:?}");
    assert_eq!(number(&counts["tasks"]), c.tasks.total, "{diagram:?}");
    assert_eq!(number(&counts["fixes"]), c.fixes.to_do, "{diagram:?}");
    assert_eq!(number(&counts["problems"]), c.problems.total, "{diagram:?}");
    assert_eq!(
        diagram["counts_line"],
        format!(
            "This report: {} {} covering {} Fixes. It has {} problems in all, not counting dependency advisories.",
            c.tasks.total,
            v::TASKS,
            c.fixes.to_do,
            c.problems.total
        ),
    );

    // The boxes: one Task holding two Fixes (the same change in two repos), each Fix holding its
    // problems, each problem at one place. Rules are not boxes.
    let mut boxes = Vec::new();
    flattened(&diagram["diagram"], 0, &mut boxes);
    let terms: Vec<(usize, &str)> = boxes.iter().map(|(d, t)| (*d, t.as_str())).collect();
    assert_eq!(
        terms,
        vec![
            (0, v::TASK),
            (1, v::H_FIX),
            (2, v::H_PROBLEM),
            (3, v::TERM_PLACE),
            (2, v::H_PROBLEM),
            (3, v::TERM_PLACE),
            (1, v::H_FIX),
            (2, v::H_PROBLEM),
            (3, v::TERM_PLACE),
        ],
    );
    assert!(!terms.iter().any(|(_, t)| *t == v::H_RULE), "{terms:?}");
    // The diagram draws key terms only, and names them for the template to set beside it.
    let key: Vec<&str> = v::key_terms().into_iter().map(|(t, _)| t).collect();
    let drawn: Vec<&str> = diagram["terms"]
        .as_array()
        .expect("the terms the diagram draws")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(drawn, vec![v::TASK, v::H_FIX, v::H_PROBLEM, v::TERM_PLACE]);
    for t in &drawn {
        assert!(key.contains(t), "{t:?} is drawn and is not a key term");
    }
    assert_eq!(diagram["rules_line"], v::KEY_TERMS_DIAGRAM_RULES_LINE);
    assert_eq!(diagram["shape_line"], v::KEY_TERMS_DIAGRAM_SHAPE_LINE);
}

#[test]
fn the_glossary_sheet_draws_the_diagram_above_the_key_terms_with_the_same_counts() {
    let (entries, report) = entries_of(mixed_package());
    let grid =
        super::archive::xlsx_sheet_grid(&entries[&xlsx_name(&entries)], v::GLOSSARY).unwrap();
    let diagram = pdf_diagram(&report);

    // The first row under the header is the diagram's heading, with the PDF's counts sentence.
    let heading = grid.get(1).expect("the Glossary has rows");
    assert_eq!(heading[0], v::KEY_TERMS_DIAGRAM, "{grid:?}");
    assert_eq!(
        heading[1],
        crate::report_export::counts_prose::key_terms_diagram_line(&report.counts)
    );
    assert_eq!(Value::from(heading[1].as_str()), diagram["counts_line"]);

    // Then the PDF's boxes in the same order, each naming the diagram, then its two lines.
    let mut boxes = Vec::new();
    flattened(&diagram["diagram"], 0, &mut boxes);
    let drawn: Vec<&Vec<String>> = grid
        .iter()
        .skip(2)
        .take_while(|row| row.get(2).is_some_and(|c| c == v::KEY_TERMS_DIAGRAM))
        .collect();
    assert_eq!(drawn.len(), boxes.len() + 2, "{grid:?}");
    // Each box is set in under the box that holds it, by the same step at each level.
    let step = v::KEY_TERMS_DIAGRAM_STEP;
    for (row, (depth, term)) in drawn.iter().zip(&boxes) {
        assert_eq!(row[0], format!("{}{term}", step.repeat(*depth)), "{row:?}");
    }
    assert_eq!(drawn[boxes.len()][1], v::KEY_TERMS_DIAGRAM_RULES_LINE);
    assert_eq!(drawn[boxes.len() + 1][1], v::KEY_TERMS_DIAGRAM_SHAPE_LINE);

    // The Key terms block follows the picture.
    let key_terms_at = grid
        .iter()
        .position(|row| row.first().is_some_and(|c| c == v::KEY_TERMS))
        .expect("the Key terms heading");
    assert_eq!(key_terms_at, 2 + drawn.len(), "{grid:?}");

    // Start here counts the Glossary's rows, the picture's included.
    let start =
        super::archive::xlsx_sheet_grid(&entries[&xlsx_name(&entries)], v::START_HERE).unwrap();
    let said = start
        .iter()
        .find(|row| row.first().is_some_and(|c| c == v::GLOSSARY))
        .and_then(|row| row.get(2))
        .and_then(|t| t.parse::<f64>().ok())
        .expect("Start here counts the Glossary rows") as usize;
    let rows = grid.len() - 1;
    assert_eq!(
        said, rows,
        "Start here states {said} Glossary rows; it has {rows}"
    );
}

#[test]
fn a_one_task_package_states_the_singular() {
    let (entries, report) = entries_of(package_for(scan_report()));
    assert_eq!(report.counts.tasks.total, 1, "anti-vacuity");
    assert_eq!(report.counts.fixes.to_do, 1, "anti-vacuity");
    assert_eq!(report.counts.problems.total, 1, "anti-vacuity");
    let one = format!(
        "This report: 1 {} covering 1 Fix. It has 1 problem in all, not counting dependency advisories.",
        v::TASK
    );
    assert_eq!(pdf_diagram(&report)["counts_line"], one);
    let grid =
        super::archive::xlsx_sheet_grid(&entries[&xlsx_name(&entries)], v::GLOSSARY).unwrap();
    assert!(
        grid.iter()
            .any(|row| row.first().is_some_and(|c| c == v::KEY_TERMS_DIAGRAM) && row[1] == one),
        "{grid:?}"
    );
    // And none of anything reads as plural.
    assert_eq!(
        crate::report_export::counts_prose::key_terms_diagram_line(
            &crate::report_export::ReportCounts::default()
        ),
        format!(
            "This report: 0 {} covering 0 Fixes. It has 0 problems in all, not counting dependency advisories.",
            v::TASKS
        ),
    );
}

#[test]
fn the_gate_refuses_a_pdf_diagram_count_that_differs_from_the_cover() {
    let (entries, mut report) = entries_of(package_for(scan_report()));
    assert!(
        counts_problems(&entries, &report).is_empty(),
        "anti-vacuity"
    );
    report.key_terms_diagram.counts.fixes += 1;
    report.key_terms_diagram.counts_line = report
        .key_terms_diagram
        .counts_line
        .replacen("1 Fix.", "2 Fixes.", 1);
    let problems = counts_problems(&entries, &report);
    let text = messages(&problems);
    assert!(
        problems.iter().any(|p| p.file == "PDF data"
            && p.location == "key_terms_diagram.counts.fixes"
            && p.message == "the Key terms diagram states 2 and the counts give 1"),
        "{text}"
    );
    assert!(
        problems.iter().any(|p| p.file == "PDF data"
            && p.location == "key_terms_diagram.counts_line"
            && p.message.contains("2 Fixes")),
        "{text}"
    );
}

#[test]
fn the_gate_refuses_a_glossary_diagram_count_that_differs_from_the_cover() {
    let (mut entries, report) = entries_of(package_for(scan_report()));
    let name = xlsx_name(&entries);
    let one = format!(
        "This report: 1 {} covering 1 Fix. It has 1 problem in all, not counting dependency advisories.",
        v::TASK
    );
    let two = format!(
        "This report: 2 {} covering 1 Fix. It has 1 problem in all, not counting dependency advisories.",
        v::TASKS
    );
    entries.insert(
        name.clone(),
        rewrite_xlsx_part(&entries[&name], "xl/sharedStrings.xml", |xml| {
            assert!(
                xml.contains(&one),
                "anti-vacuity: the Glossary states {one:?}"
            );
            xml.replace(&one, &two)
        }),
    );
    let problems = counts_problems(&entries, &report);
    let location = format!("sheet \"{}\" {}", v::GLOSSARY, v::KEY_TERMS_DIAGRAM);
    assert!(
        problems.iter().any(|p| p.file == name
            && p.location == location
            && p.message.contains(&two)
            && p.message.contains(&one)),
        "{}",
        messages(&problems)
    );
}

#[test]
fn the_gate_refuses_a_glossary_with_no_diagram() {
    let (mut entries, report) = entries_of(package_for(scan_report()));
    let name = xlsx_name(&entries);
    entries.insert(
        name.clone(),
        rewrite_xlsx_part(&entries[&name], "xl/sharedStrings.xml", |xml| {
            assert!(xml.contains(v::KEY_TERMS_DIAGRAM), "anti-vacuity");
            xml.replace(v::KEY_TERMS_DIAGRAM, "A picture")
        }),
    );
    let problems = counts_problems(&entries, &report);
    assert!(
        problems.iter().any(|p| p.file == name
            && p.message.contains("has no")
            && p.message.contains(v::KEY_TERMS_DIAGRAM)),
        "{}",
        messages(&problems)
    );
}

/// The sentence is also held to the recount by its own numbers, apart from the formatter that
/// prints it: a formatter that read the wrong field would print and expect the same wrong number.
const NUMBERS_PROBLEM: &str =
    "the sentence states the numbers [1, 1, 7] and the counts give [1, 1, 1]";

#[test]
fn the_gate_reads_the_numbers_of_the_pdf_sentence_apart_from_the_formatter() {
    let (entries, mut report) = entries_of(package_for(scan_report()));
    assert_eq!(
        (
            report.counts.tasks.total,
            report.counts.fixes.to_do,
            report.counts.problems.total
        ),
        (1, 1, 1),
        "anti-vacuity"
    );
    // Only the sentence carries a wrong number; the three counts beside it are right.
    report.key_terms_diagram.counts_line =
        report
            .key_terms_diagram
            .counts_line
            .replacen("1 problem", "7 problems", 1);
    let problems = counts_problems(&entries, &report);
    assert!(
        problems.iter().any(|p| p.file == "PDF data"
            && p.location == "key_terms_diagram.counts_line"
            && p.message.contains(NUMBERS_PROBLEM)),
        "{}",
        messages(&problems)
    );
}

#[test]
fn the_gate_reads_the_numbers_of_the_glossary_sentence_apart_from_the_formatter() {
    let (mut entries, report) = entries_of(package_for(scan_report()));
    let name = xlsx_name(&entries);
    entries.insert(
        name.clone(),
        rewrite_xlsx_part(&entries[&name], "xl/sharedStrings.xml", |xml| {
            assert!(xml.contains("1 problem in all"), "anti-vacuity");
            xml.replace("1 problem in all", "7 problems in all")
        }),
    );
    let problems = counts_problems(&entries, &report);
    let location = format!("sheet \"{}\" {}", v::GLOSSARY, v::KEY_TERMS_DIAGRAM);
    assert!(
        problems.iter().any(|p| p.file == name
            && p.location == location
            && p.message.contains(NUMBERS_PROBLEM)),
        "{}",
        messages(&problems)
    );
}
