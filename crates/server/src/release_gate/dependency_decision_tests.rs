//! A dependency advisory the reviewer decided about (#1691): one accepted as a risk is no change
//! to make, so it drives no Fix, no Task and no ticket; one planned for later is Later; and every
//! surface that lists the advisory says the decision. Synthetic rows only.

use std::collections::HashMap;

use super::counts_tests::{entries_of, package_with_dispositions};
use super::tasks_tests::{advisory, column, inspection, sheet, tickets};
use super::*;
use crate::report_export::{finding_key, DispositionWire};
use crate::xlsx_export::vocabulary as v;

const REPO: &str = "acme/core";
const LOCK: &str = "package-lock.json";
const REASON: &str = "The package is only used by the build.";

type Entries = std::collections::BTreeMap<String, Vec<u8>>;

/// The released package of one repository with `rows`: (package, severity, decision).
fn released(rows: &[(&str, &str, Option<&str>)]) -> (Entries, AuditReportJson) {
    let mut report = super::tests::scan_report();
    report.repos = vec![REPO.to_string()];
    report.findings = rows
        .iter()
        .map(|(package, severity, _)| advisory(REPO, LOCK, package, severity))
        .collect();
    report.assign_site_keys();
    crate::dep_upgrade_groups::settle_dependency_upgrades(&mut report, &[]);
    let dispositions: HashMap<String, DispositionWire> = report
        .findings
        .iter()
        .filter_map(|f| {
            let (_, _, decision) = rows
                .iter()
                .find(|(package, _, _)| f.snippet.starts_with(&format!("{package}@")))?;
            Some((
                finding_key(f),
                DispositionWire {
                    state: (*decision)?.to_string(),
                    reason: REASON.to_string(),
                    bucket: "later".to_string(),
                    confirmed_by_client: true,
                },
            ))
        })
        .collect();
    entries_of(package_with_dispositions(report, &dispositions))
}

fn dependency<'a>(rows: &'a [serde_json::Value], package: &str) -> &'a serde_json::Value {
    rows.iter()
        .find(|r| r["package"].as_str().unwrap().starts_with(package))
        .unwrap()
}

fn dependencies(entries: &Entries) -> Vec<serde_json::Value> {
    serde_json::from_slice(&entries["json/dependencies.json"]).unwrap()
}

#[test]
fn an_accepted_advisory_is_on_no_task_no_ticket_and_no_fix_plan() {
    let (entries, report) = released(&[("lodash", "high", Some("Ignored"))]);
    assert_eq!(
        inspection(&entries)["tasks"].as_array().unwrap().len(),
        0,
        "Tasks"
    );
    assert_eq!(tickets(&entries).len(), 0, "csv/tickets.csv");
    assert!(
        column(&sheet(&entries, v::FIX_PLAN), v::H_FIX_ID)
            .iter()
            .all(|id| !id.contains("DEP-AUDIT")),
        "Fix plan"
    );
    assert!(report.tasks.groups.iter().all(|g| g.lines.is_empty()));
    assert!(
        report.dependency_snapshot.upgrades.is_empty(),
        "{:?}",
        report.dependency_snapshot.upgrades
    );
}

#[test]
fn an_advisory_planned_for_later_is_later() {
    let (entries, _) = released(&[("lodash", "high", Some("TechDebt"))]);
    let doc = inspection(&entries);
    let tasks = doc["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 1, "it is still a change to make");
    assert_eq!(
        column(&sheet(&entries, v::TASKS), v::H_FIX_ORDER),
        vec![v::fix_class_label(crate::review_tree::FixClass::Order(
            crate::review_tree::FixOrder::Later
        ))]
    );
}

#[test]
fn an_accepted_advisory_beside_an_open_one_is_not_counted_with_it() {
    let (entries, report) = released(&[
        ("lodash", "critical", Some("Ignored")),
        ("qs", "medium", None),
    ]);
    let doc = inspection(&entries);
    let tasks = doc["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(
        tasks[0]["severity"], "medium",
        "the accepted advisory does not drive the severity"
    );
    let all = tickets(&entries);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0]["Places"], "1");
    assert!(!all[0]["Place list"].contains("lodash"), "{:?}", all[0]);
    // The advisory itself stays in the report.
    assert_eq!(report.dependency_snapshot.rows.len(), 2);
    assert_eq!(dependencies(&entries).len(), 2);
}

/// Two advisories of one package are one upgrade: it closes the one still open.
#[test]
fn an_upgrade_counts_only_the_advisories_still_to_fix() {
    let mut report = super::tests::scan_report();
    report.repos = vec![REPO.to_string()];
    let mut one = advisory(REPO, LOCK, "lodash", "high");
    let mut two = one.clone();
    one.detail = "GHSA-one affects lodash@1.0.0".to_string();
    two.detail = "GHSA-two affects lodash@1.0.0".to_string();
    for (f, id) in [(&mut one, "GHSA-one"), (&mut two, "GHSA-two")] {
        f.captures.insert("advisory".into(), id.into());
        f.captures
            .insert("osv_fixed_version".into(), "2.0.0".into());
    }
    report.findings = vec![one, two];
    report.assign_site_keys();
    crate::dep_upgrade_groups::settle_dependency_upgrades(&mut report, &[]);
    let accepted = HashMap::from([(
        finding_key(&report.findings[0]),
        DispositionWire {
            state: "Ignored".to_string(),
            reason: REASON.to_string(),
            bucket: String::new(),
            confirmed_by_client: true,
        },
    )]);
    let (_, json) = entries_of(package_with_dispositions(report, &accepted));
    let line = json.dependency_snapshot.upgrades.join("\n");
    assert!(line.contains("closes 1 advisory"), "{line}");
}

#[test]
fn every_list_of_advisories_says_the_decision() {
    let (entries, report) = released(&[
        ("lodash", "high", Some("Ignored")),
        ("minimist", "medium", Some("TechDebt")),
        ("qs", "medium", None),
    ]);
    let rows = dependencies(&entries);
    assert_eq!(dependency(&rows, "lodash")["disposition_kind"], "Ignored");
    assert!(dependency(&rows, "lodash")["disposition_label"]
        .as_str()
        .unwrap()
        .contains(REASON));
    assert_eq!(
        dependency(&rows, "minimist")["disposition_kind"],
        "TechDebtLater"
    );
    assert_eq!(
        dependency(&rows, "qs")["disposition_kind"],
        v::NOT_INDIVIDUALLY_REVIEWED,
        "an advisory nobody decided says so"
    );
    let grid = sheet(&entries, v::DEPENDENCIES);
    let packages = column(&grid, v::H_PACKAGE);
    let decisions = column(&grid, v::H_DECISION_SO_FAR);
    for (package, decision) in packages.iter().zip(&decisions) {
        let says = match package.as_str() {
            p if p.starts_with("qs") => {
                assert!(
                    decision.starts_with(v::NOT_INDIVIDUALLY_REVIEWED),
                    "{decision}"
                );
                continue;
            }
            p if p.starts_with("minimist") => "resolve later",
            _ => REASON,
        };
        assert!(decision.contains(says), "{package}: {decision}");
    }
    let data: serde_json::Value =
        serde_json::from_str(&crate::report_export::render_data_json(&report).unwrap()).unwrap();
    let worst = data["dependency_snapshot"]["worst"].as_array().unwrap();
    let accepted = worst
        .iter()
        .find(|r| r["package"].as_str().unwrap().starts_with("lodash"))
        .unwrap();
    assert!(
        accepted["decision"]
            .as_str()
            .is_some_and(|d| d.contains(REASON)),
        "the PDF's Dependencies section: {accepted}"
    );
}
