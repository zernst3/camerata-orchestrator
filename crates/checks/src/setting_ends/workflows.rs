//! What a workflow gives the code of the repository that it runs: the names under `env:`. A tool gets
//! its settings the same way, so only a name like one that the code it runs asks for is taken.

use super::example_file::at;
use super::form::{Ends, Kind, Set, SettingName};
use super::names::near;
use crate::client_server::server::packages::Packages;

pub(super) fn read(files: &[(String, String)], packages: &Packages, ends: &mut Ends) {
    let is_workflow = |path: &str| {
        path.starts_with(".github/workflows/")
            && (path.ends_with(".yml") || path.ends_with(".yaml"))
    };
    for (path, text) in files.iter().filter(|(path, _)| is_workflow(path)) {
        let in_what_it_runs: Vec<&SettingName> = ends
            .reads
            .iter()
            .filter(|read| text.contains(read.place.file.as_str()))
            .map(|read| &read.name)
            .collect();
        let is_like = |name: &SettingName| {
            let mut all = in_what_it_runs.iter();
            all.any(|read| near(read.as_str(), name.as_str()).is_some())
        };
        let found: Vec<Set> = given(text)
            .filter(|(name, _)| is_like(name))
            .map(|(name, line)| Set {
                name,
                kind: Kind::Workflow,
                unit: packages.folder_of(path).to_string(),
                place: at(path, line),
            })
            .collect();
        ends.sets.extend(found);
    }
}

/// The names under each `env:`, with their lines.
fn given(text: &str) -> impl Iterator<Item = (SettingName, usize)> + '_ {
    // How deep the `env:` stands that the lines belong to.
    let mut around: Option<usize> = None;
    text.lines().zip(1..).filter_map(move |(line, i)| {
        let inner = line.trim_start();
        if inner.is_empty() || inner.starts_with('#') {
            return None;
        }
        let depth = line.len() - inner.len();
        if around.is_some_and(|env| depth > env) {
            let (name, _) = inner.split_once(':')?;
            return Some((SettingName::read(name.trim_matches(['"', '\'']))?, i));
        }
        let is_env = inner.trim_start_matches("- ").trim_end() == "env:";
        around = is_env.then_some(depth);
        None
    })
}
