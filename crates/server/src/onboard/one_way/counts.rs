//! The counts behind the story: which places are left of the earlier inspection, and what they
//! come to with those of the files read again.

use std::collections::HashSet;

use camerata_api_types::audit::{
    CensusPlace, FindingKind, OptionCensus, Proposal, ProposalBasis, RuleConvention,
    StandardSource, StandardState,
};

use camerata_rules::{Rule, RuleKind, RuleSet};

use crate::conventions;
use crate::onboard::Finding;

use super::words::speaks_of_the_files_read_again;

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

/// Whether more places were counted than are listed.
pub(super) fn has_unlisted_places(c: &RuleConvention) -> bool {
    c.options
        .iter()
        .any(|o| o.count.unwrap_or(0) > o.places.len())
}

/// Whether `a` and `b` count the same places of every way.
pub(super) fn are_the_same(a: &RuleConvention, b: &RuleConvention) -> bool {
    let counts = |c: &RuleConvention| -> std::collections::BTreeMap<String, usize> {
        let options = c.options.iter();
        options
            .filter_map(|o| Some((o.option_id.clone(), o.count.filter(|n| *n > 0)?)))
            .collect()
    };
    !b.counted_earlier && counts(a) == counts(b)
}

/// Whether all counted places of `c` use one way. That way is its standard then, as a full inspection
/// makes it. Not a way that the rule calls wrong.
///
/// Places that nobody listed are no obstacle: each was counted for that way or is gone. Only their
/// number is not known, so a listed place has to show that the way is still in use.
pub(super) fn one_way_is_left(c: &mut RuleConvention) -> bool {
    if c.standard.left_to_client {
        return false;
    }
    let mut in_use = c.options.iter().filter(|o| o.count.unwrap_or(0) > 0);
    let (Some(way), None) = (in_use.next(), in_use.next()) else {
        return false;
    };
    let is_known = !c.counted_earlier && !has_unlisted_places(c);
    if way.violates || !(is_known || way.places.iter().any(|p| p.checked)) {
        return false;
    }
    let id = way.option_id.clone();
    c.observed_option_id = Some(id.clone());
    c.standard = standard_of(c, id, StandardSource::Observed);
    true
}

/// Whether a rule goes by `s` only because no way held two thirds of the places: by the rule's default,
/// the project's choice or the most common way.
pub(super) fn is_a_fallback(s: &StandardState) -> bool {
    conventions::nobody_chose(s) || s.source == StandardSource::EarlierChoice
}

fn standard_of(c: &RuleConvention, id: String, source: StandardSource) -> StandardState {
    let default = c.default_option_id.as_ref().filter(|d| **d != id);
    let differs_from_default = default.map(|d| {
        let option = c.options.iter().find(|o| &o.option_id == d);
        option.map_or_else(|| d.clone(), |o| o.label.clone())
    });
    StandardState {
        option_id: Some(id),
        source,
        differs_from_default,
        ..StandardState::default()
    }
}

/// Whether `rule` has a correct answer of its own, which `c` goes by now that the code follows no
/// way: the project's choice, else the rule's default, else the way with the most places. A full
/// inspection says "no single way" of a pure decision only (`conventions_from_answers`).
pub(super) fn goes_by_its_own_answer(c: &mut RuleConvention, rule: Option<&Rule>) -> bool {
    let Some(rule) = rule.filter(|r| r.kind() != Some(RuleKind::Decision)) else {
        return false;
    };
    let default_then = std::mem::replace(&mut c.default_option_id, rule.default_option.clone());
    let chosen = c.judged_option_id.clone().filter(|j| {
        let is_an_option = rule.options.iter().any(|o| o.id == *j);
        is_an_option && Some(j) != default_then.as_ref()
    });
    let most_common = || {
        // A number that can be too high does not say which way has the most places.
        let counted = c.options.iter().filter(|_| !c.counted_earlier);
        counted
            .filter_map(|o| Some((o.count.filter(|n| *n > 0)?, &o.option_id)))
            .max_by_key(|(n, id)| (*n, std::cmp::Reverse(*id)))
            .map(|(_, id)| id.clone())
    };
    let (id, source) = match (chosen, &c.default_option_id) {
        (Some(id), default) if default.as_ref() != Some(&id) => (id, StandardSource::EarlierChoice),
        (_, Some(default)) => (default.clone(), StandardSource::RuleDefault),
        _ => match most_common() {
            Some(id) => (id, StandardSource::MostCommon),
            None => return false,
        },
    };
    // A record made from rows has the ways that the rows name.
    for o in &rule.options {
        if !c.options.iter().any(|known| known.option_id == o.id) {
            c.options.push(OptionCensus {
                option_id: o.id.clone(),
                label: o.label.clone(),
                violates: o.violates,
                count: Some(0),
                ..OptionCensus::default()
            });
        }
    }
    c.observed_option_id = None;
    c.standard = standard_of(c, id, source);
    true
}

/// Whether the rule of `c` describes a choice, nobody chose its standard and another way is in use. A
/// place that uses one is right then, so where no row says anything else the ways are said.
pub(super) fn is_a_mix_of_accepted_ways(c: &RuleConvention, corpus: Option<&RuleSet>) -> bool {
    let rule = corpus.and_then(|corpus| corpus.get_by_id(&c.rule_id));
    let standard = c.standard.option_id.as_ref();
    rule.is_some_and(crate::choice_rules::is_choice)
        && conventions::nobody_chose(&c.standard)
        && (c.options.iter()).any(|o| Some(&o.option_id) != standard && o.count.unwrap_or(0) > 0)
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
/// the row about the way, or else from a row of a place that departs from it. A row that speaks of
/// the repository comes before one that speaks of the files read again.
pub(super) fn from_rows<'r>(
    rows: impl Iterator<Item = &'r Finding> + Clone,
    rule: &str,
) -> Option<RuleConvention> {
    let of_the_rule = rows.filter(|f| f.rule_id.eq_ignore_ascii_case(rule));
    let is_way: [fn(&Finding) -> bool; 2] =
        [conventions::is_info_kind, conventions::is_engine_departure];
    let said_of = |read_again: bool| {
        is_way.into_iter().find_map(|is_way| {
            let mut rows = of_the_rule.clone();
            rows.find(|f| is_way(f) && speaks_of_the_files_read_again(f) == read_again)
        })
    };
    said_of(false).or_else(|| said_of(true)).and_then(from_row)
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
            // The files read again are few and known to be counted in full.
            let read = k.assessed_sites.zip(k.following_sites);
            match read.filter(|_| speaks_of_the_files_read_again(f)) {
                Some((places, following)) => {
                    let others = option(NOT_NAMED, "", places.saturating_sub(following));
                    (vec![way, others], standard, Some(places))
                }
                None => (vec![way], standard, None),
            }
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
        read_again_only: speaks_of_the_files_read_again(f),
        counted_earlier: f.detail.contains(" in the earlier inspection")
            || f.detail.contains(" in an earlier rescan"),
        options,
        standard,
        ..RuleConvention::default()
    })
}
