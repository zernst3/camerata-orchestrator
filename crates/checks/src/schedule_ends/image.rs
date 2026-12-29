//! A command that runs in an image which has the repository in a folder of its own:
//! `docker run -v "$PWD:/src" -w /src python:3 python scripts/clean.py`.

use super::shell::CODE;

/// The words that name the folder a step runs in. [`super::shell::inside`] writes the last one for
/// `$(pwd)`, and for any other command.
const HERE: [&str; 6] = [
    "$PWD",
    "${PWD}",
    ".",
    "$GITHUB_WORKSPACE",
    "${{github.workspace}}",
    "$VALUE",
];

/// The command that runs in the image, with its paths as the step sees them, and the folder it runs
/// in, seen from the folder of the step. `None` when it isn't shown that a file of the repository
/// is started.
pub(super) fn in_image(words: &[&str]) -> Option<(Vec<String>, String)> {
    let ["docker" | "podman", "run", rest @ ..] = words else {
        return None;
    };
    let program = rest.iter().position(|w| starts_a_file(w))?;
    let (flags, command) = rest.split_at(program);
    let mounts: Vec<(String, String)> = values(flags, &["-v", "--volume"])
        .iter()
        .filter_map(|v| mount(v))
        .collect();
    let of_step = |path: &str| {
        let mut all = mounts.iter();
        all.find_map(|(from, to)| {
            let below = path.strip_prefix(to.as_str())?;
            let is_there = below.is_empty() || below.starts_with('/');
            is_there.then(|| format!("{from}{below}"))
        })
    };
    let folder = values(flags, &["-w", "--workdir"]);
    let folder = folder.last().and_then(|folder| of_step(folder));
    let is_code = |w: &&&str| CODE.iter().any(|end| w.ends_with(end));
    let file = command.iter().position(|w| is_code(&w))?;
    let mut command: Vec<String> = command.iter().map(|w| (*w).to_string()).collect();
    if command[file].starts_with('/') {
        command[file] = of_step(&command[file])?;
        return Some((command, ".".to_string()));
    }
    Some((command, folder?))
}

/// Whether the command in the image starts at `word`: what stands before it are flags and the image.
fn starts_a_file(word: &str) -> bool {
    let is_shell = matches!(word, "sh" | "bash" | "node" | "ruby" | "php" | "perl");
    is_shell || matches!(word, "python" | "python3") || CODE.iter().any(|end| word.ends_with(end))
}

/// The values of a flag: `-v a:b`, `--volume=a:b`.
fn values(flags: &[&str], names: &[&str]) -> Vec<String> {
    let mut found = Vec::new();
    let mut words = flags.iter();
    while let Some(word) = words.next() {
        let value = match word.split_once('=') {
            Some((name, value)) if names.contains(&name) => value,
            _ if names.contains(word) => words.next().copied().unwrap_or_default(),
            _ => continue,
        };
        found.push(value.replace(['"', '\'', ' '], ""));
    }
    found
}

/// The folder of the repository, seen from the folder of the step, and where the image has it.
fn mount(value: &str) -> Option<(String, String)> {
    let mut parts = value.split(':');
    let (from, to) = (parts.next()?, parts.next()?);
    let below = HERE.iter().find_map(|here| from.strip_prefix(here))?;
    let is_folder = below.is_empty() || below.starts_with('/');
    (is_folder && to.starts_with('/'))
        .then(|| (format!(".{below}"), to.trim_end_matches('/').to_string()))
}
