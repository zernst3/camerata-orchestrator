//! Ways that a rule calls always wrong, after a rescan. A full inspection reports them in one of two
//! forms: one row for the whole app when the wrong way is what the app does, and a row for each
//! place otherwise. When the files read again change which of the two it is, the rows change with it.
//! A place never loses its row in between.

use camerata_api_types::audit::{OptionCensus, RuleConvention, StandardState};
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
    drop_rows_of_mended_ways(all, rows);
    if all.note_only {
        return;
    }
    let rule = corpus.and_then(|c| c.get_by_id(&all.rule_id));
    let severity_then = halves.before.map(|c| &c.wrong_way_severity);
    if severity_then.is_some_and(|then| *then != all.wrong_way_severity) {
        for f in rows.earlier_mut().filter(|f| is_of(f, &all.rule_id)) {
            conventions::make_wrong(f, all);
            if conventions::is_wrong_way_row(f) {
                // The note of an earlier cap speaks of the severity of then.
                f.calibration_rationale = None;
                *f = rated(vec![std::mem::take(f)]).remove(0);
            }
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
            one_row_and_none_for_its_places(all, o, rows);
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

/// `rows`, which a rescan makes, with the severity that a full inspection gives them: the floors and the
/// ceilings of the wording, and the one of a test file.
pub(super) fn rated(rows: Vec<Finding>) -> Vec<Finding> {
    crate::ai_audit::apply_severity_ceiling_rules(
        crate::ai_audit::apply_severity_calibration_rules(rows),
    )
}

/// Take away the row for the whole app of each way that has no place any more. When it names no file,
/// no change of a file takes it along.
pub(super) fn drop_rows_of_mended_ways(all: &RuleConvention, rows: &mut Rows<'_>) {
    for o in all.options.iter().filter(|o| o.count == Some(0)) {
        rows.drop_rows_for_the_app(&all.rule_id, &o.option_id);
    }
}

/// When one row says for the whole app that it takes the wrong way `o`, its places have none of their
/// own. A file read again can have some, because the file alone does not follow that way.
fn one_row_and_none_for_its_places(all: &RuleConvention, o: &OptionCensus, rows: &mut Rows<'_>) {
    let way = o.option_id.as_str();
    if !(rows.all()).any(|f| is_of(f, &all.rule_id) && is_row_for_the_app(f, way)) {
        return;
    }
    let mut on_its_own = all.clone();
    on_its_own.observed_option_id = None;
    on_its_own.standard = StandardState::default();
    let questions: Vec<Finding> = conventions::held_place_rows(&on_its_own, &[], "")
        .into_iter()
        .filter(|(label, _)| *label == o.label)
        .map(|(_, f)| f)
        .collect();
    let is_its_place = |f: &Finding| {
        let is_row = is_of(f, &all.rule_id)
            && conventions::is_wrong_way_row(f)
            && conventions::place_capture(f).is_some_and(|(option, _)| option == way);
        let is_question = questions.iter().any(|q| {
            (&q.rule_id, &q.path, q.line, &q.snippet) == (&f.rule_id, &f.path, f.line, &f.snippet)
        });
        is_row || is_question
    };
    rows.fresh.retain(|f| !is_its_place(f));
    rows.kept.retain(|f| !is_its_place(f));
    rows.about_the_repo.retain(|f| !is_its_place(f));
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
    let views: Vec<RuleOptionView> = all.options.iter().map(|o| view_of(rule, o)).collect();
    let row = crate::ai_audit::wrong_way_of_the_app(
        &all.repo,
        &all.rule_id,
        &views,
        &view_of(rule, o),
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
        violates: o.violates,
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
    // A row without a file tells of places that nobody listed, and never of a place given here.
    let told: Vec<_> = here
        .iter()
        .filter(|f| is_of(f, &all.rule_id) && !f.path.is_empty())
        .filter_map(place_of)
        .collect();
    let mut made = conventions::departure_rows(&part, &here);
    made.retain(|f| {
        let place = place_of(f);
        conventions::is_wrong_way_row(f)
            && place.as_ref().is_some_and(|(option, _, _)| option == way)
            && !place.is_some_and(|place| told.contains(&place))
    });
    one_row_for_the_rest(&all.rule_id, way, parts.map(|p| p.is_some()), &made, rows);
    let title = rule.map_or("", |r| r.title.as_str());
    let label = part.options.iter().find(|o| o.option_id == way);
    let label = label.map_or("", |o| o.label.as_str());
    let held = conventions::held_place_rows(&part, &here, title);
    let held = held.into_iter().filter(|(of, _)| of == label);
    made.extend(held.map(|(_, f)| f));
    rows.fresh.extend(rated(made));
}

/// The row in `made` about the places that nobody listed counts those of the kept files, of the files
/// read again or of both (`counts`). An older row about the same places goes, and one about the
/// others says where they are.
fn one_row_for_the_rest(
    rule: &str,
    way: &str,
    counts: [bool; 2],
    made: &[Finding],
    rows: &mut Rows<'_>,
) {
    let is_the_rest = |f: &Finding| {
        f.path.is_empty()
            && is_of(f, rule)
            && conventions::is_wrong_way_row(f)
            && conventions::place_capture(f).is_some_and(|(option, _)| option == way)
    };
    if !made.iter().any(is_the_rest) {
        return;
    }
    let [of_the_kept, of_those_read_again] = counts;
    if of_the_kept {
        rows.kept.retain(|f| !is_the_rest(f));
        rows.about_the_repo.retain(|f| !is_the_rest(f));
    }
    if of_those_read_again {
        rows.fresh.retain(|f| !is_the_rest(f));
    }
    words::tell_the_rest_apart(rows.fresh, made, rule);
}
