//! The Fix of a dependency advisory that reaches the project through a parent package (#643).
//!
//! Installing the transitive package's fixed version as a direct dependency does not change the
//! version the parent pulls in: the package manager resolves it inside the version ranges of the
//! parent's dependency tree (the parent's own range, or that of a package further down when the
//! package comes in at depth two or more). So the action is on the parent: it must pull in the
//! fixed transitive version.
//!
//! This module is the ONE producer of that sentence. The row's own Fix (the app's detail), the
//! Dependencies sheet and its JSON dataset, the workbook's Fix and worked example and the PDF's
//! data all read it from here, so they agree.
//!
//! Everything is read from the row's stored captures: the upgrade action (`dep_upgrade`, written
//! by the regroup from the lockfile's tree), the parent's version in the lockfile
//! ([`PARENT_VERSION_CAPTURE`]) and the advisory's fixed version. No registry is asked (#624 is
//! the later feature that names the parent version shipping the fix), so the sentence states the
//! requirement on the parent and does not name a parent version to upgrade to.

use std::collections::{BTreeMap, BTreeSet};

use super::{coordinate, version_key, Action, NAMED_PACKAGES, UPGRADE_CAPTURE};
use crate::dep_audit::DEP_AUDIT_RULE_ID;
use crate::onboard::Finding;

/// The row capture that stores the parent's version in the lockfile, read from the lockfile's tree
/// with the upgrade action. Several versions (a parent installed at more than one version, as in
/// workspace members) are stored sorted and comma separated.
pub const PARENT_VERSION_CAPTURE: &str = "dep_upgrade_parent_version";

/// One via row's facts: the parent to upgrade, its versions in the lockfile (empty for a row an
/// earlier build regrouped and no folder could fill), the transitive package and the minimum
/// version that fixes the row's advisory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParentUpgrade {
    pub parent: String,
    pub parent_versions: Vec<String>,
    pub package: String,
    pub fixed: String,
}

impl ParentUpgrade {
    /// The parent upgrade a dependency row stands for. `None` for any row that is not a via row
    /// with a fixed version: a direct dependency, an override, a package whose tree was not read
    /// and an advisory with no fixed version keep their own text.
    pub(crate) fn of(f: &Finding) -> Option<ParentUpgrade> {
        if f.rule_id != DEP_AUDIT_RULE_ID {
            return None;
        }
        let fixed = f
            .captures
            .get("osv_fixed_version")
            .map(|v| v.trim())
            .filter(|v| !v.is_empty())?;
        let Action::Via(parent) = Action::decode(f.captures.get(UPGRADE_CAPTURE)?)? else {
            return None;
        };
        let (package, _) = coordinate(f)?;
        let parent_versions = f
            .captures
            .get(PARENT_VERSION_CAPTURE)
            .map(|s| decode_versions(s))
            .unwrap_or_default();
        Some(ParentUpgrade {
            parent,
            parent_versions,
            package,
            fixed: fixed.to_string(),
        })
    }
}

/// The stored form of a parent's versions: sorted, once each, comma separated.
pub(super) fn encode_versions(versions: &BTreeSet<String>) -> String {
    let mut list: Vec<&String> = versions.iter().filter(|v| !v.is_empty()).collect();
    list.sort_by_key(|v| version_key(v));
    list.into_iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(",")
}

fn decode_versions(s: &str) -> Vec<String> {
    s.split(',')
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
        .collect()
}

/// `a`, `a or b`, `a, b or c`: no serial comma.
fn either(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// `a`, `a and b`, `a, b and c`: no serial comma.
fn all_of(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The parent every upgrade in `ups` names (the first, as a group has one), its versions in the
/// lockfile and the highest minimum fixed version of each transitive package, by package name.
fn gathered(ups: &[&ParentUpgrade]) -> Option<(String, Vec<String>, BTreeMap<String, String>)> {
    let parent = ups.first()?.parent.clone();
    let mut versions: Vec<String> = ups
        .iter()
        .flat_map(|u| u.parent_versions.iter().cloned())
        .collect::<BTreeSet<String>>()
        .into_iter()
        .collect();
    versions.sort_by_key(|v| version_key(v));
    let mut needs: BTreeMap<String, String> = BTreeMap::new();
    for u in ups {
        let entry = needs.entry(u.package.clone()).or_default();
        if entry.is_empty() || version_key(&u.fixed) > version_key(entry) {
            *entry = u.fixed.clone();
        }
    }
    Some((parent, versions, needs))
}

/// The Fix sentence for one or more via rows of one parent: "Upgrade web from version 1.0.0 to a
/// version that pulls in qs 6.2.0 or later. qs is not a direct dependency. It comes in through
/// web, so web is the package to upgrade." The current version is left out when it is not known.
/// `None` when `ups` is empty.
pub(crate) fn fix_text(ups: &[&ParentUpgrade]) -> Option<String> {
    let (parent, versions, needs) = gathered(ups)?;
    let from = if versions.is_empty() {
        String::new()
    } else {
        format!(" from version {}", either(&versions))
    };
    let mut named: Vec<String> = needs
        .iter()
        .take(NAMED_PACKAGES)
        .map(|(p, v)| format!("{p} {v} or later"))
        .collect();
    let more = needs.len().saturating_sub(NAMED_PACKAGES);
    if more > 0 {
        named.push(format!(
            "{more} more {}",
            if more == 1 { "package" } else { "packages" }
        ));
    }
    let not_direct = match needs.keys().next() {
        Some(only) if needs.len() == 1 => {
            format!("{only} is not a direct dependency. It comes in")
        }
        _ => "These packages are not direct dependencies. They come in".to_string(),
    };
    Some(format!(
        "Upgrade {parent}{from} to a version that pulls in {}. {not_direct} through {parent}, so \
         {parent} is the package to upgrade.",
        all_of(&named)
    ))
}

/// The Fix's short name: "Upgrade web to pull in qs 6.2.0 or later", or "Upgrade web to pull in
/// fixed dependencies" when it covers several packages.
pub(crate) fn label(ups: &[&ParentUpgrade]) -> Option<String> {
    let (parent, _, needs) = gathered(ups)?;
    Some(match needs.iter().next() {
        Some((p, v)) if needs.len() == 1 => format!("Upgrade {parent} to pull in {p} {v} or later"),
        _ => format!("Upgrade {parent} to pull in fixed dependencies"),
    })
}

/// The Fix's cause: the sentence, then what the client does with it, because the inspection
/// does not look up which parent version pulls the fix in (#624). The version ranges inside the
/// parent's dependency tree may already allow the fixed version, and no parent release may pull
/// it in yet: both are said. The parent is the direct dependency whose tree reaches the package at
/// any depth (web -> body-parser -> qs), so the cause speaks of the ranges inside the parent's
/// tree, never of the range the parent itself asks for, which may not name the package at all.
/// Checking those ranges offline from the lockfile is #827.
pub(crate) fn cause(ups: &[&ParentUpgrade]) -> Option<String> {
    let (parent, _, needs) = gathered(ups)?;
    let (fixed, override_for) = match needs.iter().next() {
        Some((p, v)) if needs.len() == 1 => (format!("{p} {v} or later"), p.clone()),
        _ => ("the fixed versions".to_string(), "each package".to_string()),
    };
    Some(format!(
        "{} This inspection does not look up which {parent} version does that. If the version \
         ranges inside {parent}'s dependency tree already allow {fixed}, updating the lockfile is \
         enough. Otherwise check the {parent} releases for one that does, and if none does yet, \
         add an override for {override_for} until one ships.",
        fix_text(ups)?
    ))
}
