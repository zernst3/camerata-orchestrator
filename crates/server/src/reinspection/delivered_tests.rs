use std::collections::HashMap;

use super::*;
use crate::inspections::{InspectionEntry, InspectionKind, InspectionStore};
use crate::onboard::{MergedLocation, ScanReport};
use crate::report_export::DispositionWire;
use crate::tests::client_package::{finding, inspected, released_zip};

const REPO: &str = "acme/web";

fn decided(state: &str, reason: &str) -> DispositionWire {
    DispositionWire {
        state: state.to_string(),
        reason: reason.to_string(),
        bucket: String::new(),
        confirmed_by_client: true,
    }
}

/// Five rows: a confirmed critical one with an absorbed place, an accepted high one, two at one
/// place, and one ruled out. Plus the decisions on them.
fn sample() -> (ScanReport, HashMap<String, DispositionWire>) {
    let mut merged = finding(REPO, "ACME-AUTH-1", "src/a.ts", 10, "critical");
    merged.also_locations = vec![MergedLocation::site(
        REPO,
        "src/b.ts",
        4,
        "ACME-AUTH-2",
        "let copied = read();",
        false,
    )];
    let report = inspected(
        REPO,
        vec![
            merged,
            finding(REPO, "ACME-LOG-1", "src/c.ts", 20, "high"),
            finding(REPO, "ACME-A-1", "src/d.ts", 30, "medium"),
            finding(REPO, "ACME-B-1", "src/d.ts", 30, "low"),
            finding(REPO, "ACME-NOISE-1", "src/e.ts", 40, "medium"),
        ],
    );
    let key = |rule: &str| {
        let f = report.findings.iter().find(|f| f.rule_id == rule);
        f.expect("the row").site_key.clone()
    };
    let decisions = HashMap::from([
        (key("ACME-AUTH-1"), decided("Confirmed", "")),
        (key("ACME-LOG-1"), decided("Ignored", "Internal tool only.")),
        (
            key("ACME-NOISE-1"),
            decided("FalsePositive", "Not reachable."),
        ),
    ]);
    (report, decisions)
}

fn frozen() -> (DeliveredRows, crate::release_gate::ReleasedZip) {
    let (report, decisions) = sample();
    let (reviewed, zip) = released_zip(report, None, &decisions);
    let rows = freeze(&zip, &zip.package_record(), &reviewed).expect("frozen");
    (rows, zip)
}

fn row<'a>(rows: &'a DeliveredRows, rule: &str) -> &'a DeliveredRow {
    rows.rows
        .iter()
        .find(|r| r.places[0].rule_id == rule)
        .unwrap_or_else(|| panic!("no row of {rule}"))
}

#[test]
fn the_frozen_rows_are_the_rows_of_the_package_one_for_one() {
    let (kept, zip) = frozen();
    let files = read_zip_entries(&zip.bytes).expect("the zip reads");
    let json: Value = serde_json::from_slice(&files[INSPECTION_JSON]).expect("json");
    let printed = json["findings"].as_array().expect("rows");
    let mine: Vec<&DeliveredRow> = kept
        .rows
        .iter()
        .filter(|r| r.list == DeliveredList::Findings)
        .collect();
    assert_eq!(mine.len(), printed.len());
    for (mine, printed) in mine.iter().zip(printed) {
        assert_eq!(printed["site_id"], mine.id.0.as_str());
        assert_eq!(printed["severity"], mine.severity.word());
        assert_eq!(printed["path"], mine.places[0].path.as_str());
        assert_eq!(printed["line"], mine.places[0].line);
        assert_eq!(printed["rule_id"], mine.places[0].rule_id.as_str());
        assert_eq!(printed["snippet"], mine.places[0].code.as_str());
        assert_eq!(site_id(&mine.site_key), mine.id.0);
    }
    assert_eq!(kept.package.0, zip.package_record().zip_sha256);

    // The problems are the package's own count, severity by severity.
    let counted = |tier: Severity| {
        kept.problems()
            .iter()
            .filter(|(head, _)| head.severity.counted() == tier)
            .count()
    };
    let by = &json["counts"]["problems"]["by_severity"];
    assert_eq!(by["critical"], counted(Severity::Critical));
    assert_eq!(by["high"], counted(Severity::High));
    assert_eq!(by["medium"], counted(Severity::Medium));
    assert_eq!(by["low"], counted(Severity::Low));
    assert_eq!(kept.problems().len(), 3, "two rows at one place are one");
}

#[test]
fn a_row_keeps_its_places_its_decision_and_who_found_it() {
    let (kept, _) = frozen();
    let merged = row(&kept, "ACME-AUTH-1");
    let places: Vec<_> = merged
        .places
        .iter()
        .map(|p| (p.role, p.path.as_str(), p.line, p.rule_id.as_str()))
        .collect();
    assert_eq!(
        places,
        [
            (PlaceRole::Own, "src/a.ts", 10, "ACME-AUTH-1"),
            (PlaceRole::Absorbed, "src/b.ts", 4, "ACME-AUTH-2"),
        ]
    );
    assert_eq!(merged.producer, Producer::Model);
    assert_eq!(merged.decision.as_ref().expect("decided").kind, "Confirmed");
    assert!(!merged
        .decision
        .as_ref()
        .expect("decided")
        .agreed_not_to_fix());

    let accepted = row(&kept, "ACME-LOG-1").decision.as_ref();
    assert!(accepted.expect("decided").agreed_not_to_fix());

    let out = row(&kept, "ACME-NOISE-1");
    assert_eq!(out.list, DeliveredList::RuledOut);
    assert!(!out.is_problem());
    assert!(row(&kept, "ACME-B-1").carried_by.is_some());
}

#[test]
fn a_later_decision_changes_nothing_and_a_second_export_adds_its_own() {
    let store = InspectionStore::new();
    let (report, decisions) = sample();
    let entry = InspectionEntry::from_report("p", report.clone(), InspectionKind::Full);
    store.append(entry).expect("saved");

    let release = |decisions: &HashMap<String, DispositionWire>| {
        let (reviewed, zip) = released_zip(report.clone(), None, decisions);
        let record = zip.package_record();
        let rows = freeze(&zip, &record, &reviewed).expect("frozen");
        store.set_package("p", record).expect("saved");
        assert!(store.keep_delivered("p", rows.clone()).expect("saved"));
        // The same package again adds nothing.
        assert!(store.keep_delivered("p", rows.clone()).expect("saved"));
        rows
    };
    let first = release(&decisions);
    let mut changed = decisions.clone();
    changed.retain(|_, d| d.state != "FalsePositive");
    let second = release(&changed);
    assert_ne!(first, second);
    assert_eq!(
        store.latest("p").expect("the entry").delivered,
        [first, second]
    );
}

#[test]
fn another_report_under_the_same_inspection_keeps_what_was_delivered_and_reviewed() {
    use crate::reinspection::after_fixes::{fixture::Case, AfterFixes};
    let store = InspectionStore::new();
    let (report, decisions) = sample();
    let mut entry = InspectionEntry::from_report("p", report.clone(), InspectionKind::Full);
    let review = AfterFixes {
        verification: Case::new().verify(),
        events: Vec::new(),
    };
    entry.after_fixes = Some(review.clone());
    let id = store.append(entry).expect("saved").id;
    let (reviewed, zip) = released_zip(report.clone(), None, &decisions);
    let record = zip.package_record();
    let rows = freeze(&zip, &record, &reviewed).expect("frozen");
    store.set_package("p", record).expect("saved");
    assert!(store.keep_delivered("p", rows.clone()).expect("saved"));

    let mut other = report;
    other.message = Some("another report".to_string());
    let same = || {
        let entry = store.latest("p").expect("the entry");
        assert_eq!(entry.report.message.as_deref(), Some("another report"));
        assert_eq!(entry.delivered, std::slice::from_ref(&rows));
        assert_eq!(entry.after_fixes, Some(review.clone()));
    };
    assert!(store.replace_report(&id, other.clone()).expect("saved"));
    same();
    assert!(store.update_latest_report("p", other).expect("saved"));
    same();
}

#[test]
fn rows_of_a_package_the_project_does_not_have_are_not_kept() {
    let store = InspectionStore::new();
    let (report, _) = sample();
    let entry = InspectionEntry::from_report("p", report, InspectionKind::Full);
    store.append(entry).expect("saved");
    let (rows, _) = frozen();
    assert!(!store.keep_delivered("p", rows.clone()).expect("no write"));
    assert!(!store.keep_delivered("other", rows).expect("no write"));
    assert!(store.latest("p").expect("the entry").delivered.is_empty());
}

#[test]
fn a_package_that_cannot_be_read_back_keeps_nothing() {
    let (report, decisions) = sample();
    let (reviewed, mut zip) = released_zip(report, None, &decisions);
    // The rows of another report: the package names rows this one does not have.
    let other = inspected(REPO, vec![finding(REPO, "ACME-X-1", "src/x.ts", 1, "low")]);
    let (stranger, _) = released_zip(other, None, &HashMap::new());
    assert!(matches!(
        freeze(&zip, &zip.package_record(), &stranger),
        Err(FreezeError::UnknownRow { .. })
    ));
    zip.bytes = b"not a zip".to_vec();
    assert!(matches!(
        freeze(&zip, &zip.package_record(), &reviewed),
        Err(FreezeError::Package(_))
    ));
}

#[test]
fn a_place_the_package_counts_once_is_one_problem() {
    // A critical row the client accepted and an open high one at the same line. The package
    // prints no `carried_by` for them, and counts the place once.
    let report = inspected(
        REPO,
        vec![
            finding(REPO, "ACME-OPEN-1", "src/a.ts", 10, "high"),
            finding(REPO, "ACME-ACC-1", "src/a.ts", 10, "critical"),
            finding(REPO, "ACME-ONE-1", "src/b.ts", 20, "low"),
        ],
    );
    let key = |rule: &str| {
        let f = report.findings.iter().find(|f| f.rule_id == rule);
        f.expect("the row").site_key.clone()
    };
    let decisions = HashMap::from([
        (key("ACME-ACC-1"), decided("Ignored", "Accepted.")),
        (key("ACME-OPEN-1"), decided("Confirmed", "")),
    ]);
    let (reviewed, zip) = released_zip(report, None, &decisions);
    let files = read_zip_entries(&zip.bytes).expect("the zip reads");
    let json: Value = serde_json::from_slice(&files[INSPECTION_JSON]).expect("json");
    let printed = json["findings"].as_array().expect("rows");
    assert!(printed.iter().all(|r| r["carried_by"] == ""));
    assert_eq!(json["counts"]["problems"]["total"], 2);

    let kept = freeze(&zip, &zip.package_record(), &reviewed).expect("frozen");
    let problems = kept.problems();
    assert_eq!(problems.len(), 2);
    let (head, carried) = problems
        .iter()
        .find(|(head, _)| head.places[0].line == 10)
        .expect("the place");
    assert_eq!(head.severity, Severity::Critical);
    assert_eq!(carried.len(), 1);
    assert_eq!(carried[0].places[0].rule_id, "ACME-OPEN-1");
}

/// The released package with one of its files changed, as a whole zip with its own hash.
fn changed(
    zip: &crate::release_gate::ReleasedZip,
    file: &str,
    change: impl Fn(&mut Value),
) -> crate::release_gate::ReleasedZip {
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, mut bytes) in read_zip_entries(&zip.bytes).expect("the zip reads") {
        if name == file {
            let mut json: Value = serde_json::from_slice(&bytes).expect("json");
            change(&mut json);
            bytes = json.to_string().into_bytes();
        }
        writer
            .start_file(name, zip::write::SimpleFileOptions::default())
            .expect("a file");
        std::io::Write::write_all(&mut writer, &bytes).expect("written");
    }
    crate::release_gate::ReleasedZip {
        stem: zip.stem.clone(),
        bytes: writer.finish().expect("a zip").into_inner(),
        report: crate::release_gate::GateReport::default(),
    }
}

#[test]
fn a_damaged_package_is_refused_and_never_kept_in_part() {
    let (report, decisions) = sample();
    let (reviewed, zip) = released_zip(report, None, &decisions);
    let kept = |zip: &crate::release_gate::ReleasedZip| {
        freeze(zip, &zip.package_record(), &reviewed).map(|_| ())
    };
    assert_eq!(kept(&changed(&zip, INSPECTION_JSON, |_| ())), Ok(()));

    // The record of another package.
    let other = changed(&zip, INSPECTION_JSON, |_| ()).package_record();
    assert_eq!(
        freeze(&zip, &other, &reviewed).map(|_| ()),
        Err(FreezeError::OtherPackage)
    );
    // A field that is not there at all, in either list.
    for field in ["carried_by", "kind", "disposition_kind"] {
        let without = |row: &mut Value| {
            row.as_object_mut().expect("a row").remove(field);
        };
        let live = changed(&zip, INSPECTION_JSON, |json| {
            without(&mut json["findings"][1])
        });
        let out = changed(&zip, FALSE_POSITIVES_JSON, |json| without(&mut json[0]));
        for (damaged, file) in [(live, INSPECTION_JSON), (out, FALSE_POSITIVES_JSON)] {
            match kept(&damaged) {
                Err(FreezeError::File { file: named, why }) => {
                    assert_eq!(named, file);
                    assert!(why.ends_with(&format!("has no {field}")), "{why}");
                }
                other => panic!("{field}: {other:?}"),
            }
        }
    }
    // Rows that are missing, whichever list they are missing from.
    let drop_row = |rule: &'static str| {
        move |json: &mut Value| {
            let rows = json["findings"].as_array_mut().expect("rows");
            rows.retain(|r| r["rule_id"] != rule);
        }
    };
    let gone = |damaged| match kept(&damaged) {
        Err(FreezeError::Counts {
            what,
            counted,
            kept,
        }) => (what, counted, kept),
        other => panic!("{other:?}"),
    };
    let head = changed(&zip, INSPECTION_JSON, drop_row("ACME-LOG-1"));
    assert_eq!(gone(head), ("rows", 5, 4));
    let out = changed(&zip, FALSE_POSITIVES_JSON, |json| {
        *json = Value::Array(vec![])
    });
    assert_eq!(gone(out), ("rows", 5, 4));
    // The right number of rows, and another number of problems than the package counts.
    let recounted = changed(&zip, INSPECTION_JSON, |json| {
        json["counts"]["problems"]["total"] = 2.into();
    });
    assert_eq!(gone(recounted), ("problems", 2, 3));
}

/// An advisory of `coord` in the lock file.
fn advisory(coord: &str, severity: &str, id: &str) -> Finding {
    let mut f = finding(
        REPO,
        crate::dep_audit::DEP_AUDIT_RULE_ID,
        "package-lock.json",
        0,
        severity,
    );
    f.snippet = coord.to_string();
    f.detail = format!("{id} affects {coord}");
    f.captures.insert("advisory".to_string(), id.to_string());
    f
}

/// The package counts its problems and its dependency advisories apart, and prints both numbers.
#[test]
fn dependency_advisories_are_kept_and_counted_as_the_package_counts_them() {
    let (mut report, mut decisions) = sample();
    // Two of one package, which the review tree has as one place, and one of another.
    report.findings.extend([
        advisory("left-pad@1.0.0", "high", "GHSA-made-up-1"),
        advisory("left-pad@1.0.0", "medium", "GHSA-made-up-2"),
        advisory("right-pad@2.0.0", "low", "GHSA-made-up-3"),
    ]);
    report.assign_site_keys();
    for f in report.findings.iter().filter(|f| f.line == 0) {
        decisions.insert(f.site_key.clone(), decided("Confirmed", ""));
    }
    let (reviewed, zip) = released_zip(report, None, &decisions);
    let kept = freeze(&zip, &zip.package_record(), &reviewed).expect("frozen");
    let files = read_zip_entries(&zip.bytes).expect("the zip reads");
    let json: Value = serde_json::from_slice(&files[INSPECTION_JSON]).expect("json");
    let of = |list: DeliveredList| {
        let problems = kept.problems();
        problems
            .iter()
            .filter(|(head, _)| head.list == list)
            .count()
    };
    assert_eq!(json["counts"]["problems"]["total"], 3);
    assert_eq!(of(DeliveredList::Findings), 3);
    assert_eq!(json["counts"]["rows"]["dependency"], 3);
    assert_eq!(of(DeliveredList::Dependencies), 3);

    let recounted = changed(&zip, INSPECTION_JSON, |json| {
        json["counts"]["rows"]["dependency"] = 2.into();
    });
    assert_eq!(
        freeze(&recounted, &recounted.package_record(), &reviewed),
        Err(FreezeError::Counts {
            what: "dependency advisories",
            counted: 2,
            kept: 3
        })
    );
}
