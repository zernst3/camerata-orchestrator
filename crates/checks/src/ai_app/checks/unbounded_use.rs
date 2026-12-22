//! `AI-APP-MODEL-USE-BOUNDED-1` (#382): a model call with no limit on the answer's length or no
//! time limit, and an agent that calls the model again and again with no limit on the steps.
//!
//! A deterministic check over the map: it reads only [`CallSite::limits`], which the limits
//! extractor fills ([`crate::ai_app::extractors::call_context`]). For each limit there are three
//! answers:
//!
//! - **Set**, in the code or by the library's own documented default: nothing is reported.
//! - **Not set**, and the library documents that there is no limit then (or the code turns it
//!   off): part of the finding.
//! - **Anything else** (a value the caller passes in, a client made in a file the map did not
//!   follow, a default that was not read): not determined, never a finding.
//!
//! One row per call: one finding, whichever limits are missing (PO ruling on #374, 2026-12-22),
//! or one coverage note. A limit that is open on a call with a finding is named in the finding. The limit
//! on how often one user can call an endpoint is its own rule (#1625).
//!
//! # No double report
//!
//! In browser code that `AI-APP-NO-BROWSER-PROVIDER-CALLS-1` reports, that finding stays and
//! this rule adds nothing in the file: moving the call to the server replaces it.

use std::collections::BTreeSet;

use crate::ai_app::inventory::{
    AiInventory, CallLimits, CallSite, Fact, Language, LineRef, Reason, Runtime, Setting, WhenUnset,
};
use crate::ai_app::patterns::browser_provider::BrowserProviderChecker;
use crate::ai_app::registry::{AiCheckReport, AiMapCheck, CoverageNote};
use crate::arch_checker::{
    ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_LOW, SEVERITY_MEDIUM,
};

/// The rule this check answers.
pub const RULE_MODEL_USE_BOUNDED: &str = "AI-APP-MODEL-USE-BOUNDED-1";

/// This file's registration slot.
pub fn register() -> Option<Box<dyn AiMapCheck>> {
    Some(Box::new(UnboundedUseCheck))
}

/// The check in the registry's shape.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnboundedUseCheck;

impl AiMapCheck for UnboundedUseCheck {
    fn rule_ids(&self) -> &'static [&'static str] {
        &[RULE_MODEL_USE_BOUNDED]
    }

    fn check(&self, map: &AiInventory, repo: &RepoView<'_>) -> AiCheckReport {
        let mut report = AiCheckReport::default();
        let taken = files_of_the_browser_rule(map, repo);
        for site in map.call_sites() {
            let in_browser = site.context.runtime.value() == Some(&Runtime::Browser);
            if in_browser && taken.contains(site.location().file.as_str()) {
                continue;
            }
            let answers = answers(&site.limits);
            if let Some(violation) = finding(site, &answers) {
                report.violations.push(violation);
            } else if let Some(open) = open_questions(&answers) {
                report.coverage_notes.push(CoverageNote {
                    rule_id: RULE_MODEL_USE_BOUNDED.to_string(),
                    entry: Some(site.id().clone()),
                    reason: Reason::new(open).unwrap_or_else(|_| Reason::not_extracted()),
                });
            }
        }
        report
    }
}

/// An agent library the map does not read, at the first line that loads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentLibrary {
    pub library: &'static str,
    pub file: String,
    pub line: usize,
}

/// The agent libraries whose step limits this rule does not look at, each once. The names are from
/// the libraries' own pages, opened on 2026-12-22:
/// https://docs.langchain.com/oss/python/langgraph/graph-api,
/// https://docs.langchain.com/oss/python/langchain/agents and
/// https://github.com/openai/openai-agents-python/blob/main/README.md.
pub fn agent_libraries(repo: &RepoView<'_>) -> Vec<AgentLibrary> {
    let mut out: Vec<AgentLibrary> = Vec::new();
    for (path, source) in repo.files {
        let Some(language) = crate::model_calls::source_language(path) else {
            continue;
        };
        let may_load = ["langgraph", "langchain", "agents"]
            .iter()
            .any(|name| source.contains(name));
        if !may_load || crate::model_calls::skipped(path) {
            continue;
        }
        for (at, line) in source.lines().enumerate() {
            let library = match language {
                Language::Python => python_agent_library(line.trim_start()),
                _ => ecma_agent_library(line.trim_start()),
            };
            let Some(library) = library else { continue };
            if !out.iter().any(|used| used.library == library) {
                out.push(AgentLibrary {
                    library,
                    file: path.clone(),
                    line: at + 1,
                });
            }
        }
    }
    out
}

const LANGGRAPH: &str = "LangGraph";
const LANGCHAIN_AGENTS: &str = "LangChain's agents";
const OPENAI_AGENTS: &str = "the OpenAI Agents SDK";

fn python_agent_library(line: &str) -> Option<&'static str> {
    let loads = |module: &str| {
        ["from ", "import "].iter().any(|word| {
            line.strip_prefix(word)
                .and_then(|rest| rest.strip_prefix(module))
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', ' ', ',']))
        })
    };
    if loads("langgraph") {
        return Some(LANGGRAPH);
    }
    if loads("langchain.agents") {
        return Some(LANGCHAIN_AGENTS);
    }
    // `agents` is also a name an app gives a folder of its own.
    let names = line.strip_prefix("from agents import ")?;
    names
        .split([',', '(', ')', ' '])
        .any(|name| matches!(name, "Agent" | "Runner"))
        .then_some(OPENAI_AGENTS)
}

fn ecma_agent_library(line: &str) -> Option<&'static str> {
    let is_load = ["import", "export", "}", "const", "let", "var"]
        .iter()
        .any(|word| line.starts_with(word));
    let names = |module: &str| {
        is_load
            && ['"', '\'']
                .iter()
                .any(|q| line.contains(&format!("{q}{module}")))
    };
    if names("@langchain/langgraph") {
        return Some(LANGGRAPH);
    }
    if names("@openai/agents") {
        return Some(OPENAI_AGENTS);
    }
    (names("langchain") && line.contains("createAgent")).then_some(LANGCHAIN_AGENTS)
}

/// The files in which the browser rule reports a defect. Read only when the map holds a call in
/// browser code.
fn files_of_the_browser_rule(map: &AiInventory, repo: &RepoView<'_>) -> BTreeSet<String> {
    let any_browser = map
        .call_sites()
        .iter()
        .any(|s| s.context.runtime.value() == Some(&Runtime::Browser));
    if !any_browser {
        return BTreeSet::new();
    }
    BrowserProviderChecker
        .check(repo)
        .into_iter()
        .filter(|v| v.grade == ViolationGrade::Defect)
        .map(|v| v.file)
        .collect()
}

/// The three limits, in the order the text names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Limit {
    Output,
    Time,
    Steps,
}

/// What the map says about one limit.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Answer {
    /// Set, by the code or by the library, or not needed for this kind of call.
    Fine,
    /// Nothing limits it. `off` is the line that turns the library's own limit off.
    Missing { off: Option<LineRef> },
    /// The map does not settle it.
    Open(Reason),
}

fn answers(limits: &CallLimits) -> [(Limit, Answer); 3] {
    [
        (
            Limit::Output,
            answer(&limits.output_cap, &limits.unset.output_cap),
        ),
        (Limit::Time, answer(&limits.timeout, &limits.unset.timeout)),
        (
            Limit::Steps,
            answer(&limits.step_limit, &limits.unset.step_limit),
        ),
    ]
}

fn answer(setting: &Fact<Setting>, unset: &WhenUnset) -> Answer {
    if *unset == WhenUnset::NotNeeded {
        return Answer::Fine;
    }
    match (setting, unset) {
        (Fact::NotDetermined { reason }, _) => Answer::Open(reason.clone()),
        (
            Fact::Determined {
                value: Setting::Set { .. },
            },
            _,
        ) => Answer::Fine,
        (_, WhenUnset::NoLimit) => Answer::Missing { off: None },
        (_, WhenUnset::TurnedOff { at }) => Answer::Missing {
            off: Some(at.clone()),
        },
        (_, WhenUnset::LibraryLimit { .. } | WhenUnset::NotNeeded) => Answer::Fine,
        (_, WhenUnset::NotRead) => Answer::Open(
            Reason::new(
                "the code sets none, and what the library does then was not confirmed in its \
                 documentation",
            )
            .unwrap_or_else(|_| Reason::not_extracted()),
        ),
    }
}

/// The one finding of a call that lacks a limit.
fn finding(site: &CallSite, answers: &[(Limit, Answer)]) -> Option<ArchViolation> {
    let missing: Vec<(Limit, Option<&LineRef>)> = answers
        .iter()
        .filter_map(|(limit, answer)| match answer {
            Answer::Missing { off } => Some((*limit, off.as_ref())),
            _ => None,
        })
        .collect();
    if missing.is_empty() {
        return None;
    }
    let names: Vec<&str> = missing.iter().map(|(limit, _)| absent(*limit)).collect();
    let mut message = format!("This model call has {}.", joined(&names));
    for (limit, off) in &missing {
        message.push(' ');
        message.push_str(&consequence(*limit, site));
        if let Some(at) = off {
            message.push_str(&format!(
                " The code turns the limit off at {}:{}.",
                at.file.as_str(),
                at.line
            ));
        }
    }
    if let Some(open) = open_questions(answers) {
        message.push_str(&format!(" Not determined for this call: {open}."));
    }
    let severity = if missing.iter().any(|(limit, _)| *limit == Limit::Steps) {
        SEVERITY_MEDIUM
    } else {
        SEVERITY_LOW
    };
    Some(ArchViolation {
        grade: ViolationGrade::Defect,
        rule_id: RULE_MODEL_USE_BOUNDED.to_string(),
        file: site.location().file.as_str().to_string(),
        line: site.location().line as usize,
        object: Some(site.id().to_string()),
        message,
        severity,
    })
}

fn absent(limit: Limit) -> &'static str {
    match limit {
        Limit::Output => "no limit on the length of the answer",
        Limit::Time => "no time limit",
        Limit::Steps => "no limit on the number of steps",
    }
}

fn consequence(limit: Limit, site: &CallSite) -> String {
    match limit {
        Limit::Output => "One answer can run to the longest the model allows. Every part of it \
                          is billed."
            .to_string(),
        Limit::Time => {
            "When the provider is slow or down, the request waits with no end.".to_string()
        }
        Limit::Steps => {
            let place = match &site.limits.agent_loop {
                Some(at) if at.line != site.location().line => format!(
                    "The loop at {}:{} calls the model again",
                    at.file.as_str(),
                    at.line
                ),
                _ => "The library calls the model again".to_string(),
            };
            format!(
                "{place} after every tool result, until the model stops asking for tools. One \
                 request that keeps going runs up the bill."
            )
        }
    }
}

/// `a`, `a and b`, `a, b and c`.
fn joined(parts: &[&str]) -> String {
    match parts {
        [] => String::new(),
        [one] => (*one).to_string(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// What the map does not settle about a call, each limit with its reason. Said once: in the
/// call's finding when it has one, otherwise in its coverage note.
fn open_questions(answers: &[(Limit, Answer)]) -> Option<String> {
    let parts: Vec<String> = answers
        .iter()
        .filter_map(|(limit, answer)| match answer {
            Answer::Open(reason) => Some(format!("{} ({reason})", label(*limit))),
            _ => None,
        })
        .collect();
    (!parts.is_empty()).then(|| parts.join("; "))
}

fn label(limit: Limit) -> &'static str {
    match limit {
        Limit::Output => "limit on the length of the answer",
        Limit::Time => "time limit",
        Limit::Steps => "limit on the number of steps",
    }
}

#[cfg(test)]
mod tests;
