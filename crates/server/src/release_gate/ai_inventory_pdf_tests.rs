//! The AI inventory section of the client PDF (#464), read from the compiled PDF of a released
//! package: present with one row per call site for a run with AI use, absent with no heading for
//! a run without, "No call to a model was found." for an AI library with no call, the limits note
//! and the not determined count whenever the section is there, and the long-name case printed
//! whole. Needs `typst` on PATH (CI installs the pinned build); without it each test says so and
//! passes nothing.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use super::needs_decision_tests::all_confirmed;
use super::tests::{client_options, scan_report};
use super::*;
use crate::ai_inventory::client_text::tests::{
    ai_run, client_rule_breaks, client_section, long_name_run, no_call_run, LONG_MODEL, LONG_PATH,
};
use crate::ai_inventory::client_text::{view, AiInventoryView};
use crate::onboard::ScanReport;
use crate::report_export::{build_report_json, render_data_json, ReviewedReport};
use crate::xlsx_export::vocabulary as v;

/// What a test reads of one released package.
pub(super) struct Released {
    pub entries: BTreeMap<String, Vec<u8>>,
    /// The PDF's text, whitespace squashed to single spaces.
    pub flat: String,
    /// The PDF outline's titles.
    pub outline: Vec<String>,
}

/// The released package of `report`, with its real compiled PDF. `None` without `typst`.
pub(super) fn released(report: ScanReport) -> Option<Released> {
    if !super::tests::typst_on_path() {
        eprintln!("skipping: typst not on PATH");
        return None;
    }
    let built = std::thread::spawn(move || {
        let decisions = all_confirmed(&report);
        let sealed = report.seal();
        let options = client_options();
        let reviewed = ReviewedReport::unreviewed(&sealed, &decisions);
        let json = build_report_json(&reviewed, None, &options);
        let data = render_data_json(&json).expect("data.json renders");
        let pdf = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime")
            .block_on(crate::report_export::compile_pdf(&json))
            .expect("the PDF compiles");
        let package = assemble_package(
            &reviewed,
            None,
            &options,
            "acme-inspection",
            (json, data, pdf),
        )
        .expect("the package assembles");
        let released = release(package).expect("the package clears the gate");
        read_zip_entries(&released.bytes).expect("zip")
    })
    .join()
    .expect("the build thread");
    let pdf = built
        .iter()
        .find(|(name, _)| name.ends_with(".pdf"))
        .map(|(_, bytes)| bytes.clone())
        .expect("the package has a PDF");
    let text = pdf_extract::extract_text_from_mem(&pdf).expect("the PDF's text extracts");
    let outline = pdf_extract::Document::load_mem(&pdf)
        .expect("the PDF loads")
        .get_toc()
        .map(|t| t.toc.iter().map(|e| e.title.clone()).collect())
        .unwrap_or_default();
    Some(Released {
        entries: built,
        flat: squash(&text),
        outline,
    })
}

fn squash(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// No whitespace at all: a cell wrapped over lines reads as one string.
fn tight(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

fn ai() -> Option<&'static Released> {
    static AI: OnceLock<Option<Released>> = OnceLock::new();
    AI.get_or_init(|| released(ai_run())).as_ref()
}

fn no_ai() -> Option<&'static Released> {
    static NO_AI: OnceLock<Option<Released>> = OnceLock::new();
    NO_AI.get_or_init(|| released(scan_report())).as_ref()
}

fn no_call() -> Option<&'static Released> {
    static NO_CALL: OnceLock<Option<Released>> = OnceLock::new();
    NO_CALL.get_or_init(|| released(no_call_run())).as_ref()
}

fn long_names() -> Option<&'static Released> {
    static LONG: OnceLock<Option<Released>> = OnceLock::new();
    LONG.get_or_init(|| released(long_name_run())).as_ref()
}

/// `flat` without the page furniture a page break drops into the section: the confidentiality
/// footer (up to its page number) and the draft line. They are every page's, not the section's.
fn without_page_furniture(flat: &str) -> String {
    let mut out = flat.replace("DRAFT: not yet reviewed by a human reviewer", " ");
    while let Some(start) = out.find("Confidential, prepared for") {
        let Some(page) = out[start..].find(", page ") else {
            break;
        };
        let digits = out[start + page + 7..]
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(out.len() - start - page - 7);
        out.replace_range(start..start + page + 7 + digits, " ");
    }
    squash(&out)
}

/// The section's printed text: from its intro to the end of its limits note, without the page
/// furniture.
fn section_text(flat: &str, view: &AiInventoryView) -> String {
    let flat = &without_page_furniture(flat);
    let start = flat
        .find(&squash(&view.intro))
        .unwrap_or_else(|| panic!("the section's intro is in the PDF: {flat}"));
    let note = squash(&view.limits_note);
    let end = flat[start..]
        .find(&note)
        .map(|at| start + at + note.len())
        .unwrap_or_else(|| panic!("the limits note follows the intro: {}", &flat[start..]));
    flat[start..end].to_string()
}

#[test]
fn an_ai_run_pdf_has_the_ai_inventory_section_with_one_row_per_call_site() {
    let Some(r) = ai() else { return };
    let section = client_section(&ai_run());
    let view = view(&section);
    assert!(
        r.outline.iter().any(|t| t == v::AI_INVENTORY),
        "the outline lists the section: {:?}",
        r.outline
    );
    let printed = tight(&section_text(&r.flat, &view));
    // Each call's place is printed once, and no other place is.
    for row in &view.rows {
        assert_eq!(
            printed.matches(&tight(&row.place)).count(),
            1,
            "{} printed once in {printed}",
            row.place
        );
    }
    assert_eq!(
        printed.matches(",line").count(),
        section.call_sites.len(),
        "the table has one row per call site: {printed}"
    );
    assert!(section.call_sites.len() >= 4);
    // The data the template read carries the same rows as the package's dataset.
    let data: serde_json::Value = serde_json::from_slice(
        &r.entries[&camerata_api_types::package_paths::json_path(
            camerata_api_types::package_paths::DS_AI_INVENTORY,
        )],
    )
    .expect("the dataset parses");
    assert_eq!(
        data.as_array().map(Vec::len),
        Some(view.rows.len()),
        "the PDF rows and the dataset rows"
    );
}

#[test]
fn the_section_sits_after_the_findings_and_before_the_appendices() {
    let Some(r) = ai() else { return };
    let at = |title: &str| {
        r.outline
            .iter()
            .position(|t| t == title)
            .unwrap_or_else(|| panic!("{title} in {:?}", r.outline))
    };
    assert_eq!(
        at(v::AI_INVENTORY),
        at("Dependencies") + 1,
        "{:?}",
        r.outline
    );
    assert_eq!(at("Next steps"), at(v::AI_INVENTORY) + 1, "{:?}", r.outline);
}

#[test]
fn the_summary_the_not_determined_count_and_the_limits_note_are_printed() {
    let Some(r) = ai() else { return };
    let view = view(&client_section(&ai_run()));
    for line in [
        &view.summary_line,
        &view.not_determined_line,
        &view.limits_note,
        &view.sheet_line,
    ] {
        assert!(!line.is_empty());
        assert!(r.flat.contains(&squash(line)), "{line:?} in {}", r.flat);
    }
    // The reason of the model the caller passes is printed under its row.
    let unresolved = view
        .rows
        .iter()
        .find(|row| row.place.starts_with("src/unresolved.js"))
        .expect("the unresolved row");
    assert_eq!(unresolved.model, "not determined");
    assert!(
        tight(&r.flat).contains(&tight(&unresolved.not_determined)),
        "{:?} in the PDF",
        unresolved.not_determined
    );
}

#[test]
fn the_executive_summary_carries_one_line_about_the_inventory() {
    let Some(r) = ai() else { return };
    let view = view(&client_section(&ai_run()));
    assert!(!view.front_line.is_empty());
    let front = squash(&view.front_line);
    assert_eq!(r.flat.matches(&front).count(), 1, "{front:?}");
    // The first "Executive summary" is the contents page's line; the second is the section.
    let (summary, _) = r
        .flat
        .match_indices("Executive summary")
        .nth(1)
        .expect("the summary section");
    let terms = r.flat[summary..]
        .find(v::KEY_TERMS)
        .map(|at| summary + at)
        .expect("Key terms follows the summary");
    let at = r.flat.find(&front).expect("printed");
    assert!(
        (summary..terms).contains(&at),
        "the line is in the executive summary"
    );
}

#[test]
fn a_run_with_no_ai_use_has_no_ai_inventory_heading_or_placeholder() {
    let Some(r) = no_ai() else { return };
    assert!(
        !r.outline.iter().any(|t| t == v::AI_INVENTORY),
        "{:?}",
        r.outline
    );
    let sample = view(&client_section(&ai_run()));
    for absent in [
        v::AI_INVENTORY,
        sample.intro.as_str(),
        sample.limits_note.as_str(),
        "No call to a model was found.",
    ] {
        assert!(
            !r.flat.contains(&squash(absent)),
            "{absent:?} in a PDF with no AI use"
        );
    }
}

#[test]
fn an_ai_library_with_no_call_prints_the_section_saying_so() {
    let Some(r) = no_call() else { return };
    let view = view(&client_section(&no_call_run()));
    assert!(
        r.outline.iter().any(|t| t == v::AI_INVENTORY),
        "{:?}",
        r.outline
    );
    let printed = section_text(&r.flat, &view);
    assert!(
        printed.contains("No call to a model was found."),
        "{printed}"
    );
    assert!(
        !printed.contains(",line") && !printed.contains(", line"),
        "{printed}"
    );
}

#[test]
fn a_sixty_character_model_id_and_a_ninety_character_path_print_whole() {
    let Some(r) = long_names() else { return };
    assert_eq!(LONG_MODEL.chars().count(), 60);
    assert_eq!(LONG_PATH.chars().count(), 90);
    let printed = tight(&r.flat);
    assert!(
        printed.contains(LONG_MODEL),
        "the model id is cut: {}",
        r.flat
    );
    assert!(printed.contains(LONG_PATH), "the path is cut: {}", r.flat);
}

#[test]
fn the_printed_section_follows_the_client_text_rules() {
    let mut checked = 0;
    for (r, report) in [(ai(), ai_run()), (no_call(), no_call_run())] {
        let Some(r) = r else { return };
        let view = view(&client_section(&report));
        let printed = section_text(&r.flat, &view);
        // The client's own model ids and paths are quoted as they are; the rules hold for our
        // words around them.
        let mut words = printed.clone();
        for row in &view.rows {
            words = words.replace(&squash(&row.place), " ");
            words = words.replace(&squash(&row.model), " ");
        }
        let breaks = client_rule_breaks(&words);
        assert!(breaks.is_empty(), "{breaks:#?} in {printed}");
        checked += printed.len();
    }
    assert!(checked > 400, "anti-vacuity: {checked} characters");
}
