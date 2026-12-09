//! The packages of a repository, for the runtime decision: each `package.json` folder, with
//! whether it has an app router and whether it is a single-page app (#786).
//!
//! A file belongs to the package of the nearest `package.json` above it; a file with none above
//! it belongs to the repository root. Vendored and built folders never make a package.

use std::collections::BTreeMap;

use crate::ai_app::patterns::{skipped_path, JS_TS_GLOBS};
use crate::arch_checker::matches_any_glob;
use crate::extract::paths::is_test_path;

/// Build tools that make a package a single-page app when no server framework is beside them.
const SPA_BUILDERS: &[&str] = &["vite", "react-scripts"];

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
];

/// The dependency lists of a `package.json` that name what the package builds with.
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
    /// Its `package.json` builds with Vite or Create React App and lists no server framework.
    /// A `package.json` that cannot be read is not a single-page app.
    pub single_page_app: bool,
}

impl Package {
    /// A package at `root` with no app router that is not a single-page app.
    pub fn plain(root: &str) -> Self {
        Package {
            root: root.to_string(),
            app_router: false,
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
        let mut by_root = BTreeMap::new();
        by_root.insert(String::new(), Package::plain(""));
        for (path, content) in files {
            if skipped_path(path) {
                continue;
            }
            let Some(root) = manifest_root(path) else {
                continue;
            };
            let mut package = Package::plain(root);
            package.single_page_app = is_single_page_app(content);
            by_root.insert(root.to_string(), package);
        }
        let mut packages = Packages { by_root };
        let routers: Vec<String> = files
            .iter()
            .filter(|(path, _)| matches_any_glob(JS_TS_GLOBS, path))
            .filter(|(path, _)| !skipped_path(path) && is_app_router_file(path))
            .map(|(path, _)| packages.of(path).root.clone())
            .collect();
        for root in routers {
            if let Some(package) = packages.by_root.get_mut(&root) {
                package.app_router = true;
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

/// The folder of a `package.json` path: `Some("")` at the root, `None` for any other file.
fn manifest_root(path: &str) -> Option<&str> {
    if path == "package.json" {
        return Some("");
    }
    path.strip_suffix("/package.json")
}

/// Whether a `package.json` builds with a single-page app tool and lists no server framework.
fn is_single_page_app(manifest: &str) -> bool {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(manifest) else {
        return false;
    };
    let names: Vec<&str> = DEPENDENCY_LISTS
        .iter()
        .filter_map(|list| json.get(*list).and_then(|v| v.as_object()))
        .flat_map(|deps| deps.keys().map(String::as_str))
        .collect();
    names.iter().any(|n| SPA_BUILDERS.contains(n))
        && !names.iter().any(|n| SERVER_FRAMEWORKS.contains(n))
}

/// Whether `path` is an app router page or layout (`app/**/page.*`, `app/**/layout.*`).
pub(super) fn is_app_router_file(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let mut dirs: Vec<&str> = lower.split('/').collect();
    let file = dirs.pop().unwrap_or_default();
    let stem = file.split('.').next().unwrap_or_default();
    (stem == "page" || stem == "layout") && dirs.contains(&"app") && !is_test_path(path)
}
