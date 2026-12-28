//! The way chosen for each rule after a rescan (#1839).

use camerata_api_types::audit::{CensusPlace, OptionCensus, StandardSource, StandardState};

use super::*;
use crate::ai_audit::no_convention_findings;

const RULE: &str = "ARCH-WAYS-1";

/// The ways A and B with their files; `unlisted` more places of A were counted.
fn record(a: &[&str], b: &[&str], unlisted: usize) -> RuleConvention {
    let option = |id: &str, files: &[&str], more: usize| OptionCensus {
        option_id: id.to_string(),
        label: format!("way {id}"),
        count: Some(files.len() + more),
        places: files
            .iter()
            .map(|path| CensusPlace {
                path: path.to_string(),
                line: 4,
                checked: true,
                ..CensusPlace::default()
            })
            .collect(),
        ..OptionCensus::default()
    };
    let total = a.len() + b.len() + unlisted;
    let is_a = (a.len() + unlisted) * 3 >= total * 2;
    RuleConvention {
        repo: "acme/app".to_string(),
        rule_id: RULE.to_string(),
        places_recorded: true,
        assessed_places: Some(total),
        options: vec![option("a", a, unlisted), option("b", b, 0)],
        standard: StandardState {
            option_id: is_a.then(|| "a".to_string()),
            source: if is_a {
                StandardSource::Observed
            } else {
                StandardSource::None
            },
            ..StandardState::default()
        },
        ..RuleConvention::default()
    }
}

fn chosen(option: &str, evidence: &str) -> RuleRecommendation {
    RuleRecommendation {
        repo: "acme/app".to_string(),
        rule_id: RULE.to_string(),
        recommended_option_id: option.to_string(),
        recommendation_reasoning: "5 of the 6 places checked follow \"way a\".".to_string(),
        evidence: Some(evidence.to_string()),
        assessed_sites: Some(6),
        other_sites: 1,
        ..RuleRecommendation::default()
    }
}

/// The earlier inspection said `chosen` and counted `before`; `1.ts` and `2.ts` are unchanged.
fn earlier(chosen: Vec<RuleRecommendation>, before: Vec<RuleConvention>) -> EarlierWays {
    EarlierWays {
        records: before.clone(),
        recorded: !before.is_empty(),
        before,
        files_changed: true,
        unchanged: ["1.ts", "2.ts"].map(String::from).into(),
        chosen,
    }
}

fn one(all: Vec<RuleRecommendation>) -> RuleRecommendation {
    assert_eq!(all.len(), 1, "{all:?}");
    all.into_iter().next().unwrap()
}

#[test]
fn the_counts_of_the_repository_are_given_with_a_place_that_is_there() {
    let before = record(&["1.ts", "gone.ts"], &[], 0);
    let now = record(&["1.ts", "new.ts", "newer.ts"], &["b.ts"], 0);
    for (evidence, is) in [
        ("1.ts:9: a note", "1.ts:9: a note"),
        ("gone.ts:4", "1.ts:4"),
    ] {
        let ways = earlier(vec![chosen("a", evidence)], vec![before.clone()]);
        // The files read again have the other way, and that is not the repository's.
        let fresh = vec![chosen("b", "b.ts:4")];
        let rec = one(ways.recommendations(fresh, std::slice::from_ref(&now), &[]));
        assert_eq!(rec.recommended_option_id, "a");
        assert_eq!(rec.evidence.as_deref(), Some(is));
        assert_eq!((rec.assessed_sites, rec.other_sites), (Some(4), 1));
        assert_eq!(
            rec.recommendation_reasoning,
            "3 of the 4 places checked follow \"way a\"."
        );
        assert_eq!(rec.currently_followed, Some(true));
    }
}

/// A rescan from before this one lost what was chosen, and its counts still say it.
#[test]
fn what_an_older_rescan_lost_is_made_from_the_counts() {
    let before = record(&["1.ts", "2.ts"], &[], 0);
    let ways = earlier(vec![], vec![before.clone()]);
    let rec = one(ways.recommendations(vec![], &[before], &[]));
    assert_eq!(rec.recommended_option_id, "a");
    assert_eq!(rec.evidence.as_deref(), Some("1.ts:4"));
}

#[test]
fn a_count_that_can_be_too_high_is_not_given() {
    let before = record(&["1.ts"], &["2.ts"], 9);
    let mut now = before.clone();
    now.counted_earlier = true;
    let ways = earlier(vec![chosen("a", "1.ts:4")], vec![before]);
    let rec = one(ways.recommendations(vec![], &[now], &[]));
    assert_eq!((rec.assessed_sites, rec.other_sites), (None, 0));
    assert_eq!(
        rec.recommendation_reasoning,
        "Most of the code followed \"way a\" in the earlier inspection."
    );
}

/// A listed place that is not in its file is a question, not a place that was checked.
#[test]
fn a_place_that_nobody_could_check_is_not_counted_as_checked() {
    let mut now = record(&["1.ts", "2.ts", "3.ts"], &["b.ts"], 0);
    now.options[1].places[0].checked = false;
    let ways = earlier(vec![], vec![now.clone()]);
    let rec = one(ways.recommendations(vec![], &[now], &[]));
    assert_eq!((rec.assessed_sites, rec.other_sites), (Some(3), 0));
    let said = "3 of the 3 places checked follow \"way a\".";
    assert_eq!(rec.recommendation_reasoning, said);
}

#[test]
fn a_way_that_the_code_does_not_follow_any_more_is_not_chosen() {
    let before = record(&["1.ts", "2.ts"], &[], 0);
    let now = record(&["1.ts", "2.ts"], &["b.ts", "c.ts"], 0);
    let ways = earlier(vec![chosen("a", "1.ts:4")], vec![before.clone()]);
    let rec = one(ways.recommendations(vec![], &[now], &[]));
    assert!(rec.no_convention && rec.recommended_option_id.is_empty());
    assert!(rec.recommendation_reasoning.starts_with("The 4 places"));
    // Every counted place is gone: nothing is known.
    assert!(ways.recommendations(vec![], &[], &[]).is_empty());
}

/// An inspection from before places were counted: what it said stays, and says when it was said.
#[test]
fn what_nobody_counted_is_said_of_the_earlier_inspection() {
    let ways = earlier(vec![chosen("a", "gone.ts:4")], vec![]);
    let first = one(ways.recommendations(vec![chosen("b", "b.ts:4")], &[], &[]));
    assert_eq!(first.recommended_option_id, "a");
    assert_eq!(first.evidence, None);
    assert_eq!((first.assessed_sites, first.other_sites), (None, 0));
    let said = "In the earlier inspection: 5 of the 6 places checked follow \"way a\".";
    assert_eq!(first.recommendation_reasoning, said);
    // Once, however many rescans follow.
    let again = earlier(vec![first], vec![]).recommendations(vec![], &[], &[]);
    assert_eq!(one(again).recommendation_reasoning, said);

    let split = RuleRecommendation {
        rule_id: RULE.to_string(),
        applicable: true,
        no_convention: true,
        ..RuleRecommendation::default()
    };
    let rows = no_convention_findings("acme/app", &[split]);
    let rec = one(ways.recommendations(vec![], &[], &rows));
    assert!(rec.no_convention, "the row and the sheet say the same");
}

#[test]
fn what_someone_chose_and_what_did_not_apply() {
    let by_hand = RuleRecommendation {
        operator_chosen: true,
        ..chosen("b", "gone.ts:4")
    };
    let ways = earlier(vec![by_hand.clone()], vec![record(&["1.ts"], &[], 0)]);
    let rec = one(ways.recommendations(vec![chosen("a", "1.ts:4")], &[], &[]));
    // The choice stays, and the place that is gone does not.
    let without_the_place = RuleRecommendation {
        evidence: None,
        ..by_hand
    };
    assert_eq!(rec, without_the_place);

    let nothing_to_judge = RuleRecommendation {
        applicable: false,
        ..chosen("a", "1.ts:4")
    };
    let ways = earlier(vec![nothing_to_judge.clone()], vec![]);
    let stays = one(ways.recommendations(vec![], &[], &[]));
    assert_eq!(stays, nothing_to_judge);
    let fresh = chosen("b", "b.ts:4");
    let rec = one(ways.recommendations(vec![fresh.clone()], &[], &[]));
    assert_eq!(rec, fresh, "the files read again have something to judge");
}

/// The files read again show that nothing of what the rule asks for is there. A row is made of
/// that, so it does not go for the earlier answer.
#[test]
fn evidence_against_the_rule_is_not_replaced() {
    let against = "b.ts:4: no transaction boundary";
    assert!(evidence_negates_requirement(against));
    let ways = earlier(vec![chosen("a", "1.ts:4")], vec![]);
    let rec = one(ways.recommendations(vec![chosen("b", against)], &[], &[]));
    assert_eq!(rec.evidence.as_deref(), Some(against));
}

/// A path can have a space in it, and nothing goes while no file changed.
#[test]
fn a_place_at_the_start_is_read_as_a_whole() {
    let mut ways = earlier(vec![], vec![]);
    ways.unchanged.insert("docs/old notes/a.md".to_string());
    assert!(ways.is_there("docs/old notes/a.md:4: a note"));
    assert!(!ways.is_there("docs/old notes/b.md:4: a note"));
    assert!(!ways.is_there("docs/old notes/a.md:4, gone.ts:9"));
    ways.files_changed = false;
    assert!(ways.is_there("Vue.js:4 is the framework"));
}
