//! What an upgrade is called after the review.
//!
//! The engine makes each upgrade group for one action in one repository. A reviewer can rule
//! advisories out and move the problem of another package into the group. The group stays the
//! upgrade it was made for: its name comes from the advisories that are left of that, and the
//! instruction the client reads is worked out from the same rows. What a person put beside them
//! counts in what the upgrade closes and never names it.

use std::collections::{BTreeMap, BTreeSet};

use super::{coordinate, fixed_version, stored_action, text_of, Action, FixedVersion, UpgradeRow};
use crate::dep_audit::DEP_AUDIT_RULE_ID;
use crate::onboard::Finding;
use crate::report_export::overlay::splits::is_named_by_a_split;
use crate::review_tree::ReviewTree;

/// How each name of an upgrade the engine writes begins ([`super::group_text`]).
const WRITTEN_BY_THE_ENGINE: &[&str] = &[
    "Upgrade ",
    "Update the lockfile to move ",
    "Add an override for ",
    "No fixed version of ",
];

/// What each upgrade group was made for, and the rows that stand beside it.
#[derive(Debug, Clone, Default)]
pub(crate) struct UpgradeNames {
    /// The action of each group of the engine, by its id, from before a person moved a problem.
    made_for: BTreeMap<String, Action>,
    /// The [`crate::report_export::site_id`] of each advisory in an upgrade that another one names.
    beside: BTreeSet<String>,
    /// The groups with rows of several actions of which nothing says which one names the group.
    unclear: BTreeSet<String>,
}

/// What `f` asks for. `None` for a row that names no package.
fn action_of(f: &Finding) -> Option<Action> {
    match fixed_version::stated(f) {
        FixedVersion::NoneYet => coordinate(f).map(|(package, _)| Action::NoFix(package)),
        _ => stored_action(f),
    }
}

/// Whether `f` belongs to an upgrade made for `action`: it asks for the same, or it moves the very
/// package the upgrade moves, and then the version has to be right for both.
fn belongs_to(f: &Finding, action: &Action) -> bool {
    if action_of(f).as_ref() == Some(action) {
        return true;
    }
    let (Action::Direct(package) | Action::Package(package) | Action::Override(package)) = action
    else {
        return false;
    };
    UpgradeRow::of(f).is_some_and(|row| row.moves_its_own(package))
}

/// The advisory rows of each group of the engine, by its id.
fn rows_by_group<'a>(
    findings: &'a [Finding],
    wanted: impl Fn(&Finding) -> bool,
) -> BTreeMap<&'a str, Vec<&'a Finding>> {
    let mut rows: BTreeMap<&str, Vec<&Finding>> = BTreeMap::new();
    for f in findings.iter().filter(|f| f.rule_id == DEP_AUDIT_RULE_ID) {
        let group = f.group_path.get(2).filter(|id| !is_named_by_a_split(id));
        if let Some(group) = group.filter(|_| wanted(f)) {
            rows.entry(group).or_default().push(f);
        }
    }
    rows
}

impl UpgradeNames {
    /// What each group was made for. `findings` are the rows before a person's moves. A group an
    /// earlier build stored with rows of several actions is left out.
    pub(crate) fn before_the_moves(findings: &[Finding]) -> Self {
        let made_for = rows_by_group(findings, |_| true)
            .into_iter()
            .filter_map(|(group, rows)| {
                let action = action_of(rows[0])?;
                let one = rows.iter().all(|f| action_of(f).as_ref() == Some(&action));
                one.then(|| (group.to_string(), action))
            })
            .collect();
        Self {
            made_for,
            ..Self::default()
        }
    }

    /// Where the problems a person moved go back to, by their site key: when nothing is left of
    /// what an upgrade was made for, the ones in it are named by themselves, and a problem that has
    /// an upgrade of its own would give the client two of one kind. It joins its own again. A group
    /// that is `kept` holds a decision or a text, so its problems stay. `left` as in
    /// [`Self::write`].
    pub(crate) fn sent_home(
        &self,
        tree: &ReviewTree,
        findings: &[Finding],
        left: impl Fn(&Finding) -> bool,
        kept: impl Fn(&str) -> bool,
    ) -> BTreeMap<String, String> {
        let there: BTreeSet<&str> = tree.nodes.iter().map(|n| n.id.as_str()).collect();
        let mut homes: BTreeMap<(&str, Action), &str> = BTreeMap::new();
        for (group, rows) in rows_by_group(findings, |_| true) {
            if let Some(action) = self.made_for.get(group).filter(|_| there.contains(group)) {
                let own = rows.iter().find(|f| belongs_to(f, action));
                if let Some(own) = own {
                    homes.insert((own.repo.as_str(), action.clone()), group);
                }
            }
        }
        let mut home_of = BTreeMap::new();
        for (group, rows) in rows_by_group(findings, left) {
            let of_its_own = |action: &Action| rows.iter().any(|f| belongs_to(f, action));
            if self.made_for.get(group).is_none_or(of_its_own) || kept(group) {
                continue;
            }
            for f in rows {
                let home = action_of(f).and_then(|action| homes.get(&(f.repo.as_str(), action)));
                if let Some(home) = home.filter(|home| **home != group) {
                    home_of.insert(f.site_key.clone(), (*home).to_string());
                }
            }
        }
        home_of
    }

    /// Write the name and the cause of each upgrade group again from the advisories that are left,
    /// so a Fix is not named by an advisory the reviewer ruled out or by a version an earlier build
    /// stored: "What to do" is worked out from the same rows. `left` says whether a row is one of
    /// them.
    ///
    /// Only what the engine wrote is written again, never a group the reviewer named by a split.
    /// The summary stays: the reviewer reads it beside the rows, and an edit of it is tied to its
    /// words. A group with no advisory left keeps its name. One that has only problems a person
    /// moved into it and that [`Self::sent_home`] left there is named by the first of them.
    pub(crate) fn write(
        &mut self,
        tree: &mut ReviewTree,
        findings: &[Finding],
        left: impl Fn(&Finding) -> bool,
    ) {
        self.beside.clear();
        self.unclear.clear();
        let rows = rows_by_group(findings, left);
        for node in &mut tree.nodes {
            let Some(rows) = rows.get(node.id.as_str()) else {
                continue;
            };
            let mut starts = WRITTEN_BY_THE_ENGINE.iter();
            if !starts.any(|start| node.label.starts_with(start)) {
                continue;
            }
            let made_for = self.made_for.get(&node.id);
            let first = action_of(rows[0]);
            let named_by = match made_for {
                Some(action) if rows.iter().any(|f| belongs_to(f, action)) => Some(action),
                Some(_) => first.as_ref(),
                None => (first.as_ref())
                    .filter(|_| rows.iter().all(|f| action_of(f).as_ref() == first.as_ref())),
            };
            let Some(action) = named_by else {
                self.unclear.insert(node.id.clone());
                continue;
            };
            let (own, beside): (Vec<&Finding>, Vec<&Finding>) =
                rows.iter().copied().partition(|f| belongs_to(f, action));
            if let Some((label, cause, _)) = text_of(action, &own) {
                node.label = label;
                node.cause = Some(cause);
                let ids = beside.iter();
                self.beside.extend(
                    ids.map(|f| {
                        crate::report_export::site_id(&crate::report_export::finding_key(f))
                    }),
                );
            }
        }
    }

    /// Whether the advisory row `site_id` stands in an upgrade that other rows name.
    pub(crate) fn is_beside(&self, site_id: &str) -> bool {
        self.beside.contains(site_id)
    }

    /// Whether the group `id` holds several upgrades and nothing says which one names it.
    pub(crate) fn is_unclear(&self, id: &str) -> bool {
        self.unclear.contains(id)
    }
}
