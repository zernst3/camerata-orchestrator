//! The value-aware seal sweep in the release gate (#924): a package whose files still hold a key
//! value the run's secret search found is refused, in every output type, naming the file, the
//! place in it and where the search found the value, never the value. Built through the
//! production assembly around a stand-in PDF, like the gate's own tests.
//!
//! The model rows here quote a found value in ways the pattern masks leave readable (split across
//! lines, words joined by commas, half of a keypair, a bare hex key with no naming context, a
//! phrase with zero-width characters), with the model redaction switch on and off, and after a
//! "resume" (the report saved and loaded, the process mark forgotten). Every value is made up at
//! runtime by `camerata_secrets::fixtures`; none was ever a real key, and no assertion prints one.

use std::collections::{BTreeMap, HashMap};

use camerata_secrets::fixtures::{
    json_number_array, recovery_phrase, solana_keypair_numbers, wallet_hex_key,
};

use super::tests::scan_report;
use super::*;
use crate::key_values::{KeyValueRecord, RunKeyValues};
use crate::onboard::redact::{forget_run_mark_for_test, RedactionOffOnThisThread};
use crate::onboard::{Finding, ScanReport};
use crate::report_export::{build_report_json, render_data_json};

const STEM: &str = "acme-inspection";
const STAND_IN_PDF: &[u8] = b"%PDF-1.7 stand-in for the gate tests";
const REPO: &str = "acme/chain-donations";

/// The made-up values planted in the client's files.
struct Planted {
    key: String,
    phrase: String,
    keypair: Vec<u32>,
}

impl Planted {
    fn new() -> Self {
        Self {
            key: wallet_hex_key(901),
            phrase: recovery_phrase(12, 902),
            keypair: solana_keypair_numbers(903),
        }
    }

    /// The key without its `0x`.
    fn bare_key(&self) -> &str {
        self.key.trim_start_matches("0x")
    }

    /// What a failure message, a problem or a file must never hold: each value and each half.
    fn forbidden(&self) -> Vec<String> {
        let bare = self.bare_key();
        vec![
            bare.to_string(),
            bare[..32].to_string(),
            bare[32..].to_string(),
            self.phrase.clone(),
            json_number_array(&self.keypair[..32]),
        ]
    }

    /// The client's files the secret search read.
    fn files(&self) -> Vec<(String, String)> {
        vec![
            (
                "src/payout/signer.ts".to_string(),
                format!(
                    "import {{ Wallet }} from \"ethers\";\nconst signer = new Wallet(\n  \"{}\",\n);\n",
                    self.key
                ),
            ),
            (
                "config/wallet.yaml".to_string(),
                format!("network: sepolia\nwallet:\n  mnemonic: {}\n", self.phrase),
            ),
            (
                "keys/payer.json".to_string(),
                json_number_array(&self.keypair),
            ),
        ]
    }

    /// The record the run keeps after searching [`Self::files`].
    fn record(&self) -> KeyValueRecord {
        let mut run = RunKeyValues::start();
        run.record_files(REPO, &self.files());
        let record = run.into_record();
        match &record {
            KeyValueRecord::Recorded { set, .. } => assert!(!set.is_empty(), "nothing recorded"),
            other => panic!("not recorded: {other:?}"),
        }
        record
    }
}

/// A row the model wrote, with `detail` as its explanation.
fn model_row(detail: String) -> Finding {
    Finding {
        repo: REPO.to_string(),
        path: "src/payout/signer.ts".to_string(),
        line: 3,
        rule_id: "AI-HARDCODED-SIGNER".to_string(),
        severity: "medium".to_string(),
        snippet: "const signer = new Wallet(".to_string(),
        detail,
        confidence: Some("high".to_string()),
        ..Finding::default()
    }
}

fn report_with(rows: Vec<Finding>, record: KeyValueRecord) -> ScanReport {
    let mut report = scan_report();
    report.findings.extend(rows);
    report.ledger.record_key_values(record);
    report
}

/// The operator's own package of `report` (internal, so a missing reviewer decision does not hold
/// it and only what this sweep finds can).
fn package_of(report: ScanReport) -> ProductPackage {
    let options = ReportOptions {
        client_name: "Example Client Ltd".to_string(),
        internal: true,
        ..ReportOptions::default()
    };
    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let json = build_report_json(&reviewed, None, &options);
    let data = render_data_json(&json).expect("data.json renders");
    assemble_package(
        &reviewed,
        None,
        &options,
        STEM,
        (json, data, STAND_IN_PDF.to_vec()),
    )
    .expect("the package assembles")
}

/// The secrets check's problems when `package` is released.
fn secret_problems(package: ProductPackage) -> Vec<Problem> {
    match release_internal(package) {
        Ok(released) => released
            .report
            .problems()
            .filter(|(c, _)| *c == CheckId::Secrets)
            .map(|(_, p)| p.clone())
            .collect(),
        Err(ReleaseError::Blocked(failure)) => failure
            .report
            .problems()
            .filter(|(c, _)| *c == CheckId::Secrets)
            .map(|(_, p)| p.clone())
            .collect(),
        Err(e) => panic!("the package did not assemble: {e}"),
    }
}

/// No problem, message or location holds a value.
fn holds_no_value(planted: &Planted, problems: &[Problem]) {
    let shown = format!("{problems:?}");
    for value in planted.forbidden() {
        assert!(!shown.contains(&value), "a problem shows a found value");
    }
}

/// The files of the package the problems name.
fn files_named(problems: &[Problem]) -> Vec<String> {
    let mut files: Vec<String> = problems.iter().map(|p| p.file.clone()).collect();
    files.sort();
    files.dedup();
    files
}

/// Refused by the sweep: problems that name where the search found a value.
fn refused_by_the_sweep(planted: &Planted, problems: &[Problem], kind: &str) {
    holds_no_value(planted, problems);
    assert!(
        problems.iter().any(|p| p.message.contains(kind)
            && p.message
                .contains("the secret search found at acme/chain-donations: ")),
        "no problem names the {kind} the search found: {:?}",
        problems
            .iter()
            .map(|p| (&p.file, &p.location))
            .collect::<Vec<_>>()
    );
}

// ── Each output type ──────────────────────────────────────────────────────────────────────────

#[test]
fn a_found_key_in_a_model_row_is_refused_in_every_file_it_reaches() {
    let planted = Planted::new();
    let (a, b) = planted.bare_key().split_at(30);
    let row = model_row(format!(
        "The signer is built from a constant: 0x{a}\n{b} is passed to Wallet."
    ));
    let problems = secret_problems(package_of(report_with(vec![row], planted.record())));
    refused_by_the_sweep(&planted, &problems, "wallet private key");
    let files = files_named(&problems);
    assert!(
        files.iter().any(|f| f == "json/inspection.json"),
        "json/inspection.json not refused: {files:?}"
    );
    assert!(
        files.iter().any(|f| f.ends_with(".xlsx")),
        "the workbook is not refused: {files:?}"
    );
    assert!(
        files.iter().any(|f| f.ends_with(".csv")),
        "no CSV dataset is refused: {files:?}"
    );
    assert!(
        files
            .iter()
            .any(|f| f.ends_with(".json") && f.starts_with("json/") && f != "json/inspection.json"),
        "no JSON dataset is refused: {files:?}"
    );
    // The place in each file is named: a JSON path, a row and column, a sheet cell.
    assert!(problems
        .iter()
        .any(|p| p.file == "json/inspection.json" && p.location.contains("findings[")));
    assert!(problems
        .iter()
        .any(|p| p.file.ends_with(".csv") && p.location.starts_with("row ")));
    assert!(problems
        .iter()
        .any(|p| p.file.ends_with(".xlsx") && p.location.contains("cell ")));
}

#[test]
fn a_found_value_in_a_text_member_a_member_name_or_the_pdf_text_is_refused() {
    let planted = Planted::new();
    let KeyValueRecord::Recorded { set, .. } = planted.record() else {
        unreachable!()
    };
    let record = KeyValueRecord::Recorded {
        set,
        backfill: None,
    };
    let mut entries: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    entries.insert(
        "README.txt".to_string(),
        format!(
            "About this package\nseed words: {}\n",
            planted.phrase.replace(' ', ", ")
        )
        .into_bytes(),
    );
    entries.insert(
        format!("notes-{}.txt", &planted.bare_key()[..32]),
        b"nothing".to_vec(),
    );
    entries.insert(
        "json/extra.json".to_string(),
        serde_json::to_vec(&serde_json::json!({ planted.bare_key(): "a key named by the value" }))
            .unwrap(),
    );
    // The PDF's data: every string by its path.
    let data = serde_json::json!({
        "findings": [{ "detail": format!("built from {}", planted.bare_key()) }]
    })
    .to_string();
    let problems = key_values::package_problems(
        &record,
        &sweeps::Member::all(&entries),
        &std::collections::BTreeMap::new(),
        &sweeps::Member::new(PDF_DATA, data.as_bytes()),
        &sweeps::Sweeps::default(),
    );
    holds_no_value(&planted, &problems);
    assert!(problems
        .iter()
        .any(|p| p.file == "README.txt" && p.location == "line 2"));
    assert!(problems.iter().any(|p| p.file == "(archive member name)"));
    assert!(problems
        .iter()
        .any(|p| p.file == "PDF data (data.json)" && p.location == "findings[0].detail"));
    assert!(problems.iter().any(|p| p.file == "json/extra.json"));

    // The compiled PDF's text, page by page.
    let pages = text_style::PdfText::Pages(vec![
        "Cover".to_string(),
        format!(
            "The payer keypair starts [{}, …]",
            json_number_array(&planted.keypair[..20]).trim_matches(['[', ']'])
        ),
    ]);
    let pdf = key_values::pdf_problems_for_test(&record, "report.pdf", &pages);
    holds_no_value(&planted, &pdf);
    assert!(
        pdf.iter().any(|p| p.location == "page 2"),
        "{:?}",
        pdf.iter().map(|p| &p.location).collect::<Vec<_>>()
    );
    // A real PDF whose text cannot be read is not passed.
    let unreadable = key_values::pdf_problems_for_test(
        &record,
        "report.pdf",
        &text_style::PdfText::Unreadable("broken".to_string()),
    );
    assert_eq!(unreadable.len(), 1);
}

// ── The issue's cases ─────────────────────────────────────────────────────────────────────────

#[test]
fn a_model_row_quoting_a_found_key_with_redaction_off_is_refused_at_the_seal() {
    let _off = RedactionOffOnThisThread::hold();
    forget_run_mark_for_test();
    let planted = Planted::new();
    // With the switch off the seal masks every 64-hex run and every whole phrase in model text;
    // these quotes are the ones the masks leave readable.
    let (a, b) = planted.bare_key().split_at(32);
    let rows = vec![
        model_row(format!("Signer key, first half {a},\nsecond half {b}.")),
        model_row(format!(
            "The array starts [{}] and goes on.",
            json_number_array(&planted.keypair[..20]).trim_matches(['[', ']'])
        )),
    ];
    let problems = secret_problems(package_of(report_with(rows, planted.record())));
    refused_by_the_sweep(&planted, &problems, "wallet private key");
    refused_by_the_sweep(&planted, &problems, "Solana keypair");
}

#[test]
fn a_resume_with_the_switch_flipped_is_refused() {
    let planted = Planted::new();
    // The run started with the redaction switch off and saved its report; the resumed process
    // has it on and no mark (a restart forgets it), so the seal masks nothing a model wrote.
    let saved = {
        let _off = RedactionOffOnThisThread::hold();
        forget_run_mark_for_test();
        serde_json::to_string(&report_with(Vec::new(), planted.record())).unwrap()
    };
    forget_run_mark_for_test();
    let mut resumed: ScanReport = serde_json::from_str(&saved).unwrap();
    resumed.findings.push(model_row(format!(
        "The constant {} is read at start-up.",
        planted.bare_key()
    )));
    let problems = secret_problems(package_of(resumed));
    refused_by_the_sweep(&planted, &problems, "wallet private key");

    // And flipped the other way: started on, resumed off.
    let saved = serde_json::to_string(&report_with(Vec::new(), planted.record())).unwrap();
    let _off = RedactionOffOnThisThread::hold();
    let mut resumed: ScanReport = serde_json::from_str(&saved).unwrap();
    resumed.findings.push(model_row(format!(
        "Seed: {}",
        planted.phrase.replace(' ', ",")
    )));
    let problems = secret_problems(package_of(resumed));
    refused_by_the_sweep(&planted, &problems, "wallet recovery phrase");
}

#[test]
fn a_recovery_phrase_with_other_text_on_the_line_is_refused() {
    forget_run_mark_for_test();
    let planted = Planted::new();
    let words: Vec<&str> = planted.phrase.split(' ').collect();
    let rows = vec![
        model_row(format!(
            "Rotate the wallet whose words are {} before release.",
            planted.phrase
        )),
        // Zero-width characters inside the quoted phrase.
        model_row(format!(
            "The mnemonic \"{}\" is committed.",
            words.join("\u{200B} ")
        )),
        // A numbered list, one word to a line.
        model_row(
            words
                .iter()
                .enumerate()
                .map(|(i, w)| format!("{}. {w}", i + 1))
                .collect::<Vec<_>>()
                .join("\n"),
        ),
    ];
    let problems = secret_problems(package_of(report_with(rows, planted.record())));
    refused_by_the_sweep(&planted, &problems, "wallet recovery phrase");
}

#[test]
fn a_clean_run_seals_unchanged() {
    forget_run_mark_for_test();
    let planted = Planted::new();
    let row = model_row("The signer's key is a hardcoded constant in the source.".to_string());
    let with_record = report_with(vec![row.clone()], planted.record());
    let without = report_with(vec![row], KeyValueRecord::NotSearched);
    let sealed_rows = |r: ScanReport| serde_json::to_value(&r.seal().findings).unwrap();
    assert_eq!(
        sealed_rows(with_record.clone()),
        sealed_rows(without),
        "the sweep changes no row"
    );
    let problems = secret_problems(package_of(with_record));
    assert!(
        problems.is_empty(),
        "a clean run is refused: {:?}",
        problems
            .iter()
            .map(|p| (&p.file, &p.location))
            .collect::<Vec<_>>()
    );
}

// ── Fail closed ───────────────────────────────────────────────────────────────────────────────

#[test]
fn a_report_saved_before_the_values_were_recorded_is_refused() {
    let planted = Planted::new();
    // A ledger saved by an older build has no record at all.
    let mut saved = serde_json::to_value(report_with(Vec::new(), planted.record())).unwrap();
    saved["ledger"]
        .as_object_mut()
        .unwrap()
        .remove("key_values");
    let old: ScanReport = serde_json::from_value(saved).unwrap();
    assert_eq!(
        old.ledger.key_values(),
        &KeyValueRecord::SavedBeforeRecording
    );
    let problems = secret_problems(package_of(old));
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0]
        .message
        .contains("did not record the key values its secret search found"));
}

#[test]
fn a_record_that_cannot_be_read_is_refused() {
    let planted = Planted::new();
    let mut saved = serde_json::to_value(report_with(Vec::new(), planted.record())).unwrap();
    saved["ledger"]["key_values"]["set"]["key"] = serde_json::Value::String("damaged".into());
    let damaged: ScanReport = serde_json::from_value(saved).unwrap();
    assert!(matches!(
        damaged.ledger.key_values(),
        KeyValueRecord::Unreadable { .. }
    ));
    let problems = secret_problems(package_of(damaged));
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].message.contains("cannot be read"));
}

#[test]
fn a_package_the_sweep_cannot_read_is_refused_by_the_sweep_itself() {
    let planted = Planted::new();
    let package = package_of(report_with(Vec::new(), planted.record()));
    let report = gate_report(&package, b"not a zip archive", true);
    let sweep: Vec<&Problem> = report
        .problems()
        .filter(|(c, _)| *c == CheckId::Secrets)
        .map(|(_, p)| p)
        .collect();
    assert_eq!(sweep.len(), 1, "{sweep:?}");
    assert!(sweep[0]
        .message
        .contains("cannot be checked for the key values the secret search found"));
}
