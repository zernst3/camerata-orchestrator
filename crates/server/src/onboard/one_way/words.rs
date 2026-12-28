//! What the rows of a rule say after a rescan.

use camerata_api_types::audit::{FindingKind, ObservedOptionUsage, RuleConvention, StandardSource};

use crate::ai_audit::{no_convention_findings, RuleRecommendation, JUDGED_TO_FOLLOW};
use crate::conventions::{self, OtherPlaces};
use crate::onboard::Finding;

/// The sentence of a place that stood for a departure from a way the code does not follow any more.
const NO_SINGLE_WAY: &str = "The code has no single way for this.";
/// What a row about no single way says of the places, and what is true where some are listed.
const ONE_ROW_INSTEAD: &str =
    "One informational row is reported instead of per-site violations — adopting one option is \
     the decision to make; future drift then becomes an enforceable deviation.";
const PLACES_BESIDE: &str =
    "Places that a rescan found or kept are listed on their own. Adopting one option is the \
     decision to make.";

/// The start of a sentence about the whole code, and the same about the files read again.
const WHOLE_AND_PART: [(&str, &str); 4] = [
    ("The app uses ", "The code read again uses "),
    ("The codebase ", "The code read again "),
    ("Part of the codebase ", "Part of the code read again "),
    (": the codebase is ", ": the code read again is "),
];

/// [`JUDGED_TO_FOLLOW`] of the files read again.
const PART_WAS_JUDGED: &str = "The code read again was judged to follow ";

/// Whether `f` says that the code was judged to follow a way: the one row for the whole app.
pub(super) fn says_it_was_judged(f: &Finding) -> bool {
    f.detail.contains(JUDGED_TO_FOLLOW) || f.detail.contains(PART_WAS_JUDGED)
}

/// `f`, a row about the way of a rule that only notes it, has the words of such a rule. A kept row
/// that has them already keeps its counts, which are those of its own inspection.
pub(super) fn only_note(f: &mut Finding, all: &RuleConvention) {
    let has_counts_of_its_own = matches!(f.kind, Some(FindingKind::NoConvention(_)));
    if has_counts_of_its_own && f.detail.contains(crate::note_only::NOTE) {
        return;
    }
    let rule = std::collections::HashSet::from([all.rule_id.to_ascii_uppercase()]);
    crate::note_only::word_notes(std::slice::from_mut(f), &rule);
}

/// `f`, the row of a place, names no way as the one most of the code follows. `all` has every way
/// it may name. The place, its code and its key stay.
pub(super) fn say_no_single_way(f: &mut Finding, all: &RuleConvention) {
    if replace_the_way(f, all, NO_SINGLE_WAY) {
        f.kind = None;
        f.evaluated_option_id = None;
    }
}

/// `f`, the row of a place, names the way of `all` as far as the counts of `all` go. A row that
/// names no way as the one of the code says nothing new.
pub(super) fn say_the_way_of(f: &mut Finding, all: &RuleConvention) {
    let way = conventions::usable_standard(all).filter(|_| {
        matches!(
            all.standard.source,
            StandardSource::Observed | StandardSource::MostCommon
        )
    });
    if let Some(way) = way {
        replace_the_way(f, all, &conventions::way_sentence(all, &way.label));
    }
}

/// `f`, the row of a place that departs, names the standard of `all`, whoever set it.
pub(super) fn name_the_way_of(f: &mut Finding, all: &RuleConvention) {
    if let Some(way) = conventions::usable_standard(all) {
        let is = conventions::way_sentence(all, &way.label);
        if !replace_the_way(f, all, &is) && conventions::is_engine_departure(f) {
            f.detail = f.detail.replace(NO_SINGLE_WAY, &is);
        }
    }
}

/// Put `is` in place of the sentence that names a way of `all`. Whether there was one.
fn replace_the_way(f: &mut Finding, all: &RuleConvention, is: &str) -> bool {
    if !conventions::is_engine_departure(f) {
        return false;
    }
    let labels = all.options.iter().map(|o| &o.label);
    let was = labels
        .flat_map(|label| conventions::way_sentences(label))
        .find(|was| f.detail.contains(was));
    if let Some(was) = &was {
        f.detail = f.detail.replace(was, is);
    }
    was.is_some()
}

/// `f`, a kept row of places that nobody listed, says whose count it is.
pub(super) fn the_rest_was_counted_earlier(f: &mut Finding) {
    if f.path.is_empty() && conventions::is_engine_departure(f) {
        conventions::say_the_rest_was_counted_earlier(f);
    }
}

/// `f`, a kept row about no single way, names the inspection its counts are from. The counts are
/// part of the key a decision hangs on, so they stay.
pub(super) fn counted_in_its_own_inspection(f: &mut Finding) {
    if !matches!(f.kind, Some(FindingKind::NoConvention(_))) || f.detail.contains(COUNTED_IN) {
        return;
    }
    let from = f.captures.get(crate::report_export::CARRIED_FROM_CAPTURE);
    let which = match from.filter(|from| *from != crate::scan_cache::CARRIED_FROM_UNKNOWN) {
        Some(sha) => format!(
            "the inspection of commit {}",
            sha.chars().take(7).collect::<String>()
        ),
        None => "an earlier inspection".to_string(),
    };
    f.detail = format!("{} {COUNTED_IN}{which}.", f.detail.trim_end());
}

const COUNTED_IN: &str = "Counted in ";

/// Whether `f` says something of the files that rescans read, and not of the repository.
pub(super) fn speaks_of_the_files_read_again(f: &Finding) -> bool {
    f.detail.contains("ode read again ")
}

/// The rest of the places, which nobody listed, is one row that names no file. When the files read
/// again have as many as the others, the two rows would be one text: this one says where it is.
pub(super) fn tell_the_rest_apart(fresh: &mut [Finding], earlier: &[Finding], rule: &str) {
    for f in fresh.iter_mut() {
        let is_a_rest = f.path.is_empty()
            && f.rule_id.eq_ignore_ascii_case(rule)
            && conventions::is_engine_departure(f);
        if is_a_rest && earlier.iter().any(|e| e.snippet == f.snippet) {
            f.snippet.push_str(" They are in the files read again.");
        }
    }
}

/// The row of a rule whose code follows no single way now. It had one before, unless the standard was
/// only the rule's default or the project's choice.
pub(super) fn no_single_way_row(earlier: &RuleConvention, all: &RuleConvention) -> Finding {
    let in_use = all.options.iter().filter(|o| o.count.unwrap_or(0) > 0);
    let observed_options: Vec<ObservedOptionUsage> = in_use
        .map(|o| ObservedOptionUsage {
            option_id: o.option_id.clone(),
            label: o.label.clone(),
            // A number that can be too high is nobody's count of today.
            sites: o.count.filter(|_| !all.counted_earlier),
        })
        .collect();
    let way = earlier.standard.option_id.as_deref();
    let label = earlier
        .options
        .iter()
        .find(|o| Some(o.option_id.as_str()) == way)
        .map_or("", |o| o.label.as_str());
    let was_followed = earlier.standard.source == StandardSource::Observed;
    let was = if !was_followed {
        String::new()
    } else if all.read_again_only {
        format!("Most of the code read again followed \"{label}\" in an earlier rescan.")
    } else {
        format!("Most of the code followed \"{label}\" in the earlier inspection.")
    };
    let now = match all.assessed_places {
        places if !was_followed => how_the_places_are_split(all, places),
        Some(places) if !all.counted_earlier => format!(
            "With the files that changed since, less than two thirds of the {places} places \
             checked do."
        ),
        Some(_) => "With the files that changed since, less than two thirds of the places \
                    counted do."
            .to_string(),
        None => "The files that changed since do it another way.".to_string(),
    };
    let split = RuleRecommendation {
        repo: all.repo.clone(),
        rule_id: all.rule_id.clone(),
        recommendation_reasoning: format!("{was} {now}").trim().to_string(),
        applicable: true,
        no_convention: true,
        observed_options,
        assessed_sites: all.assessed_places,
        ..RuleRecommendation::default()
    };
    no_convention_findings(&all.repo, &[split])
        .pop()
        .unwrap_or_default()
}

/// What the counts of `all` say of a mix of ways. The first sentence is that of a full inspection.
fn how_the_places_are_split(all: &RuleConvention, places: Option<usize>) -> String {
    let in_use = || {
        all.options
            .iter()
            .filter_map(|o| o.count.filter(|n| *n > 0))
    };
    let most = in_use().max().unwrap_or(0);
    match places.filter(|_| !all.counted_earlier) {
        Some(places) if most * 3 < places * 2 => format!(
            "The {places} places checked are split between the options, and no option holds two \
             thirds of them."
        ),
        Some(places) if in_use().count() > 1 => {
            format!("The {places} places checked are split between the options.")
        }
        _ => "Not every place that was counted is known, so this rescan cannot say that the code \
              follows one way."
            .to_string(),
    }
}

/// The row about no single way does not say that no place is listed when one is.
pub(super) fn places_are_listed(f: &mut Finding) {
    if matches!(f.kind, Some(FindingKind::NoConvention(_))) {
        f.detail = f.detail.replace(ONE_ROW_INSTEAD, PLACES_BESIDE);
    }
}

/// `f` says that the code follows the way of `all`: it gives the counts of `all`. `before` is the
/// record that the row was written from, when there is one.
pub(super) fn say_the_counts(
    f: &mut Finding,
    before: Option<&RuleConvention>,
    all: &RuleConvention,
) {
    let Some(FindingKind::ConventionObserved(kind)) = &mut f.kind else {
        return;
    };
    let way = &kind.convention_option_id;
    let Some(option) = all.options.iter().find(|o| &o.option_id == way) else {
        return;
    };
    let named = OtherPlaces::beside(all, option);
    let followed = option.count.unwrap_or(0);
    let others = match all.assessed_places {
        Some(places) => places
            .saturating_sub(conventions::places_counted_beyond(all))
            .saturating_sub(followed),
        None => named.total(),
    };
    let was_followed = kind
        .checked_places
        .map_or(0, |n| n.saturating_sub(kind.other_places));
    let same = (was_followed, kind.other_places, kind.open_places)
        == (followed, others, named.open())
        && !all.counted_earlier;
    let nobody_counted = kind.checked_places.is_none() && before.is_none();
    if same || (nobody_counted && others + named.open() == 0) {
        return;
    }
    // Nobody counted the earlier places, so nobody can say that fewer follow the way.
    let at_least = if all.assessed_places.is_some() {
        followed
    } else {
        followed.max(others + named.open() + 1)
    };
    let checked = kind.checked_places;
    let label = kind.convention_label.clone();
    kind.checked_places = all
        .assessed_places
        .filter(|_| !all.counted_earlier)
        .map(|_| followed + others);
    kind.other_places = others;
    kind.open_places = named.open();
    let way = way.clone();
    conventions::say_what_is_followed(f, all, &label, (at_least, others + named.open()));
    if let Some(checked) = checked {
        let count = |follow: usize, all: usize| {
            format!("{follow} of the {all} places checked follow \"{label}\".")
        };
        let is = if all.counted_earlier {
            String::new()
        } else {
            count(followed, followed + others)
        };
        f.detail = f.detail.replace(&count(was_followed, checked), &is);
    }
    let old = before.and_then(|c| {
        let o = c.options.iter().find(|o| o.option_id == way)?;
        Some(OtherPlaces::beside(c, o).sentences())
    });
    for sentence in old.into_iter().flatten() {
        f.detail = f.detail.replace(&sentence, "");
    }
    f.detail = f.detail.split_whitespace().collect::<Vec<_>>().join(" ");
    for sentence in named.sentences() {
        f.detail = format!("{} {sentence}", f.detail);
    }
}

/// `f`, a row about the way of the files read again, speaks of the whole code until all of it is put
/// together ([`only_of_the_files_read_again`]).
pub(super) fn of_the_whole(f: &mut Finding) {
    f.detail = f.detail.replacen(PART_WAS_JUDGED, JUDGED_TO_FOLLOW, 1);
    if conventions::is_info_kind(f) {
        for (whole, part) in WHOLE_AND_PART {
            f.detail = f.detail.replace(part, whole);
        }
    }
}

/// `f` speaks of the files read again, which is all that is known: nobody recorded whether the
/// other files do it the same way.
pub(super) fn only_of_the_files_read_again(f: &mut Finding) {
    f.detail = f.detail.replacen(JUDGED_TO_FOLLOW, PART_WAS_JUDGED, 1);
    if conventions::is_info_kind(f) {
        for (whole, part) in WHOLE_AND_PART {
            f.detail = f.detail.replace(whole, part);
        }
    } else if conventions::is_engine_departure(f) {
        f.detail = f.detail.replace(
            "Most of the code follows ",
            "Most of the code read again follows ",
        );
    }
}
