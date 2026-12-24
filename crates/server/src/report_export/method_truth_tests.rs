//! Outside review items 2b and 5b: the signed PDF says only what happened. A reviewed report
//! never claims every finding was reviewed in person, and its method text describes the finder
//! that actually ran. Synthetic rows only.

use std::collections::HashMap;

use super::tests::{empty_opts, finding, report_with};
use super::*;
use crate::release_gate::xlsx_sheet_grid;
use crate::xlsx_export::vocabulary as v;

const NOT_ASSESSED_LINE: &str =
    "Team, process and roadmap were not assessed; this inspection reads the code.";

/// Three places under one rule: a critical, a high and a medium. Each test says which the
/// reviewer decided; the rest are below the review budget line.
fn mixed_report() -> crate::onboard::ScanReport {
    report_with(
        vec![
            finding("SEC-NO-HARDCODED-SECRETS-1", "src/a.rs", 1, "critical"),
            finding("SEC-NO-HARDCODED-SECRETS-1", "src/b.rs", 2, "high"),
            finding("SEC-NO-HARDCODED-SECRETS-1", "src/c.rs", 3, "medium"),
        ],
        vec!["SEC-NO-HARDCODED-SECRETS-1"],
    )
}

fn decided(report: &crate::onboard::ScanReport, line: usize) -> HashMap<String, DispositionWire> {
    decided_at(report, &[line])
}

/// A confirmation of the rows at each of `lines`.
fn decided_at(
    report: &crate::onboard::ScanReport,
    lines: &[usize],
) -> HashMap<String, DispositionWire> {
    lines
        .iter()
        .map(|line| {
            let row = report.findings.iter().find(|f| f.line == *line).unwrap();
            (
                finding_key(row),
                DispositionWire {
                    state: "Confirmed".to_string(),
                    reason: "read it in person".to_string(),
                    ..DispositionWire::default()
                },
            )
        })
        .collect()
}

fn reviewed_cells(xlsx: &[u8]) -> usize {
    let grid = xlsx_sheet_grid(xlsx, v::ALL_PROBLEMS).expect("All problems");
    let at = grid
        .iter()
        .position(|r| r.iter().any(|c| c == v::H_REVIEWED_IN_PERSON))
        .expect("the header row");
    let col = grid[at]
        .iter()
        .position(|c| c == v::H_REVIEWED_IN_PERSON)
        .unwrap();
    grid[at + 1..]
        .iter()
        .filter(|r| r.get(col).is_some_and(|c| !c.is_empty()))
        .count()
}

#[test]
fn a_reviewed_report_with_places_below_the_line_never_says_every_advisory_finding_was_reviewed() {
    // The reviewer decided both major problems (the critical and the high, #1133); the medium is
    // below the line.
    let report = mixed_report();
    let dispositions = decided_at(&report, &[1, 2]);
    let sealed = report.seal();
    let reviewed = ReviewedReport::unreviewed(&sealed, &dispositions);
    let json = build_report_json(&reviewed, None, &empty_opts());
    assert_eq!(json.review_state, ReviewState::Reviewed);
    let note = &json.methodology.ai_tier_note;
    let lower = note.to_ascii_lowercase();
    assert!(!lower.contains("every advisory finding"), "{note}");
    assert!(!lower.contains("dispositioned"), "{note}");
    // The count is the workbook's: two places reviewed in person, one left to the engine.
    let xlsx = crate::xlsx_export::build_workbook(&reviewed, None, &empty_opts()).unwrap();
    let in_person = reviewed_cells(&xlsx);
    assert_eq!(in_person, 2);
    assert!(
        note.contains(&format!("I reviewed {in_person} places in person")),
        "{note}"
    );
    assert!(
        note.contains(
            "Every major problem (each one rated critical or high) and every problem the review \
             marked unsure was shown to me and decided, on its own or together with the other \
             problems of its fix."
        ),
        "{note}"
    );
    assert!(
        note.contains("checked by the engine against the code"),
        "{note}"
    );
    assert!(note.contains(v::ALL_PROBLEMS), "{note}");
    assert!(note.contains(v::H_REVIEWED_IN_PERSON), "{note}");
}

#[test]
fn the_every_major_clause_is_printed_only_when_the_gate_guarantees_it() {
    // The reviewer decided the high; the critical is still undecided, so the gate would refuse
    // and the sentence must not claim it.
    let report = mixed_report();
    let dispositions = decided(&report, 2);
    let reviewed = ReviewedReport::unreviewed(&report.seal(), &dispositions);
    let json = build_report_json(&reviewed, None, &empty_opts());
    let note = &json.methodology.ai_tier_note;
    assert!(note.contains("I reviewed 1 place in person"), "{note}");
    assert!(!note.contains("Every major problem"), "{note}");
    assert!(!note.contains("Every critical problem"), "{note}");
}

#[test]
fn a_reviewed_report_with_no_place_reviewed_says_so_in_words() {
    // Only a ruled-out row was decided, so no place was reviewed in person.
    let mut report = mixed_report();
    report
        .findings
        .push(finding("SEC-NO-HARDCODED-SECRETS-1", "src/d.rs", 4, "low"));
    let row = report.findings.last().unwrap().clone();
    let dispositions = HashMap::from([(
        finding_key(&row),
        DispositionWire {
            state: "FalsePositive".to_string(),
            reason: "test data".to_string(),
            ..DispositionWire::default()
        },
    )]);
    let reviewed = ReviewedReport::unreviewed(&report.seal(), &dispositions);
    let json = build_report_json(&reviewed, None, &empty_opts());
    let note = &json.methodology.ai_tier_note;
    assert!(
        !note.to_ascii_lowercase().contains("every advisory finding"),
        "{note}"
    );
    assert!(!note.contains("I reviewed 0"), "{note}");
    assert!(
        note.contains("I did not review any place in person"),
        "{note}"
    );
}

fn agent_run() -> crate::onboard::ScanReport {
    let mut report = mixed_report();
    report.ledger.record_finder_coverage("owner/repo", []);
    report
}

#[test]
fn an_agent_finder_run_describes_what_the_agent_finder_did() {
    let report = agent_run();
    let dispositions = decided(&report, 1);
    let reviewed = ReviewedReport::unreviewed(&report.seal(), &dispositions);
    let json = build_report_json(&reviewed, None, &empty_opts());
    let m = &json.methodology;
    let all = format!(
        "{}\n{}\n{}",
        m.deterministic_note,
        m.ai_tier_note,
        m.not_done.join("\n")
    );
    for banned in [
        "two-tier",
        "advisory tier",
        "advisory language-model",
        "calibrated language-model review",
        "SAST",
    ] {
        assert!(!all.contains(banned), "{banned:?} in {all}");
    }
    assert!(
        m.deterministic_note.contains("deterministic"),
        "{}",
        m.deterministic_note
    );
    assert!(
        m.ai_tier_note
            .contains("reads every in-scope file against the rules that apply"),
        "{}",
        m.ai_tier_note
    );
    assert!(
        m.ai_tier_note.contains("record of the files it opened"),
        "{}",
        m.ai_tier_note
    );
    assert!(
        m.ai_tier_note.contains("group review"),
        "{}",
        m.ai_tier_note
    );
    assert!(
        m.ai_tier_note.contains("I reviewed 1 place in person"),
        "{}",
        m.ai_tier_note
    );
    assert!(
        m.not_done.iter().any(|l| l == NOT_ASSESSED_LINE),
        "{:?}",
        m.not_done
    );
}

#[test]
fn an_engine_finder_run_keeps_its_method_text_and_gains_only_the_not_assessed_line() {
    let report = mixed_report();
    assert!(report.ledger.finder_coverage().is_empty());
    let json = build_report_json(
        &ReviewedReport::unreviewed(&report.seal(), &HashMap::new()),
        None,
        &empty_opts(),
    );
    let m = &json.methodology;
    assert!(
        m.deterministic_note
            .starts_with("Camerata runs a two-tier engine."),
        "{}",
        m.deterministic_note
    );
    assert!(m.deterministic_note.contains("SAST"));
    assert!(
        m.ai_tier_note.contains("calibrated language-model review"),
        "{}",
        m.ai_tier_note
    );
    assert!(
        m.not_done.iter().any(|l| l == NOT_ASSESSED_LINE),
        "{:?}",
        m.not_done
    );
}

#[test]
fn an_agent_finder_run_says_the_model_did_not_read_a_repo_it_did_not_read() {
    let mut report = agent_run();
    report.provenance.audit_model = None;
    let json = build_report_json(
        &ReviewedReport::unreviewed(&report.seal(), &HashMap::new()),
        None,
        &empty_opts(),
    );
    let note = &json.methodology.ai_tier_note;
    assert!(!note.contains("tier"), "{note}");
    assert!(note.contains("did not read the code of 1 repo"), "{note}");
}

#[test]
fn the_reconciling_line_does_not_say_the_whole_export_was_reviewed() {
    let report = mixed_report();
    let dispositions = decided(&report, 1);
    let json = build_report_json(
        &ReviewedReport::unreviewed(&report.seal(), &dispositions),
        None,
        &empty_opts(),
    );
    let line = &json.methodology.reconciliation;
    assert!(!line.contains("Reviewed by a human reviewer"), "{line}");
    assert!(
        line.contains("A person has ruled on part of this export"),
        "{line}"
    );
}

#[test]
fn the_reconciling_line_branches_on_the_reviewed_count() {
    let report = mixed_report();
    // A decision on a ruled-out row only: reviewed state, no place read in person.
    let mut r = report.clone();
    r.findings
        .push(finding("SEC-NO-HARDCODED-SECRETS-1", "src/d.rs", 4, "low"));
    let fp = r.findings.last().unwrap().clone();
    let none = HashMap::from([(
        finding_key(&fp),
        DispositionWire {
            state: "FalsePositive".to_string(),
            reason: "x".to_string(),
            ..DispositionWire::default()
        },
    )]);
    let json = build_report_json(
        &ReviewedReport::unreviewed(&r.seal(), &none),
        None,
        &empty_opts(),
    );
    let line = &json.methodology.reconciliation;
    assert!(line.contains("No place was reviewed in person"), "{line}");
    assert!(!line.contains("A person has ruled"), "{line}");
    let some = build_report_json(
        &ReviewedReport::unreviewed(&report.clone().seal(), &decided(&report, 1)),
        None,
        &empty_opts(),
    );
    assert!(some
        .methodology
        .reconciliation
        .contains("A person has ruled on part"));
}

#[test]
fn the_confidence_glossary_entry_names_every_cause_of_low() {
    let e = crate::xlsx_export::vocabulary::GLOSSARY_ENTRIES
        .iter()
        .find(|e| e.term == "Confidence")
        .unwrap();
    for cause in [
        "marked the problem unsure",
        "no published standard backs it",
        "convention to consider",
    ] {
        assert!(e.meaning.contains(cause), "{}", e.meaning);
    }
}

#[test]
fn the_severity_paragraph_follows_the_finder_that_ran() {
    let engine = build_report_json(
        &ReviewedReport::unreviewed(&mixed_report().seal(), &HashMap::new()),
        None,
        &empty_opts(),
    );
    assert!(engine
        .methodology
        .severity_scale_note
        .contains("advisory findings"));
    let agent = build_report_json(
        &ReviewedReport::unreviewed(&agent_run().seal(), &HashMap::new()),
        None,
        &empty_opts(),
    );
    let note = &agent.methodology.severity_scale_note;
    assert!(
        !note.contains("advisory") && !note.contains("calibrated"),
        "{note}"
    );
}

/// V1 item 32: the method text and the workbook's About sheet list the file types the inspection
/// reads, and the method text names the one exception (generated files) in the phrase Coverage
/// uses, so the PDF and the workbook speak one language.
#[test]
fn the_method_text_and_the_about_sheet_list_the_inspected_file_types() {
    let report = mixed_report();
    let sealed = report.seal();
    let dispositions = HashMap::new();
    let reviewed = ReviewedReport::unreviewed(&sealed, &dispositions);
    let json = build_report_json(&reviewed, None, &empty_opts());
    let note = &json.methodology.deterministic_note;
    assert!(
        note.contains(
            "The inspection reads code and configuration, HTML and server-side templates \
             (.html, .htm, .ejs, .erb, .hbs, .pug, .njk, .j2, .jinja and .jinja2), \
             build-runner files (Makefile, GNUmakefile, Procfile and Justfile), Markdown \
             documentation (.md and .mdx), documentation files with no extension (LICENSE, \
             LICENCE, COPYING, NOTICE, AUTHORS, CONTRIBUTORS, CHANGELOG and README) and \
             stylesheets (.css, .scss and .less)."
        ),
        "{note}"
    );
    assert!(
        note.contains("listed under Coverage as generated: searched for secrets and by the linters, not billed."),
        "{note}"
    );

    let xlsx = crate::xlsx_export::build_workbook(&reviewed, None, &empty_opts()).unwrap();
    let grid = xlsx_sheet_grid(&xlsx, v::START_HERE).expect("Start here");
    let row = grid
        .iter()
        .find(|r| r.first().is_some_and(|c| c == v::P_FILE_TYPES))
        .expect("the file types row");
    assert_eq!(
        row.get(1).map(String::as_str),
        Some(
            "Code and configuration, HTML and server-side templates (.html, .htm, .ejs, .erb, \
             .hbs, .pug, .njk, .j2, .jinja and .jinja2), build-runner files (Makefile, \
             GNUmakefile, Procfile and Justfile), Markdown documentation (.md and .mdx), \
             documentation files with no extension (LICENSE, LICENCE, COPYING, NOTICE, AUTHORS, \
             CONTRIBUTORS, CHANGELOG and README) and stylesheets (.css, .scss and .less)"
        )
    );
}

/// Round 1 fix 2: the sentence names exactly the admitted types. Every extension the admission
/// lists carry is in it, and a type that is not admitted (Razor, Twig, Liquid, JSP, reStructuredText)
/// is not claimed.
#[test]
fn the_inspected_types_sentence_names_every_admitted_type_and_no_unadmitted_one() {
    let sentence = crate::onboard::files::inspected_types();
    for ext in [
        "html", "htm", "ejs", "erb", "hbs", "pug", "njk", "j2", "jinja", "jinja2", "md", "mdx",
        "css", "scss", "less",
    ] {
        assert!(sentence.contains(&format!(".{ext}")), "{ext}: {sentence}");
        assert!(
            crate::onboard::files::text_kind(&format!("a/file.{ext}")).is_some(),
            "{ext} is admitted"
        );
    }
    for name in [
        "Makefile",
        "GNUmakefile",
        "Procfile",
        "Justfile",
        "LICENSE",
        "LICENCE",
        "COPYING",
        "NOTICE",
        "AUTHORS",
        "CONTRIBUTORS",
        "CHANGELOG",
        "README",
    ] {
        assert!(sentence.contains(name), "{name}: {sentence}");
        assert!(crate::onboard::files::text_kind(name).is_some(), "{name}");
    }
    // What the sentence does not name is not admitted.
    for ext in [
        "cshtml", "razor", "twig", "liquid", "mustache", "haml", "slim", "jsp", "sass", "markdown",
        "rst", "mk",
    ] {
        assert!(!sentence.contains(&format!(".{ext}")), "{ext}: {sentence}");
        assert!(
            crate::onboard::files::text_kind(&format!("a/file.{ext}")).is_none(),
            "{ext} is not admitted"
        );
    }
    assert!(crate::onboard::files::text_kind("Makefile.am").is_none());
}

/// A rerun of the deterministic stages on another build (#588): "How this was done" names both
/// builds, in the client's words (no dashes, no serial commas), and a report that was not rerun
/// says nothing of it.
#[test]
fn the_methodology_of_a_rerun_names_the_build_of_the_model_work_and_the_build_of_the_checks() {
    use crate::run_store::engine_pin::{BuildId, RerunRecord};
    let build = |c: &str| BuildId {
        commit: Some(c.repeat(40)),
        ..BuildId::clean_test_build()
    };
    let mut report = mixed_report();
    let plain = {
        let sealed = report.clone().seal();
        let reviewed = ReviewedReport::unreviewed(&sealed, &HashMap::new());
        build_report_json(&reviewed, None, &empty_opts())
            .methodology
            .deterministic_note
    };
    assert!(!plain.contains("run again"), "not a rerun: {plain}");
    report
        .ledger
        .record_rerun(RerunRecord::new(&build("b"), &build("c")));
    let sealed = report.seal();
    let reviewed = ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let note = build_report_json(&reviewed, None, &empty_opts())
        .methodology
        .deterministic_note;
    assert!(
        note.starts_with(&plain),
        "the rerun sentence follows: {note}"
    );
    assert!(
        note.contains(&format!("build {}", "b".repeat(12)))
            && note.contains(&format!("build {}", "c".repeat(12))),
        "both builds are named: {note}"
    );
    assert!(
        note.contains(
            "The findings, fix text and reviews in this inspection come from Camerata build"
        ),
        "{note}"
    );
    assert!(
        note.contains("The final consistency checks were run again on Camerata build")
            && note.contains("using those saved results unchanged and with no new model calls."),
        "{note}"
    );
    assert!(
        !note.contains('\u{2014}') && !note.contains('\u{2013}'),
        "no dashes: {note}"
    );
}

/// The owner's line of 2026-12-23: the client reads in the PDF and in the workbook that neither a
/// penetration test nor a look at legal requirements is part of an inspection, in the same words.
#[test]
fn the_pdf_and_the_workbook_say_that_legal_requirements_and_penetration_tests_are_not_covered() {
    let report = mixed_report();
    let json = build_report_json(
        &ReviewedReport::unreviewed(&report.seal(), &HashMap::new()),
        None,
        &empty_opts(),
    );
    for words in [
        "Legal and regulatory requirements, such as HIPAA, were not assessed.",
        "No penetration testing or live exploitation was performed.",
    ] {
        assert!(
            json.methodology.not_done.iter().any(|l| l == words),
            "{:?}",
            json.methodology.not_done
        );
    }
}
