//! Fix families: the pure planner (#668).
//!
//! A Family is one unit of fix work: one branch from the client's base and one pull request that
//! merges on its own, whichever Family merges first (the no-cascade requirement on #409). Each Fix
//! stays its own row; the Family is the group that runs, gets approved and is delivered.
//!
//! The lead coordinator owns the plan (owner direction on #668, 2026-11-30). This function is its
//! mechanical check and its first prediction: file overlap is a fact, so the grouping is a pure
//! function of the included Fixes, the files each one is predicted to touch and the shared files
//! the caller names. No I/O, no clock, no model call.
//!
//! # Input
//!
//! One [`FixInput`] per included Fix: its id, its place in the package order, its repository, the
//! files its findings live in (the mechanical prediction) and, for a dependency upgrade, its
//! package manager. Plus [`SharedFiles`]: per repository, the files many Fixes may each need to
//! add an entry to (a changelog, an index, a registry). Which files count as shared is the
//! caller's choice; this module has no default list.
//!
//! # The rules
//!
//! 1. **The same file joins.** Two Fixes that touch the same file of the same repository are in
//!    one Family, transitively: if A and B share one file and B and C share another, A, B and C
//!    are one Family.
//! 2. **No file in common, no join.** A Fix that shares no file with another is a Family of
//!    its own.
//! 3. **Families never cross repositories.** The same path in two repositories is two files.
//! 4. **Dependency upgrades join per package manager.** Upgrades of one package manager in one
//!    repository share its lockfile, so they are one Family even when their predicted files do
//!    not overlap. Upgrades of different package managers, or in different repositories, do not
//!    join on that ground. The lockfile itself joins nothing unless it is in the predicted
//!    files, so the caller lists an upgrade's manifest and lockfile among its files: that puts
//!    them in its write scope and joins a code Fix that edits them too.
//! 5. **A shared file is not a join reason.** It gets exactly one owning Family, which carries
//!    every entry for it; the other Families that touch it do not write it. Owning Families come
//!    after every other Family in the merge order.
//!
//! # The owner of a shared file (open product point, asked on the pull request)
//!
//! Of the Families that touch a shared file, the owner is the one whose first Fix comes latest in
//! the package order (ties broken by repository, then Fix id, so the choice is always the same).
//! That puts the owner where the merge order already wants it: last. Because the owner and the
//! merge order use the same key (a Family's first Fix), the owner of a shared file merges after
//! every Family that touches that file, other owners included, so it can carry every entry. An
//! owner is always a Family of real Fixes; the planner never makes a Family that holds only
//! shared files. A Fix whose predicted files are all shared, in a Family that owns none of them,
//! has an empty write scope: the plan shows it as is, and the coordinator decides.
//!
//! # Output
//!
//! A [`FamilyPlan`]: the Families in merge order, and every touched shared file with its owner.
//! Each [`Family`] has an id in merge order (`F-1`, `F-2`, as the Fix tier flow writes them), its
//! repository, its Fix ids in package order, its write scope (its own files plus the shared files
//! it owns), the reasons its Fixes were joined ("both edit src/cart.ts") and its place in the
//! merge order.
//!
//! The merge order is: Families that own no shared file, then owning Families; within each part,
//! by the package order of the Family's first Fix (then repository, then Fix id).
//!
//! # Determinism
//!
//! The input is sorted before anything is grouped, and every list in the output is sorted, so the
//! same Fixes in any order give the same plan. File paths are compared after a light spelling
//! clean-up ([`normalize_path`]: `\` becomes `/`, empty and `.` segments are dropped, `..` removes
//! the segment before it and a path that still starts with `..` is refused), because a missed
//! overlap is the failure that leads to a merge cascade.
//! Case is kept: `src/Cart.ts` and `src/cart.ts` are two files, as on a case-sensitive checkout.
//! Shared files and package manager names read from JSON go through the same clean-up.
//!
//! # Refused input
//!
//! A Fix id given twice ([`PlanError::DuplicateFix`]), an upgrade with a blank package manager
//! ([`PlanError::BlankPackageManager`]) and a Fix with a predicted file that leaves the
//! repository ([`PlanError::PathOutsideRepository`], a path that still starts with `..` after
//! clean-up) are refused, naming the smallest such Fix id, so the error does not depend on the
//! input order either. A shared file that leaves its repository is refused too
//! ([`PlanError::SharedFileOutsideRepository`], the first by repository then path). A path
//! outside the repository could name a file of another repository, so it never enters a write
//! scope.
//!
//! # What comes later
//!
//! The coordinator (#670) improves the prediction, joins Families whose real diffs overlap and
//! splits a Family into a "lands after" pair. The pair check (#669) proves every pair of pull
//! requests merges in either order. The write jail (acceptance criterion 3 of #668) refuses a
//! write outside the Family's write scope, so a prediction that missed shows up at write time.
//! Branch names, storage and the Family rows in the Fixes view are later stories too.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

/// The id of a Fix, as the review tree gives it (twelve hex digits for a package Fix).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FixId(String);

impl FixId {
    pub fn new(id: impl Into<String>) -> Self {
        FixId(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for FixId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The id of a Family: `F-` and its place in the merge order, counted from 1.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FamilyId(String);

impl FamilyId {
    /// The id of the Family at `merge_order` (1 is the first to merge).
    pub fn at(merge_order: usize) -> Self {
        FamilyId(format!("F-{merge_order}"))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for FamilyId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A package manager, by name (`npm`, `cargo`, `pip`). Kept trimmed and in lower case, so `NPM`
/// and `npm` share one lockfile. Read from JSON through the same constructor.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub struct PackageManager(String);

impl From<String> for PackageManager {
    fn from(name: String) -> Self {
        PackageManager::new(name)
    }
}

impl From<PackageManager> for String {
    fn from(manager: PackageManager) -> Self {
        manager.0
    }
}

impl PackageManager {
    pub fn new(name: impl AsRef<str>) -> Self {
        PackageManager(name.as_ref().trim().to_lowercase())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether the name is empty after trimming: such an upgrade cannot be planned.
    pub fn is_blank(&self) -> bool {
        self.0.is_empty()
    }
}

/// One included Fix, as the planner sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixInput {
    pub id: FixId,
    /// The Fix's place in the package (Fix 1, Fix 2, ...). Orders the Fixes inside a Family and
    /// the Families in the merge order.
    pub package_order: u32,
    pub repository: String,
    /// The repository-relative files the Fix is predicted to touch: the files its findings live
    /// in. Order and repeats do not matter.
    pub files: Vec<String>,
    /// For a dependency upgrade, its package manager.
    pub upgrade: Option<PackageManager>,
}

/// The files, per repository, that many Fixes may each add an entry to (a changelog, an index, a
/// registry). Touching one never joins two Fixes; each gets exactly one owning Family.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "SharedFilesRaw")]
pub struct SharedFiles {
    by_repository: BTreeMap<String, BTreeSet<String>>,
}

/// The JSON shape of [`SharedFiles`], read before its paths are normalized.
#[derive(Deserialize)]
struct SharedFilesRaw {
    by_repository: BTreeMap<String, BTreeSet<String>>,
}

impl From<SharedFilesRaw> for SharedFiles {
    fn from(raw: SharedFilesRaw) -> Self {
        let mut shared = SharedFiles::new();
        for (repository, paths) in raw.by_repository {
            for path in paths {
                shared.insert(repository.clone(), &path);
            }
        }
        shared
    }
}

impl SharedFiles {
    pub fn new() -> Self {
        SharedFiles::default()
    }

    /// Adds `path` of `repository` and returns the set, for building one in a chain.
    pub fn with(mut self, repository: impl Into<String>, path: &str) -> Self {
        self.insert(repository, path);
        self
    }

    /// Adds `path` of `repository`. A path that is empty after [`normalize_path`] is ignored.
    /// A path that leaves the repository is kept as cleaned up, so [`plan_families`] refuses the
    /// whole set ([`PlanError::SharedFileOutsideRepository`]); it never matches a Fix's file.
    pub fn insert(&mut self, repository: impl Into<String>, path: &str) {
        let path = match normalize_path(path) {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(OutsideRepository(path)) => path,
        };
        self.by_repository
            .entry(repository.into())
            .or_default()
            .insert(path);
    }

    /// The first shared file, by repository then path, that leaves its repository.
    fn first_outside(&self) -> Option<(&str, &str)> {
        self.by_repository.iter().find_map(|(repository, paths)| {
            paths
                .iter()
                .find(|path| is_outside(path))
                .map(|path| (repository.as_str(), path.as_str()))
        })
    }

    /// Whether `path` (already normalized) of `repository` is shared.
    pub fn contains(&self, repository: &str, path: &str) -> bool {
        self.by_repository
            .get(repository)
            .is_some_and(|paths| paths.contains(path))
    }
}

/// Why the Fixes of a Family were joined. One reason per file two or more of them touch, and one
/// per package manager two or more of them upgrade.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JoinReason {
    /// These Fixes all touch `path`.
    SameFile { path: String, fixes: Vec<FixId> },
    /// These Fixes all upgrade dependencies of `package_manager`, so they share its lockfile.
    SameLockfile {
        package_manager: PackageManager,
        fixes: Vec<FixId>,
    },
}

impl JoinReason {
    /// The Fixes this reason joins, in package order.
    pub fn fixes(&self) -> &[FixId] {
        match self {
            JoinReason::SameFile { fixes, .. } | JoinReason::SameLockfile { fixes, .. } => fixes,
        }
    }

    /// The reason as the Family row reads it after "Why joined: ".
    pub fn text(&self) -> String {
        let who = match self.fixes().len() {
            2 => "both".to_string(),
            n => format!("all {n}"),
        };
        match self {
            JoinReason::SameFile { path, .. } => format!("{who} edit {path}"),
            JoinReason::SameLockfile {
                package_manager, ..
            } => format!(
                "{who} upgrade {} dependencies (one lockfile)",
                package_manager.as_str()
            ),
        }
    }
}

/// One Family: one branch and one pull request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Family {
    /// `F-` and the merge order.
    pub id: FamilyId,
    /// Its place in the merge order, counted from 1.
    pub merge_order: usize,
    pub repository: String,
    /// Its Fixes, in package order.
    pub fixes: Vec<FixId>,
    /// Its write scope, sorted: the files of its Fixes that are not shared, plus the shared files
    /// it owns. A shared file another Family owns is not in it.
    pub writes: Vec<String>,
    /// The shared files it owns, sorted. Not empty exactly when the Family is an owner.
    pub owns: Vec<String>,
    /// Why its Fixes were joined, files first (by path), then lockfiles (by package manager).
    /// Empty for a Family of one Fix.
    pub why_joined: Vec<JoinReason>,
}

impl Family {
    /// Whether the Family owns a shared file (and so comes after every non-owner).
    pub fn is_owner(&self) -> bool {
        !self.owns.is_empty()
    }
}

/// A shared file that at least one Fix touches, and the Family that owns it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedFileOwner {
    pub repository: String,
    pub path: String,
    pub owner: FamilyId,
    /// Every Fix that touches it, in package order: the entries its owner carries.
    pub touched_by: Vec<FixId>,
}

/// The plan: the Families in merge order and the owner of every touched shared file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FamilyPlan {
    pub families: Vec<Family>,
    /// Sorted by repository, then path.
    pub shared_files: Vec<SharedFileOwner>,
}

impl FamilyPlan {
    /// The Family that holds `fix`.
    pub fn family_of(&self, fix: &FixId) -> Option<&Family> {
        self.families
            .iter()
            .find(|family| family.fixes.contains(fix))
    }
}

/// Why no plan could be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanError {
    /// The same Fix id was given twice. Planning it would put one Fix in two Families, or join
    /// two different Fixes under one id, so the input is refused.
    DuplicateFix(FixId),
    /// A dependency upgrade named no package manager, so its lockfile is unknown.
    BlankPackageManager(FixId),
    /// A predicted file of this Fix leaves the repository (it starts with `..` after
    /// [`normalize_path`]). It could name a file of another repository, so it never enters a
    /// write scope.
    PathOutsideRepository(FixId),
    /// A shared file leaves its repository (it starts with `..` after [`normalize_path`]).
    SharedFileOutsideRepository { repository: String, path: String },
}

impl fmt::Display for PlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PlanError::DuplicateFix(id) => write!(f, "Fix {id} was given more than once"),
            PlanError::BlankPackageManager(id) => {
                write!(
                    f,
                    "Fix {id} is a dependency upgrade with no package manager"
                )
            }
            PlanError::PathOutsideRepository(id) => {
                write!(f, "Fix {id} names a file outside its repository")
            }
            PlanError::SharedFileOutsideRepository { repository, path } => write!(
                f,
                "The shared file {path} of {repository} is outside its repository"
            ),
        }
    }
}

impl std::error::Error for PlanError {}

/// A repository-relative path that leaves the repository: after [`normalize_path`] it still
/// starts with `..`. Holds that cleaned-up spelling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutsideRepository(pub String);

/// Cleans up the spelling of a repository-relative path so two spellings of one file compare
/// equal: `\` becomes `/`, empty and `.` segments are dropped and `..` removes the segment
/// before it (`./src//a.ts` and `lib/../src/a.ts` are `src/a.ts`). `Ok(None)` when nothing is
/// left. A path that still starts with `..` leaves the repository and is refused
/// ([`OutsideRepository`]), so it never reads as a file inside it.
pub fn normalize_path(path: &str) -> Result<Option<String>, OutsideRepository> {
    let unified = path.trim().replace('\\', "/");
    let mut segments: Vec<&str> = Vec::new();
    for segment in unified.split('/') {
        match segment {
            "" | "." => {}
            ".." if segments.last().is_some_and(|last| *last != "..") => {
                segments.pop();
            }
            other => segments.push(other),
        }
    }
    if segments.is_empty() {
        Ok(None)
    } else if segments[0] == ".." {
        Err(OutsideRepository(segments.join("/")))
    } else {
        Ok(Some(segments.join("/")))
    }
}

/// Whether a stored path (already through [`normalize_path`]) leaves its repository.
fn is_outside(path: &str) -> bool {
    path == ".." || path.starts_with("../")
}

/// A Fix after its input is checked and its files cleaned up.
struct Planned<'a> {
    input: &'a FixInput,
    /// Its files that are not shared in its repository, normalized and sorted.
    own_files: BTreeSet<String>,
    /// Its files that are shared in its repository, normalized and sorted.
    shared_files: BTreeSet<String>,
}

impl Planned<'_> {
    /// The order key: package order, then repository, then Fix id. Unique, because Fix ids are.
    fn key(&self) -> (u32, &str, &FixId) {
        (
            self.input.package_order,
            self.input.repository.as_str(),
            &self.input.id,
        )
    }
}

/// Union-find over the indices of the sorted Fixes. Each root is the smallest index of its set,
/// so the root of a group is its first Fix in the order key.
struct Groups {
    parent: Vec<usize>,
}

impl Groups {
    fn new(len: usize) -> Self {
        Groups {
            parent: (0..len).collect(),
        }
    }

    fn root(&mut self, mut index: usize) -> usize {
        while self.parent[index] != index {
            self.parent[index] = self.parent[self.parent[index]];
            index = self.parent[index];
        }
        index
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.root(a), self.root(b));
        let (low, high) = if a < b { (a, b) } else { (b, a) };
        self.parent[high] = low;
    }
}

/// Groups the included Fixes into Families. See the module docs for the rules.
pub fn plan_families(fixes: &[FixInput], shared: &SharedFiles) -> Result<FamilyPlan, PlanError> {
    // Checked in id order, so the error names the same Fix whatever the input order.
    let mut ids: Vec<&FixId> = fixes.iter().map(|input| &input.id).collect();
    ids.sort();
    if let Some(pair) = ids.windows(2).find(|pair| pair[0] == pair[1]) {
        return Err(PlanError::DuplicateFix(pair[0].clone()));
    }
    let mut blank: Vec<&FixId> = fixes
        .iter()
        .filter(|input| input.upgrade.as_ref().is_some_and(PackageManager::is_blank))
        .map(|input| &input.id)
        .collect();
    blank.sort();
    if let Some(id) = blank.first() {
        return Err(PlanError::BlankPackageManager((*id).clone()));
    }
    let mut outside: Vec<&FixId> = fixes
        .iter()
        .filter(|input| input.files.iter().any(|path| normalize_path(path).is_err()))
        .map(|input| &input.id)
        .collect();
    outside.sort();
    if let Some(id) = outside.first() {
        return Err(PlanError::PathOutsideRepository((*id).clone()));
    }
    if let Some((repository, path)) = shared.first_outside() {
        return Err(PlanError::SharedFileOutsideRepository {
            repository: repository.to_string(),
            path: path.to_string(),
        });
    }

    // Sort first, so nothing below depends on the input order.
    let mut planned: Vec<Planned<'_>> = fixes
        .iter()
        .map(|input| {
            let (shared_files, own_files) = input
                .files
                .iter()
                // Checked above: no file leaves the repository.
                .filter_map(|path| normalize_path(path).ok().flatten())
                .partition(|path| shared.contains(&input.repository, path));
            Planned {
                input,
                own_files,
                shared_files,
            }
        })
        .collect();
    planned.sort_by(|a, b| a.key().cmp(&b.key()));

    // Who touches each non-shared file, and who upgrades each package manager, per repository.
    // Indices are pushed in sorted order, so each list is already in package order.
    let mut by_file: BTreeMap<(&str, &str), Vec<usize>> = BTreeMap::new();
    let mut by_lockfile: BTreeMap<(&str, &PackageManager), Vec<usize>> = BTreeMap::new();
    for (index, fix) in planned.iter().enumerate() {
        let repository = fix.input.repository.as_str();
        for path in &fix.own_files {
            by_file.entry((repository, path)).or_default().push(index);
        }
        if let Some(manager) = &fix.input.upgrade {
            by_lockfile
                .entry((repository, manager))
                .or_default()
                .push(index);
        }
    }

    let mut groups = Groups::new(planned.len());
    for members in by_file.values().chain(by_lockfile.values()) {
        for pair in members.windows(2) {
            groups.join(pair[0], pair[1]);
        }
    }

    // Each group by its root (its first Fix), members in order.
    let mut members_of: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for index in 0..planned.len() {
        members_of
            .entry(groups.root(index))
            .or_default()
            .push(index);
    }

    // The owner of a shared file: of the groups that touch it, the one whose first Fix comes
    // latest. Roots are indices in the order key, so that is the largest root.
    let mut touched_by: BTreeMap<(&str, &str), Vec<usize>> = BTreeMap::new();
    for (index, fix) in planned.iter().enumerate() {
        for path in &fix.shared_files {
            touched_by
                .entry((fix.input.repository.as_str(), path))
                .or_default()
                .push(index);
        }
    }
    let mut owned_by: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
    let mut owner_root: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for (&(repository, path), touching) in &touched_by {
        let root = touching
            .iter()
            .map(|&index| groups.root(index))
            .max()
            .expect("a touched shared file has a Fix that touches it");
        owned_by.entry(root).or_default().insert(path.to_string());
        owner_root.insert((repository, path), root);
    }

    // Merge order: non-owners, then owners; each part by its first Fix.
    let mut roots: Vec<usize> = members_of.keys().copied().collect();
    roots.sort_by_key(|root| (owned_by.contains_key(root), *root));
    let family_of_root: BTreeMap<usize, FamilyId> = roots
        .iter()
        .enumerate()
        .map(|(position, &root)| (root, FamilyId::at(position + 1)))
        .collect();

    let fix_ids = |indices: &[usize]| -> Vec<FixId> {
        indices
            .iter()
            .map(|&index| planned[index].input.id.clone())
            .collect()
    };

    let families = roots
        .iter()
        .enumerate()
        .map(|(position, root)| {
            let members = &members_of[root];
            let first = &planned[members[0]];
            let repository = first.input.repository.as_str();
            let owns = owned_by.get(root).cloned().unwrap_or_default();
            let mut writes: BTreeSet<String> = owns.clone();
            for &index in members {
                writes.extend(planned[index].own_files.iter().cloned());
            }

            let mut why_joined = Vec::new();
            if members.len() > 1 {
                let files: BTreeSet<&String> = members
                    .iter()
                    .flat_map(|&index| planned[index].own_files.iter())
                    .collect();
                for path in files {
                    let touching = &by_file[&(repository, path.as_str())];
                    if touching.len() > 1 {
                        why_joined.push(JoinReason::SameFile {
                            path: path.clone(),
                            fixes: fix_ids(touching),
                        });
                    }
                }
                let managers: BTreeSet<&PackageManager> = members
                    .iter()
                    .filter_map(|&index| planned[index].input.upgrade.as_ref())
                    .collect();
                for manager in managers {
                    let upgrading = &by_lockfile[&(repository, manager)];
                    if upgrading.len() > 1 {
                        why_joined.push(JoinReason::SameLockfile {
                            package_manager: manager.clone(),
                            fixes: fix_ids(upgrading),
                        });
                    }
                }
            }

            Family {
                id: family_of_root[root].clone(),
                merge_order: position + 1,
                repository: repository.to_string(),
                fixes: fix_ids(members),
                writes: writes.into_iter().collect(),
                owns: owns.into_iter().collect(),
                why_joined,
            }
        })
        .collect();

    let shared_files = touched_by
        .iter()
        .map(|(&(repository, path), touching)| SharedFileOwner {
            repository: repository.to_string(),
            path: path.to_string(),
            owner: family_of_root[&owner_root[&(repository, path)]].clone(),
            touched_by: fix_ids(touching),
        })
        .collect();

    Ok(FamilyPlan {
        families,
        shared_files,
    })
}

#[cfg(test)]
#[path = "fix_family_tests.rs"]
mod tests;
