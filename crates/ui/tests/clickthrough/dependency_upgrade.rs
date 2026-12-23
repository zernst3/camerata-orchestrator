//! #1609: a dependency upgrade in Review is one decision for one repo. Its header names the version
//! in use and the version to reach, how many advisories the upgrade closes and, when it crosses a
//! major version, the sentence that says to read the release notes. Every advisory row is listed
//! under it. The seed is the base project whose inspection also found four advisories of two
//! packages, grouped by the server's own code as an inspection does.

use std::path::Path;

use camerata_server::inspections::InspectionEntry;
use camerata_server::onboard::Finding;
use serde_json::Value;

use super::support::{self, Seed, Stack};
use super::token;

const RULE: &str = "DEP-AUDIT-1";
const MAJOR: &str = "Major version: check the release notes before upgrading.";

/// An advisory of `package`, installed at `installed` and fixed in `fixed`.
fn advisory(package: &str, installed: &str, fixed: &str, id: &str) -> Finding {
    let mut f = Finding {
        repo: "acme/portal".to_string(),
        path: "package-lock.json".to_string(),
        rule_id: RULE.to_string(),
        severity: "medium".to_string(),
        snippet: format!("{package}@{installed}"),
        detail: format!("{id} affects {package}"),
        status: "active".to_string(),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        located: true,
        ..Finding::default()
    };
    f.captures.insert("advisory".to_string(), id.to_string());
    f.captures
        .insert("osv_fixed_version".to_string(), fixed.to_string());
    f
}

/// Add the advisories to the seeded inspection and group them, as the end of an inspection does.
fn add_advisories(data_dir: &Path) {
    let dir = data_dir.join("camerata/inspections");
    let mut changed = 0;
    for entry in std::fs::read_dir(&dir).expect("the inspections folder") {
        let path = entry.expect("an entry").path();
        if path.is_dir() || path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let mut file: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("readable")).expect("json");
        let Some(entries) = file["entries"].as_array_mut().filter(|e| !e.is_empty()) else {
            continue;
        };
        let last = entries.last_mut().expect("an inspection");
        let mut inspection: InspectionEntry =
            serde_json::from_value(last.clone()).expect("an inspection entry");
        let report = &mut inspection.report;
        report.findings.extend([
            advisory("lodash", "3.10.1", "4.17.21", "GHSA-aaaa-0001"),
            advisory("lodash", "3.10.1", "4.17.5", "GHSA-aaaa-0002"),
            advisory("lodash", "3.10.1", "4.17.11", "GHSA-aaaa-0003"),
            advisory("minimist", "1.2.0", "1.2.6", "GHSA-bbbb-0001"),
        ]);
        report.assign_site_keys();
        camerata_server::dep_upgrade_groups::settle_dependency_upgrades(report, &[]);
        *last = serde_json::to_value(&inspection).expect("json");
        std::fs::write(&path, file.to_string()).expect("writable");
        changed += 1;
    }
    assert_eq!(changed, 1, "the seed writes one project's inspections");
}

/// The id of the tree node of `level` whose label is `label`, from the server.
fn node_id(stack: &Stack, label: &str) -> (String, String) {
    let report = support::get_json(&format!("{}/reviewed-report", stack.api));
    let nodes = report["tree"]["nodes"].as_array().expect("the tree");
    let node = nodes
        .iter()
        .find(|n| n["label"] == label)
        .unwrap_or_else(|| panic!("no group is named {label:?}"));
    let id = |v: &Value| v.as_str().expect("an id").to_string();
    let rule = nodes
        .iter()
        .find(|n| n["id"] == node["parent"])
        .expect("the group's rule");
    (id(&node["id"]), id(&rule["parent"]))
}

/// The chevron of a tree node: the table's own, on the node's header row.
fn chevron(node: &str) -> String {
    format!(
        "tr:has(.tree-node[data-node=\"{}\"]) .chorale-group-toggle",
        token(node)
    )
}

#[test]
fn an_upgrade_that_crosses_a_major_version_says_so_and_lists_every_advisory() {
    let stack = Stack::open_prepared(Seed::Base, add_advisories);
    let label = "Upgrade lodash from 3.10.1 to >= 4.17.21";
    let (lodash, category) = node_id(&stack, label);
    let (minimist, _) = node_id(&stack, "Upgrade minimist from 1.2.0 to >= 1.2.6");

    // Open the upgrade: its header names the versions, the advisories it closes and the label.
    for node in [category.as_str(), &format!("rule:{RULE}")] {
        stack.click(&chevron(node), "");
    }
    stack.click(&format!(".tree-node[data-node=\"{}\"]", token(&lodash)), "");
    stack.wait_text(".node-title", label);
    let head = stack.text(".node-head");
    assert!(
        head.contains(&format!("This upgrade closes 3 advisories. {MAJOR}")),
        "{head}"
    );

    // Every advisory row is listed under it.
    stack.click(&chevron(&lodash), "");
    stack.wait_for("the three advisories", "T.count('.site-row') === 3");

    // The upgrade that stays inside its major version has no label.
    stack.click(
        &format!(".tree-node[data-node=\"{}\"]", token(&minimist)),
        "",
    );
    stack.wait_text(".node-title", "Upgrade minimist from 1.2.0 to >= 1.2.6");
    let head = stack.text(".node-head");
    assert!(head.contains("This upgrade closes 1 advisory."), "{head}");
    assert!(!head.contains("ajor version"), "{head}");
    assert!(!head.contains("Version change unknown"), "{head}");
    stack.assert_no_model_calls();
}
