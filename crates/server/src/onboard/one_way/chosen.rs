//! The way chosen for each rule, with the place that shows it, after a rescan: what the sheet
//! "Rules checked" says of the whole repository, where the AI review was asked about the files read
//! again only.

use std::collections::HashSet;

use camerata_api_types::audit::{FindingKind, ObservedOptionUsage, RuleConvention};

use super::{named_files, EarlierWays};
use crate::ai_audit::RuleRecommendation;
use crate::conventions;
use crate::onboard::Finding;
use crate::report_export::{evidence_negates_requirement, parse_evidence_citation};

/// What was said in an earlier inspection, with counts that nobody can bring up to date.
const SAID_EARLIER: &str = "In the earlier inspection: ";
const NO_SINGLE_WAY_BEFORE: &str =
    "The earlier inspection found that the places are split between the options.";
const NO_SINGLE_WAY_NOW: &str =
    "The earlier inspection and the files read again show no single way.";

fn is_for(rec: &RuleRecommendation, rule: &str) -> bool {
    rec.rule_id.eq_ignore_ascii_case(rule)
}

impl EarlierWays {
    /// The recommendation for each rule: `fresh` are those of the files read again, `records` the
    /// counts of the repository as it is now and `rows` its rows, both from [`Self::join`].
    pub(in crate::onboard) fn recommendations(
        &self,
        mut fresh: Vec<RuleRecommendation>,
        records: &[RuleConvention],
        rows: &[Finding],
    ) -> Vec<RuleRecommendation> {
        let recorded = self.before.iter().map(|c| &c.rule_id);
        let mut done: HashSet<String> = HashSet::new();
        let mut all = Vec::new();
        for rule in self.chosen.iter().map(|r| &r.rule_id).chain(recorded) {
            if !done.insert(rule.to_ascii_uppercase()) {
                continue;
            }
            let now = fresh.iter().position(|r| is_for(r, rule));
            let now = now.map(|i| fresh.remove(i));
            let record = Self::record(records, rule);
            all.extend(self.recommendation(rule, now, record, rows));
        }
        all.extend(fresh);
        all
    }

    fn recommendation(
        &self,
        rule: &str,
        now: Option<RuleRecommendation>,
        record: Option<&RuleConvention>,
        rows: &[Finding],
    ) -> Option<RuleRecommendation> {
        let earlier = self.chosen.iter().find(|r| is_for(r, rule));
        let is_negated = |r: &RuleRecommendation| {
            r.evidence
                .as_deref()
                .is_some_and(evidence_negates_requirement)
        };
        if let Some(earlier) = earlier {
            // Someone chose it, and the kept rows were judged by it.
            if earlier.operator_chosen {
                return Some(self.with_evidence_that_is_there(earlier, now.as_ref()));
            }
            // The files read again show that the rule is not met: a row is made of that.
            if now.as_ref().is_some_and(is_negated) && !is_negated(earlier) {
                return now;
            }
        }
        if Self::record(&self.before, rule).is_some() {
            return match record {
                // Counted in the files that rescans read alone, so what was said of all stays.
                Some(c) if c.read_again_only && earlier.is_some() => {
                    earlier.map(|e| self.as_said_earlier(e, now.as_ref()))
                }
                Some(c) => Some(self.by_the_counts(c, earlier, now.as_ref())),
                // Every place that was counted is gone.
                None => now,
            };
        }
        let Some(earlier) = earlier else {
            return now;
        };
        if !earlier.applicable {
            return now.or_else(|| Some(self.with_evidence_that_is_there(earlier, None)));
        }
        let has_no_single_way = rows.iter().any(|f| {
            f.rule_id.eq_ignore_ascii_case(rule)
                && matches!(f.kind, Some(FindingKind::NoConvention(_)))
        });
        if has_no_single_way && !earlier.no_convention {
            return Some(RuleRecommendation {
                rule_id: earlier.rule_id.clone(),
                recommendation_reasoning: NO_SINGLE_WAY_NOW.to_string(),
                no_convention: true,
                ..RuleRecommendation::default()
            });
        }
        Some(self.as_said_earlier(earlier, now.as_ref()))
    }

    /// Whether every file that `evidence` names is as it was. Words that name no file stay.
    fn is_there(&self, evidence: &str) -> bool {
        if !self.files_changed {
            return true;
        }
        let is_unchanged = |path: &str| self.unchanged.contains(path);
        // A path can have a space in it, so the place at the start is read as a whole.
        let (path, _) = parse_evidence_citation(evidence);
        let rest = match evidence.trim().strip_prefix(&path) {
            Some(rest) if is_unchanged(path.trim_start_matches("./")) => rest,
            _ => evidence,
        };
        named_files::all_are_there(rest, is_unchanged)
    }

    fn with_evidence_that_is_there(
        &self,
        earlier: &RuleRecommendation,
        now: Option<&RuleRecommendation>,
    ) -> RuleRecommendation {
        RuleRecommendation {
            evidence: self.evidence(Some(earlier), now, &earlier.recommended_option_id),
            ..earlier.clone()
        }
    }

    /// The place that `earlier` or, for the same option, `now` names, if its files are as they
    /// were.
    fn evidence(
        &self,
        earlier: Option<&RuleRecommendation>,
        now: Option<&RuleRecommendation>,
        option: &str,
    ) -> Option<String> {
        let of_the_option = |r: &&RuleRecommendation| r.recommended_option_id == option;
        let evidence = earlier
            .filter(of_the_option)
            .and_then(|r| r.evidence.clone());
        let now = now.filter(of_the_option);
        evidence
            .filter(|evidence| self.is_there(evidence))
            .or_else(|| now.and_then(|r| r.evidence.clone()))
    }

    fn as_said_earlier(
        &self,
        earlier: &RuleRecommendation,
        now: Option<&RuleRecommendation>,
    ) -> RuleRecommendation {
        let mut rec = earlier.clone();
        if !self.files_changed {
            return rec;
        }
        rec.evidence = self.evidence(Some(earlier), now, &earlier.recommended_option_id);
        rec.assessed_sites = None;
        rec.other_sites = 0;
        for o in &mut rec.observed_options {
            o.sites = None;
        }
        let said = &earlier.recommendation_reasoning;
        if !said.is_empty() && !said.starts_with(SAID_EARLIER) {
            rec.recommendation_reasoning = format!("{SAID_EARLIER}{said}");
        }
        rec
    }

    /// As a full inspection makes it, with the counts of `c`. A count that can be too high is not
    /// given.
    fn by_the_counts(
        &self,
        c: &RuleConvention,
        earlier: Option<&RuleRecommendation>,
        now: Option<&RuleRecommendation>,
    ) -> RuleRecommendation {
        let counted = c
            .assessed_places
            .filter(|_| !c.counted_earlier && !c.read_again_only);
        let has_a_way = c.standard.option_id.is_some();
        // As a full inspection: beside a way, only the places that somebody looked at count.
        let beyond = conventions::places_counted_beyond(c);
        let assessed = counted.map(|n| if has_a_way { n - beyond.min(n) } else { n });
        let mut rec = RuleRecommendation {
            repo: c.repo.clone(),
            rule_id: earlier.map_or(&c.rule_id, |r| &r.rule_id).clone(),
            assessed_sites: assessed,
            ..RuleRecommendation::default()
        };
        let in_use = c.options.iter().filter(|o| o.count.unwrap_or(0) > 0);
        let way = c.standard.option_id.as_ref();
        let Some(way) = way.and_then(|id| c.options.iter().find(|o| &o.option_id == id)) else {
            let most = in_use.clone().filter_map(|o| o.count).max().unwrap_or(0);
            rec.no_convention = true;
            rec.recommendation_reasoning = match assessed.filter(|places| most * 3 < places * 2) {
                Some(places) => format!(
                    "The {places} places checked are split between the options, and no option \
                     holds two thirds of them."
                ),
                None => NO_SINGLE_WAY_BEFORE.to_string(),
            };
            rec.observed_options = in_use
                .map(|o| ObservedOptionUsage {
                    option_id: o.option_id.clone(),
                    label: o.label.clone(),
                    sites: o.count.filter(|_| assessed.is_some()),
                })
                .collect();
            return rec;
        };
        let count = way.count.unwrap_or(0);
        rec.recommended_option_id = way.option_id.clone();
        rec.currently_followed = Some(count > 0);
        rec.other_sites = assessed.map_or(0, |places| places.saturating_sub(count));
        rec.recommendation_reasoning = match assessed {
            Some(places) => format!(
                "{count} of the {places} places checked follow \"{}\".",
                way.label
            ),
            None => conventions::way_sentence(c, &way.label),
        };
        let listed = way.places.iter().find(|p| p.checked);
        rec.evidence = self
            .evidence(earlier, now, &way.option_id)
            .or_else(|| listed.map(|p| format!("{}:{}", p.path.trim_start_matches("./"), p.line)));
        rec
    }
}

#[cfg(test)]
#[path = "chosen_tests.rs"]
mod tests;
