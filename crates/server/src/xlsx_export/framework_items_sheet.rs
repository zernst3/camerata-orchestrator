//! #490: the Framework items sheet, the package by framework item.
//!
//! One row per framework item a problem of All problems relates to, from the same places and in
//! the same order as that sheet ([`super::sheets::Layout`]), so its Row ids are All problems' Row
//! ids. The disclaimer and the limits note of #487 sit above the table. A package that shows no
//! framework reference has no item and no sheet.

use super::sheets::Layout;
use super::tables::{Cell, Col, Table};
use super::vocabulary as v;
use crate::framework_items::{self as items, FrameworkItem};
use crate::framework_refs::FrameworkReference;

/// The items of the package's All problems: each place with every reference of the rows at it.
pub(super) fn items_of_layout(lay: &Layout) -> Vec<FrameworkItem> {
    if !lay.framework_references {
        return Vec::new();
    }
    items::items_of_places(lay.problems.iter().map(|rep| {
        let members = lay
            .place_members
            .get(&rep.facts.site_id)
            .map_or(&[][..], Vec::as_slice);
        let place_refs: Vec<&FrameworkReference> = members
            .iter()
            .flat_map(|m| m.framework_references.iter().flatten())
            .collect();
        (rep.facts.site_id.as_str(), place_refs)
    }))
}

/// The two fixed sentences above the table.
pub(super) fn notes() -> Vec<String> {
    vec![
        camerata_rules::FRAMEWORK_REFERENCES_DISCLAIMER.to_string(),
        camerata_rules::FRAMEWORK_LIMITS_NOTE.to_string(),
    ]
}

/// The sheet. Called only with at least one item: a package with none has no sheet.
pub(super) fn framework_items_table(items: &[FrameworkItem]) -> Table {
    let mut table = Table::new(
        v::FRAMEWORK_ITEMS,
        vec![
            Col::plain(v::H_FRAMEWORK, 40.0),
            Col::plain(v::H_REFERENCE, 18.0),
            Col::plain(v::H_TITLE, 60.0),
            Col::plain(v::H_RELATION, 14.0),
            Col::plain(v::H_PROBLEMS, 10.0),
            Col::plain(v::H_ROW_IDS, 44.0),
        ],
    );
    table.notes_above = notes();
    table.rows = items
        .iter()
        .map(|item| {
            vec![
                Cell::Text(items::framework_name(&item.framework)),
                Cell::Text(item.reference.clone()),
                Cell::Wrap(item.title.clone()),
                Cell::Text(item.relation.clone()),
                Cell::Num(item.finding_ids.len() as f64),
                Cell::Wrap(items::ids_cell(item)),
            ]
        })
        .collect();
    table
}
