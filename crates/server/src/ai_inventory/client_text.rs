//! The words the client reads about the AI inventory (#464, #465): the PDF's AI inventory section
//! and the workbook's AI inventory sheet are both written from [`view`] and the cell functions
//! here, over the one assembled section ([`super::section`]), so a cell reads the same on both.
//!
//! Every sentence states a fact about the code. None judges a call: the findings do that. A value
//! the code does not settle reads "not determined", and its reason is on the same row
//! ([`not_determined_cell`]), so no entry is ever shown without why.

use std::collections::BTreeSet;

use camerata_api_types::ai_inventory::{
    AiCallSite, AiSection, MODEL_ENV_DEFAULT, MODEL_FROM_CONSTANT, MODEL_LITERAL, NOT_DETERMINED,
};
use serde::Serialize;

use crate::report_export::counts_prose::join_and;
use crate::xlsx_export::vocabulary as v;

/// The section's opening line: what the rows are, and that they judge nothing.
pub const INTRO: &str = "Every place the code calls a model, one row each, with the model and \
                         the provider as the code states them. These rows state facts about the \
                         code and judge none of them.";

/// What a section with no row says (#463 README, the PO flow of #464).
pub const NO_CALL: &str = "No call to a model was found.";

/// The three limits of the inventory, said wherever the inventory is (#464): a plain HTTP request
/// to a host the provider table does not list (#723 reads the listed ones), a
/// value set only when the app runs and code the inspection did not read. The kinds of code the
/// map does not follow are the coverage statement's own list (#725), so the note points there.
pub const LIMITS_NOTE: &str = "What this inventory cannot show: a plain HTTP request to a \
                               model host the inspection does not recognize (a proxy, for \
                               example), a value set only when the app runs (a model id read from settings \
                               or chosen by a user) and code in files the inspection did not \
                               read (other repositories and files left out of the inspection). \
                               The AI coverage statement names each kind of code and call this \
                               inventory does not follow (the script blocks of .vue files and \
                               notebook cells, for example).";

/// The line above the reasons the AI passes did not finish.
pub const INCOMPLETE_INTRO: &str = "The inspection could not read all of the AI layer, so this \
                                    table may not hold every call:";

/// The label the PDF prints before a row's reasons; the sheet's column of the same reasons.
pub const NOT_DETERMINED_LABEL: &str = "Not determined";

/// The PDF table's columns, in order.
pub const PDF_COLUMNS: [&str; 6] = [
    H_MODEL_ID,
    H_PROVIDER,
    v::H_WHERE,
    H_TOOLS,
    H_VECTOR_STORES,
    H_DATA_INPUTS,
];

/// The headers both surfaces share (the sheet adds the rest in [`crate::xlsx_export`]).
pub const H_MODEL_ID: &str = "Model id";
/// See [`H_MODEL_ID`].
pub const H_PROVIDER: &str = "Provider";
/// See [`H_MODEL_ID`].
pub const H_TOOLS: &str = "Tools";
/// See [`H_MODEL_ID`].
pub const H_VECTOR_STORES: &str = "Vector stores";
/// See [`H_MODEL_ID`].
pub const H_DATA_INPUTS: &str = "Data inputs";
/// See [`H_MODEL_ID`].
pub const H_PROMPTS: &str = "Prompts";

/// The PDF's AI inventory section, every word worked out here. `None` in the report data for a
/// run with no AI section, so the PDF has no such heading.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct AiInventoryView {
    /// The section's title, the same name as the workbook sheet ([`v::AI_INVENTORY`]).
    pub title: String,
    /// The one line the executive summary prints about the section.
    pub front_line: String,
    pub intro: String,
    /// The counts: call sites, models, providers, tools and vector stores. Empty with no row.
    pub summary_line: String,
    /// How many call sites have each value not determined. Empty with no row.
    pub not_determined_line: String,
    /// [`NO_CALL`] when the section has no row, otherwise empty.
    pub empty_line: String,
    /// [`INCOMPLETE_INTRO`] when the AI passes did not finish, otherwise empty.
    pub incomplete_intro: String,
    /// Why they did not finish, one sentence each.
    pub incomplete: Vec<String>,
    /// The table's headers ([`PDF_COLUMNS`]).
    pub columns: Vec<String>,
    pub rows: Vec<AiInventoryRow>,
    pub not_determined_label: String,
    pub limits_note: String,
    /// Where the same rows are, with every column.
    pub sheet_line: String,
}

/// One call site as the PDF's table prints it. Each cell is the cell function's text, the same
/// the workbook sheet prints.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct AiInventoryRow {
    pub model: String,
    pub provider: String,
    pub place: String,
    pub tools: String,
    pub stores: String,
    pub data: String,
    /// [`not_determined_cell`]: empty when every value of the row is determined.
    pub not_determined: String,
}

/// The PDF's AI inventory section for `section`.
pub fn view(section: &AiSection) -> AiInventoryView {
    let calls = section.call_sites.len();
    let incomplete = !section.incomplete.is_empty();
    let mut front_line = if calls == 0 {
        format!(
            "The {} section says no call to a model was found.",
            v::AI_INVENTORY
        )
    } else {
        format!(
            "The {} section lists {}.",
            v::AI_INVENTORY,
            call_sites(calls)
        )
    };
    if incomplete {
        front_line.push_str(" The inspection could not read all of the AI layer.");
    }
    AiInventoryView {
        title: v::AI_INVENTORY.to_string(),
        front_line,
        intro: INTRO.to_string(),
        summary_line: summary_line(section),
        not_determined_line: not_determined_line(section),
        empty_line: if calls == 0 {
            NO_CALL.to_string()
        } else {
            String::new()
        },
        incomplete_intro: if incomplete {
            INCOMPLETE_INTRO.to_string()
        } else {
            String::new()
        },
        incomplete: section.incomplete.clone(),
        columns: PDF_COLUMNS.iter().map(ToString::to_string).collect(),
        rows: section
            .call_sites
            .iter()
            .map(|site| AiInventoryRow {
                model: model_cell(site),
                provider: provider_cell(site),
                place: place_cell(site, section),
                tools: tools_cell(site),
                stores: stores_cell(site),
                data: data_kinds_cell(site),
                not_determined: not_determined_cell(site),
            })
            .collect(),
        not_determined_label: NOT_DETERMINED_LABEL.to_string(),
        limits_note: LIMITS_NOTE.to_string(),
        sheet_line: format!(
            "The {} sheet of the workbook has the same rows, with every column.",
            v::AI_INVENTORY
        ),
    }
}

fn counted(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn call_sites(n: usize) -> String {
    counted(n, "call site", "call sites")
}

/// "4 call sites, 3 models, 2 providers, 0 tools and 0 vector stores.", every figure a count of
/// distinct values the code settles. Empty for a section with no row.
fn summary_line(section: &AiSection) -> String {
    let sites = &section.call_sites;
    if sites.is_empty() {
        return String::new();
    }
    let models: BTreeSet<&str> = sites
        .iter()
        .filter(|c| c.model != NOT_DETERMINED)
        .map(|c| c.model.as_str())
        .collect();
    let providers: BTreeSet<&str> = sites
        .iter()
        .filter(|c| c.provider != NOT_DETERMINED)
        .map(|c| c.provider.as_str())
        .collect();
    let tools: BTreeSet<&str> = sites
        .iter()
        .flat_map(|c| c.tools.iter().map(|t| t.name.as_str()))
        .collect();
    let stores: BTreeSet<&str> = sites
        .iter()
        .flat_map(|c| c.stores.iter().map(String::as_str))
        .collect();
    format!(
        "{}.",
        join_and(&[
            call_sites(sites.len()),
            counted(models.len(), "model", "models"),
            counted(providers.len(), "provider", "providers"),
            counted(tools.len(), "tool", "tools"),
            counted(stores.len(), "vector store", "vector stores"),
        ])
    )
}

/// How many call sites have each value not determined. The model figure is the section's own
/// (`model_not_determined`, the review lane's figure). Empty for a section with no row.
fn not_determined_line(section: &AiSection) -> String {
    let sites = &section.call_sites;
    if sites.is_empty() {
        return String::new();
    }
    let count = |f: &dyn Fn(&AiCallSite) -> bool| sites.iter().filter(|c| f(c)).count();
    let figures = [
        ("the model id", section.model_not_determined),
        ("the provider", count(&|c| c.provider == NOT_DETERMINED)),
        ("the prompts", count(&|c| !prompt_reasons(c).is_empty())),
        ("the data inputs", count(&|c| !c.inputs_note.is_empty())),
        ("the tools", count(&|c| !c.tools_note.is_empty())),
        ("the vector stores", count(&|c| !c.stores_note.is_empty())),
    ];
    let parts: Vec<String> = figures
        .iter()
        .filter(|(_, n)| *n > 0)
        .enumerate()
        .map(|(i, (what, n))| {
            if i == 0 {
                format!("{what} at {n} of {}", call_sites(sites.len()))
            } else {
                format!("{what} at {n}")
            }
        })
        .collect();
    if parts.is_empty() {
        return "No value in this table is marked not determined.".to_string();
    }
    format!(
        "Marked not determined: {}. Each row gives the reason under it.",
        join_and(&parts)
    )
}

/// Where a call is: `src/a.ts, line 12`, with the repo in front when the section has several.
pub fn place_cell(site: &AiCallSite, section: &AiSection) -> String {
    let repo = if section.repos.len() > 1 {
        site.repo.as_str()
    } else {
        ""
    };
    v::place_text(repo, &site.file, site.line as usize)
}

/// The model id as the code states it; an environment default names its variable; "not
/// determined" when the code does not settle it (the reason is in [`not_determined_cell`]).
pub fn model_cell(site: &AiCallSite) -> String {
    match site.model_status.as_str() {
        MODEL_LITERAL | MODEL_FROM_CONSTANT => site.model.clone(),
        MODEL_ENV_DEFAULT => format!("{} (default of {})", site.model, site.model_note),
        _ => NOT_DETERMINED.to_string(),
    }
}

/// How the code states the model id, with the constant's or the variable's name.
pub fn model_status_cell(site: &AiCallSite) -> String {
    match site.model_status.as_str() {
        MODEL_LITERAL => MODEL_LITERAL.to_string(),
        MODEL_FROM_CONSTANT | MODEL_ENV_DEFAULT if !site.model_note.is_empty() => {
            format!("{} ({})", site.model_status, site.model_note)
        }
        MODEL_FROM_CONSTANT | MODEL_ENV_DEFAULT => site.model_status.clone(),
        _ => NOT_DETERMINED.to_string(),
    }
}

/// The provider, or "not determined".
pub fn provider_cell(site: &AiCallSite) -> String {
    site.provider.clone()
}

/// The tools the model can call, by name.
pub fn tools_cell(site: &AiCallSite) -> String {
    let names: Vec<String> = site.tools.iter().map(|t| t.name.clone()).collect();
    list_cell(&names, &site.tools_note)
}

/// The vector stores the call reads.
pub fn stores_cell(site: &AiCallSite) -> String {
    list_cell(&site.stores, &site.stores_note)
}

/// The kinds of data that reach the call (`request field, database read`), then each hint the
/// names give (`name suggests personal data`). The PDF's Data inputs column.
pub fn data_kinds_cell(site: &AiCallSite) -> String {
    let mut kinds: Vec<String> = Vec::new();
    for input in &site.inputs {
        if !kinds.contains(&input.source) {
            kinds.push(input.source.clone());
        }
    }
    let mut text = list_cell(&kinds, &site.inputs_note);
    let mut hints: Vec<&str> = Vec::new();
    for input in &site.inputs {
        if !input.hint.is_empty() && !hints.contains(&input.hint.as_str()) {
            hints.push(&input.hint);
        }
    }
    if !hints.is_empty() {
        text.push_str(&format!("; {}", hints.join("; ")));
    }
    text
}

/// Each data input: `request field email at src/a.ts:12`. The sheet's Data inputs column.
pub fn data_inputs_cell(site: &AiCallSite) -> String {
    let items: Vec<String> = site
        .inputs
        .iter()
        .map(|i| format!("{} {} at {}", i.source, i.name, i.location))
        .collect();
    list_cell(&items, &site.inputs_note)
}

/// Each input whose name hints at its data: `email: name suggests personal data`.
pub fn data_hints_cell(site: &AiCallSite) -> String {
    let items: Vec<String> = site
        .inputs
        .iter()
        .filter(|i| !i.hint.is_empty())
        .map(|i| format!("{}: {}", i.name, i.hint))
        .collect();
    list_cell(&items, &site.inputs_note)
}

/// Each prompt's kind: `instruction: inline literal`, with `not traced` after it when a part of
/// the text is assembled in another function. Why a kind is not determined is in
/// [`not_determined_cell`].
pub fn prompt_kind_cell(site: &AiCallSite) -> String {
    let items: Vec<String> = site
        .prompts
        .iter()
        .map(|p| match p.note.as_str() {
            note if note.is_empty() || p.kind == NOT_DETERMINED => {
                format!("{}: {}", p.role, p.kind)
            }
            note => format!("{}: {} ({note})", p.role, p.kind),
        })
        .collect();
    list_cell(&items, &site.prompts_note)
}

/// Why the prompts of a call are not determined, each reason once: the list is not the whole
/// answer, or the code does not settle the kind of one of them. Empty when all are determined.
fn prompt_reasons(site: &AiCallSite) -> Vec<&str> {
    let mut reasons: Vec<&str> = Vec::new();
    let of_kinds = site
        .prompts
        .iter()
        .filter(|p| p.kind == NOT_DETERMINED)
        .map(|p| p.note.as_str());
    for reason in std::iter::once(site.prompts_note.as_str()).chain(of_kinds) {
        if !reason.trim().is_empty() && !reasons.contains(&reason) {
            reasons.push(reason);
        }
    }
    reasons
}

/// Each prompt's lines: `src/a.ts:4-9`.
pub fn prompt_location_cell(site: &AiCallSite) -> String {
    let items: Vec<String> = site.prompts.iter().map(|p| p.location.clone()).collect();
    list_cell(&items, &site.prompts_note)
}

/// Whether each prompt includes input: `yes`, `no` or `not determined`, in prompt order.
pub fn includes_input_cell(site: &AiCallSite) -> String {
    let items: Vec<String> = site
        .prompts
        .iter()
        .map(|p| p.includes_input.clone())
        .collect();
    list_cell(&items, &site.prompts_note)
}

/// Why each value of the row the code does not settle is not determined, each reason once with
/// the values it holds for: `Prompts, data inputs, tools and vector stores: not extracted by this
/// inspection.` Empty when every value is determined.
pub fn not_determined_cell(site: &AiCallSite) -> String {
    let model_note = if site.model_status == NOT_DETERMINED {
        site.model_note.as_str()
    } else {
        ""
    };
    let mut fields = vec![
        (H_PROVIDER, site.provider_note.as_str()),
        (H_MODEL_ID, model_note),
    ];
    fields.extend(prompt_reasons(site).into_iter().map(|r| (H_PROMPTS, r)));
    fields.extend([
        (H_DATA_INPUTS, site.inputs_note.as_str()),
        (H_TOOLS, site.tools_note.as_str()),
        (H_VECTOR_STORES, site.stores_note.as_str()),
    ]);
    // Each reason once, in the order its first value comes, with every value it holds for.
    let mut groups: Vec<(&str, Vec<String>)> = Vec::new();
    for (label, reason) in fields {
        let reason = reason.trim().trim_end_matches('.');
        if reason.is_empty() {
            continue;
        }
        match groups.iter_mut().find(|(r, _)| *r == reason) {
            Some((_, labels)) => labels.push(label.to_lowercase()),
            None => groups.push((reason, vec![label.to_string()])),
        }
    }
    groups
        .iter()
        .map(|(reason, labels)| format!("{}: {reason}.", join_and(labels)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A list's cell: its items, "none" when the list is whole and empty, "not determined" when the
/// code does not settle it, and "and more not determined" after the items found when only part of
/// it is settled. The reason is in [`not_determined_cell`].
pub fn list_cell(items: &[String], note: &str) -> String {
    match (items.is_empty(), note.trim().is_empty()) {
        (true, true) => "none".to_string(),
        (true, false) => NOT_DETERMINED.to_string(),
        (false, true) => items.join(", "),
        (false, false) => format!("{} and more {NOT_DETERMINED}", items.join(", ")),
    }
}

#[cfg(test)]
#[path = "client_text_tests.rs"]
pub(crate) mod tests;
