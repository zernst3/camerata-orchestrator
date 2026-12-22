//! Tests for the prompt extractor (#459). Every test goes through the production entry point,
//! [`crate::model_calls::model_call_inventory`], so the prompts are read the way the wire-up
//! (#835) will read them. The inputs extractor's tests (#461) use the same helpers.

mod ecma;
mod fail_closed;
mod python;
mod review;
mod round1;
pub(crate) mod sample;
pub(crate) mod secrets;
mod sizes;

pub(crate) use secrets::made_up_key;

use crate::ai_app::inventory::{
    CallSite, Completeness, Fact, PromptKind, PromptNote, PromptRef, PromptRole, PromptSize,
    RepoPath,
};
pub(crate) use crate::arch_checker::RepoView;
pub(crate) use crate::model_calls::{model_call_inventory, AiAppDomain, ModelCallInventory};

/// The inventory of `files` with the domain armed.
pub(crate) fn inventory(files: &[(&str, &str)]) -> ModelCallInventory {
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

/// The one call site of `files`.
#[track_caller]
pub(crate) fn one_site(files: &[(&str, &str)]) -> CallSite {
    let inv = inventory(files);
    assert!(inv.unread.is_empty(), "{:?}", inv.unread);
    let sites = inv.map.call_sites().to_vec();
    assert_eq!(sites.len(), 1, "expected one call site, got {sites:#?}");
    sites.into_iter().next().unwrap()
}

/// The prompts of the one call site of `files`, which must be a complete list.
#[track_caller]
pub(crate) fn complete_prompts(files: &[(&str, &str)]) -> Vec<PromptRef> {
    let site = one_site(files);
    assert_eq!(
        site.prompts.completeness,
        Completeness::Complete,
        "{:#?}",
        site.prompts
    );
    site.prompts.items
}

/// The one prompt of `prompts` in `role`.
#[track_caller]
pub(crate) fn in_role(prompts: &[PromptRef], role: PromptRole) -> PromptRef {
    let found: Vec<&PromptRef> = prompts.iter().filter(|p| p.role == role).collect();
    assert_eq!(found.len(), 1, "one {role:?} prompt in {prompts:#?}");
    found[0].clone()
}

pub(crate) fn kind(prompt: &PromptRef) -> PromptKind {
    prompt
        .kind
        .value()
        .cloned()
        .unwrap_or_else(|| panic!("expected a determined kind, got {:?}", prompt.kind))
}

pub(crate) fn template(path: &str) -> PromptKind {
    PromptKind::TemplateFile {
        path: RepoPath::new(path).unwrap(),
    }
}

pub(crate) fn not_traced() -> Option<PromptNote> {
    Some(PromptNote::NotTraced)
}

pub(crate) fn size(prompt: &PromptRef) -> Option<PromptSize> {
    prompt.size.value().copied()
}

pub(crate) fn includes_input(prompt: &PromptRef) -> Option<bool> {
    prompt.includes_input.value().copied()
}

/// The reason of a not-determined fact, or a panic naming what it was.
#[track_caller]
pub(crate) fn reason_of<T: std::fmt::Debug>(fact: &Fact<T>) -> String {
    fact.reason()
        .unwrap_or_else(|| panic!("expected not determined, got {fact:?}"))
        .as_str()
        .to_string()
}

/// The 1-based line of the one line of `source` holding `marker`.
#[track_caller]
pub(crate) fn line_of(source: &str, marker: &str) -> u32 {
    let lines: Vec<usize> = source
        .lines()
        .enumerate()
        .filter(|(_, l)| l.contains(marker))
        .map(|(i, _)| i + 1)
        .collect();
    assert_eq!(lines.len(), 1, "{marker} must be on one line");
    u32::try_from(lines[0]).unwrap()
}
