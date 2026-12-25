#![allow(clippy::unwrap_used)]
//! Every rule of the library takes the whole path (#1789): it can be chosen, a reviewer's finding
//! about it keeps its id, the finding stands in the rule's area in Review, it can be decided, and
//! the package shows it in the same area with that decision. One inspection holds a finding of
//! every rule, so a rule that somebody adds is tested without a change here. No model is asked: the
//! reviewer's reply is written by the test and read by the code that reads a model's reply.
//!
//! The finished ZIP needs the program that makes its PDF. The test builds the package's workbook,
//! data files and the data the PDF is printed from, which need nothing.

use std::collections::{BTreeMap, HashMap, HashSet};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_api_types::areas::{self, Area};
use camerata_server::ai_audit::parse_ai_findings;
use camerata_server::inspections::{InspectionEntry, InspectionKind};
use camerata_server::onboard::ScanReport;
use camerata_server::release_gate::xlsx_sheet_grid;
use camerata_server::report_export::{build_report_json, ReportOptions, ReviewedReport};
use camerata_server::xlsx_export::{build_json_exports, build_workbook};
use camerata_server::{router, AppState};
use serde_json::{json, Value};
use tower::ServiceExt;

#[path = "common/seen_members.rs"]
mod seen_members;

const REPO: &str = "acme/app";

async fn call(app: &axum::Router, method: &str, uri: &str, body: Option<Value>) -> Value {
    let body = match body {
        Some(b) => Body::from(
            seen_members::with_seen_members(app, uri, b)
                .await
                .to_string(),
        ),
        None => Body::empty(),
    };
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(body)
        .unwrap();
    let reply = app.clone().oneshot(request).await.unwrap();
    let status = reply.status();
    let bytes = http_body_util::BodyExt::collect(reply.into_body());
    let bytes = bytes.await.unwrap().to_bytes();
    let text = String::from_utf8_lossy(&bytes);
    assert_eq!(status, StatusCode::OK, "{method} {uri}: {text}");
    serde_json::from_slice(&bytes).unwrap()
}

/// The rows of every area on the review screen: rule id to area and site key.
async fn on_screen(app: &axum::Router, base: &str) -> BTreeMap<String, (String, Value)> {
    let tree = call(app, "GET", &format!("{base}/review/tree"), None).await;
    let nodes = tree["nodes"].as_array().unwrap();
    let mut out = BTreeMap::new();
    for root in nodes.iter().filter(|n| n["level"] == "category") {
        let id = root["id"].as_str().unwrap();
        let uri = format!("{base}/review/sites?node={id}&limit=500");
        let page = call(app, "GET", &uri, None).await;
        assert_eq!(page["next"], Value::Null, "one page holds {id}");
        let rows = page["rows"].as_array().unwrap();
        assert_eq!(json!(rows.len()), root["counts"]["sites"], "{id}");
        for row in rows {
            let rule = row["rule_id"].as_str().unwrap().to_string();
            let known = areas::of_node_id(id).unwrap_or_else(|| panic!("{id} is no area"));
            let shown = areas::label_of(known).to_string();
            assert_eq!(root["label"], json!(shown));
            let twice = out.insert(rule.clone(), (shown, row.clone()));
            assert!(twice.is_none(), "{rule} is shown twice");
        }
    }
    out
}

/// One finding of a rule as a reviewer reports it.
fn reported(rule: &camerata_rules::Rule, n: usize) -> Value {
    json!({
        "path": format!("src/part{n:03}/file.rs"),
        "line": 10 + n,
        "severity": "medium",
        "rule": rule.id_str(),
        "title": format!("Problem {n} in the app"),
        "code": format!("handle(request_{n})"),
        "detail": format!("The code of part {n} doesn't do what the rule asks for."),
        "captures": {},
    })
}

/// The area of each rule id in column `Area` of a worksheet.
fn areas_in_sheet(xlsx: &[u8], sheet: &str, rule_header: &str) -> Vec<(String, String)> {
    let grid = xlsx_sheet_grid(xlsx, sheet).unwrap_or_else(|e| panic!("{e}"));
    let header = grid
        .iter()
        .position(|r| r.iter().any(|c| c == "Area"))
        .unwrap_or_else(|| panic!("{sheet} has no Area column"));
    let column = |name: &str| {
        let at = grid[header].iter().position(|c| c == name);
        at.unwrap_or_else(|| panic!("{sheet} has no {name}: {:?}", grid[header]))
    };
    let (rule, area) = (column(rule_header), column("Area"));
    grid[header + 1..]
        .iter()
        .filter(|r| r.get(rule).is_some_and(|c| !c.is_empty()))
        .map(|r| (r[rule].clone(), r[area].clone()))
        .collect()
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_finding_of_every_rule_goes_from_the_reviewer_to_the_package_in_the_area_of_its_rule() {
    let library = camerata_rules::corpus_path();
    let corpus = camerata_rules::load_corpus(&library).await.unwrap();
    let without: Vec<&str> = corpus
        .iter()
        .filter(|r| r.area().is_none())
        .map(|r| r.id_str())
        .collect();
    assert!(without.is_empty(), "rules without an area: {without:?}");
    let area_of: BTreeMap<String, String> = corpus
        .iter()
        .map(|r| {
            (
                r.id_str().to_string(),
                areas::label_of(r.area()).to_string(),
            )
        })
        .collect();
    assert!(area_of.len() > 300, "{}", area_of.len());
    for area in Area::ALL {
        let named = area_of.values().any(|a| a == area.label());
        assert!(named, "no rule stands in {area:?}");
    }

    // Chosen: the app offers every rule, those of the languages an operator can switch off too.
    let _on = camerata_test_env::EnvGuard::set("CAMERATA_FEATURE_PARKED_LANGUAGES", "true");
    let offered = camerata_server::onboard::propose_corpus_rules(&[]).await;
    let offered: HashSet<String> = offered.into_iter().map(|r| r.id).collect();
    for rule in area_of.keys() {
        assert!(offered.contains(rule), "{rule} can't be chosen");
    }

    // Reported: the reviewer answers with a finding of each.
    let reply = json!({
        "findings": corpus.iter().enumerate().map(|(n, r)| reported(r, n)).collect::<Vec<_>>(),
        "proposed_rules": [],
        "needs_files": [],
    });
    let adopted: HashSet<String> = area_of.keys().cloned().collect();
    let (findings, _) = parse_ai_findings(REPO, &reply.to_string(), &adopted);
    assert_eq!(findings.len(), area_of.len(), "every finding is read");
    let mut report = ScanReport::gated(&[REPO.to_string()]);
    report.gated = false;
    report.code_lines = 40_000;
    report.provenance.started_at = "2026-11-02T10:00:00Z".to_string();
    report.provenance.finished_at = "2026-11-02T10:05:00Z".to_string();
    report.provenance.audited_rule_ids = area_of.keys().cloned().collect();
    report.findings = findings;

    // Shown: in Review, once, in the area of its rule.
    let state = AppState::seeded();
    let project = state
        .projects()
        .create("P", vec![REPO.to_string()])
        .unwrap();
    let entry = InspectionEntry::from_report(&project.id, report, InspectionKind::Full);
    let entry = state.inspections().append(entry).unwrap();
    let kept = state
        .inspections()
        .attach_rule_snapshot(&project.id, &corpus);
    assert!(kept.unwrap());
    let app = router(state.clone());
    let base = format!("/api/projects/{}", project.id);
    let shown = on_screen(&app, &base).await;
    for (rule, area) in &area_of {
        let (at, _) = shown.get(rule).unwrap_or_else(|| panic!("{rule} is lost"));
        assert_eq!(at, area, "{rule}");
    }
    assert_eq!(shown.len(), area_of.len());

    // Decided: each area as a group, then each finding that a group decision leaves out.
    let decisions = format!("{base}/decisions");
    for area in Area::ALL {
        let node = areas::node_id(Some(area));
        let body = json!({"scope": {"node": node}, "state": "confirmed", "reason": "Seen."});
        call(&app, "POST", &decisions, Some(body)).await;
    }
    for (_, row) in on_screen(&app, &base).await.into_values() {
        if row["decision"].is_null() {
            let key = &row["site_key"];
            let body = json!({
                "scope": "site", "key": key, "state": "confirmed", "reason": "Seen alone.",
            });
            call(&app, "POST", &decisions, Some(body)).await;
        }
    }
    let decided = on_screen(&app, &base).await;
    for (rule, (_, row)) in &decided {
        assert_eq!(row["decision"]["state"], "confirmed", "{rule}");
    }

    // In the package: the finding with its decision, in the same area everywhere.
    let effective = camerata_server::decisions::effective_dispositions(
        state.decisions(),
        &project.id,
        &HashMap::new(),
    );
    assert_eq!(effective.map.len(), area_of.len());
    let options = ReportOptions {
        client_name: "Example Client".to_string(),
        ..ReportOptions::default()
    };
    let reviewed = ReviewedReport::unreviewed(&entry.report.clone().seal(), &effective.map);
    let files = build_json_exports(&reviewed, Some(&corpus), &options).unwrap();
    let (_, findings) = files
        .iter()
        .find(|(n, _)| n.contains("all-findings"))
        .unwrap();
    let findings: Vec<Value> = serde_json::from_slice(findings).unwrap();
    let in_json: BTreeMap<String, &Value> = findings
        .iter()
        .map(|f| (f["rule_id"].as_str().unwrap().to_string(), f))
        .collect();
    let xlsx = build_workbook(&reviewed, Some(&corpus), &options).unwrap();
    let in_sheet: BTreeMap<_, _> = areas_in_sheet(&xlsx, "All problems", "Rule ids")
        .into_iter()
        .collect();
    let in_coverage: BTreeMap<_, _> = areas_in_sheet(&xlsx, "Rules checked", "Rule id")
        .into_iter()
        .collect();
    for (rule, area) in &area_of {
        let row = in_json
            .get(rule)
            .unwrap_or_else(|| panic!("{rule} is not in the data file"));
        assert_eq!(
            row["category"],
            json!(area),
            "{rule} in the data file: {row}"
        );
        assert_eq!(row["disposition_kind"], "Confirmed", "{rule}: {row}");
        assert_eq!(in_sheet.get(rule), Some(area), "{rule} in the workbook");
        assert_eq!(
            in_coverage.get(rule),
            Some(area),
            "{rule} in the coverage table"
        );
    }
    let pdf = serde_json::to_value(build_report_json(&reviewed, Some(&corpus), &options)).unwrap();
    let rows = pdf["scorecard"]["rows"].as_array().unwrap();
    let printed: Vec<&str> = rows
        .iter()
        .map(|r| r["category"].as_str().unwrap())
        .collect();
    let all: Vec<&str> = Area::ALL.iter().map(|a| a.label()).collect();
    let mut sorted = (printed.clone(), all.clone());
    sorted.0.sort_unstable();
    sorted.1.sort_unstable();
    assert_eq!(sorted.0, sorted.1, "the PDF's scorecard has the nine areas");
}
