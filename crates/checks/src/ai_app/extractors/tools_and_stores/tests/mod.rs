//! Tests for the tools and stores extractor (#460). Every test goes through the production entry
//! point, [`model_call_inventory`], with the domain armed, as the scan and the report read it.

mod kinds;
mod links;
mod pgvector;
mod registry;
mod sample;
mod secrets;
mod stores_ecma;
mod stores_py;
mod table;
mod tools_ecma;
mod tools_py;

pub(super) use super::super::tools_and_stores::TOOLS_SET_AT_RUNTIME;
use crate::ai_app::inventory::{
    CallSite, Completeness, Fact, StoreAccess, ToolKind, ToolRef, VectorStore,
};
use crate::arch_checker::RepoView;
use crate::model_calls::{model_call_inventory, AiAppDomain, ModelCallInventory};

/// The inventory of `files` with the domain armed.
pub(super) fn inventory(files: &[(&str, &str)]) -> ModelCallInventory {
    let owned: Vec<(String, String)> = files
        .iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect();
    let repo = RepoView {
        spec: "acme/acme-shop",
        files: &owned,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    model_call_inventory(&repo, AiAppDomain::Armed).expect("armed gives a map")
}

/// The one call site of a one-file repository.
#[track_caller]
pub(super) fn one(path: &str, source: &str) -> CallSite {
    let inv = inventory(&[(path, source)]);
    let found = inv.map.call_sites().to_vec();
    assert_eq!(found.len(), 1, "expected one call site, got {found:#?}");
    found.into_iter().next().unwrap()
}

/// The vector stores of `files`, in map order.
pub(super) fn stores(files: &[(&str, &str)]) -> Vec<VectorStore> {
    inventory(files).map.vector_stores().to_vec()
}

/// The one store of a one-file repository.
#[track_caller]
pub(super) fn one_store(path: &str, source: &str) -> VectorStore {
    let found = stores(&[(path, source)]);
    assert_eq!(found.len(), 1, "expected one store, got {found:#?}");
    found.into_iter().next().unwrap()
}

/// The tool names of a call site, sorted.
pub(super) fn tool_names(site: &CallSite) -> Vec<&str> {
    let mut names: Vec<&str> = site.tools.items.iter().map(|t| t.name.as_str()).collect();
    names.sort_unstable();
    names
}

/// The call's tool list is the whole answer, with these names.
#[track_caller]
pub(super) fn complete_tools(site: &CallSite, names: &[&str]) {
    assert!(
        site.tools.is_complete(),
        "expected a complete tool list, got {:?}",
        site.tools
    );
    assert_eq!(tool_names(site), names, "{:#?}", site.tools);
}

/// The call's tool list is not determined, and its reason contains `words`.
#[track_caller]
pub(super) fn tools_not_determined(site: &CallSite, words: &str) {
    match &site.tools.completeness {
        Completeness::NotDetermined { reason } => assert!(
            reason.as_str().contains(words),
            "expected a reason with {words:?}, got {:?}",
            reason.as_str()
        ),
        Completeness::Complete => panic!("expected not determined, got {:?}", site.tools),
    }
}

/// The call has no tools: a complete, empty list.
#[track_caller]
pub(super) fn no_tools(site: &CallSite) {
    complete_tools(site, &[]);
}

pub(super) fn tool<'s>(site: &'s CallSite, name: &str) -> &'s ToolRef {
    site.tools
        .items
        .iter()
        .find(|t| t.name == name)
        .unwrap_or_else(|| panic!("no tool {name} in {:#?}", site.tools))
}

pub(super) fn kind(tool: &ToolRef) -> Option<ToolKind> {
    tool.kind.value().copied()
}

pub(super) fn name(store: &VectorStore) -> Option<&str> {
    store.name.value().map(String::as_str)
}

pub(super) fn access(store: &VectorStore) -> Option<StoreAccess> {
    store.access.value().copied()
}

/// The fact is not determined with a reason containing `words`.
#[track_caller]
pub(super) fn not_determined<T: std::fmt::Debug>(fact: &Fact<T>, words: &str) {
    let reason = fact
        .reason()
        .unwrap_or_else(|| panic!("expected not determined, got {fact:?}"));
    assert!(
        reason.as_str().contains(words),
        "expected a reason with {words:?}, got {:?}",
        reason.as_str()
    );
}
