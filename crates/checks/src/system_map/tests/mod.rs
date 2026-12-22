//! Planted apps for the system map. Every app and name is made up.

mod history;
mod ids;
mod parts;
mod services;
mod silent;
mod tools;
mod whole;

use camerata_api_types::system_map::{
    NotDetermined, NotDeterminedReason, Part, PartKind, SystemMap,
};

use super::limits::Work;
use crate::arch_checker::RepoView;

pub(super) const REPO: &str = "acme/shop";

pub(super) fn owned(files: &[(&str, &str)]) -> Vec<(String, String)> {
    files
        .iter()
        .map(|(path, text)| (path.to_string(), text.to_string()))
        .collect()
}

pub(super) fn counted(files: &[(String, String)]) -> (SystemMap, Work) {
    super::counted(&[RepoView {
        spec: REPO,
        files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    }])
    .expect("the map holds together")
}

pub(super) fn map_of(files: &[(&str, &str)]) -> SystemMap {
    counted(&owned(files)).0
}

/// `name @ path:line` of each part of a kind.
pub(super) fn named(map: &SystemMap, kind: PartKind) -> Vec<String> {
    let shown = |p: &Part| format!("{} @ {}:{}", p.name, p.at.path, p.at.line);
    let of_kind = map.parts.iter().filter(|p| p.kind == kind);
    of_kind.map(shown).collect()
}

/// `reason kind subject @ path:line xcount` of each thing that is not determined. The kinds that no
/// map looks for yet are in every map and have a test of their own.
pub(super) fn gaps(map: &SystemMap) -> Vec<String> {
    let shown = |n: &NotDetermined| {
        let kind = n.part_kind.as_ref().map_or("-", |k| k.as_str());
        let at = n.at.as_ref();
        format!(
            "{} {kind} {} @ {} x{}",
            n.reason,
            n.subject.as_deref().unwrap_or("-"),
            at.map_or("-".to_string(), |a| format!("{}:{}", a.path, a.line)),
            n.count
        )
    };
    let found = |n: &&NotDetermined| n.reason != NotDeterminedReason::NotLookedFor;
    map.not_determined.iter().filter(found).map(shown).collect()
}
