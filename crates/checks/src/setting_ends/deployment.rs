//! The settings that a compose file, `fly.toml` or a `Dockerfile` gives the app. Only names are
//! taken. A name counts for the package in whose own folder the program is built, and only when a
//! value stands there: `A: ${A}` hands on what somebody else has to set. Whatever else names a
//! setting only may set it ([`super::mentions`]).

use super::form::{Ends, Kind, Set, SettingName};
use crate::client_server::server::packages::Packages;
use crate::client_server::Place;
use crate::extract::resolver::directory_of;
use crate::model_calls::skipped;

/// A name and the line it stands on, from zero.
type Named<'t> = (&'t str, usize);

pub(super) fn read(files: &[(String, String)], packages: &Packages, ends: &mut Ends) {
    for (path, text) in files.iter().filter(|(path, _)| !skipped(path)) {
        let file = path.rsplit('/').next().unwrap_or(path);
        let folder = directory_of(path);
        let is_compose = matches!(
            file,
            "docker-compose.yml" | "docker-compose.yaml" | "compose.yml" | "compose.yaml"
        );
        let found: Vec<(String, Vec<Named<'_>>)> = match file {
            _ if is_compose => compose(folder, text),
            "fly.toml" => vec![(folder.to_string(), fly(text))],
            "Dockerfile" => vec![(folder.to_string(), docker(text))],
            _ => continue,
        };
        for (built_in, names) in found {
            // Another folder may hold another program: `db/Dockerfile`.
            let inside = format!("{built_in}/x");
            if packages.folder_of(inside.trim_start_matches('/')) != built_in {
                continue;
            }
            for (name, line) in names {
                let Some(name) = SettingName::read(name) else {
                    continue;
                };
                let line = u32::try_from(line + 1).unwrap_or(u32::MAX);
                ends.sets.push(Set {
                    name,
                    kind: Kind::Deployment,
                    unit: built_in.clone(),
                    place: Place {
                        file: path.clone(),
                        line,
                        end_line: line,
                    },
                });
            }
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

/// The services of a compose file that are built from the repository: their folder and names. Read
/// by lines; a service written in braces is passed over.
fn compose<'t>(folder: &str, text: &'t str) -> Vec<(String, Vec<Named<'t>>)> {
    #[derive(Default)]
    struct Service<'t> {
        context: Option<&'t str>,
        dockerfile: Option<&'t str>,
        names: Vec<Named<'t>>,
    }
    let mut services: Vec<Service<'t>> = Vec::new();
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
            if let (["services", _, "environment"], Some(service)) =
                (keys.as_slice(), services.last_mut())
            {
                let entry = entry.split(" #").next().unwrap_or(entry).trim();
                let pair = entry.trim_matches(['"', '\'']).split_once('=');
                if let Some((name, _)) = pair.filter(|(_, value)| is_value(value)) {
                    service.names.push((name, i));
                }
            }
            continue;
        }
        let Some((key, value)) = inner.split_once(':') else {
            continue;
        };
        let (key, value) = (key.trim_matches(['"', '\'']), value.trim());
        let written = value.trim_matches(['"', '\'']);
        match (keys.as_slice(), services.last_mut()) {
            (["services"], _) => services.push(Service::default()),
            (["services", _], Some(service)) if key == "build" && !value.is_empty() => {
                service.context = Some(written);
            }
            (["services", _, "build"], Some(service)) if key == "context" => {
                service.context = Some(written);
            }
            (["services", _, "build"], Some(service)) if key == "dockerfile" => {
                service.dockerfile = Some(written);
            }
            (["services", _, "environment"], Some(service)) if is_value(value) => {
                service.names.push((key, i));
            }
            _ => {}
        }
        around.push((depth, key));
    }
    services
        .into_iter()
        .filter_map(|service| {
            let context = joined(folder, service.context?)?;
            let file = joined(&context, service.dockerfile.unwrap_or("Dockerfile"))?;
            Some((directory_of(&file).to_string(), service.names))
        })
        .collect()
}

/// `path` as seen from `folder`, or `None` when it lies outside or is not a plain path.
fn joined(folder: &str, path: &str) -> Option<String> {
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

/// The names under `[env]`.
fn fly(text: &str) -> Vec<Named<'_>> {
    let mut is_env = false;
    let mut found = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.starts_with('[') {
            is_env = line.split('#').next().unwrap_or(line).trim() == "[env]";
        } else if let (true, Some((name, value))) = (is_env, line.split_once('=')) {
            if is_value(value) {
                found.push((name.trim().trim_matches(['"', '\'']), i));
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
