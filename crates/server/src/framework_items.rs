//! The package by framework item (#490): one entry per framework item at least one problem the
//! package lists relates to, with the problems that relate to it.
//!
//! One producer for every surface: the workbook's Framework items sheet, `json/inspection.json`'s
//! `framework_items` and the PDF's paragraph per framework are all made from [`items_of_places`],
//! and the release gate recomputes the same list from the package's own files with it.
//!
//! The problems are the places All problems lists, in its order (ruled-out rows are not on it),
//! and a place relates to an item when any row at the place carries a reference (#488) to it. An
//! item no problem relates to is never listed: there is no "none found" row, sentence or zero.

use serde::{Deserialize, Serialize};

use crate::framework_refs::{self as refs, FrameworkReference};

/// The key of the list in `json/inspection.json` (absent, not empty, when there is no item).
pub const FIELD: &str = "framework_items";

/// The relation that wins when rules relate to one item in different ways.
pub const EVIDENCE_FOR: &str = "evidence for";

/// One framework item and the problems that relate to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameworkItem {
    /// The framework's id in `FRAMEWORKS.toml`.
    pub framework: String,
    pub reference: String,
    /// The item's title, as the first mapping to it in package order writes it.
    pub title: String,
    /// "evidence for" if any problem's rule maps to the item that way, else "relates to".
    pub relation: String,
    /// The Row ids of the problems (All problems' rows) that relate to the item, in package
    /// order.
    pub finding_ids: Vec<String>,
}

/// The items of `places`: each place is its Row id and the references of every row at it, in the
/// order All problems lists them. Ordered by framework in the registry's order, then by reference
/// in natural order.
pub fn items_of_places<'a>(
    places: impl IntoIterator<Item = (&'a str, Vec<&'a FrameworkReference>)>,
) -> Vec<FrameworkItem> {
    let mut items: Vec<FrameworkItem> = Vec::new();
    for (row_id, place_refs) in places {
        for r in place_refs {
            let at = items
                .iter()
                .position(|i| i.framework == r.framework && i.reference == r.reference);
            let item = match at {
                Some(at) => &mut items[at],
                None => {
                    items.push(FrameworkItem {
                        framework: r.framework.clone(),
                        reference: r.reference.clone(),
                        title: r.title.clone(),
                        relation: r.relation.clone(),
                        finding_ids: Vec::new(),
                    });
                    items.last_mut().expect("just pushed")
                }
            };
            if r.relation == EVIDENCE_FOR {
                item.relation = EVIDENCE_FOR.to_string();
            }
            if item.finding_ids.last().map(String::as_str) != Some(row_id) {
                item.finding_ids.push(row_id.to_string());
            }
        }
    }
    sort(&mut items);
    items
}

/// Framework in the registry's order (an id it does not hold last, by id), then reference in
/// natural order.
fn sort(items: &mut [FrameworkItem]) {
    let registry = refs::registry().ok();
    items.sort_by(|a, b| {
        let position = |id: &str| {
            registry
                .and_then(|r| r.file_position(id))
                .unwrap_or(usize::MAX)
        };
        position(&a.framework)
            .cmp(&position(&b.framework))
            .then_with(|| a.framework.cmp(&b.framework))
            .then_with(|| camerata_rules::compare_references(&a.reference, &b.reference))
    });
}

/// The framework's display name from the registry, or its id when the registry does not hold it
/// (the gate refuses such a package before it is made, #488).
pub fn framework_name(framework: &str) -> String {
    refs::registry()
        .ok()
        .and_then(|r| r.get(framework))
        .map_or_else(|| framework.to_string(), |e| e.name.clone())
}

/// The PDF's paragraph: one sentence per framework with at least one item, in the items' order.
/// "Findings in this inspection relate to 4 items of the EU AI Act."; "1 item" for one.
pub fn pdf_sentences(items: &[FrameworkItem]) -> Vec<String> {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for item in items {
        match counts.iter_mut().find(|(f, _)| *f == item.framework) {
            Some((_, n)) => *n += 1,
            None => counts.push((item.framework.as_str(), 1)),
        }
    }
    counts
        .into_iter()
        .map(|(framework, n)| pdf_sentence(n, &framework_name(framework)))
        .collect()
}

/// One sentence of the PDF's paragraph.
pub fn pdf_sentence(count: usize, framework_name: &str) -> String {
    let items = if count == 1 { "item" } else { "items" };
    format!("Findings in this inspection relate to {count} {items} of the {framework_name}.")
}

/// The Row ids of an item as the sheet's cell prints them.
pub fn ids_cell(item: &FrameworkItem) -> String {
    crate::xlsx_export::listed_cell(&item.finding_ids, ", ", "rows")
}

#[cfg(test)]
#[path = "framework_items_tests.rs"]
mod tests;
