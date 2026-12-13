//! The packages of a repository, for the runtime decision: each `package.json` folder, with
//! whether it has an app router, whether an app router package depends on it and whether it is
//! a single-page app (#786).
//!
//! A file belongs to the package of the nearest `package.json` above it; a file with none above
//! it belongs to the repository root. Vendored and built folders never make a package.
//!
//! A package is a single-page app only when the code shows all three: a build tool in
//! `dependencies` or `devDependencies` (`vite`, or `react-scripts`), the tool's HTML entry
//! (`<root>/index.html` for Vite, `<root>/public/index.html` for Create React App) and no server
//! framework in any dependency list. A Vite plugin, a library built in Vite's library mode or a
//! Node package that uses Vite only for its tests has no HTML entry, so its `src/` is not read as
//! browser code (EM ruling on PR 908).

use std::collections::{BTreeMap, BTreeSet};

use crate::ai_app::patterns::{skipped_path, JS_TS_GLOBS};
use crate::arch_checker::matches_any_glob;
use crate::extract::paths::is_test_path;

/// Build tools that make a package a single-page app when their HTML entry is there and no
/// server framework is beside them: the tool, and its entry relative to the package root.
const SPA_BUILDERS: &[(&str, &str)] = &[
    ("vite", "index.html"),
    ("react-scripts", "public/index.html"),
];

/// The dependency lists a build tool is read from. A tool only in `peerDependencies` or
/// `optionalDependencies` (a plugin, a library) does not build the package.
const BUILD_LISTS: &[&str] = &["dependencies", "devDependencies"];

/// Dependencies that put server code in a package, so its `src/` is not all browser code: full
/// stack frameworks, server frameworks and desktop shells whose main process runs in Node.
const SERVER_FRAMEWORKS: &[&str] = &[
    "next",
    "nuxt",
    "astro",
    "@sveltejs/kit",
    "@remix-run/dev",
    "@remix-run/node",
    "@remix-run/serve",
    "@remix-run/server-runtime",
    "@react-router/dev",
    "@react-router/node",
    "@react-router/serve",
    "@solidjs/start",
    "@tanstack/react-start",
    "@tanstack/start",
    "@builder.io/qwik-city",
    "@vitejs/plugin-rsc",
    "vike",
    "vite-plugin-ssr",
    "waku",
    "nitropack",
    "h3",
    "express",
    "fastify",
    "koa",
    "hono",
    "@hono/node-server",
    "@nestjs/core",
    "@hapi/hapi",
    "electron",
    // The EM ruling on PR 908 adds these.
    "wrangler",
    "@cloudflare/vite-plugin",
    "vinxi",
    "@hono/vite-dev-server",
    "vite-plugin-node",
    "@vercel/node",
    "firebase-functions",
    "@remix-run/express",
    "@react-router/express",
    "@analogjs/platform",
    "@angular/ssr",
];

/// The dependency lists of a `package.json` read for a server framework and for what the
/// package depends on.
const DEPENDENCY_LISTS: &[&str] = &[
    "dependencies",
    "devDependencies",
    "peerDependencies",
    "optionalDependencies",
];

/// One package: its folder and what it holds that changes how its paths read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    /// The folder of its `package.json`, relative to the repository root; empty for the root.
    pub root: String,
    /// It holds an app router page or layout (`app/**/page.*`, `app/**/layout.*`).
    pub app_router: bool,
    /// A package with an app router depends on it by its `name` (a workspace component
    /// package), so its components may be rendered as server components.
    pub app_router_dependency: bool,
    /// It is a single-page app (see the module): a build tool, its HTML entry and no server
    /// framework. A `package.json` that cannot be read is not a single-page app.
    pub single_page_app: bool,
}

impl Package {
    /// A package at `root` with no app router that is not a single-page app.
    pub fn plain(root: &str) -> Self {
        Package {
            root: root.to_string(),
            app_router: false,
            app_router_dependency: false,
            single_page_app: false,
        }
    }

    /// Whether `path` is under this package's `src/` folder.
    pub fn in_src(&self, path: &str) -> bool {
        let rest = if self.root.is_empty() {
            Some(path)
        } else {
            path.strip_prefix(self.root.as_str())
                .and_then(|r| r.strip_prefix('/'))
        };
        rest.is_some_and(|r| r.to_ascii_lowercase().starts_with("src/"))
    }
}

/// Every package of a repository.
pub(super) struct Packages {
    /// By root folder. The repository root (`""`) is always there.
    by_root: BTreeMap<String, Package>,
}

impl Packages {
    pub(super) fn new(files: &[(String, String)]) -> Self {
        let paths: BTreeSet<&str> = files.iter().map(|(path, _)| path.as_str()).collect();
        let mut by_root = BTreeMap::new();
        let mut manifests: BTreeMap<String, Manifest> = BTreeMap::new();
        by_root.insert(String::new(), Package::plain(""));
        for (path, content) in files {
            if skipped_path(path) {
                continue;
            }
            let Some(root) = manifest_root(path) else {
                continue;
            };
            let manifest = Manifest::read(content);
            let mut package = Package::plain(root);
            package.single_page_app = manifest.single_page_app(root, &paths);
            by_root.insert(root.to_string(), package);
            manifests.insert(root.to_string(), manifest);
        }
        let mut packages = Packages { by_root };
        let routers: Vec<String> = files
            .iter()
            .filter(|(path, _)| matches_any_glob(JS_TS_GLOBS, path))
            .filter(|(path, _)| !skipped_path(path) && is_app_router_file(path))
            .map(|(path, _)| packages.of(path).root.clone())
            .collect();
        for root in &routers {
            if let Some(package) = packages.by_root.get_mut(root) {
                package.app_router = true;
            }
        }
        let used_by_routers: BTreeSet<&str> = routers
            .iter()
            .filter_map(|root| manifests.get(root))
            .flat_map(|m| m.depends_on.iter().map(String::as_str))
            .collect();
        for (root, manifest) in &manifests {
            let used = manifest
                .name
                .as_deref()
                .is_some_and(|name| used_by_routers.contains(name));
            if let Some(package) = packages.by_root.get_mut(root) {
                package.app_router_dependency = used && !package.app_router;
            }
        }
        packages
    }

    /// The package `path` belongs to: the nearest `package.json` folder above it.
    pub(super) fn of(&self, path: &str) -> &Package {
        let mut dir = path;
        while let Some((parent, _)) = dir.rsplit_once('/') {
            if let Some(package) = self.by_root.get(parent) {
                return package;
            }
            dir = parent;
        }
        &self.by_root[""]
    }
}

/// The files outside JavaScript and TypeScript that decide the package of the files in `dirs`
/// (#945): in each folder above them, the repository root included, its `package.json` and the
/// HTML entry of each build tool in [`SPA_BUILDERS`]. `dirs` are the folders of the files read
/// (`""` for the root). The runtime decision reads nothing else that is not code, so a reader that
/// collects files by glob (`camerata-check`, the write-time gate) asks for these to read a file
/// as the full scan does. Sorted, each once; most do not exist, and the reader skips those.
pub fn decision_paths_above<'a>(dirs: impl IntoIterator<Item = &'a str>) -> BTreeSet<String> {
    let mut folders: BTreeSet<&str> = BTreeSet::new();
    for dir in dirs {
        folders.insert("");
        let mut at = dir;
        while !at.is_empty() && folders.insert(at) {
            at = at.rsplit_once('/').map_or("", |(parent, _)| parent);
        }
    }
    let names = std::iter::once("package.json").chain(SPA_BUILDERS.iter().map(|(_, entry)| *entry));
    folders
        .into_iter()
        .flat_map(|folder| {
            names.clone().map(move |name| {
                if folder.is_empty() {
                    name.to_string()
                } else {
                    format!("{folder}/{name}")
                }
            })
        })
        .collect()
}

/// The folder of a `package.json` path: `Some("")` at the root, `None` for any other file.
fn manifest_root(path: &str) -> Option<&str> {
    if path == "package.json" {
        return Some("");
    }
    path.strip_suffix("/package.json")
}

/// What the runtime decision reads from one `package.json`. One that cannot be read holds
/// nothing, so it is never a single-page app and names no dependency.
#[derive(Debug, Default)]
struct Manifest {
    name: Option<String>,
    /// Every name in any dependency list.
    depends_on: BTreeSet<String>,
    /// The names in `dependencies` and `devDependencies`.
    builds_with: BTreeSet<String>,
}

impl Manifest {
    fn read(text: &str) -> Self {
        let Ok(json) = serde_json::from_str::<serde_json::Value>(text) else {
            return Manifest::default();
        };
        let names = |lists: &[&str]| -> BTreeSet<String> {
            lists
                .iter()
                .filter_map(|list| json.get(*list).and_then(|v| v.as_object()))
                .flat_map(|deps| deps.keys().cloned())
                .collect()
        };
        Manifest {
            name: json
                .get("name")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            depends_on: names(DEPENDENCY_LISTS),
            builds_with: names(BUILD_LISTS),
        }
    }

    /// Whether the package at `root` is a single-page app: a build tool with its HTML entry in
    /// `paths`, and no server framework.
    fn single_page_app(&self, root: &str, paths: &BTreeSet<&str>) -> bool {
        let built = SPA_BUILDERS.iter().any(|(tool, entry)| {
            let entry = if root.is_empty() {
                (*entry).to_string()
            } else {
                format!("{root}/{entry}")
            };
            self.builds_with.contains(*tool) && paths.contains(entry.as_str())
        });
        built
            && !self
                .depends_on
                .iter()
                .any(|n| SERVER_FRAMEWORKS.contains(&n.as_str()))
    }
}

/// Whether `path` is an app router page or layout (`app/**/page.*`, `app/**/layout.*`).
pub(super) fn is_app_router_file(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let mut dirs: Vec<&str> = lower.split('/').collect();
    let file = dirs.pop().unwrap_or_default();
    let stem = file.split('.').next().unwrap_or_default();
    (stem == "page" || stem == "layout") && dirs.contains(&"app") && !is_test_path(path)
}
