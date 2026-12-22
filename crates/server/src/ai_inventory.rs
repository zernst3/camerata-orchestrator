//! The AI section of an inspection (#463, #759): what the run records about the model calls in the
//! client's app, and the ONE function that assembles the section every surface reads.
//!
//! # Recorded at inspection time
//!
//! For each repo whose stack detection armed the `ai-app` domain (#370), the inspection builds the
//! AI surface map ([`camerata_checks::ai_app::inventory::AiInventory`]) with the model call-site
//! extractor's entry point ([`camerata_checks::model_calls::model_call_inventory`], #458, which
//! keeps the files it could not read) over the same files the inspection read, whatever its type
//! (#1132: building the map calls no model), and saves it in the report's AI call map
//! ([`crate::onboard::AiCallMap`]) as a [`RepoAiMap`]
//! ([`repo_map`]). It is the one map of the run: the map states the kinds of file it does not read
//! ([`camerata_checks::ai_app::inventory::coverage`]). With it go the lines each call links
//! findings by: the enclosing function, from the same resolver the finding code context uses, or
//! the call's own line. A repo the domain was not armed on records nothing, so a run with no AI use,
//! and a run saved before the AI layer, has no section anywhere.
//!
//! # Assembled at read time
//!
//! [`section`] turns the recorded maps and the reviewed rows into the
//! [`camerata_api_types::ai_inventory::AiSection`]. The package's report data,
//! `json/inspection.json`, the `ai-inventory` dataset and the review screen's AI lane
//! ([`lane_view`]) all call it, so none of them can disagree with another.
//!
//! # Fail closed
//!
//! A map that was not built (an older run), a file that may hold a call and was not
//! read, an inspection that stopped at a file limit and a map this build cannot read all go into
//! the section's `incomplete` list, in plain words, so neither the package nor the lane ever
//! presents a partial inventory as the whole one.

mod assemble;
pub mod client_text;

pub use assemble::{finding_in_call, has_section, lane_view, section};

use serde::{Deserialize, Serialize};

use camerata_checks::ai_app::inventory::{AiInventory, UnreadFile};
use camerata_checks::arch_checker::RepoView;
use camerata_checks::extract::enclosing::{enclosing_block, BlockKind};
use camerata_checks::extract::highlight_budget::HighlightBudget;
use camerata_checks::model_calls::{model_call_inventory, AiAppDomain};

use crate::onboard::RepoStack;

/// The framework stack detection sets when it arms the `ai-app` domain (#370). The inspection
/// builds a map exactly for the repos whose stack carries it.
pub const AI_APP_FRAMEWORK: &str = "AI app";

/// What the run records about the AI in one repo (in the report's one AI call map,
/// [`crate::onboard::AiCallMap`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoAiMap {
    /// `owner/repo`, as the run names it.
    pub repo: String,
    /// The map as written ([`AiInventory::to_json`]'s shape). Kept as JSON, read with
    /// [`AiInventory`]'s own checks when the section is assembled: a map a newer build wrote
    /// makes this section say it cannot be read, never the whole run record unreadable.
    /// `None` when the map was not built (`incomplete` says why).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub map: Option<serde_json::Value>,
    /// The files that may hold a model call and were not read, with the reason, sorted by path
    /// ([`camerata_checks::model_calls::ModelCallInventory::unread`]). Beside the map, so they
    /// are named even when this build cannot read the map.
    #[serde(default)]
    pub unread: Vec<UnreadFile>,
    /// Why else the map is not the whole answer (it was not built, the inspection stopped at a
    /// file limit), one plain sentence each. Always saved: a map saved before this was recorded
    /// has no such key and reads as [`gaps_not_recorded`], never as the whole answer.
    #[serde(default = "gaps_not_recorded")]
    pub incomplete: Vec<String>,
    /// The lines each call links findings by, by entry id.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub call_lines: Vec<CallLines>,
}

/// What a map saved before its gaps were recorded says about them (#1132's first saved shape held
/// the map alone).
fn gaps_not_recorded() -> Vec<String> {
    vec![
        "This inspection was saved before the AI call map recorded the files it could not read, so \
         the map may not be the whole answer."
            .to_string(),
    ]
}

/// The lines one call site links findings by (#759, J7): the enclosing function when the resolver
/// found one, the call's own line otherwise.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallLines {
    pub entry_id: String,
    pub start_line: u32,
    pub end_line: u32,
}

impl RepoAiMap {
    /// Everything that keeps the map from being the whole answer, one plain sentence each: every
    /// file not read, then the other reasons.
    pub fn gaps(&self) -> Vec<String> {
        self.unread
            .iter()
            .map(|u| {
                format!(
                    "{}: {} may hold a model call and was not read ({}).",
                    self.repo, u.file, u.reason
                )
            })
            .chain(self.incomplete.iter().cloned())
            .collect()
    }

    /// The map, read with the map's own checks. `Err` with a plain sentence when there is none or
    /// this build cannot read it.
    pub fn inventory(&self) -> Result<AiInventory, String> {
        let Some(value) = &self.map else {
            return Err(format!("{}: the AI call map was not built.", self.repo));
        };
        serde_json::from_value::<AiInventory>(value.clone()).map_err(|e| {
            format!(
                "{}: the AI call map saved with this inspection cannot be read by this version \
                 of the app ({e}).",
                self.repo
            )
        })
    }
}

/// Whether stack detection armed the `ai-app` domain on `stack`.
pub fn armed(stack: &RepoStack) -> bool {
    stack.frameworks.iter().any(|f| f == AI_APP_FRAMEWORK)
}

/// How the inspection read a repo, for what [`repo_map`] records about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapRead<'a> {
    /// The inspection stopped at a file limit, so files past it were not read.
    pub stopped_at_limit: bool,
    /// The files the walk named and did not hand over, for the map's own statement of what it
    /// did not read (#1132). The map cannot see them.
    pub walk_skipped: usize,
    /// How many of [`Self::walk_skipped`] can hold code of the app: all but build output,
    /// dependencies, images and other binary files. Any makes the map not the whole answer.
    pub code_left_out: usize,
    /// The repo, as the run names it.
    pub repo: &'a str,
    /// The run's Batch highlight budget per file.
    pub highlight_budget: HighlightBudget,
}

/// What the run records about the AI in one repo, whatever the inspection's type (#1132: the map
/// is deterministic and calls no model): `None` when the domain is not armed on it, so a
/// repo with no AI use has no map. The scan and the review seed both call this, over the
/// files the inspection read.
pub fn repo_map(
    stack: &RepoStack,
    files: &[(String, String)],
    read: MapRead<'_>,
) -> Option<RepoAiMap> {
    if !armed(stack) {
        return None;
    }
    let repo = read.repo;
    let view = RepoView {
        spec: repo,
        files,
        highlight_budget: read.highlight_budget,
    };
    let built =
        model_call_inventory(&view, AiAppDomain::Armed)?.with_walk_skipped(read.walk_skipped);
    let mut incomplete = Vec::new();
    if read.stopped_at_limit {
        incomplete.push(format!(
            "{repo}: the inspection stopped at a file limit, so files past it were not read for \
             model calls."
        ));
    }
    if let Some(coverage) = built.map.coverage().stated() {
        let kinds = coverage.types_not_read();
        if !kinds.is_empty() {
            incomplete.push(format!(
                "{repo}: the AI call map reads JavaScript, TypeScript and Python only, so these \
                 files were not read for model calls: {}.",
                kinds.join(", ")
            ));
        }
    }
    match read.code_left_out {
        0 => {}
        1 => incomplete.push(format!(
            "{repo}: 1 file the inspection left out (listed under Not checked) was not read for \
             model calls."
        )),
        n => incomplete.push(format!(
            "{repo}: {n} files the inspection left out (listed under Not checked) were not read \
             for model calls."
        )),
    }
    let call_lines = built
        .map
        .call_sites()
        .iter()
        .map(|site| {
            let at = site.location();
            let line = at.line;
            let source = files
                .iter()
                .find(|(path, _)| path == at.file.as_str())
                .map(|(_, text)| text.as_str());
            let (start_line, end_line) = source
                .and_then(|text| enclosing_block(at.file.as_str(), text, line as usize))
                .filter(|block| block.kind == BlockKind::Function)
                .map_or((line, line), |block| {
                    (to_u32(block.start_line), to_u32(block.end_line))
                });
            CallLines {
                entry_id: site.id().to_string(),
                start_line: start_line.min(line),
                end_line: end_line.max(line),
            }
        })
        .collect();
    let map = match built.map.to_json() {
        Ok(text) => serde_json::from_str(&text).ok(),
        Err(_) => None,
    };
    if map.is_none() {
        incomplete.push(format!(
            "{repo}: the AI call map could not be saved with this inspection."
        ));
    }
    Some(RepoAiMap {
        repo: repo.to_string(),
        map,
        unread: built.unread,
        incomplete,
        call_lines,
    })
}

/// The README's paragraph about the AI files (#463), for a package whose run carries `section`.
/// Every sentence states what the inspection read; none claims more.
pub fn readme_paragraph(section: &camerata_api_types::ai_inventory::AiSection) -> String {
    use camerata_api_types::package_paths::{
        csv_path, json_path, DS_AI_INVENTORY, INSPECTION_JSON,
    };
    let count = match section.call_sites.len() {
        0 => "No call to a model was found.".to_string(),
        1 => "1 call site.".to_string(),
        n => format!("{n} call sites."),
    };
    let mut text = format!(
        "{json} and {csv}\n\
         \x20 Every place the app calls a model, one row each, from the code of the repos whose\n\
         \x20 stack showed an AI library: the provider, the model as the code states it (or not\n\
         \x20 determined, with the reason), where each prompt is (never its text), the inputs,\n\
         \x20 where the output goes, the identity the call runs with, the tools, the stores and\n\
         \x20 the findings at that call. The same rows are the ai_inventory key of {inspection},\n\
         \x20 the {sheet} sheet of the workbook and the {sheet} section of the PDF.\n\
         \x20 {count}\n",
        json = json_path(DS_AI_INVENTORY),
        csv = csv_path(DS_AI_INVENTORY),
        inspection = INSPECTION_JSON,
        sheet = crate::xlsx_export::vocabulary::AI_INVENTORY,
    );
    if !section.incomplete.is_empty() {
        text.push_str("  The inspection could not read all of the AI layer, so these rows may not be every call:\n");
        for sentence in &section.incomplete {
            text.push_str(&format!("  - {sentence}\n"));
        }
    }
    text.push('\n');
    text
}

fn to_u32(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

#[cfg(test)]
pub(crate) mod tests;
