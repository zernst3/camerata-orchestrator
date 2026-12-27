//! Ways that a rule calls always wrong, after a rescan. A full inspection reports them in one of two
//! forms: one row for the whole app when the wrong way is what the app does, and a row for each
//! place otherwise. When the files read again change which of the two it is, the rows change with it.
//! A place never loses its row in between.

use camerata_api_types::audit::{OptionCensus, RuleConvention};
use camerata_rules::{Rule, RuleSet};

use super::{is_of, words, Rows};
use crate::conventions;
use crate::onboard::{Finding, RuleOptionView};

/// The two halves of what is known of a rule, for [`rows_of_wrong_ways`].
pub(super) struct Halves<'a> {
    /// The record of the earlier inspection as it was.
    pub before: Option<&'a RuleConvention>,
    /// The same without the places of the files that changed or are gone.
    pub kept: &'a RuleConvention,
    /// The record of the files read again.
    pub now: Option<&'a RuleConvention>,
}

/// Take from the rule's file what a record from before these fields does not say.
pub(super) fn as_the_rule_says(c: &mut RuleConvention, rule: Option<&Rule>) {
    if let Some(rule) = rule {
        c.note_only = rule.note_only;
        c.wrong_way_severity = crate::rated_text::wrong_way_severity(rule);
    }
}

/// Whether `way` is what the code of `c` does.
fn is_the_way_of(c: &RuleConvention, way: &str) -> bool {
    [&c.standard.option_id, &c.observed_option_id]
        .into_iter()
        .any(|id| id.as_deref() == Some(way))
}

/// Give the wrong ways of `all`, the repository as it is now, their rows.
pub(super) fn rows_of_wrong_ways(
    corpus: Option<&RuleSet>,
    all: &RuleConvention,
    halves: &Halves<'_>,
    rows: &mut Rows<'_>,
) {
    if all.note_only {
        return;
    }
    let rule = corpus.and_then(|c| c.get_by_id(&all.rule_id));
    let severity_then = halves.before.map(|c| &c.wrong_way_severity);
    if severity_then.is_some_and(|then| *then != all.wrong_way_severity) {
        for f in rows.earlier_mut().filter(|f| is_of(f, &all.rule_id)) {
            conventions::make_wrong(f, all);
        }
    }
    // Saved before such a place was a fault with a severity of its own.
    let is_older = halves
        .before
        .is_some_and(|c| c.wrong_way_severity.is_none() && all.wrong_way_severity.is_some());
    let in_use = all.options.iter().filter(|o| o.count.unwrap_or(0) > 0);
    for o in in_use.filter(|o| conventions::is_wrong_way(all, o)) {
        let way = o.option_id.as_str();
        if is_the_way_of(all, way) {
            one_row_for_the_app(rule, all, o, halves, rows);
            continue;
        }
        let was_the_way = halves.before.is_some_and(|c| is_the_way_of(c, way));
        let had_no_rows = is_older
            && halves
                .before
                .is_some_and(|c| conventions::usable_standard(c).is_none());
        let is_the_way_now = halves.now.is_some_and(|c| is_the_way_of(c, way));
        let from_kept = (was_the_way || had_no_rows).then_some(halves.kept);
        let from_now = halves.now.filter(|_| is_the_way_now);
        if from_kept.is_some() || from_now.is_some() {
            rows.drop_rows_for_the_app(&all.rule_id, way);
            a_row_for_each_place(rule, all, way, [from_kept, from_now], rows);
        }
    }
}

/// Whether `f` is the engine's row that says for the whole app that it takes the wrong way `way`.
pub(super) fn is_row_for_the_app(f: &Finding, way: &str) -> bool {
    f.evaluated_option_id.as_deref() == Some(way)
        && !conventions::is_engine_departure(f)
        && !conventions::is_finder_row(f)
        && words::says_it_was_judged(f)
}

/// "N of the M places checked follow it", as a full inspection says it of `c`.
fn counted(c: &RuleConvention, o: &OptionCensus) -> Option<String> {
    let count = c
        .options
        .iter()
        .find(|x| x.option_id == o.option_id)?
        .count?;
    let places = c.assessed_places?;
    let checked = places - conventions::places_counted_beyond(c).min(places);
    Some(format!(
        "{count} of the {checked} places checked follow \"{}\".",
        o.label
    ))
}

/// The app takes the wrong way `o`: one row says so, with the counts of `all`.
fn one_row_for_the_app(
    rule: Option<&Rule>,
    all: &RuleConvention,
    o: &OptionCensus,
    halves: &Halves<'_>,
    rows: &mut Rows<'_>,
) {
    let way = o.option_id.as_str();
    let is_said = |f: &Finding| is_of(f, &all.rule_id) && is_row_for_the_app(f, way);
    let is = counted(all, o)
        .filter(|_| !all.counted_earlier)
        .unwrap_or_else(|| conventions::way_sentence(all, &o.label));
    if rows.earlier().any(is_said) {
        rows.fresh.retain(|f| !is_said(f));
        let was = halves.before.and_then(|c| {
            let earlier = conventions::way_sentence(c, &o.label);
            Some([counted(c, o)?, earlier])
        });
        for f in rows.earlier_mut().filter(|f| is_said(f)) {
            for was in was.iter().flatten() {
                f.detail = f.detail.replace(was, &is);
            }
        }
        return;
    }
    // The file that stood for the way changed or is gone, or the row counts the files read again.
    rows.fresh.retain(|f| !is_said(f));
    let place = o.places.iter().find(|p| p.checked);
    let evidence = place.map(|p| format!("{}:{}", p.path.trim_start_matches("./"), p.line));
    let view = view_of(rule, o);
    let row = crate::ai_audit::wrong_way_of_the_app(
        &all.repo,
        &all.rule_id,
        &view,
        &is,
        evidence.as_deref(),
    );
    let here: Vec<Finding> = rows.all().cloned().collect();
    let row = row.and_then(|row| conventions::row_for_the_app(row, all, &here));
    rows.fresh.extend(row);
}

fn view_of(rule: Option<&Rule>, o: &OptionCensus) -> RuleOptionView {
    let written = rule.and_then(|r| r.options.iter().find(|x| x.id == o.option_id));
    RuleOptionView {
        id: o.option_id.clone(),
        label: o.label.clone(),
        directive: written.map_or_else(String::new, |x| x.directive.clone()),
        why: written.map_or_else(String::new, |x| x.why.clone()),
        violates: true,
    }
}

/// The app does not take the wrong way `way` any more, or never did, and it was one row in `parts`:
/// each of their places has a row now, unless one tells of it already.
fn a_row_for_each_place(
    rule: Option<&Rule>,
    all: &RuleConvention,
    way: &str,
    parts: [Option<&RuleConvention>; 2],
    rows: &mut Rows<'_>,
) {
    let mut part = all.clone();
    part.observed_option_id = None;
    for o in part.options.iter_mut().filter(|o| o.option_id == way) {
        let of_the_way = || {
            let options = parts.iter().flatten().flat_map(|c| &c.options);
            options.filter(|o| o.option_id == way)
        };
        o.count = Some(of_the_way().map(|o| o.count.unwrap_or(0)).sum());
        o.places = of_the_way().flat_map(|o| o.places.clone()).collect();
    }
    conventions::give_way(rows.fresh, &part);
    // What the rows were judged by speaks of an app that took the wrong way. While one says so, no
    // place gets a row of its own, also not when a reviewer rules later.
    let judged_by = conventions::usable_standard(all).map(|o| o.option_id.clone());
    let of_the_rule = rows.all_mut().filter(|f| is_of(f, &all.rule_id));
    for f in of_the_rule.filter(|f| f.evaluated_option_id.as_deref() == Some(way)) {
        f.evaluated_option_id.clone_from(&judged_by);
    }
    let here: Vec<Finding> = rows.all().cloned().collect();
    let place_of = |f: &Finding| {
        let (option, _) = conventions::place_capture(f)?;
        Some((option.to_string(), f.path.clone(), f.line))
    };
    let told: Vec<_> = here
        .iter()
        .filter(|f| is_of(f, &all.rule_id))
        .filter_map(place_of)
        .collect();
    let mut made = conventions::departure_rows(&part, &here);
    made.retain(|f| {
        let place = place_of(f);
        conventions::is_wrong_way_row(f)
            && place.as_ref().is_some_and(|(option, _, _)| option == way)
            && !place.is_some_and(|place| told.contains(&place))
    });
    let title = rule.map_or("", |r| r.title.as_str());
    let label = part.options.iter().find(|o| o.option_id == way);
    let label = label.map_or("", |o| o.label.as_str());
    let held = conventions::held_place_rows(&part, &here, title);
    let held = held.into_iter().filter(|(of, _)| of == label);
    rows.fresh.extend(made);
    rows.fresh.extend(held.map(|(_, f)| f));
}
