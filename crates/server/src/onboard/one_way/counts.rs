//! The counts behind the story: which places are left of the earlier inspection, and what they
//! come to with those of the files read again.

use std::collections::HashSet;

use camerata_api_types::audit::{
    CensusPlace, FindingKind, OptionCensus, Proposal, ProposalBasis, RuleConvention,
    StandardSource, StandardState,
};

use crate::conventions;
use crate::onboard::Finding;

/// The option that stands for "another way" where a row counts such places and names none.
const NOT_NAMED: &str = "";

fn total(c: &RuleConvention) -> usize {
    c.options.iter().map(|o| o.count.unwrap_or(0)).sum()
}

/// `c` without the places in files that are not in `unchanged`. A place that was counted and not
/// listed cannot be placed, so it stays counted.
pub(super) fn kept_counts(c: &RuleConvention, unchanged: &HashSet<&str>) -> RuleConvention {
    let mut c = c.clone();
    for o in &mut c.options {
        let listed = o.places.len();
        o.places
            .retain(|p| unchanged.contains(p.path.trim_start_matches("./")));
        let gone = listed - o.places.len();
        o.count = o.count.map(|n| n.saturating_sub(gone));
    }
    c.assessed_places = c.assessed_places.map(|_| total(&c));
    c
}

/// `earlier` with the places of `now` added. The way stays that of `earlier`.
pub(super) fn joined_counts(
    earlier: &RuleConvention,
    now: Option<&RuleConvention>,
) -> RuleConvention {
    let mut all = earlier.clone();
    let Some(now) = now else {
        return all;
    };
    for o in &now.options {
        match all.options.iter_mut().find(|a| a.option_id == o.option_id) {
            Some(a) => {
                a.count = match (a.count, o.count) {
                    (None, None) => None,
                    (a, b) => Some(a.unwrap_or(0) + b.unwrap_or(0)),
                };
                a.violates |= o.violates;
                a.places.extend(o.places.iter().cloned());
            }
            None => all.options.push(o.clone()),
        }
    }
    all.options.retain(|o| o.option_id != NOT_NAMED);
    let others = [earlier, now].into_iter().flat_map(|c| &c.options);
    let not_named: usize = others
        .filter(|o| o.option_id == NOT_NAMED)
        .map(|o| o.count.unwrap_or(0))
        .sum();
    all.assessed_places = earlier.assessed_places.map(|_| total(&all) + not_named);
    all.places_recorded = earlier.places_recorded && now.places_recorded;
    if all.default_option_id.is_none() {
        all.default_option_id.clone_from(&now.default_option_id);
    }
    if all.judged_option_id.is_none() {
        all.judged_option_id.clone_from(&now.judged_option_id);
    }
    all
}

/// Whether the way of `all`, which is that of the earlier inspection, is not the way of the code
/// any more: it was seen in the code and holds less than two thirds of the places now. Never when
/// the earlier places were not counted.
pub(super) fn follows_no_way_now(all: &RuleConvention) -> bool {
    let Some(way) = &all.standard.option_id else {
        return true;
    };
    let seen_in_the_code = matches!(
        all.standard.source,
        StandardSource::Observed | StandardSource::MostCommon
    );
    let Some(places) = all.assessed_places.filter(|_| seen_in_the_code) else {
        return false;
    };
    let of_the_way = all.options.iter().find(|o| &o.option_id == way);
    let following = of_the_way.and_then(|o| o.count).unwrap_or(0);
    match all.standard.source {
        StandardSource::Observed => following * 3 < places * 2,
        _ => following == 0 && places > 0,
    }
}

/// Record that the rule has no single way, with the proposal a full inspection makes then.
pub(super) fn has_no_standard(c: &mut RuleConvention) {
    let chosen_before = c
        .judged_option_id
        .clone()
        .filter(|j| Some(j) != c.default_option_id.as_ref());
    let proposal = match (chosen_before, c.default_option_id.clone()) {
        (Some(option_id), _) => Some((option_id, ProposalBasis::EarlierChoice)),
        (None, Some(option_id)) => Some((option_id, ProposalBasis::RuleDefault)),
        (None, None) => None,
    };
    c.observed_option_id = None;
    c.standard = StandardState {
        proposal: proposal.map(|(option_id, basis)| Proposal { option_id, basis }),
        ..StandardState::default()
    };
}

/// What `rows` say of the way of `rule`, as a record, for an inspection that has none of it: from
/// the row about the way, or else from a row of a place that departs from it.
pub(super) fn from_rows<'r>(
    rows: impl Iterator<Item = &'r Finding> + Clone,
    rule: &str,
) -> Option<RuleConvention> {
    let of_the_rule = rows.filter(|f| f.rule_id.eq_ignore_ascii_case(rule));
    let way = of_the_rule.clone().find(|f| conventions::is_info_kind(f));
    way.or_else(|| {
        of_the_rule
            .clone()
            .find(|f| conventions::is_engine_departure(f))
    })
    .and_then(from_row)
}

fn from_row(f: &Finding) -> Option<RuleConvention> {
    let option = |id: &str, label: &str, count: usize| OptionCensus {
        option_id: id.to_string(),
        label: label.to_string(),
        count: Some(count),
        ..OptionCensus::default()
    };
    let (options, standard, places) = match f.kind.as_ref()? {
        FindingKind::NoConvention(k) => {
            let seen = k.observed_options.iter();
            let options: Vec<_> = seen
                .map(|o| option(&o.option_id, &o.label, o.sites.unwrap_or(1)))
                .collect();
            (options, StandardState::default(), None)
        }
        FindingKind::ConventionObserved(k) => {
            let followed = k.checked_places.map(|n| n.saturating_sub(k.other_places));
            let mut way = option(
                &k.convention_option_id,
                &k.convention_label,
                followed.unwrap_or(1).max(1),
            );
            if !f.path.is_empty() {
                way.places.push(CensusPlace {
                    path: f.path.clone(),
                    line: f.line,
                    text: f.snippet.clone(),
                    checked: f.located,
                    ..CensusPlace::default()
                });
            }
            let standard = StandardState {
                option_id: Some(k.convention_option_id.clone()),
                source: k.standard_source.unwrap_or(StandardSource::Observed),
                differs_from_default: k.differs_from_default.clone(),
                ..StandardState::default()
            };
            let others = option(NOT_NAMED, "", k.other_places);
            (vec![way, others], standard, k.checked_places)
        }
        FindingKind::Deviation(k) => {
            let id = k.convention_option_id.clone()?;
            let way = option(&id, &k.convention_label, k.following_sites.unwrap_or(1));
            let standard = StandardState {
                option_id: Some(id),
                source: k.standard_source.unwrap_or(StandardSource::Observed),
                differs_from_default: k.differs_from_default.clone(),
                ..StandardState::default()
            };
            (vec![way], standard, None)
        }
        _ => return None,
    };
    Some(RuleConvention {
        repo: f.repo.clone(),
        rule_id: f.rule_id.clone(),
        observed_option_id: standard
            .option_id
            .clone()
            .filter(|_| standard.source == StandardSource::Observed),
        assessed_places: places,
        options,
        standard,
        ..RuleConvention::default()
    })
}
