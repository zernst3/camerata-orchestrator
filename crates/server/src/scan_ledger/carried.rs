//! What an earlier inspection made of a rule, kept with the findings that "Rescan changes" and an
//! incremental run carry over (#1798).
//!
//! The AI review of a rescan reads the changed files only. A finding of an unchanged file comes
//! along by itself, but "not applicable", "worded differently here, but not a problem" and "checked
//! on part of the code" are said of a rule and a repository, not of a place. A [`RuleJudgment`] is
//! that part of a [`RuleLedgerEntry`], as the model left it. Nothing here ever makes a rule look
//! better than either inspection says: a rule nobody recorded anything of, and one that was not
//! clean before, never read as clean because a few files were read again.

use serde::{Deserialize, Serialize};

use super::{is_out_of_scope_skip, RuleLedgerEntry, RuleTier, ScanLedger, NOT_FULLY_CHECKED};

/// The files that did not change have no recorded judgment.
pub(crate) const NOT_RECORDED: &str =
    "the earlier inspection did not record what came of this rule in the files that have not \
     changed since, so it is not shown as clean";

/// Why a rule whose earlier judgment was carried over is never clean.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CarriedOpen {
    /// What the earlier inspection says of the rule does not show that the files that did not change
    /// keep it (it covered nothing there, the repository followed a way of its own, or the row that
    /// showed its way is gone), and nothing was found in the files read again.
    NotCleanBefore,
    /// The earlier inspection holds no judgment of the rule: it was saved before they were kept.
    NotRecorded,
}

/// The earlier judgment an entry rests on, for the files of its repository that were not read
/// again. Absent on an entry whose files were all read by its own inspection.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarriedJudgment {
    /// The commit of the inspection that made the judgment, when it is known.
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub open: Option<CarriedOpen>,
}

impl CarriedJudgment {
    /// What a cell of a rule left open says.
    pub(super) fn sentence(&self) -> Option<String> {
        Some(match self.open? {
            CarriedOpen::NotRecorded => format!("{NOT_FULLY_CHECKED}{NOT_RECORDED}"),
            CarriedOpen::NotCleanBefore => {
                let which = match self.from.as_deref() {
                    Some(sha) => {
                        let short: String = sha.chars().take(7).collect();
                        format!("the inspection of commit {short}")
                    }
                    None => "the earlier inspection".to_string(),
                };
                format!(
                    "no problem was found, and what {which} says of the files that have not changed \
                     since does not show that they keep the rule"
                )
            }
        })
    }

    /// The judgment of a rule over the entries of all its repositories.
    pub(super) fn merged<'a>(entries: impl Iterator<Item = &'a RuleLedgerEntry>) -> Option<Self> {
        let all: Vec<&Self> = entries.filter_map(|e| e.carried.as_ref()).collect();
        let first = all.first()?;
        Some(Self {
            from: all
                .iter()
                .all(|c| c.from == first.from)
                .then(|| first.from.clone())
                .flatten(),
            open: all.iter().filter_map(|c| c.open).max(),
        })
    }
}

/// What the model's review made of one rule in one repository.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleJudgment {
    /// The model checked the rule. False when no file was in its scope.
    pub ran: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip_reason: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub not_applicable: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub not_a_problem: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partial_reason: Option<String>,
    /// The review recorded the repository's own way of doing it, or that it has no single one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub convention: bool,
    /// Set when this judgment itself rests on an earlier one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carried: Option<CarriedJudgment>,
}

impl RuleJudgment {
    /// The model's part of `entry`. A check of our own or a tool that shares the entry says its
    /// own part again in every run, so it is not kept here.
    pub fn of(entry: &RuleLedgerEntry) -> Self {
        let ran = entry.model_took_part.unwrap_or(entry.ran);
        Self {
            ran,
            skip_reason: (!ran)
                .then(|| {
                    let unsaid = || super::NOT_RUN_PLACEHOLDER.to_string();
                    let models = entry.tier == RuleTier::Semantic;
                    entry.skip_reason.clone().or_else(|| models.then(unsaid))
                })
                .flatten(),
            not_applicable: entry.not_applicable,
            not_a_problem: entry.judged_not_a_problem,
            partial_reason: entry.partial_reason.clone(),
            convention: false,
            carried: entry.carried.clone(),
        }
    }

    /// The judgment of a rule the earlier inspection says nothing about.
    pub(crate) fn not_recorded() -> Self {
        Self {
            ran: true,
            carried: Some(CarriedJudgment {
                from: None,
                open: Some(CarriedOpen::NotRecorded),
            }),
            ..Self::default()
        }
    }

    /// The rule had no file to look at. A rule a check of our own ran has no reason left of the
    /// model's part.
    fn had_nothing_to_read(&self) -> bool {
        !self.ran
            && self
                .skip_reason
                .as_deref()
                .is_none_or(|why| is_out_of_scope_skip(Some(why)))
    }

    #[cfg(test)]
    fn open(&self) -> Option<CarriedOpen> {
        self.carried.as_ref().and_then(|c| c.open)
    }

    /// This judgment of a rule nobody can call clean any more.
    pub(crate) fn left_open(mut self) -> Self {
        let carried = self.carried.get_or_insert_with(CarriedJudgment::default);
        carried.open = carried.open.max(Some(CarriedOpen::NotCleanBefore));
        self
    }

    /// This judgment when the rule has a convention row `now`, or has none. A way whose row is
    /// gone, with the file that showed it, is not known any more: the rule is left open.
    pub(crate) fn with_convention(self, now: bool) -> Self {
        let lost = self.convention && !now;
        let judgment = if lost { self.left_open() } else { self };
        Self {
            convention: now,
            ..judgment
        }
    }

    /// This judgment, of the files that did not change, together with `fresh`, that of the files
    /// read again. `convention_now` is whether the rule has a convention row now.
    pub(crate) fn with_files_read_again(&self, fresh: &Self, convention_now: bool) -> Self {
        let earlier = self.clone().with_convention(convention_now);
        if fresh.had_nothing_to_read() {
            return earlier;
        }
        // The review of the changed files did not happen, or there was no earlier one to keep.
        if !fresh.ran || self.had_nothing_to_read() {
            return fresh.clone();
        }
        let not_applicable = self.not_applicable && fresh.not_applicable;
        let not_a_problem = self.not_a_problem || fresh.not_a_problem;
        let earlier_gap = self.partial_reason.as_ref().or(self.skip_reason.as_ref());
        let mut gaps: Vec<&str> = Vec::new();
        for why in [earlier_gap, fresh.partial_reason.as_ref()] {
            gaps.extend(why.map(String::as_str).filter(|why| !gaps.contains(why)));
        }
        let joined = Self {
            ran: true,
            skip_reason: None,
            not_applicable,
            not_a_problem,
            partial_reason: (!gaps.is_empty()).then(|| gaps.join("; ")),
            ..earlier
        };
        if self.not_applicable && !not_applicable && !not_a_problem {
            joined.left_open()
        } else {
            joined
        }
    }
}

impl RuleLedgerEntry {
    pub(super) fn carried_open(&self) -> Option<CarriedOpen> {
        self.carried.as_ref().and_then(|c| c.open)
    }

    /// The files that did not change have no recorded judgment: a part nobody can vouch for.
    pub(super) fn not_recorded_before(&self) -> bool {
        self.carried_open() == Some(CarriedOpen::NotRecorded)
    }

    /// The rule was looked at in the whole repository and is neither a problem there nor clean.
    pub(crate) fn looked_at_and_not_clean(&self) -> bool {
        self.ran
            && self.partial_reason.is_none()
            && self.unfinished_check.is_none()
            && !self.not_applicable
            && !self.not_recorded_before()
            && (self.judged_not_a_problem
                || self.carried_open() == Some(CarriedOpen::NotCleanBefore))
    }
}

impl ScanLedger {
    /// Give the entry of `rule_id` on `repo` the model's `judgment`, which rests on the inspection
    /// of commit `from` for the files that were not read again. A judgment that was itself carried
    /// keeps the commit it was made at. A rule without an entry gets one of the model's tier, with
    /// no file read. What a check of our own recorded stays.
    pub(crate) fn carry_judgment(
        &mut self,
        repo: &str,
        rule_id: &str,
        judgment: &RuleJudgment,
        from: Option<&str>,
    ) {
        let key = (rule_id.to_string(), repo.to_string());
        if !self.rules.contains_key(&key) {
            self.record_rule(repo, rule_id, RuleTier::Semantic, false, None, 0, 0);
        }
        // A later record of the rule reads these again.
        let pending = (repo.to_string(), rule_id.to_string());
        if judgment.not_applicable {
            self.not_applicable_pending.insert(pending.clone());
        } else {
            self.not_applicable_pending.remove(&pending);
        }
        if judgment.not_a_problem {
            self.not_a_problem_pending.insert(pending);
        }
        let Some(entry) = self.rules.get_mut(&key) else {
            return;
        };
        if judgment.ran {
            entry.ran = true;
            entry.skip_reason = None;
            if entry.tier != RuleTier::Semantic {
                entry.model_took_part = Some(true);
            }
        } else if !entry.ran && entry.skip_reason.is_none() {
            entry.skip_reason.clone_from(&judgment.skip_reason);
        }
        entry.not_applicable = judgment.not_applicable;
        entry.judged_not_a_problem = judgment.not_a_problem;
        entry.partial_reason.clone_from(&judgment.partial_reason);
        let earlier = judgment.carried.clone().unwrap_or_default();
        entry.carried = Some(CarriedJudgment {
            from: earlier.from.or_else(|| from.map(str::to_string)),
            open: earlier.open,
        });
        self.invalidate_merged();
    }
}

#[cfg(test)]
#[path = "carried_tests.rs"]
mod tests;
