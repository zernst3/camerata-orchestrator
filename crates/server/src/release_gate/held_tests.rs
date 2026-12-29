//! WO8 at the release gate: a merge needs its decision record, a group decision needs a record per
//! site, a restored finding needs a ruling; and what the reviewer's overlay writes into a package
//! (design 5.3, 5.5 and 3B).

use std::collections::HashMap;

use camerata_api_types::decisions::{Decision, DecisionState, Scope};
use camerata_api_types::edits::{Edit, EditField};

use super::held::restored_without_decision;
use super::tests::{client_options, scan_report};
use super::*;
use crate::onboard::{Finding, ScanReport};
use crate::report_export::overlay::{MERGED_INTO_CAPTURE, MERGED_LABEL_CAPTURE};
use crate::report_export::{apply_overlay, build_report_json, render_data_json, ReviewedReport};

const NOW: &str = "2026-11-04T09:00:00Z";

fn second_row(path: &str, line: usize) -> Finding {
    Finding {
        repo: "acme/portal".to_string(),
        path: path.to_string(),
        line,
        rule_id: "SEC-NO-RAW-SQL-CONCAT-1".to_string(),
        severity: "medium".to_string(),
        snippet: format!("format!(\"select {{}}\", x{line})"),
        detail: "Raw SQL \u{2014} The query is built from the request.".to_string(),
        ..Finding::default()
    }
}

fn report_of_three() -> ScanReport {
    let mut report = scan_report();
    report.findings.push(second_row("src/users.rs", 21));
    report.findings.push(second_row("src/orders.rs", 33));
    report
}

fn decision(id: &str, key: &str, state: DecisionState, reason: &str) -> Decision {
    Decision {
        ruling_scope: None,
        id: id.to_string(),
        key: key.to_string(),
        state,
        reason: reason.to_string(),
        scope: Scope::Site,
        applies_to: Vec::new(),
        except: Vec::new(),
        inherited_from: None,
        decided_by: "SECRET-REVIEWER".to_string(),
        decided_at: NOW.to_string(),
        run_id: "insp-1".to_string(),
        engine_version: "0.0.0-test".to_string(),
        needed_me: None,
        sample_verdict: None,
        confirmed_by_client: None,
        kept_own: Vec::new(),
        replaces: None,
        revoked_at: None,
    }
}

fn package_of(reviewed: &ReviewedReport) -> ProductPackage {
    let options = client_options();
    let json = build_report_json(reviewed, None, &options);
    let data = render_data_json(&json).expect("data.json renders");
    assemble_package(
        reviewed,
        None,
        &options,
        "acme-inspection",
        (json, data, b"%PDF-1.7 stand-in for the gate tests".to_vec()),
    )
    .expect("the package assembles")
}

fn check_problems(failure: &GateFailure, check: CheckId) -> Vec<&Problem> {
    failure
        .report
        .checks
        .iter()
        .filter(|o| o.check == check)
        .flat_map(|o| o.problems.iter())
        .collect()
}

/// The merge-and-group-decision problems the gate finds in the package made from `reviewed`,
/// read from the package's own files.
fn merge_problems(reviewed: &ReviewedReport) -> Vec<Problem> {
    match release(package_of(reviewed)) {
        Ok(_) => Vec::new(),
        Err(ReleaseError::Blocked(failure)) => {
            check_problems(&failure, CheckId::MergedWithoutDecision)
                .into_iter()
                .cloned()
                .collect()
        }
        Err(other) => panic!("the package must assemble: {other}"),
    }
}

fn at_discarded(report: &ScanReport, path: &str) -> Finding {
    report
        .discarded
        .iter()
        .find(|f| f.path == path)
        .unwrap_or_else(|| panic!("no discarded row in {path}"))
        .clone()
}

fn at(report: &ScanReport, path: &str) -> Finding {
    report
        .findings
        .iter()
        .find(|f| f.path == path)
        .unwrap_or_else(|| panic!("no row in {path}"))
        .clone()
}

// ── the two new checks ────────────────────────────────────────────────────────────────────

#[test]
fn release_gate_refuses_a_merged_row_without_a_decision_record() {
    // A row that exports as merged although no decision record names it (a mark with nothing
    // behind it) is a claim nobody made.
    let mut report = report_of_three();
    report.findings[1].captures.insert(
        MERGED_INTO_CAPTURE.to_string(),
        "some-target-key".to_string(),
    );
    report.findings[1].captures.insert(
        MERGED_LABEL_CAPTURE.to_string(),
        "Merged into src/db.rs:12".to_string(),
    );
    let sealed = report.seal();
    let reviewed = apply_overlay(&sealed, &[], &[], &[]);
    match release(package_of(&reviewed)) {
        Err(ReleaseError::Blocked(failure)) => {
            let problems = check_problems(&failure, CheckId::MergedWithoutDecision);
            assert_eq!(problems.len(), 1, "{:?}", failure.report);
            assert!(
                problems[0].location.contains("src/users.rs"),
                "{:?}",
                problems[0]
            );
        }
        other => panic!("a merged row with no decision record must block: {other:?}"),
    }

    // The same merge, made through a decision with a reason, clears the gate.
    let sealed = report_of_three().seal();
    let target = at(&sealed, "src/db.rs").site_key;
    let merged = at(&sealed, "src/users.rs").site_key;
    let merge = decision(
        "dec-000001",
        &merged,
        DecisionState::MergedInto(target),
        "same query helper",
    );
    let reviewed = apply_overlay(&sealed, std::slice::from_ref(&merge), &[], &[]);
    let released = release(package_of(&reviewed));
    assert!(released.is_ok(), "{:?}", released.err());

    // And a merge record with no reason does not count.
    let mut no_reason = merge;
    no_reason.reason = "  ".to_string();
    let rows = apply_overlay(&sealed, std::slice::from_ref(&no_reason), &[], &[]);
    let problems = merge_problems(&rows);
    assert_eq!(problems.len(), 1, "{problems:?}");
}

#[test]
fn release_gate_refuses_a_node_decision_missing_a_member_record() {
    let sealed = report_of_three().seal();
    let keys: Vec<String> = sealed.findings.iter().map(|f| f.site_key.clone()).collect();
    let node = |id: &str| Decision {
        scope: Scope::Node("rule:SEC-NO-RAW-SQL-CONCAT-1".to_string()),
        applies_to: keys.clone(),
        ..decision(
            id,
            "rule:SEC-NO-RAW-SQL-CONCAT-1",
            DecisionState::Confirmed,
            "pattern",
        )
    };
    let member = |parent: &str, i: usize, key: &str| Decision {
        id: format!("{parent}.{i:05}"),
        inherited_from: Some(parent.to_string()),
        ..decision("x", key, DecisionState::Confirmed, "pattern")
    };

    // Every covered site has its record: clean.
    let mut whole = vec![node("dec-000001")];
    whole.extend(
        keys.iter()
            .enumerate()
            .map(|(i, k)| member("dec-000001", i, k)),
    );
    let reviewed = apply_overlay(&sealed, &whole, &[], &[]);
    assert!(merge_problems(&reviewed).is_empty());
    assert!(release(package_of(&reviewed)).is_ok());

    // One site's record is missing: the group decision names a site nothing holds a ruling for.
    let mut partial = vec![node("dec-000001")];
    partial.extend(
        keys.iter()
            .enumerate()
            .take(keys.len() - 1)
            .map(|(i, k)| member("dec-000001", i, k)),
    );
    let reviewed = apply_overlay(&sealed, &partial, &[], &[]);
    match release(package_of(&reviewed)) {
        Err(ReleaseError::Blocked(failure)) => {
            let problems = check_problems(&failure, CheckId::MergedWithoutDecision);
            assert_eq!(problems.len(), 1, "{:?}", failure.report);
            assert!(
                problems[0].message.contains("no record of its own"),
                "{:?}",
                problems[0]
            );
        }
        other => panic!("a group decision missing a member's record must block: {other:?}"),
    }

    // An undo of one site of a batch is not a missing record: the record is there, revoked.
    let mut undone = whole;
    undone[1].revoked_at = Some(NOW.to_string());
    let reviewed = apply_overlay(&sealed, &undone, &[], &[]);
    assert!(merge_problems(&reviewed).is_empty());
}

/// [`merge_problems`] of a package whose decision records were changed by `change` after it was
/// built.
fn problems_with_records(
    reviewed: &ReviewedReport,
    change: impl FnOnce(&mut Vec<serde_json::Value>),
) -> Vec<Problem> {
    let mut package = package_of(reviewed);
    let file = package
        .datasets
        .iter_mut()
        .find(|(n, _)| n == DECISIONS_FILE);
    let bytes = &mut file.expect("the decision records").1;
    let mut doc = parse(bytes);
    change(doc["decisions"].as_array_mut().expect("a list"));
    *bytes = serde_json::to_vec_pretty(&doc).expect("it serializes");
    let failure = match release(package) {
        Ok(_) => return Vec::new(),
        Err(ReleaseError::Blocked(failure)) => failure,
        Err(other) => panic!("the package must assemble: {other}"),
    };
    let found = check_problems(&failure, CheckId::MergedWithoutDecision);
    found.into_iter().cloned().collect()
}

const DECISIONS_FILE: &str = "json/decisions.json";

/// A row still exports as merged and the record of the merge says that it was taken back, or is
/// about another row or another target: none of these stands behind it.
#[test]
fn a_merge_that_was_taken_back_or_is_another_one_does_not_count() {
    let sealed = report_of_three().seal();
    let target = at(&sealed, "src/db.rs").site_key;
    let merged = at(&sealed, "src/users.rs").site_key;
    let state = DecisionState::MergedInto(target);
    let merge = decision("dec-000001", &merged, state, "same query helper");
    let reviewed = apply_overlay(&sealed, &[merge], &[], &[]);
    let with = |field: &'static str, value: serde_json::Value| {
        problems_with_records(&reviewed, |records| {
            assert_eq!(records.len(), 1, "{records:?}");
            assert_ne!(records[0][field], value, "{field} changes");
            records[0][field] = value;
        })
    };
    assert_eq!(problems_with_records(&reviewed, |_| {}), []);
    for (field, value) in [
        ("revoked", true.into()),
        ("has_reason", false.into()),
        ("state", "confirmed".into()),
        ("scope", "node".into()),
        ("site_id", "another-row".into()),
        ("merged_into", "another-target".into()),
    ] {
        let problems = with(field, value);
        let of_the_row = |p: &&Problem| p.message.contains("no merge decision");
        assert_eq!(
            problems.iter().filter(of_the_row).count(),
            1,
            "{field}: {problems:?}"
        );
    }
}

/// Two decisions cover the same group. A row's record of the first says nothing of the second.
#[test]
fn a_rows_record_of_one_group_decision_does_not_count_for_another() {
    let sealed = report_of_three().seal();
    let keys: Vec<String> = sealed.findings.iter().map(|f| f.site_key.clone()).collect();
    let group = "rule:SEC-NO-RAW-SQL-CONCAT-1";
    let decided = |id: &str, members: usize| {
        let node = Decision {
            scope: Scope::Node(group.to_string()),
            applies_to: keys.clone(),
            ..decision(id, group, DecisionState::Confirmed, "pattern")
        };
        let own = keys
            .iter()
            .take(members)
            .enumerate()
            .map(|(i, key)| Decision {
                id: format!("{id}.{i:05}"),
                inherited_from: Some(id.to_string()),
                ..decision("x", key, DecisionState::Confirmed, "pattern")
            });
        std::iter::once(node).chain(own).collect::<Vec<_>>()
    };
    let gaps = |second: usize| {
        let all = [
            decided("dec-000001", keys.len()),
            decided("dec-000002", second),
        ]
        .concat();
        merge_problems(&apply_overlay(&sealed, &all, &[], &[]))
    };
    assert_eq!(gaps(keys.len()), []);
    let problems = gaps(keys.len() - 1);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].location.contains("dec-000002"), "{problems:?}");
}

#[test]
fn a_restored_row_without_a_ruling_blocks_a_client_package() {
    let sealed = report_of_three().seal();
    let mut marked = sealed.as_scan_report().clone();
    marked.findings[1].captures.insert(
        crate::engine_discard::ENGINE_RESTORED_CAPTURE.to_string(),
        "its headline is a placeholder".to_string(),
    );
    let key = marked.findings[1].site_key.clone();
    let undecided = marked.clone().seal();
    let reviewed = apply_overlay(&undecided, &[], &[], &[]);
    assert_eq!(
        restored_without_decision(&reviewed.report().findings, &reviewed).len(),
        1
    );
    match release(package_of(&reviewed)) {
        Err(ReleaseError::Blocked(failure)) => {
            assert_eq!(
                check_problems(&failure, CheckId::RestoredWithoutDecision).len(),
                1,
                "{:?}",
                failure.report
            );
        }
        other => panic!("an undecided restored row must block the release: {other:?}"),
    }
    let decided = apply_overlay(
        &undecided,
        &[
            decision(
                "dec-000001",
                &key,
                DecisionState::EngineRestored,
                "the engine was wrong",
            ),
            decision("dec-000002", &key, DecisionState::Confirmed, ""),
        ],
        &[],
        &[],
    );
    assert!(release(package_of(&decided)).is_ok());
}

// ── what an edit writes into a package ────────────────────────────────────────────────────

fn edit_of(n: usize, f: &Finding, field: EditField, old: &str, new: &str) -> Edit {
    Edit {
        id: format!("edit-{n:06}"),
        key: f.site_key.clone(),
        field,
        old: old.to_string(),
        new: new.to_string(),
        reason: "SECRET-REASON the wording was wrong".to_string(),
        by: "SECRET-REVIEWER".to_string(),
        at: NOW.to_string(),
        run_id: "insp-1".to_string(),
        fingerprint_at_edit: camerata_api_types::fingerprint::fingerprint(&f.rule_id, &f.snippet),
        stale: false,
        discarded_at: None,
        reapplied_from: None,
        group: None,
        group_node: None,
    }
}

fn parse(bytes: &[u8]) -> serde_json::Value {
    serde_json::from_slice(bytes).expect("json")
}

fn text_entries(zip: &[u8]) -> Vec<(String, String)> {
    read_zip_entries(zip)
        .expect("zip")
        .into_iter()
        .filter(|(name, _)| !name.ends_with(".pdf") && !name.ends_with(".xlsx"))
        .map(|(name, bytes)| (name, String::from_utf8_lossy(&bytes).into_owned()))
        .collect()
}

fn xlsx_text(zip: &[u8]) -> Vec<String> {
    let entries = read_zip_entries(zip).expect("zip");
    let (_, xlsx) = entries
        .iter()
        .find(|(name, _)| name.ends_with(".xlsx"))
        .expect("a workbook");
    xlsx_strings(xlsx).expect("workbook strings")
}

#[test]
fn every_export_carries_reviewer_edited_and_the_edit_ids() {
    let sealed = report_of_three().seal();
    let edited = at(sealed.as_scan_report(), "src/users.rs");
    let edits = vec![
        edit_of(
            1,
            &edited,
            EditField::Headline,
            "Raw SQL",
            "Query built from input",
        ),
        edit_of(2, &edited, EditField::Severity, "high", "medium"),
    ];
    let reviewed = apply_overlay(&sealed, &[], &edits, &[]);
    let package = package_of(&reviewed);
    let data_json = package.data_json.clone();
    let findings_json = package.findings_json.clone();
    let zip = release(package).expect("the package clears the gate").bytes;
    let entries = read_zip_entries(&zip).unwrap();

    let row_of = |rows: &serde_json::Value, path: &str| -> serde_json::Value {
        rows.as_array()
            .unwrap()
            .iter()
            .find(|r| r["path"] == path)
            .unwrap_or_else(|| panic!("no row for {path}"))
            .clone()
    };
    // json/inspection.json and the JSON dataset.
    for (name, rows) in [
        (
            "json/inspection.json",
            parse(&findings_json)["findings"].clone(),
        ),
        (
            "json/all-findings.json",
            parse(&entries["json/all-findings.json"]),
        ),
    ] {
        let edited_row = row_of(&rows, "src/users.rs");
        assert_eq!(edited_row["reviewer_edited"], true, "{name}");
        assert_eq!(
            edited_row["edit_ids"],
            serde_json::json!(["edit-000001", "edit-000002"]),
            "{name}"
        );
        let plain = row_of(&rows, "src/db.rs");
        assert_eq!(plain["reviewer_edited"], false, "{name}");
        assert_eq!(plain["edit_ids"], serde_json::json!([]), "{name}");
    }
    // The CSV dataset has both columns.
    let csv = String::from_utf8_lossy(&entries["csv/all-findings.csv"]).into_owned();
    let header = csv.lines().next().unwrap();
    assert!(
        header.contains("reviewer_edited") && header.contains("edit_ids"),
        "{header}"
    );
    assert!(csv.contains("edit-000001"), "{csv}");
    // The PDF's data holds no row, so it carries no row's edit marks.
    assert!(
        !data_json.contains("\"reviewer_edited\":true"),
        "the PDF data"
    );
    assert!(!data_json.contains("edit-000002"));
    // The workbook.
    let cells = xlsx_text(&zip);
    assert!(cells.iter().any(|c| c == "Reviewer edited"), "{cells:?}");
    assert!(cells.iter().any(|c| c.contains("edit-000001")), "{cells:?}");
}

#[test]
fn an_edit_never_reaches_client_output_as_internal_text() {
    const SEVERITY_REASON: &str = "Only staff can reach this page";
    // Four more kinds of reviewer text a reviewed run carries (review F8, wave 6): the client's
    // acknowledgement of an Ignored row, a finding the reviewer added with its reason, and the
    // reason a thrown-out finding was put back.
    let mut report = report_of_three();
    report.findings.push(second_row("src/acked.rs", 51));
    let mut thrown = second_row("src/thrown.rs", 61);
    crate::engine_discard::mark(&mut thrown, "its headline is a placeholder");
    report.discarded.push(thrown);
    let unrestored = report.clone().seal();
    let thrown_key = at_discarded(unrestored.as_scan_report(), "src/thrown.rs").site_key;
    let restore = decision(
        "dec-000007",
        &thrown_key,
        DecisionState::EngineRestored,
        "SECRET-RESTORE-REASON the engine was wrong to throw it out",
    );
    let ruling = decision(
        "dec-000008",
        &thrown_key,
        DecisionState::Confirmed,
        "real after all",
    );
    let sealed = report.seal_with_restored(&crate::decisions::restored_keys_of(
        std::slice::from_ref(&restore),
    ));
    let acked = at(sealed.as_scan_report(), "src/acked.rs");
    let mut accepted = decision(
        "dec-000009",
        &acked.site_key,
        DecisionState::Ignored,
        "behind the corporate proxy",
    );
    accepted.confirmed_by_client = Some(camerata_api_types::decisions::ClientAck {
        by: "SECRET-ACK-BY cto@acme.test".to_string(),
        at: NOW.to_string(),
        note: "SECRET-ACK-NOTE signed off in the call".to_string(),
    });
    let mut added = second_row("src/added.rs", 71);
    added.captures.insert(
        crate::report_export::overlay::PROVENANCE_CAPTURE.to_string(),
        crate::report_export::overlay::REVIEWER_PROVENANCE.to_string(),
    );
    added.kind = Some(camerata_api_types::audit::FindingKind::Defect);
    added.site_key = crate::report_export::key_for_added(&sealed.as_scan_report().findings, &added);
    let added_row = crate::edits::AddedFinding {
        finding: added.clone(),
        reason: "SECRET-ADDED-REASON the engine missed this copy".to_string(),
        by: "SECRET-REVIEWER".to_string(),
        at: NOW.to_string(),
        run_id: "insp-1".to_string(),
    };
    let added_ruling = decision(
        "dec-000010",
        &added.site_key,
        DecisionState::Confirmed,
        "a real second copy",
    );
    let edited = at(sealed.as_scan_report(), "src/users.rs");
    let merged = at(sealed.as_scan_report(), "src/orders.rs");
    let target = at(sealed.as_scan_report(), "src/db.rs");
    // The name the reviewer gives a sub-group is the group's label and cause in the client
    // package (design D16: the sub-group is the unit of the plan); only the reason for the split
    // is internal.
    let mut split = edit_of(
        3,
        &edited,
        EditField::Subgroup,
        "",
        "Helper builds SQL by hand",
    );
    split.reason = "SECRET-SPLIT-REASON".to_string();
    // Why the reviewer changed a severity is for the client: it stands in "Why the severity
    // changed". The reasons of every other edit stay internal.
    let mut severity = edit_of(2, &edited, EditField::Severity, "high", "medium");
    severity.reason = SEVERITY_REASON.to_string();
    let edits = vec![
        edit_of(
            1,
            &edited,
            EditField::Headline,
            "Raw SQL",
            "Query built from input",
        ),
        severity,
        split,
    ];
    let merge = decision(
        "dec-000001",
        &merged.site_key,
        DecisionState::MergedInto(target.site_key),
        "SECRET-MERGE-REASON",
    );
    let records = vec![merge, restore, ruling, accepted, added_ruling];
    let reviewed = apply_overlay(&sealed, &records, &edits, std::slice::from_ref(&added_row));
    let package = package_of(&reviewed);
    let data_json = package.data_json.clone();
    let pdf_data = package.data_json.clone();
    let zip = release(package).expect("the package clears the gate").bytes;

    // Reasons and reviewer names are internal.
    let secrets = [
        "SECRET-REASON",
        "SECRET-REVIEWER",
        "SECRET-SPLIT-REASON",
        "SECRET-MERGE-REASON",
        "SECRET-ACK-NOTE",
        "SECRET-ACK-BY",
        "SECRET-ADDED-REASON",
        "SECRET-RESTORE-REASON",
    ];
    let mut outputs: Vec<(String, String)> = text_entries(&zip);
    outputs.push(("PDF data".to_string(), data_json));
    outputs.push(("workbook".to_string(), xlsx_text(&zip).join("\n")));
    let (_, workbook) = outputs.last().expect("the workbook");
    assert!(workbook.contains(SEVERITY_REASON), "the client reads why");
    for (name, text) in &outputs {
        for secret in secrets {
            assert!(!text.contains(secret), "{name} carries {secret}");
        }
    }
    // The edit ids are structured data, in the data files only: never in the README, the
    // manifest or any prose.
    for (name, text) in &outputs {
        let data_file = matches!(
            name.as_str(),
            "json/inspection.json"
                | "json/all-findings.json"
                | "csv/all-findings.csv"
                | "PDF data"
                | "workbook"
        );
        if !data_file {
            assert!(!text.contains("edit-0000"), "{name} carries an edit id");
        }
    }
    // The merged row says only where it points.
    let findings =
        String::from_utf8_lossy(&read_zip_entries(&zip).unwrap()["json/inspection.json"])
            .into_owned();
    assert!(findings.contains("Merged into src/db.rs:12"), "{findings}");
    // The rows whose reasons are secret are in the package, so the secrets could have leaked: the
    // acknowledged Ignored row (as accepted risk, with the decision's own reason), the finding
    // the reviewer added and the one that was put back.
    for path in ["src/acked.rs", "src/added.rs", "src/thrown.rs"] {
        assert!(findings.contains(path), "{path} is not in the package");
    }
    assert!(
        findings.contains("behind the corporate proxy"),
        "the accepted risk carries the reviewer's reason, not the client's note"
    );

    // WO9: the new outputs are held to the same rule one by one. The name the reviewer gave the
    // sub-group is the group's label and its cause on the plan, the tree, the tickets and in the
    // PDF's patterns; the reason for the split, the merge reason and the reviewer's name are in
    // none of them, and the decisions file records only that a reason exists.
    let entries = read_zip_entries(&zip).unwrap();
    let xlsx = entries
        .iter()
        .find(|(name, _)| name.ends_with(".xlsx"))
        .map(|(_, bytes)| bytes.clone())
        .unwrap();
    let sheet = |name: &str| -> String {
        xlsx_sheet_grid(&xlsx, name)
            .unwrap_or_else(|e| panic!("no {name} sheet: {e}"))
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("\n")
    };
    let label = "Helper builds SQL by hand";
    let new_outputs: Vec<(&str, String)> = vec![
        ("Fix plan sheet", sheet("Fix plan")),
        (
            "How problems were grouped sheet",
            sheet("How problems were grouped"),
        ),
        ("Reviewer decisions sheet", sheet("Reviewer decisions")),
        ("All source rows sheet", sheet("All source rows")),
        (
            "csv/tickets.csv",
            String::from_utf8_lossy(&entries["csv/tickets.csv"]).into_owned(),
        ),
        (
            "json/decisions.json",
            String::from_utf8_lossy(&entries["json/decisions.json"]).into_owned(),
        ),
        ("PDF patterns", pdf_data),
    ];
    for (name, text) in &new_outputs {
        for secret in secrets {
            assert!(!text.contains(secret), "{name} carries {secret}");
        }
    }
    for name in [
        "Fix plan sheet",
        "How problems were grouped sheet",
        "csv/tickets.csv",
        "PDF patterns",
    ] {
        let text = &new_outputs.iter().find(|(n, _)| *n == name).unwrap().1;
        assert!(text.contains(label), "{name} does not carry the fix's name");
    }
}

#[test]
fn each_editable_field_round_trips_into_the_exports() {
    let mut report = scan_report();
    report.findings[0].kind = None;
    report.findings[0].fix_specific = Some("Tailored fix text for this file.".to_string());
    report.findings[0].detail = "Raw SQL \u{2014} The query is built from the request.".to_string();
    let sealed = report.seal();
    let row = sealed.findings[0].clone();
    let cases: [(EditField, &str, &str); 8] = [
        (
            EditField::Headline,
            "Query assembled from user input",
            "headline",
        ),
        (
            EditField::Detail,
            "The reviewer's own explanation of the query.",
            "detail",
        ),
        (
            EditField::Fix,
            "Bind the parameters with the driver.",
            "fix_specific",
        ),
        (EditField::FixType, "Standard fix", "fix_type"),
        (EditField::Severity, "low", "severity"),
        (EditField::RuleId, "SEC-REVIEWER-RULE-7", "rule_id"),
        (EditField::Kind, "defect", "kind"),
        (EditField::Category, "secret-exposure", "category"),
    ];
    assert_eq!(
        cases.len() + 5,
        EditField::ALL.len(),
        "every editable field but the sub-group, the node's summary and two client reasons (tree edits) and the row's business reason (a workbook-only cell, tested in wo9/why_tests) has a case here"
    );
    for (n, (field, new, column)) in cases.iter().enumerate() {
        let edits = vec![edit_of(n + 1, &row, *field, "", new)];
        let reviewed = apply_overlay(&sealed, &[], &edits, &[]);
        let package = package_of(&reviewed);
        let findings = parse(&package.findings_json);
        let got = &findings["findings"][0];
        let want: serde_json::Value = match field {
            EditField::Category => {
                serde_json::json!(camerata_api_types::areas::label_of(
                    camerata_api_types::areas::Area::of_category(new)
                ))
            }
            _ => serde_json::json!(new),
        };
        assert_eq!(
            got[column], want,
            "{field:?} did not reach json/inspection.json: {got}"
        );
        assert_eq!(got["reviewer_edited"], true, "{field:?}");
        // Every other dataset agrees with json/inspection.json (the gate's parity check).
        let released = release(package);
        assert!(released.is_ok(), "{field:?}: {:?}", released.err());
    }
    // A text edit also reaches the PDF's data.
    for (field, new) in [
        (EditField::Headline, "Query assembled from user input"),
        (
            EditField::Detail,
            "The reviewer's own explanation of the query.",
        ),
        (EditField::Fix, "Bind the parameters with the driver."),
    ] {
        let reviewed = apply_overlay(&sealed, &[], &[edit_of(1, &row, field, "", new)], &[]);
        let package = package_of(&reviewed);
        assert!(
            package.data_json.contains(new),
            "{field:?} is not in the PDF data"
        );
    }
    let _ = HashMap::<String, String>::new();
}

// ── the merge check refuses when it cannot read its evidence ───────────────────────────────

/// The entries of a package that clears the gate.
fn clean_entries() -> std::collections::BTreeMap<String, Vec<u8>> {
    let reviewed = apply_overlay(&report_of_three().seal(), &[], &[], &[]);
    let zip = release(package_of(&reviewed))
        .expect("the package clears the gate")
        .bytes;
    read_zip_entries(&zip).expect("zip")
}

#[test]
fn the_merge_check_refuses_a_package_whose_findings_or_decisions_file_is_unreadable() {
    use super::held::merged_without_decision_in_archive;
    // A clean package raises nothing.
    assert!(merged_without_decision_in_archive(&clean_entries()).is_empty());

    for file in ["json/inspection.json", "json/decisions.json"] {
        let key = if file == "json/inspection.json" {
            "findings"
        } else {
            "decisions"
        };
        let mutations: [(&str, Option<Vec<u8>>); 4] = [
            ("absent", None),
            ("corrupt", Some(b"{ not json".to_vec())),
            (
                "not an array",
                Some(format!("{{\"{key}\": \"nope\"}}").into_bytes()),
            ),
            ("key missing", Some(b"{}".to_vec())),
        ];
        for (how, replacement) in mutations {
            let mut entries = clean_entries();
            match replacement {
                None => {
                    entries.remove(file);
                }
                Some(bytes) => {
                    entries.insert(file.to_string(), bytes);
                }
            }
            let problems = merged_without_decision_in_archive(&entries);
            assert!(
                problems.iter().any(|p| p.file == file),
                "{file} {how}: the merge check must refuse and name the file, got {problems:?}"
            );
        }
    }
}

// ── the review screen's export panel lists exactly what the gate refuses (WO9c) ───────────

/// The (path, line) a gate problem's location names ("src/users.rs line 21").
fn located(p: &Problem) -> (String, usize) {
    let (path, line) = p
        .location
        .rsplit_once(" line ")
        .unwrap_or_else(|| panic!("not a row location: {}", p.location));
    (path.to_string(), line.parse().expect("a line number"))
}

fn sorted(mut v: Vec<(String, usize)>) -> Vec<(String, usize)> {
    v.sort();
    v
}

/// The rows of the view for one reason, as (path, line).
fn view_rows(rows: &[camerata_api_types::review_view::HeldRow]) -> Vec<(String, usize)> {
    sorted(rows.iter().map(|h| (h.path.clone(), h.line)).collect())
}

fn gate_problems(reviewed: &ReviewedReport) -> GateFailure {
    match release(package_of(reviewed)) {
        Err(ReleaseError::Blocked(failure)) => failure,
        other => panic!("the package must be refused: {other:?}"),
    }
}

#[test]
fn a_held_row_names_the_sub_group_it_sits_in_not_a_rule_built_from_its_id() {
    use camerata_api_types::review_view::HoldReason;

    // A model-named row and a tool row: neither lives under `rule:{rule_id}`.
    let mut ai = second_row("src/a.rs", 1);
    ai.rule_id = "AI-0042".to_string();
    ai.group_path = vec![
        "cat:injection".to_string(),
        "rule:ai/injection".to_string(),
        "sub:ai/injection/2".to_string(),
    ];
    let mut tool = second_row("src/b.rs", 2);
    tool.rule_id = "no-eval".to_string();
    tool.group_path = vec![
        "cat:injection".to_string(),
        "rule:eslint/no-eval".to_string(),
        "sub:eslint/no-eval/1".to_string(),
    ];
    let unplaced = second_row("src/c.rs", 3);

    let row = |f: &Finding| super::holds::held_row(f, HoldReason::JunkContent, "");
    assert_eq!(row(&ai).node_id, "sub:ai/injection/2");
    assert_eq!(row(&tool).node_id, "sub:eslint/no-eval/1");
    assert_eq!(
        row(&unplaced).node_id,
        "",
        "a row never placed names no node"
    );
}

#[test]
fn export_gate_view_equals_release_gate_refusals() {
    use camerata_api_types::review_view::{ExportGateView, HoldReason};

    // Six rows, each held for a different reason the gate refuses: evidence not verified, junk
    // text, a merge with no decision behind it, a restored row nobody has ruled on, a site the
    // Engine Check said No to that nothing has corrected, and a site a group decision covers
    // without writing its record.
    let mut report = report_of_three();
    report.findings.push(second_row("src/cart.rs", 7));
    report.findings.push(second_row("src/wishlist.rs", 9));
    report.findings.push(second_row("src/profile.rs", 3));
    // And a seventh, a row the engine threw out when the report sealed that the Engine Check said
    // No to: held too, though it is not among the report's kept rows.
    report.findings.push(thrown_out_row());
    let row = |report: &mut ScanReport, path: &str| -> usize {
        report
            .findings
            .iter()
            .position(|f| f.path == path)
            .unwrap_or_else(|| panic!("no row in {path}"))
    };
    let (db, users, orders, cart) = (
        row(&mut report, "src/db.rs"),
        row(&mut report, "src/users.rs"),
        row(&mut report, "src/orders.rs"),
        row(&mut report, "src/cart.rs"),
    );
    report.findings[db].captures.insert(
        crate::onboard::evidence_check::EVIDENCE_UNVERIFIED_CAPTURE.to_string(),
        "not found near the cited line".to_string(),
    );
    report.findings[users].detail = "A title \u{2014} I cannot assist.".to_string();
    report.findings[orders].captures.insert(
        MERGED_INTO_CAPTURE.to_string(),
        "some-target-key".to_string(),
    );
    report.findings[orders].captures.insert(
        MERGED_LABEL_CAPTURE.to_string(),
        "Merged into src/db.rs:12".to_string(),
    );
    report.findings[cart].captures.insert(
        crate::engine_discard::ENGINE_RESTORED_CAPTURE.to_string(),
        "its headline is a placeholder".to_string(),
    );
    let sealed = report.seal();
    let key_of = |path: &str| at(&sealed, path).site_key;
    let wishlist = key_of("src/wishlist.rs");
    let node = Decision {
        scope: Scope::Node("rule:SEC-NO-RAW-SQL-CONCAT-1".to_string()),
        applies_to: vec![wishlist.clone()],
        ..decision(
            "dec-000001",
            "rule:SEC-NO-RAW-SQL-CONCAT-1",
            DecisionState::Confirmed,
            "pattern",
        )
    };
    let profile = key_of("src/profile.rs");
    assert_eq!(sealed.discarded.len(), 1);
    let thrown = sealed.discarded[0].site_key.clone();
    let reviewed = apply_overlay(&sealed, std::slice::from_ref(&node), &[], &[]).with_engine_check(
        recorded(vec![no_verdict(&profile), no_verdict(&thrown)], Vec::new()),
    );

    let view = crate::release_gate::holds::gate_holds(&reviewed);
    let failure = gate_problems(&reviewed);

    // Row by row, kind by kind: the view lists the rows each check refuses and no others.
    let located_in = |check: CheckId, file: &str| {
        sorted(
            check_problems(&failure, check)
                .into_iter()
                .filter(|p| p.file == file)
                .map(located)
                .collect(),
        )
    };
    let kind = |reason: HoldReason| {
        view_rows(
            &view
                .held
                .iter()
                .filter(|h| h.reason == reason)
                .cloned()
                .collect::<Vec<_>>(),
        )
    };
    assert_eq!(
        kind(HoldReason::EvidenceUnverified),
        located_in(CheckId::EvidenceUnverified, "json/inspection.json")
    );
    assert_eq!(
        kind(HoldReason::JunkContent),
        located_in(CheckId::Content, "json/inspection.json")
    );
    assert_eq!(
        kind(HoldReason::RestoredWithoutDecision),
        located_in(CheckId::RestoredWithoutDecision, "json/inspection.json")
    );
    // The Engine Check's kept row is a problem in json/inspection.json; its thrown-out row is a problem
    // against the thrown-out findings, which the client package never carries.
    assert_eq!(
        kind(HoldReason::EngineCheckNoWithoutCorrection),
        sorted(
            located_in(
                CheckId::EngineCheckNoWithoutCorrection,
                "json/inspection.json"
            )
            .into_iter()
            .chain(located_in(
                CheckId::EngineCheckNoWithoutCorrection,
                "thrown-out findings"
            ))
            .collect()
        )
    );
    assert_eq!(
        located_in(
            CheckId::EngineCheckNoWithoutCorrection,
            "thrown-out findings"
        ),
        vec![("lib/placeholder_zone.ts".to_string(), 8)]
    );
    assert_eq!(
        view_rows(&view.merged_without_decision),
        located_in(CheckId::MergedWithoutDecision, "json/inspection.json")
    );
    assert!(view
        .merged_without_decision
        .iter()
        .all(|h| h.reason == HoldReason::MergedWithoutDecision));
    // Each kind found its one row (the fixture holds one of each), so the equalities above are
    // not empty ones.
    for (what, rows) in [
        ("evidence", kind(HoldReason::EvidenceUnverified)),
        ("junk", kind(HoldReason::JunkContent)),
        ("restored", kind(HoldReason::RestoredWithoutDecision)),
        ("merged", view_rows(&view.merged_without_decision)),
    ] {
        assert_eq!(rows.len(), 1, "{what}: {rows:?}");
    }
    // The Engine Check holds two rows: the kept one and the thrown-out one.
    assert_eq!(
        kind(HoldReason::EngineCheckNoWithoutCorrection).len(),
        2,
        "{:?}",
        view.held
    );

    // The group decision's gap: one problem per site, one gap entry naming the same site.
    let gap_problems = check_problems(&failure, CheckId::MergedWithoutDecision)
        .into_iter()
        .filter(|p| p.file == crate::report_export::decisions_file::DECISIONS_FILE)
        .count();
    let gap_sites: usize = view
        .node_decisions_missing_members
        .iter()
        .map(|g| g.missing.len())
        .sum();
    assert_eq!((gap_problems, gap_sites), (1, 1));
    assert_eq!(
        view.node_decisions_missing_members[0].missing,
        vec![wishlist.clone()]
    );

    // And nothing else: every problem the five checks raise is a row or a gap in the view.
    let refused: usize = [
        CheckId::EvidenceUnverified,
        CheckId::Content,
        CheckId::RestoredWithoutDecision,
        CheckId::EngineCheckNoWithoutCorrection,
        CheckId::MergedWithoutDecision,
    ]
    .iter()
    .map(|c| check_problems(&failure, *c).len())
    .sum();
    assert_eq!(
        refused,
        view.held.len() + view.merged_without_decision.len() + gap_sites
    );

    // Rule on every one of them: the view empties and the gate lets the package through.
    let mut records = vec![node];
    records.push(Decision {
        inherited_from: Some("dec-000001".to_string()),
        ..decision(
            "dec-000001.00000",
            &wishlist,
            DecisionState::Confirmed,
            "pattern",
        )
    });
    let sealed = {
        let mut report = report_of_three();
        report.findings.push(second_row("src/cart.rs", 7));
        report.findings.push(second_row("src/wishlist.rs", 9));
        report.findings.push(second_row("src/profile.rs", 3));
        report.findings.push(thrown_out_row());
        let db = row(&mut report, "src/db.rs");
        let users = row(&mut report, "src/users.rs");
        let cart = row(&mut report, "src/cart.rs");
        report.findings[db].captures.insert(
            crate::onboard::evidence_check::EVIDENCE_UNVERIFIED_CAPTURE.to_string(),
            "not found near the cited line".to_string(),
        );
        report.findings[users].detail = "A title \u{2014} I cannot assist.".to_string();
        report.findings[cart].captures.insert(
            crate::engine_discard::ENGINE_RESTORED_CAPTURE.to_string(),
            "its headline is a placeholder".to_string(),
        );
        report.seal()
    };
    let key = |path: &str| at(&sealed, path).site_key;
    let (db, users, orders, cart, profile) = (
        key("src/db.rs"),
        key("src/users.rs"),
        key("src/orders.rs"),
        key("src/cart.rs"),
        key("src/profile.rs"),
    );
    for (i, k) in [&db, &users, &cart, &profile].into_iter().enumerate() {
        records.push(decision(
            &format!("dec-1{i:05}"),
            k,
            DecisionState::Confirmed,
            "",
        ));
    }
    records.push(decision(
        "dec-200000",
        &orders,
        DecisionState::MergedInto(db),
        "same query helper",
    ));
    // A correction that confirms the engine was right to throw the other row out.
    let thrown = sealed.discarded[0].site_key.clone();
    records.push(decision(
        "dec-300000",
        &thrown,
        DecisionState::FalsePositive,
        "rightly thrown out",
    ));
    // The decision on the profile row is later than the Engine Check's No: it is the correction.
    let reviewed = apply_overlay(&sealed, &records, &[], &[]).with_engine_check(recorded(
        vec![no_verdict(&profile), no_verdict(&thrown)],
        Vec::new(),
    ));
    assert_eq!(
        crate::release_gate::holds::gate_holds(&reviewed),
        ExportGateView::default()
    );
    assert!(release(package_of(&reviewed)).is_ok());
}

// ── the Engine Check's No holds the row until it is corrected (design A2b) ────────────────

/// A time before every decision and edit the tests make (`NOW`).
const VERDICT_AT: &str = "2026-11-04T08:00:00Z";
const CHECK_RUN: &str = "insp-1";

fn no_verdict(key: &str) -> camerata_api_types::review_view::EngineCheckVerdict {
    camerata_api_types::review_view::EngineCheckVerdict {
        key: key.to_string(),
        run_id: CHECK_RUN.to_string(),
        right: false,
        wrong: Some(camerata_api_types::review_view::EngineCheckError::WrongSeverity),
        correction: None,
        by: "reviewer".to_string(),
        at: VERDICT_AT.to_string(),
        carried_from: None,
    }
}

fn recorded(
    verdicts: Vec<camerata_api_types::review_view::EngineCheckVerdict>,
    edits: Vec<Edit>,
) -> crate::engine_check::EngineCheckEvidence {
    crate::engine_check::EngineCheckEvidence::Recorded {
        run_id: CHECK_RUN.to_string(),
        verdicts,
        edits,
    }
}

fn engine_check_problems(reviewed: &ReviewedReport) -> Vec<Problem> {
    match release(package_of(reviewed)) {
        Ok(_) => Vec::new(),
        Err(ReleaseError::Blocked(failure)) => {
            check_problems(&failure, CheckId::EngineCheckNoWithoutCorrection)
                .into_iter()
                .cloned()
                .collect()
        }
        Err(other) => panic!("the package must assemble: {other}"),
    }
}

#[test]
fn the_gate_refuses_an_engine_check_no_without_a_correction_and_names_the_site() {
    let sealed = report_of_three().seal();
    let site = at(&sealed, "src/users.rs");
    let reviewed = apply_overlay(&sealed, &[], &[], &[])
        .with_engine_check(recorded(vec![no_verdict(&site.site_key)], Vec::new()));
    let problems = engine_check_problems(&reviewed);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(problems[0].location, "src/users.rs line 21");
    assert_eq!(problems[0].evidence.as_deref(), Some(site.rule_id.as_str()));
    // A Yes on the same site holds nothing.
    let yes = camerata_api_types::review_view::EngineCheckVerdict {
        right: true,
        wrong: None,
        ..no_verdict(&site.site_key)
    };
    let reviewed =
        apply_overlay(&sealed, &[], &[], &[]).with_engine_check(recorded(vec![yes], Vec::new()));
    assert!(engine_check_problems(&reviewed).is_empty());
    // And a store nobody consulted holds nothing (the headless export has no store).
    let reviewed = apply_overlay(&sealed, &[], &[], &[]);
    assert!(engine_check_problems(&reviewed).is_empty());
}

#[test]
fn a_correction_clears_an_engine_check_no_at_the_gate() {
    let sealed = report_of_three().seal();
    let site = at(&sealed, "src/users.rs");
    let key = site.site_key.clone();

    // A decision made after the verdict.
    let reviewed = apply_overlay(
        &sealed,
        &[decision(
            "dec-000001",
            &key,
            DecisionState::FalsePositive,
            "",
        )],
        &[],
        &[],
    )
    .with_engine_check(recorded(vec![no_verdict(&key)], Vec::new()));
    assert!(engine_check_problems(&reviewed).is_empty());

    // An edit made after the verdict.
    let edit = edit_of(1, &site, EditField::Fix, "", "Bind the parameters.");
    let reviewed = apply_overlay(&sealed, &[], std::slice::from_ref(&edit), &[])
        .with_engine_check(recorded(vec![no_verdict(&key)], vec![edit]));
    assert!(engine_check_problems(&reviewed).is_empty());

    // A correction the verdict names.
    let named = camerata_api_types::review_view::EngineCheckVerdict {
        correction: Some(camerata_api_types::review_view::CorrectionRef::Decision(
            "dec-000001".to_string(),
        )),
        ..no_verdict(&key)
    };
    let reviewed = apply_overlay(
        &sealed,
        &[decision(
            "dec-000001",
            &key,
            DecisionState::FalsePositive,
            "",
        )],
        &[],
        &[],
    )
    .with_engine_check(recorded(vec![named], Vec::new()));
    assert!(engine_check_problems(&reviewed).is_empty());

    // A decision made BEFORE the verdict is not a correction of it.
    let earlier = Decision {
        decided_at: "2026-11-04T07:00:00Z".to_string(),
        ..decision("dec-000001", &key, DecisionState::FalsePositive, "")
    };
    let reviewed = apply_overlay(&sealed, &[earlier], &[], &[])
        .with_engine_check(recorded(vec![no_verdict(&key)], Vec::new()));
    assert_eq!(engine_check_problems(&reviewed).len(), 1);
}

// ── an Engine Check No on a thrown-out finding is held too (design A10 item 2) ────────────

/// A row the engine throws out when the report seals: a placeholder rule id.
fn thrown_out_row() -> Finding {
    Finding {
        repo: "acme/portal".to_string(),
        path: "lib/placeholder_zone.ts".to_string(),
        line: 8,
        rule_id: "AI-TYPESCRIPT-PLACEHOLDER".to_string(),
        severity: "low".to_string(),
        snippet: "x".to_string(),
        detail: "placeholder \u{2014} x".to_string(),
        ..Finding::default()
    }
}

/// A sealed report whose one thrown-out row is the placeholder above, and that row's key.
fn sealed_with_a_thrown_out_row() -> (crate::onboard::SealedReport, String) {
    let mut report = report_of_three();
    report.findings.push(thrown_out_row());
    let sealed = report.seal();
    assert_eq!(
        sealed.discarded.len(),
        1,
        "the placeholder row is thrown out"
    );
    let key = sealed.discarded[0].site_key.clone();
    assert!(!key.is_empty());
    (sealed, key)
}

const THROWN_OUT_PLACE: &str = "lib/placeholder_zone.ts line 8";

#[test]
fn the_gate_refuses_an_engine_check_no_on_a_thrown_out_finding_and_names_it() {
    use camerata_api_types::review_view::HoldReason;

    let (sealed, key) = sealed_with_a_thrown_out_row();
    let reviewed = apply_overlay(&sealed, &[], &[], &[])
        .with_engine_check(recorded(vec![no_verdict(&key)], Vec::new()));
    let problems = engine_check_problems(&reviewed);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(problems[0].location, THROWN_OUT_PLACE);
    assert_eq!(
        problems[0].evidence.as_deref(),
        Some("AI-TYPESCRIPT-PLACEHOLDER")
    );
    assert!(
        problems[0].message.contains("threw") || problems[0].message.contains("thrown"),
        "the problem says the engine threw the finding out: {}",
        problems[0].message
    );

    // The panel lists the same row, for the same reason.
    let view = crate::release_gate::holds::gate_holds(&reviewed);
    let rows: Vec<_> = view
        .held
        .iter()
        .filter(|h| h.reason == HoldReason::EngineCheckNoWithoutCorrection)
        .collect();
    assert_eq!(rows.len(), 1, "{view:?}");
    assert_eq!(rows[0].key, key);
    assert_eq!(
        (rows[0].path.as_str(), rows[0].line),
        ("lib/placeholder_zone.ts", 8)
    );

    // A Yes on the same thrown-out row holds nothing, and neither does a store nobody consulted.
    let yes = camerata_api_types::review_view::EngineCheckVerdict {
        right: true,
        wrong: None,
        ..no_verdict(&key)
    };
    let reviewed =
        apply_overlay(&sealed, &[], &[], &[]).with_engine_check(recorded(vec![yes], Vec::new()));
    assert!(engine_check_problems(&reviewed).is_empty());
    let reviewed = apply_overlay(&sealed, &[], &[], &[]);
    assert!(engine_check_problems(&reviewed).is_empty());
}

#[test]
fn restoring_a_thrown_out_no_puts_it_in_its_rule_node_held_until_it_is_decided() {
    use camerata_api_types::review_view::HoldReason;

    let (sealed, key) = sealed_with_a_thrown_out_row();
    let restore = decision(
        "dec-000001",
        &key,
        DecisionState::EngineRestored,
        "a real one",
    );
    let reviewed = apply_overlay(&sealed, std::slice::from_ref(&restore), &[], &[])
        .with_engine_check(recorded(vec![no_verdict(&key)], Vec::new()));
    assert!(reviewed.report().discarded.is_empty(), "the row is back");
    assert!(
        reviewed.report().findings.iter().any(|f| f.site_key == key),
        "the row is back among the kept rows"
    );

    // Still refused: a restore is not a ruling, so the No stays uncorrected AND the restore is
    // held until decided.
    assert_eq!(engine_check_problems(&reviewed).len(), 1);
    let view = crate::release_gate::holds::gate_holds(&reviewed);
    let reasons: Vec<HoldReason> = view
        .held
        .iter()
        .filter(|h| h.key == key)
        .map(|h| h.reason)
        .collect();
    assert!(
        reasons.contains(&HoldReason::RestoredWithoutDecision),
        "{reasons:?}"
    );
    assert_eq!(
        restored_without_decision(&reviewed.report().findings, &reviewed).len(),
        1
    );
    // It sits in its rule node, not in the thrown-out one.
    let row = view.held.iter().find(|h| h.key == key).unwrap();
    assert!(
        !row.node_id.is_empty() && !crate::review_tree::is_thrown_out_id(&row.node_id),
        "{row:?}"
    );

    // Decided, both holds clear and the package goes through.
    let ruling = decision("dec-000002", &key, DecisionState::Confirmed, "");
    let reviewed = apply_overlay(&sealed, &[restore, ruling], &[], &[])
        .with_engine_check(recorded(vec![no_verdict(&key)], Vec::new()));
    assert!(engine_check_problems(&reviewed).is_empty());
    assert!(restored_without_decision(&reviewed.report().findings, &reviewed).is_empty());
    assert!(release(package_of(&reviewed)).is_ok());
}

#[test]
fn a_correction_that_confirms_the_throw_out_clears_the_hold_and_the_row_stays_out() {
    let (sealed, key) = sealed_with_a_thrown_out_row();
    let correction = decision(
        "dec-000001",
        &key,
        DecisionState::FalsePositive,
        "rightly out",
    );

    // A decision made after the verdict.
    let reviewed = apply_overlay(&sealed, std::slice::from_ref(&correction), &[], &[])
        .with_engine_check(recorded(vec![no_verdict(&key)], Vec::new()));
    assert!(engine_check_problems(&reviewed).is_empty());
    assert!(
        crate::release_gate::holds::gate_holds(&reviewed)
            .held
            .iter()
            .all(|h| h.key != key),
        "the panel no longer lists it"
    );
    assert_eq!(
        reviewed.report().discarded.len(),
        1,
        "the row stays thrown out"
    );
    let released = release(package_of(&reviewed)).expect("the gate lets the package through");
    for (name, bytes) in read_zip_entries(&released.bytes).expect("zip") {
        let text = if name.ends_with(".xlsx") {
            xlsx_strings(&bytes).expect("strings").join("\n")
        } else {
            String::from_utf8_lossy(&bytes).into_owned()
        };
        assert!(
            !text.contains("placeholder_zone"),
            "the thrown-out row is in {name}"
        );
    }

    // A correction the verdict names.
    let named = camerata_api_types::review_view::EngineCheckVerdict {
        correction: Some(camerata_api_types::review_view::CorrectionRef::Decision(
            "dec-000001".to_string(),
        )),
        ..no_verdict(&key)
    };
    let reviewed = apply_overlay(&sealed, std::slice::from_ref(&correction), &[], &[])
        .with_engine_check(recorded(vec![named], Vec::new()));
    assert!(engine_check_problems(&reviewed).is_empty());

    // A decision made BEFORE the verdict is not a correction of it.
    let earlier = Decision {
        decided_at: "2026-11-04T07:00:00Z".to_string(),
        ..correction
    };
    let reviewed = apply_overlay(&sealed, &[earlier], &[], &[])
        .with_engine_check(recorded(vec![no_verdict(&key)], Vec::new()));
    assert_eq!(engine_check_problems(&reviewed).len(), 1);
}

#[test]
fn the_gate_refuses_when_the_engine_check_file_cannot_be_read() {
    use crate::engine_check::EngineCheckStore;
    use camerata_api_types::review_view::{EngineCheckError, EngineCheckVerdictReq};

    let sealed = report_of_three().seal();
    let reviewed = apply_overlay(&sealed, &[], &[], &[]);
    let dir = tempfile::tempdir().unwrap();
    let store = EngineCheckStore::at(dir.path().to_path_buf());
    // A Yes only: the file exists and holds no No, so a readable store refuses nothing.
    let key = at(&sealed, "src/users.rs").site_key;
    let yes = EngineCheckVerdictReq {
        right: true,
        wrong: None,
        correction: None,
        by: String::new(),
    };
    store
        .record("p", &key, &yes, CHECK_RUN, VERDICT_AT)
        .unwrap();
    let readable =
        reviewed
            .clone()
            .with_engine_check(store.evidence_for("p", CHECK_RUN, Vec::new()));
    assert!(engine_check_problems(&readable).is_empty());

    // The file is damaged after the store opened: the gate reads it as it is now.
    let path = store.file_for("p").expect("a file-backed store");
    std::fs::write(&path, b"{ not json").unwrap();
    let damaged =
        reviewed
            .clone()
            .with_engine_check(store.evidence_for("p", CHECK_RUN, Vec::new()));
    let problems = engine_check_problems(&damaged);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].file.ends_with("p.json"),
        "the problem names the file: {:?}",
        problems[0]
    );

    // And the file the store moved aside at open (a restart over a damaged file) refuses too.
    let reopened = EngineCheckStore::at(dir.path().to_path_buf());
    assert!(reopened.is_corrupt("p"));
    let moved_aside = reviewed.with_engine_check(reopened.evidence_for("p", CHECK_RUN, Vec::new()));
    let problems = engine_check_problems(&moved_aside);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].file.ends_with("p.json"), "{:?}", problems[0]);

    // The row view lists no row for it (the refusal is the file's, not a site's).
    let view = crate::release_gate::holds::gate_holds(&moved_aside);
    assert!(view.held.is_empty());
    let _ = EngineCheckError::NotARealIssue;
}

// ── a problem split out of a ruled-out one ───────────────────────────────────────────────

const SPLIT_RULE: &str = "SEC-LOGGING-1";

/// The portal's rule SQL row absorbed a place of another rule; the reviewer rules that row out, so
/// the place becomes a problem of its own. Returns the sealed report and the host row's key.
fn sealed_with_a_ruled_out_host() -> (crate::onboard::SealedReport, String) {
    let mut report = scan_report();
    report.findings[0].also_locations = vec![crate::onboard::MergedLocation::site(
        "acme/portal",
        "src/log.rs",
        5,
        SPLIT_RULE,
        "log::info!(\"{}\", token)",
        false,
    )];
    let sealed = report.seal();
    let key = sealed.findings[0].site_key.clone();
    (sealed, key)
}

fn host_ruled_out(key: &str) -> Decision {
    decision(
        "dec-000001",
        key,
        DecisionState::FalsePositive,
        "the value is a constant",
    )
}

fn split_out_key(reviewed: &ReviewedReport) -> String {
    reviewed
        .report()
        .findings
        .iter()
        .find(|f| f.rule_id == SPLIT_RULE)
        .expect("the split-out problem")
        .site_key
        .clone()
}

#[test]
fn the_gate_refuses_a_package_until_each_split_out_problem_has_its_own_decision() {
    use camerata_api_types::review_view::HoldReason;

    let (sealed, host) = sealed_with_a_ruled_out_host();
    let ruled_out = host_ruled_out(&host);
    let reviewed = apply_overlay(&sealed, std::slice::from_ref(&ruled_out), &[], &[]);
    let split = split_out_key(&reviewed);

    // The ruling on the host is not a ruling on the split-out problem.
    match release(package_of(&reviewed)) {
        Err(ReleaseError::Blocked(failure)) => {
            let problems = check_problems(&failure, CheckId::SplitOutWithoutDecision);
            assert_eq!(problems.len(), 1, "{:?}", failure.report);
            assert!(problems[0].location.contains("src/log.rs"), "{problems:?}");
        }
        other => panic!("an undecided split-out problem must block the release: {other:?}"),
    }
    let view = crate::release_gate::holds::gate_holds(&reviewed);
    assert!(
        view.held
            .iter()
            .any(|h| h.key == split && h.reason == HoldReason::SplitOutWithoutDecision),
        "{view:?}"
    );
    assert!(crate::release_gate::holds::hold_set(&reviewed)
        .awaiting_a_ruling
        .contains(&split));

    // Its own decision releases it.
    let decided = apply_overlay(
        &sealed,
        &[
            ruled_out,
            decision("dec-000002", &split, DecisionState::Confirmed, ""),
        ],
        &[],
        &[],
    );
    assert!(
        super::held::split_out_without_decision(&decided.report().findings, &decided).is_empty()
    );
    assert!(release(package_of(&decided)).is_ok());
}

#[test]
fn a_package_with_a_decided_split_out_problem_goes_through_the_gate_and_builds_the_workbook() {
    let (sealed, host) = sealed_with_a_ruled_out_host();
    let ruled_out = host_ruled_out(&host);
    let undecided = apply_overlay(&sealed, std::slice::from_ref(&ruled_out), &[], &[]);
    let split = split_out_key(&undecided);
    assert!(
        matches!(
            release(package_of(&undecided)),
            Err(ReleaseError::Blocked(_))
        ),
        "refused while undecided"
    );

    let decided = apply_overlay(
        &sealed,
        &[
            ruled_out,
            decision("dec-000002", &split, DecisionState::Confirmed, ""),
        ],
        &[],
        &[],
    );
    let package = package_of(&decided);
    let xlsx = package.xlsx.clone();
    let released = release(package);
    assert!(
        released.is_ok(),
        "released once decided: {:?}",
        released.err()
    );

    // The client workbook carries the problem and the neutral note, and never the internal
    // bookkeeping key.
    let mut text = String::new();
    for name in crate::release_gate::archive::xlsx_sheet_names(&xlsx).unwrap() {
        for row in crate::release_gate::archive::xlsx_sheet_grid(&xlsx, &name).unwrap() {
            text.push_str(&row.join("\t"));
            text.push('\n');
        }
    }
    assert!(text.contains("src/log.rs"), "the workbook lists the place");
    assert!(
        text.contains(crate::report_export::unfold::UNFOLD_CLIENT_NOTE),
        "the workbook carries the neutral note"
    );
    assert!(!text.contains(crate::report_export::unfold::UNFOLDED_FROM_CAPTURE));
}

// ── a split rule with no decision (Zach's ruling on amendment A3, 2026-11-20) ─────────────

mod split_rules {
    use camerata_api_types::audit::{OptionCensus, RuleConvention, StandardState};
    use camerata_api_types::decisions::{StandardChoice, StandardRuling};

    use super::*;

    const SPLIT_RULE: &str = "ARCH-TRIGGER-ENV-1";

    fn report_with_a_split_rule() -> ScanReport {
        let mut report = scan_report();
        let opt = |id: &str, label: &str| OptionCensus {
            option_id: id.into(),
            label: label.into(),
            count: Some(1),
            ..OptionCensus::default()
        };
        report.conventions = vec![RuleConvention {
            repo: "acme/portal".into(),
            rule_id: SPLIT_RULE.into(),
            default_option_id: Some("a".into()),
            judged_option_id: Some("a".into()),
            assessed_places: Some(2),
            places_recorded: true,
            options: vec![opt("a", "Option A"), opt("b", "Option B")],
            standard: StandardState::default(),
            ..RuleConvention::default()
        }];
        report
    }

    fn ruling(choice: StandardChoice) -> StandardRuling {
        StandardRuling {
            id: "std-000001".into(),
            repo: "acme/portal".into(),
            rule_id: SPLIT_RULE.into(),
            choice,
            reason: String::new(),
            decided_by: "z".into(),
            decided_at: NOW.into(),
            run_id: "insp-1".into(),
            engine_version: "0".into(),
            revoked_at: None,
        }
    }

    fn split_problems(reviewed: &ReviewedReport, internal: bool) -> Vec<Problem> {
        let mut options = client_options();
        options.internal = internal;
        let json = build_report_json(reviewed, None, &options);
        let data = render_data_json(&json).expect("data.json renders");
        let package = assemble_package(
            reviewed,
            None,
            &options,
            "acme-inspection",
            (json, data, b"%PDF-1.7 stand-in for the gate tests".to_vec()),
        )
        .expect("the package assembles");
        let released = if internal {
            release_internal(package)
        } else {
            release(package)
        };
        match released {
            Ok(_) => Vec::new(),
            Err(ReleaseError::Blocked(failure)) => {
                check_problems(&failure, CheckId::SplitRuleWithoutDecision)
                    .into_iter()
                    .cloned()
                    .collect()
            }
            Err(other) => panic!("the package must assemble: {other}"),
        }
    }

    #[test]
    fn the_gate_refuses_a_client_package_while_a_split_rule_has_no_decision() {
        let sealed = report_with_a_split_rule().seal();
        let reviewed = apply_overlay(&sealed, &[], &[], &[]);
        let problems = split_problems(&reviewed, false);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(
            problems[0].message.contains(SPLIT_RULE),
            "{:?}",
            problems[0]
        );
        assert!(
            problems[0].message.contains("Accept an option")
                && problems[0].message.contains("leave it to the client"),
            "{:?}",
            problems[0]
        );
        let view = crate::release_gate::holds::gate_holds(&reviewed);
        assert!(view.is_blocked());
        assert_eq!(view.split_rules.len(), 1);
        assert_eq!(view.split_rules[0].rule_id, SPLIT_RULE);
    }

    /// The owner's ruling of 2026-12-26: a rule that only notes which way the app does it holds
    /// nothing, and every other split rule still does.
    #[test]
    fn a_split_rule_that_only_notes_the_way_holds_nothing() {
        let mut report = report_with_a_split_rule();
        let mut noted = report.conventions[0].clone();
        noted.rule_id = "ACME-NOTES-THE-WAY-1".into();
        noted.note_only = true;
        report.conventions.push(noted);
        for (conventions, held) in [
            (report.conventions[1..].to_vec(), 0),
            (report.conventions, 1),
        ] {
            let mut report = report_with_a_split_rule();
            report.conventions = conventions;
            let sealed = report.seal();
            let reviewed = apply_overlay(&sealed, &[], &[], &[]);
            let problems = split_problems(&reviewed, false);
            assert_eq!(problems.len(), held, "{problems:?}");
            assert!(problems.iter().all(|p| p.message.contains(SPLIT_RULE)));
            let view = crate::release_gate::holds::gate_holds(&reviewed);
            assert_eq!(view.split_rules.len(), held);
        }
    }

    #[test]
    fn accepting_an_option_or_leaving_it_to_the_client_clears_the_hold() {
        let sealed = report_with_a_split_rule().seal();
        for choice in [
            StandardChoice::Accept {
                option_id: "a".into(),
            },
            StandardChoice::LeaveToClient,
        ] {
            let reviewed = crate::report_export::apply_overlay_with_standards(
                &sealed,
                &[],
                &[],
                &[],
                &[ruling(choice)],
            );
            assert!(split_problems(&reviewed, false).is_empty());
            assert!(!crate::release_gate::holds::gate_holds(&reviewed).is_blocked());
        }
    }

    #[test]
    fn an_internal_package_keeps_shipping_with_a_split_rule_undecided() {
        let sealed = report_with_a_split_rule().seal();
        let reviewed = apply_overlay(&sealed, &[], &[], &[]);
        assert!(split_problems(&reviewed, true).is_empty());
    }
}
