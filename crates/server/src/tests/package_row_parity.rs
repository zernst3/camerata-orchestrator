//! Every row of a made-up triaged project, compared between the review table and each file of the
//! package: the severity, the decision, the headline and the texts of the row are the same in
//! `json/inspection.json`, `json/all-findings.json`, `csv/all-findings.csv`, the workbook and the
//! data the PDF is made from.

use std::collections::{BTreeMap, HashMap};

use camerata_api_types::review_view::SiteRow;
use serde_json::{json, Value};

use super::triaged::{
    self, dependency, row, row_of_the_ai, triaged, Triaged, FLOOR_RULE, PLAIN_RULE, WORDED_RULE,
};
use crate::xlsx_export::vocabulary as v;

/// What the package's files hold, read back from the assembled package.
struct Files {
    /// Every row of the report the PDF is made from.
    pdf_source: Value,
    /// What the PDF's template prints of it.
    pdf_data: Value,
    inspection: Vec<Value>,
    all_findings: Vec<Value>,
    csv: Vec<BTreeMap<String, String>>,
    problems: Vec<BTreeMap<String, String>>,
}

/// The package the export route assembles for the project as it stands, before the PDF is compiled.
fn assembled(t: &Triaged) -> Files {
    let (report, _) = crate::exported_scan(&t.state, &t.project_id, None).expect("the inspection");
    let sealed = report.expect("the inspection");
    let decisions = t.state.decisions.active(&t.project_id);
    let sealed = sealed.seal_with_restored(&crate::decisions::restored_keys_of(&decisions));
    let rules = crate::export_rules::rules_for_export(&t.state, &t.project_id, &sealed)
        .unwrap_or_else(|_| panic!("the rules of the inspection"));
    let reviewed = crate::reviewed_for_export_of(
        &t.state,
        &t.project_id,
        &sealed,
        &HashMap::new(),
        None,
        None,
    )
    .expect("the reviewed report")
    .in_todays_words();
    let options = crate::report_export::ReportOptions {
        client_name: "Example Client Ltd".to_string(),
        ..Default::default()
    };
    let cover = crate::report_export::build_report_json(&reviewed, Some(&rules), &options);
    let data = crate::report_export::render_data_json(&cover).unwrap();
    let pdf_source = serde_json::to_value(&cover).unwrap();
    let package = crate::release_gate::assemble_package(
        &reviewed,
        Some(&rules),
        &options,
        "acme-inspection",
        (cover, data.clone(), b"%PDF-1.7 stand-in".to_vec()),
    )
    .expect("the package assembles");
    let dataset = |name: &str| -> Vec<u8> {
        package
            .datasets
            .iter()
            .find(|(path, _)| path == name)
            .unwrap_or_else(|| panic!("no {name}"))
            .1
            .clone()
    };
    let named = |rows: Vec<Vec<String>>| -> Vec<BTreeMap<String, String>> {
        rows[1..]
            .iter()
            .map(|r| rows[0].iter().cloned().zip(r.iter().cloned()).collect())
            .collect()
    };
    let csv_bytes = dataset("csv/all-findings.csv");
    let csv: Vec<Vec<String>> = csv::ReaderBuilder::new()
        .has_headers(false)
        .from_reader(csv_bytes.as_slice())
        .records()
        .map(|r| r.unwrap().iter().map(str::to_string).collect())
        .collect();
    let inspection: Value = serde_json::from_slice(&package.findings_json).unwrap();
    let problems = crate::release_gate::xlsx_sheet_grid(&package.xlsx, v::ALL_PROBLEMS).unwrap();
    Files {
        pdf_source,
        pdf_data: serde_json::from_str(&data).unwrap(),
        inspection: inspection["findings"].as_array().unwrap().clone(),
        all_findings: serde_json::from_slice(&dataset("json/all-findings.json")).unwrap(),
        csv: named(csv),
        problems: named(problems),
    }
}

/// Every object of the PDF's data that prints a headline at `path`.
fn printed_at<'a>(data: &'a Value, path: &str, out: &mut Vec<&'a Value>) {
    match data {
        Value::Object(map) => {
            if map.get("path").and_then(Value::as_str) == Some(path)
                && map.contains_key("headline")
                && map.contains_key("severity")
            {
                out.push(data);
            }
            map.values().for_each(|v| printed_at(v, path, out));
        }
        Value::Array(items) => items.iter().for_each(|v| printed_at(v, path, out)),
        _ => {}
    }
}

/// The words a decided row carries in the files, and an undecided one, which the reviewer may have
/// edited.
fn words_of(
    state: Option<camerata_api_types::decisions::DecisionState>,
    edited: bool,
) -> &'static str {
    use camerata_api_types::decisions::DecisionState as S;
    match state {
        None if edited => v::EDITED_NOT_DECIDED,
        None => v::NOT_INDIVIDUALLY_REVIEWED,
        Some(S::Confirmed) => "Confirmed by the reviewer",
        Some(S::TechDebtLater) => "Tech debt, planned (resolve later)",
        Some(S::TechDebtNow) => "Tech debt, resolve now",
        Some(other) => panic!("not in this project: {other:?}"),
    }
}

/// The row's title and explanation as one text: how the files write an explanation, and how a
/// headline goes on when its rule has no text of its own.
fn in_one(shown: &SiteRow) -> String {
    let title = shown.headline.trim_end_matches([':', '.']);
    format!("{title}: {}", shown.detail)
}

/// Whether a file's headline is the table's: the same title, alone or with the start of the same
/// explanation after it.
fn same_headline(printed: &str, shown: &SiteRow) -> bool {
    printed == shown.headline
        || (printed.starts_with(shown.headline.trim_end_matches([':', '.']))
            && in_one(shown).starts_with(printed.trim_end_matches('.')))
}

/// Whether a file's explanation is the table's, alone or after the same title.
fn same_detail(printed: &str, shown: &SiteRow) -> bool {
    printed == shown.detail || printed == in_one(shown)
}

/// The triaged project: decided and undecided rows, a raised one of an older inspection, edited
/// ones, two problems of one rule at one line, a rule with words of its own for the client, an unsure one, a text changed for the client.
async fn made_up_project() -> Triaged {
    let mut unsure = row(PLAIN_RULE, "src/unsure.rs", 9, "medium");
    unsure.needs_review = true;
    unsure.confidence = Some("needs-review".to_string());
    let t = triaged(vec![
        row(FLOOR_RULE, "src/raised.rs", 3, "medium"),
        row(FLOOR_RULE, "src/later.rs", 4, "high"),
        row(PLAIN_RULE, "src/edited.rs", 5, "medium"),
        row_of_the_ai(WORDED_RULE, "src/two.rs", 6, "medium"),
        row_of_the_ai(WORDED_RULE, "src/ai.rs", 11, "medium"),
        row(PLAIN_RULE, "src/open.rs", 7, "low"),
        row(PLAIN_RULE, "src/now.rs", 8, "low"),
        unsure,
        dependency("left-pad", "1.0.0", "CVE-2026-0001"),
    ])
    .reopened(|report| {
        for f in report["findings"].as_array_mut().unwrap() {
            if f["path"] == "src/raised.rs" {
                f["severity"] = json!("medium");
                if let Some(captures) = f["captures"].as_object_mut() {
                    captures.remove("severity_adjustments");
                    captures.remove("severity_raised_when_loaded");
                }
            }
        }
    });
    for (path, state) in [
        ("src/raised.rs", "confirmed"),
        ("src/later.rs", "tech_debt_later"),
        ("src/now.rs", "tech_debt_now"),
        ("src/unsure.rs", "confirmed"),
    ] {
        let key = t.row_at(path).await.site_key;
        t.decide(json!("site"), &key, state, "").await;
    }
    for (path, field, new) in [
        ("src/edited.rs", "severity", "low"),
        ("src/edited.rs", "headline", "A headline the reviewer wrote"),
        ("src/edited.rs", "detail", "What the reviewer saw there."),
        ("src/two.rs", "headline", "The first of two, renamed"),
    ] {
        let key = t.row_at(path).await.site_key;
        t.post(
            "/edits",
            json!({ "key": key, "field": field, "new": new, "reason": "as seen", "by": "reviewer" }),
        )
        .await;
    }
    t.post(
        "/added-findings",
        json!({
            "repo": triaged::REPO, "path": "src/two.rs", "line": 6, "rule_id": WORDED_RULE,
            "severity": "medium", "snippet": "load(\"src/two.rs\", 6)",
            "headline": "The second of two, added", "detail": "Seen beside the first.",
            "kind": { "kind": "defect" }, "reason": "missed", "by": "reviewer"
        }),
    )
    .await;
    let shown = t.row_at("src/open.rs").await.headline;
    t.post(
        "/client-texts",
        json!({ "texts": [{ "shown": shown, "new": "A headline for the client" }], "by": "reviewer" }),
    )
    .await;
    t
}

#[tokio::test]
async fn every_row_reads_the_same_in_the_table_and_in_every_file() {
    let t = made_up_project().await;
    let files = assembled(&t);
    let table = t.table().await;
    assert_eq!(table.len(), 10, "every row and the added one");

    let mut wrong: Vec<String> = Vec::new();
    let mut in_pdf = 0;
    for shown in &table {
        // The dependency advisories have files and a sheet of their own.
        if shown.rule_id == crate::dep_audit::DEP_AUDIT_RULE_ID {
            continue;
        }
        let at = format!("{}:{} {}", shown.path, shown.line, shown.headline);
        let mut check = |same: bool, file: &str, what: &str, row: String| {
            if !same {
                wrong.push(format!("{at}: another {what} in {file}: {row}"));
            }
        };
        // A row the reviewer wrote, or whose severity they set, is decided without a record.
        let decision = if shown.path == "src/edited.rs" {
            v::SEVERITY_SET_BY_REVIEWER
        } else if shown.headline == "The second of two, added" {
            v::ADDED_BY_REVIEWER
        } else {
            words_of(
                shown.decision.as_ref().map(|d| d.state.clone()),
                shown
                    .markers
                    .contains(&camerata_api_types::review_view::Marker::Edited),
            )
        };
        let id = crate::report_export::site_id(&shown.site_key);
        let of_json = |rows: &[Value]| -> Option<BTreeMap<String, String>> {
            let row = rows.iter().find(|r| r["site_id"] == id.as_str())?;
            let text = |(k, v): (&String, &Value)| Some((k.clone(), v.as_str()?.to_string()));
            Some(row.as_object()?.iter().filter_map(text).collect())
        };
        for (file, row) in [
            ("json/inspection.json", of_json(&files.inspection)),
            ("json/all-findings.json", of_json(&files.all_findings)),
            (
                "csv/all-findings.csv",
                files.csv.iter().find(|r| r["site_id"] == id).cloned(),
            ),
        ] {
            let Some(r) = row else {
                check(false, file, "set of rows", id.clone());
                continue;
            };
            let said = || format!("{r:?}");
            check(r["severity"] == shown.severity, file, "severity", said());
            check(
                same_headline(&r["headline"], shown),
                file,
                "headline",
                said(),
            );
            check(same_detail(&r["detail"], shown), file, "text", said());
            let decided = r["disposition_label"].starts_with(decision);
            check(decided, file, "decision", said());
        }

        let file = "the workbook";
        let place = files.problems.iter().find(|r| r[v::H_FILE] == shown.path);
        let r = place.unwrap_or_else(|| panic!("{at} is not on All problems"));
        let said = || format!("{r:?}");
        let severity = r[v::H_SEVERITY].to_lowercase() == shown.severity;
        check(severity, file, "severity", said());
        let title = shown.headline.trim_end_matches([':', '.']);
        check(r[v::H_PROBLEM].contains(title), file, "headline", said());
        let text = r[v::H_MORE_DETAIL].contains(&shown.detail);
        check(text, file, "text", said());
        let decided = r[v::H_DECISION_SO_FAR].to_lowercase();
        let decided = decided.contains(&decision.to_lowercase());
        check(decided, file, "decision", said());

        let same = |p: &&Value| {
            let has =
                |field: &str, same: &dyn Fn(&str) -> bool| p[field].as_str().is_some_and(same);
            has("headline", &|h| same_headline(h, shown))
                && has("severity", &|s| s.eq_ignore_ascii_case(&shown.severity))
        };
        let mut rows = Vec::new();
        printed_at(&files.pdf_source, &shown.path, &mut rows);
        let held = rows.iter().any(same);
        check(held, "the PDF's source", "row", format!("{rows:?}"));
        // The PDF itself prints the first problems alone: a row it does print is the table's.
        let mut rows = Vec::new();
        printed_at(&files.pdf_data, &shown.path, &mut rows);
        in_pdf += rows.iter().filter(|p| same(p)).count();
        let alone = table.iter().filter(|r| r.path == shown.path).count() == 1;
        let held = !alone || rows.iter().all(same);
        check(held, "the PDF's data", "row", format!("{rows:?}"));
    }
    assert!(in_pdf > 0, "the PDF prints a row of the table");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
