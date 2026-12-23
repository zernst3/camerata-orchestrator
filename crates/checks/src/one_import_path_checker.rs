//! `OneImportPathChecker`: the deterministic detector for `ARCH-ONE-IMPORT-PATH-1` ("a symbol
//! has one import path"). The algorithm and its false-positive traps are specified in
//! `docs/design/2026-10-21_w29-detector-implementation.md` ("ARCH-ONE-IMPORT-PATH-1: the
//! canonical-symbol algorithm and its traps"); this module implements that version, not the
//! older "symbol to paths" idea.
//!
//! Registered in [`crate::arch_checker::all_checkers`] together with the corpus rule
//! `crates/rules/principles/javascript/arch-one-import-path-1.toml` (`javascript` domain).
//!
//! # The rule applies to index barrels
//!
//! A split between a symbol's origin file and an `index` barrel IS a violation. Owner ruling,
//! 2026-10-21 ("that is the rule working as intended"), recorded in
//! `docs/decisions/2026-10-28_consistency_rules_scope.md`: work order section 7's "non-index
//! modules" wording does not exempt index barrels from the one-home rule.
//!
//! # How it decides
//!
//! 1. Build each ECMA file's export surface ([`crate::extract::exports`]): its own names,
//!    its named re-exports (origin AND exported name, plus whether the edge is type-only) and
//!    its star re-exports. `import { a } from './x'; export { a };` is read as the re-export it
//!    is. Specifiers are resolved with [`EcmaResolver`], the same resolution the import graph
//!    uses (nearest-ancestor `tsconfig.json`, TypeScript `paths` matching).
//! 2. Canonicalize `(file, name)` through the re-export edges to the `(origin_file,
//!    origin_name)` that really defines it. Own exports win over star re-exports; a star never
//!    carries `default`; two star sources that both supply the name, a re-export cycle, an
//!    opaque (unresolvable) star source, or a type-only re-export edge (a name that may be both
//!    a type and a value is only partly reachable through it) make the name uncertain, and an
//!    uncertain name is skipped, never guessed.
//! 3. Every named or default import becomes a use of a canonical symbol, reached through a
//!    resolved target file. Group by canonical symbol; the distinct targets are the "paths".
//! 4. Drop importers that are not application code (test, fixture, mock, e2e, story, script and
//!    example files), type-only imports, importers inside the directory subtree of any module
//!    that re-exports the symbol (a barrel's own internals import their siblings directly by
//!    convention; for a package's entry point that is the whole package), importers inside the
//!    origin file's own folder (origin siblings, for the same cycle-avoidance reason), and a
//!    direct importer the barrel itself loads (importing through the barrel would close an
//!    import cycle). Flag when two or more distinct targets remain.
//! 5. A direct import can have a reason the imports do not show: a smaller bundle, client code
//!    kept out of the server or the reverse. Only an importer that loads the barrel anyway has
//!    provably none, and only then is the split a [`ViolationGrade::Defect`]. Every other split,
//!    and one with a comment at the direct import, is held as [`ViolationGrade::Review`].
//!
//! Keying the group on the canonical symbol is what catches the rule's real case (the same
//! symbol imported from its origin AND from a barrel: two different resolved files), while
//! keying the paths on RESOLVED targets keeps `./utils` versus `../a/utils`, or a tsconfig
//! alias versus a relative path to the same file, from ever counting as two paths. A committed
//! `X.js` beside `X.ts` / `X.tsx` is treated as build output and ignored entirely.
//!
//! # Documented limits (all false-negative, by design)
//!
//! - A re-exporter (or an origin file) at the repo root (directory `""`) has the whole repo as
//!   its subtree, so it excludes every importer and the symbol is never flagged.
//! - The exclusion uses the UNION of every re-exporting module's folder for the symbol. In a
//!   monorepo where every package has a root barrel, that hides splits INSIDE a package: once
//!   any outside file imports the package through its root barrel, the whole package folder is
//!   "inside the barrel". Known and accepted; it only ever hides findings.
//! - `import * as ns`, side-effect imports, dynamic `import()` / `require()` and re-export
//!   statements are not importers (which members `ns` uses is unknown without member-access
//!   analysis).
//! - Specifiers that spell a TypeScript source with a `.js` suffix (NodeNext style) resolve
//!   only when that `.js` file exists; otherwise the edge is dropped.
//! - A re-export no one imports both ways is not flagged: there is no verifiable split.
//!
//! # Severity
//!
//! Always [`SEVERITY_MEDIUM`]: the checker contract forbids emitting `low`. The corpus rule
//! declares `max_severity = "low"`, which the report export clamps down to (see
//! `report_export::clamp_to_rule_max_severity`).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::arch_checker::{ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_MEDIUM};
use crate::dead_code_checker::exclusions::is_test_file;
use crate::dead_code_checker::manifests::Packages;
use crate::extract::resolver::EcmaResolver;
use crate::extract::{self, ImportKind, SourceLang};

pub const RULE_ONE_IMPORT_PATH: &str = "ARCH-ONE-IMPORT-PATH-1";

const RULE_IDS: &[&str] = &[RULE_ONE_IMPORT_PATH];

/// The ECMA source files the export extractor reads, plus `tsconfig.json` (the resolver reads
/// `compilerOptions.paths` aliases from it, and the Layer-2 runner only loads files matching
/// the armed checkers' interest globs, so the alias config must be declared here too) and
/// `package.json` (it says which barrel is a package's entry point).
const INTEREST_GLOBS: &[&str] = &[
    "**/*.ts",
    "**/*.tsx",
    "**/*.js",
    "**/*.jsx",
    "**/*.mjs",
    "**/*.cjs",
    "tsconfig.json",
    "**/tsconfig.json",
    "package.json",
    "**/package.json",
];

/// How many importers a finding names per path before saying "and N more".
const IMPORTERS_SHOWN_PER_PATH: usize = 3;

/// Re-export chains deeper than this are treated as uncertain (a runaway guard on top of the
/// cycle guard; real barrels nest two or three deep).
const MAX_CHAIN_DEPTH: usize = 32;

pub struct OneImportPathChecker;

impl ArchChecker for OneImportPathChecker {
    fn rule_ids(&self) -> &'static [&'static str] {
        RULE_IDS
    }

    fn interest_globs(&self) -> &'static [&'static str] {
        INTEREST_GLOBS
    }

    fn check(&self, repo: &RepoView<'_>) -> Vec<ArchViolation> {
        let resolver = EcmaResolver::new(repo.files);
        let model = Model::build(repo.files, &resolver);
        let (usages, loads) = model.collect_usages(repo.files, &resolver);
        let packages = Packages::load(repo.files);

        let mut out: Vec<ArchViolation> = usages
            .into_iter()
            .filter_map(|((origin_file, name), group)| {
                judge_group(&origin_file, &name, &group, &loads, &packages)
            })
            .collect();
        out.sort_by(|a, b| {
            (a.file.as_str(), a.line, a.message.as_str()).cmp(&(
                b.file.as_str(),
                b.line,
                b.message.as_str(),
            ))
        });
        out
    }
}

// ─── the re-export model ────────────────────────────────────────────────────────────────

/// One re-exporting statement on a symbol's chain: the file that holds it and its line.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Hop {
    file: String,
    line: usize,
}

/// A name's canonical identity, with the re-export statements it was reached through
/// (outermost first; empty when the name was reached at its origin).
#[derive(Debug, Clone)]
struct Found {
    origin_file: String,
    origin_name: String,
    hops: Vec<Hop>,
}

#[derive(Debug, Clone)]
enum Canon {
    Found(Found),
    /// The module does not (provably) export the name.
    Absent,
    /// The name cannot be pinned to one origin: a cycle, an ambiguous star, a duplicate
    /// export, an opaque star source or an over-deep chain. Skipped, never guessed.
    Uncertain,
}

/// A named re-export entry: `target` is `None` when the specifier does not resolve to a repo
/// file (an external package), in which case the name is exported but its origin is unknown.
struct NamedEdge {
    target: Option<String>,
    origin: String,
    line: usize,
    /// `export type { A } from` / `export { type A } from`: only the TYPE meaning of the name
    /// passes through, so a same-named value is not reachable by this edge.
    type_only: bool,
}

#[derive(Default)]
struct Module {
    own: BTreeSet<String>,
    named: BTreeMap<String, Vec<NamedEdge>>,
    /// `(resolved target or None when unresolvable, line)`.
    stars: Vec<(Option<String>, usize)>,
}

type Memo = HashMap<(String, String), Canon>;

/// The repository's ECMAScript re-export graph. Also the import graph STYLE-NEEDLESS-COMPLEXITY-1
/// follows to a component's call sites ([`Model::origin`]).
pub(crate) struct Model {
    modules: HashMap<String, Module>,
}

impl Model {
    /// The file and name that really define `name` as exported by `file`, followed through
    /// re-exports; `None` when the name is absent there or its origin is uncertain.
    pub(crate) fn origin(&self, file: &str, name: &str) -> Option<(String, String)> {
        match self.canonicalize(file, name, &mut Vec::new(), &mut Memo::new()) {
            Canon::Found(found) => Some((found.origin_file, found.origin_name)),
            Canon::Absent | Canon::Uncertain => None,
        }
    }

    pub(crate) fn build(files: &[(String, String)], resolver: &EcmaResolver<'_>) -> Self {
        let emitted = crate::extract::paths::emitted_js_paths(files);
        let mut modules = HashMap::new();
        for (path, content) in files {
            let Some(lang) = ecma_lang(path) else {
                continue;
            };
            if emitted.contains(path.as_str()) {
                continue;
            }
            let surface = extract::exports(lang, content);
            let mut m = Module {
                own: surface.own.into_iter().collect(),
                ..Module::default()
            };
            for re in surface.named_re_exports {
                m.named.entry(re.exported).or_default().push(NamedEdge {
                    target: resolver.resolve(path, &re.specifier),
                    origin: re.origin,
                    line: re.line,
                    type_only: re.type_only,
                });
            }
            for star in surface.star_re_exports {
                m.stars
                    .push((resolver.resolve(path, &star.specifier), star.line));
            }
            modules.insert(path.clone(), m);
        }
        Self { modules }
    }

    /// Canonicalize `(file, name)` to the file and name that really define it.
    fn canonicalize(
        &self,
        file: &str,
        name: &str,
        path: &mut Vec<(String, String)>,
        memo: &mut Memo,
    ) -> Canon {
        let key = (file.to_string(), name.to_string());
        if let Some(hit) = memo.get(&key) {
            return hit.clone();
        }
        if path.contains(&key) || path.len() >= MAX_CHAIN_DEPTH {
            // A cycle (or runaway chain). Not memoized: it depends on the path taken.
            return Canon::Uncertain;
        }
        path.push(key.clone());
        let result = self.canonicalize_step(file, name, path, memo);
        path.pop();
        // Only a path-independent outcome may be reused. `Uncertain` can come from a cycle
        // that exists only relative to this path, so it is recomputed.
        if !matches!(result, Canon::Uncertain) {
            memo.insert(key, result.clone());
        }
        result
    }

    fn canonicalize_step(
        &self,
        file: &str,
        name: &str,
        path: &mut Vec<(String, String)>,
        memo: &mut Memo,
    ) -> Canon {
        let Some(module) = self.modules.get(file) else {
            return Canon::Absent;
        };
        let named = module.named.get(name);
        let is_own = module.own.contains(name);
        // A name that is both declared and re-exported is a syntax error in a real module.
        // Whatever the parse saw, do not guess.
        if is_own && named.is_some() {
            return Canon::Uncertain;
        }
        if is_own {
            return Canon::Found(Found {
                origin_file: file.to_string(),
                origin_name: name.to_string(),
                hops: Vec::new(),
            });
        }
        if let Some(edges) = named {
            let [edge] = edges.as_slice() else {
                return Canon::Uncertain;
            };
            // A name that can be both a type and a value is only partly reachable through a
            // type-only edge; which meaning an importer wants is unknowable here. Skip.
            if edge.type_only {
                return Canon::Uncertain;
            }
            let Some(target) = &edge.target else {
                return Canon::Absent;
            };
            return match self.canonicalize(target, &edge.origin, path, memo) {
                Canon::Found(mut f) => {
                    f.hops.insert(
                        0,
                        Hop {
                            file: file.to_string(),
                            line: edge.line,
                        },
                    );
                    Canon::Found(f)
                }
                other => other,
            };
        }
        // `export *` never forwards `default`.
        if name == "default" || module.stars.is_empty() {
            return Canon::Absent;
        }
        let mut hit: Option<Found> = None;
        let mut opaque = false;
        for (target, line) in &module.stars {
            let Some(target) = target else {
                opaque = true;
                continue;
            };
            match self.canonicalize(target, name, path, memo) {
                Canon::Found(mut f) => {
                    if hit.is_some() {
                        return Canon::Uncertain; // two star sources supply the name
                    }
                    f.hops.insert(
                        0,
                        Hop {
                            file: file.to_string(),
                            line: *line,
                        },
                    );
                    hit = Some(f);
                }
                Canon::Absent => {}
                Canon::Uncertain => return Canon::Uncertain,
            }
        }
        match hit {
            // An external star source might supply the same name: not provable either way.
            Some(_) if opaque => Canon::Uncertain,
            Some(f) => Canon::Found(f),
            None => Canon::Absent,
        }
    }

    /// Every named/default value import in the repo, canonicalized, grouped by canonical symbol,
    /// and the files each file loads when it is loaded itself.
    fn collect_usages(
        &self,
        files: &[(String, String)],
        resolver: &EcmaResolver<'_>,
    ) -> (BTreeMap<(String, String), Vec<Usage>>, Loads) {
        let mut groups: BTreeMap<(String, String), Vec<Usage>> = BTreeMap::new();
        let mut loads = Loads::default();
        let mut memo = Memo::new();
        let emitted = crate::extract::paths::emitted_js_paths(files);
        for (importer, content) in files {
            let Some(lang) = ecma_lang(importer) else {
                continue;
            };
            if emitted.contains(importer.as_str()) {
                continue;
            }
            for imp in extract::imports(lang, content) {
                // A type-only import is erased: it loads nothing and is no path to the symbol.
                if imp.type_only || imp.kind == ImportKind::Dynamic {
                    continue;
                }
                let Some(target) = resolver.resolve(importer, &imp.specifier) else {
                    continue;
                };
                if target == *importer {
                    continue;
                }
                loads.add(importer, &target);
                let name = match (imp.kind, imp.names.as_slice()) {
                    (ImportKind::Named, [n]) => n.clone(),
                    (ImportKind::Default, _) => "default".to_string(),
                    _ => continue,
                };
                let Canon::Found(found) =
                    self.canonicalize(&target, &name, &mut Vec::new(), &mut memo)
                else {
                    continue;
                };
                groups
                    .entry((found.origin_file, found.origin_name))
                    .or_default()
                    .push(Usage {
                        importer: importer.clone(),
                        commented: has_comment_at(content, imp.line),
                        target,
                        hops: found.hops,
                    });
            }
        }
        (groups, loads)
    }
}

/// The static, runtime import edges of the repository: what loading a file loads with it.
#[derive(Default)]
struct Loads(HashMap<String, BTreeSet<String>>);

impl Loads {
    fn add(&mut self, from: &str, to: &str) {
        self.0
            .entry(from.to_string())
            .or_default()
            .insert(to.to_string());
    }

    fn directly(&self, from: &str, to: &str) -> bool {
        self.0.get(from).is_some_and(|t| t.contains(to))
    }

    /// Whether loading `from` loads `to`, over any number of imports.
    fn reaches(&self, from: &str, to: &str) -> bool {
        let mut seen: BTreeSet<&str> = BTreeSet::from([from]);
        let mut queue = vec![from];
        while let Some(current) = queue.pop() {
            for next in self.0.get(current).into_iter().flatten() {
                if next == to {
                    return true;
                }
                if seen.insert(next) {
                    queue.push(next);
                }
            }
        }
        false
    }
}

/// Whether the 1-based `line` carries a trailing comment or follows a comment line.
fn has_comment_at(content: &str, line: usize) -> bool {
    let at = |n: usize| n.checked_sub(1).and_then(|i| content.lines().nth(i));
    let trailing = at(line).is_some_and(|l| {
        l.split_once(';')
            .is_some_and(|(_, rest)| rest.contains("//") || rest.contains("/*"))
    });
    trailing
        || at(line.saturating_sub(1)).is_some_and(|l| {
            let l = l.trim();
            l.starts_with("//") || l.ends_with("*/")
        })
}

fn ecma_lang(path: &str) -> Option<SourceLang> {
    match extract::lang_for_path(path) {
        Some(l @ (SourceLang::TypeScript | SourceLang::Tsx | SourceLang::JavaScript)) => Some(l),
        _ => None,
    }
}

/// One import of a canonical symbol: who imported it, which resolved file they reached it
/// through, and the re-export statements between that file and the origin.
struct Usage {
    importer: String,
    /// A comment stands at the import: it may give the reason for the path.
    commented: bool,
    target: String,
    hops: Vec<Hop>,
}

// ─── the verdict ────────────────────────────────────────────────────────────────────────

/// Folders of code that is not part of the application, beyond the ones [`is_test_file`] knows.
const NOT_APPLICATION_SEGMENTS: &[&str] = &[
    "mocks",
    "mock",
    "scripts",
    "examples",
    "example",
    "docs",
    ".storybook",
];

fn is_application_code(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let file = lower.rsplit('/').next().unwrap_or("");
    !is_test_file(path)
        && ![".mock.", ".mocks.", ".fixture.", ".fixtures.", ".story."]
            .iter()
            .any(|mark| file.contains(mark))
        && !directory_of(&lower)
            .split('/')
            .any(|s| NOT_APPLICATION_SEGMENTS.contains(&s))
}

/// The folder whose files reach the symbol without `barrel`: the barrel's own, or the whole
/// package when the barrel is its entry point (`index.*` or `src/index.*` of a package folder).
fn inside_folder<'a>(barrel: &'a str, packages: &'a Packages) -> &'a str {
    let dir = directory_of(barrel);
    let is_index = barrel
        .rsplit('/')
        .next()
        .is_some_and(|f| f.starts_with("index."));
    match packages.nearest(barrel) {
        Some(package) if is_index && dir.strip_suffix("/src") == Some(package.dir.as_str()) => {
            &package.dir
        }
        _ => dir,
    }
}

/// The first importer that loads one path to the symbol and still takes another: a direct import
/// that keeps nothing out, because the re-exporting file is loaded anyway. Returned as
/// `(importer, re-exporting file)`.
fn needless_detour<'a>(counted: &[&'a Usage], loads: &Loads) -> Option<(&'a str, &'a str)> {
    counted.iter().filter(|u| !u.commented).find_map(|direct| {
        counted
            .iter()
            .filter(|outer| outer.target != direct.target)
            .filter(|outer| {
                outer.hops.iter().skip(1).any(|h| h.file == direct.target)
                    || (direct.hops.is_empty() && !outer.hops.is_empty())
            })
            .find(|outer| loads.directly(&direct.importer, &outer.target))
            .map(|outer| (direct.importer.as_str(), outer.target.as_str()))
    })
}

fn judge_group(
    origin_file: &str,
    name: &str,
    group: &[Usage],
    loads: &Loads,
    packages: &Packages,
) -> Option<ArchViolation> {
    // Every module that re-exports this symbol, on any importer's chain. Its directory subtree
    // is "inside the barrel", where importing siblings directly is the convention.
    // The origin's own folder is excluded the same way: its siblings import it directly for the
    // same cycle-avoidance reason, whichever folder the barrel happens to live in.
    let mut barrel_dirs: BTreeSet<&str> = group
        .iter()
        .flat_map(|u| u.hops.iter().map(|h| inside_folder(&h.file, packages)))
        .collect();
    barrel_dirs.insert(directory_of(origin_file));

    let counted: Vec<&Usage> = group
        .iter()
        .filter(|u| is_application_code(&u.importer))
        .filter(|u| {
            !barrel_dirs
                .iter()
                .any(|dir| is_inside_dir(&u.importer, dir))
        })
        .collect();
    // An importer that a barrel loads goes around that barrel to avoid an import cycle.
    let barrels: BTreeSet<&str> = counted
        .iter()
        .filter(|u| !u.hops.is_empty())
        .map(|u| u.target.as_str())
        .collect();
    let counted: Vec<&Usage> = counted
        .into_iter()
        .filter(|u| {
            !barrels.iter().any(|b| {
                *b != u.target && !loads.directly(&u.importer, b) && loads.reaches(b, &u.importer)
            })
        })
        .collect();

    let mut by_target: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for u in &counted {
        by_target
            .entry(u.target.as_str())
            .or_default()
            .insert(u.importer.as_str());
    }
    if by_target.len() < 2 {
        return None;
    }

    // The re-export statements actually carrying the split importers. Attributed to the first
    // by (file, line) so the finding is stable.
    let hops: BTreeSet<&Hop> = counted.iter().flat_map(|u| u.hops.iter()).collect();
    let first = hops.iter().next()?;

    let paths = by_target
        .iter()
        .map(|(target, importers)| describe_path(target, importers, origin_file))
        .collect::<Vec<_>>()
        .join("; ");
    let sites = hops
        .iter()
        .map(|h| format!("{}:{}", h.file, h.line))
        .collect::<Vec<_>>()
        .join(", ");
    let subject = if name == "default" {
        format!("The default export of `{origin_file}`")
    } else {
        format!("`{name}` (defined in `{origin_file}`)")
    };
    let (grade, reason) = match needless_detour(&counted, loads) {
        Some((importer, barrel)) => (
            ViolationGrade::Defect,
            format!(
                "`{importer}` loads `{barrel}` as well, so its direct import keeps nothing out."
            ),
        ),
        None => (
            ViolationGrade::Review,
            "Some direct imports are there on purpose, to keep a bundle small or to keep server \
             and browser code apart: such an import is correct."
                .to_string(),
        ),
    };
    let message = format!(
        "{subject} is imported by code outside the re-exporting module's folder through {} \
         different paths: {paths}. The re-export at {sites} is what makes each path work. \
         The app runs the same either way; one path makes a rename or a move easier. {reason} \
         Pick one home for it, either the file that defines it or one barrel. If the barrel, \
         route every importer through it; if the file that defines it, remove the re-export.",
        by_target.len(),
    );
    Some(ArchViolation {
        grade,
        rule_id: RULE_ONE_IMPORT_PATH.to_string(),
        file: first.file.clone(),
        line: first.line,
        object: Some(name.to_string()),
        message,
        // The corpus rule's `max_severity = "low"` is expected to clamp this at report time;
        // the checker contract forbids emitting `low` directly.
        severity: SEVERITY_MEDIUM,
    })
}

/// `` `path` (the origin, used by a, b, c and 2 more) ``.
fn describe_path(target: &str, importers: &BTreeSet<&str>, origin_file: &str) -> String {
    let shown: Vec<&str> = importers
        .iter()
        .take(IMPORTERS_SHOWN_PER_PATH)
        .copied()
        .collect();
    let more = importers.len().saturating_sub(shown.len());
    let mut users = shown.join(", ");
    if more > 0 {
        users.push_str(&format!(" and {more} more"));
    }
    let role = if target == origin_file {
        "the origin, "
    } else {
        ""
    };
    format!("`{target}` ({role}used by {users})")
}

fn directory_of(path: &str) -> &str {
    path.rfind('/').map_or("", |i| &path[..i])
}

/// Whether `path` lies in `dir`'s subtree. The empty dir is the repo root, i.e. everything.
fn is_inside_dir(path: &str, dir: &str) -> bool {
    dir.is_empty() || path.strip_prefix(dir).is_some_and(|r| r.starts_with('/'))
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod rule_text_tests;
