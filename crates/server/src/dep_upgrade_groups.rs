//! Dependency advisories group by upgrade action, not by lockfile (#610).
//!
//! The dependency check writes one row for each advisory, each package and each lockfile. One
//! upgrade usually closes many of them, so a Fix is one upgrade: the rows of one UPGRADE ACTION in
//! one repo share one sub-group, and a sub-group is one Fix (a dependency sub-group never merges
//! with another, `review_tree::fixes`).
//!
//! The action of a row is, in this order:
//!
//! * **no fix**: the advisory has no fixed version. The package has nothing to upgrade to, so its
//!   rows form their own group ("no fixed version yet");
//! * **direct**: the package is a direct dependency of the lockfile's project. The action is
//!   "Upgrade the package to >= the highest fixed version of its advisories";
//! * **via**: the package is transitive. The action is on the DIRECT dependencies whose
//!   dependency trees bring it in, every one of them (#827). The version ranges on the way are
//!   read from the lockfile ([`npm_range`]): when every one already allows the fixed version, the
//!   Fix is a lockfile refresh; otherwise it names each parent whose ranges hold the package back.
//!   The registry is never asked, so the parent version that ships the fix is not named: the Fix
//!   says the parent, at its version in the lockfile, must be upgraded to a version that pulls in
//!   the minimum fixed version of the transitive package (#643, [`parent_upgrade`]). The row's own
//!   Fix says the same, so no surface tells the client to install the transitive package itself.
//!   What the ranges say is part of the action: rows a refresh fixes and rows that need a parent
//!   upgrade are two Fixes;
//! * **override**: transitive and no direct dependency reaches it in the lockfile's tree. The
//!   action is an override or resolution entry, stated as such by the Fix and by each of its rows
//!   (#828, [`override_upgrade`]);
//! * **package**: the lockfile's tree could not be read (a format this stage does not parse, or
//!   no folder for the repo). The rows group by package, and the Fix says "Upgrade the package".
//!
//! Only stored rows are needed for the **no fix** and **package** classes and for the highest fixed
//! version of every class. The direct or transitive status needs the lockfile's tree, which the
//! saved report does not hold, so it is read from the inspected folder and then STORED on each row
//! (`dep_upgrade` capture). A saved run is regrouped with zero model calls: rows that already carry
//! the capture need no folder, and a first regroup reads the folders the recheck already verifies.
//! Nothing here asks a model or the network.
//!
//! Package manifests and lockfiles read: `package-lock.json` and `npm-shrinkwrap.json` (lockfile
//! version 2 and 3, workspace members included) and the classic `yarn.lock`, each with the
//! `package.json` beside it and, for Yarn, the `package.json` of each workspace member the root
//! lists (a folder path or `folder/*`), read only inside the repository. A member that is listed
//! and not read, or a pattern not resolved, makes the tree incomplete and the stage then claims
//! nothing about who brings a package in. Other formats group by package.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Component, Path, PathBuf};

use crate::dep_audit::fixed_version::{self, one_version, Affected, FixedVersion, Need};
use crate::dep_audit::DEP_AUDIT_RULE_ID;
use crate::onboard::Finding;
use crate::review_tree::TextSource;

pub(crate) mod npm_range;
mod override_upgrade;
mod parent_upgrade;
mod upgrade_versions;
pub(crate) use override_upgrade::{fix_text as override_fix, OverrideUpgrade};
pub(crate) use parent_upgrade::{fix_text as parent_upgrade_fix, Chain, ParentUpgrade};
pub use parent_upgrade::{CHAIN_CAPTURE, PARENT_VERSION_CAPTURE};
pub(crate) use upgrade_versions::{advisory_id, distinct_advisories, Upgrade, UpgradeRow};
pub use upgrade_versions::{UpgradeJson, VersionChange};

/// The action one dependency row states when it is not the plain package upgrade the dependency
/// check wrote: the parent upgrade of a package that comes in through a parent (#643), or the
/// override of a package no direct dependency reaches (#828). Each from the one producer its Fix
/// text reads, so the row and its Fix say the same thing. A row whose patched version is not known
/// says so. `None` for a direct upgrade, a package whose tree was not read and an advisory with no
/// fixed version.
pub(crate) fn row_action_text(f: &Finding) -> Option<String> {
    if f.rule_id == DEP_AUDIT_RULE_ID && fixed_version::stated(f) == FixedVersion::Unknown {
        return coordinate(f).map(|(package, _)| fixed_version::unknown_action(&package));
    }
    if let Some(up) = ParentUpgrade::of(f) {
        return parent_upgrade_fix(&[&up]);
    }
    OverrideUpgrade::of(f).and_then(|o| override_fix(&[&o]))
}

/// The row capture that stores the upgrade action read from the lockfile's tree.
pub const UPGRADE_CAPTURE: &str = "dep_upgrade";

/// The largest lockfile read.
pub(crate) const MAX_LOCKFILE_BYTES: u64 = 64 * 1024 * 1024;

/// The most packages a Fix text names before it counts the rest.
const NAMED_PACKAGES: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Action {
    /// Upgrade this direct dependency.
    Direct(String),
    /// Act on these direct dependencies (sorted, never empty), which bring the vulnerable package
    /// in, as the lockfile's version ranges say ([`Chain`]).
    Via(Vec<String>, Chain),
    /// Override this transitive package.
    Override(String),
    /// The tree was not read: upgrade this package.
    Package(String),
    /// No fixed version exists for this package.
    NoFix(String),
}

impl Action {
    fn encode(&self) -> String {
        match self {
            Action::Direct(p) => format!("direct:{p}"),
            Action::Via(parents, _) => format!("via:{}", parents.join(",")),
            Action::Override(p) => format!("override:{p}"),
            Action::Package(p) => format!("package:{p}"),
            Action::NoFix(p) => format!("nofix:{p}"),
        }
    }

    /// The action stored in [`UPGRADE_CAPTURE`]. A via action stores its parents only; what the
    /// ranges say is stored apart ([`CHAIN_CAPTURE`]) and read as [`Chain::Unknown`] here.
    fn decode(s: &str) -> Option<Action> {
        let (kind, name) = s.split_once(':')?;
        if name.is_empty() {
            return None;
        }
        if kind == "via" {
            let parents = decode_names(name);
            return (!parents.is_empty()).then_some(Action::Via(parents, Chain::Unknown));
        }
        let name = name.to_string();
        Some(match kind {
            "direct" => Action::Direct(name),
            "override" => Action::Override(name),
            "package" => Action::Package(name),
            "nofix" => Action::NoFix(name),
            _ => return None,
        })
    }

    /// Whether the action came from reading the lockfile's tree (and so is stored on the row).
    fn read_from_tree(&self) -> bool {
        matches!(
            self,
            Action::Direct(_) | Action::Via(..) | Action::Override(_)
        )
    }
}

/// A comma separated list of package names, sorted and once each (a package name never holds a
/// comma). Every build before #827 stored one name.
fn decode_names(s: &str) -> Vec<String> {
    s.split(',')
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string)
        .collect::<BTreeSet<String>>()
        .into_iter()
        .collect()
}

/// `(package, version)` of a dependency row's `snippet` (`name@version`). The version is empty for
/// `name@`; a row with no package name has no coordinate.
pub(crate) fn coordinate(f: &Finding) -> Option<(String, String)> {
    let (name, version) = f.snippet.rsplit_once('@')?;
    (!name.is_empty()).then(|| (name.to_string(), version.to_string()))
}

/// What fixes the advisory of a dependency row that states a fixed version.
fn need_of(f: &Finding) -> Option<Need> {
    Some(Need {
        installed: coordinate(f)?.1.trim().to_string(),
        fixed: fixed_version::stated_version(f)?,
        affected: Affected::of(f),
    })
}

/// The packages of one lockfile's rows whose advisories no fixed version of a row solves
/// together, with the version that does: the patch of one advisory is inside the versions
/// another affects ([`one_version`]). What the lockfile's ranges say is read for that version, so
/// the rows stay one Fix. Keyed by repo, lockfile and package coordinate.
fn versions_for_all(findings: &[Finding]) -> BTreeMap<(String, String, String), String> {
    let mut needs: BTreeMap<(String, String, String), Vec<Need>> = BTreeMap::new();
    for f in findings {
        if f.rule_id != DEP_AUDIT_RULE_ID || crate::engine_discard::is_discarded(f) {
            continue;
        }
        if let Some(need) = need_of(f) {
            needs
                .entry((f.repo.clone(), f.path.clone(), f.snippet.clone()))
                .or_default()
                .push(need);
        }
    }
    needs
        .into_iter()
        .filter_map(|(key, needs)| {
            let version = one_version(&needs)?;
            (!needs.iter().any(|n| n.fixed == version)).then_some((key, version))
        })
        .collect()
}

/// The package of one Fix: its repository, the Fix's place in the tree, and its name.
type UpgradeKey<'a> = (&'a str, &'a [String], String);

/// The version each dependency row's package must reach, by site key: the one that fixes every
/// advisory of its package in the same Fix, so the rows of a package never name several versions
/// and leave the reader to find the one that holds for all. A row that states no version has none.
pub(crate) fn upgrade_version_of_rows<'a>(
    findings: impl Iterator<Item = &'a Finding>,
) -> BTreeMap<String, String> {
    let mut rows: BTreeMap<UpgradeKey, Vec<(&str, Need)>> = BTreeMap::new();
    for f in findings.filter(|f| f.rule_id == DEP_AUDIT_RULE_ID) {
        if let (Some((package, _)), Some(need)) = (coordinate(f), need_of(f)) {
            rows.entry((f.repo.as_str(), f.group_path.as_slice(), package))
                .or_default()
                .push((f.site_key.as_str(), need));
        }
    }
    let mut out = BTreeMap::new();
    for rows in rows.into_values() {
        if let Some(version) = one_version(rows.iter().map(|(_, need)| need)) {
            out.extend(
                rows.iter()
                    .map(|(key, _)| ((*key).to_string(), version.clone())),
            );
        }
    }
    out
}

/// A coarse semver key, for the order of the versions a lockfile holds.
pub(crate) fn version_key(v: &str) -> (u64, u64, u64, String) {
    let core = v.strip_prefix('v').unwrap_or(v);
    let core = core.split(['-', '+']).next().unwrap_or(core);
    let mut parts = core.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        v.to_string(),
    )
}

// ── Reading a lockfile's tree ───────────────────────────────────────────────────────────────

/// For each installed `(package, version)` and each direct dependency that reaches it, the ranges
/// asked for it inside that direct dependency's tree (`None`: a range that is not text).
type RangesInto = BTreeMap<((String, String), String), BTreeSet<Option<String>>>;

/// What a lockfile's tree says. `map` holds, for each installed `(package, version)`, the direct
/// dependencies whose tree reaches it (a direct dependency reaches itself). `complete` is false
/// when some direct dependencies could not be read, so a package no direct dependency reaches is
/// not known to be unreached. The reasons, all in [`workspace_manifests`]: a `workspaces` field
/// or entry this stage cannot interpret (not an array, an object with no `packages` array, an
/// entry that is not a string), a pattern it does not resolve (`**`, braces, negation), a folder
/// it cannot list (no permission, outside the repository, a read error), a listed member it
/// does not follow (a link) and a listed member with no readable or no parsable `package.json`.
#[derive(Debug)]
pub(crate) struct Reach {
    map: BTreeMap<(String, String), BTreeSet<String>>,
    /// For each installed `(package, version)` and each direct dependency that reaches it, the
    /// versions of that direct dependency whose tree reaches it. Only those: a workspace member
    /// at another version that does not bring the package in is not named (#643).
    via_versions: BTreeMap<((String, String), String), BTreeSet<String>>,
    /// For each installed `(package, version)` and each direct dependency that reaches it, the
    /// version ranges asked for it by the packages inside that direct dependency's tree: the
    /// ranges that decide its version when the lockfile is refreshed (#827). `None` is a range the
    /// lockfile records as something other than text: it is not read, never taken for `*`.
    ranges_into: RangesInto,
    /// The package names (lowercase) the root `package.json` pins: npm `overrides` at any depth,
    /// Yarn `resolutions` and `pnpm.overrides`. A pinned package keeps its version on a lockfile
    /// refresh whatever the ranges say. `None` when the root `package.json` could not be read or
    /// one of those fields is not an object, so a pin cannot be ruled out (#827, EM ruling round
    /// 1).
    pinned: Option<BTreeSet<String>>,
    /// Each installed `(package, version)` bundled inside its parent (`"inBundle": true`): it
    /// ships in the parent's tarball, so a lockfile refresh does not change it.
    bundled: BTreeSet<(String, String)>,
    pub(crate) complete: bool,
}

impl Reach {
    /// Every installed `(package, version)` with the direct dependencies that reach it.
    pub(crate) fn nodes(&self) -> impl Iterator<Item = (&(String, String), &BTreeSet<String>)> {
        self.map.iter()
    }

    /// The direct dependencies that reach `package` at `version`. With no version (`name@`) the
    /// package is looked up at every installed version, so it is classed as `name@version` is.
    pub(crate) fn parents_of(&self, package: &str, version: &str) -> Option<BTreeSet<String>> {
        if version.is_empty() {
            let all: BTreeSet<String> = self
                .map
                .iter()
                .filter(|((name, _), _)| name == package)
                .flat_map(|(_, parents)| parents.iter().cloned())
                .collect();
            return (!all.is_empty()).then_some(all);
        }
        self.map
            .get(&(package.to_string(), version.to_string()))
            .cloned()
    }

    /// The versions of the direct dependency `direct` whose tree reaches `package` at `version`
    /// (at any installed version when `version` is empty, as [`Self::parents_of`] reads it).
    /// Empty when none does or the lockfile gives it no version.
    ///
    /// With a version this is one map lookup; only a row with no stored version scans the map,
    /// so a large monorepo lockfile does not cost rows times map entries.
    pub(crate) fn versions_of(
        &self,
        direct: &str,
        package: &str,
        version: &str,
    ) -> BTreeSet<String> {
        let non_empty = |vs: &BTreeSet<String>| -> BTreeSet<String> {
            vs.iter().filter(|v| !v.is_empty()).cloned().collect()
        };
        if !version.is_empty() {
            return self
                .via_versions
                .get(&(
                    (package.to_string(), version.to_string()),
                    direct.to_string(),
                ))
                .map(non_empty)
                .unwrap_or_default();
        }
        self.via_versions
            .iter()
            .filter(|(((name, _), d), _)| name == package && d == direct)
            .flat_map(|(_, vs)| non_empty(vs))
            .collect()
    }

    /// The version ranges the packages inside `direct`'s tree ask for `package` at `version`
    /// (at every installed version when `version` is empty, as [`Self::parents_of`] reads it).
    /// Empty when the lockfile records no range on the way; `None` for a range that is not text.
    pub(crate) fn ranges_into(
        &self,
        direct: &str,
        package: &str,
        version: &str,
    ) -> BTreeSet<Option<String>> {
        if !version.is_empty() {
            return self
                .ranges_into
                .get(&(
                    (package.to_string(), version.to_string()),
                    direct.to_string(),
                ))
                .cloned()
                .unwrap_or_default();
        }
        self.ranges_into
            .iter()
            .filter(|(((name, _), d), _)| name == package && d == direct)
            .flat_map(|(_, rs)| rs.iter().cloned())
            .collect()
    }

    /// What the version ranges inside each of `parents`' trees say about `package` at `version`
    /// and its `fixed` version (#827): see [`parent_upgrade::Chain`]. Not known, whatever the
    /// ranges say, when the root manifest pins the package or may pin it, or when the installed
    /// package is bundled inside its parent: a refresh then keeps the version it has.
    fn chain(&self, parents: &[String], package: &str, version: &str, fixed: &str) -> Chain {
        let pinned = self
            .pinned
            .as_ref()
            .is_none_or(|names| names.contains(&package.to_ascii_lowercase()));
        let bundled = if version.is_empty() {
            self.bundled.iter().any(|(name, _)| name == package)
        } else {
            self.bundled
                .contains(&(package.to_string(), version.to_string()))
        };
        if pinned || bundled {
            return Chain::Unknown;
        }
        let mut blocking: Vec<String> = Vec::new();
        let mut unknown = false;
        for parent in parents {
            let ranges = self.ranges_into(parent, package, version);
            if ranges.is_empty() {
                unknown = true;
                continue;
            }
            let verdicts: Vec<Option<bool>> = ranges
                .iter()
                .map(|r| r.as_deref().and_then(|r| npm_range::allows(r, fixed)))
                .collect();
            if verdicts.contains(&Some(false)) {
                blocking.push(parent.clone());
            } else if verdicts.contains(&None) {
                unknown = true;
            }
        }
        if unknown {
            Chain::Unknown
        } else if blocking.is_empty() {
            Chain::Refresh
        } else {
            Chain::Upgrade(blocking)
        }
    }
}

/// What holds an installed package where it is beside the ranges: the root manifest's pins and
/// the bundled packages (see [`Reach::pinned`] and [`Reach::bundled`]).
struct Holds {
    pinned: Option<BTreeSet<String>>,
    bundled: BTreeSet<(String, String)>,
}

/// Walk `edges` (each the target node and the version range asked for it, `None` when the range
/// is not text) from each direct dependency and record what each one reaches and the ranges
/// asked on the way.
fn reach_of(
    nodes: &[(String, String)],
    edges: &[Vec<(usize, Option<String>)>],
    direct: &[(String, usize)],
    complete: bool,
    holds: Holds,
) -> Reach {
    let mut out: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    let mut via_versions: BTreeMap<((String, String), String), BTreeSet<String>> = BTreeMap::new();
    let mut ranges_into: RangesInto = BTreeMap::new();
    for (name, start) in direct.iter().map(|(n, s)| (n, *s)) {
        let mut seen = vec![false; nodes.len()];
        let mut queue = VecDeque::from([start]);
        seen[start] = true;
        while let Some(i) = queue.pop_front() {
            out.entry(nodes[i].clone())
                .or_default()
                .insert(name.clone());
            via_versions
                .entry((nodes[i].clone(), name.clone()))
                .or_default()
                .insert(nodes[start].1.clone());
            for (next, range) in &edges[i] {
                let next = *next;
                ranges_into
                    .entry((nodes[next].clone(), name.clone()))
                    .or_default()
                    .insert(range.clone());
                if !seen[next] {
                    seen[next] = true;
                    queue.push_back(next);
                }
            }
        }
    }
    Reach {
        map: out,
        via_versions,
        ranges_into,
        pinned: holds.pinned,
        bundled: holds.bundled,
        complete,
    }
}

/// The package names (lowercase) a root `package.json` pins: every key of npm `overrides` (at
/// any depth: a nested key pins a package inside the parent it sits under), Yarn `resolutions`
/// (`P`, `**/P`, `D/P`, `D/**/P`) and `pnpm.overrides` (`P`, `D>P`), each with its version
/// selector dropped and a scoped name kept whole. Every name a key mentions counts, so a key
/// read too widely only makes more rows not known. `None` when the manifest does not parse or a
/// pin field is not an object: a pin cannot then be ruled out.
fn pinned_names(manifest: &str) -> Option<BTreeSet<String>> {
    let v: serde_json::Value = serde_json::from_str(manifest).ok()?;
    let root = v.as_object()?;
    let mut fields: Vec<&serde_json::Value> = Vec::new();
    fields.extend(root.get("overrides"));
    fields.extend(root.get("resolutions"));
    if let Some(pnpm) = root.get("pnpm") {
        fields.extend(pnpm.as_object()?.get("overrides"));
    }
    let mut out = BTreeSet::new();
    for field in fields {
        collect_pin_keys(field.as_object()?, &mut out);
    }
    Some(out)
}

/// Add the names every key of `map` (and of each object value inside it) mentions.
fn collect_pin_keys(map: &serde_json::Map<String, serde_json::Value>, out: &mut BTreeSet<String>) {
    for (key, value) in map {
        out.extend(pin_key_names(key));
        if let Some(inner) = value.as_object() {
            collect_pin_keys(inner, out);
        }
    }
}

/// The package names one pin key mentions: `D>P` and `D/**/P` name D and P, `P@^6` names P,
/// `@scope/P@1` names `@scope/P`. `.`, `*` and `**` name nothing.
fn pin_key_names(key: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in key.split('>') {
        let mut segments = part.split('/');
        while let Some(segment) = segments.next() {
            // `@scope` and the name after it are one package name.
            let token = if segment.starts_with('@') {
                segments
                    .next()
                    .map_or_else(|| segment.to_string(), |name| format!("{segment}/{name}"))
            } else {
                segment.to_string()
            };
            let scoped = usize::from(token.starts_with('@'));
            let name = match token[scoped..].find('@') {
                Some(at) => &token[..scoped + at],
                None => token.as_str(),
            };
            let name = name.trim();
            if !name.is_empty() && !matches!(name, "." | "*" | "**") {
                out.push(name.to_ascii_lowercase());
            }
        }
    }
    out
}

/// The direct dependency names of a `package.json`.
fn manifest_direct(package_json: &str) -> Option<BTreeMap<String, String>> {
    let v: serde_json::Value = serde_json::from_str(package_json).ok()?;
    let mut out = BTreeMap::new();
    for section in ["dependencies", "devDependencies", "optionalDependencies"] {
        if let Some(map) = v.get(section).and_then(|s| s.as_object()) {
            for (name, range) in map {
                out.entry(name.clone())
                    .or_insert_with(|| range.as_str().unwrap_or("").to_string());
            }
        }
    }
    Some(out)
}

/// The tree of an npm lockfile (version 2 or 3: the flat `packages` map).
fn npm_reach(lock: &str, package_json: &str) -> Option<Reach> {
    let v: serde_json::Value = serde_json::from_str(lock).ok()?;
    let packages = v.get("packages")?.as_object()?;
    // The project's own direct dependencies (the root `package.json`, else the lockfile's root
    // entry) and those of each workspace member, which the lockfile lists as an entry outside
    // `node_modules` with its own dependency fields.
    let section_names = |entry: &serde_json::Value| -> Vec<String> {
        ["dependencies", "devDependencies", "optionalDependencies"]
            .iter()
            .filter_map(|s| entry.get(*s).and_then(|d| d.as_object()))
            .flat_map(|d| d.keys().cloned())
            .collect()
    };
    let mut roots: Vec<(String, Vec<String>)> = Vec::new();
    match manifest_direct(package_json) {
        Some(m) => roots.push((String::new(), m.into_keys().collect())),
        None => roots.push((String::new(), section_names(packages.get("")?))),
    }
    for (key, entry) in packages {
        let is_member = !key.is_empty()
            && !key.contains("node_modules/")
            && entry.get("link").and_then(|l| l.as_bool()) != Some(true);
        if is_member {
            roots.push((key.clone(), section_names(entry)));
        }
    }
    let keys: Vec<&String> = packages.keys().filter(|k| !k.is_empty()).collect();
    let index: BTreeMap<&str, usize> = keys
        .iter()
        .enumerate()
        .map(|(i, k)| (k.as_str(), i))
        .collect();
    let nodes: Vec<(String, String)> = keys
        .iter()
        .map(|k| {
            let entry = &packages[k.as_str()];
            let name = entry
                .get("name")
                .and_then(|n| n.as_str())
                .map(str::to_string)
                .unwrap_or_else(|| {
                    k.rsplit_once("node_modules/")
                        .map_or((*k).clone(), |(_, n)| n.to_string())
                });
            let version = entry
                .get("version")
                .and_then(|n| n.as_str())
                .unwrap_or("")
                .to_string();
            (name, version)
        })
        .collect();
    // Node resolution: a dependency of `from` is the nearest `node_modules/<dep>` going up.
    let resolve = |from: &str, dep: &str| -> Option<usize> {
        let mut at = from.to_string();
        loop {
            let candidate = if at.is_empty() {
                format!("node_modules/{dep}")
            } else {
                format!("{at}/node_modules/{dep}")
            };
            if let Some(&i) = index.get(candidate.as_str()) {
                return Some(i);
            }
            if at.is_empty() {
                return None;
            }
            at = at
                .rfind("/node_modules/")
                .map_or(String::new(), |i| at[..i].to_string());
        }
    };
    // Each edge keeps the range the entry asks for. A range that is not a string is kept as no
    // range (`None`), which the range check does not read, so it claims nothing from it: empty
    // text would read as `*` and allow every version.
    let edges: Vec<Vec<(usize, Option<String>)>> = keys
        .iter()
        .map(|k| {
            let entry = &packages[k.as_str()];
            ["dependencies", "optionalDependencies", "peerDependencies"]
                .iter()
                .filter_map(|s| entry.get(*s).and_then(|d| d.as_object()))
                .flatten()
                .filter_map(|(dep, range)| {
                    resolve(k, dep).map(|i| (i, range.as_str().map(str::to_string)))
                })
                .collect()
        })
        .collect();
    let direct: Vec<(String, usize)> = roots
        .iter()
        .flat_map(|(from, names)| {
            names
                .iter()
                .filter_map(|n| resolve(from, n).map(|i| (n.clone(), i)))
        })
        .collect();
    // A package bundled inside its parent ships in the parent's tarball.
    let bundled: BTreeSet<(String, String)> = keys
        .iter()
        .zip(&nodes)
        .filter(|(k, _)| {
            packages[k.as_str()]
                .get("inBundle")
                .and_then(|b| b.as_bool())
                == Some(true)
        })
        .map(|(_, node)| node.clone())
        .collect();
    let holds = Holds {
        pinned: pinned_names(package_json),
        bundled,
    };
    Some(reach_of(&nodes, &edges, &direct, true, holds))
}

/// A dependency entry line of a classic `yarn.lock`: `name "range"` or `"@scope/name" "range"`.
fn yarn_pair(line: &str) -> Option<(String, String)> {
    let line = line.trim();
    let (name, range) = if let Some(rest) = line.strip_prefix('"') {
        let end = rest.find('"')?;
        (&rest[..end], rest[end + 1..].trim())
    } else {
        line.split_once(' ')?
    };
    Some((name.to_string(), range.trim().trim_matches('"').to_string()))
}

/// The tree of a classic (v1) `yarn.lock`. A Yarn 2 and later file is not read.
pub(crate) fn yarn_reach(lock: &str, manifests: &[String], complete: bool) -> Option<Reach> {
    if lock.contains("__metadata:") {
        return None;
    }
    let manifest: Vec<(String, String)> = manifests
        .iter()
        .filter_map(|m| manifest_direct(m))
        .flatten()
        .collect();
    if manifest.is_empty() {
        return None;
    }
    let mut nodes: Vec<(String, String)> = Vec::new();
    let mut specs: BTreeMap<String, usize> = BTreeMap::new();
    let mut raw_deps: Vec<Vec<(String, String)>> = Vec::new();
    let mut in_deps = false;
    for line in lock.lines() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            in_deps = false;
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if indent == 0 {
            // A header: `"a@^1", a@^1.2:`.
            let header = line.trim_end().trim_end_matches(':');
            let at = nodes.len();
            nodes.push((String::new(), String::new()));
            raw_deps.push(Vec::new());
            for spec in header.split(", ") {
                let spec = spec.trim().trim_matches('"');
                if let Some((name, _)) = spec.rsplit_once('@').filter(|(n, _)| !n.is_empty()) {
                    nodes[at].0 = name.to_string();
                    specs.insert(spec.to_string(), at);
                }
            }
            in_deps = false;
        } else if indent == 2 {
            let t = line.trim();
            in_deps = t == "dependencies:" || t == "optionalDependencies:";
            if let Some(v) = t.strip_prefix("version ") {
                if let Some(n) = nodes.last_mut() {
                    n.1 = v.trim().trim_matches('"').to_string();
                }
            }
        } else if in_deps {
            if let (Some(pair), Some(deps)) = (yarn_pair(line), raw_deps.last_mut()) {
                deps.push(pair);
            }
        }
    }
    let edges: Vec<Vec<(usize, Option<String>)>> = raw_deps
        .iter()
        .map(|deps| {
            deps.iter()
                .filter_map(|(n, r)| {
                    specs
                        .get(&format!("{n}@{r}"))
                        .map(|&i| (i, Some(r.clone())))
                })
                .collect()
        })
        .collect();
    let direct: Vec<(String, usize)> = manifest
        .iter()
        .filter_map(|(n, r)| specs.get(&format!("{n}@{r}")).map(|&i| (n.clone(), i)))
        .collect();
    // The root manifest is the first: only the root's `resolutions` (and `pnpm.overrides`) pin.
    let holds = Holds {
        pinned: manifests.first().and_then(|m| pinned_names(m)),
        bundled: BTreeSet::new(),
    };
    Some(reach_of(&nodes, &edges, &direct, complete, holds))
}

/// The tree of the lockfile at `repo_root/lock_rel`, read with the `package.json` beside it.
/// `None` when the file is not a format read here, cannot be read, or is not inside the repo.
fn read_reach(repo_root: &Path, lock_rel: &str) -> Option<Reach> {
    let rel = Path::new(lock_rel);
    if rel.is_absolute() || rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return None;
    }
    let lock_path: PathBuf = repo_root.join(rel);
    // A symlinked directory on the way could lead outside the repository: the real path of the
    // file must stay under the real path of the repository.
    let root_real = std::fs::canonicalize(repo_root).ok()?;
    if !std::fs::canonicalize(&lock_path)
        .ok()?
        .starts_with(&root_real)
    {
        return None;
    }
    let meta = std::fs::symlink_metadata(&lock_path).ok()?;
    if !meta.file_type().is_file() || meta.len() > MAX_LOCKFILE_BYTES {
        return None;
    }
    let name = rel.file_name()?.to_str()?;
    let dir = lock_path.parent()?;
    let manifest = read_inside(&dir.join("package.json"), &root_real).unwrap_or_default();
    let lock = std::fs::read_to_string(&lock_path).ok()?;
    match name {
        "package-lock.json" | "npm-shrinkwrap.json" => npm_reach(&lock, &manifest),
        "yarn.lock" => {
            let (members, complete) = workspace_manifests(dir, &root_real, &manifest);
            let mut manifests = vec![manifest];
            manifests.extend(members);
            yarn_reach(&lock, &manifests, complete)
        }
        _ => None,
    }
}

/// The text of the file at `path`, only when it is a regular file whose real path (links
/// resolved) is inside `root_real`.
pub(crate) fn read_inside(path: &Path, root_real: &Path) -> Option<String> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() || meta.len() > MAX_LOCKFILE_BYTES {
        return None;
    }
    let real = std::fs::canonicalize(path).ok()?;
    real.starts_with(root_real)
        .then(|| std::fs::read_to_string(real).ok())
        .flatten()
}

/// The `package.json` texts of the workspace members the root `package.json` lists, and whether
/// every pattern was resolved. The `workspaces` field is an array of folders, or an object with a
/// `packages` array. A pattern is resolved when it is a folder path or ends in `/*` (the folders
/// directly under a folder); any other glob is left alone and the answer is "not complete".
/// Members are read with the same stay-inside-the-repository limit as the lockfile.
pub(crate) fn workspace_manifests(
    dir: &Path,
    root_real: &Path,
    root_manifest: &str,
) -> (Vec<String>, bool) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(root_manifest) else {
        return (Vec::new(), true);
    };
    // Every entry must be a string: an entry that cannot be read is a member that is not read.
    let mut complete = true;
    let listed: Vec<serde_json::Value> = match v.get("workspaces") {
        Some(serde_json::Value::Array(a)) => a.clone(),
        Some(serde_json::Value::Object(o)) => match o.get("packages").and_then(|p| p.as_array()) {
            Some(a) => a.clone(),
            None => return (Vec::new(), false),
        },
        Some(_) => return (Vec::new(), false),
        None => return (Vec::new(), true),
    };
    let mut patterns: Vec<String> = Vec::new();
    for entry in &listed {
        match entry.as_str() {
            Some(p) => patterns.push(p.to_string()),
            None => complete = false,
        }
    }
    let mut texts = Vec::new();
    for pattern in patterns {
        let pattern = pattern.trim_start_matches("./").trim_end_matches('/');
        let (base, each) = match pattern.strip_suffix("/*") {
            Some(b) => (b, true),
            None => (pattern, false),
        };
        let plain = |p: &str| {
            !p.is_empty()
                && !p.contains(['*', '?', '{', '}', '[', ']', '!'])
                && Path::new(p)
                    .components()
                    .all(|c| matches!(c, Component::Normal(_)))
        };
        if !plain(base) {
            complete = false;
            continue;
        }
        // The folders the pattern names. A folder that cannot be listed safely, or that holds no
        // readable `package.json`, is a member that was listed and not read: the answer is then
        // "not complete", so no claim is made about who brings a package in.
        let mut folders: Vec<PathBuf> = Vec::new();
        if each {
            let base_dir = dir.join(base);
            let inside = std::fs::canonicalize(&base_dir)
                .map(|real| real.starts_with(root_real))
                .unwrap_or(false);
            if !inside {
                complete = false;
                continue;
            }
            let mut subs: Vec<PathBuf> = Vec::new();
            match std::fs::read_dir(&base_dir) {
                Err(_) => complete = false,
                Ok(entries) => {
                    for entry in entries {
                        let Ok(entry) = entry else {
                            complete = false;
                            continue;
                        };
                        match std::fs::symlink_metadata(entry.path()) {
                            Err(_) => complete = false,
                            // A linked folder is a member that is not followed.
                            Ok(meta) if meta.file_type().is_symlink() => complete = false,
                            Ok(meta) if meta.file_type().is_dir() => subs.push(entry.path()),
                            Ok(_) => {}
                        }
                    }
                }
            }
            subs.sort();
            folders.extend(subs);
        } else {
            folders.push(dir.join(base));
        }
        for folder in folders {
            match read_inside(&folder.join("package.json"), root_real) {
                Some(text) if serde_json::from_str::<serde_json::Value>(&text).is_ok() => {
                    texts.push(text);
                }
                _ => complete = false,
            }
        }
    }
    (texts, complete)
}

// ── The regroup ─────────────────────────────────────────────────────────────────────────────

/// One advisory row's facts.
struct Row {
    idx: usize,
    action: Action,
    /// Whether the action was read from the lockfile's tree in this regroup (and so its parents,
    /// their versions and what the ranges say are stored on the row).
    from_tree: bool,
    /// A via row's parents' versions read from the lockfile's tree, in their stored form, to store
    /// on the row. `None` when the row already stores them or the tree was not read.
    parent_versions: Option<String>,
}

/// The tree of the lockfile `f` is in, read once for each (repo, lockfile). `None` when the repo
/// has no folder or the lockfile is not read here.
fn reach_in<'a>(
    cache: &'a mut BTreeMap<(String, String), Option<Reach>>,
    sources: &[(String, PathBuf)],
    f: &Finding,
) -> Option<&'a Reach> {
    cache
        .entry((f.repo.clone(), f.path.clone()))
        .or_insert_with(|| {
            sources
                .iter()
                .find(|(name, _)| *name == f.repo)
                .and_then(|(_, dir)| read_reach(dir, &f.path))
        })
        .as_ref()
}

/// Group the dependency rows of `report` by upgrade action, give each group its text, and rebuild
/// the tree. `sources` is each repo's name and inspected folder; a repo with no folder is grouped
/// from the rows alone. Deterministic: the same rows (and folders) give the same groups, so a
/// recheck of a saved report matches a fresh run. Returns whether any row moved.
pub fn settle_dependency_upgrades(
    report: &mut crate::onboard::ScanReport,
    sources: &[(String, PathBuf)],
) -> bool {
    let (moved, groups) = regroup(&mut report.findings, sources);
    if moved {
        report.attach_tree();
    }
    if let Some(tree) = report.tree.as_mut() {
        write_texts(tree, &report.findings, &groups);
    }
    moved
}

/// Move every dependency row to its group and return whether any moved, with the action of each
/// group by its sub-group id (the text of a group is written from its key, never from a member).
///
/// A suppressed advisory (carried or waived) is grouped with its upgrade like any other: it is
/// still an advisory of that package. Only a row with no package coordinate is no part of an
/// upgrade. It takes the rule's `unplaced` sub-group, whose id cannot be a numbered group's, so a
/// path it kept from an earlier grouping never collides with a new group's ordinal, and the
/// group says why the row is there (`review_tree::build`). A row the engine threw out keeps its
/// thrown-out place.
fn regroup(
    findings: &mut [Finding],
    sources: &[(String, PathBuf)],
) -> (bool, BTreeMap<String, Action>) {
    let tools = crate::review_tree::ToolMap::builtin();
    let mut moved = false;
    let mut reach_cache: BTreeMap<(String, String), Option<Reach>> = BTreeMap::new();
    let mut rows: Vec<(String, Row)> = Vec::new();
    let mut skipped: Vec<usize> = Vec::new();
    let for_all = versions_for_all(findings);
    for (idx, f) in findings.iter().enumerate() {
        if f.rule_id != DEP_AUDIT_RULE_ID || crate::engine_discard::is_discarded(f) {
            continue;
        }
        let Some((package, version)) = coordinate(f) else {
            skipped.push(idx);
            continue;
        };
        let stated = fixed_version::stated(f);
        let fixed = match &stated {
            FixedVersion::In(v) => Some(
                for_all
                    .get(&(f.repo.clone(), f.path.clone(), f.snippet.clone()))
                    .unwrap_or(v)
                    .clone(),
            ),
            _ => None,
        };
        let stored = f
            .captures
            .get(UPGRADE_CAPTURE)
            .and_then(|s| Action::decode(s))
            .map(|action| match action {
                // What the ranges say is stored apart from the parents.
                Action::Via(parents, _) => {
                    let chain = ParentUpgrade::of(f).map_or(Chain::Unknown, |up| up.chain);
                    Action::Via(parents, chain)
                }
                other => other,
            });
        // A via row an earlier build regrouped stores the first parent by name and nothing about
        // the ranges (#827): its tree is read again when the folder is there.
        let stale_via =
            matches!(stored, Some(Action::Via(..))) && !f.captures.contains_key(CHAIN_CAPTURE);
        let mut from_tree = false;
        let action = match (&stated, stored) {
            (FixedVersion::NoneYet, _) => Action::NoFix(package.clone()),
            (_, Some(stored)) if !stale_via => stored,
            (_, stored) => match reach_in(&mut reach_cache, sources, f) {
                None => stored.unwrap_or_else(|| Action::Package(package.clone())),
                Some(reach) => {
                    from_tree = true;
                    match reach.parents_of(&package, &version) {
                        Some(parents) if parents.contains(&package) => {
                            Action::Direct(package.clone())
                        }
                        Some(parents) if !parents.is_empty() => {
                            let parents: Vec<String> = parents.into_iter().collect();
                            // Without a version there is nothing to ask the ranges.
                            let chain = fixed.as_deref().map_or(Chain::Unknown, |fixed| {
                                reach.chain(&parents, &package, &version, fixed)
                            });
                            Action::Via(parents, chain)
                        }
                        // Not reached by any direct dependency read: an override only when every
                        // direct dependency was read, else no claim is made about who brings it in.
                        _ if reach.complete => Action::Override(package.clone()),
                        _ => Action::Package(package.clone()),
                    }
                }
            },
        };
        // A via row names its parents' current versions. A row an earlier build regrouped may
        // store the parent and not its version: the tree is read for it when the folder is there.
        let parent_versions = match &action {
            Action::Via(parents, _)
                if from_tree || !f.captures.contains_key(PARENT_VERSION_CAPTURE) =>
            {
                reach_in(&mut reach_cache, sources, f).and_then(|reach| {
                    let by_parent: BTreeMap<String, BTreeSet<String>> = parents
                        .iter()
                        .map(|p| (p.clone(), reach.versions_of(p, &package, &version)))
                        .collect();
                    let encoded = parent_upgrade::encode_versions(&by_parent);
                    (!encoded.is_empty()).then_some(encoded)
                })
            }
            _ => None,
        };
        rows.push((
            f.repo.clone(),
            Row {
                idx,
                action,
                from_tree,
                parent_versions,
            },
        ));
    }
    // One group for each (repo, action). Ordinals follow the sorted keys, so they are the same
    // for the same rows on every run. The numbering is global over the sorted (repo, action) keys and so unique under the one rule node.
    let mut groups: BTreeMap<(String, Action), Vec<usize>> = BTreeMap::new();
    for (repo, row) in &rows {
        groups
            .entry((repo.clone(), row.action.clone()))
            .or_default()
            .push(row.idx);
    }
    let mut by_id: BTreeMap<String, Action> = BTreeMap::new();
    for &i in &skipped {
        let placed = crate::review_tree::place_row(&findings[i], &tools);
        let bare = placed.rule.strip_prefix("rule:").unwrap_or(&placed.rule);
        let path = vec![
            placed.area,
            placed.rule.clone(),
            format!("sub:{bare}/{}", crate::review_tree::UNPLACED_SEGMENT),
        ];
        if findings[i].group_path != path {
            findings[i].group_path = path;
            moved = true;
        }
    }
    for (n, ((_, action), idxs)) in groups.iter().enumerate() {
        by_id.insert(format!("sub:DEP-AUDIT-1/{}", n + 1), action.clone());
        for &i in idxs {
            let placed = crate::review_tree::place_row(&findings[i], &tools);
            let bare = placed.rule.strip_prefix("rule:").unwrap_or(&placed.rule);
            let path = vec![
                placed.area,
                placed.rule.clone(),
                format!("sub:{bare}/{}", n + 1),
            ];
            if findings[i].group_path != path {
                findings[i].group_path = path;
                moved = true;
            }
        }
    }
    for (_, row) in &rows {
        if row.action.read_from_tree() {
            let value = row.action.encode();
            if findings[row.idx].captures.get(UPGRADE_CAPTURE) != Some(&value) {
                findings[row.idx]
                    .captures
                    .insert(UPGRADE_CAPTURE.to_string(), value);
            }
        }
        // What the ranges say is stored with a via action read from the tree; a row whose action
        // was read again and is no longer via drops it.
        let captures = &mut findings[row.idx].captures;
        match &row.action {
            Action::Via(_, chain) if row.from_tree => {
                captures.insert(CHAIN_CAPTURE.to_string(), chain.encode());
                if row.parent_versions.is_none() {
                    captures.remove(PARENT_VERSION_CAPTURE);
                }
            }
            Action::Via(..) => {}
            _ => {
                captures.remove(CHAIN_CAPTURE);
            }
        }
        if let Some(versions) = &row.parent_versions {
            findings[row.idx]
                .captures
                .insert(PARENT_VERSION_CAPTURE.to_string(), versions.clone());
        }
        // A via row's own Fix names the parent upgrade (#643), and an override row's names the
        // override (#828). The dependency check wrote "Upgrade <package>" before the tree was
        // read, which the client cannot act on in either case.
        if let Some(text) = row_action_text(&findings[row.idx]) {
            if findings[row.idx].fix_specific.as_deref() != Some(text.as_str()) {
                findings[row.idx].fix_specific = Some(text);
            }
        }
    }
    (moved, by_id)
}

/// What the Fix says, for one group: `(label, cause, summary)`. `members` is the package and the
/// fixed version of each advisory row. `ups` is the parent upgrade of
/// each member row of a via group ([`ParentUpgrade::of`]) and `upgrade` the versions the group
/// moves ([`Upgrade`], #1609), which the label names. The summary ends with
/// [`Upgrade::note`]: how many advisories the upgrade closes and whether to read the release notes.
fn group_text(
    action: &Action,
    members: &[(&str, &str)],
    ups: &[ParentUpgrade],
    upgrade: &Upgrade,
) -> (String, String, String) {
    let moved = |pkg: &str| {
        upgrade
            .move_of(pkg)
            .map_or_else(|| pkg.to_string(), upgrade_versions::Move::words)
    };
    let note = upgrade.note();
    let target = |pkg: &str| upgrade.move_of(pkg).and_then(|m| m.to.clone());
    match action {
        Action::Direct(p) | Action::Package(p) => {
            let label = format!("Upgrade {}", moved(p));
            let cause = match target(p) {
                Some(v) if members.iter().any(|(own, fixed)| *own == p && *fixed == v) => format!(
                    "{p} has known advisories. Version {v} or later is the highest fixed version \
                     among them."
                ),
                // The patch of one advisory is inside the versions another one affects.
                Some(v) => format!(
                    "{p} has known advisories. Version {v} is the lowest one they name that \
                     none of them affects."
                ),
                None => format!(
                    "{p} has known advisories. Their patched version is not stated in this \
                     inspection."
                ),
            };
            (label.clone(), cause, format!("{label}. {note}"))
        }
        Action::Via(parents, _) => {
            // The one producer of the parent-upgrade sentence, so the Fix and each of its rows
            // say the same thing (#643).
            let refs: Vec<&ParentUpgrade> = ups.iter().collect();
            match (
                parent_upgrade::label(&refs, &upgrade.moves_in_words()),
                parent_upgrade::cause(&refs),
                parent_upgrade_fix(&refs),
            ) {
                (Some(label), Some(cause), Some(summary)) => {
                    (label, cause, format!("{summary} {note}"))
                }
                // No member row states a fixed version (cannot happen for a via group, whose
                // rows all have one): say the parents are the upgrade, with no version.
                _ => {
                    let parent = parents.join(" and ");
                    let label = format!("Upgrade {parent} to pull in fixed dependencies");
                    let cause = format!(
                        "{parent} {} in packages with known advisories, so {parent} {} to \
                         upgrade.",
                        if parents.len() == 1 {
                            "brings"
                        } else {
                            "bring"
                        },
                        if parents.len() == 1 {
                            "is the package"
                        } else {
                            "are the packages"
                        }
                    );
                    (label.clone(), cause, format!("{label}. {note}"))
                }
            }
        }
        Action::Override(p) => {
            // The one producer of the override sentence, so the Fix and each of its rows say the
            // same thing (#828).
            let label = override_upgrade::group_label(&moved(p));
            let cause = override_upgrade::cause(p, target(p).as_deref());
            (label.clone(), cause, format!("{label}. {note}"))
        }
        Action::NoFix(p) => {
            let installed = upgrade
                .move_of(p)
                .and_then(|m| m.from.as_ref())
                .map(|v| format!(", installed at {v}"))
                .unwrap_or_default();
            let label = format!("No fixed version of {p} yet{installed}");
            let cause = format!(
                "{p} has known advisories and no release fixes them yet. Replace the package, \
                 remove it or accept the risk until a fix ships."
            );
            (label.clone(), cause, format!("{label}. {note}"))
        }
    }
}

/// Correct what an earlier build saved: a fixed version that is not above the installed one goes
/// ([`fixed_version::correct_saved`]), and the Fixes of those rows are written again without it.
/// No row moves to another group, so a decision made on a Fix stays on it. Returns whether
/// anything changed.
pub(crate) fn correct_saved_versions(report: &mut crate::onboard::ScanReport) -> bool {
    let mut corrected: BTreeSet<String> = BTreeSet::new();
    for f in report.findings.iter_mut().chain(&mut report.discarded) {
        if fixed_version::correct_saved(f) {
            corrected.insert(f.site_key.clone());
        }
    }
    if corrected.is_empty() {
        return false;
    }
    let Some(tree) = report.tree.as_mut() else {
        return true;
    };
    let by_key: BTreeMap<&str, &Finding> = report
        .findings
        .iter()
        .map(|f| (f.site_key.as_str(), f))
        .collect();
    let groups: BTreeMap<String, Action> = tree
        .nodes
        .iter()
        .filter(|n| n.id.starts_with("sub:"))
        .filter(|n| n.members.iter().any(|k| corrected.contains(k)))
        .filter_map(|n| {
            let first = n.members.iter().find_map(|k| by_key.get(k.as_str()))?;
            Some((n.id.clone(), stored_action(first)?))
        })
        .collect();
    write_texts(tree, &report.findings, &groups);
    true
}

/// The action a saved row was grouped by: the one read from its lockfile's tree, else the upgrade
/// of its own package.
fn stored_action(f: &Finding) -> Option<Action> {
    let (package, _) = coordinate(f)?;
    let stored = f
        .captures
        .get(UPGRADE_CAPTURE)
        .and_then(|s| Action::decode(s));
    Some(stored.unwrap_or(Action::Package(package)))
}

/// Write the deterministic text of every upgrade group node, from the group's key (its action)
/// and the facts of its members. A node keeps the text its id had in an earlier tree, and a
/// regrouped run reuses the ids of the earlier grouping, so the text is always written here.
fn write_texts(
    tree: &mut crate::review_tree::ReviewTree,
    findings: &[Finding],
    groups: &BTreeMap<String, Action>,
) {
    let by_key: BTreeMap<&str, &Finding> =
        findings.iter().map(|f| (f.site_key.as_str(), f)).collect();
    for node in tree.nodes.iter_mut() {
        let Some(action) = groups.get(&node.id) else {
            continue;
        };
        let members: Vec<&Finding> = node
            .members
            .iter()
            .filter_map(|k| by_key.get(k.as_str()).copied())
            .collect();
        let Some((label, cause, summary)) = text_of(action, &members) else {
            continue;
        };
        node.label = label;
        node.cause = Some(cause);
        node.summary = Some(summary);
        node.summary_source = TextSource::Model;
        node.why_business = None;
        node.why_technical = None;
    }
}

/// [`group_text`] of the rows `members`; `None` when no row of them names a package.
fn text_of(action: &Action, members: &[&Finding]) -> Option<(String, String, String)> {
    let facts: Vec<(String, String)> = members
        .iter()
        .filter_map(|f| {
            let (package, _) = coordinate(f)?;
            Some((
                package,
                fixed_version::stated_version(f).unwrap_or_default(),
            ))
        })
        .collect();
    let refs: Vec<(&str, &str)> = facts
        .iter()
        .map(|(p, v)| (p.as_str(), v.as_str()))
        .collect();
    let ups: Vec<ParentUpgrade> = members
        .iter()
        .filter_map(|f| ParentUpgrade::of(f))
        .collect();
    let moved: Vec<UpgradeRow> = members.iter().filter_map(|f| UpgradeRow::of(f)).collect();
    let upgrade = Upgrade::of(&moved)?;
    Some(group_text(action, &refs, &ups, &upgrade))
}

/// Write the name and the cause of each upgrade group again from the advisories that are left, so
/// a Fix is not named by an advisory the reviewer ruled out or by a version an earlier build
/// stored: "What to do" is worked out from the same rows. `left` says whether a row is one of them.
///
/// Only what the engine wrote is written again: not a group the reviewer named by a split, and not
/// one whose rows ask for several things, which no engine text names. The summary stays: the
/// reviewer reads it beside the rows, and an edit of it is tied to its words. A group with no
/// advisory left keeps its name.
pub(crate) fn name_by_what_is_left(
    tree: &mut crate::review_tree::ReviewTree,
    findings: &[Finding],
    left: impl Fn(&Finding) -> bool,
) {
    let mut rows: BTreeMap<&str, Vec<&Finding>> = BTreeMap::new();
    for f in findings.iter().filter(|f| f.rule_id == DEP_AUDIT_RULE_ID) {
        if let Some(group) = f.group_path.get(2).filter(|_| left(f)) {
            rows.entry(group).or_default().push(f);
        }
    }
    if rows.is_empty() {
        return;
    }
    for node in &mut tree.nodes {
        let Some(members) = rows.get(node.id.as_str()) else {
            continue;
        };
        if crate::report_export::overlay::splits::is_named_by_a_split(&node.id)
            || !WRITTEN_BY_THE_ENGINE
                .iter()
                .any(|start| node.label.starts_with(start))
        {
            continue;
        }
        let action = |f: &Finding| match fixed_version::stated(f) {
            FixedVersion::NoneYet => coordinate(f).map(|(package, _)| Action::NoFix(package)),
            _ => stored_action(f),
        };
        let Some(asked) = action(members[0]) else {
            continue;
        };
        if members.iter().any(|f| action(f).as_ref() != Some(&asked)) {
            continue;
        }
        if let Some((label, cause, _)) = text_of(&asked, members) {
            node.label = label;
            node.cause = Some(cause);
        }
    }
}

/// How each name of [`group_text`] begins.
const WRITTEN_BY_THE_ENGINE: &[&str] = &[
    "Upgrade ",
    "Update the lockfile to move ",
    "Add an override for ",
    "No fixed version of ",
];

#[cfg(test)]
#[path = "dep_upgrade_groups_tests.rs"]
mod tests;

#[cfg(test)]
mod chain_tests;
