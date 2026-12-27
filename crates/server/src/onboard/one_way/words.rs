//! What the rows of a rule say after a rescan.

use camerata_api_types::audit::{FindingKind, ObservedOptionUsage, RuleConvention, StandardSource};

use crate::ai_audit::{no_convention_findings, RuleRecommendation};
use crate::conventions::{self, followed_sentence, standard_sentence, OtherPlaces};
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

/// `f`, the row of a place, names no way as the one most of the code follows. `was` are the
/// records whose way it may name. The place, its code and its key stay.
pub(super) fn say_no_single_way<'c>(
    f: &mut Finding,
    was: impl Iterator<Item = &'c RuleConvention>,
) {
    if !conventions::is_engine_departure(f) {
        return;
    }
    let mut changed = false;
    for c in was {
        for o in &c.options {
            for source in [StandardSource::Observed, StandardSource::MostCommon] {
                let said = standard_sentence(&o.label, source);
                if f.detail.contains(&said) {
                    f.detail = f.detail.replace(&said, NO_SINGLE_WAY);
                    changed = true;
                }
            }
        }
    }
    if changed {
        f.kind = None;
        f.evaluated_option_id = None;
    }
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

/// The row of a rule that had one way before and has none now.
pub(super) fn no_single_way_row(earlier: &RuleConvention, all: &RuleConvention) -> Finding {
    let in_use = all.options.iter().filter(|o| o.count.unwrap_or(0) > 0);
    let observed_options: Vec<ObservedOptionUsage> = in_use
        .map(|o| ObservedOptionUsage {
            option_id: o.option_id.clone(),
            label: o.label.clone(),
            sites: o.count,
        })
        .collect();
    let way = earlier.standard.option_id.as_deref();
    let label = earlier
        .options
        .iter()
        .find(|o| Some(o.option_id.as_str()) == way)
        .map_or("", |o| o.label.as_str());
    let split = RuleRecommendation {
        repo: all.repo.clone(),
        rule_id: all.rule_id.clone(),
        recommendation_reasoning: format!(
            "Most of the code followed \"{label}\" in the earlier inspection. With the files that \
             changed since, less than two thirds of the {} places checked do.",
            all.assessed_places.unwrap_or(0)
        ),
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
        Some(places) => places.saturating_sub(followed),
        None => named.total(),
    };
    let was_followed = kind
        .checked_places
        .map_or(0, |n| n.saturating_sub(kind.other_places));
    let same = (was_followed, kind.other_places) == (followed, others);
    if same || (kind.checked_places.is_none() && others == 0) {
        return;
    }
    let label = &kind.convention_label;
    // Nobody counted the earlier places, so nobody can say that fewer follow the way.
    let at_least = if all.assessed_places.is_some() {
        followed
    } else {
        followed.max(others + 1)
    };
    let was = followed_sentence(label, &f.rule_id, was_followed, kind.other_places);
    let is = followed_sentence(label, &f.rule_id, at_least, others);
    f.detail = f.detail.replace(&was, &is);
    if let Some(checked) = kind.checked_places {
        let count =
            |follow: usize, all: usize| format!("{follow} of the {all} places checked follow");
        f.detail = f.detail.replace(
            &count(was_followed, checked),
            &count(followed, followed + others),
        );
    }
    let old = before.and_then(|c| {
        let o = c.options.iter().find(|o| &o.option_id == way)?;
        Some(OtherPlaces::beside(c, o).sentences())
    });
    for sentence in old.into_iter().flatten() {
        f.detail = f.detail.replace(&sentence, "");
    }
    f.detail = f.detail.split_whitespace().collect::<Vec<_>>().join(" ");
    for sentence in named.sentences() {
        f.detail = format!("{} {sentence}", f.detail);
    }
    kind.checked_places = all.assessed_places.map(|_| followed + others);
    kind.other_places = others;
}

/// `f` speaks of the files read again, which is all that is known: nobody recorded whether the
/// other files do it the same way.
pub(super) fn only_of_the_files_read_again(f: &mut Finding) {
    if conventions::is_info_kind(f) {
        for (whole, part) in [
            ("The codebase ", "The code read again "),
            ("Part of the codebase ", "Part of the code read again "),
            (": the codebase is ", ": the code read again is "),
        ] {
            f.detail = f.detail.replace(whole, part);
        }
    } else if conventions::is_engine_departure(f) {
        f.detail = f.detail.replace(
            "Most of the code follows ",
            "Most of the code read again follows ",
        );
    }
}
