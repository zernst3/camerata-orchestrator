//! The client words of the AI inventory (#464, #465): the section's summary, its not determined
//! count, its limits note and each row's cells, read from the one assembled section. The runs
//! are made up: the `acme-ai-sample` files of the extractor (#458), a file at a long path with a
//! long model id, and a repo with an AI library and no call to a model.

use std::collections::HashMap;

use camerata_api_types::ai_inventory::{AiCallSite, AiPrompt, AiSection, NOT_DETERMINED};

use super::*;
use crate::ai_inventory::tests::{ai_stack, line_of, read, sample_files, AI_REPO, LITERAL_JS};
use crate::onboard::{Finding, RepoAiMapState, ScanReport};
use crate::report_export::ReviewedReport;

/// The rule whose made-up finding sits inside the literal call.
pub(crate) const AI_RULE: &str = "AI-APP-NO-BROWSER-PROVIDER-CALLS-1";

/// A model id of 60 characters and a path of 90: the long-name case of the PDF table (#464).
pub(crate) const LONG_MODEL: &str = "acme-enterprise-reasoning-large-context-preview-2026-12-01-x";
pub(crate) const LONG_PATH: &str =
    "services/customer-support/assistant/handlers/escalation/summarize-ticket-history-handle.js";

/// A run of the sample repo: its stack armed the `ai-app` domain and its map was recorded with
/// the inspection's own entry point, plus one made-up finding inside the literal call.
pub(crate) fn ai_run() -> ScanReport {
    let mut report = crate::release_gate::tests::scan_report();
    report.repos = vec![AI_REPO.to_string()];
    report.provenance.audited_refs[0].repo = AI_REPO.to_string();
    report.findings = vec![Finding {
        repo: AI_REPO.to_string(),
        path: "src/literal.js".to_string(),
        line: line_of(LITERAL_JS, "client.chat.completions.create") as usize,
        rule_id: AI_RULE.to_string(),
        severity: "high".to_string(),
        snippet: "client.chat.completions.create({".to_string(),
        detail: "a made-up finding at the call".to_string(),
        ..Finding::default()
    }];
    report.provenance.audited_rule_ids = vec![AI_RULE.to_string()];
    record(&mut report, &sample_files());
    report
}

/// A run whose one call has a 60 character model id in a file at a 90 character path.
pub(crate) fn long_name_run() -> ScanReport {
    let source = format!(
        "import OpenAI from \"openai\";\n\nconst client = new OpenAI();\n\n\
         export async function summarize(history) {{\n  \
         return client.chat.completions.create({{\n    model: \"{LONG_MODEL}\",\n    \
         messages: [{{ role: \"user\", content: history }}],\n  }});\n}}\n"
    );
    run_of(&[(LONG_PATH.to_string(), source)])
}

/// A run whose repo has an AI library and no call to a model: the section exists, with no row.
pub(crate) fn no_call_run() -> ScanReport {
    run_of(&[(
        "src/util.js".to_string(),
        "export function add(a, b) {\n  return a + b;\n}\n".to_string(),
    )])
}

/// A run of the AI repo whose map is built from `files`, with no finding.
pub(crate) fn run_of(files: &[(String, String)]) -> ScanReport {
    let mut report = crate::release_gate::tests::scan_report();
    report.repos = vec![AI_REPO.to_string()];
    report.provenance.audited_refs[0].repo = AI_REPO.to_string();
    report.findings = Vec::new();
    record(&mut report, files);
    report
}

fn record(report: &mut ScanReport, files: &[(String, String)]) {
    let map = crate::ai_inventory::repo_map(&ai_stack(AI_REPO), files, read(AI_REPO))
        .expect("the domain is armed");
    report
        .ai_call_map
        .record(RepoAiMapState::Armed(Box::new(map)));
}

/// The section of `report` as the client package carries it, from the one assembly.
pub(crate) fn client_section(report: &ScanReport) -> AiSection {
    let sealed = report.clone().seal();
    let reviewed = ReviewedReport::unreviewed(&sealed, &HashMap::new());
    crate::ai_inventory::section(&reviewed, None)
        .expect("the run has an AI section")
        .for_client()
}

/// Every string of the view, for the text checks.
pub(crate) fn every_string(v: &AiInventoryView) -> Vec<String> {
    let mut out = vec![
        v.title.clone(),
        v.front_line.clone(),
        v.intro.clone(),
        v.summary_line.clone(),
        v.not_determined_line.clone(),
        v.empty_line.clone(),
        v.incomplete_intro.clone(),
        v.not_determined_label.clone(),
        v.limits_note.clone(),
        v.sheet_line.clone(),
    ];
    out.extend(v.incomplete.iter().cloned());
    out.extend(v.columns.iter().cloned());
    for r in &v.rows {
        out.extend([
            r.model.clone(),
            r.provider.clone(),
            r.place.clone(),
            r.tools.clone(),
            r.stores.clone(),
            r.data.clone(),
            r.not_determined.clone(),
        ]);
    }
    out.retain(|s| !s.is_empty());
    out
}

/// The client text rules every sentence here is held to: no dash, no serial comma, American
/// English, "inspection" and never "scan", no word the vocabulary retired, and no word that
/// judges a call (the section lists facts; the findings judge).
pub(crate) fn client_rule_breaks(text: &str) -> Vec<String> {
    let mut breaks = Vec::new();
    let lower = text.to_lowercase();
    for (at, c) in crate::client_text::banned_in(text) {
        breaks.push(format!("U+{:04X} at {at}", c as u32));
    }
    if text.contains(" - ") || text.contains("--") {
        breaks.push("a hyphen used as a dash".to_string());
    }
    for conjunction in [", and ", ", or "] {
        if let Some(at) = text.find(conjunction) {
            let head = &text[..at];
            let clause_start = head.rfind(['.', ':', ';', '(']).map_or(0, |i| i + 1);
            if head[clause_start..].contains(", ") {
                breaks.push(format!("a serial comma: {}", &text[clause_start..at + 6]));
            }
        }
    }
    for british in [
        "recognis",
        "organis",
        "behaviour",
        "colour",
        "analys",
        "summaris",
        "licence",
        "centre",
    ] {
        if lower.contains(british) {
            breaks.push(format!("British spelling {british}"));
        }
    }
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    for judged in [
        "scan",
        "scanned",
        "scans",
        "problem",
        "problems",
        "risk",
        "risky",
        "unsafe",
        "vulnerable",
        "violation",
        "issue",
        "compliant",
        "compliance",
        "certified",
        "certification",
    ] {
        if words.contains(&judged) {
            breaks.push(format!("the word {judged:?}"));
        }
    }
    if let Some((retired, replacement)) = crate::xlsx_export::vocabulary::banned_synonym_in(text) {
        breaks.push(format!("retired word {retired:?}, use {replacement:?}"));
    }
    breaks
}

fn row_of<'a>(section: &'a AiSection, file: &str) -> &'a AiCallSite {
    section
        .call_sites
        .iter()
        .find(|c| c.file == file)
        .unwrap_or_else(|| panic!("a call site in {file}"))
}

#[test]
fn the_view_has_one_table_row_per_call_site_in_the_sections_order() {
    let section = client_section(&ai_run());
    assert!(section.call_sites.len() >= 4, "{section:?}");
    let v = view(&section);
    assert_eq!(v.rows.len(), section.call_sites.len());
    for (row, site) in v.rows.iter().zip(&section.call_sites) {
        assert_eq!(row.place, place_cell(site, &section));
        assert_eq!(row.model, model_cell(site));
    }
    assert_eq!(v.title, crate::xlsx_export::vocabulary::AI_INVENTORY);
    assert_eq!(v.title, "AI inventory");
}

#[test]
fn the_summary_counts_call_sites_models_providers_tools_and_stores() {
    let section = client_section(&ai_run());
    let v = view(&section);
    let calls = section.call_sites.len();
    let models: std::collections::BTreeSet<&str> = section
        .call_sites
        .iter()
        .filter(|c| c.model != NOT_DETERMINED)
        .map(|c| c.model.as_str())
        .collect();
    let providers: std::collections::BTreeSet<&str> = section
        .call_sites
        .iter()
        .filter(|c| c.provider != NOT_DETERMINED)
        .map(|c| c.provider.as_str())
        .collect();
    let expected = format!(
        "{calls} call sites, {} {}, {} {}, 0 tools and 0 vector stores.",
        models.len(),
        if models.len() == 1 { "model" } else { "models" },
        providers.len(),
        if providers.len() == 1 {
            "provider"
        } else {
            "providers"
        },
    );
    assert_eq!(v.summary_line, expected);
}

#[test]
fn the_not_determined_count_names_each_field_with_the_figure_and_points_to_the_reasons() {
    let section = client_section(&ai_run());
    let v = view(&section);
    let calls = section.call_sites.len();
    assert!(section.model_not_determined >= 1, "the sample has one");
    // The model figure is the section's own (the lane's and the coverage statement's figure).
    assert!(
        v.not_determined_line.starts_with(&format!(
            "Marked not determined: the model id at {} of {calls} call sites",
            section.model_not_determined
        )),
        "{}",
        v.not_determined_line
    );
    // The code settles the prompts, the tools and the stores of the sample's calls, so only the
    // data inputs join the model id.
    assert!(
        v.not_determined_line
            .contains(&format!(" and the data inputs at {calls}.")),
        "{}",
        v.not_determined_line
    );
    // A list the code leaves open at every call counts for each of them.
    let mut open = section.clone();
    for site in &mut open.call_sites {
        site.tools_note = "the tools are built at runtime".into();
        site.stores_note = "the stores are built at runtime".into();
    }
    let line = view(&open).not_determined_line;
    assert!(
        line.contains(&format!(
            "the tools at {calls} and the vector stores at {calls}"
        )),
        "{line}"
    );
    assert!(
        v.not_determined_line
            .ends_with("Each row gives the reason under it."),
        "{}",
        v.not_determined_line
    );
}

#[test]
fn a_not_determined_model_reads_not_determined_and_its_reason_is_on_the_row() {
    let section = client_section(&ai_run());
    let site = row_of(&section, "src/unresolved.js");
    assert_eq!(site.model, NOT_DETERMINED);
    assert_eq!(model_cell(site), "not determined");
    let reasons = not_determined_cell(site);
    assert!(
        reasons.contains(&format!("Model id: {}.", site.model_note)),
        "{reasons}"
    );
    let v = view(&section);
    let row = v
        .rows
        .iter()
        .find(|r| r.place.starts_with("src/unresolved.js"))
        .expect("the unresolved row");
    assert_eq!(row.model, "not determined");
    assert_eq!(row.not_determined, reasons);
}

#[test]
fn a_model_from_an_environment_default_names_the_variable() {
    let section = client_section(&ai_run());
    let site = row_of(&section, "src/env-default.js");
    assert_eq!(
        model_cell(site),
        format!("{} (default of {})", site.model, site.model_note)
    );
    let literal = row_of(&section, "src/literal.js");
    assert_eq!(model_cell(literal), "acme-chat-large-2");
    assert_eq!(model_status_cell(literal), "literal");
}

#[test]
fn reasons_shared_by_several_fields_are_said_once_with_the_fields_listed() {
    let section = client_section(&ai_run());
    let site = row_of(&section, "src/literal.js");
    assert_eq!(
        not_determined_cell(site),
        "Data inputs: inputs not traced beyond this function."
    );
    // One reason for the four lists.
    let mut site = site.clone();
    for note in [
        &mut site.prompts_note,
        &mut site.inputs_note,
        &mut site.tools_note,
        &mut site.stores_note,
    ] {
        *note = "not extracted by this inspection".into();
    }
    assert_eq!(
        not_determined_cell(&site),
        "Prompts, data inputs, tools and vector stores: not extracted by this inspection."
    );
}

/// A prompt whose kind the code does not settle (#459) counts as not determined and gives its
/// reason on the row; a settled one that is only not traced says so in its cell and counts for
/// nothing.
#[test]
fn a_prompt_kind_not_determined_is_counted_with_its_reason() {
    let mut section = client_section(&ai_run());
    for site in &mut section.call_sites {
        site.prompts_note = String::new();
        site.prompts = vec![AiPrompt {
            role: "instruction".into(),
            kind: "built from variables".into(),
            note: "not traced".into(),
            ..AiPrompt::default()
        }];
    }
    let traced = view(&section).not_determined_line;
    assert!(!traced.contains("the prompts"), "{traced}");
    assert_eq!(
        prompt_kind_cell(&section.call_sites[0]),
        "instruction: built from variables (not traced)"
    );
    assert!(!not_determined_cell(&section.call_sites[0]).contains("rompts"));

    let open = AiPrompt {
        role: "messages".into(),
        kind: NOT_DETERMINED.into(),
        note: "two different kinds reach the call".into(),
        ..AiPrompt::default()
    };
    section.call_sites[0].prompts.extend([open.clone(), open]);
    let line = view(&section).not_determined_line;
    assert!(line.contains("the prompts at 1"), "{line}");
    let site = &section.call_sites[0];
    assert!(
        prompt_kind_cell(site).contains("messages: not determined"),
        "{}",
        prompt_kind_cell(site)
    );
    let reasons = not_determined_cell(site);
    assert_eq!(
        reasons
            .matches("two different kinds reach the call")
            .count(),
        1,
        "{reasons}"
    );
    assert!(reasons.contains("Prompts"), "{reasons}");
}

#[test]
fn a_list_reads_its_items_none_or_not_determined() {
    assert_eq!(list_cell(&[], ""), "none");
    assert_eq!(list_cell(&[], "not extracted"), "not determined");
    assert_eq!(list_cell(&["a".to_string(), "b".to_string()], ""), "a, b");
    assert_eq!(
        list_cell(&["a".to_string()], "the rest is built at runtime"),
        "a and more not determined"
    );
}

#[test]
fn an_inventory_with_no_call_says_so_plainly_and_keeps_the_limits_note() {
    let section = client_section(&no_call_run());
    assert!(section.call_sites.is_empty());
    let v = view(&section);
    assert!(v.rows.is_empty());
    assert_eq!(v.empty_line, "No call to a model was found.");
    assert_eq!(v.summary_line, "");
    assert_eq!(v.not_determined_line, "");
    assert!(!v.limits_note.is_empty());
    assert!(!v.title.is_empty());
}

#[test]
fn the_limits_note_names_the_three_limits() {
    let v = view(&client_section(&ai_run()));
    let note = v.limits_note.to_lowercase();
    for limit in [
        "a plain http request to a model host the inspection does not recognize",
        "set only when the app runs",
        "files the inspection did not read",
    ] {
        assert!(note.contains(limit), "{limit:?} in {note:?}");
    }
}

/// "No call to a model was found." must never read as every kind of file having been searched:
/// the note under it points to the list of what the map does not follow, and each example it
/// gives is on that list.
#[test]
fn the_limits_note_points_to_the_kinds_of_code_the_map_does_not_follow() {
    for report in [ai_run(), no_call_run()] {
        let note = view(&client_section(&report)).limits_note;
        assert!(
            note.contains("The AI coverage statement names each kind of code and call"),
            "{note}"
        );
        for kind in [".vue", "notebook cells"] {
            assert!(note.contains(kind), "{kind} in {note}");
            assert!(
                camerata_checks::model_calls::NOT_FOLLOWED
                    .iter()
                    .any(|line| line.contains(kind)),
                "{kind} is on the list the statement prints"
            );
        }
    }
}

#[test]
fn an_incomplete_section_says_the_table_may_not_hold_every_call() {
    let mut section = client_section(&ai_run());
    section.incomplete.push(
        "acme/helpdesk: src/deep.js may hold a model call and was not read (too deep).".into(),
    );
    let v = view(&section);
    assert_eq!(
        v.incomplete_intro,
        "The inspection could not read all of the AI layer, so this table may not hold every call:"
    );
    assert_eq!(v.incomplete, section.incomplete);
}

#[test]
fn several_repos_name_the_repo_in_the_place() {
    let mut section = client_section(&ai_run());
    section.repos.push("acme/other".to_string());
    let site = section.call_sites[0].clone();
    assert!(
        place_cell(&site, &section).starts_with(&format!("{AI_REPO} / {}", site.file)),
        "{}",
        place_cell(&site, &section)
    );
}

#[test]
fn every_client_string_follows_the_client_text_rules() {
    let mut strings = Vec::new();
    for report in [ai_run(), long_name_run(), no_call_run()] {
        let mut section = client_section(&report);
        section.incomplete.push(
            "acme/helpdesk: the inspection stopped at a file limit, so files past it were not \
             read for model calls."
                .into(),
        );
        strings.extend(every_string(&view(&section)));
    }
    assert!(
        strings.len() > 30,
        "anti-vacuity: {} strings",
        strings.len()
    );
    let mut breaks = Vec::new();
    for s in &strings {
        for b in client_rule_breaks(s) {
            breaks.push(format!("{b}: {s:?}"));
        }
    }
    assert!(breaks.is_empty(), "{breaks:#?}");
}

#[test]
fn the_rule_checker_catches_each_kind_of_break() {
    for bad in [
        "a \u{2014} b",
        "models, tools, and stores",
        "the scan found it",
        "the colour of it",
        "a problem at the call",
        "a compliant call",
    ] {
        assert!(!client_rule_breaks(bad).is_empty(), "{bad:?} passes");
    }
    assert!(client_rule_breaks("models, tools and stores. A fact, and another").is_empty());
}
