//! The names a `package.json` gives to files of its own package: `"imports"` of Node.js
//! (<https://nodejs.org/api/packages.html#subpath-imports>, read 2026-12-22) and
//! `"_moduleAliases"` of the package `module-alias`
//! (<https://github.com/ilearnio/module-alias>, read 2026-12-22).

use std::collections::HashSet;

use super::{directory_of, normalize_join, try_ecma_extensions};

/// The targets of an entry are read this deep: conditions may be nested.
const MAX_CONDITIONS: usize = 4;

/// One name of one package.
#[derive(Debug)]
struct Entry {
    /// Before and after the `*`; an alias stands for a folder and has nothing after it.
    start: String,
    end: Option<String>,
    targets: Vec<String>,
    is_alias: bool,
}

/// The names of every package, the deepest folder first.
#[derive(Debug, Default)]
pub(super) struct PackageNames(Vec<(String, Vec<Entry>)>);

impl PackageNames {
    pub(super) fn load(files: &[(String, String)]) -> Self {
        let mut all: Vec<(String, Vec<Entry>)> = files
            .iter()
            .filter(|(p, _)| p == "package.json" || p.ends_with("/package.json"))
            .filter(|(_, t)| t.contains("\"imports\"") || t.contains("\"_moduleAliases\""))
            .filter_map(|(p, text)| {
                let json: serde_json::Value = serde_json::from_str(text).ok()?;
                let mut entries = Vec::new();
                let of = |key| json.get(key).and_then(|v| v.as_object());
                for (name, target) in of("imports").into_iter().flatten() {
                    if !name.starts_with('#') {
                        continue;
                    }
                    let mut targets = Vec::new();
                    collect(target, &mut targets, MAX_CONDITIONS);
                    let (start, end) = match name.split_once('*') {
                        Some((start, end)) => (start, Some(end.to_string())),
                        None => (name.as_str(), None),
                    };
                    entries.push(Entry {
                        start: start.to_string(),
                        end,
                        targets,
                        is_alias: false,
                    });
                }
                for (name, target) in of("_moduleAliases").into_iter().flatten() {
                    entries.push(Entry {
                        start: name.clone(),
                        end: None,
                        targets: target.as_str().map(str::to_string).into_iter().collect(),
                        is_alias: true,
                    });
                }
                // The longest name wins, as Node.js picks the most specific pattern.
                entries.sort_by(|a, b| {
                    (b.start.len(), a.end.is_some()).cmp(&(a.start.len(), b.end.is_some()))
                });
                Some((directory_of(p).to_string(), entries))
            })
            .collect();
        all.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.0.cmp(&b.0)));
        PackageNames(all)
    }

    /// The file `specifier` names in the package around `importer`. `None` as well when two
    /// conditions name two different files of the repository.
    pub(super) fn resolve(
        &self,
        importer: &str,
        specifier: &str,
        path_set: &HashSet<&str>,
    ) -> Option<String> {
        let (folder, entries) = self.0.iter().find(|(folder, _)| {
            folder.is_empty()
                || importer
                    .strip_prefix(folder.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
        })?;
        let (entry, inner) = entries.iter().find_map(|entry| {
            let rest = specifier.strip_prefix(entry.start.as_str())?;
            let inner = match &entry.end {
                Some(end) => rest.strip_suffix(end.as_str()).filter(|r| !r.is_empty())?,
                None if rest.is_empty() => "",
                None if entry.is_alias && rest.starts_with('/') => rest,
                None => return None,
            };
            Some((entry, inner))
        })?;
        let mut found: Vec<String> = entry
            .targets
            .iter()
            .filter_map(|target| {
                let path = if entry.is_alias {
                    format!("{target}{inner}")
                } else {
                    target.replace('*', inner)
                };
                try_ecma_extensions(&normalize_join(folder, &path), path_set)
            })
            .collect();
        found.sort();
        found.dedup();
        match found.as_slice() {
            [only] => Some(only.clone()),
            _ => None,
        }
    }
}

fn collect(target: &serde_json::Value, out: &mut Vec<String>, left: usize) {
    let Some(left) = left.checked_sub(1) else {
        return;
    };
    match target {
        serde_json::Value::String(path) if path.starts_with("./") => out.push(path.clone()),
        serde_json::Value::Array(all) => all.iter().for_each(|t| collect(t, out, left)),
        serde_json::Value::Object(all) => all.values().for_each(|t| collect(t, out, left)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(package: &str, specifier: &str) -> Option<String> {
        let files: Vec<(String, String)> = [
            ("api/package.json", package),
            ("api/src/db.ts", ""),
            ("api/src/util/log.ts", ""),
            ("api/lib/db.ts", ""),
            ("src/db.ts", ""),
        ]
        .iter()
        .map(|(p, t)| ((*p).to_string(), (*t).to_string()))
        .collect();
        let paths = files.iter().map(|(p, _)| p.as_str()).collect();
        PackageNames::load(&files).resolve("api/src/app.ts", specifier, &paths)
    }

    #[test]
    fn imports_are_read_with_patterns_and_conditions() {
        let package = r##"{"imports":{"#db":{"types":"./build/db.d.ts","default":"./src/db.ts"},
            "#util/*":"./src/util/*.ts","#two":["./src/db.ts","./lib/db.ts"],"#out":"other"}}"##;
        assert_eq!(named(package, "#db").as_deref(), Some("api/src/db.ts"));
        assert_eq!(
            named(package, "#util/log").as_deref(),
            Some("api/src/util/log.ts")
        );
        for unknown in ["#two", "#out", "#db/x", "#util/", "#util/none", "db"] {
            assert_eq!(named(package, unknown), None, "{unknown}");
        }
    }

    #[test]
    fn an_alias_stands_for_its_folder_and_not_for_a_longer_name() {
        let package = r#"{"_moduleAliases":{"~":".","@src":"src"}}"#;
        assert_eq!(named(package, "~/src/db").as_deref(), Some("api/src/db.ts"));
        assert_eq!(named(package, "@src/db").as_deref(), Some("api/src/db.ts"));
        assert_eq!(named(package, "@srcs/db"), None);
        assert_eq!(named("{}", "~/src/db"), None);
    }
}
