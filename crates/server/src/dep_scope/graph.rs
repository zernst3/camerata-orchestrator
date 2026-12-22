//! The walk a lockfile with a dependency graph is read by: what a production dependency reaches
//! ships, and what only development dependencies reach does not (#1346).

use std::collections::{BTreeMap, BTreeSet};

use super::{Facts, Index, Scope};

/// One installed package of the lockfile.
pub(super) struct Node {
    pub name: String,
    pub version: String,
    /// Whether the lockfile says the package runs an install script.
    pub install_script: bool,
    /// The nodes it depends on, by key.
    pub deps: Vec<String>,
}

/// A lockfile's packages by key, and the keys its manifests name directly.
#[derive(Default)]
pub(super) struct Graph {
    pub nodes: BTreeMap<String, Node>,
    pub production: Vec<String>,
    pub development: Vec<String>,
}

impl Graph {
    fn reach<'a>(&'a self, roots: &'a [String]) -> BTreeSet<&'a str> {
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        let mut stack: Vec<&str> = roots.iter().map(String::as_str).collect();
        while let Some(key) = stack.pop() {
            if let Some(node) = self.nodes.get(key) {
                if seen.insert(key) {
                    stack.extend(node.deps.iter().map(String::as_str));
                }
            }
        }
        seen
    }

    /// The facts of every package. One that nothing reaches is unknown. `checked`: whether this
    /// lockfile records install scripts.
    pub(super) fn index(&self, checked: bool) -> Index {
        let shipped = self.reach(&self.production);
        let built = self.reach(&self.development);
        let mut index = Index::default();
        for (key, node) in &self.nodes {
            let scope = if shipped.contains(key.as_str()) {
                Scope::Production
            } else if built.contains(key.as_str()) {
                Scope::Development
            } else {
                Scope::Unknown
            };
            index.add(
                &node.name,
                &node.version,
                Facts {
                    scope,
                    install_script: node.install_script,
                    install_checked: checked,
                },
            );
        }
        index
    }
}

/// `(name, version)` of `name@version`, where the name may start with `@`.
pub(super) fn name_and_version(coord: &str) -> Option<(&str, &str)> {
    let at = coord.get(1..)?.find('@')? + 1;
    let (name, version) = (&coord[..at], &coord[at + 1..]);
    (!version.is_empty()).then_some((name, version))
}
