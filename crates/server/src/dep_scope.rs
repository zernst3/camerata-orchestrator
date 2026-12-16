//! Dependency scope and the severity of a development-only advisory (#692).
//!
//! An advisory in a package that only builds, tests or lints the product (a test runner, a
//! linter, a file watcher) rarely reaches users, yet it was rated like the same advisory in a
//! package that ships. Each dependency row now records its SCOPE, and a development-only
//! advisory is lowered ONE level:
//!
//! * **scope**: `production`, `development` or `unknown`, stored on the row (`dep_scope`). A package
//!   is development only when the files PROVE it; anything else is unknown. Read from the
//!   lockfile and the manifest beside it, inside the inspected folder only:
//!   - npm (`package-lock.json`, `npm-shrinkwrap.json`): the entry's `dev` flag (version 2 and 3
//!     `packages`, version 1 `dependencies`). A `devOptional` entry is also an optional
//!     dependency of a production package, so it still installs without dev and is production.
//!     A package the lockfile does not list is production when the manifest's `dependencies`
//!     names it and unknown otherwise;
//!   - Yarn classic (`yarn.lock`): the tree from the manifests (the root and its workspace
//!     members). Production when any `dependencies` entry reaches it, development when only
//!     `devDependencies` entries do, unknown when a workspace member could not be read or any
//!     entry that reaches it is not declared;
//!   - Cargo (`Cargo.lock`): the graph from each local package's own `Cargo.toml`. Every local
//!     package of the lockfile must have its manifest read, and every dependency of it must be
//!     named there (a rename and `workspace = true` are resolved); otherwise the whole lockfile
//!     is unknown. Reached from `[dependencies]` or `[build-dependencies]` is production, only
//!     from `[dev-dependencies]` is development;
//!   - pub (`pubspec.lock`): `direct main` is production. `direct dev` reflects only the root
//!     pubspec (the lockfile has no tree), so it is unknown. A transitive package is production
//!     when the lockfile has no `direct dev` entry at all;
//!   - Pipfile (`Pipfile.lock`), Composer (`composer.lock`) and Poetry (`poetry.lock`): see
//!     `lockfiles`. They record each package's group, so a package is read straight off the file
//!     (no tree is walked). Poetry gives a scope only for a package that names its `groups`;
//!   - `pnpm-lock.yaml` and `bun.lock`: not read yet, so unknown (their format has not been
//!     checked against the tools' own docs: nothing is guessed);
//!   - any other lockfile, or a file that cannot be read: unknown.
//! * **severity**: a development-only advisory is lowered one level, never below low. The
//!   severity the advisory had is kept on the row (`dep_severity_original`) and stated beside the
//!   new one in the row's detail, which the PDF, the workbook and the JSON print. Unknown scope
//!   keeps the full severity.
//! * **never lowered**, even in a development-only package: an advisory for a malicious package
//!   (an OSV `MAL-` id), a package that runs an install script, an advisory listed as known to
//!   be exploited, and a row whose severity is only a placeholder because the source gave none.
//! * **install scripts are checked, or nothing is lowered**: a development-only advisory is
//!   lowered only where the lockfile lets us confirm the package runs no install script. That is
//!   an npm lockfile of version 2 or 3 (`hasInstallScript`). An npm version 1 lockfile, Yarn,
//!   Cargo (`build.rs` is the equivalent), pub (a build hook such as `hook/build.dart`), Pipfile,
//!   Composer and Poetry (a package that builds from source or runs a plugin script) record
//!   none of it. They cannot confirm it, so the row keeps full severity and says why.
//!
//! The pass reads the inspected folder (a scan, or a recheck of a saved run) and nothing else: no
//! model, no network. It is repeatable: the original severity is the base every time, so a second
//! pass over the same rows changes nothing, and a row whose scope later reads production or
//! unknown goes back to its original severity. A stored scope is used only when no lockfile or
//! manifest can be read at all.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use crate::dep_audit::{ADVISORY_CAPTURE, DEP_AUDIT_RULE_ID, SEVERITY_UNKNOWN_NOTE};
use crate::dep_upgrade_groups::{read_inside, workspace_manifests, yarn_reach};
use crate::onboard::Finding;

/// The row capture that stores the scope: `production`, `development` or `unknown`.
pub const SCOPE_CAPTURE: &str = "dep_scope";

/// The row capture that stores the severity the advisory had before a development-only package
/// lowered it. Absent when nothing was lowered.
pub const ORIGINAL_SEVERITY_CAPTURE: &str = "dep_severity_original";

/// The row capture set to `true` when the package runs an install script.
pub const INSTALL_SCRIPT_CAPTURE: &str = "dep_install_script";

/// The row capture set to `true` when the lockfile can confirm whether the package runs an
/// install script (so a development-only row may be lowered).
pub const INSTALL_CHECKED_CAPTURE: &str = "dep_install_checked";

/// The reason a lowered severity is stated with.
const LOWERED_BECAUSE: &str = "development-only package";

/// Where a package sits: shipped, or only used to build, test or lint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Production,
    Development,
    Unknown,
}

impl Scope {
    fn word(self) -> &'static str {
        match self {
            Scope::Production => "production",
            Scope::Development => "development",
            Scope::Unknown => "unknown",
        }
    }

    fn from_word(s: &str) -> Option<Scope> {
        match s {
            "production" => Some(Scope::Production),
            "development" => Some(Scope::Development),
            "unknown" => Some(Scope::Unknown),
            _ => None,
        }
    }

    /// The scope of a package seen in several places: shipped when any place ships it, and
    /// development only when every place is known to be development (unknown beats development).
    fn merge(self, other: Scope) -> Scope {
        match (self, other) {
            (Scope::Production, _) | (_, Scope::Production) => Scope::Production,
            (Scope::Unknown, _) | (_, Scope::Unknown) => Scope::Unknown,
            _ => Scope::Development,
        }
    }
}

/// What a lockfile and its manifest say about one package.
#[derive(Debug, Clone, Copy)]
struct Facts {
    scope: Scope,
    install_script: bool,
    /// Whether the lockfile can say if the package runs an install script.
    install_checked: bool,
}

impl Facts {
    const UNKNOWN: Facts = Facts {
        scope: Scope::Unknown,
        install_script: false,
        install_checked: false,
    };

    fn merge(self, other: Facts) -> Facts {
        Facts {
            scope: self.scope.merge(other.scope),
            install_script: self.install_script || other.install_script,
            install_checked: self.install_checked && other.install_checked,
        }
    }
}

/// The facts of one lockfile, by installed `(name, version)` and by name.
#[derive(Default)]
struct Index {
    /// How a name and version are spelled before they are looked up (a Python name has many).
    fold: Fold,
    coords: BTreeMap<(String, String), Facts>,
    names: BTreeMap<String, Facts>,
    /// The direct dependencies the manifest ships (`dependencies`), by name. A name only in
    /// `devDependencies` proves nothing about a version the lockfile does not list.
    shipped: BTreeSet<String>,
}

/// How an ecosystem spells one package: Python names compare after PEP 503 normalisation and
/// Composer names ignore case, with a leading `v` on a version ignored.
#[derive(Default, Clone, Copy)]
enum Fold {
    #[default]
    Exact,
    Python,
    Composer,
}

impl Fold {
    fn name(self, name: &str) -> String {
        match self {
            Fold::Exact => name.to_string(),
            Fold::Composer => name.to_ascii_lowercase(),
            // PEP 503: lower case, with each run of `-`, `_` and `.` one `-`.
            Fold::Python => {
                let mut out = String::with_capacity(name.len());
                for c in name.chars().flat_map(char::to_lowercase) {
                    if matches!(c, '-' | '_' | '.') {
                        if !out.ends_with('-') {
                            out.push('-');
                        }
                    } else {
                        out.push(c);
                    }
                }
                out
            }
        }
    }

    fn version(self, version: &str) -> String {
        match self {
            Fold::Composer => version
                .strip_prefix(['v', 'V'])
                .unwrap_or(version)
                .to_string(),
            _ => version.to_string(),
        }
    }
}

impl Index {
    fn add(&mut self, name: &str, version: &str, facts: Facts) {
        let (name, version) = (&self.fold.name(name), &self.fold.version(version));
        let key = (name.to_string(), version.to_string());
        let merged = self.coords.get(&key).map_or(facts, |f| f.merge(facts));
        self.coords.insert(key, merged);
        let merged = self.names.get(name).map_or(facts, |f| f.merge(facts));
        self.names.insert(name.to_string(), merged);
    }

    fn lookup(&self, name: &str, version: &str) -> Facts {
        let (name, version) = (&self.fold.name(name), &self.fold.version(version));
        let found = if version.is_empty() {
            self.names.get(name)
        } else {
            self.coords.get(&(name.to_string(), version.to_string()))
        };
        if let Some(f) = found {
            return *f;
        }
        if self.shipped.contains(name) {
            return Facts {
                scope: Scope::Production,
                install_script: false,
                install_checked: false,
            };
        }
        Facts::UNKNOWN
    }
}

// ── npm ──────────────────────────────────────────────────────────────────────────────────────

/// `checked`: whether this lockfile version records install scripts (version 2 and 3 do).
fn npm_facts(entry: &serde_json::Value, checked: bool) -> Facts {
    let flag = |k: &str| entry.get(k).and_then(|v| v.as_bool()) == Some(true);
    Facts {
        // `devOptional` is a dev dependency that is also an optional dependency of a production
        // package: it installs without dev, so it is not development-only.
        scope: if flag("dev") {
            Scope::Development
        } else {
            Scope::Production
        },
        install_script: flag("hasInstallScript"),
        install_checked: checked,
    }
}

/// Version 1 lockfile: `dependencies` is a tree of `name -> {version, dev, dependencies}`.
fn npm_v1_walk(deps: &serde_json::Map<String, serde_json::Value>, index: &mut Index) {
    for (name, entry) in deps {
        if let Some(version) = entry.get("version").and_then(|v| v.as_str()) {
            index.add(name, version, npm_facts(entry, false));
        }
        if let Some(inner) = entry.get("dependencies").and_then(|d| d.as_object()) {
            npm_v1_walk(inner, index);
        }
    }
}

/// The direct dependencies a `package.json` declares: a name in `dependencies` or
/// `optionalDependencies` ships; a name only in `devDependencies` does not.
fn manifest_scopes(package_json: &str) -> BTreeMap<String, Scope> {
    let mut out: BTreeMap<String, Scope> = BTreeMap::new();
    let Ok(v) = serde_json::from_str::<serde_json::Value>(package_json) else {
        return out;
    };
    for (section, scope) in [
        ("devDependencies", Scope::Development),
        ("dependencies", Scope::Production),
        ("optionalDependencies", Scope::Production),
    ] {
        if let Some(map) = v.get(section).and_then(|s| s.as_object()) {
            for name in map.keys() {
                let merged = out.get(name).map_or(scope, |s| s.merge(scope));
                out.insert(name.clone(), merged);
            }
        }
    }
    out
}

fn npm_index(lock: Option<&str>, manifest: Option<&str>) -> Index {
    let mut index = Index::default();
    if let Some(v) = lock.and_then(|l| serde_json::from_str::<serde_json::Value>(l).ok()) {
        if let Some(packages) = v.get("packages").and_then(|p| p.as_object()) {
            for (key, entry) in packages {
                if key.is_empty() || entry.get("link").and_then(|l| l.as_bool()) == Some(true) {
                    continue;
                }
                let name = entry
                    .get("name")
                    .and_then(|n| n.as_str())
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        key.rsplit_once("node_modules/")
                            .map_or(key.clone(), |(_, n)| n.to_string())
                    });
                let version = entry.get("version").and_then(|n| n.as_str()).unwrap_or("");
                index.add(&name, version, npm_facts(entry, true));
            }
        } else if let Some(deps) = v.get("dependencies").and_then(|d| d.as_object()) {
            npm_v1_walk(deps, &mut index);
        }
    }
    if let Some(m) = manifest {
        index.shipped = manifest_scopes(m)
            .into_iter()
            .filter(|(_, scope)| *scope == Scope::Production)
            .map(|(name, _)| name)
            .collect();
    }
    index
}

// ── Yarn classic ─────────────────────────────────────────────────────────────────────────────

fn yarn_index(lock: &str, manifests: &[String], complete: bool) -> Option<Index> {
    // A workspace member that was listed and not read could bring a package in through a
    // production dependency: nothing is claimed.
    if !complete {
        return None;
    }
    let reach = yarn_reach(lock, manifests, complete)?;
    // What the manifests declare for each direct dependency name.
    let mut declared: BTreeMap<String, Scope> = BTreeMap::new();
    for m in manifests {
        for (name, scope) in manifest_scopes(m) {
            let merged = declared.get(&name).map_or(scope, |s| s.merge(scope));
            declared.insert(name, merged);
        }
    }
    let mut index = Index {
        shipped: declared
            .iter()
            .filter(|(_, s)| **s == Scope::Production)
            .map(|(n, _)| n.clone())
            .collect(),
        ..Index::default()
    };
    for ((name, version), parents) in reach.nodes() {
        // Shipped when any direct dependency that reaches it ships; development only when every
        // one of them is known to be development.
        let scope = parents
            .iter()
            .map(|p| declared.get(p).copied().unwrap_or(Scope::Unknown))
            .reduce(Scope::merge)
            .unwrap_or(Scope::Unknown);
        // Yarn classic records no install scripts.
        index.add(
            name,
            version,
            Facts {
                scope,
                install_script: false,
                install_checked: false,
            },
        );
    }
    Some(index)
}

// ── Cargo ────────────────────────────────────────────────────────────────────────────────────

/// What one local package's `Cargo.toml` declares: the crate names of its production
/// (`[dependencies]`, `[build-dependencies]`) and development-only (`[dev-dependencies]`)
/// dependencies. A rename (`package = "x"`) counts under the crate's own name and so does a
/// `workspace = true` entry (resolved through the workspace's `[workspace.dependencies]`).
struct Declared {
    prod: BTreeSet<String>,
    dev: BTreeSet<String>,
}

/// The package name and declarations of one manifest. `None` for a manifest with no
/// `[package]`, for a name that is not a plain string, and for a dependency whose crate cannot
/// be resolved (a `workspace = true` entry the workspace does not define).
fn cargo_declared(
    doc: &toml::Table,
    workspace_deps: &BTreeMap<String, String>,
) -> Option<(String, Declared)> {
    let name = doc.get("package")?.get("name")?.as_str()?.to_string();
    let mut declared = Declared {
        prod: BTreeSet::new(),
        dev: BTreeSet::new(),
    };
    let mut sections: Vec<&toml::Table> = vec![doc];
    if let Some(targets) = doc.get("target").and_then(|t| t.as_table()) {
        sections.extend(targets.values().filter_map(|t| t.as_table()));
    }
    for table in sections {
        for (key, into_prod) in [
            ("dependencies", true),
            ("build-dependencies", true),
            ("dev-dependencies", false),
        ] {
            let Some(deps) = table.get(key).and_then(|d| d.as_table()) else {
                continue;
            };
            for (dep, value) in deps {
                let table = value.as_table();
                let renamed = table
                    .and_then(|t| t.get("package"))
                    .and_then(|p| p.as_str())
                    .map(str::to_string);
                let inherits = table
                    .and_then(|t| t.get("workspace"))
                    .and_then(|w| w.as_bool())
                    == Some(true);
                let crate_name = match (renamed, inherits) {
                    (Some(r), _) => r,
                    (None, true) => workspace_deps.get(dep)?.clone(),
                    (None, false) => dep.clone(),
                };
                if into_prod {
                    declared.prod.insert(crate_name);
                } else {
                    declared.dev.insert(crate_name);
                }
            }
        }
    }
    Some((name, declared))
}

/// The `Cargo.toml` texts of the folder and of the workspace members it lists (a folder path or
/// `folder/*`), read only inside the repository. A member that cannot be read here is simply not
/// in the list: the lockfile's local package it belongs to then has no manifest and the whole
/// lockfile is unknown ([`cargo_index`]). A manifest nested too deep to parse safely is named in
/// `too_deep` by its path under `repo_root` (#990).
fn cargo_manifests(
    dir: &Path,
    repo_root: &Path,
    root_real: &Path,
    too_deep: &mut Vec<String>,
) -> Vec<String> {
    let mut texts: Vec<String> = Vec::new();
    let mut read = |path: &Path| -> Option<String> {
        let text = read_inside(path, root_real)?;
        if !camerata_ai_detect::toml_guard::within_limit(&text) {
            too_deep.push(relative_to(path, repo_root));
        }
        Some(text)
    };
    let Some(root) = read(&dir.join("Cargo.toml")) else {
        return texts;
    };
    // Every parse here is behind the depth check (#990): a manifest or lockfile nested too deep
    // to parse safely is unknown, which makes the whole lockfile unknown (fail closed).
    let members: Vec<String> = camerata_ai_detect::toml_guard::parse_table(&root)
        .ok()
        .and_then(|d| {
            d.get("workspace")?.get("members")?.as_array().map(|a| {
                a.iter()
                    .filter_map(|m| m.as_str().map(str::to_string))
                    .collect()
            })
        })
        .unwrap_or_default();
    texts.push(root);
    for member in members {
        let member = member
            .trim_start_matches("./")
            .trim_end_matches('/')
            .to_string();
        let (base, each) = match member.strip_suffix("/*") {
            Some(b) => (b.to_string(), true),
            None => (member.clone(), false),
        };
        let plain = !base.is_empty()
            && !base.contains(['*', '?', '{', '}', '[', ']', '!'])
            && Path::new(&base)
                .components()
                .all(|c| matches!(c, Component::Normal(_)));
        if !plain {
            continue;
        }
        let folders: Vec<PathBuf> = if each {
            let mut subs: Vec<PathBuf> = std::fs::read_dir(dir.join(&base))
                .map(|rd| {
                    rd.filter_map(|e| e.ok())
                        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
                        .map(|e| e.path())
                        .collect()
                })
                .unwrap_or_default();
            subs.sort();
            subs
        } else {
            vec![dir.join(&base)]
        };
        for folder in folders {
            if let Some(text) = read(&folder.join("Cargo.toml")) {
                texts.push(text);
            }
        }
    }
    texts
}

/// `path` relative to `repo_root`, with forward slashes, as a report names a file.
fn relative_to(path: &Path, repo_root: &Path) -> String {
    path.strip_prefix(repo_root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// The graph of `Cargo.lock`, rooted at each local package's own declarations. `None` (the whole
/// lockfile unknown) when a local package of the lockfile has no manifest read here, or a
/// dependency of one is not declared in its manifest.
fn cargo_index(lock: &str, manifests: &[String]) -> Option<Index> {
    let doc = camerata_ai_detect::toml_guard::parse_table(lock).ok()?;
    let packages = doc.get("package")?.as_array()?;
    struct Node {
        name: String,
        version: String,
        local: bool,
        deps: Vec<String>,
    }
    let nodes: Vec<Node> = packages
        .iter()
        .map(|p| {
            let p = p.as_table()?;
            Some(Node {
                name: p.get("name")?.as_str()?.to_string(),
                version: p.get("version")?.as_str()?.to_string(),
                local: p.get("source").is_none(),
                deps: p
                    .get("dependencies")
                    .and_then(|d| d.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|d| d.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default(),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    // The workspace's shared dependency table: key -> crate name.
    let parsed: Vec<toml::Table> = manifests
        .iter()
        .filter_map(|m| camerata_ai_detect::toml_guard::parse_table(m).ok())
        .collect();
    let mut workspace_deps: BTreeMap<String, String> = BTreeMap::new();
    for doc in &parsed {
        if let Some(table) = doc
            .get("workspace")
            .and_then(|w| w.get("dependencies"))
            .and_then(|d| d.as_table())
        {
            for (key, value) in table {
                let crate_name = value
                    .as_table()
                    .and_then(|t| t.get("package"))
                    .and_then(|p| p.as_str())
                    .unwrap_or(key);
                workspace_deps.insert(key.clone(), crate_name.to_string());
            }
        }
    }
    // A manifest that does not parse, or declares something unresolvable, is a manifest not read.
    let mut by_package: BTreeMap<String, Declared> = BTreeMap::new();
    for doc in &parsed {
        if doc.contains_key("package") {
            let (name, declared) = cargo_declared(doc, &workspace_deps)?;
            by_package.insert(name, declared);
        }
    }
    let mut by_name: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, n) in nodes.iter().enumerate() {
        by_name.entry(n.name.as_str()).or_default().push(i);
    }
    // `name`, `name version` or `name version (source)`.
    let resolve = |dep: &str| -> Vec<usize> {
        let mut parts = dep.split_whitespace();
        let Some(name) = parts.next() else {
            return Vec::new();
        };
        let version = parts.next();
        by_name
            .get(name)
            .map(|v| {
                v.iter()
                    .copied()
                    .filter(|&i| version.is_none_or(|ver| nodes[i].version == ver))
                    .collect()
            })
            .unwrap_or_default()
    };
    let edges: Vec<Vec<usize>> = nodes
        .iter()
        .map(|n| n.deps.iter().flat_map(|d| resolve(d)).collect())
        .collect();
    let mut prod_roots: Vec<usize> = Vec::new();
    let mut dev_roots: Vec<usize> = Vec::new();
    for (i, n) in nodes.iter().enumerate() {
        if !n.local {
            continue;
        }
        // The local package's own manifest must have been read.
        let declared = by_package.get(&n.name)?;
        for &d in &edges[i] {
            let name = nodes[d].name.as_str();
            if declared.prod.contains(name) {
                prod_roots.push(d);
            } else if declared.dev.contains(name) {
                dev_roots.push(d);
            } else {
                return None;
            }
        }
    }
    let walk = |roots: &[usize]| -> BTreeSet<usize> {
        let mut seen: BTreeSet<usize> = BTreeSet::new();
        let mut stack: Vec<usize> = roots.to_vec();
        while let Some(i) = stack.pop() {
            if seen.insert(i) {
                stack.extend(edges[i].iter().copied());
            }
        }
        seen
    };
    let shipped = walk(&prod_roots);
    let built = walk(&dev_roots);
    let mut index = Index::default();
    for (i, n) in nodes.iter().enumerate() {
        let scope = if shipped.contains(&i) {
            Scope::Production
        } else if built.contains(&i) {
            Scope::Development
        } else {
            Scope::Unknown
        };
        // A crate's `build.rs` is the install-script equivalent and the lockfile does not say.
        index.add(
            &n.name,
            &n.version,
            Facts {
                scope,
                install_script: false,
                install_checked: false,
            },
        );
    }
    Some(index)
}

// ── pub ──────────────────────────────────────────────────────────────────────────────────────

/// `pubspec.lock`: each package's `dependency` field says `direct main`, `direct dev`,
/// `direct overridden` or `transitive`.
fn pub_index(lock: &str) -> Index {
    let mut entries: Vec<(String, String, String)> = Vec::new();
    let mut in_packages = false;
    for line in lock.lines() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        let text = line.trim();
        if indent == 0 {
            in_packages = text == "packages:";
        } else if in_packages && indent == 2 {
            if let Some(name) = text.strip_suffix(':') {
                entries.push((
                    name.trim_matches('"').to_string(),
                    String::new(),
                    String::new(),
                ));
            }
        } else if in_packages && indent == 4 {
            if let Some(last) = entries.last_mut() {
                let value = |key: &str| {
                    text.strip_prefix(key)
                        .map(|v| v.trim().trim_matches('"').to_string())
                };
                if let Some(v) = value("dependency:") {
                    last.2 = v;
                } else if let Some(v) = value("version:") {
                    last.1 = v;
                }
            }
        }
    }
    // With no direct development dependency, nothing but production could bring a transitive
    // package in.
    let has_dev = entries.iter().any(|(_, _, d)| d == "direct dev");
    let mut index = Index::default();
    for (name, version, dependency) in &entries {
        let scope = match dependency.as_str() {
            "direct main" => Scope::Production,
            // The lockfile holds no tree, so `direct dev` says only what the root pubspec
            // declares: it proves nothing about a package another package also needs.
            "direct dev" => Scope::Unknown,
            "transitive" if !has_dev => Scope::Production,
            _ => Scope::Unknown,
        };
        index.add(
            name,
            version,
            // `pubspec.lock` records only name, version, source and kind: it cannot show a build
            // hook (`hook/build.dart` runs code at build time).
            Facts {
                scope,
                install_script: false,
                install_checked: false,
            },
        );
    }
    index
}

// ── Reading a lockfile ───────────────────────────────────────────────────────────────────────

/// The facts of the lockfile at `repo_root/lock_rel`, read with the manifest beside it. `None`
/// when nothing can be read: a format not read here, a file that is missing, too large or not
/// inside the repository. A TOML file read here and nested too deep to parse safely is named in
/// `too_deep` by its path under `repo_root` (#990); the lockfile is then unknown (fail closed).
fn read_index(repo_root: &Path, lock_rel: &str, too_deep: &mut Vec<String>) -> Option<Index> {
    let rel = Path::new(lock_rel);
    if rel.is_absolute() || rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return None;
    }
    let root_real = std::fs::canonicalize(repo_root).ok()?;
    let name = rel.file_name()?.to_str()?;
    let dir = repo_root.join(rel).parent()?.to_path_buf();
    let lock = read_inside(&repo_root.join(rel), &root_real);
    match name {
        "package-lock.json" | "npm-shrinkwrap.json" => {
            let manifest = read_inside(&dir.join("package.json"), &root_real);
            if lock.is_none() && manifest.is_none() {
                return None;
            }
            Some(npm_index(lock.as_deref(), manifest.as_deref()))
        }
        "yarn.lock" => {
            // A lockfile that was read but proves nothing is an empty index (everything unknown),
            // not "nothing read": a stored scope must not outlive it.
            let lock = lock?;
            let Some(manifest) = read_inside(&dir.join("package.json"), &root_real) else {
                return Some(Index::default());
            };
            let (members, complete) = workspace_manifests(&dir, &root_real, &manifest);
            let mut manifests = vec![manifest];
            manifests.extend(members);
            yarn_index(&lock, &manifests, complete).or_else(|| Some(Index::default()))
        }
        "Cargo.lock" => {
            let lock = lock?;
            if !camerata_ai_detect::toml_guard::within_limit(&lock) {
                too_deep.push(lock_rel.to_string());
            }
            let manifests = cargo_manifests(&dir, repo_root, &root_real, too_deep);
            cargo_index(&lock, &manifests).or_else(|| Some(Index::default()))
        }
        "pubspec.lock" => Some(pub_index(&lock?)),
        "Pipfile.lock" => Some(lockfiles::pipfile_index(&lock?)),
        "composer.lock" => Some(lockfiles::composer_index(&lock?)),
        "poetry.lock" => {
            let lock = lock?;
            if !camerata_ai_detect::toml_guard::within_limit(&lock) {
                too_deep.push(lock_rel.to_string());
            }
            Some(lockfiles::poetry_index(&lock))
        }
        _ => None,
    }
}

// ── The pass ─────────────────────────────────────────────────────────────────────────────────

/// `(package, version)` of a dependency row's `snippet` (`name@version`).
fn coordinate(f: &Finding) -> Option<(String, String)> {
    let (name, version) = f.snippet.rsplit_once('@')?;
    (!name.is_empty()).then(|| (name.to_string(), version.to_string()))
}

/// One level down, never below low. A word outside the four is left alone.
fn lowered_one_level(severity: &str) -> &str {
    match severity {
        "critical" => "high",
        "high" => "medium",
        "medium" => "low",
        other => other,
    }
}

/// A row that is never lowered, whatever its scope.
fn never_lowered(f: &Finding, install_script: bool) -> bool {
    let malware = f
        .captures
        .get(ADVISORY_CAPTURE)
        .is_some_and(|id| id.trim().to_ascii_uppercase().starts_with("MAL-"));
    malware
        || install_script
        || f.captures
            .contains_key(crate::vuln_intel::KNOWN_EXPLOITED_CAPTURE)
        || f.detail.contains(SEVERITY_UNKNOWN_NOTE)
}

/// The sentence a lowered severity is recorded with (the reader's copy is finished by the
/// exporters).
fn lowered_sentence(from: &str, to: &str) -> String {
    format!("severity lowered from {from} to {to}: {LOWERED_BECAUSE}")
}

/// The sentences a row's detail carries about scope, kept to one set so a recheck never doubles
/// them. The detail is what the Dependencies sheet, the PDF's dependency section and the JSON
/// print for an advisory, so the scope and the severity it had are stated there.
const SCOPE_SENTENCES: [&str; 2] = [
    "Dependency scope: production.",
    "Dependency scope: development.",
];
const LOWERED_SENTENCE_START: &str = "Severity lowered from ";

/// Set when the pass added the period that ends the advisory's own text before its sentences.
const PERIOD_ADDED_CAPTURE: &str = "dep_detail_period_added";

/// Said of a development-only row that is NOT lowered only because the lockfile cannot confirm
/// the package runs no install script. Plain words: the row's detail is client text.
pub const NOT_LOWERED_SENTENCE: &str =
    "Not lowered: this repo's lockfile doesn't record install scripts.";

/// Drop the "Severity lowered from ..." sentence from a row's detail (a reviewer set the severity
/// by hand, so the sentence would no longer be true).
pub(crate) fn drop_lowered_sentence(f: &mut Finding) {
    if let Some(at) = f.detail.find(LOWERED_SENTENCE_START) {
        let tail = format!("{LOWERED_BECAUSE}.");
        if let Some(rel) = f.detail[at..].find(&tail) {
            cut(&mut f.detail, at, at + rel + tail.len());
        }
    }
}

/// Cut `[start, end)` out of `detail` along with the space that followed.
fn cut(detail: &mut String, start: usize, end: usize) {
    let mut end = end;
    if detail[end..].starts_with(' ') {
        end += 1;
    }
    let before = detail[..start].trim_end().to_string();
    let after = detail[end..].to_string();
    *detail = if after.is_empty() {
        before
    } else {
        format!("{before} {after}")
    };
}

fn write_scope_sentences(
    f: &mut Finding,
    scope: Scope,
    lowered: Option<(&str, &str)>,
    not_lowered: bool,
) {
    for sentence in SCOPE_SENTENCES {
        if let Some(at) = f.detail.find(sentence) {
            cut(&mut f.detail, at, at + sentence.len());
        }
    }
    if let Some(at) = f.detail.find(NOT_LOWERED_SENTENCE) {
        cut(&mut f.detail, at, at + NOT_LOWERED_SENTENCE.len());
    }
    drop_lowered_sentence(f);
    // A period this pass added to a detail that had none goes with the sentences.
    if f.captures.remove(PERIOD_ADDED_CAPTURE).is_some() && f.detail.ends_with('.') {
        f.detail.pop();
    }
    let mut add: Vec<String> = Vec::new();
    match scope {
        Scope::Production => add.push(SCOPE_SENTENCES[0].to_string()),
        Scope::Development => add.push(SCOPE_SENTENCES[1].to_string()),
        Scope::Unknown => {}
    }
    if let Some((from, to)) = lowered {
        add.push(format!(
            "{LOWERED_SENTENCE_START}{from} to {to}: {LOWERED_BECAUSE}."
        ));
    }
    if not_lowered {
        add.push(NOT_LOWERED_SENTENCE.to_string());
    }
    if add.is_empty() {
        return;
    }
    let sep = if f.detail.ends_with('.') {
        " "
    } else {
        f.captures
            .insert(PERIOD_ADDED_CAPTURE.to_string(), "true".to_string());
        ". "
    };
    f.detail = format!("{}{sep}{}", f.detail, add.join(" "));
}

/// Put `f.severity` back to what the advisory had, and forget the lowering.
fn restore_severity(f: &mut Finding) {
    if let Some(original) = f.captures.remove(ORIGINAL_SEVERITY_CAPTURE) {
        f.severity = original;
    }
    if let Some(notes) = f
        .captures
        .get_mut(crate::severity_bounds::SEVERITY_ADJUSTMENTS_CAPTURE)
    {
        let kept: Vec<&str> = notes
            .lines()
            .filter(|l| !(l.starts_with("severity lowered from ") && l.ends_with(LOWERED_BECAUSE)))
            .collect();
        *notes = kept.join("\n");
    }
    if f.captures
        .get(crate::severity_bounds::SEVERITY_ADJUSTMENTS_CAPTURE)
        .is_some_and(|n| n.is_empty())
    {
        f.captures
            .remove(crate::severity_bounds::SEVERITY_ADJUSTMENTS_CAPTURE);
    }
}

/// Record each dependency row's scope and lower a development-only advisory one level. `sources`
/// is each repo's name and inspected folder; a repo with no folder keeps what its rows already
/// say (a row never read gets `unknown`). Deterministic and repeatable. Returns whether any
/// severity changed (the review tree is rebuilt then, so a Fix carries the severity of its rows).
///
/// A lockfile or manifest read here and nested too deep to parse safely is named in the report's
/// not-read list (#990), once however many passes read it.
pub fn settle_dependency_scopes(
    report: &mut crate::onboard::ScanReport,
    sources: &[(String, PathBuf)],
) -> bool {
    let mut indexes: BTreeMap<(String, String), Option<Index>> = BTreeMap::new();
    let mut too_deep: BTreeSet<(String, String)> = BTreeSet::new();
    let mut changed = false;
    for f in report.findings.iter_mut() {
        if f.rule_id != DEP_AUDIT_RULE_ID || crate::engine_discard::is_discarded(f) {
            continue;
        }
        let stored = f
            .captures
            .get(SCOPE_CAPTURE)
            .and_then(|s| Scope::from_word(s));
        let flag = |f: &Finding, key: &str| f.captures.get(key).map(String::as_str) == Some("true");
        let fresh = coordinate(f).and_then(|(name, version)| {
            let index = indexes
                .entry((f.repo.clone(), f.path.clone()))
                .or_insert_with(|| {
                    let (repo, dir) = sources.iter().find(|(repo, _)| *repo == f.repo)?;
                    let mut refused = Vec::new();
                    let index = read_index(dir, &f.path, &mut refused);
                    too_deep.extend(refused.into_iter().map(|path| (repo.clone(), path)));
                    index
                });
            index.as_ref().map(|i| i.lookup(&name, &version))
        });
        // What was just read wins, unknown included: a row an earlier read lowered goes back to
        // full severity when the files no longer prove it. The stored facts stand only when
        // nothing could be read at all (no lockfile and no manifest in the folder).
        let (scope, install_script, install_checked) = match fresh {
            Some(x) => (x.scope, x.install_script, x.install_checked),
            None => (
                stored.unwrap_or(Scope::Unknown),
                flag(f, INSTALL_SCRIPT_CAPTURE),
                flag(f, INSTALL_CHECKED_CAPTURE),
            ),
        };

        f.captures
            .insert(SCOPE_CAPTURE.to_string(), scope.word().to_string());
        for (key, on) in [
            (INSTALL_SCRIPT_CAPTURE, install_script),
            (INSTALL_CHECKED_CAPTURE, install_checked),
        ] {
            if on {
                f.captures.insert(key.to_string(), "true".to_string());
            } else {
                f.captures.remove(key);
            }
        }
        let base = f
            .captures
            .get(ORIGINAL_SEVERITY_CAPTURE)
            .cloned()
            .unwrap_or_else(|| f.severity.clone());
        let development = scope == Scope::Development && !never_lowered(f, install_script);
        let target = if development && install_checked {
            lowered_one_level(&base).to_string()
        } else {
            base.clone()
        };
        // Said only of a row that would have been lowered but for the lockfile.
        let not_lowered =
            development && !install_checked && lowered_one_level(&base) != base.as_str();
        if target == base {
            // Nothing to lower now; a row lowered by an earlier pass goes back.
            if f.captures.contains_key(ORIGINAL_SEVERITY_CAPTURE) {
                restore_severity(f);
                changed = true;
            }
        } else {
            if f.severity != target {
                changed = true;
            }
            f.captures
                .insert(ORIGINAL_SEVERITY_CAPTURE.to_string(), base.clone());
            f.severity.clone_from(&target);
            crate::severity_bounds::record_adjustment(f, &lowered_sentence(&base, &target));
        }
        let lowered = (target != base).then_some((base.as_str(), target.as_str()));
        write_scope_sentences(f, scope, lowered, not_lowered);
    }
    for (repo, path) in too_deep {
        let bytes = sources
            .iter()
            .find(|(name, _)| *name == repo)
            .and_then(|(_, dir)| std::fs::metadata(dir.join(&path)).ok())
            .map(|m| m.len());
        report.ledger.record_too_deep_read(&repo, &path, bytes);
    }
    if changed {
        report.attach_tree();
    }
    changed
}

mod lockfiles;

#[cfg(test)]
mod tests;
