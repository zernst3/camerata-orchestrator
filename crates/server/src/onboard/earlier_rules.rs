//! The judgments of the rules on a repository whose files were not all read again (#1798): an
//! incremental run and "Rescan changes" ask the model about the changed files only, so what the
//! earlier inspection made of each rule is put together with what this one found.

use std::collections::HashSet;

use camerata_api_types::audit::FindingKind;

use super::{split_fired_and_not_assessed, Finding};
use crate::scan_cache::{Partition, RuleJudgments, ScanManifest};
use crate::scan_ledger::{RuleJudgment, RuleTier, ScanLedger};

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
    /// over, those about the repository included.
    pub(super) fn keep(
        &self,
        ledger: &mut ScanLedger,
        rules: &[(String, String)],
        rows: &[Finding],
    ) {
        let (mut fired, _) = split_fired_and_not_assessed(rows);
        for (rule, _) in rules {
            let earlier = self.judgment(rule);
            let found = fired.remove(rule).unwrap_or(0).max(earlier.found);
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
    /// earlier rows that name no file: the ones that still hold are added to `kept`, and a fresh
    /// row saying that a rule had no file to look at goes when it had some before.
    pub(super) fn join(
        &self,
        ledger: &mut ScanLedger,
        rules: &[(String, String)],
        fresh: &mut Vec<Finding>,
        kept: &mut Vec<Finding>,
        about_the_repo: Vec<Finding>,
    ) {
        // The fresh review answers for the repository where it says something of it itself.
        let answered: HashSet<String> = fresh
            .iter()
            .filter(|f| f.path.is_empty() || is_convention(f))
            .map(|f| f.rule_id.clone())
            .collect();
        kept.extend(
            about_the_repo
                .into_iter()
                .filter(|f| !is_not_assessed(f) && !answered.contains(&f.rule_id)),
        );
        let (mut fired, _) = split_fired_and_not_assessed(kept);
        let conventions: HashSet<&str> = fresh
            .iter()
            .chain(kept.iter())
            .filter(|f| is_convention(f))
            .map(|f| f.rule_id.as_str())
            .collect();
        let mut had_files: HashSet<&str> = HashSet::new();
        for (rule, _) in rules {
            let Some(entry) = ledger.rule_for_repo(rule, self.repo) else {
                continue;
            };
            let now = RuleJudgment::of(entry);
            let joined = self
                .judgment(rule)
                .with_files_read_again(&now, conventions.contains(rule.as_str()));
            if joined.ran {
                had_files.insert(rule);
            }
            ledger.carry_judgment(self.repo, rule, &joined, self.commit);
            if let Some(found) = fired.remove(rule) {
                ledger.add_rule_rows(self.repo, rule, found);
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

/// What the AI review made of each of `rules` in `repo`, for the next run to carry on: read from
/// the ledger and from `rows`, the repository's AI rows.
pub(crate) fn judgments_of<'r>(
    ledger: &ScanLedger,
    repo: &str,
    rules: impl Iterator<Item = &'r str>,
    rows: &[Finding],
) -> RuleJudgments {
    let conventions: HashSet<&str> = rows
        .iter()
        .filter(|f| f.repo.eq_ignore_ascii_case(repo) && is_convention(f))
        .map(|f| f.rule_id.as_str())
        .collect();
    rules
        .filter_map(|rule| {
            let judgment = RuleJudgment {
                convention: conventions.contains(rule),
                ..RuleJudgment::of(ledger.rule_for_repo(rule, repo)?)
            };
            Some((rule.to_string(), judgment))
        })
        .collect()
}
