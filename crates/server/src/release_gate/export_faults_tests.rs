//! One fault for each check of the gate, planted in a large package, and the refusal word for word
//! as it was before the gate read a package side by side (#1715).
//!
//! The texts in `export_faults/` were recorded with the gate as it was before that change
//! (commit 09523b49, and 065efdc1 when its checks joined). `CAMERATA_RECORD_FAULTS=1` writes them
//! again, which is right only when a check itself changes. `FINDINGS=3000` takes a package of
//! another size, whose texts have to be recorded first.

use std::fmt::Write as _;

use camerata_api_types::audit::{OptionCensus, RuleConvention};
use camerata_api_types::decisions::{UnsyncedChange, UnsyncedKind};
use camerata_secrets::fixtures::{planted, wallet_hex_key};
use camerata_secrets::SecretShape;
use serde_json::Value;

use super::evasion_tests::zip_of;
use super::export_size::{decided, decided_after, Decided};
use super::tests::rewrite_xlsx_part;
use super::*;
use crate::key_values::{KeyValueRecord, RunKeyValues};
use crate::onboard::ScanReport;

/// How many findings the package has: `FINDINGS`, or as many as a test run without optimisation
/// can bear.
fn size() -> usize {
    let asked = std::env::var("FINDINGS").ok().and_then(|n| n.parse().ok());
    asked.unwrap_or(900)
}

const STAND_IN: &[u8] = b"%PDF-1.7 stand-in for the gate tests";

/// The package an export of `d` makes, up to the compile.
pub(super) fn package_of(d: &Decided) -> ProductPackage {
    let reviewed = &d.reviewed.in_todays_words();
    let named = reviewed
        .with_client_repo_names(&d.options)
        .expect("the repositories have names");
    let (reviewed, options) = named
        .as_ref()
        .map_or((reviewed, &d.options), |(reviewed, options)| {
            (reviewed, options)
        });
    let rules = Some(&d.rules);
    let counts = crate::report_export::report_counts(reviewed, rules, options);
    let report =
        crate::report_export::build_report_json_with_counts(reviewed, rules, options, &counts);
    let data = crate::report_export::render_data_json(&report).expect("data.json renders");
    let made = (report, data, STAND_IN.to_vec());
    assemble_package(reviewed, rules, options, "acme-inspection", made).expect("it assembles")
}

// ---- where a text is planted -------------------------------------------------------------------

/// Change the parsed `bytes` of a JSON file.
fn edited(bytes: &[u8], edit: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut doc = serde_json::from_slice(bytes).expect("the file parses");
    edit(&mut doc);
    serde_json::to_vec_pretty(&doc).expect("it serializes")
}

/// The row in the middle of `json/inspection.json`.
fn in_a_row(p: &mut ProductPackage, field: &str, text: &str) {
    p.findings_json = edited(&p.findings_json, |doc| {
        let rows = doc["findings"].as_array_mut().expect("rows");
        let middle = rows.len() / 2;
        rows[middle][field] = Value::String(text.to_string());
    });
}

fn dataset<'p>(p: &'p mut ProductPackage, name: &str) -> &'p mut Vec<u8> {
    let found = p.datasets.iter_mut().find(|(file, _)| file == name);
    &mut found.unwrap_or_else(|| panic!("{name}")).1
}

/// Another last cell in the row in the middle of `csv/all-findings.csv`.
fn in_a_csv_row(p: &mut ProductPackage, text: &str) {
    let bytes = dataset(p, "csv/all-findings.csv");
    let mut reader = csv::Reader::from_reader(bytes.as_slice());
    let headers = reader.headers().expect("headers").clone();
    let mut rows: Vec<_> = reader.records().map(|r| r.expect("a row")).collect();
    let middle = rows.len() / 2;
    let mut cells: Vec<String> = rows[middle].iter().map(str::to_string).collect();
    let column = headers.iter().position(|h| h == "headline");
    cells[column.expect("a headline")] = text.to_string();
    rows[middle] = cells.into();
    let mut writer = csv::Writer::from_writer(Vec::new());
    writer.write_record(&headers).expect("written");
    for row in &rows {
        writer.write_record(row).expect("written");
    }
    *bytes = writer.into_inner().expect("the bytes");
}

fn in_the_workbook(p: &mut ProductPackage, text: &str) {
    p.xlsx = rewrite_xlsx_part(&p.xlsx, "xl/sharedStrings.xml", |xml| {
        xml.replacen("</sst>", &format!("<si><t>{text}</t></si></sst>"), 1)
    });
}

fn in_the_pdf_data(p: &mut ProductPackage, text: &str) {
    let data = edited(p.data_json.as_bytes(), |doc| {
        doc["a_field_added_tomorrow"] = Value::String(text.to_string());
    });
    p.data_json = String::from_utf8(data).expect("text");
}

// ---- the faults --------------------------------------------------------------------------------

type Spoil = Box<dyn Fn(&mut ProductPackage)>;
/// Puts a text into one place of a package.
type Plant = fn(&mut ProductPackage, &str);
type SpoilFiles = fn(&mut std::collections::BTreeMap<String, Vec<u8>>);

const FOLDER: &str = "/srv/operator-box/inspections";

/// A wallet key with no name beside it, which only the run's own record can recognise.
fn wallet_key() -> String {
    wallet_hex_key(1715).trim_start_matches("0x").to_string()
}

fn record_of_the_wallet_key() -> KeyValueRecord {
    let mut run = RunKeyValues::start();
    let source = format!("const signer = new Wallet(\"0x{}\");\n", wallet_key());
    run.record_files("acme/portal", &[("src/signer.ts".to_string(), source)]);
    run.into_record()
}

/// The faults of a text, each planted in four files, and the faults of one file against another.
fn faults() -> Vec<(String, CheckId, Spoil)> {
    let key = planted(SecretShape::StripeLiveSecretKey).value;
    let texts = [
        ("a key", CheckId::Secrets, key),
        ("a recorded key value", CheckId::Secrets, wallet_key()),
        (
            "a long dash",
            CheckId::ClientTextStyle,
            "one \u{2014} two".to_string(),
        ),
        (
            "a claim",
            CheckId::FrameworkClaimWords,
            "the product is certified".to_string(),
        ),
        (
            "an operator-only name",
            CheckId::InternalNotes,
            "see the rewrite_advisory file".to_string(),
        ),
        (
            "the operator's folder",
            CheckId::OperatorPaths,
            format!("read from {FOLDER}/a"),
        ),
    ];
    let mut all: Vec<(String, CheckId, Spoil)> = Vec::new();
    for (what, check, text) in texts {
        let places: [(&str, Plant); 4] = [
            ("a row of json/inspection.json", |p, t| {
                in_a_row(p, "headline", t);
            }),
            ("a cell of csv/all-findings.csv", in_a_csv_row),
            ("the workbook", in_the_workbook),
            ("the PDF's data", in_the_pdf_data),
        ];
        for (place, plant) in places {
            let text = text.clone();
            all.push((
                format!("{what} in {place}"),
                check,
                Box::new(move |p| {
                    p.operator_roots.push(FOLDER.to_string());
                    if text == wallet_key() {
                        p.key_values = record_of_the_wallet_key();
                    }
                    plant(p, &text);
                }),
            ));
        }
    }
    let mut one = |what: &str, check, spoil: fn(&mut ProductPackage)| {
        all.push((what.to_string(), check, Box::new(spoil)));
    };
    one("a dataset left out", CheckId::DatasetSet, |p| {
        p.datasets.retain(|(name, _)| name != "csv/conventions.csv");
    });
    one("a CSV cell of its own", CheckId::DatasetParity, |p| {
        in_a_csv_row(p, "Another headline");
    });
    one("a formula in a CSV cell", CheckId::DatasetParity, |p| {
        in_a_csv_row(p, "=1+1")
    });
    one("a row the PDF does not have", CheckId::RowParity, |p| {
        let matrix = &mut p.report_json.matrix;
        let rows = [&mut matrix.do_now, &mut matrix.do_next, &mut matrix.plan];
        let with_rows = rows.into_iter().find(|rows| !rows.is_empty());
        with_rows.expect("a row").remove(0);
    });
    one("a severity of its own in ten rows", CheckId::Counts, |p| {
        let rows = dataset(p, "json/all-findings.json");
        *rows = edited(rows, |rows| {
            for row in rows.as_array_mut().expect("rows").iter_mut().take(10) {
                row["severity"] = Value::String("critical".to_string());
            }
        });
    });
    one("another confidentiality line", CheckId::Marking, |p| {
        p.report_json.confidentiality.line.push_str(" (draft)");
    });
    one(
        "a provenance line in the README",
        CheckId::Provenance,
        |p| {
            p.readme.push_str("\nEngine version: 1.2.3\n");
        },
    );
    one("another date on the cover", CheckId::Provenance, |p| {
        let data = edited(p.data_json.as_bytes(), |doc| {
            doc["cover"]["generated_at"] = Value::String("2020-01-01".to_string());
        });
        p.data_json = String::from_utf8(data).expect("text");
    });
    one("a row with another Fix", CheckId::FixParity, |p| {
        in_a_row(p, "fix_id", "Fix 99999");
    });
    one(
        "framework references on one row of a dataset",
        CheckId::FrameworkReferenceParity,
        |p| {
            let rows = dataset(p, "json/all-findings.json");
            *rows = edited(rows, |rows| {
                rows[427]["framework_references"] = Value::Array(Vec::new());
            });
        },
    );
    all
}

/// The faults of a zip that was changed after it was made.
fn faults_of_the_zip() -> [(&'static str, CheckId, SpoilFiles); 3] {
    [
        (
            "a hash that is not the file's",
            CheckId::Manifest,
            |files| {
                let manifest = files.get_mut(MANIFEST_JSON).expect("a manifest");
                *manifest = edited(manifest, |doc| {
                    doc["files"][0]["sha256"] = Value::String("0".repeat(64));
                });
            },
        ),
        (
            "a manifest that does not parse",
            CheckId::Manifest,
            |files| {
                files.insert(MANIFEST_JSON.to_string(), b"{".to_vec());
            },
        ),
        (
            "an inspection.json that does not parse",
            CheckId::DatasetParity,
            |files| {
                let bytes = files.get_mut(INSPECTION_JSON).expect("the rows");
                bytes.truncate(bytes.len() / 2);
            },
        ),
    ]
}

/// The checks that hold rows for the reviewer: a report with one row, or one setting, for each.
fn undecided() -> Decided {
    use crate::engine_discard::ENGINE_RESTORED_CAPTURE;
    use crate::onboard::evidence_check::EVIDENCE_UNVERIFIED_CAPTURE;
    use crate::report_export::overlay::{MERGED_INTO_CAPTURE, MERGED_LABEL_CAPTURE};
    use crate::report_export::unfold::UNFOLDED_FROM_CAPTURE;

    let mark = |report: &mut ScanReport, at: usize, capture: &str, value: &str| {
        let row = &mut report.findings[at];
        row.captures.insert(capture.to_string(), value.to_string());
    };
    let held = [401, 402, 403, 404, 405];
    let mut d = decided_after(size(), &held, |report| {
        mark(report, 401, EVIDENCE_UNVERIFIED_CAPTURE, "not in the file");
        report.findings[402].detail = "I cannot say.".to_string();
        mark(report, 403, ENGINE_RESTORED_CAPTURE, "2026-11-03T09:00:00Z");
        mark(report, 404, UNFOLDED_FROM_CAPTURE, "another-place");
        report.findings[405].severity = "high".to_string();
        mark(report, 406, MERGED_INTO_CAPTURE, "some-target-key");
        mark(
            report,
            406,
            MERGED_LABEL_CAPTURE,
            "Merged into src/db.rs:12",
        );
        let option = |id: &str| OptionCensus {
            option_id: id.into(),
            label: format!("Option {id}"),
            count: Some(1),
            ..OptionCensus::default()
        };
        report.conventions.push(RuleConvention {
            repo: "acme/service-01".into(),
            rule_id: "ARCH-TRIGGER-ENV-1".into(),
            default_option_id: Some("a".into()),
            judged_option_id: Some("a".into()),
            assessed_places: Some(2),
            places_recorded: true,
            options: vec![option("a"), option("b")],
            ..RuleConvention::default()
        });
    });
    d.options.unsynced_changes = vec![UnsyncedChange {
        key: d.reviewed.report().findings[7].site_key.clone(),
        change: UnsyncedKind::Undo,
        decided_at: String::new(),
    }];
    let unreadable = crate::engine_check::EngineCheckEvidence::Unreadable {
        file: "engine-check/acme.json".to_string(),
    };
    d.reviewed = d.reviewed.with_engine_check(unreadable);
    d
}

const HELD: [CheckId; 9] = [
    CheckId::Content,
    CheckId::EvidenceUnverified,
    CheckId::MergedWithoutDecision,
    CheckId::RestoredWithoutDecision,
    CheckId::SplitOutWithoutDecision,
    CheckId::EngineCheckNoWithoutCorrection,
    CheckId::CriticalOrUnsureWithoutDecision,
    CheckId::UnsyncedReviewerChanges,
    CheckId::SplitRuleWithoutDecision,
];

// ---- what the gate says ------------------------------------------------------------------------

/// What is said of `package` zipped as `bytes`: the refusal, and the words that only warn.
fn said(what: &str, package: &ProductPackage, bytes: &[u8], checks: &[CheckId]) -> String {
    let report = gate_report(package, bytes, false);
    for check in checks {
        let found = report.checks.iter().find(|o| o.check == *check);
        assert!(
            found.is_some_and(|o| !o.problems.is_empty()),
            "{what}: {check:?} found nothing: {:?}",
            report.problems().collect::<Vec<_>>()
        );
    }
    let mut said = format!("=== {what}\n");
    if let Some(warnings) = report.warnings_text() {
        writeln!(said, "{warnings}").expect("written");
    }
    if !report.is_clean() {
        let stem = package.stem.clone();
        writeln!(said, "{}", GateFailure { stem, report }).expect("written");
    }
    said
}

/// Every fault, one at a time in one package, and what the gate says of each.
fn everything_said() -> String {
    let mut p = package_of(&decided(size()));
    let bytes = zip_package(&p, STAND_IN).expect("zips");
    let mut all = said("no fault", &p, &bytes, &[]);
    let files = read_zip_entries(&bytes).expect("a zip");
    for (what, check, spoil) in faults_of_the_zip() {
        let mut files = files.clone();
        spoil(&mut files);
        all.push_str(&said(what, &p, &zip_of(&files), &[check]));
    }
    let clean = (
        p.report_json.clone(),
        p.data_json.clone(),
        p.xlsx.clone(),
        p.findings_json.clone(),
        p.datasets.clone(),
        p.readme.clone(),
        p.operator_roots.clone(),
        p.key_values.clone(),
    );
    for (what, check, spoil) in faults() {
        spoil(&mut p);
        let bytes = zip_package(&p, STAND_IN).expect("zips");
        all.push_str(&said(&what, &p, &bytes, &[check]));
        (
            p.report_json,
            p.data_json,
            p.xlsx,
            p.findings_json,
            p.datasets,
            p.readme,
            p.operator_roots,
            p.key_values,
        ) = clean.clone();
    }
    // The rule's own bound is not in the report but in the rules, so the package takes it apart.
    p.severity_not_as_shown = {
        let mut rows = decided(1).reviewed.report().findings.clone();
        rows[0].rule_id = "FLOOR-1".to_string();
        rows[0].severity = "medium".to_string();
        rows[0].kind = Some(camerata_api_types::audit::FindingKind::Defect);
        let mut rule = camerata_rules::bare_rule("FLOOR-1", "test-fixture");
        rule.min_severity = Some("high".to_string());
        let mut rules = camerata_rules::RuleSet::default();
        rules.push(rule);
        severity_as_shown::problems(&rows, Some(&rules))
    };
    let bytes = zip_package(&p, STAND_IN).expect("zips");
    let severity = [CheckId::SeverityAsShown];
    all.push_str(&said("a severity a rule would move", &p, &bytes, &severity));
    let p = package_of(&undecided());
    let bytes = zip_package(&p, STAND_IN).expect("zips");
    all.push_str(&said("rows that wait for the reviewer", &p, &bytes, &HELD));
    all
}

#[test]
fn a_fault_of_every_check_in_a_large_package_is_refused_in_the_words_of_before() {
    let mut checks: Vec<CheckId> = HELD.to_vec();
    checks.push(CheckId::SeverityAsShown);
    checks.extend(faults().iter().map(|(_, check, _)| *check));
    checks.extend(faults_of_the_zip().iter().map(|(_, check, _)| *check));
    for check in CheckId::ALL {
        assert!(checks.contains(&check), "no fault for {check:?}");
    }
    let all = everything_said();
    let recorded = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("src/release_gate/export_faults/{}.txt", size()));
    if std::env::var_os("CAMERATA_RECORD_FAULTS").is_some() {
        std::fs::write(&recorded, &all).expect("written");
        return;
    }
    let before = std::fs::read_to_string(&recorded).expect("the recorded texts");
    for (now, before) in all.split("=== ").zip(before.split("=== ")) {
        assert_eq!(now, before);
    }
    assert_eq!(all.len(), before.len());
}
