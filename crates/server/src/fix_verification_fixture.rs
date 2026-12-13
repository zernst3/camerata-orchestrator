//! The made-up `acme-shop` Fix engagement hand-over shared by the verification start (#792) and
//! the fix record agreement (#793) tests. Made-up data only.
//!
//! Two repositories. `acme-shop/web` has its merged commit and three Families: F-1 (Fix 1) and
//! F-2 (Fix 3 and Fix 4) merged, F-3 (Fix 5) delivered but not merged. `acme-shop/api` has no
//! merged commit and one Family, F-4 (Fix 6), approved and never delivered. Fix 7 was not
//! requested. Eight findings, one per outcome the fix record prints.

use crate::fix_verification_start::{
    BaseInspection, EngagementStatus, FamilyDelivery, HandOver, HandOverFamily, HandOverFix,
    HandOverRepository, HeldBy, PinnedLibrary, SharedFinding,
};
use crate::fix_work_counts::{
    DecidedBy, FindingKey, FindingOutcome, FindingWork, FixId, NotAttemptedReason, WorkState,
};

pub(crate) const BASE_ID: &str = "insp-acme-shop-0412";
pub(crate) const BASE_DATE: &str = "2026-10-02";
pub(crate) const RULES_FP: &str = "rules-fp-7f3a";
pub(crate) const WEB: &str = "acme-shop/web";
pub(crate) const API: &str = "acme-shop/api";
pub(crate) const WEB_MERGED: &str = "1111111aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
pub(crate) const F1_COMMIT: &str = "a1a1a1a1b2b2b2b2c3c3c3c3d4d4d4d4e5e5e5e5";
pub(crate) const F2_COMMIT: &str = "b2b2b2b2c3c3c3c3d4d4d4d4e5e5e5e5f6f6f6f6";
pub(crate) const F3_COMMIT: &str = "c3c3c3c3d4d4d4d4e5e5e5e5f6f6f6f6a7a7a7a7";
pub(crate) const CLOSED_ON: &str = "2026-11-30";
pub(crate) const CLOSED_AT: &str = "2026-11-30T16:20:00Z";

pub(crate) fn fix(id: &str, label: &str) -> HandOverFix {
    HandOverFix {
        id: FixId::new(id),
        label: label.to_string(),
    }
}

/// A finding held by every Fix in `held_by`, each at its state.
pub(crate) fn shared(name: &str, held_by: &[(&str, WorkState)]) -> SharedFinding {
    SharedFinding {
        row_id: row(name),
        held_by: held_by
            .iter()
            .map(|(id, state)| HeldBy {
                fix: FixId::new(*id),
                state: *state,
            })
            .collect(),
    }
}

pub(crate) fn family(
    id: &str,
    fixes: Vec<HandOverFix>,
    delivery: FamilyDelivery,
) -> HandOverFamily {
    HandOverFamily {
        id: id.to_string(),
        fixes,
        delivery,
    }
}

pub(crate) fn merged(commit: &str) -> FamilyDelivery {
    FamilyDelivery::Merged {
        commit: commit.to_string(),
    }
}

pub(crate) fn delivered(commit: &str) -> FamilyDelivery {
    FamilyDelivery::Delivered {
        commit: commit.to_string(),
    }
}

/// The finding of the made-up site `name`, with its printed Row id.
pub(crate) fn finding(name: &str, severity: &'static str, outcome: FindingOutcome) -> FindingWork {
    let key = FindingKey::new(format!("acme-shop/web\nsrc/{name}.ts\nSYN-{name}\n0"));
    FindingWork {
        row_id: key.printed_id(),
        finding: key,
        severity,
        outcome,
    }
}

pub(crate) fn in_fix(fix: &str, state: WorkState, fixed: bool) -> FindingOutcome {
    FindingOutcome::InFix {
        fix: FixId::new(fix),
        state,
        fixed,
    }
}

/// The Row id the package prints for the made-up site `name`.
pub(crate) fn row(name: &str) -> String {
    FindingKey::new(format!("acme-shop/web\nsrc/{name}.ts\nSYN-{name}\n0")).printed_id()
}

/// The eight findings: (name, severity, outcome).
pub(crate) fn findings() -> Vec<FindingWork> {
    vec![
        finding("cart", "critical", in_fix("fx01", WorkState::Merged, true)),
        finding("login", "high", in_fix("fx03", WorkState::Merged, true)),
        finding("token", "high", in_fix("fx04", WorkState::Merged, false)),
        finding("upload", "high", in_fix("fx05", WorkState::Delivered, true)),
        finding(
            "search",
            "critical",
            in_fix("fx06", WorkState::Verified, true),
        ),
        finding(
            "theme",
            "medium",
            in_fix("fx07", WorkState::NotRequested, false),
        ),
        finding(
            "cookie",
            "high",
            FindingOutcome::Accepted {
                decided_by: DecidedBy::AtFixTime {
                    client_person: Some("Dana Example".to_string()),
                },
            },
        ),
        finding(
            "readme",
            "low",
            FindingOutcome::NotAttempted {
                reason: NotAttemptedReason::InformationOnly,
            },
        ),
    ]
}

/// The whole hand-over.
pub(crate) fn hand_over() -> HandOver {
    HandOver {
        base: BaseInspection {
            id: BASE_ID.to_string(),
            date: BASE_DATE.to_string(),
            rules_fingerprint: RULES_FP.to_string(),
        },
        repositories: vec![
            HandOverRepository {
                repository: WEB.to_string(),
                merged_commit: Some(WEB_MERGED.to_string()),
                families: vec![
                    family("F-1", vec![fix("fx01", "Fix 1")], merged(F1_COMMIT)),
                    family(
                        "F-2",
                        vec![fix("fx03", "Fix 3"), fix("fx04", "Fix 4")],
                        merged(F2_COMMIT),
                    ),
                    family("F-3", vec![fix("fx05", "Fix 5")], delivered(F3_COMMIT)),
                ],
            },
            HandOverRepository {
                repository: API.to_string(),
                merged_commit: None,
                families: vec![family(
                    "F-4",
                    vec![fix("fx06", "Fix 6")],
                    FamilyDelivery::NotDelivered,
                )],
            },
        ],
        not_requested: vec![fix("fx07", "Fix 7")],
        findings: findings(),
        shared: vec![],
    }
}

pub(crate) fn closed() -> EngagementStatus {
    EngagementStatus::Closed {
        closed_on: CLOSED_ON.to_string(),
        closed_at: CLOSED_AT.to_string(),
    }
}

pub(crate) fn loaded() -> PinnedLibrary {
    PinnedLibrary::Loaded {
        fingerprint: RULES_FP.to_string(),
    }
}
