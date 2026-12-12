//! Rust: the crate names an importing file can use, read from the `Cargo.toml` files of the
//! repository (#1003).
//!
//! A file names another crate of the repository only through its own crate's dependency table,
//! so the names are read from there, not from the workspace `members` list: `members` says
//! which crates exist but not which of them the importing crate depends on, and a member that
//! shares a registry crate's name would otherwise be guessed. A dependency is a crate of the
//! repository when it has a `path` (or `workspace = true` and a `path` in the nearest workspace's
//! `[workspace.dependencies]`) that leads to a `Cargo.toml` the inspection reads. Its name in code
//! is its `[lib] name` (by default the package name with `-` written `_`), or the dependency's key
//! when the dependency renames it with `package`. A registry or git dependency is a name too: it
//! resolves to nothing, and it hides any crate of the repository of the same name. A file of a
//! crate's tests, benches, examples or binaries also names its own library.

use std::collections::{BTreeMap, HashSet};

use toml::Value;

use super::directory_of;
use super::normalize_join;
use super::workspace::{UnreadManifest, DOES_NOT_PARSE, TOO_DEEP_TO_READ};
use crate::extract::{Import, ImportKind};

/// The dependency tables of a `Cargo.toml`, at the top and under each `[target.…]`.
const DEPENDENCY_TABLES: &[&str] = &[
    "dependencies",
    "dev-dependencies",
    "build-dependencies",
    "dev_dependencies",
    "build_dependencies",
];

/// One crate of the repository: a `Cargo.toml` with a `[package]` name.
#[derive(Debug)]
struct Crate {
    /// The folder of its `Cargo.toml`, `""` at the top of the repository.
    dir: String,
    package: String,
    /// Its library's name in code.
    lib_name: String,
    /// Its library's root file, when the inspection reads it.
    lib_root: Option<String>,
    /// Every name its code can use for another crate: `Some(index)` a crate of the repository,
    /// `None` a crate outside it or a name two dependencies claim (never followed).
    deps: BTreeMap<String, Option<usize>>,
}

/// Every crate of the repository, with the names each can use.
#[derive(Debug, Default)]
pub(super) struct Crates {
    crates: Vec<Crate>,
    /// Every `Cargo.toml` that does not parse: the crate it defines, and the names its
    /// dependency table gives, are unknown.
    pub(super) unread: Vec<UnreadManifest>,
}

/// The names one importing file can use, ready to resolve its `use` declarations.
pub(super) struct CrateNames<'c> {
    crates: &'c [Crate],
    names: BTreeMap<String, Option<usize>>,
    path_set: &'c HashSet<&'c str>,
}

impl Crates {
    /// Whether the repository has no crate the inspection reads.
    pub(super) fn is_empty(&self) -> bool {
        self.crates.is_empty()
    }

    pub(super) fn load(files: &[(String, String)], path_set: &HashSet<&str>) -> Self {
        let mut unread = Vec::new();
        let mut manifests: BTreeMap<String, Value> = BTreeMap::new();
        for (p, c) in files {
            if !(p == "Cargo.toml" || p.ends_with("/Cargo.toml")) {
                continue;
            }
            // Behind the depth check (#990): a manifest nested past the limit is never parsed.
            match crate::extract::nesting::toml_guard::parse_table(c) {
                Ok(value) => {
                    manifests.insert(directory_of(p).to_string(), Value::Table(value));
                }
                Err(refused) => unread.push(UnreadManifest {
                    path: p.clone(),
                    reason: if refused.is_too_deep() {
                        TOO_DEEP_TO_READ
                    } else {
                        DOES_NOT_PARSE
                    },
                }),
            }
        }
        let mut crates: Vec<Crate> = manifests
            .iter()
            .filter_map(|(dir, manifest)| {
                let package = manifest.get("package")?.get("name")?.as_str()?.to_string();
                let lib = manifest.get("lib");
                let lib_name = lib
                    .and_then(|l| l.get("name"))
                    .and_then(Value::as_str)
                    .map_or_else(|| package.replace('-', "_"), str::to_string);
                let lib_path = lib
                    .and_then(|l| l.get("path"))
                    .and_then(Value::as_str)
                    .unwrap_or("src/lib.rs");
                let lib_path = normalize_join(dir, lib_path);
                let lib_root = path_set.contains(lib_path.as_str()).then_some(lib_path);
                Some(Crate {
                    dir: dir.clone(),
                    package,
                    lib_name,
                    lib_root,
                    deps: BTreeMap::new(),
                })
            })
            .collect();
        for i in 0..crates.len() {
            let deps = dependency_names(&crates, i, &manifests);
            crates[i].deps = deps;
        }
        Self { crates, unread }
    }

    /// The names a file can use, or `None` when the file belongs to no crate the inspection
    /// reads.
    pub(super) fn names_for<'c>(
        &'c self,
        importer: &str,
        path_set: &'c HashSet<&'c str>,
    ) -> Option<CrateNames<'c>> {
        let (index, krate) = self
            .crates
            .iter()
            .enumerate()
            .filter(|(_, c)| c.dir.is_empty() || importer.starts_with(&format!("{}/", c.dir)))
            .max_by_key(|(_, c)| c.dir.len())?;
        let mut names = krate.deps.clone();
        let inside = if krate.dir.is_empty() {
            importer
        } else {
            &importer[krate.dir.len() + 1..]
        };
        let names_own_library = ["tests/", "benches/", "examples/", "src/bin/"]
            .iter()
            .any(|p| inside.starts_with(p))
            || inside == "src/main.rs";
        if names_own_library && krate.lib_root.is_some() {
            names.entry(krate.lib_name.clone()).or_insert(Some(index));
        }
        Some(CrateNames {
            crates: &self.crates,
            names,
            path_set,
        })
    }
}

impl CrateNames<'_> {
    /// The files of the repository one `use` (or `extern crate`) names through a crate name:
    /// the module file a path leads to, or the library's root file for an item of the crate
    /// root, a glob of it or the crate itself. A path that leads to no module file adds nothing.
    pub(super) fn resolve(&self, imp: &Import) -> Vec<String> {
        let segments: Vec<&str> = if imp.specifier.is_empty() {
            Vec::new()
        } else {
            imp.specifier.split("::").collect()
        };
        let mut out = Vec::new();
        let Some((first, rest)) = segments.split_first() else {
            // `use money;`, `use money as cash;`, `use {money, tax};`: each name is a crate.
            if imp.kind == ImportKind::Named {
                for name in &imp.names {
                    if let Some(krate) = self.krate(name) {
                        out.extend(krate.lib_root.clone());
                    }
                }
            }
            return out;
        };
        let Some(krate) = self.krate(first) else {
            return out;
        };
        let Some(lib_root) = &krate.lib_root else {
            return out;
        };
        let module_dir = directory_of(lib_root);
        let rest: Vec<&str> = rest.to_vec();
        let path_or_root = |segments: &[&str]| -> Option<String> {
            if segments.is_empty() {
                Some(lib_root.clone())
            } else {
                module_file(module_dir, segments, self.path_set)
            }
        };
        match imp.kind {
            ImportKind::Named => {
                for name in &imp.names {
                    let mut joined = rest.clone();
                    joined.push(name);
                    // The name is a module, imported by its own name; otherwise an item of the
                    // module the path leads to.
                    let found = module_file(module_dir, &joined, self.path_set)
                        .or_else(|| path_or_root(&rest));
                    out.extend(found);
                }
            }
            _ => out.extend(path_or_root(&rest)),
        }
        out
    }

    fn krate(&self, name: &str) -> Option<&Crate> {
        let index = (*self.names.get(name)?)?;
        self.crates.get(index)
    }
}

/// The module file `segments` lead to under a library whose root file is in `module_dir`:
/// `a/b.rs`, else `a/b/mod.rs`.
fn module_file(module_dir: &str, segments: &[&str], path_set: &HashSet<&str>) -> Option<String> {
    let joined = segments.join("/");
    let base = if module_dir.is_empty() {
        joined
    } else {
        format!("{module_dir}/{joined}")
    };
    [format!("{base}.rs"), format!("{base}/mod.rs")]
        .into_iter()
        .find(|candidate| path_set.contains(candidate.as_str()))
}

/// The names crate `index`'s code can use for its dependencies, each with the crate of the
/// repository it resolves to, or `None`.
fn dependency_names(
    crates: &[Crate],
    index: usize,
    manifests: &BTreeMap<String, Value>,
) -> BTreeMap<String, Option<usize>> {
    let dir = crates[index].dir.as_str();
    let Some(manifest) = manifests.get(dir) else {
        return BTreeMap::new();
    };
    let mut tables: Vec<&toml::Table> = DEPENDENCY_TABLES
        .iter()
        .filter_map(|t| manifest.get(*t)?.as_table())
        .collect();
    if let Some(targets) = manifest.get("target").and_then(Value::as_table) {
        for target in targets.values() {
            tables.extend(
                DEPENDENCY_TABLES
                    .iter()
                    .filter_map(|t| target.get(*t)?.as_table()),
            );
        }
    }
    let workspace = workspace_dependencies(dir, manifests);
    let mut names: BTreeMap<String, Option<usize>> = BTreeMap::new();
    for table in tables {
        for (key, spec) in table {
            let (name, target) = dependency(crates, dir, key, spec, workspace);
            match names.get(&name) {
                // A name two dependencies claim differently is not followed.
                Some(seen) if *seen != target => {
                    names.insert(name, None);
                }
                Some(_) => {}
                None => {
                    names.insert(name, target);
                }
            }
        }
    }
    names
}

/// The nearest `[workspace.dependencies]` table at or above `dir`, with its workspace's folder.
fn workspace_dependencies<'m>(
    dir: &str,
    manifests: &'m BTreeMap<String, Value>,
) -> Option<(&'m str, &'m toml::Table)> {
    let mut at = dir;
    loop {
        if let Some((root, manifest)) = manifests.get_key_value(at) {
            if let Some(workspace) = manifest.get("workspace") {
                let deps = workspace.get("dependencies")?.as_table()?;
                return Some((root.as_str(), deps));
            }
        }
        if at.is_empty() {
            return None;
        }
        at = directory_of(at);
    }
}

/// One dependency's name in code and the crate of the repository it is, if it is one.
fn dependency(
    crates: &[Crate],
    dir: &str,
    key: &str,
    spec: &Value,
    workspace: Option<(&str, &toml::Table)>,
) -> (String, Option<usize>) {
    let local = key.replace('-', "_");
    let inherited = spec
        .get("workspace")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let (base, spec) = if inherited {
        match workspace.and_then(|(root, deps)| Some((root, deps.get(key)?))) {
            Some(found) => found,
            None => return (local, None),
        }
    } else {
        (dir, spec)
    };
    // A registry or git dependency has no `path`: it is outside the repo.
    let Some(path) = spec.get("path").and_then(Value::as_str) else {
        return (local, None);
    };
    let target_dir = normalize_join(base, path);
    // A path whose Cargo.toml is not read is not followed.
    let Some(target) = crates.iter().position(|c| c.dir == target_dir) else {
        return (local, None);
    };
    match spec.get("package").and_then(Value::as_str) {
        Some(package) if package == crates[target].package => (local, Some(target)),
        Some(_) => (local, None),
        None if key == crates[target].package => (crates[target].lib_name.clone(), Some(target)),
        None => (local, None),
    }
}
