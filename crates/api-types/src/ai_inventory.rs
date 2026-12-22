//! The AI section of an inspection (#463, #759): every model call site the inspection found in the
//! client's app, as one assembled object that both the client package and the review screen read.
//!
//! The server builds it with ONE function (`camerata_server::ai_inventory::section`) from the AI
//! surface map saved with the run. The package writes its rows as the `ai-inventory` dataset
//! (`json/ai-inventory.json` and `csv/ai-inventory.csv`) and carries the whole section in the
//! report data and `json/inspection.json`; the review screen's AI lane reads the same section from
//! `GET /api/projects/:id/review/ai` ([`AiLaneView`]). So the lane can never disagree with the
//! package.
//!
//! # What is never here
//!
//! No prompt text, no endpoint and no key: the map holds none (#459, #460), and these shapes have
//! no field that could carry one. A prompt is its kind, its lines, its size class and whether it
//! includes input.
//!
//! # Absent versus empty
//!
//! A run whose stack detection never armed the `ai-app` domain, or a run saved before the AI layer
//! existed, has no section at all (`None`), so the package has no AI files and the review screen no
//! AI lane. A section with no call site means the domain was armed and no call to a model was found.

use serde::{Deserialize, Serialize};

/// What every fact the code does not settle reads, on every surface.
pub const NOT_DETERMINED: &str = "not determined";

/// The `prompt` of a call the code shows to have no prompt.
pub const NO_PROMPT: &str = "none";

/// The `function` of a call at the top level of its file, outside every function.
pub const TOP_LEVEL: &str = "(top level)";

/// How the code states a call's model id (the `model_status` column).
pub const MODEL_LITERAL: &str = "literal";
/// See [`MODEL_LITERAL`].
pub const MODEL_FROM_CONSTANT: &str = "from a constant";
/// See [`MODEL_LITERAL`].
pub const MODEL_ENV_DEFAULT: &str = "default of an environment variable";
/// See [`MODEL_LITERAL`]. The same words as [`NOT_DETERMINED`].
pub const MODEL_NOT_DETERMINED: &str = NOT_DETERMINED;

/// The code of the AI lane endpoint's refusal of a run with no AI section (#759): no repo of the
/// run armed the `ai-app` domain, or the run was saved before the AI layer.
pub const NO_AI_USE_CODE: &str = "no_ai_use";
/// The words of that refusal.
pub const NO_AI_USE: &str = "This inspection found no AI use.";

/// The columns of the `ai-inventory` dataset, in the order a row writes them: the fields of
/// [`AiCallSite`]. A CSV of zero rows carries them as its header.
pub const CALL_SITE_COLUMNS: [&str; 30] = [
    "entry_id",
    "repo",
    "file",
    "line",
    "column",
    "function",
    "start_line",
    "end_line",
    "provider",
    "provider_note",
    "library",
    "operation",
    "model",
    "model_status",
    "model_note",
    "prompt",
    "prompts",
    "prompts_note",
    "inputs",
    "inputs_note",
    "outputs",
    "outputs_note",
    "runs_as",
    "runs_as_note",
    "tools",
    "tools_note",
    "stores",
    "stores_note",
    "finding_count",
    "findings",
];

/// The AI section: the call sites of every repo the `ai-app` domain was armed on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AiSection {
    /// The repos the inspection armed the `ai-app` domain on, in the run's order.
    pub repos: Vec<String>,
    /// One row per model call site, by repo, then file, line and column: the package's order.
    pub call_sites: Vec<AiCallSite>,
    /// How many of `call_sites` have a model id the code does not settle.
    pub model_not_determined: usize,
    /// Why the AI passes did not finish, one plain sentence each (a map that was not built, a file
    /// that may hold a call and could not be read). Empty when they finished.
    #[serde(default)]
    pub incomplete: Vec<String>,
}

/// One model call site: the row of the `ai-inventory` dataset and of the lane's Call sites view.
///
/// Every list carries a `*_note`: empty when the list is the whole answer (an empty list then
/// really means none), otherwise the plain reason the rest is not determined.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AiCallSite {
    /// The map's stable entry id.
    pub entry_id: String,
    pub repo: String,
    pub file: String,
    pub line: u32,
    pub column: u32,
    /// The enclosing function's names, outermost first, joined by dots; [`TOP_LEVEL`] outside
    /// every function.
    pub function: String,
    /// The lines a finding is linked to this call by (#759): the enclosing function when the
    /// inspection resolved it, otherwise the call's own line.
    pub start_line: u32,
    pub end_line: u32,
    /// The provider in lowercase, or [`NOT_DETERMINED`].
    pub provider: String,
    /// Why the provider is not determined; empty when it is.
    pub provider_note: String,
    /// The library as imported.
    pub library: String,
    /// What the call asks the model to do, or [`NOT_DETERMINED`].
    pub operation: String,
    /// The model id the code states, or [`NOT_DETERMINED`].
    pub model: String,
    /// One of [`MODEL_LITERAL`], [`MODEL_FROM_CONSTANT`], [`MODEL_ENV_DEFAULT`] or
    /// [`MODEL_NOT_DETERMINED`].
    pub model_status: String,
    /// The constant's name, the environment variable's name or why the model is not
    /// determined. Empty for a literal.
    pub model_note: String,
    /// The prompts in one line (`instruction, inline literal`), [`NO_PROMPT`] when the code shows
    /// the call has none, or [`NOT_DETERMINED`].
    pub prompt: String,
    pub prompts: Vec<AiPrompt>,
    pub prompts_note: String,
    pub inputs: Vec<AiInput>,
    pub inputs_note: String,
    pub outputs: Vec<AiOutput>,
    pub outputs_note: String,
    /// The identity the call runs with (`service role`, `signed-in user`), or [`NOT_DETERMINED`].
    pub runs_as: String,
    pub runs_as_note: String,
    pub tools: Vec<AiTool>,
    pub tools_note: String,
    /// The vector stores the call reads, by entry id.
    pub stores: Vec<String>,
    pub stores_note: String,
    /// How many findings sit at this call (`findings.len()`).
    pub finding_count: usize,
    /// The findings inside `start_line..=end_line` of `file` in `repo`, not ruled out, in file
    /// order.
    pub findings: Vec<AiFindingAtCall>,
}

/// One prompt of a call: where it is and what it is, never its text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AiPrompt {
    /// `instruction` or `messages`.
    pub role: String,
    /// `inline literal`, `template file`, `constant in another file`, `loaded at runtime`,
    /// `built from variables` or [`NOT_DETERMINED`].
    pub kind: String,
    /// Why the kind is not determined, and that the text is not traced when a part of it is
    /// assembled in another function. Empty when neither holds.
    pub note: String,
    /// `file:start-end`.
    pub location: String,
    /// `short`, `medium`, `long` or [`NOT_DETERMINED`].
    pub size: String,
    /// `yes`, `no` or [`NOT_DETERMINED`].
    pub includes_input: String,
}

/// One piece of data that reaches a call.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AiInput {
    /// Where it comes from (`request field`, `database read`, ...).
    pub source: String,
    /// The name the code gives it.
    pub name: String,
    /// `file:line`.
    pub location: String,
    /// `name suggests personal data`, or empty.
    pub hint: String,
}

/// Where a call's output goes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AiOutput {
    pub kind: String,
    /// `file:line`.
    pub location: String,
}

/// A tool the model can call.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AiTool {
    pub name: String,
    /// `file:line`.
    pub location: String,
    /// `yes`, `no` or [`NOT_DETERMINED`].
    pub changes_data: String,
}

/// A finding inside a call's lines.
///
/// `decision`, `key` and `node_id` are the reviewer's own: the review screen shows the decision so
/// far and opens the site in the Tree by its key and sub-group node. The client package leaves
/// them out (empty, so absent from its files), as it leaves out the site keys of a Fix; the
/// client reads the decision on the finding's own row.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AiFindingAtCall {
    pub rule_id: String,
    pub rule_title: String,
    pub severity: String,
    pub file: String,
    pub line: usize,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub decision: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub node_id: String,
}

impl AiFindingAtCall {
    /// The same finding with the reviewer's own fields cleared, as the client package carries it.
    pub fn for_client(&self) -> Self {
        Self {
            decision: String::new(),
            key: String::new(),
            node_id: String::new(),
            ..self.clone()
        }
    }
}

impl AiCallSite {
    /// The row as the client package carries it: every finding without the reviewer's fields.
    pub fn for_client(&self) -> Self {
        Self {
            findings: self
                .findings
                .iter()
                .map(AiFindingAtCall::for_client)
                .collect(),
            ..self.clone()
        }
    }
}

impl AiSection {
    /// The section as the client package carries it ([`AiCallSite::for_client`]).
    pub fn for_client(&self) -> Self {
        Self {
            call_sites: self.call_sites.iter().map(AiCallSite::for_client).collect(),
            ..self.clone()
        }
    }
}

/// `GET /api/projects/:id/review/ai`: the AI lane's data. `section` is the same assembled section
/// the package is built from; `findings` is the lane's Findings view (every finding of an `ai-app`
/// rule, not ruled out, with the decision so far), which the package carries in its finding files.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AiLaneView {
    pub run_id: String,
    pub section: AiSection,
    pub findings: Vec<AiFinding>,
}

/// One row of the lane's Findings view.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AiFinding {
    pub finding: AiFindingAtCall,
    pub repo: String,
    /// The call site the finding sits at, by entry id; empty when it is inside no call's lines.
    pub entry_id: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_client_form_drops_only_the_reviewers_own_fields() {
        let finding = AiFindingAtCall {
            rule_id: "AI-APP-X-1".into(),
            rule_title: "A rule".into(),
            severity: "high".into(),
            file: "src/a.ts".into(),
            line: 9,
            decision: "Confirmed".into(),
            key: "acme/app:src/a.ts:abc:0".into(),
            node_id: "sub:1".into(),
        };
        let site = AiCallSite {
            entry_id: "call:src/a.ts:f:0".into(),
            finding_count: 1,
            findings: vec![finding.clone()],
            ..AiCallSite::default()
        };
        let client = AiSection {
            call_sites: vec![site],
            ..AiSection::default()
        }
        .for_client();
        let json = serde_json::to_string(&client).unwrap();
        for reviewer_only in ["decision", "\"key\"", "node_id", "Confirmed", "sub:1"] {
            assert!(!json.contains(reviewer_only), "{reviewer_only} in {json}");
        }
        let kept = &client.call_sites[0].findings[0];
        assert_eq!(
            (kept.rule_id.as_str(), kept.line, kept.severity.as_str()),
            ("AI-APP-X-1", 9, "high")
        );
        // It reads back: the client form is still the same shape.
        let back: AiSection = serde_json::from_str(&json).unwrap();
        assert_eq!(back, client);
    }

    #[test]
    fn the_dataset_columns_are_the_fields_of_a_row() {
        // The order is the server's to check: only its build keeps JSON keys in field order.
        let row = serde_json::to_value(AiCallSite::default()).unwrap();
        let mut keys: Vec<&str> = row
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        let mut columns = CALL_SITE_COLUMNS.to_vec();
        columns.sort_unstable();
        assert_eq!(keys, columns);
    }

    #[test]
    fn the_model_status_words_are_fixed_and_not_determined_is_one_spelling() {
        assert_eq!(MODEL_NOT_DETERMINED, NOT_DETERMINED);
        for word in [
            MODEL_LITERAL,
            MODEL_FROM_CONSTANT,
            MODEL_ENV_DEFAULT,
            MODEL_NOT_DETERMINED,
        ] {
            assert!(!word.contains('\u{2014}'), "{word}");
        }
    }
}
