//! #416 and #417: what the kept rows and the link carry over into the inspection of changed code.

use std::collections::HashMap;

use super::delivered::{freeze, DeliveredRows, PlaceRole};
use super::earlier::{link, LinkPurpose};
use crate::inspections::{InspectionEntry, InspectionKind, PackageRecord};
use crate::onboard::AuditedRef;
use crate::report_export::overlay::REVIEWER_HEADLINE_CAPTURE;
use crate::review_tree::FlaggedBy;
use crate::tests::client_package::{finding, inspected, released_zip};

const REPO: &str = "acme/web";
const FROM: &str = "1111111111111111111111111111111111111111";
const TO: &str = "2222222222222222222222222222222222222222";

/// An inspection with one problem, delivered to the client.
struct Kept {
    entry: InspectionEntry,
    rows: DeliveredRows,
    package: PackageRecord,
    /// The headline of the problem as the package prints it.
    printed: String,
}

/// The problem has the title `title`, as the reviewer wrote it.
fn kept(title: &str) -> Kept {
    let mut row = finding(REPO, "ACME-AUTH-1", "src/a.ts", 10, "medium");
    row.detail = format!("{title}{}It is not checked.", crate::ai_audit::HEADLINE_SEP);
    row.captures
        .insert(REVIEWER_HEADLINE_CAPTURE.to_string(), title.to_string());
    row.flagged_by = vec![FlaggedBy {
        rule_id: "ACME-LINT-1".to_string(),
        tool: Some("a linter".to_string()),
        site_key: "the linter's own".to_string(),
        path: "src/lint.ts".to_string(),
        line: 7,
    }];
    let mut report = inspected(REPO, vec![row]);
    report.provenance.audited_refs = vec![AuditedRef {
        repo: REPO.to_string(),
        sha: Some(FROM.to_string()),
        ..AuditedRef::default()
    }];
    let entry = InspectionEntry::from_report("p", report.clone(), InspectionKind::Full);
    let (reviewed, zip) = released_zip(report, None, &HashMap::new());
    let package = zip.package_record();
    let rows = freeze(&zip, &package, &reviewed).expect("frozen");
    let files = crate::release_gate::read_zip_entries(&zip.bytes).expect("the zip reads");
    let json: serde_json::Value =
        serde_json::from_slice(&files["json/inspection.json"]).expect("json");
    let printed = json["findings"][0]["headline"].as_str().expect("printed");
    Kept {
        entry,
        rows,
        package,
        printed: printed.to_string(),
    }
}

#[test]
fn a_kept_row_has_the_reviewers_title_and_the_place_of_another_source() {
    let kept = kept("The visitor is not checked");
    let row = &kept.rows.rows[0];
    assert_eq!(row.headline, kept.printed);
    assert!(
        row.headline.starts_with("The visitor is not checked"),
        "{}",
        row.headline
    );
    let other = row.places.iter().find(|p| p.role == PlaceRole::Collapsed);
    let other = other.expect("the place of the linter");
    assert_eq!(
        (other.path.as_str(), other.line, other.rule_id.as_str()),
        ("src/lint.ts", 7, "ACME-LINT-1")
    );
}

#[test]
fn the_link_names_the_newest_of_two_packages() {
    let old = kept("The visitor is not checked");
    let new = kept("Anyone can open an order");
    let (mut entry, first, second) = (old.entry, old.rows, new.rows);
    assert_ne!(first.package, second.package);
    let expected = second.package.clone();
    entry.package = Some(new.package);
    entry.delivered = vec![first, second];
    let commits = [(REPO.to_string(), TO.to_string())];
    let link = link(&entry, &commits, LinkPurpose::ChangedCode).expect("linked");
    assert_eq!(link.package, expected);
}
