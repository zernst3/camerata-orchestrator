//! [`section`]: the one function that assembles the AI section from the run's recorded maps and the
//! reviewed rows, and [`lane_view`], the review screen's read of the same section.

use std::collections::HashMap;

use camerata_api_types::ai_inventory::{
    AiCallSite, AiFinding, AiFindingAtCall, AiInput, AiLaneView, AiOutput, AiPrompt, AiSection,
    AiTool, MODEL_ENV_DEFAULT, MODEL_FROM_CONSTANT, MODEL_LITERAL, MODEL_NOT_DETERMINED,
    NOT_DETERMINED, NO_PROMPT, TOP_LEVEL,
};
use camerata_checks::ai_app::inventory::{
    CallSite, Completeness, Fact, ModelId, PromptKind, Scope, Traced,
};
use serde::Serialize;

use super::{CallLines, RepoAiMap};
use crate::onboard::Finding;
use crate::report_export::{finding_key, DispositionWire, ReviewedReport};

/// The domain of the rules the lane's Findings view lists.
const AI_APP_DOMAIN: &str = "ai-app";

/// The AI section of the reviewed run: `None` when no repo of it armed the `ai-app` domain (a run
/// with no AI use, or one saved before the AI layer). The package's report data, its
/// `json/inspection.json`, its `ai-inventory` dataset and the review screen's AI lane all call
/// this, and nothing else builds the section.
///
/// Rows are ordered by the run's repo order, then file, line and column (the map's own order).
/// A call's findings are the rows not ruled out whose repo and file are the call's and whose line
/// is inside the call's lines ([`finding_in_call`]).
pub fn section(
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
) -> Option<AiSection> {
    if !has_section(reviewed) {
        return None;
    }
    let report = reviewed.report();
    let mut maps: Vec<&RepoAiMap> = report.ledger.ai_maps().iter().collect();
    let order = |repo: &str| {
        report
            .repos
            .iter()
            .position(|r| r == repo)
            .unwrap_or(usize::MAX)
    };
    maps.sort_by(|a, b| (order(&a.repo), &a.repo).cmp(&(order(&b.repo), &b.repo)));
    let live = live_findings(&report.findings, reviewed.dispositions());
    let titles = rule_titles(corpus);

    let mut out = AiSection::default();
    for m in maps {
        out.repos.push(m.repo.clone());
        out.incomplete.extend(m.incomplete.iter().cloned());
        let inventory = match m.inventory() {
            Ok(inventory) => inventory,
            // A map that was never built already says why in `incomplete`.
            Err(sentence) => {
                if m.map.is_some() {
                    out.incomplete.push(sentence);
                }
                continue;
            }
        };
        for site in inventory.call_sites() {
            let mut row = call_row(&m.repo, site, &m.call_lines);
            row.findings = live
                .iter()
                .filter(|(f, _)| finding_in_call(&f.repo, &f.path, f.line, &row))
                .map(|(f, wire)| finding_at(f, *wire, corpus, &titles))
                .collect();
            row.finding_count = row.findings.len();
            out.call_sites.push(row);
        }
    }
    out.model_not_determined = out
        .call_sites
        .iter()
        .filter(|c| c.model_status == MODEL_NOT_DETERMINED)
        .count();
    Some(out)
}

/// Whether the reviewed run has an AI section: a repo of it armed the `ai-app` domain, so the
/// inspection recorded a map (or why it could not). The review shell shows the AI lane exactly
/// when this holds, and [`section`] is `None` exactly when it does not.
pub fn has_section(reviewed: &ReviewedReport) -> bool {
    !reviewed.report().ledger.ai_maps().is_empty()
}

/// The review screen's AI lane (#759): the same [`section`], and the Findings view's rows (every
/// finding of an `ai-app` rule not ruled out, with the call it sits at). `None` exactly when
/// [`section`] is.
pub fn lane_view(
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    run_id: &str,
) -> Option<AiLaneView> {
    let section = section(reviewed, corpus)?;
    let report = reviewed.report();
    let titles = rule_titles(corpus);
    let ai_rules: Vec<String> = corpus
        .map(|c| {
            c.get_by_domain(AI_APP_DOMAIN)
                .iter()
                .map(|r| r.id.0.to_uppercase())
                .collect()
        })
        .unwrap_or_default();
    let findings = live_findings(&report.findings, reviewed.dispositions())
        .into_iter()
        .filter(|(f, _)| ai_rules.contains(&f.rule_id.to_uppercase()))
        .map(|(f, wire)| AiFinding {
            finding: finding_at(f, wire, corpus, &titles),
            repo: f.repo.clone(),
            entry_id: section
                .call_sites
                .iter()
                .find(|c| finding_in_call(&f.repo, &f.path, f.line, c))
                .map(|c| c.entry_id.clone())
                .unwrap_or_default(),
        })
        .collect();
    Some(AiLaneView {
        run_id: run_id.to_string(),
        section,
        findings,
    })
}

/// Whether a finding at `repo`, `path` and `line` sits at `call` (#759, J7): same repo, same file
/// and a line inside the call's lines, both ends included.
pub fn finding_in_call(repo: &str, path: &str, line: usize, call: &AiCallSite) -> bool {
    repo == call.repo
        && path == call.file
        && (call.start_line as usize..=call.end_line as usize).contains(&line)
}

/// The rows not ruled out, with the reviewer's decision, in file order.
fn live_findings<'a>(
    findings: &'a [Finding],
    dispositions: &'a HashMap<String, DispositionWire>,
) -> Vec<(&'a Finding, Option<&'a DispositionWire>)> {
    let mut live: Vec<(&Finding, Option<&DispositionWire>)> = findings
        .iter()
        .map(|f| (f, dispositions.get(&finding_key(f))))
        .filter(|(_, wire)| wire.is_none_or(|w| w.state != "FalsePositive"))
        .collect();
    live.sort_by(|(a, _), (b, _)| {
        (&a.repo, &a.path, a.line, &a.rule_id).cmp(&(&b.repo, &b.path, b.line, &b.rule_id))
    });
    live
}

fn rule_titles(corpus: Option<&camerata_rules::RuleSet>) -> HashMap<String, String> {
    corpus
        .map(|c| {
            c.iter()
                .map(|r| (r.id.0.to_uppercase(), r.title.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// The decision so far, in the review strip's words.
fn decision_word(wire: Option<&DispositionWire>) -> &'static str {
    match wire.map(|w| w.state.as_str()) {
        Some("Confirmed") => "Confirmed",
        Some("Ignored") => "Ignored",
        Some("TechDebt") => "Tech debt",
        _ => "Undecided",
    }
}

fn finding_at(
    f: &Finding,
    wire: Option<&DispositionWire>,
    corpus: Option<&camerata_rules::RuleSet>,
    titles: &HashMap<String, String>,
) -> AiFindingAtCall {
    AiFindingAtCall {
        rule_id: f.rule_id.clone(),
        rule_title: titles
            .get(&f.rule_id.to_uppercase())
            .cloned()
            .unwrap_or_else(|| f.rule_id.clone()),
        severity: crate::severity_bounds::bounded_severity(f, corpus),
        file: f.path.clone(),
        line: f.line,
        decision: decision_word(wire).to_string(),
        key: finding_key(f),
        node_id: f.group_path.get(2).cloned().unwrap_or_default(),
    }
}

/// The word a map value serializes to (`"agent run"`, `"request field"`), so the section says
/// exactly what the map says.
fn word<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(s)) => s,
        _ => NOT_DETERMINED.to_string(),
    }
}

fn fact_word<T: Serialize>(fact: &Fact<T>) -> (String, String) {
    match fact {
        Fact::Determined { value } => (word(value), String::new()),
        Fact::NotDetermined { reason } => (NOT_DETERMINED.to_string(), reason.to_string()),
    }
}

fn yes_no(fact: &Fact<bool>) -> String {
    match fact.value() {
        Some(true) => "yes".to_string(),
        Some(false) => "no".to_string(),
        None => NOT_DETERMINED.to_string(),
    }
}

fn note<T>(list: &Traced<T>) -> String {
    match &list.completeness {
        Completeness::Complete => String::new(),
        Completeness::NotDetermined { reason } => reason.to_string(),
    }
}

fn prompt_kind(kind: &PromptKind) -> String {
    match kind {
        PromptKind::InlineLiteral => "inline literal".to_string(),
        PromptKind::TemplateFile { path } => format!("template file {path}"),
        PromptKind::ConstantInOtherFile => "constant in another file".to_string(),
        PromptKind::LoadedAtRuntime => "loaded at runtime".to_string(),
        PromptKind::BuiltFromVariables => "built from variables".to_string(),
    }
}

/// One row of the section from one call site of the map.
fn call_row(repo: &str, site: &CallSite, lines: &[CallLines]) -> AiCallSite {
    let at = site.location();
    let entry_id = site.id().to_string();
    let (start_line, end_line) = lines
        .iter()
        .find(|l| l.entry_id == entry_id)
        .map_or((at.line, at.line), |l| (l.start_line, l.end_line));
    let (model, model_status, model_note) = match &site.model {
        ModelId::Literal { value } => (value.clone(), MODEL_LITERAL, String::new()),
        ModelId::FromConstant { name, value } => (value.clone(), MODEL_FROM_CONSTANT, name.clone()),
        ModelId::EnvironmentDefault { variable, default } => {
            (default.clone(), MODEL_ENV_DEFAULT, variable.clone())
        }
        ModelId::NotDetermined { reason } => (
            NOT_DETERMINED.to_string(),
            MODEL_NOT_DETERMINED,
            reason.to_string(),
        ),
    };
    let (provider, provider_note) = fact_word(&site.provider);
    let (operation, _) = fact_word(&site.operation);
    let prompts: Vec<AiPrompt> = site
        .prompts
        .items
        .iter()
        .map(|p| AiPrompt {
            role: word(&p.role),
            kind: p
                .kind
                .value()
                .map_or_else(|| NOT_DETERMINED.to_string(), prompt_kind),
            note: match (&p.kind, p.note) {
                (Fact::NotDetermined { reason }, _) => reason.to_string(),
                (Fact::Determined { .. }, Some(note)) => note.display_text().to_string(),
                (Fact::Determined { .. }, None) => String::new(),
            },
            location: format!("{}:{}-{}", p.span.file, p.span.start_line, p.span.end_line),
            size: fact_word(&p.size).0,
            includes_input: yes_no(&p.includes_input),
        })
        .collect();
    let prompt = if prompts.is_empty() {
        match site.prompts.completeness {
            Completeness::Complete => NO_PROMPT.to_string(),
            Completeness::NotDetermined { .. } => NOT_DETERMINED.to_string(),
        }
    } else {
        prompts
            .iter()
            .map(|p| format!("{}, {}", p.role, p.kind))
            .collect::<Vec<_>>()
            .join("; ")
    };
    let (runs_as, runs_as_note) = match &site.runs_as {
        Fact::Determined { value } => (word(&value.kind), String::new()),
        Fact::NotDetermined { reason } => (NOT_DETERMINED.to_string(), reason.to_string()),
    };
    AiCallSite {
        entry_id,
        repo: repo.to_string(),
        file: at.file.to_string(),
        line: at.line,
        column: at.column,
        function: match &at.scope {
            Scope::Module => TOP_LEVEL.to_string(),
            Scope::Function { path } => path.segments().join("."),
        },
        start_line,
        end_line,
        provider,
        provider_note,
        library: site.library.clone(),
        operation,
        model,
        model_status: model_status.to_string(),
        model_note,
        prompt,
        prompts_note: note(&site.prompts),
        prompts,
        inputs: site
            .inputs
            .items
            .iter()
            .map(|i| AiInput {
                source: word(&i.source),
                name: i.name.clone(),
                location: format!("{}:{}", i.at.file, i.at.line),
                hint: i
                    .hint
                    .map(|h| h.display_text().to_string())
                    .unwrap_or_default(),
            })
            .collect(),
        inputs_note: note(&site.inputs),
        outputs: site
            .outputs
            .items
            .iter()
            .map(|o| AiOutput {
                kind: word(&o.kind),
                location: format!("{}:{}", o.at.file, o.at.line),
            })
            .collect(),
        outputs_note: note(&site.outputs),
        runs_as,
        runs_as_note,
        tools: site
            .tools
            .items
            .iter()
            .map(|t| AiTool {
                name: t.name.clone(),
                location: format!("{}:{}", t.defined_at.file, t.defined_at.line),
                changes_data: yes_no(&t.write_capable),
            })
            .collect(),
        tools_note: note(&site.tools),
        stores: site
            .vector_stores
            .items
            .iter()
            .map(ToString::to_string)
            .collect(),
        stores_note: note(&site.vector_stores),
        finding_count: 0,
        findings: Vec::new(),
    }
}

#[cfg(test)]
#[path = "assemble_tests.rs"]
mod tests;
