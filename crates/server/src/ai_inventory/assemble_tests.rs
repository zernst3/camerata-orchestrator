//! [`section`] and [`lane_view`]: the one assembly of the AI section, over a run whose ledger holds
//! a map built from the made-up `acme-ai-sample` files.

use std::collections::HashMap;

use camerata_api_types::ai_inventory::{
    AiCallSite, MODEL_ENV_DEFAULT, MODEL_FROM_CONSTANT, MODEL_LITERAL, MODEL_NOT_DETERMINED,
    NOT_DETERMINED, NO_PROMPT,
};

use super::*;
use crate::ai_inventory::repo_map;
use crate::ai_inventory::tests::{
    ai_stack, line_of, read, sample_files, AI_REPO, LITERAL_JS, UNRESOLVED_JS,
};
use crate::onboard::{RepoAiMapState, ScanReport, SealedReport};

const AI_RULE: &str = "AI-APP-NO-BROWSER-PROVIDER-CALLS-1";
const OTHER_RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";

fn corpus() -> camerata_rules::RuleSet {
    let mut set = camerata_rules::RuleSet::default();
    set.push(camerata_rules::bare_rule(AI_RULE, "ai-app"));
    set.push(camerata_rules::bare_rule(OTHER_RULE, "security"));
    set
}

fn finding(repo: &str, path: &str, line: usize, rule: &str) -> Finding {
    Finding {
        repo: repo.to_string(),
        path: path.to_string(),
        line,
        rule_id: rule.to_string(),
        severity: "high".to_string(),
        snippet: "client.chat.completions.create(".to_string(),
        detail: "made-up finding".to_string(),
        ..Finding::default()
    }
}

/// A run over the AI repo with `findings`, its map recorded on the ledger.
fn ai_run(findings: Vec<Finding>) -> ScanReport {
    ai_run_over(&sample_files(), findings)
}

/// [`ai_run`] over `files` of the AI repo.
fn ai_run_over(files: &[(String, String)], findings: Vec<Finding>) -> ScanReport {
    let mut report = crate::release_gate::tests::scan_report();
    report.repos = vec![AI_REPO.to_string()];
    report.findings = findings;
    let m = repo_map(&ai_stack(AI_REPO), files, read(AI_REPO)).expect("armed");
    report
        .ai_call_map
        .record(RepoAiMapState::Armed(Box::new(m)));
    report
}

fn reviewed(
    sealed: &SealedReport,
    dispositions: &HashMap<String, DispositionWire>,
) -> ReviewedReport {
    ReviewedReport::unreviewed(sealed, dispositions)
}

fn row<'a>(section: &'a AiSection, file: &str) -> &'a AiCallSite {
    section
        .call_sites
        .iter()
        .find(|c| c.file == file)
        .unwrap_or_else(|| panic!("a row for {file}"))
}

fn reply_call_line() -> usize {
    line_of(LITERAL_JS, "client.chat.completions.create") as usize
}

#[test]
fn a_run_with_no_ai_map_has_no_section_and_no_lane() {
    let sealed = crate::release_gate::tests::scan_report().seal();
    let r = reviewed(&sealed, &HashMap::new());
    assert!(section(&r, Some(&corpus())).is_none());
    assert!(lane_view(&r, Some(&corpus()), "run-1").is_none());
}

#[test]
fn every_call_site_is_one_row_in_file_order() {
    let sealed = ai_run(Vec::new()).seal();
    let s = section(&reviewed(&sealed, &HashMap::new()), Some(&corpus())).expect("a section");
    assert_eq!(s.repos, vec![AI_REPO.to_string()]);
    let at: Vec<(&str, u32)> = s
        .call_sites
        .iter()
        .map(|c| (c.file.as_str(), c.line))
        .collect();
    let mut sorted = at.clone();
    sorted.sort();
    assert_eq!(at, sorted, "rows are in file and line order");
    assert!(s.call_sites.len() >= 4, "{at:?}");
    assert!(s.call_sites.iter().all(|c| c.repo == AI_REPO));
    assert!(s.call_sites.iter().all(|c| !c.entry_id.is_empty()));
    assert!(s.incomplete.is_empty(), "{:?}", s.incomplete);
}

#[test]
fn the_model_is_stated_as_the_code_states_it() {
    let sealed = ai_run(Vec::new()).seal();
    let s = section(&reviewed(&sealed, &HashMap::new()), Some(&corpus())).expect("a section");

    let literal = row(&s, "src/literal.js");
    assert_eq!(literal.model, "acme-chat-large-2");
    assert_eq!(literal.model_status, MODEL_LITERAL);
    assert_eq!(literal.model_note, "");

    let constant = row(&s, "src/constant.ts");
    assert_eq!(constant.model, "acme-summary-medium-1");
    assert_eq!(constant.model_status, MODEL_FROM_CONSTANT);
    assert_eq!(constant.model_note, "SUMMARY_MODEL");

    let env = row(&s, "src/env-default.js");
    assert_eq!(env.model, "acme-chat-small-3");
    assert_eq!(env.model_status, MODEL_ENV_DEFAULT);
    assert_eq!(env.model_note, "ACME_TITLE_MODEL");

    let unresolved = row(&s, "src/unresolved.js");
    assert_eq!(unresolved.model, NOT_DETERMINED);
    assert_eq!(unresolved.model_status, MODEL_NOT_DETERMINED);
    assert!(!unresolved.model_note.is_empty(), "the reason is kept");
    assert_eq!(s.model_not_determined, 1);
}

#[test]
fn a_row_states_where_it_is_and_what_runs_it() {
    let sealed = ai_run(Vec::new()).seal();
    let s = section(&reviewed(&sealed, &HashMap::new()), Some(&corpus())).expect("a section");
    let literal = row(&s, "src/literal.js");
    assert_eq!(literal.line as usize, reply_call_line());
    assert_eq!(literal.function, "reply");
    assert_eq!(
        literal.start_line,
        line_of(LITERAL_JS, "export async function reply")
    );
    assert!(literal.end_line > literal.line);
    assert_eq!(literal.library, "openai");
    assert!(!literal.provider.is_empty());
    // A part this inspection did not extract says so; it is never an empty list read as none.
    // Tools and stores are extracted now (#460, 6z3), so their empty list is a complete none.
    for (value, note) in [
        (literal.prompts.is_empty(), &literal.prompts_note),
        (literal.inputs.is_empty(), &literal.inputs_note),
        (literal.outputs.is_empty(), &literal.outputs_note),
    ] {
        assert!(!value || !note.is_empty(), "{literal:?}");
    }
    assert_eq!(literal.tools_note, "", "{literal:?}");
    assert_eq!(literal.stores_note, "", "{literal:?}");
    assert_eq!(literal.runs_as, NOT_DETERMINED);
    assert!(!literal.runs_as_note.is_empty(), "{literal:?}");
    if literal.prompts.is_empty() {
        assert_eq!(literal.prompt, NOT_DETERMINED);
    }
    // Never the prompt's text.
    let text = serde_json::to_string(literal).expect("writes");
    assert!(!text.contains("Translate to French"), "{text}");
}

#[test]
fn a_finding_inside_the_call_function_links_and_one_outside_does_not() {
    let inside = reply_call_line();
    let sealed = ai_run(vec![
        finding(AI_REPO, "src/literal.js", inside, AI_RULE),
        finding(AI_REPO, "src/literal.js", 1, OTHER_RULE),
        finding(AI_REPO, "src/other.js", inside, OTHER_RULE),
        finding("acme/other", "src/literal.js", inside, OTHER_RULE),
    ])
    .seal();
    let s = section(&reviewed(&sealed, &HashMap::new()), Some(&corpus())).expect("a section");
    let literal = row(&s, "src/literal.js");
    assert_eq!(literal.finding_count, 1);
    assert_eq!(literal.findings.len(), 1);
    let f = &literal.findings[0];
    assert_eq!(f.rule_id, AI_RULE);
    assert_eq!(f.rule_title, format!("Test-fixture rule {AI_RULE}"));
    assert_eq!(f.line, inside);
    assert_eq!(f.decision, "Undecided");
    assert!(!f.key.is_empty(), "the reviewer key is set for the lane");
    let others: usize = s
        .call_sites
        .iter()
        .filter(|c| c.file != "src/literal.js")
        .map(|c| c.finding_count)
        .sum();
    assert_eq!(others, 0);
}

#[test]
fn a_finding_ruled_a_false_positive_is_not_at_the_call() {
    let inside = reply_call_line();
    let f = finding(AI_REPO, "src/literal.js", inside, AI_RULE);
    let mut dispositions = HashMap::new();
    dispositions.insert(
        crate::report_export::finding_key(&f),
        DispositionWire {
            state: "FalsePositive".to_string(),
            ..DispositionWire::default()
        },
    );
    let sealed = ai_run(vec![f]).seal();
    let r = reviewed(&sealed, &dispositions);
    let s = section(&r, Some(&corpus())).expect("a section");
    assert_eq!(row(&s, "src/literal.js").finding_count, 0);
    assert!(lane_view(&r, Some(&corpus()), "run-1")
        .expect("a lane")
        .findings
        .is_empty());
}

#[test]
fn the_decision_so_far_is_in_the_review_strip_words() {
    let inside = reply_call_line();
    let f = finding(AI_REPO, "src/literal.js", inside, AI_RULE);
    let mut dispositions = HashMap::new();
    dispositions.insert(
        crate::report_export::finding_key(&f),
        DispositionWire {
            state: "TechDebt".to_string(),
            ..DispositionWire::default()
        },
    );
    let sealed = ai_run(vec![f]).seal();
    let s = section(&reviewed(&sealed, &dispositions), Some(&corpus())).expect("a section");
    assert_eq!(row(&s, "src/literal.js").findings[0].decision, "Tech debt");
}

#[test]
fn a_call_links_findings_on_both_end_lines_and_not_one_past() {
    let call = AiCallSite {
        repo: AI_REPO.to_string(),
        file: "src/a.js".to_string(),
        start_line: 10,
        end_line: 20,
        ..AiCallSite::default()
    };
    assert!(finding_in_call(AI_REPO, "src/a.js", 10, &call));
    assert!(finding_in_call(AI_REPO, "src/a.js", 20, &call));
    assert!(!finding_in_call(AI_REPO, "src/a.js", 9, &call));
    assert!(!finding_in_call(AI_REPO, "src/a.js", 21, &call));
    assert!(!finding_in_call(AI_REPO, "src/b.js", 15, &call));
    assert!(!finding_in_call("acme/other", "src/a.js", 15, &call));
}

#[test]
fn rows_follow_the_run_repo_order() {
    let mut report = crate::release_gate::tests::scan_report();
    report.repos = vec!["acme/zeta".to_string(), "acme/alpha".to_string()];
    for repo in ["acme/alpha", "acme/zeta"] {
        let m = repo_map(&ai_stack(repo), &sample_files(), read(repo)).expect("armed");
        report
            .ai_call_map
            .record(RepoAiMapState::Armed(Box::new(m)));
    }
    let sealed = report.seal();
    let s = section(&reviewed(&sealed, &HashMap::new()), None).expect("a section");
    assert_eq!(
        s.repos,
        vec!["acme/zeta".to_string(), "acme/alpha".to_string()]
    );
    let first_alpha = s
        .call_sites
        .iter()
        .position(|c| c.repo == "acme/alpha")
        .expect("alpha rows");
    assert!(s.call_sites[..first_alpha]
        .iter()
        .all(|c| c.repo == "acme/zeta"));
}

#[test]
fn a_repo_with_an_ai_library_and_no_call_has_a_section_with_no_rows() {
    let mut report = crate::release_gate::tests::scan_report();
    report.repos = vec![AI_REPO.to_string()];
    let files = vec![(
        "src/settings.ts".to_string(),
        "export const MODEL = \"acme-flash-2\";\n".to_string(),
    )];
    let m = repo_map(&ai_stack(AI_REPO), &files, read(AI_REPO)).expect("armed");
    report
        .ai_call_map
        .record(RepoAiMapState::Armed(Box::new(m)));
    let sealed = report.seal();
    let s = section(&reviewed(&sealed, &HashMap::new()), None).expect("a section");
    assert!(s.call_sites.is_empty());
    assert_eq!(s.repos, vec![AI_REPO.to_string()]);
}

#[test]
fn a_map_not_built_and_a_map_unreadable_are_both_incomplete_never_silent() {
    let mut report = crate::release_gate::tests::scan_report();
    report.repos = vec!["acme/alpha".to_string(), "acme/zeta".to_string()];
    report.ai_call_map.record(RepoAiMapState::Armed(Box::new(
        crate::ai_inventory::tests::not_saved("acme/alpha"),
    )));
    let mut newer =
        repo_map(&ai_stack("acme/zeta"), &sample_files(), read("acme/zeta")).expect("armed");
    if let Some(serde_json::Value::Object(o)) = newer.map.as_mut() {
        o.insert("schema_version".to_string(), serde_json::json!(999));
    }
    report
        .ai_call_map
        .record(RepoAiMapState::Armed(Box::new(newer)));
    let sealed = report.seal();
    let s = section(&reviewed(&sealed, &HashMap::new()), None).expect("a section");
    assert!(s.call_sites.is_empty());
    assert_eq!(s.incomplete.len(), 2, "{:?}", s.incomplete);
    assert!(
        s.incomplete[0].contains("could not be saved with this inspection"),
        "{:?}",
        s.incomplete
    );
    assert!(
        s.incomplete[1].contains("cannot be read"),
        "{:?}",
        s.incomplete
    );
}

#[test]
fn the_lane_lists_the_ai_rule_findings_with_the_call_they_sit_at() {
    let inside = reply_call_line();
    let away = line_of(UNRESOLVED_JS, "Made-up translator") as usize;
    let sealed = ai_run(vec![
        finding(AI_REPO, "src/literal.js", inside, AI_RULE),
        finding(AI_REPO, "src/unresolved.js", away, AI_RULE),
        finding(AI_REPO, "src/literal.js", inside, OTHER_RULE),
    ])
    .seal();
    let lane = lane_view(
        &reviewed(&sealed, &HashMap::new()),
        Some(&corpus()),
        "run-7",
    )
    .expect("a lane");
    assert_eq!(lane.run_id, "run-7");
    assert_eq!(lane.findings.len(), 2, "only the ai-app rule's findings");
    assert!(lane.findings.iter().all(|f| f.finding.rule_id == AI_RULE));
    let literal = row(&lane.section, "src/literal.js");
    let at_call = lane
        .findings
        .iter()
        .find(|f| f.finding.file == "src/literal.js")
        .expect("the finding at the call");
    assert_eq!(at_call.entry_id, literal.entry_id);
    let away_from_call = lane
        .findings
        .iter()
        .find(|f| f.finding.file == "src/unresolved.js")
        .expect("the finding away from a call");
    assert_eq!(away_from_call.entry_id, "");
}

#[test]
fn the_lane_reads_the_same_section_the_package_reads() {
    let sealed = ai_run(vec![finding(
        AI_REPO,
        "src/literal.js",
        reply_call_line(),
        AI_RULE,
    )])
    .seal();
    let r = reviewed(&sealed, &HashMap::new());
    let lane = lane_view(&r, Some(&corpus()), "run-1").expect("a lane");
    assert_eq!(Some(lane.section), section(&r, Some(&corpus())));
}

/// The one row of a run over a single made-up file.
fn row_of(source: &str) -> AiCallSite {
    let files = vec![("src/f.ts".to_string(), source.to_string())];
    let sealed = ai_run_over(&files, Vec::new()).seal();
    let mut s = section(&reviewed(&sealed, &HashMap::new()), Some(&corpus())).expect("a section");
    assert_eq!(s.call_sites.len(), 1, "{:?}", s.call_sites);
    s.call_sites.remove(0)
}

const CLIENT_TS: &str = "import OpenAI from \"openai\";\nconst client = new OpenAI();\n";

/// A prompt whose kind the code does not settle (#459) keeps its reason, and a prompt assembled in
/// another function says it is not traced: neither is a bare "not determined" on any surface.
#[test]
fn a_prompt_the_code_does_not_settle_keeps_its_reason() {
    let two_kinds = row_of(&format!(
        "import fs from \"node:fs\";\n{CLIENT_TS}export async function f(useFile) {{\n  let text = \"Fixed text.\";\n  if (useFile) {{\n    text = fs.readFileSync(\"prompts/a.txt\", \"utf8\");\n  }}\n  return client.chat.completions.create({{\n    model: \"acme-chat-small-1\",\n    messages: [{{ role: \"system\", content: text }}],\n  }});\n}}\n"
    ));
    assert_eq!(two_kinds.prompts[0].kind, NOT_DETERMINED, "{two_kinds:?}");
    assert!(!two_kinds.prompts[0].note.is_empty(), "{two_kinds:?}");

    let assembled = row_of(&format!(
        "import {{ buildPrompt }} from \"./prompt-builder\";\n{CLIENT_TS}export async function reply(ticket) {{\n  const prompt = buildPrompt(ticket);\n  return client.chat.completions.create({{\n    model: \"acme-chat-small-1\",\n    messages: [{{ role: \"user\", content: prompt }}],\n  }});\n}}\n"
    ));
    assert_eq!(assembled.prompts[0].kind, "built from variables");
    assert_eq!(assembled.prompts[0].note, "not traced");
}

/// An empty list the extractor read whole is "none"; it is not a fact left open.
#[test]
fn a_call_the_code_shows_to_have_no_prompt_reads_none() {
    let row = row_of(&format!(
        "{CLIENT_TS}export async function f() {{\n  return client.chat.completions.create({{ model: \"acme-chat-small-3\", messages: [] }});\n}}\n"
    ));
    assert_eq!((row.prompts.len(), row.prompts_note.as_str()), (0, ""));
    assert_eq!(row.prompt, NO_PROMPT);
}
