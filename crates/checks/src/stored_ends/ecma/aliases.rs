//! Short names for the folders of an app that stand in no `tsconfig.json`: `$lib` of SvelteKit,
//! `shared` or `~` in the settings of a bundler, which are code. The imports themselves show what
//! such a name means: the one folder below which the imported files stand.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::client_server::syntax::is_ecma;
use crate::extract::resolver::parse_json_with_comments;
use crate::model_calls::skipped;

type Json = serde_json::Value;

/// Endings that an import leaves out.
const ENDINGS: &[&str] = &[
    "",
    ".ts",
    ".tsx",
    ".js",
    ".jsx",
    ".mjs",
    ".vue",
    ".svelte",
    "/index.ts",
    "/index.tsx",
    "/index.js",
    "/index.jsx",
];
/// Different imports that one name needs before its folder is believed.
const MIN_IMPORTS: usize = 2;

/// Settings with the names that the imports show, one file for each package that needs it.
pub(super) fn of_folders(files: &[(String, String)]) -> Vec<(String, String)> {
    let packages = Packages::new(files);
    // By the package and the name: what is imported below it.
    let mut imports: BTreeMap<(&str, &str), BTreeSet<&str>> = BTreeMap::new();
    for (path, source) in files {
        let is_page = [".vue", ".svelte", ".astro"]
            .iter()
            .any(|end| path.ends_with(end));
        if skipped(path) || !(is_page || is_ecma(path)) {
            continue;
        }
        crate::ends_stop::look_now();
        let (package, known) = packages.of(path);
        for (name, rest) in specifiers(source) {
            if !known.contains(name) {
                imports.entry((package, name)).or_default().insert(rest);
            }
        }
    }
    if imports.is_empty() {
        return Vec::new();
    }
    let mut below: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let paths: BTreeSet<&str> = files.iter().map(|(path, _)| path.as_str()).collect();
    for path in &paths {
        // The folder that a name may stand for has the first part of the import in it.
        let mut from = 0;
        while let Some(at) = path[from..].find('/') {
            let start = from;
            from += at + 1;
            below
                .entry(&path[start..from - 1])
                .or_default()
                .push(&path[..start]);
        }
        let name = &path[from..];
        let stem = name.split('.').next().unwrap_or(name);
        below.entry(stem).or_default().push(&path[..from]);
    }
    let mut found: BTreeMap<&str, serde_json::Map<String, Json>> = BTreeMap::new();
    for ((package, name), rests) in imports {
        if let Some(folder) = folder_of(package, &rests, &below, &paths) {
            let target = format!("./{}*", &folder[package.len()..]);
            let names = found.entry(package).or_default();
            names.insert(format!("{name}/*"), Json::from(vec![target]));
        }
    }
    // One file holds all names of a folder, so those that a config writes go with them.
    let files = found.into_iter().filter_map(|(package, mut names)| {
        for config in configs_in(files, package) {
            let options = config.get("compilerOptions")?;
            let base = options.get("baseUrl").and_then(Json::as_str);
            if !matches!(base, None | Some("." | "./")) {
                return None;
            }
            let own = options.get("paths").and_then(Json::as_object);
            names.extend(
                own.into_iter()
                    .flatten()
                    .map(|(k, v)| (k.clone(), v.clone())),
            );
        }
        let text = serde_json::json!({ "compilerOptions": { "baseUrl": ".", "paths": names } });
        Some((format!("{package}jsconfig.json"), text.to_string()))
    });
    files.collect()
}

/// The configs of a folder that write names.
fn configs_in<'a>(
    files: &'a [(String, String)],
    folder: &'a str,
) -> impl Iterator<Item = Json> + 'a {
    let inside = files.iter().filter_map(move |(path, text)| {
        let name = path.strip_prefix(folder)?;
        let is_config = (name.starts_with("tsconfig") || name.starts_with("jsconfig"))
            && name.ends_with(".json");
        parse_json_with_comments(text).filter(|_| is_config && !name.contains('/'))
    });
    inside.filter(|config| {
        let options = config.get("compilerOptions");
        options.is_some_and(|o| o.get("paths").is_some() || o.get("baseUrl").is_some())
    })
}

/// The one folder of a package below which nearly all of `rests` stand.
fn folder_of<'a>(
    package: &str,
    rests: &BTreeSet<&str>,
    below: &BTreeMap<&str, Vec<&'a str>>,
    paths: &BTreeSet<&str>,
) -> Option<&'a str> {
    let mut fits: BTreeMap<&str, usize> = BTreeMap::new();
    for rest in rests {
        let first = rest.split('/').next().unwrap_or(rest);
        let stem = first.split('.').next().unwrap_or(first);
        let folders = below.get(first).into_iter().chain(below.get(stem));
        let folders: BTreeSet<&str> = folders.flatten().copied().collect();
        let is_there = |folder: &&str| {
            folder.starts_with(package)
                && ENDINGS
                    .iter()
                    .any(|end| paths.contains(format!("{folder}{rest}{end}").as_str()))
        };
        for folder in folders.into_iter().filter(is_there) {
            *fits.entry(folder).or_default() += 1;
        }
    }
    let most = fits.values().copied().max()?;
    let mut best = fits.into_iter().filter(|(_, count)| *count == most);
    let (Some((folder, count)), None) = (best.next(), best.next()) else {
        return None;
    };
    let is_sure = count >= MIN_IMPORTS && count * 10 >= rests.len() * 7;
    is_sure.then_some(folder)
}

/// The first part and the rest of each import that is neither a path nor a package by its look.
fn specifiers(source: &str) -> impl Iterator<Item = (&str, &str)> {
    let after = ["from ", "import(", "import "]
        .into_iter()
        .flat_map(move |word| {
            let places = source.match_indices(word);
            places.map(move |(at, _)| &source[at + word.len()..])
        });
    after.filter_map(|text| {
        let quote = text.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let name = text[1..].split(quote).next()?;
        let (first, rest) = name.split_once('/')?;
        let is_path = first.is_empty() || first.starts_with('.') || first.contains(':');
        // `@scope/package` is a package, `@/lib` and `@lib/api` may be folders.
        (!is_path && !rest.is_empty() && name.len() < 200 && !name.contains('\n'))
            .then_some((first, rest))
    })
}

/// The packages of a repository, with the names their files know already.
struct Packages<'a>(Vec<(&'a str, HashSet<String>)>);

impl<'a> Packages<'a> {
    fn new(files: &'a [(String, String)]) -> Self {
        let mut found: Vec<(&str, HashSet<String>)> = vec![("", HashSet::new())];
        for (path, text) in files {
            let name = path.rsplit('/').next().unwrap_or(path);
            let folder = &path[..path.len() - name.len()];
            if name == "package.json" {
                let names = names_in(
                    text,
                    &["dependencies", "devDependencies", "peerDependencies"],
                );
                match found.iter_mut().find(|(known, _)| *known == folder) {
                    Some((_, known)) => known.extend(names),
                    None => found.push((folder, names)),
                }
            }
        }
        // What a config says counts for everything below it, whatever its form.
        for (path, text) in files {
            let name = path.rsplit('/').next().unwrap_or(path);
            let folder = &path[..path.len() - name.len()];
            if name.ends_with(".json") && name.contains("sconfig") {
                for (at, known) in &mut found {
                    if at.starts_with(folder) || folder.starts_with(*at) {
                        let quoted = text.split('"').skip(1).step_by(2);
                        let names = quoted.filter_map(|name| name.strip_suffix("/*"));
                        known.extend(names.map(str::to_string));
                    }
                }
            }
        }
        // The longest folder first: a file belongs to the package around it.
        found.sort_by_key(|(folder, _)| std::cmp::Reverse(folder.len()));
        Packages(found)
    }

    fn of(&self, path: &str) -> (&'a str, &HashSet<String>) {
        let mut all = self.0.iter();
        let found = all.find(|(folder, _)| path.starts_with(folder));
        // The root stands last and holds every file.
        let (folder, names) = found.unwrap_or(&self.0[self.0.len() - 1]);
        (folder, names)
    }
}

/// The first parts of the names under some keys of a `package.json`.
fn names_in(text: &str, keys: &[&str]) -> HashSet<String> {
    let json: Json = serde_json::from_str(text).unwrap_or_default();
    let all = keys.iter().filter_map(|key| json.get(key)?.as_object());
    let names = all.flat_map(|names| names.keys());
    names
        .map(|name| name.split('/').next().unwrap_or(name).to_string())
        .collect()
}
