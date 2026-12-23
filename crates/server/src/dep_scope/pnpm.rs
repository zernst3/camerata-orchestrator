//! The scope of a package in a `pnpm-lock.yaml` (#1346).
//!
//! Read from files pnpm itself wrote (`tests/fixtures/dep_scope/README.md`): lockfile version 9.0.
//! `importers` holds each project of the workspace with its `dependencies`,
//! `optionalDependencies` and `devDependencies`. `snapshots` holds each installed package with the
//! packages it depends on, at exact versions. No package carries a `dev` flag. The types of the
//! format, as pnpm publishes them: `lib/index.d.ts` of
//! <https://registry.npmjs.org/@pnpm/lockfile.types/-/lockfile.types-1100.1.9.tgz>.
//!
//! A line of those two sections that has none of the shapes seen, another lockfile version or a
//! dependency that is not in the file makes the whole lockfile unknown.

use super::graph::{name_and_version, Graph, Node};
use super::Index;

/// `'text'` without its quotes.
fn unquoted(s: &str) -> &str {
    s.strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
        .unwrap_or(s)
}

/// `key: value` or `key:`, each without quotes. `None` for any other line.
fn entry(text: &str) -> Option<(&str, &str)> {
    if let Some(key) = text.strip_suffix(':') {
        return Some((unquoted(key), ""));
    }
    let (key, value) = text.split_once(": ")?;
    Some((unquoted(key), unquoted(value.trim())))
}

/// Where a dependency was named.
#[derive(Clone, Copy, PartialEq, Eq)]
enum List {
    Production,
    Development,
    /// A list that names no installed package, such as `transitivePeerDependencies`.
    Other,
}

/// The facts of the lockfile, `None` when it has a shape not seen in a file pnpm wrote.
pub(super) fn index(lock: &str) -> Option<Index> {
    let mut graph = Graph::default();
    // `(name, reference)` of what each importer and each snapshot names, resolved at the end.
    let mut roots: Vec<(List, String, String)> = Vec::new();
    let mut edges: Vec<(String, String, String)> = Vec::new();
    let mut version = "";
    let mut section = "";
    let mut list = List::Other;
    // The dependency an importer's `version:` line belongs to.
    let mut direct = "";
    let mut snapshot = String::new();
    for line in lock.lines() {
        let text = line.trim();
        if text.is_empty() {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if indent == 0 {
            let (key, value) = entry(text)?;
            section = key;
            if key == "lockfileVersion" {
                version = value;
            }
            continue;
        }
        match (section, indent) {
            ("importers", 2) => {
                entry(text)?;
                list = List::Other;
            }
            ("importers", 4) => {
                list = match entry(text)?.0 {
                    "dependencies" | "optionalDependencies" => List::Production,
                    "devDependencies" => List::Development,
                    _ => List::Other,
                };
            }
            ("importers", 6) if list != List::Other => direct = entry(text)?.0,
            ("importers", 8) if list != List::Other => match entry(text)? {
                ("version", reference) => {
                    roots.push((list, direct.to_string(), reference.to_string()));
                }
                ("specifier", _) => {}
                _ => return None,
            },
            ("importers", _) if list == List::Other => {}
            ("snapshots", 2) => {
                let key = match text.strip_suffix(": {}") {
                    Some(key) => unquoted(key),
                    None => entry(text).filter(|(_, value)| value.is_empty())?.0,
                };
                // The peers a package was installed with follow its version in brackets.
                let coord = key.split('(').next().unwrap_or(key);
                let (name, version) = name_and_version(coord)?;
                graph.nodes.insert(
                    key.to_string(),
                    Node {
                        name: name.to_string(),
                        version: version.to_string(),
                        // Lockfile version 9.0 does not say which packages run a script.
                        install_script: false,
                        deps: Vec::new(),
                    },
                );
                snapshot = key.to_string();
                list = List::Other;
            }
            ("snapshots", 4) => {
                list = match entry(text)?.0 {
                    "dependencies" | "optionalDependencies" => List::Production,
                    "transitivePeerDependencies" | "optional" => List::Other,
                    _ => return None,
                };
            }
            ("snapshots", 6) if list == List::Production => {
                let (name, reference) = entry(text)?;
                edges.push((snapshot.clone(), name.to_string(), reference.to_string()));
            }
            ("snapshots", _) if list == List::Other => {}
            ("importers" | "snapshots", _) => return None,
            _ => {}
        }
    }
    if version != "9.0" {
        return None;
    }
    // A reference is a version, or the whole key when the dependency has another name (an alias).
    // `link:` is another project of the workspace, whose own dependencies are read as its
    // importer's.
    let resolve = |graph: &Graph, name: &str, reference: &str| -> Option<Option<String>> {
        if reference.starts_with("link:") {
            return Some(None);
        }
        [format!("{name}@{reference}"), reference.to_string()]
            .into_iter()
            .find(|key| graph.nodes.contains_key(key))
            .map(Some)
    };
    for (list, name, reference) in roots {
        if let Some(key) = resolve(&graph, &name, &reference)? {
            match list {
                List::Production => graph.production.push(key),
                List::Development => graph.development.push(key),
                List::Other => {}
            }
        }
    }
    for (from, name, reference) in edges {
        if let Some(key) = resolve(&graph, &name, &reference)? {
            graph.nodes.get_mut(&from)?.deps.push(key);
        }
    }
    Some(graph.index(false))
}
