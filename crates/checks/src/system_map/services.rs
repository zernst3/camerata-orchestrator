//! The services of a repository: the programs that are built and run on their own.
//!
//! A folder is a service when its own files say that it runs:
//!
//! - its `package.json` depends on a framework that serves something ([`RUNS_JS`]), builds a single
//!   page app or has a `start` script;
//! - its `requirements.txt`, `pyproject.toml` or `Pipfile` names a framework or a worker
//!   ([`RUNS_PYTHON`]);
//! - it holds a `Dockerfile` beside one of those files.
//!
//! A folder with a package file and none of this is a shared package: its files belong to no
//! service, because several may use them. A repository where no folder says it runs, or one, is one
//! service: every file belongs to it.

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::system_map::{CodeSpot, NotDeterminedReason, Service, ServiceId};

use super::build::{Builder, Gap};
use crate::model_calls::skipped;

/// Packages that make a folder a program: servers, full stack frameworks and workers.
const RUNS_JS: &[&str] = &[
    "next",
    "nuxt",
    "astro",
    "@sveltejs/kit",
    "@remix-run/serve",
    "@remix-run/node",
    "@react-router/serve",
    "@react-router/node",
    "@solidjs/start",
    "@tanstack/react-start",
    "gatsby",
    "vite",
    "react-scripts",
    "@angular/core",
    "expo",
    "express",
    "fastify",
    "koa",
    "hono",
    "@nestjs/core",
    "@hapi/hapi",
    "nitropack",
    "wrangler",
    "firebase-functions",
    "electron",
];

/// Python packages that make a folder a program.
const RUNS_PYTHON: &[&str] = &[
    "fastapi",
    "flask",
    "django",
    "starlette",
    "sanic",
    "aiohttp",
    "tornado",
    "litestar",
    "uvicorn",
    "gunicorn",
    "celery",
    "rq",
    "dramatiq",
    "streamlit",
    "gradio",
];

/// What a package file says about its folder.
#[derive(Debug, Default)]
pub(super) struct Manifest {
    /// Its path.
    pub path: String,
    pub name: Option<String>,
    /// Every package it depends on, in lower case, with the line that names it.
    pub depends_on: BTreeMap<String, u32>,
    has_start: bool,
    /// It only holds the packages of a workspace together.
    is_workspace: bool,
    pub python: bool,
    /// It could not be read, so what it says is not known.
    damaged: bool,
}

impl Manifest {
    pub(super) fn has(&self, package: &str) -> bool {
        self.depends_on.contains_key(package)
    }

    fn runs(&self) -> bool {
        let table = if self.python { RUNS_PYTHON } else { RUNS_JS };
        table.iter().any(|p| self.has(p)) || (self.has_start && !self.is_workspace)
    }
}

/// The package files of a repository and the services they make.
pub(super) struct Services {
    services: Vec<Service>,
    /// The service of each service folder.
    by_root: BTreeMap<String, ServiceId>,
    /// Folders with a package file that are no service.
    shared: BTreeSet<String>,
    /// The package files of each folder.
    manifests: BTreeMap<String, Vec<Manifest>>,
}

impl Services {
    pub(super) fn read(repository: &str, files: &[(String, String)]) -> Self {
        let mut manifests: BTreeMap<String, Vec<Manifest>> = BTreeMap::new();
        let mut docker: BTreeSet<&str> = BTreeSet::new();
        let mut workspace_file = false;
        for (path, text) in files {
            if skipped(path) {
                continue;
            }
            let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
            match name {
                "Dockerfile" => {
                    docker.insert(folder);
                }
                "pnpm-workspace.yaml" if folder.is_empty() => workspace_file = true,
                _ => {}
            }
            if let Some(manifest) = manifest(path, name, text) {
                manifests
                    .entry(folder.to_string())
                    .or_default()
                    .push(manifest);
            }
        }
        if let Some(root) = manifests.get_mut("") {
            for manifest in root {
                manifest.is_workspace |= workspace_file;
            }
        }
        let runs: Vec<&String> = manifests
            .iter()
            .filter(|(folder, all)| {
                all.iter().any(Manifest::runs)
                    || (docker.contains(folder.as_str()) && !all.iter().any(|m| m.is_workspace))
            })
            .map(|(folder, _)| folder)
            .collect();
        let mut services = Vec::new();
        let mut by_root = BTreeMap::new();
        for root in &runs {
            // The package file that says it runs, else the first.
            let all = &manifests[*root];
            let of = all.iter().find(|m| m.runs()).or_else(|| all.first());
            let service = Service {
                id: ServiceId::derive(repository, root),
                repository: repository.to_string(),
                name: of
                    .and_then(|m| m.name.clone())
                    .unwrap_or_else(|| last_segment(root, repository)),
                root: (*root).clone(),
                at: of.map(|m| CodeSpot::new(&m.path, 1)),
            };
            by_root.insert((*root).clone(), service.id.clone());
            services.push(service);
        }
        if services.is_empty() && !files.is_empty() {
            let id = ServiceId::derive(repository, "");
            by_root.insert(String::new(), id.clone());
            services.push(Service {
                id,
                repository: repository.to_string(),
                name: last_segment("", repository),
                root: String::new(),
                at: None,
            });
        }
        let shared = manifests
            .keys()
            .filter(|folder| !by_root.contains_key(*folder))
            .cloned()
            .collect();
        Services {
            services,
            by_root,
            shared,
            manifests,
        }
    }

    /// The service whose code the file is, or `None` for code that no single service owns.
    pub(super) fn of(&self, path: &str) -> Option<ServiceId> {
        if let [only] = self.services.as_slice() {
            return Some(only.id.clone());
        }
        for folder in folders_above(path) {
            if let Some(id) = self.by_root.get(folder) {
                return Some(id.clone());
            }
            if self.shared.contains(folder) {
                return None;
            }
        }
        None
    }

    /// The folder of the nearest package file above `path`, empty without one. This is where a part
    /// is made as far as its id goes: unlike [`Self::of`] it stays the same when another service
    /// is added to the repository.
    pub(super) fn folder_of<'p>(&self, path: &'p str) -> &'p str {
        folders_above(path)
            .find(|folder| self.manifests.contains_key(*folder))
            .unwrap_or("")
    }

    /// The folders above `path` with a `package.json`, each with that file. The nearest comes first.
    pub(super) fn js_packages_of<'s>(
        &'s self,
        path: &'s str,
    ) -> impl Iterator<Item = (&'s str, &'s Manifest)> {
        folders_above(path).filter_map(|folder| {
            let (key, all) = self.manifests.get_key_value(folder)?;
            let manifest = all.iter().find(|m| !m.python)?;
            Some((key.as_str(), manifest))
        })
    }

    /// Say which package files could not be read: each may have named a service.
    pub(super) fn say_damaged(&self, map: &mut Builder) {
        for manifest in self.manifests().filter(|m| m.damaged) {
            map.gap(Gap {
                service: self.of(&manifest.path),
                at: Some(CodeSpot::new(&manifest.path, 1)),
                ..Gap::new(NotDeterminedReason::FileNotRead)
            });
        }
    }

    /// Every package file.
    pub(super) fn manifests(&self) -> impl Iterator<Item = &Manifest> {
        self.manifests.values().flatten()
    }

    pub(super) fn into_list(self) -> Vec<Service> {
        self.services
    }
}

/// The folders that hold `path`, the nearest first and the root (`""`) last.
pub(super) fn folders_above(path: &str) -> impl Iterator<Item = &str> {
    let first = path.rsplit_once('/').map_or("", |(folder, _)| folder);
    std::iter::successors(Some(first), |folder| {
        (!folder.is_empty()).then(|| folder.rsplit_once('/').map_or("", |(above, _)| above))
    })
}

fn last_segment(root: &str, repository: &str) -> String {
    let of = if root.is_empty() { repository } else { root };
    of.rsplit('/').next().unwrap_or(of).to_string()
}

fn manifest(path: &str, name: &str, text: &str) -> Option<Manifest> {
    let mut out = match name {
        "package.json" => package_json(text),
        "pyproject.toml" | "Pipfile" => python_toml(text),
        _ if name.starts_with("requirements") && name.ends_with(".txt") => requirements(text),
        _ => return None,
    };
    out.path = path.to_string();
    Some(out)
}

fn package_json(text: &str) -> Manifest {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(text) else {
        return Manifest {
            damaged: !text.trim().is_empty(),
            ..Manifest::default()
        };
    };
    // Development tools count too: `vite` and `react-scripts` stand there.
    let mut depends_on = BTreeMap::new();
    for list in ["dependencies", "devDependencies"] {
        for name in json
            .get(list)
            .and_then(|l| l.as_object())
            .into_iter()
            .flatten()
        {
            depends_on.insert(name.0.to_lowercase(), 0);
        }
    }
    // `"dependencies": { "next": "15" }` may stand on one line.
    lines_of(text, &mut depends_on, |line| {
        let quoted = line.split('"').skip(1).step_by(2);
        quoted.map(str::to_lowercase).collect()
    });
    let start = json.get("scripts").and_then(|s| s.get("start"));
    Manifest {
        name: json
            .get("name")
            .and_then(|n| n.as_str())
            .filter(|n| !n.trim().is_empty())
            .map(str::to_string),
        depends_on,
        has_start: start.is_some(),
        is_workspace: json.get("workspaces").is_some(),
        ..Manifest::default()
    }
}

fn python_toml(text: &str) -> Manifest {
    let mut out = Manifest {
        python: true,
        ..Manifest::default()
    };
    let Ok(table) = crate::extract::nesting::toml_guard::parse_table(text) else {
        out.damaged = true;
        return out;
    };
    let at = |path: &[&str]| -> Option<&toml::Value> {
        let (first, rest) = path.split_first()?;
        rest.iter()
            .try_fold(table.get(*first)?, |v, key| v.get(*key))
    };
    out.name = at(&["project", "name"])
        .or_else(|| at(&["tool", "poetry", "name"]))
        .and_then(|n| n.as_str())
        .map(str::to_string);
    for listed in at(&["project", "dependencies"])
        .and_then(|d| d.as_array())
        .into_iter()
        .flatten()
        .filter_map(|d| d.as_str())
    {
        out.depends_on.insert(python_name(listed), 0);
    }
    for named in [at(&["tool", "poetry", "dependencies"]), at(&["packages"])] {
        for (name, _) in named.and_then(|d| d.as_table()).into_iter().flatten() {
            out.depends_on.insert(python_name(name), 0);
        }
    }
    lines_of(text, &mut out.depends_on, |line| {
        // `dependencies = ["django", "celery"]` as well as `django = "5"`.
        let parts = line.split(['"', '\'']).map(str::trim);
        parts.map(python_name).collect()
    });
    out
}

fn requirements(text: &str) -> Manifest {
    let mut depends_on = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if !line.is_empty() && !line.starts_with(['#', '-']) {
            depends_on.insert(python_name(line), 0);
        }
    }
    lines_of(text, &mut depends_on, |line| vec![python_name(line.trim())]);
    Manifest {
        depends_on,
        python: true,
        ..Manifest::default()
    }
}

/// The name in `Flask-SQLAlchemy[async]>=3`: lower case, up to the first sign that ends a name,
/// with `_` and `.` as `-`.
fn python_name(text: &str) -> String {
    text.chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .map(|c| match c {
            '_' | '.' => '-',
            c => c.to_ascii_lowercase(),
        })
        .collect()
}

/// Fill in the first line that names each package. One that no line names gets line 1.
fn lines_of(
    text: &str,
    packages: &mut BTreeMap<String, u32>,
    names_on: impl Fn(&str) -> Vec<String>,
) {
    for (i, line) in text.lines().enumerate() {
        for name in names_on(line) {
            if let Some(at) = packages.get_mut(&name).filter(|at| **at == 0) {
                *at = u32::try_from(i + 1).unwrap_or(u32::MAX);
            }
        }
    }
    for at in packages.values_mut().filter(|at| **at == 0) {
        *at = 1;
    }
}
