//! The AI inventory sheet (#465): one row per model call site, from the one assembled section
//! ([`crate::ai_inventory::section`]) and in the words of the PDF's AI inventory section
//! ([`crate::ai_inventory::client_text`]), so a cell reads the same on both.
//!
//! Every text cell goes through the CSV writer's formula guard ([`crate::csv_cell::neutralize`]):
//! a path or a name from the client's code that opens like a formula (`=cmd`) reads with an
//! apostrophe in front, exactly as the `ai-inventory` CSV prints it.

use camerata_api_types::ai_inventory::AiSection;

use super::tables::{Cell, Col, Table};
use super::vocabulary as v;
use crate::ai_inventory::client_text as t;

/// The sheet's own headers; the shared ones are [`t`]'s.
const H_LIBRARY: &str = "Library";
const H_MODEL_ID_STATUS: &str = "Model id status";
const H_PROMPT_KIND: &str = "Prompt kind";
const H_PROMPT_LOCATION: &str = "Prompt location";
const H_INCLUDES_INPUT: &str = "Includes input";
const H_DATA_HINTS: &str = "Data hints";
const H_ENTRY_ID: &str = "Entry id";

/// A text cell held to the formula guard.
fn cell(text: impl AsRef<str>) -> Cell {
    Cell::wrap(crate::csv_cell::neutralize(text.as_ref()).into_owned())
}

/// The AI inventory sheet of `section` (the client form). A section of several repos adds a Repo
/// column first.
pub(super) fn ai_inventory_table(section: &AiSection) -> Table {
    let several = section.repos.len() > 1;
    let mut cols = Vec::new();
    if several {
        cols.push(Col::plain(v::H_REPO, 24.0));
    }
    cols.extend([
        Col::plain(v::H_FILE, 40.0),
        Col::plain(v::H_LINE, 8.0),
        Col::plain(t::H_PROVIDER, 14.0),
        Col::plain(H_LIBRARY, 22.0),
        Col::plain(t::H_MODEL_ID, 30.0),
        Col::plain(H_MODEL_ID_STATUS, 26.0),
        Col::plain(H_PROMPT_KIND, 26.0),
        Col::plain(H_PROMPT_LOCATION, 24.0),
        Col::plain(H_INCLUDES_INPUT, 14.0),
        Col::plain(t::H_TOOLS, 22.0),
        Col::plain(t::H_VECTOR_STORES, 22.0),
        Col::plain(t::H_DATA_INPUTS, 34.0),
        Col::plain(H_DATA_HINTS, 28.0),
        Col::plain(t::NOT_DETERMINED_LABEL, 48.0),
        Col::technical(H_ENTRY_ID, 36.0),
    ]);
    let mut table = Table::new(v::AI_INVENTORY, cols);
    let mut note = t::LIMITS_NOTE.to_string();
    if !section.incomplete.is_empty() {
        note.push_str(&format!("\n\n{}", t::INCOMPLETE_INTRO));
        for sentence in &section.incomplete {
            note.push_str(&format!("\n{sentence}"));
        }
    }
    table.header_note = Some(note);
    for site in &section.call_sites {
        let mut row = Vec::new();
        if several {
            row.push(cell(&site.repo));
        }
        row.extend([
            cell(&site.file),
            Cell::Num(f64::from(site.line)),
            cell(t::provider_cell(site)),
            cell(&site.library),
            cell(t::model_cell(site)),
            cell(t::model_status_cell(site)),
            cell(t::prompt_kind_cell(site)),
            cell(t::prompt_location_cell(site)),
            cell(t::includes_input_cell(site)),
            cell(t::tools_cell(site)),
            cell(t::stores_cell(site)),
            cell(t::data_inputs_cell(site)),
            cell(t::data_hints_cell(site)),
            cell(t::not_determined_cell(site)),
            Cell::text(crate::csv_cell::neutralize(&site.entry_id).into_owned()),
        ]);
        table.rows.push(row);
    }
    table.empty_note = Some(t::NO_CALL.to_string());
    table
}
