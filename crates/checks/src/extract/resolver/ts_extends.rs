//! TypeScript and JavaScript: the `baseUrl` and `paths` a `tsconfig.json` ends up with after its
//! `extends` chain (#1003, #1066).
//!
//! The import graph the checks share and the importer search both resolve an alias through the
//! importer's nearest `tsconfig.json` with its `extends` followed, as `tsc` reads it: each config
//! it extends (a string or a list, later entries over earlier ones, the config's own options over
//! all of them), with `baseUrl` relative to the config that sets it and `paths` relative to
//! `baseUrl`, or to the config that sets `paths` when no `baseUrl` is set. An `extends` is
//! followed only to a file of the repository the inspection reads (`./base` also reads
//! `./base.json`). One that names a registry package, a missing file or a file that does not
//! parse makes the whole chain unknown, and nothing is inherited through it: the config resolves
//! through its own options only, as before the graph followed `extends`. A config is read as
//! `tsc` reads it, with `//` and `/* */` comments and trailing commas allowed (#1066); one that
//! still does not parse is the unread file the importer search names.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::Value;

use super::workspace::{json_unread_reason, UnreadManifest};
use super::{directory_of, normalize_join, parse_tsconfig, TsAliases, TsConfigFile, TsConfigs};

/// How many configs deep `extends` is followed; deeper is not followed.
const MAX_DEPTH: usize = 16;

/// The `baseUrl` and `paths` a config ends up with after `extends`.
#[derive(Debug, Default, Clone)]
struct Inherited {
    /// Resolved from the top of the repository.
    base_url: Option<String>,
    /// The map, with the folder of the config that set it.
    paths: Option<(HashMap<String, Vec<String>>, String)>,
}

/// The repository's files by path, to read the configs an `extends` names.
pub(super) struct ExtendedTsConfigs<'f> {
    bodies: HashMap<&'f str, &'f str>,
}

impl<'f> ExtendedTsConfigs<'f> {
    pub(super) fn new(files: &'f [(String, String)]) -> Self {
        Self {
            bodies: files
                .iter()
                .map(|(p, c)| (p.as_str(), c.as_str()))
                .collect(),
        }
    }

    /// Every `tsconfig.json` of the repository that does not parse, and every config an
    /// `extends` chain reaches from a `tsconfig.json` that does parse and that does not parse
    /// itself, sorted by path. The graph skips a `tsconfig.json` it cannot parse (its aliases
    /// are unknown), and nothing is inherited through a chain with such a config
    /// ([`Self::aliases`]), so each is a file the note names. A registry or missing `extends` is not here: it is not a
    /// file the inspection reads.
    pub(super) fn unread(&self, tsconfigs: &TsConfigs) -> Vec<UnreadManifest> {
        let mut unread: BTreeMap<&str, &'static str> = BTreeMap::new();
        for (path, body) in &self.bodies {
            let is_tsconfig = *path == "tsconfig.json" || path.ends_with("/tsconfig.json");
            if is_tsconfig && parse_tsconfig(body).is_none() {
                unread.insert(path, json_unread_reason(body));
            }
        }
        let mut seen: HashSet<String> = HashSet::new();
        let mut walk: Vec<(String, Option<Value>)> = tsconfigs
            .entries
            .iter()
            .map(|(dir, config)| (dir.clone(), config.extends.clone()))
            .collect();
        while let Some((dir, extends)) = walk.pop() {
            let bases: Vec<&str> = match &extends {
                Some(Value::String(one)) => vec![one.as_str()],
                Some(Value::Array(many)) => many.iter().filter_map(Value::as_str).collect(),
                _ => Vec::new(),
            };
            for base in bases {
                let Some(path) = self.extended_path(&dir, base) else {
                    continue;
                };
                if !seen.insert(path.clone()) {
                    continue;
                }
                let Some((key, body)) = self.bodies.get_key_value(path.as_str()) else {
                    continue;
                };
                match parse_tsconfig(body) {
                    Some(parsed) => walk.push((directory_of(&path).to_string(), parsed.extends)),
                    None => {
                        unread.insert(key, json_unread_reason(body));
                    }
                }
            }
        }
        unread
            .into_iter()
            .map(|(path, reason)| UnreadManifest {
                path: path.to_string(),
                reason,
            })
            .collect()
    }

    /// The `baseUrl` and `paths` a `config` in `dir` that extends others ends up with, for the
    /// import graph ([`TsConfigs`]). `None` when it extends nothing or when a config of its chain
    /// cannot be read: the caller then resolves through the config's own options only.
    pub(super) fn aliases(&self, dir: &str, config: &TsConfigFile) -> Option<TsAliases> {
        config.extends.as_ref()?;
        let mut seen = HashSet::new();
        let inherited = self.inherited(dir, config, &mut seen, 0)?;
        Some(match inherited.paths {
            Some((paths, paths_dir)) => TsAliases {
                base_url: inherited.base_url.unwrap_or(paths_dir),
                paths,
            },
            None => TsAliases {
                base_url: inherited.base_url.unwrap_or_else(|| dir.to_string()),
                paths: HashMap::new(),
            },
        })
    }

    /// The options `config` (in `dir`) ends up with, or `None` when a config of its chain
    /// cannot be read.
    fn inherited(
        &self,
        dir: &str,
        config: &TsConfigFile,
        seen: &mut HashSet<String>,
        depth: usize,
    ) -> Option<Inherited> {
        if depth > MAX_DEPTH {
            return None;
        }
        let mut out = Inherited::default();
        let bases: Vec<&str> = match &config.extends {
            None => Vec::new(),
            Some(Value::String(one)) => vec![one.as_str()],
            Some(Value::Array(many)) => many
                .iter()
                .map(Value::as_str)
                .collect::<Option<Vec<&str>>>()?,
            Some(_) => return None,
        };
        for base in bases {
            let path = self.extended_path(dir, base)?;
            if !seen.insert(path.clone()) {
                return None; // a cycle
            }
            let body = self.bodies.get(path.as_str())?;
            let parsed: TsConfigFile = parse_tsconfig(body)?;
            let from_base = self.inherited(directory_of(&path), &parsed, seen, depth + 1)?;
            seen.remove(&path);
            if from_base.base_url.is_some() {
                out.base_url = from_base.base_url;
            }
            if from_base.paths.is_some() {
                out.paths = from_base.paths;
            }
        }
        let own = &config.compiler_options;
        if let Some(base_url) = &own.base_url {
            out.base_url = Some(normalize_join(dir, base_url));
        }
        if !own.paths.is_empty() {
            out.paths = Some((own.paths.clone(), dir.to_string()));
        }
        Some(out)
    }

    /// The file of the repository an `extends` entry written in a config in `dir` names: a
    /// relative path, as written or with `.json` added. A package name is not followed.
    fn extended_path(&self, dir: &str, extends: &str) -> Option<String> {
        if !(extends.starts_with("./") || extends.starts_with("../")) {
            return None;
        }
        let path = normalize_join(dir, extends);
        if self.bodies.contains_key(path.as_str()) {
            return Some(path);
        }
        let with_json = format!("{path}.json");
        self.bodies
            .contains_key(with_json.as_str())
            .then_some(with_json)
    }
}
