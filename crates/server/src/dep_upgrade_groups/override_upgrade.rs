//! The Fix of a dependency advisory on a transitive package that no direct dependency reaches in
//! the lockfile's tree (#610's override class, #828).
//!
//! No upgrade of a direct dependency changes that package's version, so the action is an override
//! (or resolution) entry that pins it to a fixed version. Before #828 the Fix said so and each of
//! its rows still said "Upgrade <package> to >= V", which the client cannot do directly: the
//! defect class of #643.
//!
//! This module is the ONE producer of that sentence. The Fix's name and summary, the row's own Fix
//! (the app's detail), the Dependencies sheet and its JSON dataset, the workbook's Fix and worked
//! example and the PDF's data all read it from here, so they agree.
//!
//! Everything is read from the row's stored captures: the upgrade action (`dep_upgrade`, written
//! by the regroup from the lockfile's tree) and the advisory's fixed version. A saved run states
//! the same text with no folder.

use super::{coordinate, version_key, Action, UPGRADE_CAPTURE};
use crate::dep_audit::DEP_AUDIT_RULE_ID;
use crate::onboard::Finding;

/// One override row's facts: the transitive package and the minimum version that fixes the row's
/// advisory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OverrideUpgrade {
    pub package: String,
    pub fixed: String,
}

impl OverrideUpgrade {
    /// The override a dependency row stands for. `None` for any row that is not an override row
    /// with a fixed version: a direct dependency, a package that comes in through a parent, a
    /// package whose tree was not read and an advisory with no fixed version keep their own text.
    pub(crate) fn of(f: &Finding) -> Option<OverrideUpgrade> {
        if f.rule_id != DEP_AUDIT_RULE_ID {
            return None;
        }
        let fixed = f
            .captures
            .get("osv_fixed_version")
            .map(|v| v.trim())
            .filter(|v| !v.is_empty())?;
        let Action::Override(package) = Action::decode(f.captures.get(UPGRADE_CAPTURE)?)? else {
            return None;
        };
        // The stored action names the package; the row's own coordinate must agree, so a row
        // that was moved to another package's action never states that package's override.
        let (own, _) = coordinate(f)?;
        (own == package).then(|| OverrideUpgrade {
            package,
            fixed: fixed.to_string(),
        })
    }
}

/// One row's action, for the package and the highest fixed version among its advisories:
/// "Add an override for orphan to >= 1.1.0".
pub(crate) fn label(package: &str, fixed: &str) -> String {
    format!("Add an override for {package} to >= {fixed}")
}

/// The Fix sentence for one or more override rows of one package: its name, with the highest
/// fixed version among them, as a sentence. `None` when `ups` is empty. A group is one package;
/// the first row's package names it.
pub(crate) fn fix_text(ups: &[&OverrideUpgrade]) -> Option<String> {
    let first = ups.first()?;
    let fixed = ups
        .iter()
        .filter(|u| u.package == first.package)
        .map(|u| u.fixed.as_str())
        .max_by_key(|v| version_key(v))?;
    Some(format!("{}.", label(&first.package, fixed)))
}

/// The group's name, with the installed version too (#1609): "Add an override for orphan from 1.0.0
/// to >= 1.1.0". `moved` is [`super::Upgrade::moves_in_words`].
pub(super) fn group_label(moved: &str) -> String {
    format!("Add an override for {moved}")
}

/// The Fix's cause: why an override, and what it pins.
pub(crate) fn cause(package: &str, fixed: &str) -> String {
    format!(
        "{package} is brought in by other packages and no direct dependency of the project \
         reaches it in the lockfile, so the way to fix it is an override or resolution entry that \
         pins {package} to {fixed} or later."
    )
}
