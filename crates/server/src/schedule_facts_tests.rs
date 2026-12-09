//! Tests for the schedule facts (#491). Made-up data only; no test runs the real key reader or
//! reads the real keychain.

use camerata_api_types::limits::LimitKey;
use serde_json::json;

use super::*;
use crate::inspections::{InspectionKind, PackageRecord};
use crate::onboard::ScanReport;

/// The smallest report the store accepts, built from JSON so the test does not pin every field.
fn report() -> ScanReport {
    serde_json::from_value(json!({
        "repos": ["acme/shop"],
        "files_scanned": 1,
        "findings": [],
        "proposed_rules": [],
        "gated": false,
        "message": null,
    }))
    .unwrap()
}

fn entry() -> InspectionEntry {
    InspectionEntry::from_report("acme-shop", report(), InspectionKind::Full)
}

fn package() -> PackageRecord {
    PackageRecord {
        generated_at: "2026-11-30T10:00:00Z".to_string(),
        zip_sha256: "0".repeat(64),
        manifest_json: json!({}),
    }
}

fn project() -> Project {
    crate::project::ProjectStore::new()
        .create("Acme shop", vec!["acme/shop".to_string()])
        .unwrap()
}

fn with_spend_limit(mut project: Project, raw: serde_json::Value) -> Project {
    project.limits.run.insert(
        LimitKey::ScheduledInspectionSpendDollars.id().to_string(),
        raw,
    );
    project
}

// ── Released inspection ─────────────────────────────────────────────────────────────────────

#[test]
fn no_inspection_is_not_released() {
    assert!(!has_released_inspection(&[]));
}

#[test]
fn an_inspection_whose_package_was_never_exported_is_not_released() {
    assert!(!has_released_inspection(&[entry(), entry()]));
}

#[test]
fn an_exported_package_on_any_entry_is_a_released_inspection() {
    let mut released = entry();
    released.package = Some(package());
    assert!(has_released_inspection(&[released.clone()]));
    // A newer, unreleased inspection does not take the release away.
    assert!(has_released_inspection(&[released, entry()]));
}

#[test]
fn a_package_kept_only_among_the_earlier_packages_still_counts() {
    let mut e = entry();
    e.earlier_packages.push(package());
    assert!(has_released_inspection(&[e]));
}

// ── Spend limit ─────────────────────────────────────────────────────────────────────────────

#[test]
fn a_project_with_nothing_saved_has_no_spend_limit() {
    let limit = spend_limit(&project());
    assert_eq!(limit, SpendLimit::NotSet);
    assert!(!limit.is_set());
}

#[test]
fn a_saved_spend_limit_is_read_back() {
    let limit = spend_limit(&with_spend_limit(project(), json!(120)));
    assert_eq!(limit, SpendLimit::Set(120));
    assert!(limit.is_set());
}

#[test]
fn a_blank_spend_limit_is_not_set() {
    assert_eq!(
        spend_limit(&with_spend_limit(project(), serde_json::Value::Null)),
        SpendLimit::NotSet
    );
}

#[test]
fn unreadable_saved_limits_count_as_not_set_and_keep_the_reason() {
    let limit = spend_limit(&with_spend_limit(project(), json!("lots")));
    let SpendLimit::Unreadable(why) = &limit else {
        panic!("{limit:?}");
    };
    assert_eq!(why.setting, "Scheduled inspection spend limit");
    assert!(!limit.is_set());
}

#[test]
fn save_facts_carry_each_fact_as_read() {
    let mut released = entry();
    released.package = Some(package());
    let ready = with_spend_limit(project(), json!(50));
    assert_eq!(
        save_facts(&ready, &[released.clone()], KeyCheck::Pass),
        SaveFacts {
            has_released_inspection: true,
            spend_limit_set: true,
            key_check: KeyCheck::Pass,
        }
    );
    assert_eq!(
        save_facts(&project(), &[entry()], KeyCheck::PromptNeeded),
        SaveFacts {
            has_released_inspection: false,
            spend_limit_set: false,
            key_check: KeyCheck::PromptNeeded,
        }
    );
    let broken = with_spend_limit(project(), json!(-3));
    assert!(!save_facts(&broken, &[released], KeyCheck::Pass).spend_limit_set);
}

// ── Key check ───────────────────────────────────────────────────────────────────────────────

#[test]
fn each_reader_outcome_maps_to_one_check() {
    assert_eq!(
        key_check_from_reader(ReaderOutcome::Key("made-up-value".to_string())),
        KeyCheck::Pass
    );
    assert_eq!(
        key_check_from_reader(ReaderOutcome::NotFound),
        KeyCheck::NoKeyStored
    );
    assert_eq!(
        key_check_from_reader(ReaderOutcome::Missing),
        KeyCheck::ReaderNotInstalled
    );
    assert_eq!(
        key_check_from_reader(ReaderOutcome::Failed("timed out")),
        KeyCheck::PromptNeeded
    );
    assert_eq!(
        key_check_from_reader(ReaderOutcome::Failed("exited with an error")),
        KeyCheck::PromptNeeded
    );
}

#[test]
fn the_check_never_carries_the_key() {
    // The result type has no room for it; its debug text names only the outcome.
    let check = key_check_from_reader(ReaderOutcome::Key("made-up-value".to_string()));
    assert_eq!(format!("{check:?}"), "Pass");
}

#[test]
fn only_macos_with_the_real_keychain_asks_the_reader() {
    assert_eq!(key_source(true, false), KeySource::Reader);
    assert_eq!(key_source(true, true), KeySource::Store);
    assert_eq!(key_source(false, false), KeySource::Store);
    assert_eq!(key_source(false, true), KeySource::Store);
}

/// Found by mutation testing: the seam's value decides whether the key reader runs at all.
#[test]
fn the_no_keychain_seam_is_on_only_for_the_value_one() {
    assert!(no_keychain_seam(Some("1")));
    assert!(no_keychain_seam(Some(" 1\n")));
    for off in [None, Some(""), Some("0"), Some("true"), Some("11")] {
        assert!(!no_keychain_seam(off), "{off:?}");
    }
}
