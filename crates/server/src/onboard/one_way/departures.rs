//! The places that depart from the way of the repository, where the rows of the two halves were made
//! for another one.

use camerata_api_types::audit::{OptionCensus, RuleConvention};
use camerata_rules::RuleSet;

use super::{is_of, words, wrong_ways, Rows};
use crate::conventions;
use crate::onboard::Finding;

/// The rows and the questions that the standard of `part` asks for beside `rows`, as a full
/// inspection makes them: a place that uses another accepted way of a rule that describes a choice has
/// none while nobody chose the standard.
fn asked_for(corpus: Option<&RuleSet>, part: &RuleConvention, rows: &[Finding]) -> Vec<Finding> {
    let rule = corpus.and_then(|c| c.get_by_id(&part.rule_id));
    let title = rule.map_or("", |r| r.title.as_str());
    let mut made = conventions::departure_rows(part, rows);
    made.retain(|f| !is_right_for_a_choice(corpus, part, f));
    let held = conventions::held_place_rows(part, rows, title);
    made.extend(held.into_iter().map(|(_, f)| f));
    wrong_ways::rated(made)
}

/// Whether the place of `f` only differs from a standard that nobody chose, under a rule that
/// describes a choice.
fn is_right_for_a_choice(corpus: Option<&RuleSet>, c: &RuleConvention, f: &Finding) -> bool {
    let rule = corpus.and_then(|corpus| corpus.get_by_id(&c.rule_id));
    rule.is_some_and(crate::choice_rules::is_choice) && conventions::only_differs_from_default(c, f)
}

/// Make the departure rows of the files read again for the way of the whole repository (`all`),
/// where their own count (`now`) said another one.
pub(super) fn of_the_files_read_again(
    corpus: Option<&RuleSet>,
    all: &RuleConvention,
    now: &RuleConvention,
    fresh: &mut Vec<Finding>,
) {
    let same = now.standard.option_id == all.standard.option_id
        && now.standard.source == all.standard.source;
    if same {
        return;
    }
    let mut part = RuleConvention {
        standard: all.standard.clone(),
        judged_option_id: all.judged_option_id.clone(),
        default_option_id: all.default_option_id.clone(),
        ..now.clone()
    };
    for o in &all.options {
        if !part.options.iter().any(|p| p.option_id == o.option_id) {
            part.options.push(OptionCensus {
                count: Some(0),
                places: Vec::new(),
                ..o.clone()
            });
        }
    }
    // The app takes a wrong way: nothing departs from that, and the wrong places keep their rows until
    // it is known that one row tells of all of them.
    let only_questions = conventions::usable_standard(all).is_none();
    fresh.retain(|f| {
        let is_departure = is_of(f, &all.rule_id) && conventions::is_engine_departure(f);
        !is_departure || (only_questions && conventions::is_wrong_way_row(f))
    });
    let mut made = asked_for(corpus, &part, fresh);
    made.retain(|f| !(only_questions && conventions::is_engine_departure(f)));
    fresh.extend(made);
}

/// The repository goes by another standard than before (`all`), so the places of the files that did not
/// change (`kept`) are measured by it: one that follows it is no departure any more, one that departs
/// from it names it, and one that had no row because it followed the way of before gets one.
pub(super) fn of_the_files_that_stayed(
    corpus: Option<&RuleSet>,
    all: &RuleConvention,
    kept: &RuleConvention,
    way_before: Option<&str>,
    rows: &mut Rows<'_>,
) {
    let rule = &all.rule_id;
    if let Some(standard) = conventions::usable_standard(all) {
        measure_the_kept_rows(corpus, all, &standard.option_id, way_before, rows);
    }
    let part = RuleConvention {
        options: all
            .options
            .iter()
            .map(|o| {
                let kept = kept.options.iter().find(|k| k.option_id == o.option_id);
                OptionCensus {
                    count: Some(kept.and_then(|k| k.count).unwrap_or(0)),
                    places: kept.map(|k| k.places.clone()).unwrap_or_default(),
                    ..o.clone()
                }
            })
            .collect(),
        ..all.clone()
    };
    let there: Vec<Finding> = rows.earlier().cloned().collect();
    let place_of = |f: &Finding| {
        let (option, _) = conventions::place_capture(f)?;
        Some((option.to_string(), f.path.clone(), f.line))
    };
    let of_the_rule = there.iter().filter(|f| is_of(f, rule));
    let told: Vec<_> = of_the_rule.filter_map(place_of).collect();
    let mut made = asked_for(corpus, &part, &there);
    made.retain(|f| {
        let is_told = place_of(f).is_some_and(|place| told.contains(&place));
        !conventions::is_wrong_way_row(f) && !is_told
    });
    words::tell_the_rest_apart(rows.fresh, &made, rule);
    rows.fresh.extend(made);
}

/// The rows that are there already: those that the new `standard` has no use for go, and the others
/// name it.
fn measure_the_kept_rows(
    corpus: Option<&RuleSet>,
    all: &RuleConvention,
    standard: &str,
    way_before: Option<&str>,
    rows: &mut Rows<'_>,
) {
    let rule = &all.rule_id;
    rows.drop_places_of(rule, standard);
    let goes = |f: &Finding| {
        is_of(f, rule)
            && conventions::is_engine_departure(f)
            && is_right_for_a_choice(corpus, all, f)
    };
    rows.kept.retain(|f| !goes(f));
    rows.about_the_repo.retain(|f| !goes(f));
    let Some(way_before) = way_before else {
        return;
    };
    for f in rows.earlier_mut().filter(|f| is_of(f, rule)) {
        words::name_the_way_of(f, all);
        // The row for the whole app is told apart by the way it was judged by, and goes later.
        let was_judged_by_it = f.evaluated_option_id.as_deref() == Some(way_before);
        if was_judged_by_it && !wrong_ways::is_row_for_the_app(f, way_before) {
            f.evaluated_option_id = Some(standard.to_string());
        }
    }
}
