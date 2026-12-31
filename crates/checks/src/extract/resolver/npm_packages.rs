//! TypeScript and JavaScript: the workspace packages a file can import by name, read from the
//! repository's npm, pnpm and yarn workspace lists (#1003).
//!
//! A workspace is a folder whose `pnpm-workspace.yaml` lists `packages:` patterns, or whose
//! `package.json` lists `workspaces` (an array, or yarn's `{ "packages": [...] }`); when a folder
//! has both, pnpm's list is the one read, as pnpm does. Its packages are the `package.json`
//! files below it whose folder matches a pattern (`*` within one folder name, `**` across
//! folders) and no `!` pattern, each by its `name`. A file anywhere inside the workspace reaches
//! them by name; the nearest workspace wins.
//!
//! The import `@acme/money` (or `@acme/money/rates`) resolves through the package's `exports`
//! when it has them (every target of the subpath, all conditions), else through `module` and
//! `main` (the folder's `index` file when neither is set), and a subpath without `exports` is a
//! path inside the package. The import resolves only when exactly one file of the repository is
//! among those: an entry that is a built file the inspection does not read adds nothing, and two
//! entries that are two different files are not guessed between. A name two packages claim and
//! a subpath `exports` does not list are not followed either.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::Value;

use super::workspace::{json_unread_reason, UnreadManifest, PACKAGES_LIST_NOT_READ};
use super::{directory_of, normalize_join, try_ecma_extensions};

/// One workspace: its folder and its packages by name (`None`: a name two packages claim).
#[derive(Debug)]
struct Workspace {
    root: String,
    packages: HashMap<String, Option<Package>>,
}

#[derive(Debug, Clone)]
struct Package {
    dir: String,
    manifest: Value,
}

/// Every workspace of the repository, deepest first.
#[derive(Debug, Default)]
pub(super) struct Workspaces {
    workspaces: Vec<Workspace>,
    /// Every `package.json` that does not parse and every `pnpm-workspace.yaml` whose
    /// `packages:` list is in a form not read: a workspace or a package name they define is
    /// unknown.
    pub(super) unread: Vec<UnreadManifest>,
}

impl Workspaces {
    /// Whether the repository has no workspace.
    pub(super) fn is_empty(&self) -> bool {
        self.workspaces.is_empty()
    }

    pub(super) fn load(files: &[(String, String)]) -> Self {
        let mut unread = Vec::new();
        let mut manifests: BTreeMap<&str, Value> = BTreeMap::new();
        for (p, c) in files {
            if !(p == "package.json" || p.ends_with("/package.json")) {
                continue;
            }
            match serde_json::from_str(c) {
                Ok(value) => {
                    manifests.insert(directory_of(p), value);
                }
                Err(_) => unread.push(UnreadManifest {
                    path: p.clone(),
                    reason: json_unread_reason(c),
                }),
            }
        }
        let mut lists: BTreeMap<&str, Vec<String>> = manifests
            .iter()
            .filter_map(|(dir, m)| Some((*dir, npm_workspace_patterns(m)?)))
            .collect();
        for (path, content) in files {
            if path == "pnpm-workspace.yaml" || path.ends_with("/pnpm-workspace.yaml") {
                match pnpm_packages_list(content) {
                    Ok(Some(patterns)) if !patterns.is_empty() => {
                        lists.insert(directory_of(path), patterns);
                    }
                    Ok(_) => {}
                    Err(()) => unread.push(UnreadManifest {
                        path: path.clone(),
                        reason: PACKAGES_LIST_NOT_READ,
                    }),
                }
            }
        }
        let mut workspaces: Vec<Workspace> = lists
            .into_iter()
            .map(|(root, patterns)| Workspace {
                root: root.to_string(),
                packages: members(root, &patterns, &manifests),
            })
            .collect();
        workspaces.sort_by(|a, b| b.root.len().cmp(&a.root.len()).then(a.root.cmp(&b.root)));
        Self { workspaces, unread }
    }

    /// The file of the repository a bare `specifier` written in `importer` names through a
    /// workspace package, when exactly one file is.
    pub(super) fn resolve(
        &self,
        importer: &str,
        specifier: &str,
        path_set: &HashSet<&str>,
    ) -> Option<String> {
        if specifier.starts_with('.') || specifier.starts_with('/') || specifier.contains(':') {
            return None; // a path, a `node:` built-in or a URL: never a package of the workspace
        }
        let (package, subpath) = self.package(importer, specifier)?;
        only_one(entry_files(package, subpath, path_set))
    }

    /// The file a package's built entry is made from: `src/index.ts` for `dist/index.js`. Only
    /// when the entry itself is not in the repository and exactly one source fits.
    pub(super) fn resolve_source(
        &self,
        importer: &str,
        specifier: &str,
        path_set: &HashSet<&str>,
    ) -> Option<String> {
        if specifier.starts_with(['.', '/']) || specifier.contains(':') {
            return None;
        }
        let (package, subpath) = self.package(importer, specifier)?;
        if !entry_files(package, subpath, path_set).is_empty() {
            return None;
        }
        let sources = entry_paths(package, subpath)
            .iter()
            .filter_map(|entry| source_of(&package.dir, entry, path_set))
            .collect();
        only_one(sources)
    }

    /// The package `specifier` names for a file, and the path below it.
    fn package<'a>(&self, importer: &str, specifier: &'a str) -> Option<(&Package, &'a str)> {
        let workspace = self
            .workspaces
            .iter()
            .find(|w| w.root.is_empty() || importer.starts_with(&format!("{}/", w.root)))?;
        let (name, subpath) = split_package_name(specifier)?;
        Some((workspace.packages.get(name)?.as_ref()?, subpath))
    }
}

fn only_one(files: BTreeSet<String>) -> Option<String> {
    let mut files = files.into_iter();
    match (files.next(), files.next()) {
        (Some(only), None) => Some(only),
        _ => None,
    }
}

/// The paths a package gives as its entry for `subpath`, as its `package.json` writes them.
fn entry_paths(package: &Package, subpath: &str) -> Vec<String> {
    match package.manifest.get("exports").filter(|e| !e.is_null()) {
        Some(exports) if subpath.is_empty() => export_targets(exports, "."),
        Some(exports) => export_targets(exports, &format!("./{subpath}")),
        None if subpath.is_empty() => ["module", "main"]
            .iter()
            .filter_map(|field| package.manifest.get(*field)?.as_str())
            .map(str::to_string)
            .collect(),
        None => vec![subpath.to_string()],
    }
}

/// `src/sdk.ts` for `./dist/esm/sdk.d.ts` and for `./dist/src/sdk.js`: folders that builds write to
/// are left out.
fn source_of(dir: &str, entry: &str, path_set: &HashSet<&str>) -> Option<String> {
    let built = |folder: &str| {
        matches!(
            folder,
            "dist" | "build" | "lib" | "out" | "output" | "esm" | "cjs" | "es" | "types"
        )
    };
    let mut rest = entry.trim_start_matches("./");
    let mut is_built = false;
    while let Some((folder, inner)) = rest.split_once('/').filter(|(f, _)| built(f)) {
        (rest, is_built) = (inner, !folder.is_empty());
    }
    let (folders, file) = rest.rsplit_once('/').unwrap_or(("", rest));
    let stem = file
        .split('.')
        .next()
        .filter(|s| !s.is_empty() && is_built)?;
    // A build of the whole package keeps `src` in its paths.
    let has_source = folders == "src" || folders.starts_with("src/");
    let source = match has_source {
        true => dir.to_string(),
        false => normalize_join(dir, "src"),
    };
    try_ecma_extensions(
        &normalize_join(&normalize_join(&source, folders), stem),
        path_set,
    )
}

/// `@scope/name/rest` → (`@scope/name`, `rest`); `name/rest` → (`name`, `rest`). `rest` is `""`
/// for the package itself.
fn split_package_name(specifier: &str) -> Option<(&str, &str)> {
    let name_end = if specifier.starts_with('@') {
        let slash = specifier.find('/')?;
        specifier[slash + 1..]
            .find('/')
            .map_or(specifier.len(), |i| slash + 1 + i)
    } else {
        specifier.find('/').unwrap_or(specifier.len())
    };
    let name = &specifier[..name_end];
    let rest = specifier[name_end..].trim_start_matches('/');
    (!name.is_empty() && name != "@").then_some((name, rest))
}

/// Every file of the repository the package's entry for `subpath` could be.
fn entry_files(package: &Package, subpath: &str, path_set: &HashSet<&str>) -> BTreeSet<String> {
    let dir = package.dir.as_str();
    if let Some(exports) = package.manifest.get("exports").filter(|e| !e.is_null()) {
        let key = if subpath.is_empty() {
            ".".to_string()
        } else {
            format!("./{subpath}")
        };
        // `exports` targets are exact paths: Node adds no extension to them.
        return export_targets(exports, &key)
            .into_iter()
            .filter_map(|t| {
                let rel = t.strip_prefix("./")?;
                let path = normalize_join(dir, rel);
                path_set.contains(path.as_str()).then_some(path)
            })
            .collect();
    }
    if !subpath.is_empty() {
        return try_ecma_extensions(&normalize_join(dir, subpath), path_set)
            .into_iter()
            .collect();
    }
    let entries: Vec<&str> = ["module", "main"]
        .iter()
        .filter_map(|field| package.manifest.get(*field)?.as_str())
        .collect();
    let entries = if entries.is_empty() {
        vec!["index"]
    } else {
        entries
    };
    entries
        .into_iter()
        .filter_map(|e| try_ecma_extensions(&normalize_join(dir, e), path_set))
        .collect()
}

/// Every target `exports` gives the subpath `key` (`"."` or `"./rates"`), across every
/// condition, with a `*` pattern's capture written in. Empty when `exports` does not list it.
fn export_targets(exports: &Value, key: &str) -> Vec<String> {
    let subpath_map = exports
        .as_object()
        .filter(|o| o.keys().any(|k| k.starts_with('.')));
    let (entry, captured) = match subpath_map {
        Some(map) => match map.get(key) {
            Some(entry) => (entry, String::new()),
            None => {
                let Some((entry, captured)) = best_export_pattern(map, key) else {
                    return Vec::new();
                };
                (entry, captured)
            }
        },
        // A string, a list or a conditions object: the package itself only.
        None if key == "." => (exports, String::new()),
        None => return Vec::new(),
    };
    let mut targets = Vec::new();
    leaf_targets(entry, &mut targets);
    targets
        .into_iter()
        .map(|t| t.replace('*', &captured))
        .collect()
}

/// The `exports` pattern key (`"./utils/*"`) that matches `key` with the longest text before its
/// `*`, and what the `*` captured.
fn best_export_pattern<'v>(
    map: &'v serde_json::Map<String, Value>,
    key: &str,
) -> Option<(&'v Value, String)> {
    map.iter()
        .filter_map(|(pattern, entry)| {
            let (prefix, suffix) = pattern.split_once('*')?;
            let fits = key.len() >= prefix.len() + suffix.len()
                && key.starts_with(prefix)
                && key.ends_with(suffix);
            fits.then(|| {
                let captured = &key[prefix.len()..key.len() - suffix.len()];
                (prefix.len(), pattern.as_str(), entry, captured.to_string())
            })
        })
        .max_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(a.1)))
        .map(|(_, _, entry, captured)| (entry, captured))
}

/// Every string under an `exports` entry: a string, each item of a list, each condition's value.
fn leaf_targets(entry: &Value, out: &mut Vec<String>) {
    match entry {
        Value::String(s) => out.push(s.clone()),
        Value::Array(items) => items.iter().for_each(|v| leaf_targets(v, out)),
        Value::Object(conditions) => conditions.values().for_each(|v| leaf_targets(v, out)),
        _ => {}
    }
}

/// A `package.json`'s `workspaces` patterns: an array, or yarn's `{ "packages": [...] }`.
fn npm_workspace_patterns(manifest: &Value) -> Option<Vec<String>> {
    let workspaces = manifest.get("workspaces")?;
    let list = workspaces
        .as_array()
        .or_else(|| workspaces.get("packages")?.as_array())?;
    let patterns: Vec<String> = list
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    (!patterns.is_empty()).then_some(patterns)
}

/// The `packages:` list of a `pnpm-workspace.yaml`. `Ok(None)`: the file has no `packages` key.
/// `Ok(Some(patterns))`: its list is a block list (`- 'apps/*'`) or a flow list on one line
/// (`['apps/*']`). `Err`: the key is there but its list is in another form (a flow list over
/// several lines, a quoted or indented key, a scalar value). The search does not read YAML
/// beyond these forms, so an `Err` is a file the note names.
fn pnpm_packages_list(text: &str) -> Result<Option<Vec<String>>, ()> {
    let mut lines = text.lines();
    let Some(rest) = lines.find_map(|l| l.strip_prefix("packages:")) else {
        return if text.lines().any(names_packages_key) {
            Err(()) // a key the forms above do not cover
        } else {
            Ok(None)
        };
    };
    let rest = strip_comment(rest).trim();
    if let Some(flow) = rest.strip_prefix('[') {
        let items = flow.strip_suffix(']').ok_or(())?;
        return Ok(Some(
            items
                .split(',')
                .map(|s| unquote(s.trim()))
                .filter(|s| !s.is_empty())
                .collect(),
        ));
    }
    if !rest.is_empty() {
        return Err(());
    }
    let mut out = Vec::new();
    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        match trimmed.strip_prefix('-') {
            Some(item) => out.push(unquote(strip_comment(item).trim())),
            // An indented value that is not a list item: a form not read.
            None if out.is_empty() && line.starts_with(char::is_whitespace) => return Err(()),
            None => break,
        }
    }
    Ok(Some(out))
}

/// Whether a line of YAML is a `packages` key in any spelling: indented, quoted or with a space
/// before the colon.
fn names_packages_key(line: &str) -> bool {
    let t = line.trim_start();
    ["packages", "\"packages\"", "'packages'"]
        .iter()
        .any(|key| {
            t.strip_prefix(key)
                .is_some_and(|after| after.trim_start().starts_with(':'))
        })
}

/// `text` up to a ` #` comment that is not inside quotes.
fn strip_comment(text: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut prev = ' ';
    for (i, c) in text.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '\'' || c == '"' => quote = Some(c),
            None if c == '#' && prev.is_whitespace() => return &text[..i],
            None => {}
        }
        prev = c;
    }
    text
}

fn unquote(s: &str) -> String {
    let s = s.trim();
    for q in ['\'', '"'] {
        if let Some(inner) = s.strip_prefix(q).and_then(|r| r.strip_suffix(q)) {
            return inner.to_string();
        }
    }
    s.to_string()
}

/// The packages of the workspace at `root`: each `package.json` below it whose folder matches a
/// pattern and no `!` pattern, by name.
fn members(
    root: &str,
    patterns: &[String],
    manifests: &BTreeMap<&str, Value>,
) -> HashMap<String, Option<Package>> {
    let (excluded, included): (Vec<&str>, Vec<&str>) = patterns
        .iter()
        .map(|p| p.trim())
        .partition(|p| p.starts_with('!'));
    let excluded: Vec<&str> = excluded.into_iter().map(|p| &p[1..]).collect();
    let mut packages: HashMap<String, Option<Package>> = HashMap::new();
    for (dir, manifest) in manifests {
        let relative = if root.is_empty() {
            *dir
        } else {
            match dir.strip_prefix(root).and_then(|r| r.strip_prefix('/')) {
                Some(r) => r,
                None => continue,
            }
        };
        if relative.is_empty()
            || !included.iter().any(|p| glob_matches(p, relative))
            || excluded.iter().any(|p| glob_matches(p, relative))
        {
            continue;
        }
        let Some(name) = manifest.get("name").and_then(Value::as_str) else {
            continue;
        };
        let package = Package {
            dir: dir.to_string(),
            manifest: manifest.clone(),
        };
        packages
            .entry(name.to_string())
            .and_modify(|seen| *seen = None)
            .or_insert(Some(package));
    }
    packages
}

/// Whether the folder `path` (relative to the workspace) matches a workspace `pattern`: `*`
/// within one folder name, `**` across any number of folders.
pub(super) fn glob_matches(pattern: &str, path: &str) -> bool {
    let pattern = pattern.trim_start_matches("./").trim_end_matches('/');
    let pattern: Vec<&str> = pattern.split('/').filter(|s| !s.is_empty()).collect();
    let path: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    segments_match(&pattern, &path)
}

fn segments_match(pattern: &[&str], path: &[&str]) -> bool {
    match pattern.split_first() {
        None => path.is_empty(),
        Some((&"**", rest)) => (0..=path.len()).any(|skip| segments_match(rest, &path[skip..])),
        Some((first, rest)) => match path.split_first() {
            Some((segment, path_rest)) => {
                wildcard_matches(first, segment) && segments_match(rest, path_rest)
            }
            None => false,
        },
    }
}

/// `*` matches any run of characters within one folder name.
fn wildcard_matches(pattern: &str, text: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == text,
        Some((prefix, rest)) => {
            let Some(after) = text.strip_prefix(prefix) else {
                return false;
            };
            (0..=after.len())
                .filter(|i| after.is_char_boundary(*i))
                .any(|i| wildcard_matches(rest, &after[i..]))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_globs_match_one_folder_per_star_and_any_depth_for_two() {
        assert!(glob_matches("packages/*", "packages/money"));
        assert!(glob_matches("./packages/*/", "packages/money"));
        assert!(!glob_matches("packages/*", "packages/money/sub"));
        assert!(glob_matches("libs/**", "libs/core/money"));
        assert!(glob_matches("libs/**/money", "libs/money"));
        assert!(glob_matches("apps/web-*", "apps/web-admin"));
        assert!(!glob_matches("apps/web-*", "apps/api"));
        assert!(glob_matches("tools/lint", "tools/lint"));
    }

    #[test]
    fn a_package_name_splits_from_its_subpath() {
        assert_eq!(split_package_name("money"), Some(("money", "")));
        assert_eq!(
            split_package_name("money/lib/rates"),
            Some(("money", "lib/rates"))
        );
        assert_eq!(split_package_name("@acme/money"), Some(("@acme/money", "")));
        assert_eq!(
            split_package_name("@acme/money/rates"),
            Some(("@acme/money", "rates"))
        );
        assert_eq!(split_package_name("@acme"), None);
    }

    /// The `packages:` list of a `pnpm-workspace.yaml`, as a block list (`- 'apps/*'`) or a flow
    /// list on one line (`['apps/*']`). `None` for a file without a list, an empty list or one in any
    /// other form.
    fn pnpm_workspace_patterns(text: &str) -> Option<Vec<String>> {
        pnpm_packages_list(text)
            .ok()
            .flatten()
            .filter(|p| !p.is_empty())
    }

    #[test]
    fn pnpm_lists_read_in_block_and_flow_form_and_nothing_else() {
        assert_eq!(
            pnpm_workspace_patterns("packages:\n  - 'apps/*' # the apps\n  - libs/**\nother: 1\n"),
            Some(vec!["apps/*".to_string(), "libs/**".to_string()])
        );
        assert_eq!(
            pnpm_workspace_patterns("packages: ['apps/*', \"!apps/old\"]\n"),
            Some(vec!["apps/*".to_string(), "!apps/old".to_string()])
        );
        assert_eq!(pnpm_workspace_patterns("catalog:\n  react: 18\n"), None);
        assert_eq!(pnpm_workspace_patterns("packages: apps/*\n"), None);
    }

    #[test]
    fn a_pnpm_list_in_a_form_not_read_is_told_apart_from_no_list() {
        assert_eq!(pnpm_packages_list("catalog:\n  react: 18\n"), Ok(None));
        assert_eq!(pnpm_packages_list("packages: []\n"), Ok(Some(Vec::new())));
        assert_eq!(
            pnpm_packages_list("packages:\nother: 1\n"),
            Ok(Some(Vec::new()))
        );
        for unread in [
            "packages: [\n  'apps/*',\n]\n",
            "packages: apps/*\n",
            "packages:\n  apps/*\n",
            "\"packages\": ['apps/*']\n",
            "packages : ['apps/*']\n",
            "  packages:\n    - apps/*\n",
        ] {
            assert_eq!(pnpm_packages_list(unread), Err(()), "{unread}");
        }
    }
}
