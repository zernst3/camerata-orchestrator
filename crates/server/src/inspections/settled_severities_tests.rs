//! The store settles the rules' severities wherever it holds an inspection and its rules.

use super::*;
use crate::inspections::InspectionKind;
use crate::onboard::Finding;
use camerata_api_types::audit::FindingKind;

fn rules() -> camerata_rules::RuleSet {
    let mut rule = camerata_rules::bare_rule("FLOOR-1", "test-fixture");
    rule.min_severity = Some("high".to_string());
    let mut set = camerata_rules::RuleSet::default();
    set.push(rule);
    set
}

fn report() -> ScanReport {
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.gated = false;
    report.findings = vec![Finding {
        repo: "acme/app".to_string(),
        path: "src/a.rs".to_string(),
        line: 3,
        rule_id: "FLOOR-1".to_string(),
        severity: "medium".to_string(),
        kind: Some(FindingKind::Defect),
        ..Finding::default()
    }];
    report
}

fn entry() -> InspectionEntry {
    InspectionEntry::from_report("p", report(), InspectionKind::Full)
}

fn severity(store: &InspectionStore) -> String {
    store.latest("p").unwrap().report.findings[0]
        .severity
        .clone()
}

/// A file as an older build left it: the rules kept, the row below their minimum.
fn older_file(dir: &std::path::Path) {
    let store = InspectionStore::at(dir.to_path_buf());
    let (digest, bytes) = rule_snapshot::encode(&rules());
    store.keep_rule_snapshot(&digest, &bytes).unwrap();
    store.append(entry()).unwrap();
    let file = store.file_for("p").unwrap();
    let mut saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    saved["entries"][0]["rule_digest"] = digest.into();
    assert_eq!(
        saved["entries"][0]["report"]["findings"][0]["severity"],
        "medium"
    );
    std::fs::write(&file, saved.to_string()).unwrap();
}

#[test]
fn opening_the_store_settles_an_older_file_and_saves_it_once() {
    let dir = tempfile::tempdir().unwrap();
    older_file(dir.path());
    let store = InspectionStore::at(dir.path().to_path_buf());
    assert_eq!(severity(&store), "high");
    let file = store.file_for("p").unwrap();
    let first = std::fs::read(&file).unwrap();
    assert!(String::from_utf8_lossy(&first).contains("severity_raised_when_loaded"));
    let again = InspectionStore::at(dir.path().to_path_buf());
    assert_eq!(severity(&again), "high");
    assert_eq!(std::fs::read(&file).unwrap(), first, "not written again");
}

#[test]
fn rules_kept_later_and_a_replaced_report_are_settled_too() {
    let store = InspectionStore::new();
    let id = store.append(entry()).unwrap().id;
    assert_eq!(severity(&store), "medium", "no rules are known yet");
    store.attach_rule_snapshot("p", &rules()).unwrap();
    assert_eq!(severity(&store), "high");
    store.replace_report(&id, report()).unwrap();
    assert_eq!(severity(&store), "high");
    store.update_latest_report("p", report()).unwrap();
    assert_eq!(severity(&store), "high");
}

/// Rules that do not verify settle nothing: the export refuses with the reason.
#[test]
fn damaged_rules_settle_nothing() {
    let dir = tempfile::tempdir().unwrap();
    older_file(dir.path());
    let (digest, _) = rule_snapshot::encode(&rules());
    let store = InspectionStore::new();
    let kept = InspectionStore::at(dir.path().join("none"))
        .rule_snapshot_path(&digest)
        .unwrap();
    let real = dir
        .path()
        .join("rule-snapshots")
        .join(kept.file_name().unwrap());
    std::fs::write(real, b"damaged").unwrap();
    drop(store);
    assert_eq!(
        severity(&InspectionStore::at(dir.path().to_path_buf())),
        "medium"
    );
}
