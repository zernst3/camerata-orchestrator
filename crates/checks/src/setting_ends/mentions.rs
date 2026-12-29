//! Names that stand as a word in files no reader knows. A start script, a compose file or a
//! workflow that names a setting may set it, and any code that writes a name may read it.
//! What JavaScript and TypeScript set, their own reader finds. Other languages also write a name
//! in small letters: `redis_uri`, `redis.uri` and `redis-uri` all read `REDIS_URI`.

use std::collections::BTreeSet;

use super::example_file::{is_env_file, is_example};
use super::form::{Ends, Kind, SettingName};
use super::parts::Parts;
use crate::client_server::server::packages::Packages;
use crate::extract::resolver::directory_of;
use crate::model_calls::skipped;

/// Whether the file at `path` is a compose or a deploy file, which names what an app needs.
fn deploys(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    let stem = file.split('.').next().unwrap_or(file);
    matches!(stem, "docker-compose" | "compose" | "Dockerfile")
        || matches!(
            file,
            "fly.toml"
                | "render.yaml"
                | "netlify.toml"
                | "wrangler.toml"
                | "wrangler.json"
                | "wrangler.jsonc"
                | "app.yaml"
                | "serverless.yml"
        )
}

/// Whether the file at `path` is of a kind that can set a setting: data that a tool reads, a
/// script of the shell, or `.env` itself.
fn may_set(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    let ending = file.rsplit_once('.').map_or("", |(_, ending)| ending);
    deploys(path)
        || file.starts_with(".env")
        || matches!(file, "Procfile" | "Makefile")
        || matches!(
            ending,
            "env" | "hcl" | "json" | "jsonc" | "sh" | "tf" | "toml" | "yaml" | "yml"
        )
}

/// Whether the file at `path` is of a language, or of its settings, that reads a setting under a
/// name in small letters. Python has a reader of its own for that.
fn writes_small(path: &str) -> bool {
    matches!(
        ending(path),
        "cs" | "ex"
            | "exs"
            | "go"
            | "java"
            | "kt"
            | "php"
            | "properties"
            | "rb"
            | "rs"
            | "scala"
            | "swift"
            | "toml"
            | "yaml"
            | "yml"
    )
}

fn ending(path: &str) -> &str {
    path.rsplit_once('.').map_or("", |(_, ending)| ending)
}

/// Whether a reader of this comparison knows the language of the file at `path`.
fn has_reader(path: &str) -> bool {
    matches!(
        ending(path),
        "cjs" | "cts" | "js" | "jsx" | "mjs" | "mts" | "py" | "ts" | "tsx"
    )
}

/// The names that code gives a variable of its own: `const BOT_TOKEN = ..`.
fn own_variables(files: &[(String, String)]) -> BTreeSet<&str> {
    let code = files.iter().filter(|(path, _)| has_reader(path));
    let mut found = BTreeSet::new();
    for line in code.flat_map(|(_, text)| text.lines()) {
        let mut line = line.trim_start();
        for word in ["export ", "const ", "let ", "var "] {
            line = line.strip_prefix(word).unwrap_or(line);
        }
        let is_part = |c: char| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_';
        let end = line.find(|c| !is_part(c)).unwrap_or(line.len());
        let after = line[end..].trim_start();
        if end >= 3 && after.starts_with(['=', ':']) && !after.starts_with("==") {
            found.insert(&line[..end]);
        }
    }
    found
}

/// What one place where a name stands does with it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Does {
    Sets,
    Uses,
    /// It may do either.
    Both,
    Nothing,
}

/// What a file of settings does with the name between `before` and `after`.
fn in_data(before: &str, after: &str) -> Does {
    let start = before.trim_start();
    if start.starts_with('#') || start.starts_with("//") {
        return Does::Nothing;
    }
    // The setting has the same name where it comes from: `A: ${{ secrets.A }}`.
    if before.ends_with("secrets.") || before.ends_with("vars.") {
        return Does::Nothing;
    }
    if before.ends_with('$') || before.ends_with("${") || before.ends_with("env.") {
        return Does::Uses;
    }
    let after = after.trim_start_matches(['"', '\'']).trim_start();
    if after.starts_with([':', '=']) && !after.starts_with("==") {
        return Does::Sets;
    }
    let before = before.trim_end_matches(['"', '\'', ' ']);
    let is_listed = matches!(before.trim_start(), "-" | "ARG");
    let is_named = ["key:", "name:", "name ="]
        .iter()
        .any(|key| before.ends_with(key));
    match (is_listed && after.is_empty()) || is_named {
        true => Does::Sets,
        false => Does::Both,
    }
}

/// What code does with the name between `before` and `after`. A variable of the code itself says
/// nothing about a setting with the same name.
fn in_code(before: &str, after: &str, is_own: bool) -> Does {
    let is_quoted = before.ends_with(['"', '\'', '`']) && after.starts_with(['"', '\'', '`']);
    match is_quoted || before.ends_with("env.") || !is_own {
        true => Does::Uses,
        false => Does::Nothing,
    }
}

pub(super) fn read(files: &[(String, String)], packages: &Packages, ends: &mut Ends) {
    let described = files.iter().filter(|(path, _)| deploys(path));
    ends.described
        .extend(described.map(|(path, _)| packages.folder_of(path).to_string()));
    let wanted: BTreeSet<&str> = ends
        .reads
        .iter()
        .map(|r| r.name.as_str())
        .chain(ends.sets.iter().map(|s| s.name.as_str()))
        .collect();
    // Where code sets a name it doesn't use it.
    let written: BTreeSet<(&str, u32, &str)> = ends
        .sets
        .iter()
        .filter(|s| s.kind == Kind::Code)
        .map(|s| (s.place.file.as_str(), s.place.line, s.name.as_str()))
        .collect();
    let own = own_variables(files);
    let mut elsewhere = BTreeSet::new();
    let (mut used, mut used_by_tests) = (BTreeSet::new(), BTreeSet::new());
    let mut parts = Parts::default();
    for (path, text) in files {
        crate::ends_stop::look_now();
        // A page tells a person about a setting, and does nothing with it.
        let is_page = [".md", ".mdx", ".rst", ".txt", "PKG-INFO"]
            .iter()
            .any(|e| path.ends_with(e));
        let is_installed = directory_of(path).split('/').any(|f| f == "node_modules");
        if is_page || is_installed || is_example(path) {
            continue;
        }
        // A committed `.env` sets names and reads none, and a file of types only declares them.
        let (sets, uses) = (
            may_set(path),
            !is_env_file(path) && !path.ends_with(".d.ts"),
        );
        if uses && !skipped(path) {
            parts.read(text);
        }
        if uses && writes_small(path) {
            let is_sign = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-');
            for whole in text.split(|c| !is_sign(c)) {
                // `redis.uri`, and `config.redis_uri`.
                for word in std::iter::once(whole).chain(whole.split('.')) {
                    // What stands in capitals is looked at below.
                    if word.bytes().any(|b| b.is_ascii_lowercase()) {
                        let word = word.to_ascii_uppercase().replace(['.', '-'], "_");
                        used.extend(wanted.get(word.as_str()).copied());
                    }
                }
            }
        }
        // What a workflow sets is for its own steps, and no host of the app.
        let (is_workflow, is_code) = (path.starts_with(".github/"), has_reader(path));
        for (line, at) in text.lines().zip(1..) {
            for (word, before, after) in words(line).filter(|(w, _, _)| wanted.contains(w)) {
                let does = match (is_code, sets || path.ends_with(".ini")) {
                    (true, _) if written.contains(&(path.as_str(), at, word)) => Does::Nothing,
                    (true, _) => in_code(before, after, own.contains(word)),
                    (_, true) => in_data(before, after),
                    _ => Does::Uses,
                };
                if sets && !is_workflow && matches!(does, Does::Sets | Does::Both) {
                    elsewhere.insert(word);
                }
                if uses && matches!(does, Does::Uses | Does::Both) {
                    match skipped(path) {
                        true => used_by_tests.insert(word),
                        false => used.insert(word),
                    };
                }
            }
        }
    }
    let kept = |names: BTreeSet<&str>| names.into_iter().filter_map(SettingName::read).collect();
    let put_together = wanted.iter().filter(|name| parts.may_be(name)).copied();
    ends.put_together = kept(put_together.collect());
    ends.any_name |= parts.any;
    ends.elsewhere = kept(elsewhere);
    // A setting for tests may well stand in the example.
    let is_for_tests = |name: &&str| name.split('_').any(|w| matches!(w, "CI" | "E2E" | "TEST"));
    let of_tests = used_by_tests
        .into_iter()
        .filter(|name| !used.contains(name));
    let (for_tests, of_tests) = of_tests.partition::<BTreeSet<_>, _>(is_for_tests);
    used.extend(for_tests);
    ends.used_by_tests = kept(of_tests);
    ends.used = kept(used);
}

/// Whether `code` reads a file with settings: `load(".env")`, `dotenv.parse(..)`.
pub(super) fn loads_env_file(code: &str) -> bool {
    [
        "\".env", "'.env", "`.env", "/.env", "dotenv", "env_file", "envFile",
    ]
    .iter()
    .any(|sign| code.contains(sign))
}

/// The words of a line, each with what stands before and behind it.
fn words(line: &str) -> impl Iterator<Item = (&str, &str, &str)> {
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut from = 0;
    std::iter::from_fn(move || {
        let start = from + line[from..].find(is_part)?;
        let end = line[start..].find(|c| !is_part(c));
        let end = end.map_or(line.len(), |i| start + i);
        from = end;
        Some((&line[start..end], &line[..start], &line[end..]))
    })
}
