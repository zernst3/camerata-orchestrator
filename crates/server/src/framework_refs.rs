//! Framework references on each finding (#488, epic #386).
//!
//! A finding carries the `[[frameworks]]` mappings of the rule it counts under (the library rule a
//! rule fit moved it to, else its own rule), read from the rule snapshot the inspection ran with
//! (the `corpus` every export builder is handed), never from the current corpus. A finding the
//! finder named itself has no rule in the snapshot and so no reference.
//!
//! One switch for the whole package: when at least one finding it lists has a reference, every
//! finding row of `json/inspection.json` and of the finding datasets carries a
//! `framework_references` array (empty for an unmapped finding), the CSV carries the column, the
//! workbook's All problems and Fix plan sheets carry a Framework references column, and the
//! disclaimer of #487 sits above All problems and in `framework_references_note`. A package with no
//! reference carries none of it, so an inspection whose snapshot predates mappings exports exactly
//! as before and nothing says "none".
//!
//! Before any of it is rendered, [`require_valid_mappings`] runs the registry gate over the rules
//! the package renders and refuses the package when a mapping fails it (the rule the
//! `[[frameworks]]` documentation sets for any renderer).

use std::sync::LazyLock;

use camerata_api_types::review_view::{
    FrameworkReferenceView, FrameworkReferencesView, SnapshotFrameworkReferences,
};
use camerata_rules::{compare_references, FrameworkRegistry, RuleSet};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The finding field, the CSV column and the key the gate reads.
pub const FIELD: &str = "framework_references";

/// The top level `json/inspection.json` field that holds the disclaimer.
pub const NOTE_FIELD: &str = "framework_references_note";

/// What joins the labels of one finding in its CSV cell.
pub const CSV_SEPARATOR: &str = "; ";

/// What joins the labels of one finding in its workbook cell: one per line.
pub const CELL_SEPARATOR: &str = "\n";

/// One framework item a finding relates to, as every surface writes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameworkReference {
    /// The registry id, e.g. `eu-ai-act`.
    pub framework: String,
    /// The registry's display name, e.g. `EU AI Act`.
    pub framework_name: String,
    /// The item as the framework publishes it, e.g. `Article 50`.
    pub reference: String,
    /// The item's published title.
    pub title: String,
    /// The page of the item's published text.
    pub url: String,
    /// `evidence for` or `relates to`.
    pub relation: String,
    /// The fixed text form, [`label`]: what the CSV and the workbook print.
    pub label: String,
}

/// The fixed text form of one reference: `<framework name>, <reference> (<relation>)`, for
/// example `EU AI Act, Article 50 (relates to)`.
pub fn label(framework_name: &str, reference: &str, relation: &str) -> String {
    format!("{framework_name}, {reference} ({relation})")
}

/// The registry as it ships, read once.
static REGISTRY: LazyLock<Result<FrameworkRegistry, String>> =
    LazyLock::new(|| FrameworkRegistry::bundled().map_err(|e| e.to_string()));

/// The bundled framework registry, or why it does not read.
pub fn registry() -> Result<&'static FrameworkRegistry, String> {
    REGISTRY.as_ref().map_err(Clone::clone)
}

/// Sort `refs` the way every surface lists them: by framework in the registry file's order, then
/// by reference in natural order (Article 9 before Article 10), then by relation. A framework the
/// registry does not list (which [`require_valid_mappings`] refuses before rendering) sorts last.
pub fn sort(refs: &mut [FrameworkReference], registry: &FrameworkRegistry) {
    refs.sort_by(|a, b| {
        let at =
            |r: &FrameworkReference| registry.file_position(&r.framework).unwrap_or(usize::MAX);
        at(a)
            .cmp(&at(b))
            .then_with(|| a.framework.cmp(&b.framework))
            .then_with(|| compare_references(&a.reference, &b.reference))
            .then_with(|| a.relation.cmp(&b.relation))
    });
}

/// The references of a finding counted under `rule_id`, read from `corpus` (the inspection's rule
/// snapshot), in [`sort`] order. Empty for a rule the snapshot does not hold (a finder-named
/// finding) or that maps to nothing, and with no snapshot at all.
pub fn references_of(rule_id: &str, corpus: Option<&RuleSet>) -> Vec<FrameworkReference> {
    let Some(rule) = corpus.and_then(|c| c.get_by_id(rule_id)) else {
        return Vec::new();
    };
    if rule.frameworks.is_empty() {
        return Vec::new();
    }
    // An unreadable registry is refused by `require_valid_mappings` before any surface is built.
    let Ok(registry) = registry() else {
        return Vec::new();
    };
    let mut refs: Vec<FrameworkReference> = rule
        .frameworks
        .iter()
        .map(|m| {
            let framework_name = registry
                .get(&m.framework)
                .map_or_else(|| m.framework.clone(), |e| e.name.clone());
            FrameworkReference {
                label: label(&framework_name, &m.reference, &m.relation),
                framework: m.framework.clone(),
                framework_name,
                reference: m.reference.clone(),
                title: m.title.clone(),
                url: m.url.clone(),
                relation: m.relation.clone(),
            }
        })
        .collect();
    sort(&mut refs, registry);
    refs
}

/// The references of the finding `f`: those of the rule it counts under (the library rule a rule
/// fit moved it to, else its own), read from `corpus`, the inspection's rule snapshot. The one
/// derivation the export and the app's finding detail share (#762), so the app shows exactly what
/// the package prints.
pub fn references_of_finding(
    f: &crate::onboard::Finding,
    corpus: Option<&RuleSet>,
) -> Vec<FrameworkReference> {
    references_of(crate::rule_fit::grouping_rule_id(f), corpus)
}

/// The wire form of one reference.
fn wire(r: &FrameworkReference) -> FrameworkReferenceView {
    FrameworkReferenceView {
        framework: r.framework.clone(),
        framework_name: r.framework_name.clone(),
        reference: r.reference.clone(),
        title: r.title.clone(),
        url: r.url.clone(),
        relation: r.relation.clone(),
        label: r.label.clone(),
    }
}

/// What the app's finding detail shows for `refs` (#762): the references and the fixed disclaimer,
/// or `None` when there is none, so an unmapped finding shows no block.
pub fn view_of(refs: &[FrameworkReference]) -> Option<FrameworkReferencesView> {
    if refs.is_empty() {
        return None;
    }
    Some(FrameworkReferencesView {
        references: refs.iter().map(wire).collect(),
        note: camerata_rules::FRAMEWORK_REFERENCES_DISCLAIMER.to_string(),
    })
}

/// The references the rule snapshot `corpus` holds for the inspection `run_id` whose rows are
/// `findings` (#762): every mapped rule by id, and every row of a mapped rule by site key with the
/// rule it counts under. Read by the screens that show the scan's own rows.
pub fn snapshot_view<'a>(
    run_id: &str,
    findings: impl IntoIterator<Item = &'a crate::onboard::Finding>,
    corpus: Option<&RuleSet>,
) -> SnapshotFrameworkReferences {
    let mut view = SnapshotFrameworkReferences {
        run_id: run_id.to_string(),
        note: camerata_rules::FRAMEWORK_REFERENCES_DISCLAIMER.to_string(),
        ..SnapshotFrameworkReferences::default()
    };
    let Some(corpus) = corpus else {
        return view;
    };
    for rule in corpus.iter().filter(|r| !r.frameworks.is_empty()) {
        let refs = references_of(&rule.id.0, Some(corpus));
        if !refs.is_empty() {
            view.rules
                .insert(rule.id.0.clone(), refs.iter().map(wire).collect());
        }
    }
    for f in findings {
        let counted = crate::rule_fit::grouping_rule_id(f);
        if view.rules.contains_key(counted) {
            view.sites.insert(f.site_key.clone(), counted.to_string());
        }
    }
    view
}

/// What is wrong with a line the app shows beside framework references (#762), in the words the
/// release gate would use: each hit of the wording contract (#487) and each character the client
/// text style refuses ([`crate::client_text::BANNED`]). Empty when the line passes.
pub fn app_text_problems(text: &str) -> Vec<String> {
    let mut problems: Vec<String> = text
        .chars()
        .filter_map(crate::client_text::banned_name)
        .map(|name| format!("{text:?} holds an {name}"))
        .collect();
    match registry() {
        Ok(registry) => problems.extend(
            camerata_rules::framework_claim_hits(text, registry)
                .iter()
                .map(|hit| format!("{text:?} holds {}", hit.describe())),
        ),
        Err(e) => problems.push(format!(
            "{text:?} could not be checked: the framework registry does not read ({e})"
        )),
    }
    problems
}

/// The labels of `refs`, in their order.
pub fn labels(refs: &[FrameworkReference]) -> Vec<String> {
    refs.iter().map(|r| r.label.clone()).collect()
}

/// Refuse a package whose rules carry a `[[frameworks]]` mapping the registry gate does not
/// accept (an unknown or retired framework, a reference that is not one of its forms, a url off
/// its publisher's hosts, a missing title, an unknown relation, a confirmation dated after
/// `today`). A snapshot with no mapping renders no reference and passes without reading the
/// registry.
pub fn require_valid_mappings(
    corpus: Option<&RuleSet>,
    today: (i64, u32, u32),
) -> anyhow::Result<()> {
    let Some(corpus) = corpus else {
        return Ok(());
    };
    if corpus.iter().all(|rule| rule.frameworks.is_empty()) {
        return Ok(());
    }
    let registry = registry().map_err(|e| {
        anyhow::anyhow!(
            "no package: the rules carry framework references and the framework registry does \
             not read ({e})"
        )
    })?;
    let problems = camerata_rules::rules_with_invalid_framework_refs(corpus, registry, today);
    if problems.is_empty() {
        return Ok(());
    }
    anyhow::bail!(
        "no package: {} framework reference(s) in the inspection's rules fail the framework \
         registry, so none is shown to a client: {}",
        problems.len(),
        problems.join("; ")
    )
}

/// The CSV cell of a `framework_references` value: the labels joined with [`CSV_SEPARATOR`].
/// `None` when the value is not a list of references, so the caller falls back to the generic
/// rule (compact JSON) and a malformed value shows up as a parity problem rather than vanishing.
pub fn csv_cell(value: &Value) -> Option<String> {
    let items = value.as_array()?;
    let labels = items
        .iter()
        .map(|item| item.get("label").and_then(Value::as_str))
        .collect::<Option<Vec<&str>>>()?;
    Some(labels.join(CSV_SEPARATOR))
}

/// The README paragraph of a package that shows framework references: where they are, then the
/// disclaimer. With `items` (#490: a problem relates to a framework item) it also names the
/// Framework items sheet and list, and ends with the limits note. Wrapped like the README's other
/// paragraphs.
pub fn readme_paragraph(items: bool) -> String {
    use crate::xlsx_export::vocabulary as v;
    use camerata_api_types::package_paths::INSPECTION_JSON;
    let mut text = format!(
        "When the rule of a problem relates to a published framework item (an article of the EU \
         AI Act or a subcategory of the NIST AI RMF, for example), the problem names the item: a \
         {FIELD} list on each row of {INSPECTION_JSON} and of the all-findings files, a {FIELD} \
         column in the all-findings CSV and a {refs} column on the {problems} and {plan} sheets.",
        refs = v::H_FRAMEWORK_REFERENCES,
        problems = v::ALL_PROBLEMS,
        plan = v::FIX_PLAN,
    );
    // #490: the package by framework item, when a problem relates to one.
    if items {
        text.push_str(&format!(
            " The {sheet} sheet and the {list} list of {INSPECTION_JSON} turn this around: one \
             entry for each framework item a problem relates to, with the number of problems and \
             their Row ids. An item no problem relates to is not listed.",
            sheet = v::FRAMEWORK_ITEMS,
            list = crate::framework_items::FIELD,
        ));
    }
    text.push(' ');
    text.push_str(camerata_rules::FRAMEWORK_REFERENCES_DISCLAIMER);
    if items {
        text.push(' ');
        text.push_str(camerata_rules::FRAMEWORK_LIMITS_NOTE);
    }
    let mut out = format!("{}\n", v::H_FRAMEWORK_REFERENCES);
    let mut line = String::new();
    for word in text.split(' ') {
        if !line.is_empty() && line.len() + 1 + word.len() > 88 {
            out.push_str(&format!("  {line}\n"));
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        out.push_str(&format!("  {line}\n"));
    }
    out.push('\n');
    out
}

#[cfg(test)]
#[path = "framework_refs_tests.rs"]
mod tests;
