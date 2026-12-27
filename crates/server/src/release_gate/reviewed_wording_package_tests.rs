//! #1107 and #1129 across the whole client package: no file a client opens says the preparer
//! "signed off" the report, and none says "scan" (client text says "inspection"). A real package
//! is built and released through the gate (the PDF compiled by Typst), as an unreviewed draft, as
//! a reviewed package and as the public sample, and every member is read as the client reads it:
//! the PDF's text, every workbook string and, as text, the README, the manifest and every CSV and
//! JSON file.
//!
//! The synthetic report gives every producer of a fixed client sentence something to say (round
//! 4 widened it after three sentences got past it): the models that ran (the manifest's
//! `models[].role`), a rule that could not be assessed (the workbook's coverage summary and the
//! Not checked sheet) and a rule with options whose count holds places the census did not list
//! (the convention remainder row, written by `conventions::resolve` as the inspection writes it).
//! The reasons a rule did not run come from their producers too: the router's not-assessed rows
//! (`ai_audit::not_assessed_findings` with `no_files_note`), the ledger's rules that did not run
//! (with no reason, the clone judgment's two reasons and the deselected reason) and the two
//! coverage notes the ledger keeps for the operator, which must not reach a client file.
//! The public sample carries its own hand-written coverage notes and finding prose.

use std::collections::{BTreeMap, HashMap};

use camerata_api_types::audit::{
    CensusPlace, OptionCensus, PlaceStatus, RuleConvention, StandardSource, StandardState,
};
use camerata_api_types::decisions::{StandardChoice, StandardRuling};

use super::archive::{read_zip_entries, xlsx_strings};
use super::tests::{client_options, scan_report};
use super::text_style::{pdf_text, PdfText};
use super::*;
use crate::onboard::ScanReport;
use crate::report_export::{finding_key, DispositionWire, ReviewedReport};

const STEM: &str = "acme-inspection";

/// The old wording, case ignored: none of it may reach a client file.
const RETIRED: [&str; 6] = [
    "signed off",
    "sign off",
    "sign-off",
    "re-scans",
    "delta rescan",
    "signs a short addendum",
];

const CONVENTION_RULE: &str = "ARCH-PARALLEL-INDEPENDENT-1";
const REPO: &str = "acme/portal";

fn census_option(id: &str, label: &str, count: usize, places: &[(&str, usize)]) -> OptionCensus {
    OptionCensus {
        option_id: id.into(),
        label: label.into(),
        violates: false,
        count: Some(count),
        places: places
            .iter()
            .map(|(p, l)| CensusPlace {
                path: (*p).into(),
                line: *l,
                text: format!("code at {p}:{l}"),
                checked: true,
                status: PlaceStatus::NoStandard,
            })
            .collect(),
    }
}

/// A rule with options: the reviewer accepted "par", and "seq" counts three places of which the
/// census listed one, so two follow it out of sight (the remainder row).
fn remainder_convention() -> (RuleConvention, StandardRuling) {
    let convention = RuleConvention {
        repo: REPO.into(),
        rule_id: CONVENTION_RULE.into(),
        default_option_id: Some("par".into()),
        judged_option_id: Some("par".into()),
        observed_option_id: Some("par".into()),
        assessed_places: Some(7),
        places_recorded: true,
        options: vec![
            census_option("par", "Run in parallel", 4, &[("src/a.rs", 10)]),
            census_option("seq", "Sequential awaits", 3, &[("src/b.rs", 20)]),
        ],
        standard: StandardState {
            option_id: Some("par".into()),
            source: StandardSource::Observed,
            ..StandardState::default()
        },
        finder_rows: Vec::new(),
        note_only: false,
        wrong_way_severity: None,
    };
    let ruling = StandardRuling {
        id: "std-1".into(),
        repo: REPO.into(),
        rule_id: CONVENTION_RULE.into(),
        choice: StandardChoice::Accept {
            option_id: "par".into(),
        },
        reason: String::new(),
        decided_by: "reviewer".into(),
        decided_at: "2026-12-01T00:00:00Z".into(),
        run_id: "run".into(),
        engine_version: "1".into(),
        revoked_at: None,
    };
    (convention, ruling)
}

/// The gate tests' base report, widened as the module doc says.
fn guard_report() -> ScanReport {
    let mut report = scan_report();
    report.provenance.audit_model = Some("claude-sonnet-5".to_string());
    report.provenance.calibration_model = Some("claude-opus-5".to_string());
    // The not-assessed rows as the router writes them for a rule routed to no file, one for
    // each kind of scope, and the same rules in the ledger with the router's skip reason, beside
    // a rule that did not run with no reason recorded.
    let declared = crate::scan_routing::Scope::Declared {
        language: None,
        applies: camerata_rules::applies_to::AppliesTo::new(
            vec!["**/*.tf".to_string()],
            Vec::new(),
            Vec::new(),
        )
        .expect("a declared scope"),
        kinds: crate::scan_routing::TextKinds::NONE,
    };
    let skipped = [
        (
            "SEC-NO-HARDCODED-SECRETS-1",
            crate::ai_audit::no_files_note(&crate::scan_routing::Scope::Language("rust")),
        ),
        (
            "SEC-NO-PRIVATE-KEY-1",
            crate::ai_audit::no_files_note(&crate::scan_routing::Scope::All),
        ),
        (
            "SEC-NO-DISABLED-TLS-1",
            crate::ai_audit::no_files_note(&declared),
        ),
    ]
    .map(|(rule, note)| (rule.to_string(), note));
    report
        .findings
        .extend(crate::ai_audit::not_assessed_findings(REPO, &skipped));
    for (rule, note) in &skipped {
        report.ledger.record_rule(
            REPO,
            rule.clone(),
            crate::scan_ledger::RuleTier::Deterministic,
            false,
            Some(note.clone()),
            0,
            0,
        );
    }
    report.ledger.record_rule(
        REPO,
        "SEC-NO-UNSAFE-DESERIALIZATION-1",
        crate::scan_ledger::RuleTier::Deterministic,
        false,
        None,
        0,
        0,
    );
    // The clone advisory's two disclosures, as `clone_advisory::record_in_ledger` writes them,
    // a deselected deterministic rule, and the two coverage notes the ledger keeps for the
    // operator (they hold an em dash, so the gate would refuse the package if either reached a
    // client file).
    let clone = |ledger: &mut crate::scan_ledger::ScanLedger, rule: &str, reason: String| {
        ledger.record_rule(
            REPO,
            rule,
            crate::scan_ledger::RuleTier::Architectural,
            false,
            Some(reason),
            0,
            0,
        );
    };
    report
        .ledger
        .note_advisory_unavailable_rule(REPO, "ARCH-NO-DUPLICATE-LOGIC-1");
    clone(
        &mut report.ledger,
        "ARCH-NO-DUPLICATE-LOGIC-1",
        crate::scan_ledger::ADVISORY_UNAVAILABLE_NOTE.to_string(),
    );
    report
        .ledger
        .note_advisory_partial_rule(REPO, "ARCH-NO-COPIED-HANDLER-1");
    clone(
        &mut report.ledger,
        "ARCH-NO-COPIED-HANDLER-1",
        crate::onboard::clone_advisory::partial_skip_reason(
            &crate::onboard::clone_advisory::JudgeCounts {
                found: 3,
                judged: 1,
                confirmed: 1,
                unjudged: 2,
                held: 1,
                ..Default::default()
            },
        ),
    );
    report.ledger.record_rule(
        REPO,
        "SEC-NO-RAW-SQL-CONCAT-1",
        crate::scan_ledger::RuleTier::Deterministic,
        false,
        Some(crate::scan_ledger::DETERMINISTIC_DESELECTED_REASON.to_string()),
        0,
        0,
    );
    for (rule, note) in [
        ("ARCH-NO-UNUSED-EXPORTS-1", "incomplete"),
        ("ARCH-LAYERING-1", "config"),
    ] {
        if note == "incomplete" {
            report.ledger.note_incomplete_scan_rule(REPO, rule);
        } else {
            report.ledger.note_config_gated_rule(REPO, rule);
        }
        report.ledger.record_rule(
            REPO,
            rule,
            crate::scan_ledger::RuleTier::Architectural,
            true,
            None,
            4,
            0,
        );
    }
    // A real detector row: the Supabase RLS checker's informational finding for a policy on a
    // platform-managed table (`storage.objects`), run through the same path an inspection takes
    // (`audit_architectural`). Its message becomes the row's detail word for word, so a detector
    // message that says "scan" fails this guard.
    let migrations = vec![(
        "supabase/migrations/20240412_storage.sql".to_string(),
        "create policy \"avatar access\" on storage.objects for select using (bucket_id = 'avatars');\n"
            .to_string(),
    )];
    let armed: std::collections::HashSet<&str> =
        [camerata_checks::supabase::rls_checker::RULE_RLS_ENABLED]
            .into_iter()
            .collect();
    let detector_rows = crate::onboard::architectural::audit_architectural(
        REPO,
        &migrations,
        &armed,
        camerata_checks::extract::highlight_budget::HighlightBudget::unhurried(),
    );
    assert!(
        detector_rows.iter().any(|f| f.rule_id
            == camerata_checks::supabase::rls_checker::RULE_RLS_ENABLED
            && f.detail.contains("storage.objects")),
        "anti-vacuity: the checker's platform-managed table row is in the report: {detector_rows:#?}"
    );
    report.findings.extend(detector_rows);
    let (convention, ruling) = remainder_convention();
    let mut conventions = vec![convention];
    crate::conventions::resolve(&mut report.findings, &mut conventions, &[ruling]);
    crate::conventions::tag(&mut report.findings, &mut conventions);
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.rule_id == CONVENTION_RULE && f.path.is_empty()),
        "anti-vacuity: the remainder row is in the report"
    );
    report.conventions = conventions;
    // As an inspection does before it saves its rows.
    crate::severity_bounds::apply_scan_severity_bounds(&mut report.findings, None);
    report
}

/// A client package that records the models that ran, as a real export does.
fn guard_options() -> ReportOptions {
    ReportOptions {
        model: Some(
            crate::ModelRecord::anthropic(crate::llm::ProjectBackend::Api)
                .with_client_engagement(true),
        ),
        ..client_options()
    }
}

/// Every member of the guard report's released package, by member name.
async fn client_texts(dispositions: &HashMap<String, DispositionWire>) -> BTreeMap<String, String> {
    let texts = client_texts_of(guard_report(), dispositions, &guard_options()).await;
    let manifest = texts
        .iter()
        .find(|(name, _)| name.ends_with("manifest.json"))
        .map(|(_, text)| text.clone())
        .expect("a manifest");
    assert!(
        manifest.contains("\"role\""),
        "anti-vacuity: the manifest records the models that ran: {manifest}"
    );
    texts
}

/// Every member of a released package as the text a client reads, by member name.
async fn client_texts_of(
    report: ScanReport,
    dispositions: &HashMap<String, DispositionWire>,
    options: &ReportOptions,
) -> BTreeMap<String, String> {
    let sealed = report.seal();
    let reviewed = ReviewedReport::unreviewed(&sealed, dispositions);
    let package = build_product_package_with_stem(&reviewed, None, options, STEM)
        .await
        .expect("the package builds");
    let released = release(package).expect("a clean package clears the gate");
    let entries = read_zip_entries(&released.bytes).expect("the zip reads");
    let mut texts = BTreeMap::new();
    for (name, bytes) in entries {
        let text = if name.ends_with(".pdf") {
            match pdf_text(&bytes) {
                PdfText::Pages(pages) => pages.join("\n"),
                PdfText::NotJudged => panic!("{name}: not a compiled PDF"),
                PdfText::Unreadable(why) => panic!("{name}: the PDF's text does not read: {why}"),
            }
        } else if name.ends_with(".xlsx") {
            xlsx_strings(&bytes)
                .unwrap_or_else(|e| panic!("{name}: {e}"))
                .join("\n")
        } else {
            String::from_utf8(bytes).unwrap_or_else(|_| panic!("{name} is text"))
        };
        texts.insert(name, text);
    }
    texts
}

fn collapsed(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The text of a JSON member a client reads: every string value, never a key (a key such as
/// `files_scanned` is an identifier, not a word).
fn json_values(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::String(s) => out.push(s.clone()),
        serde_json::Value::Array(items) => items.iter().for_each(|v| json_values(v, out)),
        serde_json::Value::Object(map) => map.values().for_each(|v| json_values(v, out)),
        _ => {}
    }
}

fn retired_hits(texts: &BTreeMap<String, String>) -> Vec<String> {
    let mut hits = Vec::new();
    for (name, text) in texts {
        let lower = collapsed(text).to_lowercase();
        for word in RETIRED {
            if lower.contains(word) {
                hits.push(format!("{name}: {word:?}"));
            }
        }
        // #1129: no "scan" word in what the client reads. A JSON member is read by its values.
        let read = if name.ends_with(".json") {
            let value: serde_json::Value =
                serde_json::from_str(text).unwrap_or_else(|e| panic!("{name}: {e}"));
            let mut values = Vec::new();
            json_values(&value, &mut values);
            values.join("\n")
        } else {
            text.clone()
        };
        for context in crate::report_export::inspection_wording_tests::scan_words(&read) {
            hits.push(format!("{name}: {context:?}"));
        }
    }
    hits
}

fn pdf_of(texts: &BTreeMap<String, String>) -> String {
    let pdfs: Vec<&String> = texts
        .iter()
        .filter(|(name, _)| name.ends_with(".pdf"))
        .map(|(_, text)| text)
        .collect();
    assert_eq!(pdfs.len(), 1, "one PDF in the package");
    collapsed(pdfs[0])
}

#[tokio::test]
async fn no_file_of_a_draft_package_says_signed_off_or_rescan() {
    let texts = client_texts(&HashMap::new()).await;
    assert!(texts.keys().any(|n| n.ends_with(".xlsx")), "anti-vacuity");
    assert!(
        retired_hits(&texts).is_empty(),
        "{:?}",
        retired_hits(&texts)
    );
    let pdf = pdf_of(&texts);
    assert!(pdf.contains("(unreviewed draft)"), "{pdf}");
    assert!(pdf.contains("re-inspects the repo"), "{pdf}");
    assert!(
        pdf.contains("a monthly inspection of what changed"),
        "{pdf}"
    );
}

#[tokio::test]
async fn no_file_of_a_reviewed_package_says_signed_off_or_rescan() {
    let finding = scan_report().findings[0].clone();
    let mut dispositions = HashMap::new();
    dispositions.insert(
        finding_key(&finding),
        DispositionWire {
            state: "Ignored".to_string(),
            reason: "test fixture only".to_string(),
            bucket: String::new(),
            confirmed_by_client: false,
        },
    );
    let texts = client_texts(&dispositions).await;
    assert!(
        retired_hits(&texts).is_empty(),
        "{:?}",
        retired_hits(&texts)
    );
    let pdf = pdf_of(&texts);
    assert!(pdf.contains("Prepared and reviewed by: "), "{pdf}");
    assert!(!pdf.contains("unreviewed draft"), "{pdf}");
    assert!(pdf.contains("re-inspects the repo"), "{pdf}");
}

/// The public sample (`tests/generate_sample_report.rs`, saved for the count golden as
/// `tests/fixtures/count_surfaces/sample_inspection.json` with the reviewer's dispositions),
/// released as a client gets it: its hand-written coverage notes and finding prose reach the PDF
/// and the JSON as they are, so they are read too.
#[tokio::test]
async fn no_file_of_the_public_sample_package_says_signed_off_or_scan() {
    let doc: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/count_surfaces/sample_inspection.json"
        ))
        .expect("the saved sample"),
    )
    .expect("the saved sample is JSON");
    let report: ScanReport = serde_json::from_value(doc["report"].clone()).expect("its report");
    let dispositions: HashMap<String, DispositionWire> =
        serde_json::from_value(doc["dispositions"].clone()).expect("its dispositions");
    assert!(!report.coverage_notes.is_empty(), "anti-vacuity: the notes");
    let texts = client_texts_of(report, &dispositions, &guard_options()).await;
    assert!(
        retired_hits(&texts).is_empty(),
        "{:?}",
        retired_hits(&texts)
    );
}

/// Today's sentence and the sentence a run saved before this build carries in its place, word
/// for word from the producers at `feat/audit-report-export` 2cc52b7e. Each is written into the
/// saved run's text where today's producers wrote the new one.
const SAVED_BEFORE_THIS_BUILD: [(&str, &str); 6] = [
    ("this inspection's file set", "this scan's file set"),
    (
        crate::scan_ledger::ADVISORY_UNAVAILABLE_NOTE,
        crate::scan_ledger::ADVISORY_UNAVAILABLE_NOTE_BEFORE_1129,
    ),
    (
        crate::scan_ledger::ADVISORY_PARTIAL_NOTE,
        crate::scan_ledger::ADVISORY_PARTIAL_NOTE_BEFORE_1129,
    ),
    (
        "deterministic check deselected for this run",
        "deterministic scan deselected for this run",
    ),
    (
        "were not assessed in this inspection (over the limit or no answer)",
        "were not assessed this scan (over the limit or no answer)",
    ),
    (
        "This inspection cannot confirm the live RLS state",
        "This scan cannot confirm the live RLS state",
    ),
];

/// A runtime feed note as a run saved before this build wrote it.
const SAVED_RUNTIME_NOTE: &str = "Runtime end-of-life data unavailable in this scan: \
     endoflife.date could not be reached for node. This report does not say whether those are \
     still supported.";

/// The guard report as a run saved before this build holds it: saved to JSON, with the old
/// sentences where today's producers write the new ones, and read back as a stored run is.
fn report_saved_before_this_build() -> ScanReport {
    let mut saved = serde_json::to_string(&guard_report()).expect("the report saves");
    for (today, before) in SAVED_BEFORE_THIS_BUILD {
        let today_json = serde_json::to_string(today).expect("a JSON string");
        let before_json = serde_json::to_string(before).expect("a JSON string");
        let (today_json, before_json) = (
            today_json.trim_matches('"').to_string(),
            before_json.trim_matches('"').to_string(),
        );
        assert!(
            saved.contains(&today_json),
            "anti-vacuity: the guard report holds {today:?}"
        );
        saved = saved.replace(&today_json, &before_json);
    }
    let mut report: ScanReport = serde_json::from_str(&saved).expect("the saved run reads");
    report.coverage_notes.push(crate::onboard::CoverageNote {
        tool_failed: false,
        repo: None,
        tool: crate::runtime_audit::EOL_NOTE_TOOL.to_string(),
        message: SAVED_RUNTIME_NOTE.to_string(),
    });
    report
}

/// PR 1123 round 5 (EM ruling): exporting an inspection saved before this build is a bar step
/// (A10), so its saved sentences reach the client in today's words.
#[tokio::test]
async fn an_inspection_saved_before_this_build_exports_in_todays_words() {
    let report = report_saved_before_this_build();
    let saved = serde_json::to_string(&report).expect("the report saves");
    for (_, before) in SAVED_BEFORE_THIS_BUILD {
        let before_json = serde_json::to_string(before).expect("a JSON string");
        assert!(
            saved.contains(before_json.trim_matches('"')),
            "anti-vacuity: the saved run carries {before:?}"
        );
    }
    let texts = client_texts_of(report, &HashMap::new(), &guard_options()).await;
    assert!(
        retired_hits(&texts).is_empty(),
        "{:#?}",
        retired_hits(&texts)
    );
    let all = texts
        .values()
        .map(|t| collapsed(t))
        .collect::<Vec<_>>()
        .join("\n");
    for expected in [
        "no rust files matched this inspection's file set",
        "This inspection cannot confirm the live RLS state",
        "Runtime end-of-life data unavailable in this inspection",
    ] {
        assert!(all.contains(expected), "the package says {expected:?}");
    }
}
