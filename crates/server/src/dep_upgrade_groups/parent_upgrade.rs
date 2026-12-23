//! The Fix of a dependency advisory that reaches the project through a parent package (#643).
//!
//! Installing the transitive package's fixed version as a direct dependency does not change the
//! version the parent pulls in: the package manager resolves it inside the version ranges of the
//! parent's dependency tree (the parent's own range, or that of a package further down when the
//! package comes in at depth two or more). So the action is on the parent: it must pull in the
//! fixed transitive version.
//!
//! #827: those ranges are recorded in the lockfile, so they are read offline ([`Chain`]). When
//! every range on the way from each parent already allows the fixed version, refreshing the
//! lockfile is the whole Fix and no parent is upgraded. Otherwise the Fix names every parent
//! whose ranges hold the package back. Every parent that brings the package in is named, never
//! only the first by name: upgrading one of two parents can leave the advisory open through the
//! other. When a range is not one the check reads (an `npm:` alias, a git or file source, a
//! dist-tag), or a row was regrouped by an earlier build and no folder is there to read, the
//! Fix names every parent and its cause says that a refresh is enough only if the ranges allow it.
//!
//! This module is the ONE producer of that sentence. The row's own Fix (the app's detail), the
//! Dependencies sheet and its JSON dataset, the workbook's Fix and worked example and the PDF's
//! data all read it from here, so they agree.
//!
//! Everything is read from the row's stored captures: the upgrade action (`dep_upgrade`, written
//! by the regroup from the lockfile's tree, naming every parent), the parents' versions in the
//! lockfile ([`PARENT_VERSION_CAPTURE`]), what the ranges say ([`CHAIN_CAPTURE`]) and the
//! advisory's fixed version. No registry is asked (#624 is the later feature that names the parent
//! version shipping the fix), so the sentence states the requirement on the parent and does not
//! name a parent version to upgrade to.

use std::collections::{BTreeMap, BTreeSet};

use super::{coordinate, version_key, Action, NAMED_PACKAGES, UPGRADE_CAPTURE};
use crate::dep_audit::DEP_AUDIT_RULE_ID;
use crate::onboard::Finding;

/// The row capture that stores the parents' versions in the lockfile, read from the lockfile's
/// tree with the upgrade action. A parent installed at several versions (as in workspace members)
/// has them sorted and comma separated. With one parent the value is its versions alone
/// (`1.0.0,1.1.0`), the form every earlier build wrote; with several, each parent is named
/// (`api=2.0.0;web=1.0.0,1.1.0`). A package name never holds `=` or `;`.
pub const PARENT_VERSION_CAPTURE: &str = "dep_upgrade_parent_version";

/// The row capture that stores what the lockfile's version ranges say about a via row's fixed
/// version (#827): `refresh`, `upgrade:<parent>,<parent>` or `unknown`. A row with no such
/// capture was regrouped by an earlier build: its tree is read again when its folder is there.
pub const CHAIN_CAPTURE: &str = "dep_upgrade_chain";

/// What the version ranges on the way from each parent to the package say about its fixed
/// version, read offline from the lockfile (#827).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Chain {
    /// Some range was not read (or the row was regrouped before ranges were read and no folder
    /// is there): no claim is made about a lockfile refresh.
    Unknown,
    /// Every range on the way from every parent allows the fixed version: refreshing the
    /// lockfile is enough.
    Refresh,
    /// A range on the way from each of these parents does not allow the fixed version: they are
    /// the packages to upgrade. Sorted, never empty.
    Upgrade(Vec<String>),
}

impl Chain {
    pub(super) fn encode(&self) -> String {
        match self {
            Chain::Unknown => "unknown".to_string(),
            Chain::Refresh => "refresh".to_string(),
            Chain::Upgrade(parents) => format!("upgrade:{}", parents.join(",")),
        }
    }

    pub(super) fn decode(s: &str) -> Option<Chain> {
        match s {
            "unknown" => Some(Chain::Unknown),
            "refresh" => Some(Chain::Refresh),
            _ => {
                let names = super::decode_names(s.strip_prefix("upgrade:")?);
                (!names.is_empty()).then_some(Chain::Upgrade(names))
            }
        }
    }
}

/// One via row's facts: every parent that brings the package in, what the ranges say, the
/// parents' versions in the lockfile (no entry for a parent an earlier build regrouped and no
/// folder could fill), the transitive package and the minimum version that fixes the row's
/// advisory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParentUpgrade {
    pub parents: Vec<String>,
    pub chain: Chain,
    pub parent_versions: BTreeMap<String, Vec<String>>,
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
        let Action::Via(parents, _) = Action::decode(f.captures.get(UPGRADE_CAPTURE)?)? else {
            return None;
        };
        let (package, _) = coordinate(f)?;
        // A stored upgrade list that names a parent the row does not have is not trusted.
        let chain = match f.captures.get(CHAIN_CAPTURE).and_then(|s| Chain::decode(s)) {
            Some(Chain::Upgrade(named)) if !named.iter().all(|n| parents.contains(n)) => {
                Chain::Unknown
            }
            Some(chain) => chain,
            None => Chain::Unknown,
        };
        let parent_versions = f
            .captures
            .get(PARENT_VERSION_CAPTURE)
            .map(|s| decode_versions(s, &parents))
            .unwrap_or_default();
        Some(ParentUpgrade {
            parents,
            chain,
            parent_versions,
            package,
            fixed: fixed.to_string(),
        })
    }
}

/// The stored form of the parents' versions (see [`PARENT_VERSION_CAPTURE`]): each parent's
/// versions sorted, once each, comma separated. A parent with no version is left out.
pub(super) fn encode_versions(versions: &BTreeMap<String, BTreeSet<String>>) -> String {
    let list = |vs: &BTreeSet<String>| -> String {
        let mut list: Vec<&String> = vs.iter().filter(|v| !v.is_empty()).collect();
        list.sort_by_key(|v| version_key(v));
        list.into_iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(",")
    };
    let known: Vec<(&String, String)> = versions
        .iter()
        .map(|(p, vs)| (p, list(vs)))
        .filter(|(_, l)| !l.is_empty())
        .collect();
    if versions.len() == 1 {
        return known.into_iter().map(|(_, l)| l).next().unwrap_or_default();
    }
    known
        .into_iter()
        .map(|(p, l)| format!("{p}={l}"))
        .collect::<Vec<_>>()
        .join(";")
}

fn decode_versions(s: &str, parents: &[String]) -> BTreeMap<String, Vec<String>> {
    let list = |l: &str| -> Vec<String> {
        l.split(',')
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
            .collect()
    };
    let mut out = BTreeMap::new();
    if !s.contains('=') {
        // One parent's versions, as every build before #827 stored them.
        if let Some(first) = parents.first() {
            out.insert(first.clone(), list(s));
        }
        return out;
    }
    for part in s.split(';') {
        if let Some((parent, versions)) = part.split_once('=') {
            out.insert(parent.trim().to_string(), list(versions));
        }
    }
    out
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
pub(super) fn all_of(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// What every upgrade in `ups` says together: the facts the sentences are written from.
struct Gathered {
    /// Every parent that brings a package of the group in, sorted.
    parents: Vec<String>,
    chain: Chain,
    /// The parents the Fix tells the client to upgrade: those whose ranges hold the package
    /// back, or every parent when the ranges were not read.
    named: Vec<String>,
    /// Each named parent's versions in the lockfile.
    versions: BTreeMap<String, Vec<String>>,
    /// The highest minimum fixed version of each transitive package, by package name.
    needs: BTreeMap<String, String>,
}

impl Gathered {
    /// `qs 6.2.0 or later`, `minimist 1.2.6 or later and qs 6.2.0 or later` (at most
    /// [`NAMED_PACKAGES`], then a count).
    fn needed(&self) -> String {
        let mut named: Vec<String> = self
            .needs
            .iter()
            .take(NAMED_PACKAGES)
            .map(|(p, v)| format!("{p} {v} or later"))
            .collect();
        let more = self.needs.len().saturating_sub(NAMED_PACKAGES);
        if more > 0 {
            named.push(format!(
                "{more} more {}",
                if more == 1 { "package" } else { "packages" }
            ));
        }
        all_of(&named)
    }

    /// The fixed version a range must allow: `qs 6.2.0 or later` for one package, `these
    /// versions` for several.
    fn allowed(&self) -> String {
        if self.needs.len() == 1 {
            self.needed()
        } else {
            "these versions".to_string()
        }
    }

    /// `qs is not a direct dependency. It comes in` or the plural.
    fn not_direct(&self) -> String {
        match self.needs.keys().next() {
            Some(only) if self.needs.len() == 1 => {
                format!("{only} is not a direct dependency. It comes in")
            }
            _ => "These packages are not direct dependencies. They come in".to_string(),
        }
    }

    /// The package or packages a range is asked for: `qs` or `these packages`.
    fn target(&self) -> String {
        match self.needs.keys().next() {
            Some(only) if self.needs.len() == 1 => only.clone(),
            _ => "these packages".to_string(),
        }
    }

    /// The fixed version a cause speaks of: `qs 6.2.0 or later` or `the fixed versions`.
    fn fixed(&self) -> String {
        match self.needs.iter().next() {
            Some((p, v)) if self.needs.len() == 1 => format!("{p} {v} or later"),
            _ => "the fixed versions".to_string(),
        }
    }

    /// `is the package` or `are the packages`, for the named parents.
    fn is_the_package(&self) -> &'static str {
        if self.named.len() == 1 {
            "is the package"
        } else {
            "are the packages"
        }
    }
}

/// The facts of `ups`, the via rows of one Fix. A Fix is one action, so its rows share their
/// parents and what the ranges say; rows that do not (which the regroup never puts together) are
/// read as every parent of any of them with the ranges not known. `None` when `ups` is empty.
fn gathered(ups: &[&ParentUpgrade]) -> Option<Gathered> {
    let first = ups.first()?;
    let parents: Vec<String> = ups
        .iter()
        .flat_map(|u| u.parents.iter().cloned())
        .collect::<BTreeSet<String>>()
        .into_iter()
        .collect();
    let chain = if ups.iter().all(|u| u.chain == first.chain) {
        first.chain.clone()
    } else {
        Chain::Unknown
    };
    let named = match &chain {
        Chain::Upgrade(named) => named.clone(),
        _ => parents.clone(),
    };
    let mut versions: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for parent in &named {
        let mut vs: Vec<String> = ups
            .iter()
            .filter_map(|u| u.parent_versions.get(parent))
            .flatten()
            .cloned()
            .collect::<BTreeSet<String>>()
            .into_iter()
            .collect();
        vs.sort_by_key(|v| version_key(v));
        versions.insert(parent.clone(), vs);
    }
    let mut needs: BTreeMap<String, String> = BTreeMap::new();
    for u in ups {
        let entry = needs.entry(u.package.clone()).or_default();
        if entry.is_empty() || version_key(&u.fixed) > version_key(entry) {
            *entry = u.fixed.clone();
        }
    }
    Some(Gathered {
        parents,
        chain,
        named,
        versions,
        needs,
    })
}

/// The Fix sentence for one or more via rows of one Fix.
///
/// Every range allows the fixed version: "Update the lockfile so it pulls in qs 6.2.0 or later.
/// qs is not a direct dependency. It comes in through web, and the version ranges on the way
/// already allow qs 6.2.0 or later, so web does not need an upgrade."
///
/// Otherwise: "Upgrade web from version 1.0.0 to a version that pulls in qs 6.2.0 or later. qs is
/// not a direct dependency. It comes in through web, so web is the package to upgrade." Every
/// named parent is listed with its versions (a version not known is left out), and a parent whose
/// ranges already allow the fix is said to. `None` when `ups` is empty.
pub(crate) fn fix_text(ups: &[&ParentUpgrade]) -> Option<String> {
    let g = gathered(ups)?;
    let through = all_of(&g.parents);
    if g.chain == Chain::Refresh {
        let does = if g.parents.len() == 1 { "does" } else { "do" };
        return Some(format!(
            "Update the lockfile so it pulls in {}. {} through {through}, and the version ranges \
             on the way already allow {}, so {through} {does} not need an upgrade.",
            g.needed(),
            g.not_direct(),
            g.allowed()
        ));
    }
    let each: Vec<String> = g
        .named
        .iter()
        .map(|p| match g.versions.get(p) {
            Some(vs) if !vs.is_empty() => format!("{p} from version {}", either(vs)),
            _ => p.clone(),
        })
        .collect();
    let to = if g.named.len() == 1 {
        "a version that pulls"
    } else {
        "versions that pull"
    };
    let others: Vec<String> = g
        .parents
        .iter()
        .filter(|p| !g.named.contains(p))
        .cloned()
        .collect();
    let why = if others.is_empty() {
        format!(
            ", so {} {} to upgrade.",
            all_of(&g.named),
            g.is_the_package()
        )
    } else {
        format!(
            ". The version ranges through {} already allow {}, so {} {} to upgrade.",
            all_of(&others),
            g.allowed(),
            all_of(&g.named),
            g.is_the_package()
        )
    };
    Some(format!(
        "Upgrade {} to {to} in {}. {} through {through}{why}",
        all_of(&each),
        g.needed(),
        g.not_direct()
    ))
}

/// The Fix's short name, with the versions in use (#1609): "Upgrade web from 1.0.0 to pull in qs
/// 6.2.0 or later", "Upgrade api from 2.0.0 and web from 1.0.0 to pull in fixed dependencies", or
/// "Update the lockfile to move qs from 6.0.1 to >= 6.2.0" when a refresh is enough. `moved` is
/// [`super::Upgrade::moves_in_words`] of the same rows: the parents to upgrade, or the packages a
/// refresh moves.
pub(crate) fn label(ups: &[&ParentUpgrade], moved: &str) -> Option<String> {
    let g = gathered(ups)?;
    let what = match g.needs.iter().next() {
        Some((p, v)) if g.needs.len() == 1 => format!("{p} {v} or later"),
        _ => "fixed dependencies".to_string(),
    };
    Some(if g.chain == Chain::Refresh {
        format!("Update the lockfile to move {moved}")
    } else {
        format!("Upgrade {moved} to pull in {what}")
    })
}

/// The Fix's cause: the sentence, then why, from what the lockfile's ranges say. The parent is
/// the direct dependency whose tree reaches the package at any depth (web -> body-parser -> qs),
/// so the cause speaks of the ranges on the way from the parent, never of the range the parent
/// itself asks for, which may not name the package at all. The inspection does not look up which
/// parent version pulls the fix in (#624), so when a parent must move the cause says what the
/// client does: check its releases, and add an override until one ships.
pub(crate) fn cause(ups: &[&ParentUpgrade]) -> Option<String> {
    let g = gathered(ups)?;
    let fix = fix_text(ups)?;
    let override_for = if g.needs.len() == 1 {
        g.target()
    } else {
        "each package".to_string()
    };
    let named = all_of(&g.named);
    let single = g.named.len() == 1;
    let releases = if single {
        format!("the {named} releases for one that does")
    } else {
        format!("the releases of {named} for ones that do")
    };
    Some(match &g.chain {
        Chain::Refresh => format!(
            "{fix} The lockfile records the version range every package on the way from {} asks \
             for {}, and each of them allows {}, so refreshing the lockfile and committing it is \
             enough.",
            all_of(&g.parents),
            g.target(),
            g.fixed()
        ),
        Chain::Upgrade(_) => {
            let which = if single {
                format!("which {named} version pulls")
            } else {
                format!("which versions of {named} pull")
            };
            let it = if g.needs.len() == 1 { "it" } else { "them" };
            format!(
                "{fix} A version range on the way from {named} to {}, recorded in the lockfile, \
                 does not allow {}, so refreshing the lockfile is not enough. This inspection \
                 does not look up {which} {it} in. Check {releases}, and if none does yet, add an \
                 override for {override_for} until one ships.",
                g.target(),
                g.fixed()
            )
        }
        Chain::Unknown => {
            let (which, inside) = if single {
                (
                    format!("which {named} version does"),
                    format!("inside {named}'s dependency tree"),
                )
            } else {
                (
                    format!("which versions of {named} do"),
                    format!("inside the dependency trees of {named}"),
                )
            };
            format!(
                "{fix} This inspection does not look up {which} that. If the version ranges \
                 {inside} already allow {}, updating the lockfile is enough. Otherwise check \
                 {releases}, and if none does yet, add an override for {override_for} until one \
                 ships.",
                g.fixed()
            )
        }
    })
}
