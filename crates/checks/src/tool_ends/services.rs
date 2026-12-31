//! Which files of a repository belong to one service: the ones that take something from one
//! another. A service that gives tools to a model has its own tools and its own code to run them.

use std::collections::{BTreeMap, BTreeSet};

use super::form::ToolEnds;

pub(super) struct Services<'a> {
    of: BTreeMap<&'a str, usize>,
    /// The services that give tools to a model.
    asking: BTreeSet<usize>,
    links: &'a BTreeSet<(String, String)>,
}

/// Folders of code that a person starts by hand, to try something or to measure it.
const BY_HAND: &[&str] = &["scripts", "evals", "benchmarks", "bench"];

impl<'a> Services<'a> {
    pub(super) fn new(ends: &'a ToolEnds) -> Self {
        let mut beside: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (one, other) in &ends.links {
            beside.entry(one).or_default().push(other);
            beside.entry(other).or_default().push(one);
        }
        let mut of = BTreeMap::new();
        let starts: Vec<&str> = beside.keys().copied().collect();
        for (service, start) in starts.into_iter().enumerate() {
            let mut open = vec![start];
            while let Some(file) = open.pop() {
                if of.contains_key(file) {
                    continue;
                }
                of.insert(file, service);
                open.extend(beside.get(file).into_iter().flatten());
            }
        }
        // A file that takes nothing from another is a service of its own.
        let alone = ends
            .asks
            .iter()
            .filter(|file| !of.contains_key(file.as_str()));
        let first = beside.len();
        let alone: Vec<(&str, usize)> = alone
            .enumerate()
            .map(|(i, file)| (file.as_str(), first + i))
            .collect();
        of.extend(alone);
        let asking = ends.asks.iter().filter_map(|f| of.get(f.as_str()).copied());
        Services {
            asking: asking.collect(),
            links: &ends.links,
            of,
        }
    }

    /// Whether `file` is a program that a person starts by hand and that has nothing to do with
    /// `home`: no file takes anything from it, and it takes nothing from `home`, over any number of
    /// files. The calls it gets are answers to what it asks itself.
    pub(super) fn is_a_script_apart_from(&self, file: &str, home: &str) -> bool {
        let mut folders = file.split('/').rev().skip(1);
        if file == home
            || !folders.any(|folder| BY_HAND.contains(&folder))
            || self.links.iter().any(|(_, to)| to == file)
        {
            return false;
        }
        let mut open = vec![file];
        let mut seen = BTreeSet::new();
        while let Some(from) = open.pop() {
            if from == home {
                return false;
            }
            if seen.insert(from) {
                let taken = self.links.iter().filter(|(one, _)| one == from);
                open.extend(taken.map(|(_, to)| to.as_str()));
            }
        }
        true
    }

    /// Whether code in `file` can run what is described in `home`: it belongs to the same
    /// service, or to one that has no tools of its own.
    pub(super) fn may_serve(&self, file: &str, home: &str) -> bool {
        let service = self.of.get(file);
        file == home
            || (service.is_some() && service == self.of.get(home))
            || service.is_none_or(|service| !self.asking.contains(service))
    }
}
