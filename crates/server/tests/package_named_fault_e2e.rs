#![allow(clippy::unwrap_used)]
//! A fault that a rule with several accepted ways names itself reads the same in the review table,
//! its counts and the client package: under the rule, a defect, at its own severity. Every test
//! drives the server's own routes over a made-up project on disk and reads the package back.

#[path = "common/triaged.rs"]
mod triaged;

use camerata_api_types::audit::{
    CensusPlace, FindingKind, OptionCensus, RuleConvention, StandardSource, StandardState,
};
use serde_json::{json, Value};
use triaged::{inspection_json, json_row, row_of_the_ai, sheet, text_of, triaged_with, Triaged};

/// The rule of these tests: a minimum severity of high, and two accepted ways in this inspection. A
/// place that only uses another way than the standard is medium at the most, whatever that minimum.
const RULE: &str = triaged::FLOOR_RULE;
const NAMED: &str = "src/named.rs";
const OTHER_WAY: &str = "src/other_way.rs";

/// Two accepted ways, both places use the one that is not the rule's default.
fn two_ways() -> RuleConvention {
    let way = |id: &str, label: &str, places: Vec<CensusPlace>| OptionCensus {
        option_id: id.to_string(),
        label: label.to_string(),
        count: Some(places.len()),
        places,
        ..OptionCensus::default()
    };
    let at = |path: &str, line| CensusPlace {
        path: path.to_string(),
        line,
        text: format!("load(\"{path}\", {line})"),
        checked: true,
        ..CensusPlace::default()
    };
    RuleConvention {
        repo: triaged::REPO.to_string(),
        rule_id: RULE.to_string(),
        default_option_id: Some("at-entry".to_string()),
        judged_option_id: Some("at-entry".to_string()),
        places_recorded: true,
        options: vec![
            way("at-entry", "Checked where it comes in", Vec::new()),
            way(
                "by-caller",
                "Checked by the caller",
                vec![at(NAMED, 4), at(OTHER_WAY, 5)],
            ),
        ],
        standard: StandardState {
            option_id: Some("at-entry".to_string()),
            source: StandardSource::RuleDefault,
            ..StandardState::default()
        },
        ..RuleConvention::default()
    }
}

/// A saved inspection with a fault of `severity` that the rule names and, elsewhere, a place that only uses another way.
fn a_named_fault_and_another_way(severity: &str) -> Triaged {
    let mut named = row_of_the_ai(RULE, NAMED, 4, severity);
    named
        .captures
        .insert("finder-named-fault".to_string(), RULE.to_string());
    let other = row_of_the_ai(RULE, OTHER_WAY, 5, "medium");
    triaged_with(vec![named, other], |report| {
        report.conventions = vec![two_ways()];
        camerata_server::conventions::tag(&mut report.findings, &mut report.conventions);
    })
}

/// The reviewer chooses the way neither place uses.
async fn choose_the_way_nobody_uses(t: &Triaged) {
    t.post(
        "/standards",
        json!({
            "repo": triaged::REPO, "rule_id": RULE,
            "choice": { "accept": { "option_id": "at-entry" } }, "reason": "one place to look"
        }),
    )
    .await;
}

/// What a reader sees of a row: its file and line, rule, severity, kind and title.
#[derive(Debug, PartialEq)]
struct Read {
    at: (String, u64),
    rule: String,
    severity: String,
    kind: &'static str,
    title: String,
}

/// The rows of the review table, the named fault first.
async fn in_the_table(t: &Triaged) -> Vec<Read> {
    let mut read: Vec<Read> = t
        .table()
        .await
        .into_iter()
        .map(|r| Read {
            at: (r.path, r.line as u64),
            rule: r.rule_id,
            severity: r.severity,
            kind: match r.kind {
                Some(FindingKind::Defect) => "defect",
                Some(FindingKind::Deviation(_)) => "deviation",
                other => panic!("neither a fault nor a departure: {other:?}"),
            },
            title: r.headline,
        })
        .collect();
    read.sort_by(|a, b| a.at.cmp(&b.at));
    read
}

/// The table, its counts and every file of the package say the same of both rows: the named fault
/// is a defect at `severity`, the place that only uses another way a departure at medium.
async fn reads_the_same_everywhere(t: &Triaged, severity: &str) {
    let table = in_the_table(t).await;
    let seen: Vec<_> = table
        .iter()
        .map(|r| {
            (
                r.at.0.as_str(),
                r.rule.as_str(),
                r.severity.as_str(),
                r.kind,
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            (NAMED, RULE, severity, "defect"),
            (OTHER_WAY, RULE, "medium", "deviation"),
        ],
        "the table"
    );

    let files = t.package().await.unwrap();
    let data = inspection_json(&files);
    let grid = sheet(&files, "All problems");
    let cell = |row: &[String], head: &str| {
        let at = grid[0].iter().position(|c| c == head).unwrap();
        row[at].clone()
    };
    let csv = text_of(&files, "csv/all-findings.csv");
    let datasets: Value = serde_json::from_slice(&files["json/all-findings.json"]).unwrap();
    for r in &table {
        let (path, line) = &r.at;
        let row = json_row(&files, path);
        assert_eq!(row["line"], *line, "{path}");
        assert_eq!(row["rule_id"], *r.rule, "{path}");
        assert_eq!(row["severity"], *r.severity, "{path}");
        assert_eq!(row["kind"], r.kind, "{path}");
        // The package's title goes on with the explanation, the table's is its beginning.
        assert!(
            row["headline"].as_str().unwrap().starts_with(&r.title),
            "{row}"
        );

        let shown = grid.iter().find(|c| cell(c, "File") == *path).unwrap();
        assert_eq!(cell(shown, "Severity").to_lowercase(), r.severity, "{path}");
        assert_eq!(cell(shown, "Rule ids"), r.rule, "{path}");
        assert_eq!(cell(shown, "Kind"), r.kind, "{path}");
        assert!(cell(shown, "Problem").starts_with(&r.title), "{shown:?}");

        let line = csv.lines().find(|l| l.contains(path.as_str())).unwrap();
        assert!(
            line.to_lowercase().contains(&r.severity) && line.contains(r.kind),
            "{line}"
        );
        assert!(datasets.to_string().contains(path.as_str()), "{path}");
    }

    let counts = &data["counts"];
    assert_eq!(counts["rows"]["problem"], table.len(), "{counts}");
    for level in ["critical", "high", "medium", "low"] {
        let of_the_table = table.iter().filter(|r| r.severity == level).count();
        assert_eq!(
            counts["problems"]["by_severity"][level], of_the_table,
            "{level}: {counts}"
        );
    }
    let tree = t.get("/review/tree").await;
    let of_the_rule = tree["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == format!("rule:{RULE}"))
        .unwrap();
    assert_eq!(of_the_rule["counts"]["sites"], table.len());
}

/// The site key of the row at `path`.
async fn key_at(t: &Triaged, path: &str) -> String {
    t.row_at(path).await.site_key
}

/// Before the reviewer chooses a way and after it, also when the choice is one the named fault's
/// place departs from: the fault keeps its severity, is no departure, and what was decided about it
/// before the choice still counts, because the choice did not raise it.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_named_fault_reads_the_same_in_the_table_the_counts_and_the_package() {
    for severity in ["high", "critical"] {
        let t = a_named_fault_and_another_way(severity);
        let key = key_at(&t, NAMED).await;
        let waiting: Vec<String> = t.gate().await.held.into_iter().map(|h| h.key).collect();
        assert_eq!(waiting, [key.as_str()], "only the {severity} fault waits");
        t.decide(json!("site"), &key, "confirmed", "read it").await;
        reads_the_same_everywhere(&t, severity).await;

        choose_the_way_nobody_uses(&t).await;
        assert!(t.gate().await.held.is_empty(), "decided at {severity}");
        reads_the_same_everywhere(&t, severity).await;
    }
}

/// An older build saved both rows at medium. On loading, the rule's minimum raises the named fault
/// and not the departure. The fault is marked as raised, so a decision its group got at medium does
/// not count for it, and the package says what the table says.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_named_fault_saved_too_low_is_raised_on_loading_and_the_departure_beside_it_is_not() {
    let t = a_named_fault_and_another_way("high");
    let group = t.row_at(NAMED).await.group_path[2].clone();
    let decide_the_group = |t: Triaged| {
        let node = json!({ "node": group });
        async move {
            t.decide(node, "", "tech_debt_later", "later").await;
            t
        }
    };
    let t = decide_the_group(t).await;
    assert!(t.gate().await.held.is_empty(), "decided with its group");
    // Decisions and raises are kept in whole seconds.
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    let t = t.reopened(|report| {
        for f in report["findings"].as_array_mut().unwrap() {
            f["severity"] = json!("medium");
            f["captures"]
                .as_object_mut()
                .unwrap()
                .remove("severity_adjustments");
        }
    });

    let held: Vec<String> = t.gate().await.held.into_iter().map(|h| h.key).collect();
    assert_eq!(held, [key_at(&t, NAMED).await], "only the raised fault");
    let refused = t.package().await.unwrap_err();
    assert!(
        refused.contains("Its severity was raised after it was decided with its group"),
        "{refused}"
    );
    let t = decide_the_group(t).await;
    assert!(t.gate().await.held.is_empty(), "decided as high");
    reads_the_same_everywhere(&t, "high").await;
}
