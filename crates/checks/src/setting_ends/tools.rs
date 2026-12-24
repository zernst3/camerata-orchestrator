//! Names that a tool sets by itself. They are fixed names of that tool, so each list is short and
//! has its source. A name that a person sets as well, such as `GITHUB_TOKEN`, stands in none.
//!
//! A tool sets its names only for the code it runs. So a name counts only where the files show
//! that: a missing `GITHUB_SHA` in an app that runs on another host is a fault like any other.

use std::collections::{BTreeMap, BTreeSet};

use super::deployment::{is_compose, is_dockerfile, joined, Programs};
use crate::client_server::server::packages::Packages;
use crate::extract::resolver::directory_of;
use crate::model_calls::skipped;

/// <https://nextjs.org/docs/app/guides/environment-variables> and
/// <https://nextjs.org/docs/app/guides/instrumentation>, 2026-12-24. Vite sets the first one too.
const NEXT: [&str; 2] = ["NODE_ENV", "NEXT_RUNTIME"];

/// <https://vite.dev/guide/env-and-mode>, 2026-12-24. Only `import.meta.env` has them:
/// `process.env.BASE_URL` is a setting of the app.
const VITE: [&str; 5] = ["BASE_URL", "DEV", "MODE", "PROD", "SSR"];

/// <https://docs.github.com/en/actions/reference/workflows-and-actions/variables>, 2026-12-24.
/// Other hosts of builds set `CI` as well.
const GITHUB_ACTIONS: [&str; 7] = [
    "CI",
    "GITHUB_ACTIONS",
    "GITHUB_REF",
    "GITHUB_REF_NAME",
    "GITHUB_REPOSITORY",
    "GITHUB_RUN_ID",
    "GITHUB_SHA",
];

/// <https://vercel.com/docs/environment-variables/system-environment-variables>, 2026-12-24.
const VERCEL: [&str; 9] = [
    "VERCEL",
    "VERCEL_BRANCH_URL",
    "VERCEL_ENV",
    "VERCEL_GIT_COMMIT_REF",
    "VERCEL_GIT_COMMIT_SHA",
    "VERCEL_PROJECT_PRODUCTION_URL",
    "VERCEL_REGION",
    "VERCEL_TARGET_ENV",
    "VERCEL_URL",
];

/// Packages that build with Vite, itself among them.
const ON_VITE: [&str; 4] = ["@sveltejs/kit", "astro", "nuxt", "vite"];
const VERCEL_ADAPTERS: [&str; 2] = ["@astrojs/vercel", "@sveltejs/adapter-vercel"];
/// The files of other places where an app may run.
const OTHER_HOSTS: [&str; 12] = [
    "Procfile",
    "app.yaml",
    "fly.toml",
    "netlify.toml",
    "railway.json",
    "railway.toml",
    "render.yaml",
    "serverless.yml",
    "wrangler.json",
    "wrangler.jsonc",
    "wrangler.toml",
    "ecosystem.config.js",
];
/// What starts a file of JavaScript or TypeScript.
const RUNNERS: [&str; 5] = ["bun", "deno", "node", "ts-node", "tsx"];

/// Which tool runs which code, as far as the files show it.
pub(super) struct Tools {
    next: BTreeSet<String>,
    vite: BTreeSet<String>,
    vercel: BTreeSet<String>,
    /// Files that a workflow of GitHub starts, and nothing else.
    in_workflow: BTreeSet<String>,
    /// Files that some command names. No framework runs them, and no host of an app.
    started: BTreeSet<String>,
    /// Files that the build names: a host runs them, a framework doesn't.
    in_build: BTreeSet<String>,
}

impl Tools {
    pub(super) fn read(
        files: &[(String, String)],
        packages: &Packages,
        programs: &Programs<'_>,
    ) -> Self {
        let using = |names: &[&str]| -> BTreeSet<String> {
            let all = packages.all().iter();
            all.filter(|p| names.iter().any(|n| p.uses.contains(*n)))
                .map(|p| p.folder.clone())
                .collect()
        };
        let mut tools = Tools {
            next: using(&["next"]),
            vite: using(&ON_VITE),
            vercel: using(&VERCEL_ADAPTERS),
            in_workflow: BTreeSet::new(),
            started: BTreeSet::new(),
            in_build: BTreeSet::new(),
        };
        let mut elsewhere: BTreeSet<String> = programs.keys().cloned().collect();
        let mut workflows = Vec::new();
        // Files that something else than a workflow starts.
        let mut by_others = BTreeSet::new();
        for (path, text) in files.iter().filter(|(path, _)| !skipped(path)) {
            let folder = directory_of(path);
            let file = path.rsplit('/').next().unwrap_or(path);
            if file.starts_with("vite.config.") {
                tools.vite.insert(folder.to_string());
            } else if file == "vercel.json" {
                tools.vercel.insert(folder.to_string());
            } else if OTHER_HOSTS.contains(&file) || is_dockerfile(file) || is_compose(file) {
                if !is_compose(file) {
                    elsewhere.insert(folder.to_string());
                }
                by_others.extend(named(folder, text));
            } else if path.starts_with(".github/workflows/") {
                workflows.push(text);
            }
        }
        tools.vercel.retain(|folder| !elsewhere.contains(folder));

        let scripts = scripts(files);
        for text in &workflows {
            tools.started.extend(named("", text));
            for command in text.lines().flat_map(commands) {
                tools.in_workflow.extend(starts("", &command));
            }
        }
        let run: BTreeSet<&str> = workflows
            .iter()
            .flat_map(|text| text.lines().flat_map(commands))
            .filter_map(|command| match command.as_slice() {
                ["npm" | "pnpm" | "yarn" | "bun", "run", name, ..] => Some(*name),
                _ => None,
            })
            .collect();
        for (name, of_name) in &scripts {
            let is_app = matches!(name.as_str(), "dev" | "preview" | "serve" | "start");
            let is_run = run.contains(name.as_str()) && !is_app && of_name.len() == 1;
            for (folder, script) in of_name {
                let all = named(folder, script);
                if is_run {
                    let direct = commands(script).into_iter();
                    let direct = direct.filter_map(|command| starts(folder, &command));
                    tools.in_workflow.extend(direct);
                } else {
                    by_others.extend(all.iter().cloned());
                }
                if matches!(name.as_str(), "build" | "vercel-build") {
                    tools.in_build.extend(all);
                } else {
                    tools.started.extend(all);
                }
            }
        }
        tools.in_workflow.retain(|path| !by_others.contains(path));
        tools.started.extend(
            by_others
                .into_iter()
                .filter(|path| !tools.in_build.contains(path)),
        );
        tools
    }

    /// Whether a tool sets `name` for the file at `path` of the package `unit`. `in_build` is true
    /// for `import.meta.env`, and `is_shared` when other code can take something from the file.
    pub(super) fn set(
        &self,
        name: &str,
        in_build: bool,
        (path, unit): (&str, &str),
        is_shared: bool,
    ) -> bool {
        let is_started = self.started.contains(path);
        let is_framed = !is_started && !self.in_build.contains(path);
        let (next, vite) = (self.next.contains(unit), self.vite.contains(unit));
        (NEXT.contains(&name) && is_framed && (next || (vite && name == "NODE_ENV")))
            || (in_build && VITE.contains(&name) && is_framed && vite)
            || (VERCEL.contains(&name) && !is_started && self.vercel.contains(unit))
            || (GITHUB_ACTIONS.contains(&name) && !is_shared && self.in_workflow.contains(path))
    }
}

/// The scripts of all packages by their names, each with the folder of its package.
fn scripts(files: &[(String, String)]) -> BTreeMap<String, Vec<(String, String)>> {
    let mut found: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for (path, text) in files {
        if skipped(path) || !(path == "package.json" || path.ends_with("/package.json")) {
            continue;
        }
        let json = serde_json::from_str::<serde_json::Value>(text).unwrap_or_default();
        let scripts = json.get("scripts").and_then(|s| s.as_object());
        for (name, script) in scripts.into_iter().flatten() {
            if let Some(script) = script.as_str() {
                let of_name = found.entry(name.clone()).or_default();
                of_name.push((directory_of(path).to_string(), script.to_string()));
            }
        }
    }
    found
}

/// The commands of one line, each in its words.
fn commands(line: &str) -> Vec<Vec<&str>> {
    let line = line.trim();
    if line.starts_with('#') {
        return Vec::new();
    }
    let line = line.strip_prefix("- ").unwrap_or(line).trim();
    let line = line.strip_prefix("run:").unwrap_or(line).trim();
    line.trim_matches(['"', '\''])
        .split(['&', ';', '|'])
        .map(|command| command.split_whitespace().collect())
        .collect()
}

/// The file that `command` starts, as seen from the top of the repository. A flag with a value of
/// its own hides it.
fn starts(folder: &str, command: &[&str]) -> Option<String> {
    let command = command.strip_prefix(&["npx"]).unwrap_or(command);
    let (runner, rest) = command.split_first()?;
    let mut rest = rest
        .iter()
        .filter(|word| !word.starts_with('-') && **word != "run");
    RUNNERS
        .contains(runner)
        .then(|| joined(folder, rest.next()?))?
}

/// Every word of `text` that may be the path of a file, as seen from the top of the repository.
fn named(folder: &str, text: &str) -> Vec<String> {
    text.split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | '[' | ']' | '='))
        .filter(|word| word.contains('.'))
        .filter_map(|word| joined(folder, word))
        .collect()
}
