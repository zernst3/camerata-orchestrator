//! Tests for the model call-site extractor (#458). Every test goes through the production entry
//! point, [`model_call_inventory`], with the domain armed unless it is testing the gate.

mod acceptance;
mod coverage;
mod deno_imports;
mod ecma_sdks;
mod edges;
mod endpoint_kinds;
mod inline_loaders;
mod mutation_kills;
mod mutation_kills_round2;
mod not_followed;
mod other_receivers;
mod plain_http;
mod plain_http_bounded;
mod plain_http_cloud;
mod plain_http_shapes;
mod python_sdks;
mod registry_wiring;
mod returned_clients;
mod review_clients;
mod review_round3;
mod review_values;
mod rsc_package;
mod sample;
mod sample_twins;
mod silent_drops;
mod unlisted_constructors;
mod unlisted_functions;
mod unlisted_methods;

use super::*;
use crate::ai_app::inventory::{CallSite, ModelId, Operation};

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

/// The call sites of `files`, in map order.
pub(super) fn sites(files: &[(&str, &str)]) -> Vec<CallSite> {
    inventory(files).map.call_sites().to_vec()
}

/// The one call site of a one-file repository.
#[track_caller]
pub(super) fn one(path: &str, source: &str) -> CallSite {
    let found = sites(&[(path, source)]);
    assert_eq!(found.len(), 1, "expected one call site, got {found:#?}");
    found.into_iter().next().unwrap()
}

/// A one-file repository with no call site and nothing unread.
#[track_caller]
pub(super) fn none(path: &str, source: &str) {
    let inv = inventory(&[(path, source)]);
    assert!(
        inv.map.call_sites().is_empty(),
        "expected no call site, got {:#?}",
        inv.map.call_sites()
    );
    assert!(inv.unread.is_empty(), "{:?}", inv.unread);
}

pub(super) fn literal(value: &str) -> ModelId {
    ModelId::Literal {
        value: value.to_string(),
    }
}

pub(super) fn provider(site: &CallSite) -> Option<&str> {
    site.provider.value().map(String::as_str)
}

pub(super) fn operation(site: &CallSite) -> Option<Operation> {
    site.operation.value().copied()
}

/// A one-file repository whose every call names a model through a method the table does not
/// list (#998): `count` entries, none with a kind, each saying its method is not in the table.
/// Before #998 such a call had no entry at all.
#[track_caller]
pub(super) fn unlisted_only(path: &str, source: &str, count: usize) -> Vec<CallSite> {
    let inv = inventory(&[(path, source)]);
    assert!(inv.unread.is_empty(), "{:?}", inv.unread);
    let found = inv.map.call_sites().to_vec();
    assert_eq!(found.len(), count, "{found:#?}");
    for site in &found {
        let reason = site
            .operation
            .reason()
            .unwrap_or_else(|| panic!("expected no kind, got {:?}", site.operation));
        assert!(
            reason
                .as_str()
                .contains("is not in the table of SDK methods"),
            "{reason:?}"
        );
    }
    found
}

/// The not-determined reason of a call site's model id, or a panic naming what it was.
#[track_caller]
pub(super) fn model_reason(site: &CallSite) -> String {
    match &site.model {
        ModelId::NotDetermined { reason } => reason.as_str().to_string(),
        other => panic!("expected a not-determined model id, got {other:?}"),
    }
}
