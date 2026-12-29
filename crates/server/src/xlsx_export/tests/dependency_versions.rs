//! Each upgrade states its versions, how many advisories it closes and whether it crosses a major
//! version, in the same words on the review screen, in the PDF, in the workbook and in the JSON
//! (#1609). The rows are regrouped by `settle_dependency_upgrades`, as a scan and a recheck do.

use super::*;
use camerata_api_types::decisions::{Decision, DecisionState, Scope};
use camerata_api_types::edits::{Edit, EditField};

const MAJOR: &str = "Major version: check the release notes before upgrading.";
const UNKNOWN: &str = "Version change unknown: check the release notes before upgrading.";

fn advisory(repo: &str, path: &str, coord: &str, fixed: &str, id: &str) -> Finding {
    let mut f = Finding {
        repo: repo.to_string(),
        path: path.to_string(),
        line: 0,
        rule_id: crate::dep_audit::DEP_AUDIT_RULE_ID.to_string(),
        severity: "medium".to_string(),
        snippet: coord.to_string(),
        detail: format!("{id} affects {coord}"),
        status: "active".to_string(),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        located: true,
        ..Finding::default()
    };
    f.captures.insert("advisory".to_string(), id.to_string());
    if !fixed.is_empty() {
        f.captures
            .insert("osv_fixed_version".to_string(), fixed.to_string());
    }
    f
}

fn with(mut f: Finding, captures: &[(&str, &str)]) -> Finding {
    for (k, v) in captures {
        f.captures.insert((*k).to_string(), (*v).to_string());
    }
    f
}

/// One group of every kind in `acme/api`, and lodash again in `acme/web`.
fn rows() -> Vec<Finding> {
    let lock = "package-lock.json";
    let via = |chain: &'static str| {
        [
            ("dep_upgrade", "via:web"),
            ("dep_upgrade_parent_version", "1.0.0"),
            ("dep_upgrade_chain", chain),
        ]
    };
    vec![
        // Crosses a major version; one advisory in two lockfiles.
        advisory("acme/api", lock, "lodash@3.10.1", "4.17.21", "GHSA-1"),
        advisory(
            "acme/api",
            "jobs/package-lock.json",
            "lodash@3.10.1",
            "4.17.21",
            "GHSA-1",
        ),
        advisory("acme/api", lock, "lodash@3.10.1", "4.17.5", "GHSA-2"),
        // The same package in another repo does not.
        advisory("acme/web", lock, "lodash@4.17.0", "4.17.21", "GHSA-1"),
        with(
            advisory("acme/api", lock, "qs@6.0.1", "6.2.0", "GHSA-3"),
            &via("refresh"),
        ),
        with(
            advisory("acme/api", lock, "tar@1.0.0", "6.0.0", "GHSA-4"),
            &via("upgrade:web"),
        ),
        with(
            advisory("acme/api", lock, "orphan@0.1.0", "0.2.0", "GHSA-5"),
            &[("dep_upgrade", "override:orphan")],
        ),
        advisory("acme/api", lock, "oldcrypt@1.0.0", "", "GHSA-6"),
    ]
}

/// `(repo, label, note)` of each group.
fn want() -> Vec<(&'static str, &'static str, String)> {
    vec![
        (
            "acme/api",
            "Upgrade lodash from 3.10.1 to >= 4.17.21",
            format!("This upgrade closes 2 advisories. {MAJOR}"),
        ),
        (
            "acme/web",
            "Upgrade lodash from 4.17.0 to >= 4.17.21",
            "This upgrade closes 1 advisory.".to_string(),
        ),
        (
            "acme/api",
            "Update the lockfile to move qs from 6.0.1 to >= 6.2.0",
            "This upgrade closes 1 advisory.".to_string(),
        ),
        (
            "acme/api",
            "Upgrade web from 1.0.0 to pull in tar 6.0.0 or later",
            format!("This upgrade closes 1 advisory. {UNKNOWN}"),
        ),
        (
            "acme/api",
            "Add an override for orphan from 0.1.0 to >= 0.2.0",
            format!("This upgrade closes 1 advisory. {MAJOR}"),
        ),
        (
            "acme/api",
            "No fixed version of oldcrypt yet, installed at 1.0.0",
            "No upgrade closes its 1 advisory yet.".to_string(),
        ),
    ]
}

fn settled(rows: Vec<Finding>) -> ScanReport {
    let mut report = report_with(rows, vec![]);
    report.repos = vec!["acme/api".to_string(), "acme/web".to_string()];
    report.assign_site_keys();
    crate::dep_upgrade_groups::settle_dependency_upgrades(&mut report, &[]);
    report
}

fn dep_nodes(report: &ScanReport) -> Vec<&crate::review_tree::TreeNode> {
    report
        .tree
        .as_ref()
        .unwrap()
        .nodes
        .iter()
        .filter(|n| n.id.starts_with("sub:DEP-AUDIT-1/"))
        .collect()
}

fn cell_text(cell: &super::tables::Cell) -> String {
    match cell {
        super::tables::Cell::Text(s) | super::tables::Cell::Wrap(s) => s.clone(),
        other => panic!("not a text cell: {other:?}"),
    }
}

/// The `fixes` of `json/inspection.json`, each with the label of its node.
fn json_fixes(
    reviewed: &crate::report_export::ReviewedReport,
    pdf: &crate::report_export::AuditReportJson,
) -> Vec<(String, serde_json::Value)> {
    let export = build_findings_export(reviewed, None, pdf, &HashMap::new());
    let value = serde_json::to_value(&export).unwrap();
    let nodes = value["tree"]["nodes"].as_array().unwrap();
    value["fixes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|fx| {
            let node = nodes
                .iter()
                .find(|n| n["level"] == "fix" && n["id"] == fx["id"])
                .expect("the Fix's node");
            (node["label"].as_str().unwrap().to_string(), fx.clone())
        })
        .collect()
}

#[tokio::test]
async fn every_surface_states_the_same_versions_and_sentences() {
    let report = settled(rows());

    // The review screen reads the tree node.
    let screen: Vec<(String, String)> = dep_nodes(&report)
        .iter()
        .map(|n| (n.label.clone(), n.summary.clone().unwrap()))
        .collect();
    for (_, label, note) in want() {
        assert!(
            screen
                .iter()
                .any(|(l, summary)| l == label && summary.ends_with(&note)),
            "{label}: {note}: {screen:#?}"
        );
    }
    assert_eq!(screen.len(), want().len());

    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());

    // The workbook's Fix plan: the Fix cell, the What to do cell and the Covers cell.
    let (rows, deps) = partition_rows_for(&reviewed, None, &HashMap::new(), false);
    let groups =
        subgroups::in_plan_order(subgroups::fix_facts(&reviewed, &rows, &deps, None, false));
    let sorted = sheets::sorted_deps(&deps);
    let lay = sheets::Layout::new(&rows, &groups, &sorted, false, true);
    let table = sheets::fix_plan_table(&lay, "");
    let col = |header: &str| table.cols.iter().position(|c| c.header == header).unwrap();
    let plan: Vec<(String, String, String)> = table
        .rows
        .iter()
        .map(|r| {
            (
                cell_text(&r[col(vocabulary::H_FIX)]),
                cell_text(&r[col(vocabulary::H_WHAT_TO_DO)]),
                cell_text(&r[col(vocabulary::H_COVERS)]),
            )
        })
        .collect();
    assert_eq!(plan.len(), want().len());
    // The advisory that sits in two lockfiles counts once in the Covers cell too, so the row
    // states one number.
    for (fix, _, covers) in &plan {
        let expect = if fix == "Upgrade lodash from 3.10.1 to >= 4.17.21" {
            "One package upgrade, covers 2 advisories in 2 places"
        } else {
            "One package upgrade, covers 1 advisory in 1 place"
        };
        assert_eq!(covers, expect, "{fix}");
    }

    // The PDF: its data, and its rendered text where typst is installed (CI has it).
    let pdf = crate::report_export::build_report_json(
        &reviewed,
        None,
        &crate::report_export::ReportOptions::default(),
    );
    let lines = &pdf.dependency_snapshot.upgrades;
    assert_eq!(lines.len(), want().len(), "{lines:#?}");
    assert_eq!(pdf.dependency_snapshot.upgrades_more_line, "");
    let printed = if camerata_test_env::typst_on_path() {
        let bytes = crate::report_export::compile_pdf(&pdf).await.unwrap();
        let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
        Some(text.split_whitespace().collect::<String>())
    } else {
        None
    };

    // A package with no fixed version is in the list too, so its heading promises no upgrade.
    if let Some(printed) = &printed {
        assert!(printed.contains("Dependencyfixes"), "the list's heading");
        assert!(!printed.contains("Upgradestomake"), "the list's heading");
    }

    for (repo, label, note) in want() {
        assert!(
            plan.iter()
                .any(|(fix, what, _)| fix == label && what.ends_with(&note)),
            "{label}: {plan:#?}"
        );
        let line = format!("{repo}: {label}. {note}");
        assert!(lines.contains(&line), "{line}: {lines:#?}");
        if let Some(printed) = &printed {
            let squeezed: String = line.split_whitespace().collect();
            assert!(printed.contains(&squeezed), "the PDF does not print {line}");
        }
    }

    // The JSON package: the label on the Fix's node and the four keys on the Fix.
    let fixes = json_fixes(&reviewed, &pdf);
    let facts = |label: &str, repo: &str| -> serde_json::Value {
        let (_, fx) = fixes
            .iter()
            .find(|(l, fx)| l == label && fx["places"][0]["repo"] == repo)
            .unwrap_or_else(|| panic!("no Fix {label} in {repo}"));
        serde_json::json!([
            fx["current_version"],
            fx["target_version"],
            fx["version_change"],
            fx["advisories_closed"]
        ])
    };
    let expect = [
        serde_json::json!(["3.10.1", "4.17.21", "major", 2]),
        serde_json::json!(["4.17.0", "4.17.21", "within_major", 1]),
        serde_json::json!(["6.0.1", "6.2.0", "within_major", 1]),
        serde_json::json!(["1.0.0", null, "unknown", 1]),
        serde_json::json!(["0.1.0", "0.2.0", "major", 1]),
        serde_json::json!(["1.0.0", null, null, 0]),
    ];
    for ((repo, label, _), expect) in want().iter().zip(expect) {
        assert_eq!(facts(label, repo), expect, "{label} in {repo}");
        // The PDF's data carries the same keys on the same Fix.
        let pattern = pdf
            .sub_group_patterns
            .iter()
            .find(|p| p.label == *label && p.repo == *repo)
            .unwrap_or_else(|| panic!("no pattern {label} in {repo}"));
        let p = serde_json::to_value(pattern).unwrap();
        assert_eq!(
            serde_json::json!([
                p["current_version"],
                p["target_version"],
                p["version_change"],
                p["advisories_closed"]
            ]),
            expect,
            "{label} in {repo}"
        );
    }
}

/// The advisories one Fix states on each surface: the review screen, the Fix plan's What to do,
/// Covers and link cells, the ticket, the PDF's list and the JSON.
fn stated(report: ScanReport) -> serde_json::Value {
    let screen = dep_nodes(&report)[0].summary.clone().unwrap();
    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let (rows, deps) = partition_rows_for(&reviewed, None, &HashMap::new(), false);
    let groups =
        subgroups::in_plan_order(subgroups::fix_facts(&reviewed, &rows, &deps, None, false));
    let sorted = sheets::sorted_deps(&deps);
    let lay = sheets::Layout::new(&rows, &groups, &sorted, false, false);
    let table = sheets::fix_plan_table(&lay, "");
    assert_eq!(table.rows.len(), 1, "one Fix");
    let cell = |header: &str| {
        let at = table.cols.iter().position(|c| c.header == header).unwrap();
        &table.rows[0][at]
    };
    let super::tables::Cell::Link { text: link, .. } = cell(vocabulary::H_GO_TO_PLACES) else {
        panic!("not a link: {:?}", cell(vocabulary::H_GO_TO_PLACES));
    };
    let csv = tickets::tickets_csv(&reviewed, None, &HashMap::new()).unwrap();
    let ticket = csv::Reader::from_reader(csv.as_slice())
        .records()
        .next()
        .unwrap()
        .unwrap()[1]
        .to_string();
    let pdf = crate::report_export::build_report_json(
        &reviewed,
        None,
        &crate::report_export::ReportOptions::default(),
    );
    let fixes = json_fixes(&reviewed, &pdf);
    let count = |before: &str, text: &str| -> String {
        let at = text
            .find(before)
            .unwrap_or_else(|| panic!("no {before:?} in {text:?}"));
        let rest = &text[at + before.len()..];
        rest.split(' ').take(2).collect::<Vec<_>>().join(" ")
    };
    let closes = "This upgrade closes ";
    let trimmed = |s: String| s.trim_end_matches('.').to_string();
    serde_json::json!({
        "screen": trimmed(count(closes, &screen)),
        "what to do": trimmed(count(closes, &cell_text(cell(vocabulary::H_WHAT_TO_DO)))),
        "covers": count("covers ", &cell_text(cell(vocabulary::H_COVERS))),
        "link": link,
        "ticket covers": count("Covers: ", &ticket),
        "ticket fix": trimmed(count(closes, &ticket)),
        "pdf": trimmed(count(closes, &pdf.dependency_snapshot.upgrades[0])),
        "json": format!("{} advisories", fixes[0].1["advisories_closed"]),
    })
}

/// Every surface of [`stated`] says `n` advisories.
fn all_state(n: &str) -> serde_json::Value {
    let keys = [
        "screen",
        "what to do",
        "covers",
        "link",
        "ticket covers",
        "ticket fix",
        "pdf",
        "json",
    ];
    keys.iter()
        .map(|k| (k.to_string(), serde_json::json!(n)))
        .collect::<serde_json::Map<_, _>>()
        .into()
}

#[test]
fn one_fix_states_one_number_of_advisories_for_two_lockfiles() {
    let mut lodash = rows();
    lodash.truncate(3);
    assert_eq!(stated(settled(lodash)), all_state("2 advisories"));
}

#[test]
fn an_advisory_already_carried_or_waived_is_in_no_count_of_the_fix() {
    for status in ["carried-baseline", "waived-inline"] {
        let mut lodash = rows();
        lodash.truncate(3);
        let mut accepted = advisory(
            "acme/api",
            "package-lock.json",
            "lodash@3.10.1",
            "4.17.12",
            "GHSA-9",
        );
        accepted.status = status.to_string();
        lodash.push(accepted);
        // GHSA-1 is carried in one lockfile only: it is still to fix in the other.
        lodash[1].status = status.to_string();
        assert_eq!(
            stated(settled(lodash)),
            all_state("2 advisories"),
            "{status}"
        );
    }
}

#[test]
fn a_fix_that_is_no_dependency_upgrade_carries_none_of_the_version_keys() {
    let code = Finding {
        repo: "acme/api".to_string(),
        path: "src/db.rs".to_string(),
        line: 12,
        rule_id: "SEC-1".to_string(),
        severity: "medium".to_string(),
        snippet: "run(sql)".to_string(),
        detail: "The query is built from input.".to_string(),
        status: "active".to_string(),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        located: true,
        ..Finding::default()
    };
    let sealed = settled(vec![code, rows().remove(0)]).seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let pdf = crate::report_export::build_report_json(
        &reviewed,
        None,
        &crate::report_export::ReportOptions::default(),
    );
    assert_eq!(pdf.dependency_snapshot.upgrades.len(), 1);
    let fixes = json_fixes(&reviewed, &pdf);
    assert_eq!(fixes.len(), 2);
    for (label, fx) in fixes {
        let is_upgrade = fx["rules"][0] == crate::dep_audit::DEP_AUDIT_RULE_ID;
        for key in [
            "current_version",
            "target_version",
            "version_change",
            "advisories_closed",
        ] {
            assert_eq!(fx.get(key).is_some(), is_upgrade, "{label}: {key}: {fx}");
        }
    }
}

#[test]
fn one_package_in_two_repos_is_two_upgrades_and_every_advisory_row_is_in_exactly_one() {
    let report = settled(rows());
    let nodes = dep_nodes(&report);
    let lodash = nodes.iter().filter(|n| n.label.contains("lodash")).count();
    assert_eq!(lodash, 2, "one upgrade for each repo");
    let mut listed: Vec<&String> = nodes.iter().flat_map(|n| &n.members).collect();
    listed.sort();
    let mut keys: Vec<&String> = report.findings.iter().map(|f| &f.site_key).collect();
    keys.sort();
    assert_eq!(listed, keys, "every advisory row once");
    for n in &nodes {
        let repos: std::collections::BTreeSet<&str> = report
            .findings
            .iter()
            .filter(|f| n.members.contains(&f.site_key))
            .map(|f| f.repo.as_str())
            .collect();
        assert_eq!(repos.len(), 1, "{}", n.label);
    }
}

/// `(id, members, label, cause, summary)` of each upgrade group.
type Texts = Vec<(String, Vec<String>, String, Option<String>, Option<String>)>;

fn texts(report: &ScanReport) -> Texts {
    dep_nodes(report)
        .iter()
        .map(|n| {
            (
                n.id.clone(),
                n.members.clone(),
                n.label.clone(),
                n.cause.clone(),
                n.summary.clone(),
            )
        })
        .collect()
}

/// The report as a build before #1609 saved it: the same groups, with the names and summaries that
/// build wrote.
fn saved_by_an_earlier_build() -> ScanReport {
    let mut report = settled(rows());
    for n in report.tree.as_mut().unwrap().nodes.iter_mut() {
        if n.id.starts_with("sub:DEP-AUDIT-1/") {
            n.label = format!("Upgrade group {}", n.id);
            n.summary = Some(format!(
                "{}. This one upgrade closes every advisory.",
                n.label
            ));
        }
    }
    report
}

#[test]
fn a_saved_inspection_regrouped_twice_states_what_a_fresh_run_states() {
    let fresh = settled(rows());
    let mut saved = saved_by_an_earlier_build();
    assert_ne!(texts(&saved), texts(&fresh));
    for pass in 1..=2 {
        let moved = crate::dep_upgrade_groups::settle_dependency_upgrades(&mut saved, &[]);
        assert!(!moved, "pass {pass} moves no row");
        assert_eq!(texts(&saved), texts(&fresh), "pass {pass}");
    }
    assert!(texts(&saved)
        .iter()
        .any(|t| t.4.as_deref().is_some_and(|s| s.contains(MAJOR))));
}

fn decision(
    n: usize,
    key: &str,
    scope: Scope,
    applies_to: Vec<String>,
    from: Option<&str>,
) -> Decision {
    serde_json::from_value(serde_json::json!({
        "id": format!("dec-{n:06}"),
        "key": key,
        "state": DecisionState::Confirmed,
        "reason": "read in person",
        "scope": scope,
        "applies_to": applies_to,
        "inherited_from": from,
        "decided_by": "reviewer",
        "decided_at": "2026-12-01T09:00:00Z",
        "run_id": "run-1",
        "engine_version": "0.0.0",
    }))
    .unwrap()
}

fn node_edit(n: usize, node: &str, field: EditField, base: &str, new: &str) -> Edit {
    Edit {
        id: format!("edit-{n:06}"),
        key: node.to_string(),
        field,
        old: base.to_string(),
        new: new.to_string(),
        reason: "clearer".to_string(),
        by: "reviewer".to_string(),
        at: "2026-12-01T09:00:00Z".to_string(),
        run_id: "run-1".to_string(),
        fingerprint_at_edit: crate::report_export::summary_fingerprint(base),
        stale: false,
        discarded_at: None,
        reapplied_from: None,
        group: None,
        group_node: None,
    }
}

/// Decisions and edits a reviewer saved on the groups of an earlier build are kept on the same
/// rows after the regroup. The one thing the new text replaces is a reviewer's own summary: it is
/// kept and shown as stale beside the new text, never dropped and never put on another group.
#[test]
fn decisions_and_edits_saved_on_an_earlier_builds_groups_stay_on_the_same_rows() {
    let old = saved_by_an_earlier_build();
    let node = dep_nodes(&old)
        .into_iter()
        .find(|n| n.members.len() == 3)
        .expect("the lodash upgrade of acme/api")
        .clone();
    let base = node.summary.clone().unwrap();
    let mut decisions = vec![decision(
        1,
        &node.id,
        Scope::Node(node.id.clone()),
        node.members.clone(),
        None,
    )];
    for (i, key) in node.members.iter().enumerate() {
        decisions.push(decision(
            i + 2,
            key,
            Scope::Site,
            Vec::new(),
            Some("dec-000001"),
        ));
    }
    let edits = vec![
        node_edit(1, &node.id, EditField::Summary, &base, "My own summary."),
        node_edit(
            2,
            &node.id,
            EditField::WhyBusiness,
            "",
            "It handles payments.",
        ),
    ];

    let decided = |report: &ScanReport| -> Vec<String> {
        let sealed = report.clone().seal();
        let reviewed = crate::report_export::apply_overlay(&sealed, &decisions, &edits, &[]);
        let mut keys: Vec<String> = reviewed
            .dispositions()
            .iter()
            .filter(|(_, d)| d.state == "Confirmed")
            .map(|(k, _)| k.clone())
            .collect();
        keys.sort();
        keys
    };
    let before = decided(&old);
    assert_eq!(
        before.len(),
        3,
        "anti-vacuity: the decision covers three rows"
    );

    let mut new = old.clone();
    crate::dep_upgrade_groups::settle_dependency_upgrades(&mut new, &[]);
    assert_eq!(decided(&new), before, "the same rows, no more and no fewer");
    let after = dep_nodes(&new)
        .into_iter()
        .find(|n| n.id == node.id)
        .expect("the group keeps its id")
        .clone();
    assert_eq!(after.members, node.members);
    assert_eq!(
        old.tree
            .as_ref()
            .unwrap()
            .fixes
            .iter()
            .map(|f| &f.id)
            .collect::<Vec<_>>(),
        new.tree
            .as_ref()
            .unwrap()
            .fixes
            .iter()
            .map(|f| &f.id)
            .collect::<Vec<_>>(),
        "no Fix id changes, so a decision on a Fix still names it"
    );

    let sealed = new.seal();
    let reviewed = crate::report_export::apply_overlay(&sealed, &decisions, &edits, &[]);
    let shown = reviewed
        .report()
        .tree
        .as_ref()
        .unwrap()
        .nodes
        .iter()
        .find(|n| n.id == node.id)
        .unwrap();
    assert_eq!(shown.why_business.as_deref(), Some("It handles payments."));
    assert!(shown.summary.as_deref().unwrap().contains(MAJOR));
    let stale: Vec<(&str, &str)> = reviewed
        .stale_edits()
        .iter()
        .map(|s| (s.edit.key.as_str(), s.edit.new.as_str()))
        .collect();
    assert_eq!(
        stale,
        vec![(node.id.as_str(), "My own summary.")],
        "kept, shown beside the new text"
    );
}
