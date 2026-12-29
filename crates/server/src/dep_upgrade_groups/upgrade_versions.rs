//! What one upgrade group moves: the current version, the target version, whether the change
//! crosses a major version and how many advisories it closes (#1609).
//!
//! This module is the ONE producer of those facts and of the sentence that states them. The
//! group's name and summary on the review screen, the workbook, the tickets, the PDF and
//! `json/inspection.json` all read it, so they cannot disagree. It is pure: it reads only what
//! each row stores (its snippet, its fixed version, its advisory id and the upgrade action the
//! regroup wrote), so a recheck of a saved inspection states the same with no folder and no model
//! call.
//!
//! An unreadable version is never compared: the change is then unknown, never "within one major
//! version". [`super::version_key`] reads an unreadable part as 0, which is fine for an order and
//! would make an unreadable version look like a real one here.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use super::parent_upgrade::all_of;
use super::{coordinate, need_of, one_version, Chain, Need, ParentUpgrade, NAMED_PACKAGES};
use crate::dep_audit::fixed_version::{self, FixedVersion};
use crate::dep_audit::{ADVISORY_CAPTURE, DEP_AUDIT_RULE_ID};
use crate::onboard::Finding;

/// What a group whose upgrade crosses a major version says, on every surface.
pub(crate) const MAJOR_SENTENCE: &str = "Major version: check the release notes before upgrading.";

/// What a group says when it cannot be told whether the upgrade crosses a major version.
pub(crate) const UNKNOWN_SENTENCE: &str =
    "Version change unknown: check the release notes before upgrading.";

/// How far an upgrade moves a package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VersionChange {
    /// The major number changes, or the minor number of a 0.x version.
    Major,
    /// Neither does.
    WithinMajor,
    /// A version could not be read, or the target is not known.
    Unknown,
}

/// The id of the advisory a dependency row is about: the one key advisories are counted by. A row
/// that records none is its own advisory, told apart by what it says.
pub(crate) fn advisory_id(f: &Finding) -> String {
    f.captures
        .get(ADVISORY_CAPTURE)
        .map(|id| id.trim())
        .filter(|id| !id.is_empty())
        .unwrap_or(&f.detail)
        .to_string()
}

/// THE count of advisories: distinct ids, never rows, so an advisory in two lockfiles counts once.
/// Every surface that says how many advisories a Fix has reads it.
pub(crate) fn distinct_advisories<'a>(ids: impl IntoIterator<Item = &'a str>) -> usize {
    ids.into_iter().collect::<BTreeSet<_>>().len()
}

/// One advisory row as the producer reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UpgradeRow {
    /// The advisory's id.
    advisory: String,
    /// Whether the baseline, a waiver or the reviewer accepted the row: it is no change still to
    /// make, so it is in no count of what the upgrade closes.
    carried: bool,
    step: Step,
}

/// What the row's upgrade changes.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    /// The row's own package moves to a fixed version: a direct dependency, a package whose tree
    /// was not read, a lockfile refresh and an override.
    Own { package: String, need: Need },
    /// Each of these parents moves to a version nobody looked up, with its versions in the
    /// lockfile.
    Parents(Vec<(String, Vec<String>)>),
    /// No version fixes the package.
    NoFix { package: String, installed: String },
    /// The version that fixes the package is not known.
    NotStated { package: String, installed: String },
}

impl UpgradeRow {
    /// The reviewer accepted the advisory as a risk (#1691).
    pub(crate) fn accept(&mut self) {
        self.carried = true;
    }

    /// Whether the row moves `package` itself and not a parent of it.
    pub(super) fn moves_its_own(&self, package: &str) -> bool {
        matches!(&self.step, Step::Own { package: own, .. } | Step::NotStated { package: own, .. }
            if own == package)
    }

    /// The facts of a dependency row. `None` for any other row and for one that names no package,
    /// which is in no upgrade.
    pub(crate) fn of(f: &Finding) -> Option<UpgradeRow> {
        if f.rule_id != DEP_AUDIT_RULE_ID {
            return None;
        }
        let (package, installed) = coordinate(f)?;
        let installed = installed.trim().to_string();
        let step = match (need_of(f), ParentUpgrade::of(f)) {
            (None, _) if fixed_version::stated(f) == FixedVersion::Unknown => {
                Step::NotStated { package, installed }
            }
            (None, _) => Step::NoFix { package, installed },
            (Some(_), Some(up)) if up.chain != Chain::Refresh => {
                let named = match &up.chain {
                    Chain::Upgrade(named) => named.clone(),
                    _ => up.parents.clone(),
                };
                Step::Parents(
                    named
                        .into_iter()
                        .map(|p| {
                            let versions = up.parent_versions.get(&p).cloned().unwrap_or_default();
                            (p, versions)
                        })
                        .collect(),
                )
            }
            (Some(need), _) => Step::Own { package, need },
        };
        Some(UpgradeRow {
            advisory: advisory_id(f),
            carried: crate::finding_status::is_suppressed(&f.status),
            step,
        })
    }
}

/// One package an upgrade moves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Move {
    pub package: String,
    /// The lowest installed version. `None` when no row states one.
    pub from: Option<String>,
    /// The version to reach: the one that fixes every advisory of the package ([`one_version`]).
    /// `None` for a parent, whose fixed release is not looked up, for a package no release fixes
    /// and for one whose patched version is not known.
    pub to: Option<String>,
}

impl Move {
    /// `qs from 6.0.1 to >= 6.2.0`, `web from 1.0.0`, `qs to >= 6.2.0`: a version not known is
    /// left out.
    pub(crate) fn words(&self) -> String {
        let mut out = self.package.clone();
        if let Some(from) = &self.from {
            out.push_str(&format!(" from {from}"));
        }
        if let Some(to) = &self.to {
            out.push_str(&format!(" to >= {to}"));
        }
        out
    }
}

/// The facts of one upgrade group. Built from its rows by [`Upgrade::of`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Upgrade {
    /// The packages it moves, by name.
    pub moves: Vec<Move>,
    /// `None` when no release fixes any package of the group: nothing is upgraded.
    pub change: Option<VersionChange>,
    /// The advisories still to fix that the upgrade closes ([`distinct_advisories`]). With `open`
    /// it is the number the Fix's Covers cell and its ticket state. When the baseline or a waiver
    /// carries every row, nothing is still to fix and all of them are counted.
    pub closes: usize,
    /// The advisories still to fix that no upgrade closes yet, counted the same way.
    pub open: usize,
    /// The advisories still to fix whose patched version is not known, counted the same way.
    pub not_stated: usize,
}

impl Upgrade {
    /// The facts of one group. `own` are the rows it is named by and `beside` the ones a person
    /// put there ([`super::UpgradeNames`]): they count, and where both move one package the
    /// version is that of `own`, the one the client reads. `None` when there are no rows.
    pub(crate) fn of<'a>(
        own: impl IntoIterator<Item = &'a UpgradeRow>,
        beside: impl IntoIterator<Item = &'a UpgradeRow>,
    ) -> Option<Upgrade> {
        let own: Vec<&UpgradeRow> = own.into_iter().collect();
        let mut packages = Self::packages_of(&own);
        let beside: Vec<&UpgradeRow> = beside.into_iter().collect();
        for (package, versions) in Self::packages_of(&beside) {
            packages.entry(package).or_insert(versions);
        }
        let rows: Vec<&UpgradeRow> = own.into_iter().chain(beside).collect();
        if packages.is_empty() {
            return None;
        }
        let all_carried = rows.iter().all(|r| r.carried);
        let counted: Vec<&UpgradeRow> = rows
            .into_iter()
            .filter(|r| all_carried || !r.carried)
            .collect();
        let targets: BTreeMap<&str, Option<String>> =
            packages.iter().map(|(p, v)| (*p, v.target())).collect();
        // An advisory the version to reach still has stays open: no one version fixes them all.
        let closed_by_target = |package: &str, need: &Need| {
            targets
                .get(package)
                .and_then(Option::as_deref)
                .is_none_or(|v| need.is_met_by(v))
        };
        // An advisory one row can fix is not one that stays open.
        let closed: BTreeSet<&str> = counted
            .iter()
            .filter(|r| match &r.step {
                Step::Own { package, need } => closed_by_target(package, need),
                Step::Parents(_) => true,
                Step::NoFix { .. } | Step::NotStated { .. } => false,
            })
            .map(|r| r.advisory.as_str())
            .collect();
        let closes = closed.len();
        let not_stated = distinct_advisories(
            counted
                .iter()
                .filter(|r| matches!(r.step, Step::NotStated { .. }))
                .map(|r| r.advisory.as_str())
                .filter(|a| !closed.contains(a)),
        );
        let all = distinct_advisories(counted.iter().map(|r| r.advisory.as_str()));
        let changes: Vec<VersionChange> = packages.values().filter_map(Versions::change).collect();
        Some(Upgrade {
            change: worst(&changes),
            closes,
            open: all - closes - not_stated,
            not_stated,
            moves: packages
                .into_iter()
                .map(|(package, v)| Move {
                    package: package.to_string(),
                    from: v.lowest(),
                    to: v.target(),
                })
                .collect(),
        })
    }

    /// The versions of each package `rows` move.
    fn packages_of<'a>(rows: &[&'a UpgradeRow]) -> BTreeMap<&'a str, Versions<'a>> {
        let mut packages: BTreeMap<&str, Versions> = BTreeMap::new();
        for row in rows {
            match &row.step {
                Step::Own { package, need } => {
                    let v = packages.entry(package).or_default();
                    v.installed.insert(&need.installed);
                    v.needs.push(need);
                }
                Step::Parents(parents) => {
                    for (parent, versions) in parents {
                        let v = packages.entry(parent).or_default();
                        v.installed.extend(versions.iter().map(String::as_str));
                        v.no_target = Some(VersionChange::Unknown);
                    }
                }
                Step::NoFix { package, installed } => {
                    packages
                        .entry(package)
                        .or_default()
                        .installed
                        .insert(installed);
                }
                Step::NotStated { package, installed } => {
                    let v = packages.entry(package).or_default();
                    v.installed.insert(installed);
                    v.no_target = Some(VersionChange::Unknown);
                }
            }
        }
        packages
    }

    /// The move of `package`, when the group moves it.
    pub(crate) fn move_of(&self, package: &str) -> Option<&Move> {
        self.moves.iter().find(|m| m.package == package)
    }

    /// The moves in words, at most [`NAMED_PACKAGES`] and then a count: `minimist from 1.2.0 to
    /// >= 1.2.6 and qs from 6.0.1 to >= 6.2.0`.
    pub(crate) fn moves_in_words(&self) -> String {
        let mut named: Vec<String> = self
            .moves
            .iter()
            .take(NAMED_PACKAGES)
            .map(Move::words)
            .collect();
        let more = self.moves.len().saturating_sub(NAMED_PACKAGES);
        if more > 0 {
            named.push(format!(
                "{more} more {}",
                if more == 1 { "package" } else { "packages" }
            ));
        }
        all_of(&named)
    }

    /// The sentences after the group's action: how many advisories the upgrade closes and how many
    /// name a patched version the inspection does not state, then the major version sentence or the
    /// unknown one, when there is one to say.
    pub(crate) fn note(&self) -> String {
        use crate::report_export::counts_prose::noun;
        let advisories = |n: usize| noun(n, "advisory", "advisories");
        let mut said = Vec::new();
        if self.closes > 0 {
            said.push(format!("This upgrade closes {}.", advisories(self.closes)));
        }
        if self.open > 0 {
            said.push(format!(
                "No upgrade closes its {} yet.",
                advisories(self.open)
            ));
        }
        if self.not_stated > 0 {
            said.push(format!(
                "Read {} for the patched version: this inspection does not state it.",
                advisories(self.not_stated)
            ));
        }
        match self.change {
            Some(VersionChange::Major) => said.push(MAJOR_SENTENCE.to_string()),
            Some(VersionChange::Unknown) => said.push(UNKNOWN_SENTENCE.to_string()),
            Some(VersionChange::WithinMajor) | None => {}
        }
        said.join(" ")
    }

    /// One side of every move: the bare version when the group moves one package, else each
    /// package by name with its version.
    fn side(&self, version: impl Fn(&Move) -> Option<&String>) -> Option<String> {
        if let [only] = self.moves.as_slice() {
            return version(only).cloned();
        }
        let named: Vec<String> = self
            .moves
            .iter()
            .filter_map(|m| version(m).map(|v| format!("{} {v}", m.package)))
            .collect();
        (!named.is_empty()).then(|| named.join(", "))
    }

    /// The facts as the package's JSON states them.
    pub(crate) fn json(&self) -> UpgradeJson {
        UpgradeJson {
            current_version: self.side(|m| m.from.as_ref()),
            target_version: self.side(|m| m.to.as_ref()),
            version_change: self.change,
            advisories_closed: self.closes,
        }
    }
}

/// The facts of a dependency Fix in the package's JSON. A Fix that is no dependency upgrade
/// carries none of these keys.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpgradeJson {
    /// The version in the lockfile, the lowest when there are several. When the Fix moves several
    /// packages each is named: `minimist 1.2.0, qs 6.0.1`. Absent when no row states a version.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_version: Option<String>,
    /// The version to reach, written like `current_version`. Absent for a parent upgrade, whose
    /// release is not looked up, and when no release fixes the package.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_version: Option<String>,
    /// Absent when no release fixes the package: there is no upgrade to compare.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version_change: Option<VersionChange>,
    /// The advisories still to fix that the upgrade closes, each once however many lockfiles hold
    /// it. Zero when no release fixes the package.
    pub advisories_closed: usize,
}

/// The versions the rows of a group state for one package.
#[derive(Default)]
struct Versions<'a> {
    /// The installed versions. Empty text is a row that states none.
    installed: BTreeSet<&'a str>,
    /// What each advisory needs.
    needs: Vec<&'a Need>,
    /// The change of a package that is upgraded to a version nobody looked up.
    no_target: Option<VersionChange>,
}

impl Versions<'_> {
    /// The lowest installed version that can be read. When none can, the first as it is written,
    /// so the group still shows what the lockfile says.
    fn lowest(&self) -> Option<String> {
        let stated = || self.installed.iter().filter(|v| !v.is_empty());
        stated()
            .filter(|v| breaking_part(v).is_some())
            .min_by_key(|v| order_key(v))
            .or_else(|| stated().next())
            .map(ToString::to_string)
    }

    fn target(&self) -> Option<String> {
        one_version(self.needs.iter().copied())
    }

    /// How far the package moves. Every installed version is compared with the target, and a
    /// fixed version that cannot be read may ask for more than the target says, so it is never
    /// passed over in silence.
    fn change(&self) -> Option<VersionChange> {
        let Some(target) = self.target() else {
            return self.no_target;
        };
        let unread = |n: &&Need| breaking_part(&n.fixed).is_none();
        let mut changes: Vec<VersionChange> = self
            .installed
            .iter()
            .map(|from| change_between(from, &target))
            .collect();
        if self.needs.iter().any(unread) {
            changes.push(VersionChange::Unknown);
        }
        changes.extend(self.no_target);
        worst(&changes)
    }
}

/// Major when any is, else unknown when any is, else within one major version.
fn worst(changes: &[VersionChange]) -> Option<VersionChange> {
    [
        VersionChange::Major,
        VersionChange::Unknown,
        VersionChange::WithinMajor,
    ]
    .into_iter()
    .find(|c| changes.contains(c))
}

/// The numeric part of a version: a leading `v` and anything after `-` or `+` dropped.
fn core(version: &str) -> &str {
    let v = version.trim();
    let v = v.strip_prefix('v').unwrap_or(v);
    v.split(['-', '+']).next().unwrap_or(v)
}

/// A part that is a plain number and nothing else.
fn plain_number(part: &str) -> Option<u64> {
    (!part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
        .then(|| part.parse().ok())
        .flatten()
}

/// The numbers whose change breaks: the major one and, for a 0.x version, the minor one (0
/// otherwise). `None` when the part that decides is not a plain number.
fn breaking_part(version: &str) -> Option<(u64, u64)> {
    let mut parts = core(version).split('.');
    let major = plain_number(parts.next()?)?;
    if major > 0 {
        return Some((major, 0));
    }
    // A missing part is 0.
    Some((0, parts.next().map_or(Some(0), plain_number)?))
}

/// The order of versions that can be read, part by part. A part that is not a number (only ever
/// one after the part that decides) sorts by its text after the numbers.
fn order_key(version: &str) -> Vec<(u64, String)> {
    let mut key: Vec<(u64, String)> = core(version)
        .split('.')
        .map(|p| match plain_number(p) {
            Some(n) => (n, String::new()),
            None => (u64::MAX, p.to_string()),
        })
        .collect();
    // 1.2 and 1.2.0 are one version.
    while key.last().is_some_and(|(n, t)| *n == 0 && t.is_empty()) {
        key.pop();
    }
    key
}

/// How far going from `from` to `to` is: the major number changing, or the minor number of a 0.x
/// version, is a major change. Unknown when either side cannot be read.
pub(crate) fn change_between(from: &str, to: &str) -> VersionChange {
    match (breaking_part(from), breaking_part(to)) {
        (Some(a), Some(b)) if a == b => VersionChange::WithinMajor,
        (Some(_), Some(_)) => VersionChange::Major,
        _ => VersionChange::Unknown,
    }
}

#[cfg(test)]
#[path = "upgrade_versions_tests.rs"]
mod tests;
