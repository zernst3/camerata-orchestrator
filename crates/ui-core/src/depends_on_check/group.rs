//! The form "Depends on a check" on a rule group: today's group decision with a question added.
//!
//! It covers the rows the plan of that decision covers and leaves out the ones it leaves out
//! ([`crate::tree::batch::plan_sentence`] says how many of each). All rows share one question.

use std::collections::BTreeMap;

use camerata_api_types::checks::wire::NewCheckReq;
use camerata_api_types::checks::CheckResult;
use camerata_api_types::review_view::SiteRow;

use super::{refused, CheckDraft, CheckWrite};
use crate::tree::batch::{decision_request, BatchPlan};

/// What the form says of the severities its rows have now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupOf {
    /// `3 high, 5 medium`.
    pub severities: String,
    /// The rows do not all have the same one.
    pub differ: bool,
    /// Every row keeps the severity it has, instead of one for all.
    pub keep_own: bool,
}

/// What a press on a group no check can cover says.
pub const NEEDS_A_RULE_GROUP: &str = "One check covers a rule group or a single row. Open this \
     group and press D on a rule group inside it.";

/// Whether one check can cover the group `node`.
pub fn can_cover(node: &str) -> bool {
    crate::tree::batch::covers_needing_decision(node)
}

impl CheckDraft {
    /// The form for the rows `plan` covers among `rows`, or why it does not open.
    pub fn for_group(plan: &BatchPlan, rows: &[SiteRow]) -> Result<Self, String> {
        let covered: Vec<&SiteRow> = rows
            .iter()
            .filter(|r| plan.keys.contains(&r.site_key))
            .collect();
        let rank = |r: &SiteRow| CheckResult::of_severity(&r.severity).map_or(9, CheckResult::rank);
        let Some(worst) = covered.iter().min_by_key(|r| rank(r)) else {
            return Err("No row of this group is left to decide.".to_string());
        };
        if let Some(why) = covered.iter().find_map(|r| refused(r)) {
            return Err(why);
        }
        // A stored note is about one row, so the form of a group starts without one.
        let mut draft = Self::filled_in(worst, None);
        let mut counts: BTreeMap<(usize, String), usize> = BTreeMap::new();
        for row in &covered {
            let severity = row.severity.trim().to_ascii_lowercase();
            *counts.entry((rank(row), severity)).or_default() += 1;
        }
        draft.group = Some(GroupOf {
            severities: counts
                .iter()
                .map(|((_, severity), n)| format!("{n} {severity}"))
                .collect::<Vec<_>>()
                .join(", "),
            differ: counts.len() > 1,
            keep_own: counts.len() > 1,
        });
        Ok(draft)
    }

    pub(super) fn keep_own(&mut self, keep: bool) {
        if let Some(group) = &mut self.group {
            group.keep_own = keep;
        }
    }

    /// Whether every row keeps the severity it has.
    pub fn keeps_own(&self) -> bool {
        self.group.as_ref().is_some_and(|g| g.keep_own)
    }
}

/// What Save writes for the rows of `plan`, or what is still wrong with the form.
pub fn group_write(
    draft: &CheckDraft,
    plan: &BatchPlan,
    run_id: &str,
) -> Result<CheckWrite, String> {
    let (question, until) = draft.check()?;
    // The question is the reason of the group's decision, as the server records it.
    let decision =
        decision_request(plan, &question.what, run_id).map_err(|e| e.message().to_string())?;
    let rows = match plan.keys.len() {
        1 => "1 row".to_string(),
        n => format!("{n} rows"),
    };
    let done = if draft.keeps_own() {
        format!("{rows} confirmed until this is checked, each at its own severity.")
    } else {
        format!(
            "{rows} confirmed at {} until this is checked.",
            until.word()
        )
    };
    Ok(CheckWrite {
        req: NewCheckReq {
            question,
            until: (!draft.keeps_own()).then_some(until),
            decision,
        },
        done,
    })
}
