//! Which tree node a rule id belongs under (design 3.4), and which rule family two rule ids are
//! in (design 3A.1 item 2).
//!
//! * A native id maps to `rule:<id>`.
//! * An external tool id (the row has a `preview_tool`) maps to the native rule it enforces
//!   when the mapping table below knows one, else to `rule:<tool>/<id>`.
//! * An `AI-` id maps to `rule:ai/<category>` for the row's calibration category, labelled
//!   "Model-named: <category>", else to `rule:ai/uncategorised`. No row is ever left out.
//! * An `AI-` row with a recorded rule fit (#616, [`crate::rule_fit`]) maps to the library rule
//!   it fits, `rule:<library id>`, and is in that rule's family. Its own `rule_id` is unchanged.
//!
//! Every rule node hangs under one area ([`Area`], #1789). [`area_of_node`] says which: the library
//! says it for a rule of its own, and the row's problem category says it for a name that no library
//! rule stands behind. What neither can place is under [`areas::NO_AREA_LABEL`].
//!
//! The tool-to-native pairs are DATA read from the existing tool tables (`lib.rs`'s
//! `external_tool_floor_category` and `finding_security_category`) and the corpus's own
//! `sources[].linter` entries; this module adds no pair of its own.

use std::collections::{BTreeMap, HashMap};

use camerata_api_types::areas::{self, Area};

use crate::onboard::Finding;

/// The problem category of a row that nothing could classify.
const UNCATEGORISED: &str = "uncategorised";
/// The problem category of an external-tool rule with no native counterpart and no category.
const OTHER_TOOLS: &str = "other-tools";

/// The rules the engine has of its own, with no file in the library, and their area.
const ENGINE_RULES: &[(&str, Area)] = &[
    (crate::dep_audit::DEP_AUDIT_RULE_ID, Area::Security),
    (crate::suppression::REASONLESS_RULE_ID, Area::Build),
];

/// The native floor rules that carry a security category in `finding_security_category`. A tool
/// rule whose category is shared by exactly one of these is the tool that enforces it.
const FLOOR_RULE_IDS: &[&str] = &[
    "SEC-NO-HARDCODED-SECRETS-1",
    "SEC-NO-PRIVATE-KEY-1",
    "SEC-NO-VENDOR-TOKEN-1",
    "SEC-NO-RAW-SQL-CONCAT-1",
    "SEC-NO-DISABLED-TLS-1",
    "SEC-NO-UNSAFE-DESERIALIZATION-1",
    "SEC-NO-UNSAFE-HTML-SINK-1",
    "SEC-NO-OPEN-REDIRECT-1",
    "SEC-NO-COMMAND-INJECTION-1",
    "RUBY-AVOID-EVAL-SEND-1",
];

/// Tool rule ids mapped to the native rule they enforce.
#[derive(Debug, Clone, Default)]
pub struct ToolMap {
    /// Normalised tool selector (lower case, no `clippy::` prefix) to native rule id, from the
    /// corpus's `sources[].linter` entries.
    selectors: HashMap<String, String>,
    /// The area of each rule that the given corpus has and the built-in library does not.
    areas: HashMap<String, Area>,
}

impl ToolMap {
    /// A map with only the built-in tool tables (no corpus loaded).
    pub fn builtin() -> Self {
        Self::default()
    }

    /// The built-in tables plus the corpus's own tool selectors.
    pub fn from_corpus(corpus: Option<&camerata_rules::RuleSet>) -> Self {
        let mut selectors: HashMap<String, String> = HashMap::new();
        let mut areas: HashMap<String, Area> = HashMap::new();
        if let Some(set) = corpus {
            for rule in set.iter() {
                if !camerata_rules::rule_names::library().has_rule(rule.id_str()) {
                    areas.extend(area_in_file(rule).map(|area| (rule.id_str().to_string(), area)));
                }
            }
            let mut native: Vec<(String, Vec<String>)> =
                crate::native_tool_selectors(set).into_iter().collect();
            native.sort();
            for (native_id, tools) in native {
                for tool in tools {
                    selectors.entry(tool).or_insert_with(|| native_id.clone());
                }
            }
        }
        Self { selectors, areas }
    }

    /// A map from a ready-made selector table (native rule id to the tool rule ids that enforce
    /// it), as the preview merge already holds one. `None` is the built-in tables alone.
    pub fn from_selectors(native_selectors: Option<&HashMap<String, Vec<String>>>) -> Self {
        let mut selectors: HashMap<String, String> = HashMap::new();
        if let Some(by_native) = native_selectors {
            let mut native: Vec<(&String, &Vec<String>)> = by_native.iter().collect();
            native.sort();
            for (native_id, tools) in native {
                for tool in tools {
                    selectors
                        .entry(tool.clone())
                        .or_insert_with(|| native_id.clone());
                }
            }
        }
        Self {
            selectors,
            areas: HashMap::new(),
        }
    }

    /// The area of a rule by its id: what the library says, or the engine for a rule of its own.
    /// `None` when no rule of either has the id.
    fn area(&self, rule_id: &str) -> Option<Area> {
        area_in_library(rule_id).or_else(|| self.areas.get(rule_id).copied())
    }

    /// The native rule `tool_rule_id` (an external tool's rule id) enforces, if the tables know
    /// one. Order: the explicit tool tables, then the corpus selectors, then the one native floor
    /// rule that shares the tool rule's security category.
    pub fn native_for(&self, tool_rule_id: &str) -> Option<String> {
        if let Some(native) = crate::external_tool_floor_category(tool_rule_id) {
            return Some(native.to_string());
        }
        let normalised = tool_rule_id.trim().to_ascii_lowercase();
        let normalised = normalised
            .strip_prefix("clippy::")
            .unwrap_or(&normalised)
            .to_string();
        if let Some(native) = self.selectors.get(&normalised) {
            return Some(native.clone());
        }
        let category = crate::finding_security_category(tool_rule_id)?;
        let mut same: Vec<&str> = FLOOR_RULE_IDS
            .iter()
            .copied()
            .filter(|id| crate::finding_security_category(id) == Some(category))
            .collect();
        same.dedup();
        match same.as_slice() {
            [only] => Some((*only).to_string()),
            _ => None,
        }
    }
}

/// Whether the row came from an external tool (a scan-time preview pass), as opposed to the
/// floor, the architectural checkers (which are native) or the model.
pub fn is_external_tool_row(f: &Finding) -> bool {
    f.preview_tool
        .as_deref()
        .is_some_and(|t| t != crate::onboard::ARCH_PREVIEW_TOOL)
}

/// The rule family of a row: the key two rows share when they are the same rule.
///
/// * A native id is its own family (the floor row and the model's row for the same rule share
///   it, R1B-5).
/// * An external tool id is the native rule the mapping assigns it (R1-2), else its own id.
/// * An `AI-` id the library has no rule for is never in a native family: its family is the id
///   itself, so only an identical `AI-` id shares it. The one exception is a row with a recorded rule fit (#616): its family
///   is the library rule it fits.
///
/// Typos the model made in a native id are canonicalised when its answer is parsed, long before
/// a row reaches here, so equal canonical ids are equal strings.
pub fn family_of(f: &Finding, tools: &ToolMap) -> String {
    if let Some(library) = crate::rule_fit::fitted_rule(f) {
        return library.to_string();
    }
    if crate::rule_fit::names_no_library_rule(&f.rule_id) {
        return format!("ai:{}", f.rule_id);
    }
    if is_external_tool_row(f) {
        if let Some(native) = tools.native_for(&f.rule_id) {
            return native;
        }
    }
    f.rule_id.clone()
}

/// The area a rule file says. A file in a folder that has no area still says whether the rule is
/// about security.
fn area_in_file(rule: &camerata_rules::Rule) -> Option<Area> {
    rule.area()
        .or_else(|| rule.security.then_some(Area::Security))
}

/// The area of a rule of the built-in library, or of one the engine has of its own.
fn area_in_library(rule_id: &str) -> Option<Area> {
    camerata_rules::rule_names::library()
        .area(rule_id)
        .or_else(|| {
            let own = ENGINE_RULES.iter().find(|(id, _)| *id == rule_id);
            own.map(|(_, area)| *area)
        })
}

/// The area of a name that no rule stands behind, from the problem category its words say.
fn area_of_unknown_name(name: &str) -> Option<Area> {
    crate::ai_audit::categorize_rule_id(name)
        .and_then(|category| Area::of_category(&category))
        .or_else(|| crate::finding_security_category(name).map(|_| Area::Security))
}

/// The area a rule file or the engine's own list says, with nothing guessed.
fn area_said(rule_id: &str, corpus: Option<&camerata_rules::RuleSet>) -> Option<Area> {
    area_in_library(rule_id).or_else(|| corpus?.get_by_id(rule_id).and_then(area_in_file))
}

/// Whether a rule has an area without looking at its findings. A client's own rule has none.
pub fn has_area_of_its_own(rule_id: &str, corpus: Option<&camerata_rules::RuleSet>) -> bool {
    area_said(rule_id, corpus).is_some()
}

/// The area of a rule by its id alone, for a rule with no row at hand. The words of the id are read
/// only when neither the library, `corpus` nor the engine has a rule with that id.
pub fn area_of_rule(rule_id: &str, corpus: Option<&camerata_rules::RuleSet>) -> Option<Area> {
    area_said(rule_id, corpus).or_else(|| area_of_unknown_name(rule_id))
}

/// The area of a row: its rule's, so a finding and its rule never stand in two areas of one package.
/// For a name that no rule stands behind it is the area it stands in on the screen, or, for a row
/// that has no place yet, the one it will get.
pub fn area_of_row(f: &Finding, corpus: Option<&camerata_rules::RuleSet>) -> Option<Area> {
    let rule_id = crate::rule_fit::grouping_rule_id(f);
    let of_rule = area_said(rule_id, corpus);
    if of_rule.is_some() {
        return of_rule;
    }
    if let Some(shown) = f.group_path.first().and_then(|id| areas::of_node_id(id)) {
        return shown;
    }
    f.category
        .as_deref()
        .and_then(Area::of_category)
        .or_else(|| area_of_unknown_name(rule_id))
}

/// The area that the rule node `rule` hangs under for one of its rows. `category` is the row's
/// problem category and `saved` the id of the area or category node the row was saved under. Both
/// speak only for a name that no rule stands behind: an earlier inspection keeps the area of a
/// project's own rule, and one saved before the one list keeps what its category says.
fn area_of_node(
    rule: &str,
    category: Option<&str>,
    saved: Option<&str>,
    tools: &ToolMap,
) -> Option<Area> {
    let name = rule.strip_prefix("rule:").unwrap_or(rule);
    if let Some(category) = name.strip_prefix(MODEL_NAMED) {
        return Area::of_category(category);
    }
    if let Some((_tool, check)) = name.split_once('/') {
        return area_of_unknown_name(check);
    }
    let saved_area = || {
        let saved = saved?;
        areas::of_node_id(saved)
            .flatten()
            .or_else(|| Area::of_category(saved.strip_prefix("cat:")?))
    };
    tools
        .area(name)
        .or_else(saved_area)
        .or_else(|| category.and_then(Area::of_category))
        .or_else(|| area_of_unknown_name(name))
}

/// What the name of a rule node of made-up names starts with, before the category.
const MODEL_NAMED: &str = "ai/";

/// Where a row sits above its sub-group: the node id of its area, the rule node id and the rule
/// node's display label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RulePlacement {
    pub area: String,
    pub rule: String,
    pub rule_label: String,
}

impl RulePlacement {
    /// The place of `f` under the rule node `rule`.
    pub(super) fn under(rule: String, rule_label: String, f: &Finding, tools: &ToolMap) -> Self {
        let saved = f.group_path.first().map(String::as_str);
        let area = area_of_node(&rule, f.category.as_deref(), saved, tools);
        Self {
            area: areas::node_id(area),
            rule,
            rule_label,
        }
    }
}

/// The closed taxonomy a calibration category must be in to name a node.
fn known_category(category: &str) -> Option<&str> {
    crate::ai_audit::is_known_category(category).then_some(category)
}

/// Place a row: which rule node, and which area that rule node hangs under.
pub fn place_row(f: &Finding, tools: &ToolMap) -> RulePlacement {
    let (rule, rule_label) = rule_node_of(f, tools);
    RulePlacement::under(rule, rule_label, f, tools)
}

/// Design 3.4: the id and the label of the rule node a row is in.
fn rule_node_of(f: &Finding, tools: &ToolMap) -> (String, String) {
    let native = |id: &str| (format!("rule:{id}"), id.to_string());
    if let Some(library) = crate::rule_fit::fitted_rule(f) {
        return native(library);
    }
    let rule_id = f.rule_id.as_str();
    if crate::rule_fit::names_no_library_rule(rule_id) {
        let category = f.category.as_deref().and_then(known_category);
        let category = category.unwrap_or(UNCATEGORISED);
        return (
            format!("rule:{MODEL_NAMED}{category}"),
            format!("Model-named: {category}"),
        );
    }
    if is_external_tool_row(f) {
        if let Some(known) = tools.native_for(rule_id) {
            return native(&known);
        }
        let tool = f.preview_tool.as_deref().unwrap_or_default();
        return (
            format!("rule:{tool}/{rule_id}"),
            format!("{rule_id} ({tool})"),
        );
    }
    native(rule_id)
}

/// The problem category of each row's rule, one of the closed taxonomy or a word for "none": the
/// kind of problem, which is not the area a person looks in. The Engine Check draws its sample by
/// it, so the cards a reviewer answered on an earlier inspection stay the cards of that inspection.
pub struct ProblemCategories(HashMap<String, String>);

impl ProblemCategories {
    /// One category for each rule node: what the words of the rule's id say, else what most of its
    /// rows say (the first by name on a tie).
    pub fn of(rows: &[Finding]) -> Self {
        let mut votes: HashMap<String, BTreeMap<String, usize>> = HashMap::new();
        for f in rows {
            let rule = Self::rule_node(f);
            let category = Self::said_by(&rule, f);
            *votes.entry(rule).or_default().entry(category).or_default() += 1;
        }
        let most = |said: BTreeMap<String, usize>| {
            let best = said
                .into_iter()
                .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)));
            best.map_or_else(|| UNCATEGORISED.to_string(), |(category, _)| category)
        };
        Self(votes.into_iter().map(|(r, v)| (r, most(v))).collect())
    }

    /// The category of `f`, which was one of the rows.
    pub fn of_row(&self, f: &Finding) -> &str {
        let category = self.0.get(&Self::rule_node(f));
        category.map_or(UNCATEGORISED, String::as_str)
    }

    fn rule_node(f: &Finding) -> String {
        match f.group_path.get(1).filter(|id| id.starts_with("rule:")) {
            Some(placed) => placed.clone(),
            None => rule_node_of(f, &ToolMap::builtin()).0,
        }
    }

    fn said_by(rule: &str, f: &Finding) -> String {
        let by_words = crate::ai_audit::categorize_rule_id;
        let name = rule.strip_prefix("rule:").unwrap_or(rule);
        if let Some(category) = name.strip_prefix(MODEL_NAMED) {
            return category.to_string();
        }
        if let Some((_tool, check)) = name.split_once('/') {
            return by_words(check).unwrap_or_else(|| OTHER_TOOLS.to_string());
        }
        by_words(name)
            .or_else(|| {
                let own = f.category.as_deref().and_then(known_category);
                own.map(str::to_string)
            })
            .unwrap_or_else(|| UNCATEGORISED.to_string())
    }
}

#[cfg(test)]
#[path = "area_tests.rs"]
mod area_tests;
