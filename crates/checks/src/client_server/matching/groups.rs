//! A base address that is not shown, proven by the calls that use it: when at least three
//! different addresses on it fit one server and they outnumber those that do not, it is that
//! server (the PO's answer 1 on PR 1662).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::fit::{Hole, Tree};
use crate::client_server::address::Segment;
use crate::client_server::limits::{MAX_MATCH_STEPS, MAX_PREFIXES};
use crate::client_server::server::pattern::Part;
use crate::client_server::server::{Framework, Service};

/// The fewest addresses that prove a base.
pub(super) const ENOUGH: usize = 3;

/// A base address as the code names it, in one package.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct Key {
    pub(super) folder: String,
    pub(super) base: String,
}

/// The server behind a base address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Proven {
    pub(super) service: usize,
    /// What the base holds beside the host: `/api/v1`.
    pub(super) prefix: Vec<String>,
    /// The different addresses that fit.
    pub(super) fitting: usize,
}

/// The bases that are proven. One that two servers fit equally well is not.
pub(super) fn prove(
    groups: &BTreeMap<Key, BTreeSet<Vec<Segment>>>,
    services: &[Service],
    trees: &[Tree],
    steps: &mut u64,
) -> HashMap<Key, Proven> {
    let prefixes: Vec<Vec<Vec<String>>> = services.iter().map(prefixes).collect();
    let mut found = HashMap::new();
    for (key, paths) in groups {
        if paths.len() < ENOUGH {
            continue;
        }
        let mut best: Option<Proven> = None;
        let mut is_tie = false;
        for (service, tree) in trees.iter().enumerate() {
            for prefix in &prefixes[service] {
                let fitting = paths
                    .iter()
                    .filter(|path| fits_well(&services[service], tree, prefix, path, steps))
                    .count();
                match best.as_ref().map_or(0, |b| b.fitting) {
                    most if fitting > most => {
                        is_tie = false;
                        best = Some(Proven {
                            service,
                            prefix: prefix.clone(),
                            fitting,
                        });
                    }
                    most => is_tie |= fitting == most && fitting > 0,
                }
            }
        }
        let best =
            best.filter(|b| !is_tie && b.fitting >= ENOUGH && b.fitting > paths.len() - b.fitting);
        if let Some(best) = best {
            found.insert(key.clone(), best);
        }
    }
    // A count that stopped halfway proves nothing.
    if *steps > MAX_MATCH_STEPS {
        found.clear();
    }
    found
}

/// The texts the addresses of a server start with, the most common first, and none.
fn prefixes(service: &Service) -> Vec<Vec<String>> {
    if service.frameworks.contains(&Framework::Supabase) {
        return Vec::new();
    }
    let mut counts: BTreeMap<Vec<String>, usize> = BTreeMap::new();
    for route in &service.routes {
        let mut prefix = Vec::new();
        for part in route.pattern.0.iter().take(3) {
            let Part::Text(text) = part else {
                break;
            };
            prefix.push(text.clone());
            *counts.entry(prefix.clone()).or_default() += 1;
        }
    }
    let mut all: Vec<(Vec<String>, usize)> = counts.into_iter().collect();
    all.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    let common = all.into_iter().take(MAX_PREFIXES).map(|(p, _)| p);
    std::iter::once(Vec::new()).chain(common).collect()
}

/// Whether a path fits an address that has a word of its own behind the prefix. `/:page` fits
/// every short path and proves nothing.
pub(super) fn fits_well(
    service: &Service,
    tree: &Tree,
    prefix: &[String],
    path: &[Segment],
    steps: &mut u64,
) -> bool {
    let whole = with_prefix(prefix, path);
    tree.routes(&whole, Hole::One, false, steps)
        .is_ok_and(|routes| {
            routes.iter().any(|r| {
                let pattern = &service.routes[*r].pattern;
                let has_word = pattern
                    .0
                    .iter()
                    .skip(prefix.len())
                    .any(|p| matches!(p, Part::Text(_)));
                has_word && !pattern.is_catch_all()
            })
        })
}

pub(super) fn with_prefix(prefix: &[String], path: &[Segment]) -> Vec<Segment> {
    prefix
        .iter()
        .map(|p| Segment::Text(p.clone()))
        .chain(path.iter().cloned())
        .collect()
}
