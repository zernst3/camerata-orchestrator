//! Names that a tool sets by itself. They are fixed names of that tool, so each list is short and
//! has its source. A name that a person sets as well, such as `GITHUB_TOKEN`, stands in none.
//!
//! A tool sets its names only for the code it runs. So a name counts only where the files show
//! that: a missing `GITHUB_SHA` in an app that runs on another host is a fault like any other.

use std::collections::{BTreeMap, BTreeSet};

use super::programs::{is_compose, is_dockerfile, is_host, joined, Programs, VERCEL_PACKAGES};
use crate::client_server::server::packages::Packages;
use crate::client_server::syntax::is_ecma;
use crate::ends_shared::holds_word;
use crate::extract::resolver::directory_of;
use crate::model_calls::skipped;

/// What a name of a script may hold beside letters and digits.
const OF_SCRIPT_NAME: &[char] = &['-', '_'];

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

/// What the system, the shell or a terminal sets for every program: no app asks a person for it.
const OF_SYSTEM: &[&str] = &[
    "APPDATA",
    "COLORTERM",
    "COLUMNS",
    "COMPUTERNAME",
    "COMSPEC",
    "CONDA_PREFIX",
    "DISPLAY",
    "EDITOR",
    "FORCE_COLOR",
    "HOME",
    "HOMEDRIVE",
    "HOMEPATH",
    "HOSTNAME",
    "INIT_CWD",
    "KUBERNETES_SERVICE_HOST",
    "LANG",
    "LC_ALL",
    "LINES",
    "LOCALAPPDATA",
    "LOGNAME",
    "NO_COLOR",
    "PAGER",
    "PATH",
    "PATHEXT",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "PWD",
    "PYTEST_CURRENT_TEST",
    "PYTHONPATH",
    "SHELL",
    "SSH_AGENT_PID",
    "SSH_ASKPASS",
    "SSH_AUTH_SOCK",
    "SSH_CLIENT",
    "SSH_CONNECTION",
    "SSH_ORIGINAL_COMMAND",
    "SSH_TTY",
    "SYSTEMROOT",
    "TEMP",
    "TERM",
    "TERM_PROGRAM",
    "TMP",
    "TMPDIR",
    "TZ",
    "USER",
    "USERNAME",
    "USERPROFILE",
    "VIRTUAL_ENV",
    "VISUAL",
    "WAYLAND_DISPLAY",
    "WINDIR",
];

/// Whether the system sets `name`.
pub(super) fn of_system(name: &str) -> bool {
    let has_start = |start| name.starts_with(start);
    OF_SYSTEM.contains(&name) || has_start("XDG_")
}

/// Packages that build with Vite, itself among them.
const ON_VITE: [&str; 4] = ["@sveltejs/kit", "astro", "nuxt", "vite"];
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
        let (mut vite, mut vercel) = (using(&ON_VITE), using(&VERCEL_PACKAGES));
        let own = || files.iter().filter(|(path, _)| !skipped(path));
        for (path, _) in own() {
            let folder = directory_of(path).to_string();
            match path.rsplit('/').next() {
                Some("vercel.json") => vercel.insert(folder),
                Some(file) if file.starts_with("vite.config.") => vite.insert(folder),
                _ => false,
            };
        }
        vercel.retain(|folder| !programs.run_elsewhere(folder));

        let is_workflow = |path: &str| path.starts_with(".github/workflows/");
        let workflows: Vec<&str> = own()
            .filter(|(path, _)| is_workflow(path))
            .map(|(_, text)| text.as_str())
            .collect();
        // What else may start something, and code, which may do so too.
        let others: Vec<(&str, &str)> = own()
            .filter(|(path, text)| !is_workflow(path) && may_start(path, text))
            .map(|(path, text)| (path.as_str(), text.as_str()))
            .collect();
        let code: Vec<(&str, &str)> = own()
            .filter(|(path, _)| is_ecma(path))
            .map(|(path, text)| (path.as_str(), text.as_str()))
            .collect();
        let scripts = scripts(files);
        let every = || {
            scripts
                .iter()
                .flat_map(|(name, all)| all.iter().map(move |s| (name, s)))
        };

        let mut by_others = BTreeSet::new();
        for (path, text) in &others {
            by_others.extend(named(directory_of(path), text));
        }
        let mut in_workflow = BTreeSet::new();
        for text in &workflows {
            for command in text.lines().flat_map(commands) {
                in_workflow.extend(starts("", &command));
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
        let quoted = |text: &str, name: &str| {
            [
                format!("'{name}'"),
                format!("\"{name}\""),
                format!("run {name}"),
            ]
            .iter()
            .any(|form| text.contains(form.as_str()))
        };
        // Whether only a workflow starts the script.
        let is_run = |name: &str| {
            run.contains(name)
                && scripts.get(name).is_some_and(|all| all.len() == 1)
                && !starts_by_itself(name)
                && !others
                    .iter()
                    .any(|(_, text)| holds_word(text, name, OF_SCRIPT_NAME))
                && !code.iter().any(|(_, text)| quoted(text, name))
                && !every().any(|(other, (_, script))| {
                    other != name && holds_word(script, name, OF_SCRIPT_NAME)
                })
        };
        let (mut started, mut in_build) = (BTreeSet::new(), BTreeSet::new());
        for (name, (folder, script)) in every() {
            let all = named(folder, script);
            if is_run(name) {
                let direct = commands(script).into_iter();
                in_workflow.extend(direct.filter_map(|command| starts(folder, &command)));
            } else {
                by_others.extend(all.iter().cloned());
            }
            if matches!(name.as_str(), "build" | "vercel-build") {
                in_build.extend(all);
            } else {
                started.extend(all);
            }
        }
        // `import "./scripts/tag.js"`, or the path in a command.
        let is_loaded = |path: &str| {
            let stem = path.rsplit_once('.').map_or(path, |(stem, _)| stem);
            let file = stem.rsplit('/').next().unwrap_or(stem);
            let ends = ['\'', '"', '`', '.'].map(|end| format!("/{file}{end}"));
            let others = code.iter().filter(|(other, _)| *other != path);
            others
                .into_iter()
                .any(|(_, text)| ends.iter().any(|end| text.contains(end.as_str())))
        };
        in_workflow.retain(|path| !by_others.contains(path) && !is_loaded(path));
        by_others.retain(|path| !in_build.contains(path));
        started.extend(by_others);
        started.extend(workflows.iter().flat_map(|text| named("", text)));
        Tools {
            next: using(&["next"]),
            vite,
            vercel,
            in_workflow,
            started,
            in_build,
        }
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
        of_system(name)
            || (NEXT.contains(&name) && is_framed && (next || (vite && name == "NODE_ENV")))
            || (in_build && VITE.contains(&name) && is_framed && vite)
            || (VERCEL.contains(&name) && !is_started && self.vercel.contains(unit))
            || (GITHUB_ACTIONS.contains(&name) && !is_shared && self.in_workflow.contains(path))
    }
}

/// Whether the file at `path` may start a program: a file of a host, a script of the shell, or the
/// settings of a tool. Code is looked at apart.
fn may_start(path: &str, text: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    let ending = file.rsplit_once('.').map_or("", |(_, ending)| ending);
    let is_locked = file == "pnpm-lock.yaml";
    is_dockerfile(path)
        || is_compose(path)
        || is_host(path, text)
        || matches!(file, "Makefile" | "crontab" | "justfile" | "vercel.json")
        || (!is_locked
            && matches!(
                ending,
                "bash" | "bat" | "ps1" | "py" | "rb" | "service" | "sh" | "tf" | "yaml" | "yml"
            ))
}

/// Whether npm or a person starts the script, whatever a workflow does.
fn starts_by_itself(name: &str) -> bool {
    matches!(name, "dev" | "install" | "serve" | "start")
        || name.starts_with("pre")
        || name.starts_with("post")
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

/// Every word of `text` that may be the path of a file, as seen from the top of the repository. A
/// path in an image, such as `/app/a.js`, is taken without the folder it was copied to.
fn named(folder: &str, text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let signs = ['"', '\'', ',', '[', ']', '=', '(', ')', '`'];
    for word in text.split(|c: char| c.is_whitespace() || signs.contains(&c)) {
        if !word.contains('.') {
            continue;
        }
        let copied = word.strip_prefix('/').and_then(|w| w.split_once('/'));
        let word = copied.map_or(word, |(_, inner)| inner);
        found.extend(joined(folder, word));
        found.extend(joined("", word));
    }
    found
}
