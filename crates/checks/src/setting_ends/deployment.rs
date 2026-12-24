//! The settings that a compose file, `fly.toml` or a `Dockerfile` gives the app. Only names are
//! taken. A name counts for the package in whose own folder the program is built, only when every
//! program built there gets it, and only when a value stands there: `A: ${A}` hands on what somebody else has to set. Whatever else names a
//! setting only may set it ([`super::mentions`]).

use std::collections::{BTreeMap, BTreeSet};

use super::form::{Ends, Kind, Set, SettingName};
use crate::client_server::server::packages::Packages;
use crate::client_server::Place;
use crate::extract::resolver::directory_of;
use crate::model_calls::skipped;

/// A name and the line it stands on, from zero.
type Named<'t> = (&'t str, usize);

/// The settings one program gets: each name with its file and line.
type Gets<'f> = BTreeMap<&'f str, (&'f str, usize)>;

/// The programs that are built in each folder. One folder may hold several, which run other code
/// of it, so a name is set for the folder only when each of them gets it.
pub(super) type Programs<'f> = BTreeMap<String, Vec<Gets<'f>>>;

pub(super) fn is_compose(file: &str) -> bool {
    matches!(
        file,
        "docker-compose.yml" | "docker-compose.yaml" | "compose.yml" | "compose.yaml"
    )
}

pub(super) fn is_dockerfile(file: &str) -> bool {
    file == "Dockerfile"
        || (file.starts_with("Dockerfile.") && !file.ends_with(".dockerignore"))
        || file.ends_with(".Dockerfile")
}

/// What a program gets that the file at `path` gives `names`, and that is built by the whole of the
/// Dockerfile at `built_by`. One under another name gives nothing.
fn gets<'f>(
    files: &'f [(String, String)],
    path: &'f str,
    names: Vec<Named<'f>>,
    built_by: Option<&str>,
) -> Gets<'f> {
    let docker_file = built_by
        .filter(|at| at.rsplit('/').next() == Some("Dockerfile"))
        .and_then(|at| files.iter().find(|(path, _)| path == at));
    let mut gets = Gets::new();
    if let Some((path, text)) = docker_file {
        let names = docker(text).into_iter();
        gets.extend(names.map(|(name, line)| (name, (path.as_str(), line))));
    }
    gets.extend(names.into_iter().map(|(name, line)| (name, (path, line))));
    gets
}

pub(super) fn programs(files: &[(String, String)]) -> Programs<'_> {
    let mut programs = Programs::new();
    // Dockerfiles that a compose file or `fly.toml` names. Any other is a program by itself.
    let mut used = BTreeSet::new();
    for (path, text) in files.iter().filter(|(path, _)| !skipped(path)) {
        let folder = directory_of(path);
        let file = path.rsplit('/').next().unwrap_or(path);
        let mut add =
            |folder: &str, gets| programs.entry(folder.to_string()).or_default().push(gets);
        if is_compose(file) {
            let mut folders = BTreeSet::from([folder.to_string()]);
            let (services, all_read) = compose(text);
            for service in services {
                let context = service.context.and_then(|c| joined(folder, c));
                let Some(context) = context else {
                    // It has no program of its own, but may run the code of the folder.
                    let runs = service.mounts.iter().filter_map(|m| joined(folder, m));
                    runs.filter(|_| service.context.is_none())
                        .for_each(|runs| add(&runs, Gets::new()));
                    continue;
                };
                let name = service.dockerfile.unwrap_or("Dockerfile");
                let Some(built_by) = joined(&context, name) else {
                    continue;
                };
                let whole = service.target.is_none().then_some(built_by.as_str());
                let built_in = directory_of(&built_by).to_string();
                add(&built_in, gets(files, path, service.names, whole));
                // It may run the code of either folder.
                if context != built_in {
                    add(&context, Gets::new());
                }
                folders.insert(built_in);
                used.insert(built_by);
            }
            if !all_read {
                folders.iter().for_each(|f| add(f, Gets::new()));
            }
        } else if file == "fly.toml" {
            let fly = fly(text);
            let built_by = joined(folder, fly.dockerfile.unwrap_or("Dockerfile"));
            let whole = built_by.as_deref().filter(|_| !fly.builds_otherwise);
            add(folder, gets(files, path, fly.names, whole));
            used.extend(whole.map(str::to_string));
        }
    }
    for (path, _) in files.iter().filter(|(path, _)| !skipped(path)) {
        let file = path.rsplit('/').next().unwrap_or(path);
        if is_dockerfile(file) && !used.contains(path) {
            let of_folder = programs.entry(directory_of(path).to_string()).or_default();
            of_folder.push(gets(files, path, Vec::new(), Some(path)));
        }
    }
    programs
}

pub(super) fn read(programs: &Programs<'_>, packages: &Packages, ends: &mut Ends) {
    for (built_in, programs) in programs {
        // Another folder may hold another program: `db/Dockerfile`.
        let inside = format!("{built_in}/x");
        if packages.folder_of(inside.trim_start_matches('/')) != built_in {
            continue;
        }
        let Some((first, others)) = programs.split_first() else {
            continue;
        };
        for (name, (file, line)) in first {
            let Some(own) = SettingName::read(name) else {
                continue;
            };
            if !others.iter().all(|gets| gets.contains_key(name)) {
                continue;
            }
            let line = u32::try_from(line + 1).unwrap_or(u32::MAX);
            ends.sets.push(Set {
                name: own,
                kind: Kind::Deployment,
                unit: built_in.clone(),
                place: Place {
                    file: (*file).to_string(),
                    line,
                    end_line: line,
                },
            });
        }
    }
}

/// Whether `value` is one, and not only what comes from outside. `${A:-x}` has its own.
fn is_value(value: &str) -> bool {
    let value = value.split(" #").next().unwrap_or_default().trim();
    let value = value.trim_matches(['"', '\'']);
    let has_own = value
        .split_once(":-")
        .is_some_and(|(_, own)| !own.starts_with('}') && !own.starts_with('$'));
    !value.is_empty() && !value.starts_with('#') && (!value.contains('$') || has_own)
}

#[derive(Default)]
struct Service<'t> {
    context: Option<&'t str>,
    dockerfile: Option<&'t str>,
    target: Option<&'t str>,
    /// Folders of the repository that it sees while it runs.
    mounts: Vec<&'t str>,
    names: Vec<Named<'t>>,
}

/// The services of a compose file, and whether what each one builds could be read. Read by lines:
/// what stands in braces or is taken from another place is not.
fn compose(text: &str) -> (Vec<Service<'_>>, bool) {
    let mut services: Vec<Service<'_>> = Vec::new();
    let mut all_read = true;
    // The keys around the line, each with its depth.
    let mut around: Vec<(usize, &str)> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let inner = line.trim();
        if inner.is_empty() || inner.starts_with('#') {
            continue;
        }
        let depth = line.len() - line.trim_start().len();
        let entry = inner.strip_prefix("- ").map(str::trim);
        // A list may stand as deep as its key.
        around.retain(|(d, _)| *d < depth || (entry.is_some() && *d == depth));
        let keys: Vec<&str> = around.iter().map(|(_, key)| *key).collect();
        if let Some(entry) = entry {
            let entry = entry.split(" #").next().unwrap_or(entry).trim();
            let entry = entry.trim_matches(['"', '\'']);
            match (keys.as_slice(), services.last_mut()) {
                (["services", _, "environment"], Some(service)) => {
                    let pair = entry.split_once('=');
                    if let Some((name, _)) = pair.filter(|(_, value)| is_value(value)) {
                        service.names.push((name, i));
                    }
                }
                (["services", _, "volumes"], Some(service)) if entry.starts_with('.') => {
                    service.mounts.extend(entry.split(':').next());
                }
                _ => {}
            }
            continue;
        }
        let Some((key, value)) = inner.split_once(':') else {
            continue;
        };
        let value = value.split(" #").next().unwrap_or_default().trim();
        let key = key.trim_matches(['"', '\'']);
        let written = value.trim_matches(['"', '\'']);
        let is_elsewhere = written.contains(['$', '{', '*']);
        match (keys.as_slice(), services.last_mut()) {
            (["services"], _) => {
                all_read &= value.is_empty() || value.starts_with('&');
                services.push(Service::default());
            }
            (["services", _], _) if matches!(key, "<<" | "extends") => all_read = false,
            (["services", _], _) if key == "build" && is_elsewhere => all_read = false,
            (["services", _, "build"], _) if is_elsewhere || key == "<<" => all_read = false,
            (["services", _], Some(service)) if key == "build" && !value.is_empty() => {
                service.context = Some(written);
            }
            (["services", _, "build"], Some(service)) => match key {
                "context" => service.context = Some(written),
                "dockerfile" => service.dockerfile = Some(written),
                "target" => service.target = Some(written),
                _ => {}
            },
            (["services", _, "environment"], Some(service)) if is_value(value) => {
                service.names.push((key, i));
            }
            _ => {}
        }
        around.push((depth, key));
    }
    (services, all_read)
}

/// `path` as seen from `folder`, or `None` when it lies outside or is not a plain path.
pub(super) fn joined(folder: &str, path: &str) -> Option<String> {
    if path.starts_with('/') || path.contains(['$', '{', ':']) {
        return None;
    }
    let mut parts: Vec<&str> = folder.split('/').filter(|s| !s.is_empty()).collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

#[derive(Default)]
struct Fly<'t> {
    /// The names under `[env]`.
    names: Vec<Named<'t>>,
    dockerfile: Option<&'t str>,
    /// It takes a finished image, one stage or another tool.
    builds_otherwise: bool,
}

fn fly(text: &str) -> Fly<'_> {
    let mut found = Fly::default();
    let mut section = "";
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.starts_with('[') {
            section = line.split('#').next().unwrap_or(line).trim();
        } else if let Some((name, value)) = line.split_once('=') {
            let name = name.trim().trim_matches(['"', '\'']);
            match (section, name) {
                ("[env]", _) if is_value(value) => found.names.push((name, i)),
                ("[build]", "dockerfile") => {
                    let value = value.split(" #").next().unwrap_or_default().trim();
                    found.dockerfile = Some(value.trim_matches(['"', '\'']));
                }
                ("[build]", _) => found.builds_otherwise = true,
                _ => {}
            }
        }
    }
    found
}

/// The names that `ENV` gives the last stage, also through the stages it starts from.
fn docker(text: &str) -> Vec<Named<'_>> {
    struct Stage<'t> {
        name: &'t str,
        from: &'t str,
        names: Vec<Named<'t>>,
    }
    let mut stages: Vec<Stage<'_>> = Vec::new();
    let mut goes_on = false;
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        let (first, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let is_env = goes_on || first.eq_ignore_ascii_case("ENV");
        if !goes_on && first.eq_ignore_ascii_case("FROM") {
            let words: Vec<&str> = rest
                .split_whitespace()
                .filter(|w| !w.starts_with("--"))
                .collect();
            stages.push(Stage {
                name: words.get(2).copied().unwrap_or_default(),
                from: words.first().copied().unwrap_or_default(),
                names: Vec::new(),
            });
        } else if let (true, Some(stage)) = (is_env, stages.last_mut()) {
            let pairs = if goes_on { line } else { rest.trim() };
            let pairs = pairs.trim_end_matches('\\').trim();
            match pairs.split_once(char::is_whitespace) {
                // The older form: `ENV NAME value`.
                Some((name, value)) if !name.contains('=') => {
                    if is_value(value) {
                        stage.names.push((name, i));
                    }
                }
                _ => stage.names.extend(
                    pairs
                        .split_whitespace()
                        .filter_map(|pair| pair.split_once('='))
                        .filter(|(_, value)| is_value(value))
                        .map(|(name, _)| (name, i)),
                ),
            }
        }
        goes_on = is_env && line.ends_with('\\');
    }
    let mut found = Vec::new();
    let mut wanted = stages.len().checked_sub(1);
    while let Some(at) = wanted {
        found.extend(stages[at].names.iter().copied());
        let from = stages[at].from;
        wanted = stages[..at]
            .iter()
            .rposition(|s| !s.name.is_empty() && s.name.eq_ignore_ascii_case(from));
    }
    found
}
