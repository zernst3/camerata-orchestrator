//! Planted apps for the system map. Every app and name is made up.

mod apps;
mod history;
mod ids;
mod jobs;
mod links;
mod parts;
mod services;
mod silent;
mod stores;
mod tools;
mod whole;

use camerata_api_types::system_map::{
    NotDetermined, NotDeterminedReason, Part, PartKind, SystemMap,
};

use super::limits::{Work, MAX_WALK_STEPS};
use crate::arch_checker::RepoView;

pub(super) const REPO: &str = "acme/shop";

pub(super) fn owned(files: &[(&str, &str)]) -> Vec<(String, String)> {
    files
        .iter()
        .map(|(path, text)| (path.to_string(), text.to_string()))
        .collect()
}

pub(super) fn counted(files: &[(String, String)]) -> (SystemMap, Work) {
    let repository = [RepoView { spec: REPO, files }];
    super::counted(&repository, MAX_WALK_STEPS).expect("the map holds together")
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

/// `from kind to @ path:line certainty` of each link, a screen and an endpoint by their names.
pub(super) fn linked(map: &SystemMap) -> Vec<String> {
    let parts = map.parts_by_id();
    let mut out: Vec<String> = map
        .links
        .iter()
        .map(|l| {
            let (from, to) = (parts[&l.from], parts[&l.to]);
            format!(
                "{} {} {} @ {}:{} {}",
                from.name, l.kind, to.name, l.at.path, l.at.line, l.certainty
            )
        })
        .collect();
    out.sort();
    out
}

/// [`gaps`] with the kind of connection, what is not read left out.
pub(super) fn open_ends(map: &SystemMap) -> Vec<String> {
    let of_link = map
        .not_determined
        .iter()
        .filter(|n| n.reason != NotDeterminedReason::FrameworkNotRead);
    of_link
        .map(|n| {
            let kind = |k: &Option<PartKind>| k.as_ref().map_or("-", |k| k.as_str()).to_string();
            let at = n.at.as_ref();
            format!(
                "{} {} {} {} @ {} x{}",
                n.reason,
                n.link_kind.as_ref().map_or("-", |k| k.as_str()),
                kind(&n.part_kind),
                n.subject.as_deref().unwrap_or("-"),
                at.map_or("-".to_string(), |a| format!("{}:{}", a.path, a.line)),
                n.count
            )
        })
        .collect()
}
