//! `NeedlessComplexityChecker`: the deterministic detector for `STYLE-NEEDLESS-COMPLEXITY-1`
//! ("no double negatives in conditions, no fallback for a prop every caller supplies"). The design, the traps and the safe
//! twins are in `docs/design/2026-10-21_w29-detector-implementation.md` ("Wave D and 22e: the
//! specs", STYLE-NEEDLESS-COMPLEXITY-1).
//!
//! Registered in [`crate::arch_checker::all_checkers`] together with the corpus rule
//! `crates/rules/principles/javascript/style-needless-complexity-1.toml` (`javascript` domain).
//!
//! # Two shapes
//!
//! 1. [`ternary`]: a double negative, `!notReady ? a : b`. A single negated condition is
//!    correct and never reported. Every production ECMAScript file is read.
//! 2. [`optional_props`], [`fallback`] and [`call_sites`]: a TSX component prop declared optional
//!    that every place rendering the component passes with a value that cannot be `undefined`,
//!    while the component keeps a branch for its absence. Call sites are found through the
//!    re-export graph ARCH-ONE-IMPORT-PATH-1 builds
//!    ([`crate::one_import_path_checker::Model`]), and a component is skipped whenever any
//!    reference to it cannot be accounted for.
//!
//! # The law: false-negative, never false-positive
//!
//! A component with fewer than two callers in the app is left alone, and so is any component one of whose callers the check cannot see: a
//! package with published entry points, a spread at a call site, a value use of the component,
//! a namespace or dynamic import, a computed load, or a file it does not parse that names it.
//!
//! # Severity
//!
//! Always [`SEVERITY_MEDIUM`](crate::arch_checker::SEVERITY_MEDIUM): the checker contract forbids
//! emitting `low`. The corpus rule declares `max_severity = "low"`, which the report export
//! clamps down to.

mod call_sites;
mod fallback;
mod optional_props;
mod ternary;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashSet};

use crate::arch_checker::{ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_MEDIUM};
use crate::extract::clone::{classify_path, SkipReason};
use crate::extract::ecma_walk::parse_path;
use crate::extract::paths::emitted_js_paths;
use crate::extract::SourceLang;

use call_sites::{attributes, passed_value, Passed, Repo, Site};

pub const RULE_NEEDLESS_COMPLEXITY: &str = "STYLE-NEEDLESS-COMPLEXITY-1";

const RULE_IDS: &[&str] = &[RULE_NEEDLESS_COMPLEXITY];

/// The ECMAScript sources, the manifests and `tsconfig.json` (the import graph resolves path
/// aliases from it), and the template files whose mention of a component makes its callers
/// unknowable.
const INTEREST_GLOBS: &[&str] = &[
    "**/*.ts",
    "**/*.tsx",
    "**/*.js",
    "**/*.jsx",
    "**/*.mjs",
    "**/*.cjs",
    "**/package.json",
    "tsconfig.json",
    "**/tsconfig.json",
    "**/*.mdx",
    "**/*.vue",
    "**/*.svelte",
    "**/*.astro",
];

/// How many call sites a finding names before saying "and N more".
const SITES_SHOWN: usize = 4;

pub struct NeedlessComplexityChecker;

impl ArchChecker for NeedlessComplexityChecker {
    fn rule_ids(&self) -> &'static [&'static str] {
        RULE_IDS
    }

    fn interest_globs(&self) -> &'static [&'static str] {
        INTEREST_GLOBS
    }

    fn check(&self, repo: &RepoView<'_>) -> Vec<ArchViolation> {
        let emitted = emitted_js_paths(repo.files);
        let mut out = Vec::new();
        // Production files are reported on; test and story files are read only as callers.
        let mut production: Vec<usize> = Vec::new();
        let mut readable = Vec::new();
        let mut unparsed_code: HashSet<&str> = HashSet::new();
        for (path, source) in repo.files {
            let (is_production, is_read) = match classify_path(path, &emitted) {
                Ok(SourceLang::TypeScript | SourceLang::Tsx | SourceLang::JavaScript) => {
                    (true, true)
                }
                Err(SkipReason::TestPath) => (false, true),
                Ok(_) | Err(SkipReason::NotSource) => continue,
                Err(_) => (false, false),
            };
            let tree = if is_read {
                parse_path(path, source)
            } else {
                None
            };
            let Some(tree) = tree else {
                if crate::extract::ecma_walk::dialect_for(path).is_some() {
                    unparsed_code.insert(path.as_str());
                }
                continue;
            };
            if is_production {
                out.extend(ternary::check(path, source, &tree));
                production.push(readable.len());
            }
            readable.push((path.as_str(), source.as_str(), tree));
        }
        out.extend(needless_optional_props(
            repo.files,
            readable,
            &production,
            &unparsed_code,
        ));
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

fn needless_optional_props<'a>(
    files: &'a [(String, String)],
    readable: Vec<(&'a str, &'a str, tree_sitter::Tree)>,
    production: &[usize],
    unparsed_code: &HashSet<&str>,
) -> Vec<ArchViolation> {
    let has_candidates = production.iter().any(|&i| {
        let (path, source, tree) = &readable[i];
        path.ends_with(".tsx") && !optional_props::candidates(tree, source).is_empty()
    });
    if !has_candidates {
        return Vec::new();
    }
    let repo = Repo::new(files, readable, unparsed_code);
    let mut out = Vec::new();
    for &home in production {
        let file = &repo.parsed[home];
        if !file.path.ends_with(".tsx") || optional_props::is_component_library(file.path) {
            continue;
        }
        for candidate in optional_props::candidates(&file.tree, file.source) {
            let Some(sites) = repo.sites(home, &candidate) else {
                continue;
            };
            // Two callers in the app: a test that renders the component is not a second one.
            let in_app = sites
                .iter()
                .filter(|s| production.contains(&s.source_index))
                .count();
            if in_app < 2 {
                continue;
            }
            if let Some(v) = judge(&repo, home, &candidate, &sites) {
                out.push(v);
            }
        }
    }
    out
}

/// The members every call site passes although the component has a branch for their absence.
fn judge(
    repo: &Repo<'_>,
    home: usize,
    candidate: &optional_props::Candidate<'_>,
    sites: &[Site<'_>],
) -> Option<ArchViolation> {
    // The weakest value any call site passes for each member.
    let mut passed: BTreeMap<&str, Passed> = BTreeMap::new();
    for site in sites {
        let file = &repo.parsed[site.source_index];
        let attrs = attributes(site.element, file.source)?;
        for member in &candidate.members {
            let here = attrs
                .iter()
                .rev()
                .find(|(name, _)| name == &member.name)
                .map_or(Passed::Unknown, |(_, attr)| {
                    passed_value(*attr, file.tree.root_node(), file.source)
                });
            passed
                .entry(member.name.as_str())
                .and_modify(|weakest| *weakest = here.min(*weakest))
                .or_insert(here);
        }
    }
    // Each needless member with the line of the branch that never runs.
    let needless: Vec<(&optional_props::OptionalMember, usize)> = candidate
        .members
        .iter()
        .filter_map(|m| {
            let branch = match passed.get(m.name.as_str())? {
                Passed::Unknown => return None,
                Passed::Defined => m.branches.explicit,
                Passed::Truthy => m.branches.explicit.or(m.branches.truthiness),
            };
            Some((m, branch?))
        })
        .collect();
    let (first, _) = *needless.first()?;

    let home_path = repo.parsed[home].path;
    let names: Vec<String> = needless
        .iter()
        .map(|(m, _)| format!("`{}`", m.name))
        .collect();
    let mut branch_lines: Vec<usize> = needless.iter().map(|(_, l)| *l).collect();
    branch_lines.sort_unstable();
    branch_lines.dedup();
    let handled = if let [only] = branch_lines[..] {
        format!("line {only}")
    } else {
        let lines: Vec<String> = branch_lines.iter().map(usize::to_string).collect();
        format!("lines {}", crate::state_shape_checker::join_words(&lines))
    };
    let mut places: Vec<String> = sites
        .iter()
        .map(|s| format!("{}:{}", s.file, s.line))
        .collect();
    places.sort();
    let shown = places.iter().take(SITES_SHOWN).cloned().collect::<Vec<_>>();
    let more = places.len() - shown.len();
    let mut listed = crate::state_shape_checker::join_words(&shown);
    if more > 0 {
        listed = format!("{}, and {more} more", shown.join(", "));
    }
    let (subject, verb, them, their) = if needless.len() == 1 {
        (names[0].clone(), "is", "it", "its")
    } else {
        (
            crate::state_shape_checker::join_words(&names),
            "are",
            "them",
            "their",
        )
    };
    let message = format!(
        "{subject} {verb} declared optional in the props of `{component}` ({home_path}, line \
         {line}), but every one of the {count} places that render `{component}` passes {them} \
         with a value: {listed}. The component handles {their} absence at {handled}, a branch \
         that never runs. The app works the same either way. Declare {them} required and remove \
         that branch.",
        component = candidate.name,
        line = first.line,
        count = sites.len(),
    );
    Some(ArchViolation {
        grade: ViolationGrade::Defect,
        rule_id: RULE_NEEDLESS_COMPLEXITY.to_string(),
        file: home_path.to_string(),
        line: first.line,
        object: Some(candidate.name.clone()),
        message,
        // The corpus rule's `max_severity = "low"` clamps this at report time; the checker
        // contract forbids emitting `low` directly.
        severity: SEVERITY_MEDIUM,
    })
}
