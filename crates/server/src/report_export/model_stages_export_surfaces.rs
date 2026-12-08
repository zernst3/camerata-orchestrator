//! Test support for #584's before and after check: the three client surfaces of an export (the
//! PDF data, `json/inspection.json` and the workbook) reduced to plain JSON a test can compare
//! with the same export made by the build before the model stages list.
//!
//! The workbook is read as text: for every sheet, in sheet order, each row's cells as
//! `[column, text]` pairs (shared strings resolved, rich text runs joined). Row numbers are left
//! out, so a section inserted on the Start here sheet does not mark every row below it as changed.
//! What differs between any two exports of one run is replaced in all three surfaces: the time
//! (`<time>`), the commit of the build that exported (`<commit>`) and the default preparer
//! (`<prepared by>`, so the fixture names no one).

use std::collections::HashMap;
use std::io::Read as _;

use serde_json::{json, Value};

use crate::onboard::ScanReport;
use crate::report_export::{build_report_json, render_data_json, ReportOptions, ReviewedReport};

/// The three surfaces of `report`'s export, as the comparison reads them.
pub(crate) fn export_surfaces(report: &ScanReport) -> Value {
    export_surfaces_with(report, &HashMap::new(), None)
}

/// [`export_surfaces`] with the reviewer's dispositions and the rule corpus (#285's drift test
/// reads the sample inspection, which carries both).
pub(crate) fn export_surfaces_with(
    report: &ScanReport,
    dispositions: &HashMap<String, crate::report_export::DispositionWire>,
    corpus: Option<&camerata_rules::RuleSet>,
) -> Value {
    let sealed = report.clone().seal();
    let reviewed = ReviewedReport::unreviewed(&sealed, dispositions);
    let opts = ReportOptions::default();
    let pdf = build_report_json(&reviewed, corpus, &opts);
    let inspection =
        crate::xlsx_export::build_findings_export(&reviewed, corpus, &pdf, &HashMap::new());
    let pdf_data: Value =
        serde_json::from_str(&render_data_json(&pdf).expect("the PDF data renders"))
            .expect("the PDF data is JSON");
    let workbook =
        crate::xlsx_export::build_workbook(&reviewed, corpus, &opts).expect("the workbook builds");
    let surfaces = json!({
        "pdf": pdf_data,
        "inspection": serde_json::to_value(&inspection).expect("serializes"),
        "workbook": workbook_text(&workbook),
    });
    normalised(surfaces)
}

/// The export with what differs between any two exports of the same run replaced: the time it
/// was made, the commit of the build that made it, and the default preparer's name.
fn normalised(value: Value) -> Value {
    static TIME: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}(:\d{2}(\.\d+)?)?(Z|[+-]\d{2}:\d{2})?( UTC)?",
        )
        .expect("a valid pattern")
    });
    static COMMIT: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"\b[0-9a-f]{40}\b").expect("a valid pattern")
    });
    match value {
        Value::String(s) => {
            let s = TIME.replace_all(&s, "<time>");
            let s = COMMIT.replace_all(&s, "<commit>");
            Value::String(s.replace(crate::report_export::DEFAULT_PREPARED_BY, "<prepared by>"))
        }
        Value::Array(items) => Value::Array(items.into_iter().map(normalised).collect()),
        Value::Object(map) => {
            Value::Object(map.into_iter().map(|(k, v)| (k, normalised(v))).collect())
        }
        other => other,
    }
}

fn zip_text(bytes: &[u8], name: &str) -> Option<String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a zip");
    let mut file = archive.by_name(name).ok()?;
    let mut out = String::new();
    file.read_to_string(&mut out).expect("UTF-8");
    Some(out)
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Every `<t>` run inside `xml`, joined.
fn runs(xml: &str) -> String {
    let mut out = String::new();
    for piece in xml.split("<t").skip(1) {
        // `<t>`, `<t xml:space="preserve">`; not `<tableParts` and the like.
        let Some(rest) = piece.strip_prefix('>').or_else(|| {
            piece
                .starts_with(' ')
                .then(|| piece.find('>').map(|i| &piece[i + 1..]))
                .flatten()
        }) else {
            continue;
        };
        if let Some(end) = rest.find("</t>") {
            out.push_str(&unescape(&rest[..end]));
        }
    }
    out
}

/// `{sheet name: [[ [column, text], ... ] per row]}`, in sheet order.
fn workbook_text(bytes: &[u8]) -> Value {
    let workbook = zip_text(bytes, "xl/workbook.xml").expect("a workbook part");
    let names: Vec<String> = workbook
        .split("<sheet name=\"")
        .skip(1)
        .map(|c| unescape(&c[..c.find('"').expect("a quoted name")]))
        .collect();
    let pool: Vec<String> = zip_text(bytes, "xl/sharedStrings.xml")
        .unwrap_or_default()
        .split("<si>")
        .skip(1)
        .map(|si| runs(&si[..si.find("</si>").unwrap_or(si.len())]))
        .collect();
    let mut sheets = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let sheet = zip_text(bytes, &format!("xl/worksheets/sheet{}.xml", i + 1))
            .expect("every sheet has a part");
        let mut rows = Vec::new();
        for row in sheet.split("<row ").skip(1) {
            let row = &row[..row.find("</row>").unwrap_or(row.len())];
            let mut cells = Vec::new();
            for cell in row.split("<c r=\"").skip(1) {
                let column: String = cell.chars().take_while(char::is_ascii_uppercase).collect();
                let head_end = cell.find('>').unwrap_or(cell.len());
                let head = &cell[..head_end];
                let body = &cell[head_end..];
                let value = |body: &str| -> Option<String> {
                    let at = body.find("<v>")? + 3;
                    let end = body[at..].find("</v>")? + at;
                    Some(unescape(&body[at..end]))
                };
                let text = if head.contains("t=\"s\"") {
                    value(body)
                        .and_then(|v| v.parse::<usize>().ok())
                        .and_then(|i| pool.get(i).cloned())
                } else if head.contains("t=\"inlineStr\"") {
                    Some(runs(body))
                } else {
                    value(body)
                };
                if let Some(text) = text.filter(|t| !t.is_empty()) {
                    cells.push(json!([column, text]));
                }
            }
            rows.push(Value::Array(cells));
        }
        sheets.push(json!({ "name": name, "rows": rows }));
    }
    Value::Array(sheets)
}
