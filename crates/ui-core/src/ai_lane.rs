//! The AI lane of the review screen (#759): its views, the words it shows and the rows the shared
//! table reads, built from the one assembled AI section the server returns
//! ([`camerata_api_types::ai_inventory::AiLaneView`]). Pure: no I/O, no framework.
//!
//! The lane is read only. It never counts in the progress strip and never holds the export: the
//! decisions stay on the findings, in the other lanes.

use camerata_api_types::ai_inventory::{
    AiCallSite, AiFinding, AiFindingAtCall, AiSection, MODEL_ENV_DEFAULT, MODEL_FROM_CONSTANT,
    MODEL_LITERAL, MODEL_NOT_DETERMINED, NOT_DETERMINED,
};

use crate::tree::thousands;

/// The AI tab's hover text.
pub const TAB_HOVER: &str = "What the inspection found about the AI in this app.";
/// While the lane reads the section.
pub const LOADING: &str = "Loading the AI inventory";
/// A repo whose stack showed an AI library, with no call to a model found.
pub const NO_CALL: &str = "The inspection found an AI library but no call to a model.";
/// A filter hides every row.
pub const NO_MATCH: &str = "No call site matches the filter.";
/// A filter hides every finding row.
pub const NO_FINDING_MATCH: &str = "No finding matches the filter.";
/// The Findings view of a run with no finding of an AI rule.
pub const NO_AI_FINDING: &str = "No finding of an AI rule in this inspection.";
/// The detail pane of a call with no finding in its lines (a count of zero, never "clean").
pub const NO_FINDING_AT_CALL: &str = "No finding at this call.";
/// The banner over a section the inspection could not read in full. The reasons follow it, one per
/// line, because the Coverage view that will hold them is not built yet.
pub const INCOMPLETE: &str = "The AI passes did not finish. What was not read:";
/// Where the rows of the Call sites view come from, in the package's words. The workbook sheet
/// is not built yet (#465), so the line names the files that are.
pub const SAME_ROWS: &str = "Same rows as the ai-inventory files in the client package.";
/// A view whose screen is not built yet.
pub const NOT_BUILT: &str = "Not built yet.";
/// The toast after **Copy entry**.
pub const COPIED: &str = "Copied";

/// The views of the lane, in button order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AiView {
    Findings,
    CallSites,
    Tools,
    VectorStores,
    FrameworkItems,
    Coverage,
}

impl AiView {
    /// Every view, in button order.
    pub const ALL: [AiView; 6] = [
        Self::Findings,
        Self::CallSites,
        Self::Tools,
        Self::VectorStores,
        Self::FrameworkItems,
        Self::Coverage,
    ];

    /// The view the lane opens on.
    pub const DEFAULT: AiView = Self::CallSites;

    /// The button's name.
    pub fn label(self) -> &'static str {
        match self {
            Self::Findings => "Findings",
            Self::CallSites => "Call sites",
            Self::Tools => "Tools",
            Self::VectorStores => "Vector stores",
            Self::FrameworkItems => "Framework items",
            Self::Coverage => "Coverage",
        }
    }

    /// A stable id for element ids and test selectors.
    pub fn slug(self) -> &'static str {
        match self {
            Self::Findings => "findings",
            Self::CallSites => "call-sites",
            Self::Tools => "tools",
            Self::VectorStores => "vector-stores",
            Self::FrameworkItems => "framework-items",
            Self::Coverage => "coverage",
        }
    }

    /// Whether the view's screen is built. A button of a view that is not is disabled and says so.
    pub fn is_built(self) -> bool {
        matches!(self, Self::Findings | Self::CallSites)
    }
}

/// `14 call sites, 3 with the model not determined.` and where the rows come from.
pub fn summary_line(section: &AiSection) -> String {
    let n = section.call_sites.len();
    format!(
        "{} {}, {} with the model not determined. {SAME_ROWS}",
        thousands(n),
        if n == 1 { "call site" } else { "call sites" },
        thousands(section.model_not_determined),
    )
}

/// One row of the Call sites view, as the shared table shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallSiteRow {
    pub entry_id: String,
    pub provider: String,
    pub model: String,
    /// The model cell's hover text: the reason when the model is not determined, else where the
    /// code states it.
    pub model_tip: String,
    pub file_line: String,
    pub function: String,
    pub prompt: String,
    pub tools: String,
    pub stores: String,
    pub findings: usize,
}

/// The Call sites row of `call`.
pub fn call_site_row(call: &AiCallSite) -> CallSiteRow {
    CallSiteRow {
        entry_id: call.entry_id.clone(),
        provider: call.provider.clone(),
        model: call.model.clone(),
        model_tip: model_tip(call),
        file_line: format!("{}:{}", call.file, call.line),
        function: call.function.clone(),
        prompt: call.prompt.clone(),
        tools: count_or_not_determined(call.tools.len(), &call.tools_note),
        stores: count_or_not_determined(call.stores.len(), &call.stores_note),
        findings: call.finding_count,
    }
}

/// The model's status in the pane's words, with what the code names.
pub fn model_status_text(call: &AiCallSite) -> String {
    match call.model_status.as_str() {
        MODEL_LITERAL => MODEL_LITERAL.to_string(),
        MODEL_FROM_CONSTANT => format!("{MODEL_FROM_CONSTANT} ({})", call.model_note),
        MODEL_ENV_DEFAULT => format!("{MODEL_ENV_DEFAULT} ({})", call.model_note),
        MODEL_NOT_DETERMINED => format!("{MODEL_NOT_DETERMINED}: {}", call.model_note),
        other => other.to_string(),
    }
}

fn model_tip(call: &AiCallSite) -> String {
    if call.model_status == MODEL_NOT_DETERMINED {
        call.model_note.clone()
    } else {
        model_status_text(call)
    }
}

/// A list's count, or "not determined" when the inspection could not tell (never a zero that
/// reads as none).
fn count_or_not_determined(n: usize, note: &str) -> String {
    if n == 0 && !note.is_empty() {
        NOT_DETERMINED.to_string()
    } else {
        thousands(n)
    }
}

/// One line of the detail pane: a label and its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetailLine {
    pub label: &'static str,
    pub text: String,
}

/// A list's lines in the pane, the reason it is not known or "None".
fn list_text(items: Vec<String>, note: &str) -> String {
    match (items.is_empty(), note.is_empty()) {
        (true, true) => "None".to_string(),
        (true, false) => note.to_string(),
        (false, true) => items.join("; "),
        (false, false) => format!("{} ({note})", items.join("; ")),
    }
}

/// The facts of `call` in the pane's order. Never the text of a prompt: the section has none.
pub fn detail_lines(call: &AiCallSite) -> Vec<DetailLine> {
    let line = |label, text: String| DetailLine { label, text };
    let provider = if call.provider_note.is_empty() {
        call.provider.clone()
    } else {
        format!("{} ({})", call.provider, call.provider_note)
    };
    let runs_as = if call.runs_as_note.is_empty() {
        call.runs_as.clone()
    } else {
        format!("{}: {}", call.runs_as, call.runs_as_note)
    };
    vec![
        line("Entry", call.entry_id.clone()),
        line("Repo", call.repo.clone()),
        line("Place", format!("{}:{}", call.file, call.line)),
        line("Function", call.function.clone()),
        line("Provider", provider),
        line("Library", call.library.clone()),
        line("Operation", call.operation.clone()),
        line("Model", call.model.clone()),
        line("Model status", model_status_text(call)),
        line(
            "Prompts",
            list_text(
                call.prompts
                    .iter()
                    .map(|p| {
                        let kind = if p.note.is_empty() {
                            p.kind.clone()
                        } else {
                            format!("{} ({})", p.kind, p.note)
                        };
                        format!(
                            "{}, {kind}, at {}, size {}, includes input {}",
                            p.role, p.location, p.size, p.includes_input
                        )
                    })
                    .collect(),
                &call.prompts_note,
            ),
        ),
        line(
            "Inputs",
            list_text(
                call.inputs
                    .iter()
                    .map(|i| {
                        let mut s = format!("{} {} at {}", i.source, i.name, i.location);
                        if !i.hint.is_empty() {
                            s.push_str(&format!(" ({})", i.hint));
                        }
                        s
                    })
                    .collect(),
                &call.inputs_note,
            ),
        ),
        line(
            "Output",
            list_text(
                call.outputs
                    .iter()
                    .map(|o| format!("{} at {}", o.kind, o.location))
                    .collect(),
                &call.outputs_note,
            ),
        ),
        line("Runs as", runs_as),
        line(
            "Tools",
            list_text(
                call.tools
                    .iter()
                    .map(|t| {
                        format!(
                            "{} at {}, changes data {}",
                            t.name, t.location, t.changes_data
                        )
                    })
                    .collect(),
                &call.tools_note,
            ),
        ),
        line("Stores", list_text(call.stores.clone(), &call.stores_note)),
    ]
}

/// One finding of the pane's **Findings at this call** list.
pub fn finding_line(f: &AiFindingAtCall) -> String {
    format!(
        "{}: {} ({}, {}) at {}:{}",
        f.rule_id, f.rule_title, f.severity, f.decision, f.file, f.line
    )
}

/// What **Copy entry** puts on the clipboard: the entry id and its facts as plain text, for an
/// issue about a wrong entry.
pub fn copy_text(call: &AiCallSite) -> String {
    let mut out = String::new();
    for l in detail_lines(call) {
        out.push_str(&format!("{}: {}\n", l.label, l.text));
    }
    out.push_str(&format!("Findings at this call: {}\n", call.finding_count));
    for f in &call.findings {
        out.push_str(&format!("- {}\n", finding_line(f)));
    }
    out
}

/// One row of the Findings view: an AI rule's finding, with the call it sits at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiFindingRow {
    pub key: String,
    pub rule: String,
    pub severity: String,
    pub decision: String,
    pub file_line: String,
    /// The call's entry id, or "no call" when the finding sits at none.
    pub call: String,
}

/// The Findings view row of `f`.
pub fn finding_row(f: &AiFinding) -> AiFindingRow {
    AiFindingRow {
        key: f.finding.key.clone(),
        rule: format!("{}: {}", f.finding.rule_id, f.finding.rule_title),
        severity: f.finding.severity.clone(),
        decision: f.finding.decision.clone(),
        file_line: format!("{}:{}", f.finding.file, f.finding.line),
        call: if f.entry_id.is_empty() {
            "no call".to_string()
        } else {
            f.entry_id.clone()
        },
    }
}

/// The row a cursor at `at` moves to after `delta` (`J` is 1, `K` is -1), within `len` rows.
/// No row yet puts the cursor on the first.
pub fn step_cursor(at: Option<usize>, delta: isize, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let next = match at {
        None => 0,
        Some(i) => i.saturating_add_signed(delta).min(len - 1),
    };
    Some(next)
}

#[cfg(test)]
#[path = "ai_lane_tests.rs"]
mod tests;
