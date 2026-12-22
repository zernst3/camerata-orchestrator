//! The stub script builder of the Fix tier click-through (#789).
//!
//! Only the model provider and the code host are stubbed in the walk. This module builds what the
//! stubs answer, from the planted sample (`shop_planted.rs`) and nothing else, so the walk and its
//! doubles agree on every Unit of Work, branch file, test change, conflict and pull request:
//!
//! - **the plan**: the real Fix unit planner ([`plan_units`], #668) over the included Fixes
//!   and the files their findings live in, as the app plans them on **Confirm scope**;
//! - **the scripted builders**: per planned Unit of Work, the files its builder writes (each Fix's
//!   changes applied in package order to the sealed commit's text), the existing test files it
//!   edits and the Fixes that need the owner's decision first;
//! - **the conflicts**: each pair of Units of Work of one repository whose real diffs touch the
//!   same file although the plan predicted them apart;
//! - **the delivery**: the Units of Work after each conflicting pair is joined (#670), in merge
//!   order, with the pull request the code host double opens for each and how it ends on **Refresh
//!   pull requests**;
//! - **the baselines**: what the container runner's double reports for **Run baseline**.
//!
//! It fails closed: a change whose text is not in its file exactly once, a Fix named twice or
//! an excluded Fix that is not in the package is refused with a sentence naming it, never
//! skipped. No I/O, no clock: the same sample always gives the same script.

use std::collections::{BTreeMap, BTreeSet};

use camerata_app_core::fix_unit::{plan_units, UnitPlan, FixId, FixInput, SharedFiles};

use super::shop_planted::{self, Fix};

/// One Unit of Work as its scripted builder leaves it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitRun {
    /// The planner's id (`U-1`, in merge order).
    pub id: String,
    pub repository: &'static str,
    /// Its Fixes, in package order.
    pub fixes: Vec<&'static str>,
    /// Every file the builder wrote, with its whole text after the Unit of Work's changes.
    pub files: BTreeMap<String, String>,
    /// The existing test files the builder edited (an edit pauses the run for the owner).
    pub changed_tests: Vec<String>,
    /// Its Fixes whose finding needs the owner's decision before it can be fixed.
    pub needs_decision: Vec<&'static str>,
    /// Whether it holds a critical or high finding, so it is re-checked as soon as its review
    /// passes instead of waiting for **Re-check now** (A7).
    pub rechecked_at_once: bool,
    /// Why the planner joined its Fixes ("both edit src/logger.ts"), one line per reason.
    pub why_joined: Vec<String>,
}

/// Two Units of Work whose real diffs touch the same files although the plan predicted them apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    /// The Unit of Work that comes first in merge order.
    pub first: String,
    pub second: String,
    pub paths: Vec<String>,
}

/// How a delivered pull request ends when the owner clicks **Refresh pull requests** (step 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullRequestEnd {
    Merged,
    ClosedWithoutMerging,
}

/// One Unit of Work as it is delivered, after its conflicting partner (if any) was joined into it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivery {
    /// The Unit of Work's id: the first of a joined pair keeps its own.
    pub id: String,
    pub repository: &'static str,
    pub fixes: Vec<&'static str>,
    /// The Unit of Work joined into this one, if any ("Joined with U-4").
    pub joined_with: Option<String>,
    /// Every file the delivered commit changes, with its whole text.
    pub files: BTreeMap<String, String>,
    /// The pull request the code host double opens for it.
    pub pull_request: u32,
    pub url: String,
    /// How it ends on **Refresh pull requests**.
    pub ends: PullRequestEnd,
}

/// What the container runner's double reports for one repository's **Run baseline**.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Baseline {
    pub repository: &'static str,
    pub passed: u32,
    pub failed: u32,
}

impl Baseline {
    /// The Readiness row as section 2 of the flow writes it: "Test baseline: 142 passed, 2 failed
    /// (2 already failing)".
    pub fn row_text(&self) -> String {
        if self.failed == 0 {
            format!("Test baseline: {} passed, 0 failed", self.passed)
        } else {
            format!(
                "Test baseline: {} passed, {} failed ({} already failing)",
                self.passed, self.failed, self.failed
            )
        }
    }
}

/// Everything the stubs answer in one walk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Script {
    /// The planner's plan of the included Fixes.
    pub plan: UnitPlan,
    /// The Fixes the client does not want, in package order.
    pub excluded: Vec<&'static str>,
    /// One per planned Unit of Work, in merge order.
    pub units: Vec<UnitRun>,
    pub conflicts: Vec<Conflict>,
    /// One per delivered Unit of Work, in merge order.
    pub deliveries: Vec<Delivery>,
    pub baselines: Vec<Baseline>,
}

impl Script {
    /// The script of `acme-shop-planted`, with [`shop_planted::EXCLUDED`] left out.
    pub fn shop_planted() -> Self {
        build(shop_planted::PACKAGE, &[shop_planted::EXCLUDED])
            .unwrap_or_else(|e| panic!("the planted sample's script does not build: {e}"))
    }

    /// The Unit of Work with `id`.
    pub fn unit(&self, id: &str) -> &UnitRun {
        self.units
            .iter()
            .find(|f| f.id == id)
            .unwrap_or_else(|| panic!("the script has no Unit of Work {id}"))
    }

    /// The Unit of Work holding `fix`.
    pub fn unit_of(&self, fix: &str) -> &UnitRun {
        self.units
            .iter()
            .find(|f| f.fixes.contains(&fix))
            .unwrap_or_else(|| panic!("no Unit of Work holds {fix}"))
    }

    /// The delivered Units of Work that wait for **Re-check now**: those with no critical or high
    /// finding. The count is the button's "(n)".
    pub fn recheck_batch(&self) -> Vec<&Delivery> {
        self.deliveries
            .iter()
            .filter(|d| {
                !d.fixes
                    .iter()
                    .any(|f| shop_planted::fix(f).severity.rechecked_at_once())
            })
            .collect()
    }

    /// The included Fixes, in package order.
    pub fn included(&self) -> Vec<&'static str> {
        let mut fixes: Vec<&'static str> = self
            .units
            .iter()
            .flat_map(|f| f.fixes.iter().copied())
            .collect();
        fixes.sort_by_key(|id| shop_planted::PACKAGE.iter().position(|f| f.id == *id));
        fixes
    }
}

/// Build the script for `package` with `excluded` left out.
///
/// # Errors
/// A sentence naming the Fix or change that cannot be scripted.
pub fn build(package: &[Fix], excluded: &[&str]) -> Result<Script, String> {
    let mut seen = BTreeSet::new();
    for fix in package {
        if !seen.insert(fix.id) {
            return Err(format!("{} is in the package twice.", fix.id));
        }
    }
    for id in excluded {
        if !seen.contains(id) {
            return Err(format!("{id} is excluded but is not in the package."));
        }
    }
    let included: Vec<&Fix> = package
        .iter()
        .filter(|f| !excluded.contains(&f.id))
        .collect();
    let order = |id: &str| {
        package
            .iter()
            .position(|f| f.id == id)
            .expect("an included Fix is in the package")
    };

    let inputs: Vec<FixInput> = included
        .iter()
        .map(|f| FixInput {
            id: FixId::new(f.id),
            package_order: u32::try_from(order(f.id)).expect("a small package"),
            repository: f.repository.to_string(),
            files: f.finding_files.iter().map(|p| (*p).to_string()).collect(),
            upgrade: None,
        })
        .collect();
    let plan = plan_units(&inputs, &SharedFiles::new())
        .map_err(|e| format!("the planner refused the package: {e:?}"))?;

    let fix_of = |id: &FixId| -> &Fix {
        included
            .iter()
            .find(|f| f.id == id.as_str())
            .expect("the plan holds only included Fixes")
    };

    let mut units = Vec::new();
    for unit in &plan.units {
        let fixes: Vec<&Fix> = unit.fixes.iter().map(fix_of).collect();
        let repository = fixes.first().map_or("", |f| f.repository);
        let files = compose(repository, &fixes)?;
        let changed_tests = files
            .keys()
            .filter(|p| shop_planted::is_test_file(p) && exists_at_seal(repository, p))
            .cloned()
            .collect();
        units.push(UnitRun {
            id: unit.id.as_str().to_string(),
            repository,
            fixes: fixes.iter().map(|f| f.id).collect(),
            files,
            changed_tests,
            needs_decision: fixes
                .iter()
                .map(|f| f.id)
                .filter(|id| *id == shop_planted::NEEDS_DECISION)
                .collect(),
            rechecked_at_once: fixes.iter().any(|f| f.severity.rechecked_at_once()),
            why_joined: unit.why_joined.iter().map(|r| r.text()).collect(),
        });
    }

    let conflicts = conflicts_of(&units);
    let deliveries = deliver(&units, &conflicts, package)?;
    let baselines = shop_planted::BASELINES
        .iter()
        .map(|(repository, passed, failed)| Baseline {
            repository,
            passed: *passed,
            failed: *failed,
        })
        .collect();

    Ok(Script {
        plan,
        excluded: package
            .iter()
            .map(|f| f.id)
            .filter(|id| excluded.contains(id))
            .collect(),
        units,
        conflicts,
        deliveries,
        baselines,
    })
}

/// Whether `path` is a file of `repository` at the sealed commit.
fn exists_at_seal(repository: &str, path: &str) -> bool {
    shop_planted::files_of(repository)
        .iter()
        .any(|f| f.path == path)
}

/// The files the builders of `fixes` write, in package order, each with its whole new text.
fn compose(repository: &str, fixes: &[&Fix]) -> Result<BTreeMap<String, String>, String> {
    let mut files: BTreeMap<String, String> = BTreeMap::new();
    for fix in fixes {
        if fix.repository != repository {
            return Err(format!(
                "{} is in {} but its Unit of Work is in {repository}.",
                fix.id, fix.repository
            ));
        }
        for change in fix.changes {
            let text = match files.get(change.path) {
                Some(text) => text.clone(),
                None => shop_planted::files_of(repository)
                    .iter()
                    .find(|f| f.path == change.path)
                    .map(|f| f.text.to_string())
                    .ok_or_else(|| {
                        format!(
                            "{} changes {}, which {repository} does not have.",
                            fix.id, change.path
                        )
                    })?,
            };
            let found = text.matches(change.find).count();
            if found != 1 {
                return Err(format!(
                    "{} changes {}: the text to replace is there {found} times, not once: {:?}",
                    fix.id, change.path, change.find
                ));
            }
            files.insert(
                change.path.to_string(),
                text.replacen(change.find, change.replace, 1),
            );
        }
    }
    Ok(files)
}

/// Each pair of Units of Work of one repository whose builders wrote a file in common.
fn conflicts_of(units: &[UnitRun]) -> Vec<Conflict> {
    let mut out = Vec::new();
    for (i, first) in units.iter().enumerate() {
        for second in &units[i + 1..] {
            if first.repository != second.repository {
                continue;
            }
            let paths: Vec<String> = first
                .files
                .keys()
                .filter(|p| second.files.contains_key(*p))
                .cloned()
                .collect();
            if !paths.is_empty() {
                out.push(Conflict {
                    first: first.id.clone(),
                    second: second.id.clone(),
                    paths,
                });
            }
        }
    }
    out
}

/// The delivered Units of Work: each conflicting pair joined into its first Unit of Work (its Fixes
/// composed again, in package order, on the sealed commit), with the pull request the code host
/// double opens for each, numbered from 101 in merge order. The pull request of the Unit of Work
/// holding the Fix that needed a decision is closed without merging; the rest are merged.
fn deliver(
    units: &[UnitRun],
    conflicts: &[Conflict],
    package: &[Fix],
) -> Result<Vec<Delivery>, String> {
    let joined_into: BTreeMap<&str, &str> = conflicts
        .iter()
        .map(|c| (c.second.as_str(), c.first.as_str()))
        .collect();
    let mut out: Vec<Delivery> = Vec::new();
    for unit in units {
        if joined_into.contains_key(unit.id.as_str()) {
            continue;
        }
        let partners: Vec<&UnitRun> = units
            .iter()
            .filter(|f| joined_into.get(f.id.as_str()) == Some(&unit.id.as_str()))
            .collect();
        let mut fixes: Vec<&'static str> = unit.fixes.clone();
        for partner in &partners {
            fixes.extend(partner.fixes.iter().copied());
        }
        fixes.sort_by_key(|id| package.iter().position(|f| f.id == *id));
        let composed: Vec<&Fix> = fixes
            .iter()
            .map(|id| {
                package
                    .iter()
                    .find(|f| f.id == *id)
                    .expect("a Unit of Work's Fix is in the package")
            })
            .collect();
        let files = compose(unit.repository, &composed)?;
        let number = 101 + u32::try_from(out.len()).expect("a small delivery");
        out.push(Delivery {
            id: unit.id.clone(),
            repository: unit.repository,
            joined_with: partners.first().map(|p| p.id.clone()),
            files,
            pull_request: number,
            url: format!("https://github.com/{}/pull/{number}", unit.repository),
            ends: if fixes.contains(&shop_planted::NEEDS_DECISION) {
                PullRequestEnd::ClosedWithoutMerging
            } else {
                PullRequestEnd::Merged
            },
            fixes,
        });
    }
    Ok(out)
}
