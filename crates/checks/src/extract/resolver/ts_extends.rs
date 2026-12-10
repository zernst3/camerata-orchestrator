//! TypeScript and JavaScript: a `tsconfig.json` `paths` alias the importer's nearest config
//! inherits through `extends` (#1003).
//!
//! The graph reads the nearest `tsconfig.json`'s own `baseUrl` and `paths` only. Here its
//! `extends` is followed too, as `tsc` reads it: each config it extends (a string or a list,
//! later entries over earlier ones, the config's own options over all of them), with `baseUrl`
//! relative to the config that sets it and `paths` relative to `baseUrl`, or to the config that
//! sets `paths` when no `baseUrl` is set. An `extends` is followed only to a file of the
//! repository the inspection reads (`./base` also reads `./base.json`). One that names a
//! registry package, a missing file or a file that does not parse makes the whole chain unknown,
//! and nothing is resolved through it: a later config the search could not read might have
//! replaced the alias.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use super::{directory_of, normalize_join, resolve_paths_alias, TsConfigFile, TsConfigs};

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

    /// The file a bare `specifier` written in `importer` names through an alias its nearest
    /// `tsconfig.json` inherits, if any.
    pub(super) fn resolve(
        &self,
        importer: &str,
        specifier: &str,
        tsconfigs: &TsConfigs,
        path_set: &HashSet<&str>,
    ) -> Option<String> {
        let (dir, config) = tsconfigs.nearest(importer)?;
        config.extends.as_ref()?;
        let mut seen = HashSet::new();
        let inherited = self.inherited(dir, config, &mut seen, 0)?;
        let (paths, paths_dir) = inherited.paths?;
        let base_url = inherited.base_url.unwrap_or(paths_dir);
        resolve_paths_alias(&base_url, &paths, specifier, path_set)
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
            let parsed: TsConfigFile = serde_json::from_str(body).ok()?;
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
