//! Start the verification from a closed Fix engagement (#792, part): the hand-over reader.
//!
//! Closing a Fix engagement (#414) writes a hand-over: the base inspection, the commit per
//! repository that holds the merged fixes, every Unit of Work with how far it got (merged,
//! delivered but not merged, not delivered) and the fix outcome of every finding of the sealed
//! package ([`FindingWork`], from [`crate::fix_work_counts`]). The verification inspection (#394)
//! starts from it. [`read_hand_over`] is the one function that reads it: it checks the hand-over is
//! whole, pins the original inspection's rule library, applies "merged work only" (Part B default
//! of 2026-11-27) and returns the [`VerificationStart`] the start dialog shows and the start
//! request sends.
//!
//! The function is pure. It reads no file, stores nothing and calls no model: the caller loads
//! the engagement, its hand-over and the pinned rule library and passes what it found.
//!
//! # What it refuses
//!
//! Every refusal is a [`StartRefusal`] with one plain sentence ([`StartRefusal::sentence`]),
//! and the first that applies wins, in this order:
//!
//! 1. The engagement is not closed (open, or reopened since it closed).
//! 2. The engagement is closed but no hand-over was written.
//! 3. The hand-over names no base inspection, or no rule library for it.
//! 4. The original inspection's rule library could not be loaded, or the library that loaded
//!    is not the one the original inspection ran (its fingerprint differs).
//! 5. The hand-over does not hold together: a repository or a Unit of Work listed twice, a Fix
//!    in two Units of Work (or in a Unit of Work and among the Fixes not requested), a merged or
//!    delivered Unit of Work without its commit, a repository with a merged Unit of Work but no
//!    merged commit, a finding listed twice, or a finding held by a Fix the hand-over does not
//!    name.
//! 6. No Unit of Work is merged in any repository: there is no merged work to verify.
//!
//! # Merged work only
//!
//! The verification inspects each repository at its merged commit, and only the Units of Work
//! merged into it count as delivered work. Every other Unit of Work (delivered but not merged, or
//! not delivered) is listed in [`VerificationStart::not_merged`], counted and named in the dialog
//! ("The verification covers merged work only. 2 Units of Work are not merged.", then "Not merged:
//! U-3 in acme-shop/web (delivered, not merged) and U-4 in acme-shop/api (not delivered).") and
//! carried into the package as not merged. A repository with no merged Unit of Work is listed with
//! no commit and is not inspected; its Units of Work are still named on the not merged line.
//!
//! # Reopening blocks export
//!
//! [`export_refusal`] is the check the verification export runs: a verification that is not
//! released yet is refused when its engagement was reopened, or was closed again after the
//! verification read its hand-over (the hand-over it read is no longer the record). A released
//! verification is not affected.
//!
//! # Not built here
//!
//! The engagement record and its close (#414), the start route and the re-inspection it starts
//! (#420), the estimate (#451) and the Console dialog are other stories. Until they land nothing
//! calls this reader, and the app offers no **Start verification inspection** button.

use std::collections::BTreeSet;

use serde::Serialize;

use crate::fix_work_counts::{FindingOutcome, FindingWork, FixId, WorkState};
use crate::report_export::counts_prose::join_and;

/// The kind of inspection a verification start makes: always a Fix verification, which turns
/// on the Verification view (#447) and the verification pages (#445).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InspectionKind {
    FixVerification,
}

/// Where the Fix engagement stands now. A date is `YYYY-MM-DD` as the banner prints it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngagementStatus {
    Open,
    /// Closed on `closed_on`; `closed_at` is the close's own time stamp, which tells two closes
    /// of one engagement apart.
    Closed {
        closed_on: String,
        closed_at: String,
    },
    /// Reopened after a close (#414 writes a dated record).
    Reopened {
        reopened_on: String,
    },
}

/// The inspection the Fix engagement started from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseInspection {
    pub id: String,
    /// The date the original inspection ran, `YYYY-MM-DD`.
    pub date: String,
    /// The fingerprint of the rule library the original inspection ran.
    pub rules_fingerprint: String,
}

/// How far a Unit of Work got.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnitDelivery {
    NotDelivered,
    /// Delivered as a pull request at `commit`; the client has not merged it.
    Delivered {
        commit: String,
    },
    /// The client merged the pull request; `commit` is the Unit of Work's delivered commit.
    Merged {
        commit: String,
    },
}

/// One Fix of a Unit of Work: its id and the name the package prints for it ("Fix 3").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandOverFix {
    pub id: FixId,
    pub label: String,
}

/// One Unit of Work as the close wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandOverUnit {
    /// The Unit of Work's id (`U-2`).
    pub id: String,
    pub fixes: Vec<HandOverFix>,
    pub delivery: UnitDelivery,
}

/// One repository as the close wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandOverRepository {
    pub repository: String,
    /// The commit of the client's branch that holds the merged Units of Work; `None` when nothing
    /// was merged into this repository.
    pub merged_commit: Option<String>,
    pub units: Vec<HandOverUnit>,
}

/// What closing a Fix engagement hands over to the verification (#414 writes it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandOver {
    pub base: BaseInspection,
    pub repositories: Vec<HandOverRepository>,
    /// The Fixes the client did not request (#672): in no Unit of Work, named for the fix record.
    pub not_requested: Vec<HandOverFix>,
    /// The fix outcome of every finding of the sealed package.
    pub findings: Vec<FindingWork>,
    /// The findings more than one Fix holds, each with every Fix that holds it (a finding is
    /// counted under the least advanced of them, #412). A finding held by one Fix is not
    /// listed.
    pub shared: Vec<SharedFinding>,
}

/// A finding more than one Fix holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedFinding {
    /// The finding's Row id ([`FindingWork::row_id`]).
    pub row_id: String,
    /// Every Fix that holds it, with its state when the engagement closed.
    pub held_by: Vec<HeldBy>,
}

/// One Fix that holds a shared finding, and how far it got.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldBy {
    pub fix: FixId,
    pub state: WorkState,
}

/// The outcome of loading the original inspection's rule library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinnedLibrary {
    Loaded { fingerprint: String },
    NotLoaded { reason: String },
}

/// What the reader is given.
#[derive(Debug, Clone, Copy)]
pub struct StartInput<'a> {
    pub engagement: &'a EngagementStatus,
    pub hand_over: Option<&'a HandOver>,
    pub library: &'a PinnedLibrary,
}

/// One repository the verification inspects.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RepositoryToInspect {
    pub repository: String,
    /// The commit to inspect; `None` when no Unit of Work was merged here (not inspected).
    pub commit: Option<String>,
    /// The Units of Work merged into it, in the hand-over's order.
    pub merged_units: Vec<String>,
}

/// One Unit of Work the verification does not cover.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NotMergedUnit {
    pub repository: String,
    pub unit: String,
    /// Delivered as a pull request the client has not merged (`false`: never delivered).
    pub delivered: bool,
}

/// The verification to start, read from the hand-over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VerificationStart {
    pub kind: InspectionKind,
    pub base_inspection: String,
    pub base_inspection_date: String,
    /// The pinned rule library: the original inspection's.
    pub rules_fingerprint: String,
    /// The engagement close this start read (`EngagementStatus::Closed::closed_at`).
    pub hand_over_closed_at: String,
    pub repositories: Vec<RepositoryToInspect>,
    pub not_merged: Vec<NotMergedUnit>,
    /// The fix outcome per finding, carried into the package.
    pub findings: Vec<FindingWork>,
}

/// The start dialog's text, in order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StartDialog {
    pub title: &'static str,
    pub lines: Vec<String>,
    /// The start button's label.
    pub start_label: &'static str,
}

/// The dialog's title.
pub const DIALOG_TITLE: &str = "Start verification inspection";
/// The line that says the rules are pinned.
pub const SAME_RULE_LIBRARY: &str = "Same rule library as the original inspection.";
/// The start button when some Units of Work are not merged.
pub const START_MERGED_ONLY: &str = "Start with merged work only";
/// The start button when every Unit of Work is merged.
pub const START_VERIFICATION: &str = "Start verification";
/// The button that refreshes the pull request states before starting.
pub const REFRESH_PULL_REQUESTS: &str = "Refresh pull requests";

impl VerificationStart {
    /// "The verification covers merged work only. N Units of Work are not merged.", or `None` when
    /// every Unit of Work is merged.
    #[must_use]
    pub fn not_merged_line(&self) -> Option<String> {
        match self.not_merged.len() {
            0 => None,
            1 => Some("The verification covers merged work only. 1 Unit of Work is not merged.".into()),
            n => Some(format!(
                "The verification covers merged work only. {n} Units of Work are not merged."
            )),
        }
    }

    /// "Not merged: U-3 in acme-shop/web (delivered, not merged) and U-4 in acme-shop/api (not
    /// delivered).": each Unit of Work that is not merged, with its repository and how far it got,
    /// or `None` when every Unit of Work is merged.
    #[must_use]
    pub fn not_merged_names_line(&self) -> Option<String> {
        if self.not_merged.is_empty() {
            return None;
        }
        let names: Vec<String> = self
            .not_merged
            .iter()
            .map(|f| {
                let how_far = if f.delivered {
                    "delivered, not merged"
                } else {
                    "not delivered"
                };
                format!("{} in {} ({how_far})", f.unit, f.repository)
            })
            .collect();
        Some(format!("Not merged: {}.", join_and(&names)))
    }

    /// The dialog: the original inspection, the pinned rules, one line per repository, the not
    /// merged line and the line naming each Unit of Work that is not merged.
    #[must_use]
    pub fn dialog(&self) -> StartDialog {
        let mut lines = vec![
            format!(
                "Original inspection: {} of {}.",
                self.base_inspection, self.base_inspection_date
            ),
            SAME_RULE_LIBRARY.to_string(),
        ];
        for repo in &self.repositories {
            lines.push(match &repo.commit {
                Some(commit) => format!(
                    "{}: inspect commit {}, merged {}.",
                    repo.repository,
                    short_commit(commit),
                    join_and(&repo.merged_units)
                ),
                None => format!("{}: nothing merged, not inspected.", repo.repository),
            });
        }
        lines.extend(self.not_merged_line());
        lines.extend(self.not_merged_names_line());
        StartDialog {
            title: DIALOG_TITLE,
            lines,
            start_label: if self.not_merged.is_empty() {
                START_VERIFICATION
            } else {
                START_MERGED_ONLY
            },
        }
    }
}

/// A commit as the dialog and the fix record print it: its first seven characters.
pub(crate) fn short_commit(commit: &str) -> String {
    commit.trim().chars().take(7).collect()
}

/// Why the verification cannot start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "refusal", rename_all = "snake_case")]
pub enum StartRefusal {
    NotClosed,
    NoHandOver,
    NoBaseInspection,
    NoRuleLibraryPinned,
    RuleLibraryNotLoaded {
        reason: String,
    },
    RuleLibraryDiffers,
    RepositoryTwice {
        repository: String,
    },
    UnitTwice {
        unit: String,
    },
    /// `fix` is the Fix's printed name.
    FixTwice {
        fix: String,
    },
    NoCommit {
        unit: String,
    },
    NoMergedCommit {
        repository: String,
    },
    FindingTwice {
        row_id: String,
    },
    /// `fix` is the Fix id the finding names (the hand-over gives it no printed name).
    FixInNoUnit {
        fix: String,
    },
    NothingMerged,
}

impl StartRefusal {
    /// The one sentence the dialog shows.
    #[must_use]
    pub fn sentence(&self) -> String {
        match self {
            Self::NotClosed => {
                "Not started: the Fix engagement is not closed. Close it first.".to_string()
            }
            Self::NoHandOver => "Not started: the closed engagement has no hand-over. Reopen it \
                                 and close it again."
                .to_string(),
            Self::NoBaseInspection => {
                "Not started: the hand-over names no original inspection.".to_string()
            }
            Self::NoRuleLibraryPinned => "Not started: the hand-over names no rule library for \
                                          the original inspection."
                .to_string(),
            Self::RuleLibraryNotLoaded { reason } => format!(
                "Not started: the original inspection's rule library could not be loaded \
                 ({reason})."
            ),
            Self::RuleLibraryDiffers => "Not started: the rule library that loaded is not the \
                                         original inspection's."
                .to_string(),
            Self::RepositoryTwice { repository } => {
                format!("Not started: the hand-over lists repository {repository} twice.")
            }
            Self::UnitTwice { unit } => {
                format!("Not started: the hand-over lists Unit of Work {unit} twice.")
            }
            Self::FixTwice { fix } => format!("Not started: the hand-over lists {fix} twice."),
            Self::NoCommit { unit } => format!("Not started: Unit of Work {unit} has no commit."),
            Self::NoMergedCommit { repository } => {
                format!("Not started: {repository} has merged Units of Work but no merged commit.")
            }
            Self::FindingTwice { row_id } => {
                format!("Not started: the hand-over lists finding {row_id} twice.")
            }
            Self::FixInNoUnit { fix } => format!(
                "Not started: a finding is held by Fix {fix}, which the hand-over does not name."
            ),
            Self::NothingMerged => "Not started: no Unit of Work is merged yet. Refresh pull requests \
                                    once the client merges."
                .to_string(),
        }
    }
}

fn blank(text: &str) -> bool {
    text.trim().is_empty()
}

/// Read the hand-over and decide what the verification inspects (see the module docs).
pub fn read_hand_over(input: StartInput<'_>) -> Result<VerificationStart, StartRefusal> {
    // 1. A closed engagement, and 2. its hand-over.
    let EngagementStatus::Closed { closed_at, .. } = input.engagement else {
        return Err(StartRefusal::NotClosed);
    };
    let hand_over = input.hand_over.ok_or(StartRefusal::NoHandOver)?;

    // 3. The base inspection and its rule library, then 4. that library loaded.
    if blank(&hand_over.base.id) {
        return Err(StartRefusal::NoBaseInspection);
    }
    if blank(&hand_over.base.rules_fingerprint) {
        return Err(StartRefusal::NoRuleLibraryPinned);
    }
    match input.library {
        PinnedLibrary::NotLoaded { reason } => {
            return Err(StartRefusal::RuleLibraryNotLoaded {
                reason: reason.clone(),
            })
        }
        PinnedLibrary::Loaded { fingerprint }
            if fingerprint.trim() != hand_over.base.rules_fingerprint.trim() =>
        {
            return Err(StartRefusal::RuleLibraryDiffers)
        }
        PinnedLibrary::Loaded { .. } => {}
    }

    // 5. The hand-over holds together.
    let (repositories, not_merged) = read_repositories(hand_over)?;
    check_findings(hand_over)?;

    // 6. Some merged work.
    if repositories.iter().all(|r| r.merged_units.is_empty()) {
        return Err(StartRefusal::NothingMerged);
    }

    Ok(VerificationStart {
        kind: InspectionKind::FixVerification,
        base_inspection: hand_over.base.id.clone(),
        base_inspection_date: hand_over.base.date.clone(),
        rules_fingerprint: hand_over.base.rules_fingerprint.clone(),
        hand_over_closed_at: closed_at.clone(),
        repositories,
        not_merged,
        findings: hand_over.findings.clone(),
    })
}

/// The repositories to inspect and the Units of Work not merged, after checking each repository,
/// Unit of Work and Fix is listed once and every delivery has its commit.
fn read_repositories(
    hand_over: &HandOver,
) -> Result<(Vec<RepositoryToInspect>, Vec<NotMergedUnit>), StartRefusal> {
    let mut seen_repositories = BTreeSet::new();
    let mut seen_units = BTreeSet::new();
    let mut seen_fixes = BTreeSet::new();
    let mut repositories = Vec::with_capacity(hand_over.repositories.len());
    let mut not_merged = Vec::new();

    for repo in &hand_over.repositories {
        if !seen_repositories.insert(repo.repository.as_str()) {
            return Err(StartRefusal::RepositoryTwice {
                repository: repo.repository.clone(),
            });
        }
        let mut merged_units = Vec::new();
        for unit in &repo.units {
            if !seen_units.insert(unit.id.as_str()) {
                return Err(StartRefusal::UnitTwice {
                    unit: unit.id.clone(),
                });
            }
            for fix in &unit.fixes {
                if !seen_fixes.insert(&fix.id) {
                    return Err(StartRefusal::FixTwice {
                        fix: fix.label.clone(),
                    });
                }
            }
            match &unit.delivery {
                UnitDelivery::Merged { commit } | UnitDelivery::Delivered { commit }
                    if blank(commit) =>
                {
                    return Err(StartRefusal::NoCommit {
                        unit: unit.id.clone(),
                    })
                }
                UnitDelivery::Merged { .. } => merged_units.push(unit.id.clone()),
                UnitDelivery::Delivered { .. } => not_merged.push(NotMergedUnit {
                    repository: repo.repository.clone(),
                    unit: unit.id.clone(),
                    delivered: true,
                }),
                UnitDelivery::NotDelivered => not_merged.push(NotMergedUnit {
                    repository: repo.repository.clone(),
                    unit: unit.id.clone(),
                    delivered: false,
                }),
            }
        }
        let merged_commit = repo.merged_commit.as_deref().filter(|c| !blank(c));
        if !merged_units.is_empty() && merged_commit.is_none() {
            return Err(StartRefusal::NoMergedCommit {
                repository: repo.repository.clone(),
            });
        }
        repositories.push(RepositoryToInspect {
            repository: repo.repository.clone(),
            // A repository with nothing merged is not inspected, whatever commit it names.
            commit: if merged_units.is_empty() {
                None
            } else {
                merged_commit.map(str::to_string)
            },
            merged_units,
        });
    }
    for fix in &hand_over.not_requested {
        if !seen_fixes.insert(&fix.id) {
            return Err(StartRefusal::FixTwice {
                fix: fix.label.clone(),
            });
        }
    }
    Ok((repositories, not_merged))
}

/// Every finding listed once, and every Fix a finding names is in the hand-over.
fn check_findings(hand_over: &HandOver) -> Result<(), StartRefusal> {
    let named: BTreeSet<&FixId> = hand_over
        .repositories
        .iter()
        .flat_map(|r| &r.units)
        .flat_map(|f| &f.fixes)
        .chain(&hand_over.not_requested)
        .map(|f| &f.id)
        .collect();
    let mut seen = BTreeSet::new();
    for work in &hand_over.findings {
        if !seen.insert(work.row_id.as_str()) {
            return Err(StartRefusal::FindingTwice {
                row_id: work.row_id.clone(),
            });
        }
        if let FindingOutcome::InFix { fix, .. } = &work.outcome {
            if !named.contains(fix) {
                return Err(StartRefusal::FixInNoUnit {
                    fix: fix.as_str().to_string(),
                });
            }
        }
    }
    Ok(())
}

/// The verification export's engagement check: `None` when export may go on. A released
/// verification is never blocked; an unreleased one needs the engagement still closed by the
/// close whose hand-over it read.
#[must_use]
pub fn export_refusal(
    engagement: &EngagementStatus,
    verification: &VerificationStart,
    released: bool,
) -> Option<String> {
    if released {
        return None;
    }
    match engagement {
        EngagementStatus::Closed {
            closed_at,
            closed_on,
        } if closed_at != &verification.hand_over_closed_at => Some(format!(
            "Not exported: the Fix engagement was closed again on {closed_on}, after this \
             verification started. Start a new verification."
        )),
        EngagementStatus::Closed { .. } => None,
        EngagementStatus::Reopened { reopened_on } => Some(format!(
            "Not exported: the Fix engagement was reopened on {reopened_on}. Close it again, \
             then start a new verification."
        )),
        EngagementStatus::Open => Some(
            "Not exported: the Fix engagement is open. Close it, then start a new verification."
                .to_string(),
        ),
    }
}

#[cfg(test)]
#[path = "fix_verification_start_tests.rs"]
mod tests;
