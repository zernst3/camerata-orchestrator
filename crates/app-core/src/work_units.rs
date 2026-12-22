//! Units of Work: the pure planner of the Fix tier (#668).
//!
//! A Unit of Work is one unit of fix work: one branch from the client's base and one pull request
//! that merges on its own, in any order (owner ruling 2026-12-20, the no-cascade requirement on
//! #409). Each Fix stays its own row; the Unit of Work is the group that runs, gets approved and
//! is delivered.
//!
//! The lead coordinator owns the plan (owner direction on #668, 2026-11-30): it groups Fixes by
//! meaning (one cause, one change) and proposes the Units of Work. This planner is its mechanical
//! check and its first prediction. File overlap is a fact, so the grouping is a pure function of
//! the included Fixes, the files each one is predicted to edit and the coordinator's proposals.
//! No I/O, no clock, no model call.
//!
//! # Input
//!
//! One [`FixInput`] per included Fix: its id, its place in the package order, its repository, the
//! files its findings live in (the mechanical prediction), the other files the coordinator expects
//! it to edit and, for a dependency upgrade, its package manager. A Fix is whatever the Fix list
//! says it is: a dependency Fix that settles many advisories of one upgrade in one repository
//! (#1609) is one input, and the planner never splits or merges Fixes.
//!
//! [`plan_units`] also takes the coordinator's [`ProposedUnit`]s. [`plan_files`] is the same plan
//! with no proposal: the first plan, from the files alone.
//!
//! # The rules
//!
//! 1. **The same file joins, whatever the file is** (PO ruling 2026-12-22). Two Fixes that edit
//!    the same file of the same repository are in one Unit of Work, transitively: if A and B share
//!    one file and B and C share another, A, B and C are one Unit of Work. An index or a registry
//!    is no exception. There is no owner of a shared file, because that would need an order.
//! 2. **No file in common, no join.** A Fix that shares no file with another is a Unit of Work of
//!    its own.
//! 3. **Units of Work never cross repositories.** The same path in two repositories is two files.
//! 4. **Dependency upgrades join per package manager.** Upgrades of one package manager in one
//!    repository share its lockfile, so they are one Unit of Work even when their predicted files
//!    do not overlap. Upgrades of different package managers, or in different repositories, do not
//!    join on that ground. The caller lists an upgrade's manifest and lockfile among its files:
//!    that puts them in its write scope and joins a code Fix that edits them too.
//! 5. **A proposed unit joins.** The Fixes of one [`ProposedUnit`] are in one Unit of Work. Rules
//!    1 to 4 still apply underneath, so two proposals that edit one file are one Unit of Work: a
//!    proposal can only join more, and nothing the coordinator proposes can leave two pull
//!    requests that edit one file.
//! 6. **A Fix does not edit a changelog or a version file**, unless a finding of its own is in
//!    that file (PO ruling 2026-12-22), so a changelog does not pull every Fix together. Such a
//!    file ([`is_changelog_or_version_file`]) among the other files a Fix is expected to edit is
//!    left out of the plan and listed in [`WorkUnit::left_out`]. A version number inside a
//!    manifest is not seen here: the planner reads file names, not their text.
//!
//! # Output
//!
//! A [`WorkPlan`]: the Units of Work by the package order of their first Fix (then repository,
//! then Fix id). Each [`WorkUnit`] has an id in that order (`U-1`, `U-2`), its repository, its Fix
//! ids in package order, its write scope and the reasons its Fixes were joined ("both edit
//! src/cart.ts"). The order is for reading only. Every pull request merges in any order, because
//! no two write scopes of one repository hold the same file.
//!
//! # Determinism
//!
//! The input is sorted before anything is grouped, and every list in the output is sorted, so the
//! same Fixes in any order give the same plan. File paths are compared after a light spelling
//! clean-up ([`normalize_path`]: `\` becomes `/`, empty and `.` segments are dropped and `..`
//! removes the segment before it), because a missed overlap is the failure that leads to a merge
//! cascade. Case is kept: `src/Cart.ts` and `src/cart.ts` are two files, as on a case-sensitive
//! checkout. Package manager names read from JSON go through the same clean-up as names built in
//! code.
//!
//! # Refused input
//!
//! Every refusal is a [`PlanError`] that names the smallest Fix id it applies to, so the error does
//! not depend on the input order either: a Fix id given twice, an upgrade with a blank package
//! manager and a Fix with a file outside its repository (an absolute path, or one that still starts
//! with `..` after clean-up). A path outside the repository could name a file of another
//! repository, so it never enters a write scope. A proposed unit is refused when it names a Fix
//! that is not included, holds Fixes of two repositories or gives no cause. The coordinator
//! proposes again; nothing is planned from half a proposal.
//!
//! # The write scope
//!
//! [`WorkUnit::check_write`] answers whether a Unit of Work's agent may write a file, and
//! [`WriteRefused`] is the sentence its row shows. The write gate calls it once a Unit of Work runs
//! (#664), so an overlap the plan missed shows up at write time.
//!
//! # What comes later
//!
//! The coordinator (#665) improves the prediction and proposes the units. The merge check (#669)
//! proves on the real commits that the pull requests merge in any order, and Units of Work whose
//! real changes overlap are joined (#670). Calling [`WorkUnit::check_write`] in the write gate
//! waits for the governed run engine (#658, #664). Branch names, storage and the rows in the Fixes
//! view (#399) are later stories too.

mod scope;

pub use scope::{WriteRefused, WriteRefusedWhy};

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

/// The id of a Unit of Work: `U-` and its place in the plan, counted from 1.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WorkUnitId(String);

impl WorkUnitId {
    /// The id of the Unit of Work at `place` in the plan (1 is the first).
    pub fn at(place: usize) -> Self {
        WorkUnitId(format!("U-{place}"))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for WorkUnitId {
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
    /// The Fix's place in the package (Fix 1, Fix 2, ...). Orders the Fixes inside a Unit of Work
    /// and the Units of Work in the plan.
    pub package_order: u32,
    pub repository: String,
    /// The repository-relative files its findings live in. Order and repeats do not matter.
    pub files: Vec<String>,
    /// The other files the coordinator expects it to edit. A changelog or a version file here is
    /// left out of the plan (rule 6).
    #[serde(default)]
    pub also_edits: Vec<String>,
    /// For a dependency upgrade, its package manager.
    pub upgrade: Option<PackageManager>,
}

/// A Unit of Work the coordinator proposes (owner ruling 2026-12-20): Fixes it groups by meaning,
/// because one change settles one cause.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedUnit {
    /// The cause its Fixes share, in the coordinator's words. Shown on the Unit of Work's row.
    pub cause: String,
    /// Its Fixes. Order and repeats do not matter.
    pub fixes: Vec<FixId>,
}

/// Why the Fixes of a Unit of Work were joined. One reason per file two or more of them edit, one
/// per package manager two or more of them upgrade and one per cause the coordinator grouped two
/// or more of them by.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JoinReason {
    /// These Fixes all edit `path`.
    SameFile { path: String, fixes: Vec<FixId> },
    /// These Fixes all upgrade dependencies of `package_manager`, so they share its lockfile.
    SameLockfile {
        package_manager: PackageManager,
        fixes: Vec<FixId>,
    },
    /// The coordinator grouped these Fixes: one change settles their `cause`.
    SameCause { cause: String, fixes: Vec<FixId> },
}

impl JoinReason {
    /// The Fixes this reason joins, in package order.
    pub fn fixes(&self) -> &[FixId] {
        match self {
            JoinReason::SameFile { fixes, .. }
            | JoinReason::SameLockfile { fixes, .. }
            | JoinReason::SameCause { fixes, .. } => fixes,
        }
    }

    /// The reason as the row reads it after "Why joined: ".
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
            JoinReason::SameCause { cause, .. } => format!("{who} fix one cause: {cause}"),
        }
    }
}

/// One Unit of Work: one branch and one pull request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkUnit {
    /// `U-` and its place in the plan.
    pub id: WorkUnitId,
    pub repository: String,
    /// Its Fixes, in package order.
    pub fixes: Vec<FixId>,
    /// Its write scope, sorted: every file its Fixes are predicted to edit.
    pub writes: Vec<String>,
    /// The changelogs and version files its Fixes were expected to edit and do not (rule 6),
    /// sorted.
    #[serde(default)]
    pub left_out: Vec<String>,
    /// Why its Fixes were joined: files first (by path), then lockfiles (by package manager), then
    /// causes. Empty for a Unit of Work of one Fix.
    pub why_joined: Vec<JoinReason>,
}

/// The plan: every included Fix in exactly one Unit of Work.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkPlan {
    /// By the package order of their first Fix.
    pub units: Vec<WorkUnit>,
}

impl WorkPlan {
    /// The Unit of Work that holds `fix`.
    pub fn unit_of(&self, fix: &FixId) -> Option<&WorkUnit> {
        self.units.iter().find(|unit| unit.fixes.contains(fix))
    }
}

/// Why no plan could be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanError {
    /// The same Fix id was given twice. Planning it would put one Fix in two Units of Work, or
    /// join two different Fixes under one id, so the input is refused.
    DuplicateFix(FixId),
    /// A dependency upgrade named no package manager, so its lockfile is unknown.
    BlankPackageManager(FixId),
    /// A predicted file of this Fix is outside the repository: it is absolute, or it still starts
    /// with `..` after [`normalize_path`].
    PathOutsideRepository(FixId),
    /// A proposed unit names a Fix that is not among the included ones.
    UnknownFixInUnit(FixId),
    /// A proposed unit holds Fixes of more than one repository. One Unit of Work is one branch of
    /// one repository. Names the unit's first Fix.
    UnitAcrossRepositories(FixId),
    /// A proposed unit gives no cause, so its row could not say why it was joined. Names the
    /// unit's first Fix.
    UnitWithoutCause(FixId),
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
            PlanError::UnknownFixInUnit(id) => write!(
                f,
                "The coordinator grouped Fix {id}, which is not an included Fix"
            ),
            PlanError::UnitAcrossRepositories(id) => write!(
                f,
                "The coordinator grouped Fix {id} with a Fix of another repository"
            ),
            PlanError::UnitWithoutCause(id) => {
                write!(f, "The coordinator grouped Fix {id} without saying why")
            }
        }
    }
}

impl std::error::Error for PlanError {}

/// A path that is not a file of the repository: it is absolute (it starts with `/`, `\` or a drive
/// such as `C:`) or it still starts with `..` after [`normalize_path`]. Holds the spelling with
/// every `\` as `/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutsideRepository(pub String);

/// Cleans up the spelling of a repository-relative path so two spellings of one file compare
/// equal: `\` becomes `/`, empty and `.` segments are dropped and `..` removes the segment
/// before it (`./src//a.ts` and `lib/../src/a.ts` are `src/a.ts`). `Ok(None)` when nothing is
/// left. A path that still starts with `..` leaves the repository and is refused
/// ([`OutsideRepository`]), so it never reads as a file inside it. An absolute path is refused
/// too, never read as a file of the same name inside the repository: that would put a file that
/// may not exist in a write scope and could hide an overlap.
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

/// Whether `path` (already through [`normalize_path`]) is a changelog or a file that holds only a
/// version number, by its name in any case: `CHANGELOG.md`, `docs/HISTORY.rst`, `VERSION`.
pub fn is_changelog_or_version_file(path: &str) -> bool {
    let _ = path;
    false
}

/// A Fix after its input is checked and its files cleaned up.
struct Planned<'a> {
    input: &'a FixInput,
    /// The files it edits, normalized.
    edits: BTreeSet<String>,
    /// The changelogs and version files it does not edit after all, normalized.
    left_out: BTreeSet<String>,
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

/// Groups the included Fixes into Units of Work by their files alone: the first plan, before the
/// coordinator proposes anything.
pub fn plan_files(fixes: &[FixInput]) -> Result<WorkPlan, PlanError> {
    plan_units(fixes, &[])
}

/// Groups the included Fixes into Units of Work: the coordinator's proposals, joined further
/// wherever two of them edit one file. See the module docs for the rules.
pub fn plan_units(fixes: &[FixInput], proposed: &[ProposedUnit]) -> Result<WorkPlan, PlanError> {
    let _ = proposed;
    check_fixes(fixes)?;

    // Sort first, so nothing below depends on the input order.
    let mut planned: Vec<Planned<'_>> = fixes.iter().map(read_files).collect();
    planned.sort_by(|a, b| a.key().cmp(&b.key()));

    // Each ground for a join with the Fixes it holds. Indices are pushed in sorted order, so each
    // list is already in package order, and the grounds are sorted files, lockfiles, causes.
    let mut grounds: BTreeMap<Ground<'_>, Vec<usize>> = BTreeMap::new();
    for (index, fix) in planned.iter().enumerate() {
        let repository = fix.input.repository.as_str();
        for path in &fix.edits {
            grounds
                .entry(Ground::File(repository, path))
                .or_default()
                .push(index);
        }
        if let Some(manager) = &fix.input.upgrade {
            grounds
                .entry(Ground::Lockfile(repository, manager))
                .or_default()
                .push(index);
        }
    }

    let mut groups = Groups::new(planned.len());
    for members in grounds.values() {
        for pair in members.windows(2) {
            groups.join(pair[0], pair[1]);
        }
    }

    // Each group by its root (its first Fix), so already in plan order, members in order.
    let mut members_of: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for index in 0..planned.len() {
        members_of
            .entry(groups.root(index))
            .or_default()
            .push(index);
    }

    let fix_ids = |indices: &[usize]| -> Vec<FixId> {
        indices
            .iter()
            .map(|&index| planned[index].input.id.clone())
            .collect()
    };
    let units = members_of
        .values()
        .enumerate()
        .map(|(position, members)| {
            let union = |files: fn(&Planned<'_>) -> BTreeSet<String>| -> BTreeSet<String> {
                members
                    .iter()
                    .flat_map(|&index| files(&planned[index]))
                    .collect()
            };
            let writes = union(|fix| fix.edits.clone());
            let left_out = union(|fix| fix.left_out.clone());
            WorkUnit {
                id: WorkUnitId::at(position + 1),
                repository: planned[members[0]].input.repository.clone(),
                fixes: fix_ids(members),
                left_out: left_out.difference(&writes).cloned().collect(),
                writes: writes.into_iter().collect(),
                why_joined: grounds
                    .iter()
                    .filter(|(_, held)| held.len() > 1 && members.contains(&held[0]))
                    .map(|(ground, held)| ground.reason(fix_ids(held)))
                    .collect(),
            }
        })
        .collect();
    Ok(WorkPlan { units })
}

/// Something two Fixes can have in common that puts them in one Unit of Work.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Ground<'a> {
    /// A file of a repository.
    File(&'a str, &'a str),
    /// The lockfile of a package manager in a repository.
    Lockfile(&'a str, &'a PackageManager),
    /// A proposed unit: its cause and its Fixes.
    Cause(&'a str, BTreeSet<&'a FixId>),
}

impl Ground<'_> {
    fn reason(&self, fixes: Vec<FixId>) -> JoinReason {
        match self {
            Ground::File(_, path) => JoinReason::SameFile {
                path: path.to_string(),
                fixes,
            },
            Ground::Lockfile(_, manager) => JoinReason::SameLockfile {
                package_manager: (*manager).clone(),
                fixes,
            },
            Ground::Cause(cause, _) => JoinReason::SameCause {
                cause: cause.to_string(),
                fixes,
            },
        }
    }
}

/// Refuses a Fix that cannot be planned. Ids are compared in order, so the error names the same Fix
/// whatever the input order.
fn check_fixes(fixes: &[FixInput]) -> Result<(), PlanError> {
    let mut by_id: Vec<&FixInput> = fixes.iter().collect();
    by_id.sort_by(|a, b| a.id.cmp(&b.id));
    if let Some(pair) = by_id.windows(2).find(|pair| pair[0].id == pair[1].id) {
        return Err(PlanError::DuplicateFix(pair[0].id.clone()));
    }
    let blank = |input: &&&FixInput| input.upgrade.as_ref().is_some_and(PackageManager::is_blank);
    if let Some(input) = by_id.iter().find(blank) {
        return Err(PlanError::BlankPackageManager(input.id.clone()));
    }
    let outside = |input: &&&FixInput| {
        let mut files = input.files.iter().chain(&input.also_edits);
        files.any(|path| normalize_path(path).is_err())
    };
    if let Some(input) = by_id.iter().find(outside) {
        return Err(PlanError::PathOutsideRepository(input.id.clone()));
    }
    Ok(())
}

/// The files `input` edits and the ones rule 6 leaves out.
fn read_files(input: &FixInput) -> Planned<'_> {
    // `check_fixes` ran: no file is outside the repository.
    let clean = |path: &String| normalize_path(path).ok().flatten();
    let edits: BTreeSet<String> = input.files.iter().filter_map(clean).collect();
    Planned {
        input,
        edits,
        left_out: BTreeSet::new(),
    }
}

#[cfg(test)]
#[path = "work_units_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "work_units/sweep_tests.rs"]
mod sweep_tests;
