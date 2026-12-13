//! The live facts a schedule save or resume is judged on (#491): whether the project has a
//! released inspection, whether its scheduled inspection spend limit is set, and whether the
//! API key can be read with nobody at the keyboard. The judging itself is pure and lives in
//! `camerata_app_core::inspection_schedule`; this module only gathers.
//!
//! # Released inspection
//!
//! An inspection is released when its client package was exported: its entry in the
//! inspections store carries a package record, now or among its earlier packages (the #420
//! definition, the same one the client acknowledgement route uses).
//!
//! # Spend limit
//!
//! The "Scheduled inspection spend limit" row of Settings, Limits (#673). It has no default.
//! Saved limits that cannot be read count as not set, and the reason is kept so the caller can
//! name it: a schedule is never saved on a limit nobody can read.
//!
//! # Key check
//!
//! The scheduled run reads the Anthropic key unattended, so the check asks the same source that
//! run would ask and keeps only which outcome came back; the key itself is dropped at once and is
//! never returned, logged or shown. On macOS that source is the stable key reader
//! (`camerata-key-reader`, run with its hard time limit):
//!
//! | Reader outcome | Check |
//! |---|---|
//! | a key | [`KeyCheck::Pass`] |
//! | no such keychain entry | [`KeyCheck::NoKeyStored`] |
//! | no reader at its stable path | [`KeyCheck::ReaderNotInstalled`] |
//! | failed, denied or hung | [`KeyCheck::PromptNeeded`] |
//!
//! A reader that hangs is waiting on the keychain's approval prompt, which nobody answers at a
//! scheduled time; a denial needs the same fix (run the reader once and choose Always Allow). Off
//! macOS, and under `CAMERATA_NO_KEYCHAIN=1`, there is no key reader and no prompt: the check asks
//! the credential store the run itself would ask, and a key there is a pass.
//!
//! This is the check #505's Schedule health row and `camerata schedule doctor` call too (one
//! function). That story adds the row, its buttons and the doctor command.

use camerata_api_types::limits::LimitError;
use camerata_app_core::inspection_schedule::{KeyCheck, SaveFacts};
use camerata_llm::key_reader::ReaderOutcome;

use crate::inspections::InspectionEntry;
use crate::project::Project;

/// Whether any of a project's inspections was released (its package exported).
pub fn has_released_inspection(entries: &[InspectionEntry]) -> bool {
    entries
        .iter()
        .any(|e| e.package.is_some() || !e.earlier_packages.is_empty())
}

/// The state of a project's scheduled inspection spend limit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpendLimit {
    /// Set, in whole US dollars.
    Set(u64),
    /// Not set: it has no default.
    NotSet,
    /// The project's saved limits cannot be read. Counts as not set.
    Unreadable(LimitError),
}

impl SpendLimit {
    /// Whether a schedule may rely on it.
    pub fn is_set(&self) -> bool {
        matches!(self, SpendLimit::Set(_))
    }
}

/// The scheduled inspection spend limit of `project`, read now.
pub fn spend_limit(project: &Project) -> SpendLimit {
    match project.limits() {
        Ok(limits) => limits
            .scheduled_inspection_spend_dollars()
            .map_or(SpendLimit::NotSet, SpendLimit::Set),
        Err(why) => SpendLimit::Unreadable(why),
    }
}

/// The facts a save is judged on, from what the caller read.
pub fn save_facts(
    project: &Project,
    inspections: &[InspectionEntry],
    key_check: KeyCheck,
) -> SaveFacts {
    SaveFacts {
        has_released_inspection: has_released_inspection(inspections),
        spend_limit_set: spend_limit(project).is_set(),
        key_check,
    }
}

/// The key check from the key reader's outcome. The key, if one came back, is dropped here.
pub fn key_check_from_reader(outcome: ReaderOutcome) -> KeyCheck {
    match outcome {
        ReaderOutcome::Key(_) => KeyCheck::Pass,
        ReaderOutcome::NotFound => KeyCheck::NoKeyStored,
        ReaderOutcome::Missing => KeyCheck::ReaderNotInstalled,
        ReaderOutcome::Failed(_) => KeyCheck::PromptNeeded,
    }
}

/// Where the key check asks, decided from the platform and the no-keychain seam.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeySource {
    /// The stable key reader (macOS with the real keychain).
    Reader,
    /// The credential store and its environment fallback.
    Store,
}

/// The source on this machine: the reader only on macOS with the real keychain.
pub fn key_source(on_macos: bool, no_keychain: bool) -> KeySource {
    if on_macos && !no_keychain {
        KeySource::Reader
    } else {
        KeySource::Store
    }
}

/// Whether the no-keychain seam is on: its value is `1` (surrounding whitespace ignored), the
/// same rule the credential store applies. Unset, empty or anything else is the real keychain.
pub fn no_keychain_seam(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

/// Run the key check here, now. Blocking work (the reader may take up to its time limit) runs
/// off the async executor; a task that did not finish is a failed read, never a pass.
pub async fn live_key_check() -> KeyCheck {
    let no_keychain = no_keychain_seam(
        std::env::var(camerata_llm::credentials::NO_KEYCHAIN_ENV)
            .ok()
            .as_deref(),
    );
    let source = key_source(cfg!(target_os = "macos"), no_keychain);
    tokio::task::spawn_blocking(move || match source {
        KeySource::Reader => key_check_from_reader(camerata_llm::key_reader::run_reader(
            &camerata_llm::key_reader::KeyReaderConfig::production(),
            &|line| tracing::info!(target: "camerata::schedule", "{line}"),
        )),
        KeySource::Store => {
            let store = camerata_llm::credentials::KeyringCredentialStore;
            if camerata_llm::credentials::anthropic_api_key(&store).is_some() {
                KeyCheck::Pass
            } else {
                KeyCheck::NoKeyStored
            }
        }
    })
    .await
    .unwrap_or(KeyCheck::PromptNeeded)
}

#[cfg(test)]
#[path = "schedule_facts_tests.rs"]
mod tests;
