//! Where a name leads: from file to file through imports, re-exports, packages of the repository,
//! classes and objects. Part of [`World`].

use super::facts::{Call, CallKind, Export};
use super::flow::{Id, Target, World};
use super::words;
use crate::extract::resolver::{normalize_join, parse_json_with_comments};

impl World<'_> {
    /// The file a specifier names. `Err(true)` when it should be in the repository and is not.
    pub(super) fn resolve(&self, importer: usize, specifier: &str) -> Result<usize, bool> {
        let from = self.path(importer);
        if let Some(f) = self
            .resolver
            .resolve(from, specifier)
            .and_then(|p| self.file(&p))
        {
            return Ok(f);
        }
        if ASSETS.iter().any(|a| specifier.ends_with(a)) {
            return Err(false);
        }
        if specifier.starts_with('.') || specifier.starts_with('/') {
            return Err(true);
        }
        if specifier.starts_with('#') {
            if let Some(f) = self.own_name(&self.own_names, from, specifier) {
                return Ok(f);
            }
        }
        // `paths` of a `tsconfig.json` with comments, which the resolver leaves out.
        if let Some(f) = self.own_name(&self.aliases, from, specifier) {
            return Ok(f);
        }
        // The aliases Next.js projects use, for a `tsconfig.json` that says it in a way the
        // resolver does not read (comments, `extends`, a bare `baseUrl`).
        let aliased = specifier
            .strip_prefix("@/")
            .or_else(|| specifier.strip_prefix("~/"))
            .or_else(|| specifier.strip_prefix("#/"));
        let bare = aliased.unwrap_or(specifier);
        for (dir, _) in self.manifests.iter().filter(|(d, _)| holds(d, from)) {
            for base in ["", "src", "app"] {
                let joined = normalize_join(&normalize_join(dir, base), bare);
                let as_relative = format!("./{joined}");
                if let Some(f) = self
                    .resolver
                    .resolve("", &as_relative)
                    .and_then(|p| self.file(&p))
                {
                    return Ok(f);
                }
            }
        }
        if aliased.is_some() || specifier.starts_with('#') {
            return Err(true);
        }
        if let Some(found) = self.resolve_package(specifier) {
            return found.ok_or(true);
        }
        let name = package_name(specifier);
        let known = specifier.starts_with("node:")
            || matches!(
                name,
                "next" | "react" | "react-dom" | "server-only" | "client-only"
            )
            || NODE_MODULES.contains(&name)
            // A package this check knows by its name needs no manifest that lists it.
            || name.starts_with("@supabase/")
            || words::is_auth_package(specifier)
            || self
                .manifests
                .iter()
                .filter(|(d, _)| holds(d, from))
                .any(|(_, deps)| deps.as_ref().is_none_or(|d| d.contains(name)))
            || self.manifests.is_empty()
            // Installed because another package needs it: it is in no list, and no folder here has
            // its name.
            || (!name.starts_with('@') && !self.is_folder_here(from, name));
        Err(!known)
    }

    fn is_folder_here(&self, from: &str, name: &str) -> bool {
        self.manifests
            .iter()
            .filter(|(d, _)| holds(d, from))
            .flat_map(|(dir, _)| ["", "src", "app"].map(|base| normalize_join(dir, base)))
            .any(|dir| self.folders.contains(&normalize_join(&dir, name)))
    }

    /// `"imports": { "#lib/*": "./src/lib/*.ts" }` of the nearest `package.json`.
    fn own_name(&self, lists: &[(String, OwnNames)], from: &str, specifier: &str) -> Option<usize> {
        let (dir, names) = lists.iter().find(|(d, _)| holds(d, from))?;
        names.iter().find_map(|(key, targets)| {
            let middle = match key.split_once('*') {
                Some((before, after)) => specifier.strip_prefix(before)?.strip_suffix(after)?,
                None => (key == specifier).then_some("")?,
            };
            targets.iter().find_map(|t| {
                let path = t.replace('*', middle);
                let path = normalize_join(dir, &path);
                self.file(&path).or_else(|| {
                    let found = self.resolver.resolve("", &format!("./{path}"))?;
                    self.file(&found)
                })
            })
        })
    }

    /// A package of the repository itself: `Some(None)` when its entry file is not there.
    fn resolve_package(&self, specifier: &str) -> Option<Option<usize>> {
        let name = package_name(specifier);
        let dir = self.packages.get(name)?;
        let rest = specifier[name.len()..].trim_start_matches('/');
        let manifest = normalize_join(dir, "package.json");
        let json = self
            .file(&manifest)
            .and_then(|f| parse_json_with_comments(self.source(f)));
        let mut tries: Vec<String> = Vec::new();
        if let Some(j) = &json {
            let key = if rest.is_empty() {
                ".".to_string()
            } else {
                format!("./{rest}")
            };
            if let Some(e) = j.get("exports") {
                let entry = e.get(&key).or_else(|| (key == ".").then_some(e));
                tries.extend(entry.into_iter().flat_map(strings_in));
            }
            if rest.is_empty() {
                for k in ["source", "types", "module", "main"] {
                    tries.extend(j.get(k).and_then(|v| v.as_str()).map(str::to_string));
                }
            }
        }
        let leaf = if rest.is_empty() { "index" } else { rest };
        tries.push(format!("src/{leaf}"));
        tries.push(leaf.to_string());
        Some(tries.iter().find_map(|t| {
            let joined = normalize_join(dir, t.trim_start_matches("./"));
            self.resolver
                .resolve("", &format!("./{joined}"))
                .and_then(|p| self.file(&p))
        }))
    }

    /// The function a module exports under `name`.
    pub(super) fn export(&self, file: usize, name: &str) -> Target {
        self.export_at(file, name, 0)
    }

    fn export_at(&self, file: usize, name: &str, depth: usize) -> Target {
        let missing = || Target::Missing {
            name: name.to_string(),
            from: self.path(file).to_string(),
        };
        let Some(facts) = self.facts(file) else {
            return missing();
        };
        if depth > 12 {
            return missing();
        }
        match facts.exports.get(name) {
            Some(Export::Local(local)) => self.named(file, local, depth + 1),
            Some(Export::From { specifier, origin }) => {
                self.import(file, specifier, origin, depth + 1)
            }
            None => {
                for star in &facts.stars {
                    match self.import(file, star, name, depth + 1) {
                        t @ Target::Func(_) => return t,
                        _ => continue,
                    }
                }
                if facts.damaged {
                    missing()
                } else {
                    Target::Unknown
                }
            }
        }
    }

    pub(super) fn import(&self, file: usize, specifier: &str, name: &str, depth: usize) -> Target {
        match self.resolve(file, specifier) {
            Ok(f) => self.export_at(f, name, depth),
            Err(true) => Target::Missing {
                name: name.to_string(),
                from: specifier.to_string(),
            },
            Err(false) => Target::External {
                specifier: specifier.to_string(),
                name: name.to_string(),
            },
        }
    }

    /// What a top level name of a file stands for.
    pub(super) fn top_level(&self, file: usize, name: &str) -> Target {
        self.named(file, name, 0)
    }

    fn named(&self, file: usize, name: &str, depth: usize) -> Target {
        let Some(facts) = self.facts(file).filter(|_| depth <= 12) else {
            return Target::Unknown;
        };
        if let Some(&f) = facts.by_name.get(name) {
            return match &facts.funcs[f].alias {
                Some(other) if other != name => self.named(file, other, depth + 1),
                _ => Target::Func((file, f)),
            };
        }
        match facts.imports.get(name) {
            Some((specifier, origin)) => self.import(file, specifier, origin, depth + 1),
            None => Target::Unknown,
        }
    }

    /// A class or a namespace is no function, so [`Self::top_level`] cannot give it: the file and
    /// the name it has there.
    fn owner(&self, file: usize, name: &str, depth: usize) -> Option<(usize, String)> {
        let facts = self.facts(file)?;
        if depth > 12 {
            return None;
        }
        if facts.classes.contains(name) || facts.by_name.contains_key(name) {
            return Some((file, name.to_string()));
        }
        let (specifier, origin) = facts.imports.get(name)?;
        let target = self.resolve(file, specifier).ok()?;
        self.exported_owner(target, origin, depth + 1)
    }

    fn exported_owner(&self, file: usize, name: &str, depth: usize) -> Option<(usize, String)> {
        if depth > 12 {
            return None;
        }
        let facts = self.facts(file)?;
        match facts.exports.get(name) {
            Some(Export::Local(local)) => self.owner(file, local, depth + 1),
            Some(Export::From { specifier, origin }) => {
                let f = self.resolve(file, specifier).ok()?;
                self.exported_owner(f, origin, depth + 1)
            }
            None => facts.stars.iter().find_map(|s| {
                let f = self.resolve(file, s).ok()?;
                self.exported_owner(f, name, depth + 1)
            }),
        }
    }

    /// `member` of a class, an object, or of what a constant was made with.
    fn member(&self, owner: (usize, String), member: &str, depth: usize) -> Option<Id> {
        let (file, name) = owner;
        let facts = self.facts(file)?;
        if depth > 12 {
            return None;
        }
        if let Some(&f) = facts.by_name.get(&format!("{name}.{member}")) {
            return Some((file, f));
        }
        if let Some(base) = facts.extends.get(&name) {
            return self.member(self.owner(file, base, 0)?, member, depth + 1);
        }
        let func = facts.funcs.get(*facts.by_name.get(&name)?)?;
        if !func.is_value {
            return None;
        }
        // `export const invoices = new InvoiceService(db)`, `= createInvoiceService()`.
        let made = func.calls.first()?;
        if made.path.len() != 1 {
            return None;
        }
        self.member(self.owner(file, made.root(), 0)?, member, depth + 1)
    }

    /// Where a call leads.
    pub(super) fn target(&self, id: Id, call: &Call) -> Target {
        let func = self.func(id);
        let Some(facts) = self.facts(id.0) else {
            return Target::Unknown;
        };
        let root = call.root();
        if call.path.len() == 1 {
            if call.kind == CallKind::New {
                return Target::Unknown;
            }
            if root == "import" {
                return match call.strings.first() {
                    Some(s) => self.import(id.0, s, "default", 0),
                    None => Target::Unknown,
                };
            }
            if func.locals.contains(root) && !func.is_value {
                // `const { listAll } = await import('@/lib/invoices')`.
                if let Some(t) = self.dynamic_import(id, root) {
                    return t;
                }
                return Target::Unknown;
            }
            return self.top_level(id.0, root);
        }
        let last = call.last().to_string();
        if root == "import" {
            // `(await import('@/lib/invoices')).listAll()`.
            return match call.on.and_then(|c| func.calls[c].strings.first()) {
                Some(s) => self.import(id.0, s, &last, 0),
                None => Target::Unknown,
            };
        }
        if let Some(specifier) = facts.namespaces.get(root) {
            return self.import(id.0, specifier, &last, 0);
        }
        let owner = if let Some(c) = call.on.map(|c| &func.calls[c]) {
            (c.path.len() == 1)
                .then(|| self.owner(id.0, c.root(), 0))
                .flatten()
        } else if root == "this" {
            func.name
                .split_once('.')
                .map(|(class, _)| (id.0, class.to_string()))
        } else if let Some(&c) = func.var_calls.get(root) {
            let made = &func.calls[c];
            (made.path.len() == 1)
                .then(|| self.owner(id.0, made.root(), 0))
                .flatten()
        } else if func.locals.contains(root) && !func.is_value {
            None
        } else {
            self.owner(id.0, root, 0)
        };
        if let Some((file, name)) = owner {
            if let Some(m) = self.member((file, name.clone()), &last, 0) {
                return Target::Func(m);
            }
            let is_ours = self.facts(file).is_some_and(|f| f.classes.contains(&name));
            if is_ours && call.path.len() == 2 {
                return Target::Missing {
                    name: last,
                    from: self.path(file).to_string(),
                };
            }
            return Target::Unknown;
        }
        if func.locals.contains(root) && !func.is_value {
            return Target::Unknown;
        }
        match facts.imports.get(root) {
            Some((specifier, _)) => match self.resolve(id.0, specifier) {
                Ok(_) => Target::Unknown,
                Err(true) => Target::Missing {
                    name: call.path.join("."),
                    from: specifier.clone(),
                },
                Err(false) => Target::External {
                    specifier: specifier.clone(),
                    name: last,
                },
            },
            None => Target::Unknown,
        }
    }

    fn dynamic_import(&self, id: Id, name: &str) -> Option<Target> {
        let func = self.func(id);
        let import = func
            .calls
            .iter()
            .find(|c| c.root() == "import" && c.path.len() == 1 && func.imported_names(c, name))?;
        Some(self.import(id.0, import.strings.first()?, name, 0))
    }
}

/// Whether `path` lies in folder `dir`.
pub(super) fn holds(dir: &str, path: &str) -> bool {
    dir.is_empty() || path.strip_prefix(dir).is_some_and(|r| r.starts_with('/'))
}

/// `@acme/db/client` gives `@acme/db`; `next/headers` gives `next`.
pub(super) fn package_name(specifier: &str) -> &str {
    let parts = if specifier.starts_with('@') { 2 } else { 1 };
    match specifier.match_indices('/').nth(parts - 1) {
        Some((at, _)) => &specifier[..at],
        None => specifier,
    }
}

/// What a `package.json` calls its own files by, with the files each name may stand for.
pub(super) type OwnNames = Vec<(String, Vec<String>)>;

pub(super) fn own_names(manifest: &serde_json::Value) -> OwnNames {
    let Some(names) = manifest.get("imports").and_then(|i| i.as_object()) else {
        return Vec::new();
    };
    let mut out: OwnNames = names
        .iter()
        .map(|(key, to)| (key.clone(), strings_in(to)))
        .collect();
    // The longest name wins, as in Node.js.
    out.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.0.cmp(&b.0)));
    out
}

/// The `paths` of a `tsconfig.json`, each from the folder the file stands in.
pub(super) fn aliases(config: &serde_json::Value) -> OwnNames {
    let options = config.get("compilerOptions");
    let base = options
        .and_then(|o| o.get("baseUrl")?.as_str())
        .unwrap_or(".");
    let Some(paths) = options.and_then(|o| o.get("paths")?.as_object()) else {
        return Vec::new();
    };
    let mut out: OwnNames = paths
        .iter()
        .map(|(key, to)| {
            let to = to.as_array().into_iter().flatten();
            let to = to.filter_map(|t| Some(format!("{base}/{}", t.as_str()?)));
            (key.clone(), to.collect())
        })
        .collect();
    out.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.0.cmp(&b.0)));
    out
}

pub(super) fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// What a file can load and is no code.
const ASSETS: &[&str] = &[
    ".json", ".css", ".scss", ".sass", ".less", ".svg", ".png", ".jpg", ".jpeg", ".gif", ".webp",
    ".avif", ".ico", ".md", ".mdx", ".txt", ".html", ".woff", ".woff2", ".wasm",
];

fn strings_in(value: &serde_json::Value) -> Vec<String> {
    match value {
        serde_json::Value::String(s) => vec![s.clone()],
        serde_json::Value::Object(o) => o.values().flat_map(strings_in).collect(),
        _ => Vec::new(),
    }
}

const NODE_MODULES: &[&str] = &[
    "crypto",
    "fs",
    "path",
    "util",
    "url",
    "stream",
    "buffer",
    "http",
    "https",
    "os",
    "zlib",
    "events",
    "child_process",
    "assert",
    "querystring",
    "async_hooks",
    "perf_hooks",
];
