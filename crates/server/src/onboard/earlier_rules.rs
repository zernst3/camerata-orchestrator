//! The judgments of the rules on a repository whose files were not all read again (#1798): an
//! incremental run and "Rescan changes" ask the model about the changed files only, so what the
//! earlier inspection made of each rule is put together with what this one found.

use std::collections::{HashMap, HashSet};

use camerata_api_types::audit::FindingKind;

use super::{split_fired_and_not_assessed, Finding};
use crate::scan_cache::{Partition, RuleJudgments, ScanManifest};
use crate::scan_ledger::{CarriedOpen, RuleJudgment, RuleTier, ScanLedger};
use crate::scan_routing::{files_for_rule, plan_routes, AuditRule, Scope};

/// The earlier inspection of one repository.
pub(super) struct EarlierRules<'a> {
    prior: &'a ScanManifest,
    repo: &'a str,
    commit: Option<&'a str>,
}

/// A row that says how the repository does it, not where something is wrong.
fn is_convention(f: &Finding) -> bool {
    matches!(
        f.kind,
        Some(FindingKind::ConventionObserved(_) | FindingKind::NoConvention(_))
    )
}

fn is_not_assessed(f: &Finding) -> bool {
    matches!(f.kind, Some(FindingKind::NotAssessed(_)))
}

/// Whether `whole`, an earlier row about the whole repository, already answers what `part`, a row
/// made of the files read again only, says of the way the code follows: a repository with no
/// single way does not get one because a few of its files agree.
fn answers_for(whole: &Finding, part: &Finding) -> bool {
    use FindingKind::{ConventionObserved, NoConvention};
    whole.rule_id == part.rule_id
        && match (&whole.kind, &part.kind) {
            (Some(NoConvention(_)), Some(NoConvention(_) | ConventionObserved(_))) => true,
            (Some(ConventionObserved(before)), Some(ConventionObserved(now))) => {
                before.convention_option_id == now.convention_option_id
            }
            _ => false,
        }
}

/// Two rows without a file that say the same.
fn same_about_the_repo(a: &Finding, b: &Finding) -> bool {
    a.path == b.path && a.rule_id == b.rule_id && a.snippet == b.snippet && a.detail == b.detail
}

/// Give `kept` the severity of `fresh`, which says the same, where that one is higher.
fn keep_the_higher_severity(kept: &mut Finding, fresh: &Finding) {
    use crate::ai_audit::severity_rank;
    if severity_rank(&fresh.severity) <= severity_rank(&kept.severity) {
        return;
    }
    let before = std::mem::replace(&mut kept.severity, fresh.severity.clone());
    crate::ai_audit::record_severity_adjustment(
        kept,
        &before,
        &fresh.severity,
        "the files read again show the same problem, rated higher",
    );
    kept.needs_review |= fresh.needs_review;
}

/// Whether row `f` stands for a problem of `rule` that its own rule id does not name: the rule was
/// cited second, or its row was merged into this one.
fn carries(f: &Finding, rule: &str) -> bool {
    let also = f.also_matches.iter();
    also.chain(f.flagged_by.iter().map(|b| &b.rule_id))
        .any(|id| id.eq_ignore_ascii_case(rule))
}

/// The rules that have a convention row in `rows`.
fn with_convention<'r>(rows: impl Iterator<Item = &'r Finding>) -> HashSet<&'r str> {
    rows.filter(|f| is_convention(f))
        .map(|f| f.rule_id.as_str())
        .collect()
}

impl<'a> EarlierRules<'a> {
    /// `None` when every file of the repository is read now: nothing earlier counts then.
    pub(super) fn of(
        prior: Option<&'a ScanManifest>,
        repo: &'a str,
        part: &Partition,
    ) -> Option<Self> {
        let prior = prior.filter(|_| part.unchanged_count > 0)?;
        Some(Self {
            prior,
            repo,
            commit: prior.commits.get(repo).map(String::as_str),
        })
    }

    fn judgment(&self, rule_id: &str) -> RuleJudgment {
        self.prior
            .judgment_of(self.repo, rule_id)
            .cloned()
            .unwrap_or_else(RuleJudgment::not_recorded)
    }

    /// No file changed: each of `rules` says what it said before. `rows` are the rows carried
    /// over, those about the repository included. A file can be gone, so only these rows count.
    pub(super) fn keep(
        &self,
        ledger: &mut ScanLedger,
        rules: &[(String, String)],
        rows: &[Finding],
    ) {
        let (mut fired, _) = split_fired_and_not_assessed(rows);
        let conventions = with_convention(rows.iter());
        for (rule, _) in rules {
            let earlier = self
                .judgment(rule)
                .with_convention(conventions.contains(rule.as_str()));
            let own = fired.remove(rule);
            let found = own.unwrap_or_else(|| usize::from(rows.iter().any(|f| carries(f, rule))));
            let why = earlier.skip_reason.clone();
            ledger.record_rule(
                self.repo,
                rule,
                RuleTier::Semantic,
                earlier.ran,
                why,
                0,
                found,
            );
            ledger.carry_judgment(self.repo, rule, &earlier, self.commit);
        }
        self.count_others(ledger, fired);
    }

    /// Some files were read again and `ledger` holds what came of that. `fresh` are the rows of
    /// those files, `kept` those carried over for the other files, and `about_the_repo` the
    /// earlier rows that name no file. `fresh` knows a part of the repository, so it takes none of
    /// the latter away: they are added to `kept`, and what `fresh` says of the same rule's way
    /// goes instead ([`answers_for`]). So does a fresh row saying that a rule had no file to look
    /// at when it had some before.
    pub(super) fn join(
        &self,
        ledger: &mut ScanLedger,
        rules: &[(String, String)],
        fresh: &mut Vec<Finding>,
        kept: &mut Vec<Finding>,
        about_the_repo: Vec<Finding>,
    ) {
        let mut whole: Vec<Finding> = about_the_repo
            .into_iter()
            .filter(|f| !is_not_assessed(f))
            .collect();
        // The ledger counted these when they came in.
        let mut dropped: HashMap<String, usize> = HashMap::new();
        fresh.retain(|f| {
            // One text, rated twice: the higher severity counts.
            if let Some(same) = whole.iter_mut().find(|w| same_about_the_repo(w, f)) {
                keep_the_higher_severity(same, f);
            }
            let said = whole
                .iter()
                .any(|w| answers_for(w, f) || same_about_the_repo(w, f));
            if said {
                *dropped.entry(f.rule_id.clone()).or_default() += 1;
            }
            !said
        });
        kept.extend(whole);
        let (mut fired, _) = split_fired_and_not_assessed(kept);
        let conventions = with_convention(fresh.iter().chain(kept.iter()));
        let mut had_files: HashSet<&str> = HashSet::new();
        for (rule, _) in rules {
            let Some(entry) = ledger.rule_for_repo(rule, self.repo) else {
                continue;
            };
            let counted = entry.findings_emitted;
            let joined = self.judgment(rule).with_files_read_again(
                &RuleJudgment::of(entry),
                conventions.contains(rule.as_str()),
            );
            if joined.ran {
                had_files.insert(rule);
            }
            ledger.carry_judgment(self.repo, rule, &joined, self.commit);
            // A dropped row has an earlier one in its place, so the count never goes down.
            let more = match fired.remove(rule) {
                Some(found) => found.saturating_sub(dropped.get(rule).copied().unwrap_or(0)),
                None => usize::from(counted == 0 && kept.iter().any(|f| carries(f, rule))),
            };
            if more > 0 {
                ledger.add_rule_rows(self.repo, rule, more);
            }
        }
        self.count_others(ledger, fired);
        fresh.retain(|f| !is_not_assessed(f) || !had_files.contains(f.rule_id.as_str()));
    }

    /// The rows carried over under an id that was not selected: the model found them, so the
    /// ledger counts them as it did when they were found.
    fn count_others(
        &self,
        ledger: &mut ScanLedger,
        fired: impl IntoIterator<Item = (String, usize)>,
    ) {
        for (rule, found) in fired {
            ledger.record_rule(self.repo, rule, RuleTier::Semantic, true, None, 0, found);
        }
    }
}

/// Record for each of `rules` whose scope held files of `repo` back how many it was checked
/// against. `all` are the files of the repository and `read` those read now: a rule that the earlier
/// inspection checked was checked against the files that did not change too (#1839). Of one that it
/// did not, or that nobody recorded, only the files read now are counted, and the count says so.
pub(super) fn note_files_checked(
    ledger: &mut ScanLedger,
    repo: &str,
    rules: &[AuditRule],
    applies_to_routing: bool,
    all: &[(String, String)],
    read: &[(String, String)],
    earlier: Option<&EarlierRules>,
) {
    for group in &plan_routes(rules, read, applies_to_routing).groups {
        let kind = match group.scope {
            Scope::Language(_) | Scope::Languages { .. } => "language",
            Scope::Declared { .. } => "declared",
            Scope::All | Scope::AllWith(_) => continue,
        };
        let covered = |files| {
            let rule = group.rules.first();
            rule.map_or(0, |r| files_for_rule(r, applies_to_routing, files).len())
        };
        let (of_all, of_read) = (covered(all), covered(read));
        for rule in &group.rules {
            let checked_before = |earlier: &EarlierRules| {
                let judged = earlier.prior.judgment_of(earlier.repo, &rule.id);
                let is_known = |j: &RuleJudgment| {
                    let open = j.carried.as_ref().and_then(|c| c.open);
                    j.ran && open != Some(CarriedOpen::NotRecorded)
                };
                judged.is_some_and(is_known) || of_all == of_read
            };
            let (checked, of, changed_files_only) = match earlier {
                Some(earlier) if !checked_before(earlier) => (of_read, read.len(), true),
                _ => (of_all, all.len(), false),
            };
            // A group with no file was not run (it is recorded as not assessed). A group that saw
            // every file counts too: the ledger sums over repos, so another repo's subset is
            // judged against the whole.
            if checked > 0 {
                ledger.note_scope_subset(&rule.id, repo, checked, of, kind, changed_files_only);
            }
        }
    }
}

/// What the AI review made of each of `rules` in `repo`, for the next run to carry on: read from
/// the ledger and from `rows`. `carried` says which of the rows the next run carries on. A rule
/// that counted a problem none of those shows is left open: nobody can tell then whether the
/// problem's file is still there.
pub(crate) fn judgments_of<'r>(
    ledger: &ScanLedger,
    repo: &str,
    rules: impl Iterator<Item = &'r str>,
    rows: &[Finding],
    carried: impl Fn(&Finding) -> bool,
) -> RuleJudgments {
    let here = || rows.iter().filter(|f| f.repo.eq_ignore_ascii_case(repo));
    let conventions = with_convention(here());
    let shown = |rule: &str| {
        here().any(|f| carried(f) && (f.rule_id.eq_ignore_ascii_case(rule) || carries(f, rule)))
            && !here().any(|f| !carried(f) && carries(f, rule))
    };
    rules
        .filter_map(|rule| {
            let entry = ledger.rule_for_repo(rule, repo)?;
            let judgment = RuleJudgment {
                convention: conventions.contains(rule),
                ..RuleJudgment::of(entry)
            };
            // The findings of a check of our own are counted again by every run.
            let counted = entry.tier == RuleTier::Semantic && entry.findings_emitted > 0;
            let judgment = if counted && !shown(rule) {
                judgment.left_open()
            } else {
                judgment
            };
            Some((rule.to_string(), judgment))
        })
        .collect()
}

#[cfg(test)]
#[path = "earlier_rules_tests.rs"]
mod tests;
