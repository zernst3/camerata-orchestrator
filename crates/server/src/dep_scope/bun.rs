//! The scope of a package in a `bun.lock` (#1346).
//!
//! Read from files Bun itself wrote (`tests/fixtures/dep_scope/README.md`): lockfile versions 1
//! and 2. The file is JSON with trailing commas. `workspaces` holds each project with its own
//! dependency fields, and `packages` holds each installed package under the path it is installed
//! at: `ms`, or `debug/ms` for the copy only `debug` uses. The types of the format, as Bun
//! publishes them: `BunLockFile` in `bun.d.ts` of
//! <https://registry.npmjs.org/bun-types/-/bun-types-1.4.5.tgz>.
//!
//! An entry that is neither a registry package nor a project of the workspace, another lockfile
//! version or a dependency that is not in the file makes the whole lockfile unknown.

use serde_json::{Map, Value};

use super::graph::{name_and_version, Graph, Node};
use super::Index;

/// `text` without the commas that end a list or an object, which `serde_json` refuses.
fn without_trailing_commas(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let (mut in_string, mut escaped) = (false, false);
    for (at, c) in text.char_indices() {
        if in_string {
            in_string = escaped || c != '"';
            escaped = !escaped && c == '\\';
        } else if c == '"' {
            in_string = true;
        } else if c == ',' && text[at + 1..].trim_start().starts_with(['}', ']']) {
            continue;
        }
        out.push(c);
    }
    out
}

/// The names a dependency field lists.
fn names<'a>(info: &'a Map<String, Value>, field: &str) -> impl Iterator<Item = &'a str> {
    info.get(field)
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|deps| deps.keys().map(String::as_str))
}

/// The package names of an install path: `web/@scope/pkg/ms` is `web`, `@scope/pkg` and `ms`.
fn segments(path: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut scope: Option<&str> = None;
    for part in path.split('/') {
        match scope.take() {
            Some(s) => out.push(format!("{s}/{part}")),
            None if part.starts_with('@') => scope = Some(part),
            None => out.push(part.to_string()),
        }
    }
    out
}

/// The path `name` is installed at for the package at `from`: the nearest one up, as Node resolves
/// a module.
fn resolve(packages: &Map<String, Value>, from: &str, name: &str) -> Option<String> {
    let mut above = segments(from);
    if from.is_empty() {
        above.clear();
    }
    loop {
        let path = if above.is_empty() {
            name.to_string()
        } else {
            format!("{}/{name}", above.join("/"))
        };
        if packages.contains_key(&path) {
            return Some(path);
        }
        above.pop()?;
    }
}

/// What the package at `from` depends on. `None` when a dependency is not in the file. A peer
/// that is not there was not installed. One that is there is used, so a production package keeps
/// its optional peer in production.
fn dependencies(
    packages: &Map<String, Value>,
    from: &str,
    info: &Map<String, Value>,
) -> Option<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for field in ["dependencies", "optionalDependencies"] {
        for name in names(info, field) {
            out.push(resolve(packages, from, name)?);
        }
    }
    out.extend(names(info, "peerDependencies").filter_map(|n| resolve(packages, from, n)));
    Some(out)
}

/// The facts of the lockfile, `None` when it has a shape not seen in a file Bun wrote.
pub(super) fn index(lock: &str) -> Option<Index> {
    let doc: Value = serde_json::from_str(&without_trailing_commas(lock)).ok()?;
    let version = doc.get("lockfileVersion")?.as_u64()?;
    if !(1..=2).contains(&version) {
        return None;
    }
    let packages = doc.get("packages")?.as_object()?;
    let mut graph = Graph::default();
    for (path, value) in packages {
        match value.as_array()?.as_slice() {
            // A project of the workspace. Its dependencies are under `workspaces`.
            [Value::String(coord)] if coord.contains("@workspace:") => {}
            [Value::String(coord), Value::String(_), Value::Object(info), Value::String(_)] => {
                let (name, version) = name_and_version(coord)?;
                graph.nodes.insert(
                    path.clone(),
                    Node {
                        name: name.to_string(),
                        version: version.to_string(),
                        install_script: info.get("hasInstallScript") == Some(&Value::Bool(true)),
                        deps: dependencies(packages, path, info)?,
                    },
                );
            }
            _ => return None,
        }
    }
    for (dir, project) in doc.get("workspaces")?.as_object()? {
        let project = project.as_object()?;
        // The root's packages are at the top. A member's own copies are under its name.
        let from = if dir.is_empty() {
            ""
        } else {
            project.get("name")?.as_str()?
        };
        graph
            .production
            .extend(dependencies(packages, from, project)?);
        for name in names(project, "devDependencies") {
            graph.development.push(resolve(packages, from, name)?);
        }
    }
    // Version 2 writes `hasInstallScript` on a package that runs one. Version 1 does not.
    Some(graph.index(version == 2))
}
