//! The AI coverage statement (#725): what the inspection looked at in the AI layer of each repo,
//! what it could not see and what kind of inspection it was.
//!
//! One computation, [`ai_coverage`], over the run's own record: each repo's stack
//! ([`crate::onboard::RepoStack`]: the AI signals found and the kinds of signal checked), the scan
//! ledger (the map of model call sites with the files it could not read,
//! [`crate::ai_inventory::RepoAiMap`], and which AI rules ran) and the rule library (each rule's
//! title and sources). The map is the one the AI inventory section reads (#463), so the statement
//! and the inventory never count different calls. The PDF's Coverage section, the workbook (Rules
//! checked and Not checked) and `json/inspection.json` all print its result, so they cannot
//! disagree, and no figure is typed anywhere else.
//!
//! # The five states of a repo
//!
//! - **No AI use**: detection checked the files the inspection read and found no signal. One
//!   line: "No AI use found in the files this inspection read", the signals that were checked and
//!   what they do not detect (the PO ruling on #384: one line in the coverage section, no AI
//!   section). When the record shows files of the repo were not read, the line says AI use in
//!   them is not ruled out, and each dependency file AI detection could not open is named.
//! - **Not recorded**: the stack was saved before the kinds of signal checked were recorded. One
//!   line saying the AI use is not stated. Never "No AI use found", which the record cannot back.
//! - **Map not built**: AI use was found but the run holds no map of model call sites. The
//!   statement says the map was not built, with the reason the run recorded, and states no
//!   figure; it still names the AI rules applied, what is not covered and the read-only line.
//! - **Map not readable**: the run holds a map this build cannot read (a newer build wrote it).
//!   As "map not built", but the statement says so and never that no map was built.
//! - **Mapped**: the call site count (in the files the map read, with how many it could not read
//!   when there are any, and saying so when the inspection stopped at a file limit), each field's determined and not determined counts with the reasons, the AI rules applied with their sources, the AI rules that did not run, every file
//!   the map could not read, what the map does not follow, what no code inspection covers and the
//!   read-only line.
//!
//! The statement never says a field is covered unless the map says it is determined: a field no
//! extractor fills yet reads "not determined" with the map's own reason ("not extracted by this
//! inspection").

use std::collections::BTreeMap;

use camerata_checks::ai_app::inventory::{CallSite, Completeness, ModelId, Reason};
use serde::Serialize;

use crate::ai_inventory::RepoAiMap;
use crate::onboard::{AiSignalKind, RepoStack, ScanReport};

/// The kind of AI coverage a repo has in this run. See the module docs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AiCoverageState {
    NoAiUse,
    NotRecorded,
    MapNotBuilt,
    MapNotReadable,
    Mapped,
}

/// The AI coverage statement of one repo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AiCoverageJson {
    pub repo: String,
    pub state: AiCoverageState,
    /// The statement's first line. For a repo with no AI use, the whole statement.
    pub headline: String,
    /// Where the AI use was found ("Found in: package.json (openai)"); empty with no AI use.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub found_in: String,
    /// The number of model call sites in the map. `None` when no map was built.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_sites: Option<usize>,
    /// One figure per field of a call site, in a fixed order. Empty when no call site was found.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<AiFieldFigureJson>,
    /// The AI rules that ran on the repo, each with its sources. Empty with no AI use.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rules_applied: Vec<AiRuleAppliedJson>,
    /// The line about the rules applied when there is no list to give (none ran, or the rule
    /// library was not loaded for this export).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub rules_applied_note: String,
    /// The AI rules of the library that did not run on the repo, with why.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rules_not_run: Vec<AiRuleNotRunJson>,
    /// Every file the map could not read, with the reason.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files_not_read: Vec<AiFileNotReadJson>,
    /// Why else the map is not the whole answer, one plain sentence each: why it was not built,
    /// or that the inspection stopped at a file limit.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub map_gaps: Vec<String>,
    /// What the inspection does not cover in the AI layer, one plain line each.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub not_covered: Vec<String>,
    /// The read-only line; empty with no AI use.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub read_only: String,
}

impl AiCoverageJson {
    /// Whether the statement names code the inspection should have read for AI use and did not: a
    /// file not read, or a map that was not built, cannot be read or stopped short. What the map
    /// does not follow by design is not one.
    pub fn has_gap(&self) -> bool {
        !self.files_not_read.is_empty()
            || !self.map_gaps.is_empty()
            || matches!(
                self.state,
                AiCoverageState::MapNotBuilt | AiCoverageState::MapNotReadable
            )
    }
}

/// How many call sites have one field determined and how many do not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AiFieldFigureJson {
    /// The field's name, as the AI section names it ("Model id").
    pub field: String,
    pub determined: usize,
    pub not_determined: usize,
    /// "Model id: 2 determined, 1 not determined."
    pub text: String,
    /// Each reason a call site gives for the field not being determined, with how many give it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reasons: Vec<AiReasonCountJson>,
}

/// One reason a field is not determined, and on how many call sites.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AiReasonCountJson {
    pub reason: String,
    pub call_sites: usize,
    /// "not extracted by this inspection (3 call sites)".
    pub text: String,
}

/// One AI rule that ran, with its sources.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AiRuleAppliedJson {
    pub rule_id: String,
    pub title: String,
    pub sources: Vec<AiRuleSourceJson>,
}

/// One source of a rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AiRuleSourceJson {
    pub title: String,
    pub url: String,
}

/// One AI rule that did not run, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AiRuleNotRunJson {
    pub rule_id: String,
    pub title: String,
    pub why: String,
    /// "<title>: not run, because <why>."
    pub text: String,
}

/// One file the map of model call sites, or AI detection, could not read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AiFileNotReadJson {
    pub file: String,
    pub reason: String,
    /// "<file> was not read for model calls: <reason>." or, for a dependency file stack detection
    /// could not open, "<file> was not read for AI detection: <reason>."
    pub text: String,
}

/// The sentence after "No AI use found ..." when the record shows files of the repo were not read.
pub const FILES_NOT_READ: &str = "Files of this repository were not read (listed under Not \
                                  checked), so AI use in them is not ruled out.";

/// The domain the AI rules belong to in the rule library.
const AI_DOMAIN: &str = "ai-app";

/// The read-only line every statement of a repo with AI use ends with.
pub const READ_ONLY: &str =
    "This is a read-only inspection. It finds the paths. It does not try to exploit them.";

/// What no code inspection covers in the AI layer, for every repo with AI use (#725 scope).
pub const NOT_COVERED_BY_ANY_CODE_INSPECTION: [&str; 4] = [
    "Calls through a host or a wrapper library the inspection does not recognize.",
    "Which model runs when the code chooses it at runtime.",
    "Settings made at the model provider rather than in the code.",
    "Anything outside the inspected repos.",
];

/// The AI coverage statement of every repo of `report` that has a recorded stack, in the order
/// the stacks are recorded. `corpus` names each AI rule and its sources; without it the statement
/// says the rules applied are not stated. A repo with no recorded stack gets no statement: the run
/// recorded nothing about it (a run stopped before stack detection).
pub fn ai_coverage(
    report: &ScanReport,
    corpus: Option<&camerata_rules::RuleSet>,
) -> Vec<AiCoverageJson> {
    report
        .stacks
        .iter()
        .map(|stack| repo_statement(report, stack, corpus))
        .collect()
}

/// The statement of one repo, from its stack and the ledger.
fn repo_statement(
    report: &ScanReport,
    stack: &RepoStack,
    corpus: Option<&camerata_rules::RuleSet>,
) -> AiCoverageJson {
    let mut s = AiCoverageJson {
        repo: stack.repo.clone(),
        state: AiCoverageState::NotRecorded,
        headline: String::new(),
        found_in: String::new(),
        call_sites: None,
        fields: Vec::new(),
        rules_applied: Vec::new(),
        rules_applied_note: String::new(),
        rules_not_run: Vec::new(),
        files_not_read: Vec::new(),
        map_gaps: Vec::new(),
        not_covered: Vec::new(),
        read_only: String::new(),
    };
    let ai_use = stack.frameworks.iter().any(|f| f == AI_APP);
    if !ai_use {
        if stack.ai_signals_checked.is_empty() {
            s.headline = "AI use: not stated, because this inspection did not record which AI \
                          signals it checked."
                .to_string();
        } else {
            s.state = AiCoverageState::NoAiUse;
            let checked: Vec<&str> = stack
                .ai_signals_checked
                .iter()
                .map(|k| k.checked_text())
                .collect();
            // What the signals cannot see is named with them, and the finding is bounded by the
            // files read, so "no AI use found" is never read as "this repo uses no AI".
            s.headline = format!(
                "No AI use found in the files this inspection read. Signals checked: {}. These \
                 signals do not detect {}.",
                plain_list(&checked),
                or_list(camerata_ai_detect::NOT_DETECTED)
            );
            if files_of_repo_not_read(report, stack) {
                s.headline.push(' ');
                s.headline.push_str(FILES_NOT_READ);
            }
            s.files_not_read = detection_files_not_read(stack);
        }
        return s;
    }
    s.found_in = found_in(stack);
    s.files_not_read = detection_files_not_read(stack);
    let recorded = report
        .ai_call_map
        .armed()
        .into_iter()
        .find(|m| m.repo == stack.repo);
    if let Some(recorded) = recorded {
        s.files_not_read.extend(recorded.unread.iter().map(|u| {
            let reason = clean(u.reason.as_str());
            AiFileNotReadJson {
                text: format!(
                    "{} was not read for model calls: {}.",
                    u.file,
                    reason.trim_end_matches('.')
                ),
                file: u.file.clone(),
                reason,
            }
        }));
        s.map_gaps = recorded.incomplete.iter().map(|g| clean(g)).collect();
    }
    let map_saved = recorded.is_some_and(|m| m.map.is_some());
    match recorded.map(RepoAiMap::inventory) {
        Some(Err(_)) if map_saved => {
            s.state = AiCoverageState::MapNotReadable;
            s.headline = "AI use found. The map of model call sites saved with this inspection \
                          cannot be read by this version of the app, so no call site is counted \
                          and no field is stated as determined."
                .to_string();
        }
        None | Some(Err(_)) => {
            s.state = AiCoverageState::MapNotBuilt;
            s.headline = "AI use found. The map of model call sites was not built in this \
                          inspection, so no call site is counted and no field is stated as \
                          determined."
                .to_string();
        }
        Some(Ok(inventory)) => {
            s.state = AiCoverageState::Mapped;
            let sites = inventory.call_sites();
            let unread = recorded.map_or(0, |m| m.unread.len());
            s.call_sites = Some(sites.len());
            s.headline = mapped_headline(sites.len(), unread, !s.map_gaps.is_empty());
            if !sites.is_empty() {
                s.fields = FIELDS
                    .iter()
                    .map(|(field, reason_of)| figure(field, sites, *reason_of))
                    .collect();
            }
            s.not_covered.extend(
                camerata_checks::model_calls::NOT_FOLLOWED
                    .iter()
                    .map(|line| format!("Not in the map of model call sites: {line}.")),
            );
        }
    }
    let (applied, note, not_run) = ai_rules(report, &stack.repo, corpus);
    s.rules_applied = applied;
    s.rules_applied_note = note;
    s.rules_not_run = not_run;
    s.not_covered.extend(
        NOT_COVERED_BY_ANY_CODE_INSPECTION
            .iter()
            .map(|line| (*line).to_string()),
    );
    s.read_only = READ_ONLY.to_string();
    s
}

/// The first line of a mapped repo: the call sites the map found and, when it could not read
/// every file, how many it could not read. `stopped_short` says the record names another reason
/// the map is not the whole answer (the file limit, a type of file it does not read, a file the
/// inspection left out). Both counts are the record's own, so zero
/// call sites with a file not read never reads as the clean "found no call to a model".
fn mapped_headline(call_sites: usize, unread: usize, stopped_short: bool) -> String {
    if unread == 0 && !stopped_short {
        return match call_sites {
            0 => "AI use found, but the inspection found no call to a model.".to_string(),
            1 => "AI use found. The inspection found 1 model call site.".to_string(),
            n => format!("AI use found. The inspection found {n} model call sites."),
        };
    }
    let found = match call_sites {
        0 => "no call to a model".to_string(),
        1 => "1 model call site".to_string(),
        n => format!("{n} model call sites"),
    };
    let mut line = format!("AI use found. The inspection found {found} in the files it read.");
    match unread {
        0 => {}
        1 => line.push_str(" 1 file was not read for model calls and is listed under Not covered."),
        n => line.push_str(&format!(
            " {n} files were not read for model calls and are listed under Not covered."
        )),
    }
    if stopped_short {
        line.push_str(" Not every file of the repository was read, as Not covered says.");
    }
    line
}

/// Whether the run's record shows files of the repo of `stack` were not read: a file the walk
/// skipped (named in the ledger, any reason), the file limit reached, a type of file nothing
/// reads, a dependency file AI detection could not open or files counted but not named (the
/// ledger does not say which repo those belong to, so every repo of the run says it).
fn files_of_repo_not_read(report: &ScanReport, stack: &RepoStack) -> bool {
    let input = report.ledger.input();
    let repo = stack.repo.as_str();
    let named: usize = input.skipped_files.len();
    input.skipped_files.iter().any(|f| f.repo == repo)
        || input.file_cap_hits.iter().any(|h| h.repo == repo)
        || input.unrecognized_types.iter().any(|t| t.repo == repo)
        || !stack.ai_files_not_read.is_empty()
        || input.skipped_beyond_cap_total > 0
        || input.skipped_totals.total() > named
}

/// Each dependency file stack detection could not open for AI detection, named with why.
fn detection_files_not_read(stack: &RepoStack) -> Vec<AiFileNotReadJson> {
    stack
        .ai_files_not_read
        .iter()
        .map(|f| {
            let reason = clean(&f.reason);
            AiFileNotReadJson {
                text: format!(
                    "{} was not read for AI detection: {}.",
                    f.file,
                    reason.trim_end_matches('.')
                ),
                file: f.file.clone(),
                reason,
            }
        })
        .collect()
}

/// The framework label stack detection sets on a repo with AI use.
const AI_APP: &str = camerata_ui_core::scan::ai_app::AI_APP;

/// "Found in: package.json (openai)": the same words the inspection setup shows under the AI app
/// chip, from the signals in the record.
fn found_in(stack: &RepoStack) -> String {
    use camerata_ui_core::scan::ai_app::{found_in_line, AiSignalKind as Shown, AiSignalView};
    let shown: Vec<AiSignalView> = stack
        .ai_signals
        .iter()
        .map(|signal| AiSignalView {
            file: signal.file.clone(),
            library: signal.library.clone(),
            kind: match signal.kind {
                AiSignalKind::Dependency => Shown::Dependency,
                AiSignalKind::DevDependency => Shown::DevDependency,
                AiSignalKind::DenoImport => Shown::DenoImport,
                AiSignalKind::ProviderHost => Shown::ProviderHost,
            },
        })
        .collect();
    found_in_line(&shown).unwrap_or_default()
}

/// Why one field of a call site is not determined, or `None` when it is.
type ReasonOf = fn(&CallSite) -> Option<&Reason>;

/// The fields of a call site the statement counts, in the order the AI section names them, each
/// with how to read its "not determined" reason from the map.
const FIELDS: [(&str, ReasonOf); 14] = [
    ("Provider", |c| c.provider.reason()),
    ("Kind of call", |c| c.operation.reason()),
    ("Model id", |c| match &c.model {
        ModelId::NotDetermined { reason } => Some(reason),
        _ => None,
    }),
    ("Prompt", prompt),
    ("Tools", |c| traced(&c.tools.completeness)),
    ("Vector stores", |c| traced(&c.vector_stores.completeness)),
    ("Inputs", |c| traced(&c.inputs.completeness)),
    ("Output", |c| traced(&c.outputs.completeness)),
    ("Identity", |c| c.runs_as.reason()),
    ("Runtime", |c| c.context.runtime.reason()),
    ("Endpoints", |c| traced(&c.context.entrypoint.completeness)),
    ("Output limit", |c| c.limits.output_cap.reason()),
    ("Timeout", |c| c.limits.timeout.reason()),
    ("Step limit", |c| c.limits.step_limit.reason()),
];

/// Why a call's prompt is not determined: the list is not the whole answer, or the code does not
/// settle what one of its prompts is.
fn prompt(site: &CallSite) -> Option<&Reason> {
    traced(&site.prompts.completeness)
        .or_else(|| site.prompts.items.iter().find_map(|p| p.kind.reason()))
}

/// The reason a list is not the whole answer, or `None` when it is.
fn traced(completeness: &Completeness) -> Option<&Reason> {
    match completeness {
        Completeness::Complete => None,
        Completeness::NotDetermined { reason } => Some(reason),
    }
}

/// One field's figure over every call site, with each reason and how many call sites give it
/// (most first, then by the reason's words, so the order is fixed).
fn figure(field: &str, sites: &[CallSite], reason_of: ReasonOf) -> AiFieldFigureJson {
    let mut reasons: BTreeMap<String, usize> = BTreeMap::new();
    for site in sites {
        if let Some(reason) = reason_of(site) {
            *reasons.entry(clean(reason.as_str())).or_default() += 1;
        }
    }
    let not_determined: usize = reasons.values().sum();
    let determined = sites.len() - not_determined;
    let mut reasons: Vec<(String, usize)> = reasons.into_iter().collect();
    reasons.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    AiFieldFigureJson {
        field: field.to_string(),
        determined,
        not_determined,
        text: format!("{field}: {determined} determined, {not_determined} not determined."),
        reasons: reasons
            .into_iter()
            .map(|(reason, n)| AiReasonCountJson {
                text: format!("{reason} ({n} {})", call_sites_noun(n)),
                reason,
                call_sites: n,
            })
            .collect(),
    }
}

fn call_sites_noun(n: usize) -> &'static str {
    if n == 1 {
        "call site"
    } else {
        "call sites"
    }
}

/// The AI rules of `repo`: those that ran (with their sources), the line to print when none can
/// be listed, and those that did not run with why. A rule of the library that the ledger never
/// recorded for the repo was not selected for the inspection.
fn ai_rules(
    report: &ScanReport,
    repo: &str,
    corpus: Option<&camerata_rules::RuleSet>,
) -> (Vec<AiRuleAppliedJson>, String, Vec<AiRuleNotRunJson>) {
    let Some(corpus) = corpus else {
        return (
            Vec::new(),
            "AI rules applied: not stated, because the rule library was not loaded for this \
             export."
                .to_string(),
            Vec::new(),
        );
    };
    let ai_rules: Vec<&camerata_rules::Rule> =
        corpus.iter().filter(|r| r.domain == AI_DOMAIN).collect();
    // The entries about this repo (or no single repo), by rule id; a rule that ran on any entry
    // ran.
    let mut entries: BTreeMap<&str, (bool, Option<&str>)> = BTreeMap::new();
    for e in report
        .ledger
        .rules()
        .filter(|e| e.repo == repo || e.repo.is_empty())
    {
        let at = entries.entry(e.rule_id.as_str()).or_insert((false, None));
        at.0 |= e.ran;
        if at.1.is_none() {
            at.1 = e.skip_reason.as_deref();
        }
    }
    let mut applied = Vec::new();
    let mut not_run = Vec::new();
    for rule in ai_rules {
        let title = clean(&rule.title);
        match entries.get(rule.id.0.as_str()) {
            Some((true, _)) => applied.push(AiRuleAppliedJson {
                rule_id: rule.id.0.clone(),
                title,
                sources: rule
                    .sources
                    .iter()
                    .map(|src| AiRuleSourceJson {
                        title: clean(&src.title),
                        url: src.url.clone(),
                    })
                    .collect(),
            }),
            found => {
                let why = match found {
                    None => "it was not selected for this inspection".to_string(),
                    Some((_, Some(reason))) => clean(reason),
                    Some((_, None)) => "no reason was recorded".to_string(),
                };
                not_run.push(AiRuleNotRunJson {
                    rule_id: rule.id.0.clone(),
                    text: format!("{title}: not run ({why})."),
                    title,
                    why,
                });
            }
        }
    }
    let note = if applied.is_empty() {
        "AI rules applied: none ran on this repository.".to_string()
    } else {
        String::new()
    };
    (applied, note, not_run)
}

/// Text from the record or the library in the client's punctuation ([`crate::client_text`]).
fn clean(text: &str) -> String {
    crate::client_text::plain(text).trim().to_string()
}

/// `a`, `a and b`, `a, b and c`: a plain list with no serial comma.
fn plain_list(items: &[&str]) -> String {
    joined(items, "and")
}

/// `a`, `a or b`, `a, b or c`: the same list for alternatives.
fn or_list(items: &[&str]) -> String {
    joined(items, "or")
}

fn joined(items: &[&str], last_word: &str) -> String {
    match items {
        [] => String::new(),
        [one] => (*one).to_string(),
        [rest @ .., last] => format!("{} {last_word} {last}", rest.join(", ")),
    }
}

#[cfg(test)]
#[path = "ai_coverage_tests.rs"]
mod tests;
