//! What the places of the files that did not change are measured by when the code does not follow the
//! way of the earlier inspection any more.

use camerata_rules::{RuleKind, RuleOption};

use super::*;

/// A rule of `kind` with the ways A, which is its default, B, which is always wrong, and C.
fn the_rule(kind: RuleKind) -> RuleSet {
    let option = |id: &str| RuleOption {
        id: id.to_string(),
        label: format!("way {id}"),
        directive: "d".to_string(),
        why: "w".to_string(),
        remediation: None,
        finding_headline: None,
        finding_detail: None,
        escalation: None,
        effort: None,
        violates: id == "b",
    };
    let mut rule = camerata_rules::bare_rule(RULE, "universal");
    rule.kind = Some(kind);
    rule.default_option = Some("a".to_string());
    rule.options = vec![option("a"), option("b"), option("c")];
    let mut corpus = RuleSet::default();
    corpus.push(rule);
    corpus
}

/// The record of places with the ways of [`the_rule`], which the project has not chosen from.
fn places(of: &[(&str, &[&str])]) -> RuleConvention {
    let files = |way: &str| {
        of.iter()
            .find(|(id, _)| *id == way)
            .map_or(&[][..], |x| x.1)
    };
    let mut c = counted(files("a"), files("b"));
    let mut third = counted(&[], files("c")).options.remove(1);
    third.option_id = "c".to_string();
    third.label = "way c".to_string();
    c.options.push(third);
    c.options[1].violates = true;
    let all: usize = c.options.iter().map(|o| o.places.len()).sum();
    c.assessed_places = Some(all);
    let most = c.options.iter().find(|o| o.places.len() * 3 >= all * 2);
    c.observed_option_id = most.map(|o| o.option_id.clone());
    c.standard = Default::default();
    if c.observed_option_id.is_some() {
        c.standard.option_id.clone_from(&c.observed_option_id);
        c.standard.source = StandardSource::Observed;
    }
    c.default_option_id = Some("a".to_string());
    c.judged_option_id = Some("a".to_string());
    c
}

/// "Rescan changes" under a rule of `kind`: the inspection wrote `before`, and `now` is what came of
/// the files that it names. One more file has no place.
fn rescanned(kind: RuleKind, before: &RuleConvention, now: &RuleConvention) -> After {
    let earlier = After {
        records: vec![before.clone()],
        rows: rows_of(before),
    };
    rescanned_after(kind, &earlier, now)
}

/// The same after `earlier`, which can be a rescan too.
fn rescanned_after(kind: RuleKind, earlier: &After, now: &RuleConvention) -> After {
    let before = earlier.record();
    let of = |c: &RuleConvention| -> Vec<String> {
        let places = c.options.iter().flat_map(|o| &o.places);
        places.map(|p| p.path.clone()).collect()
    };
    let changed = of(now);
    let mut unchanged = of(before);
    unchanged.retain(|path| !changed.contains(path));
    unchanged.push("other".to_string());
    let there = files(&super::of(&[unchanged.clone(), changed.clone()].concat()));
    let part = Partition {
        changed: files(&super::of(&changed)),
        unchanged_count: unchanged.len(),
        ..Partition::default()
    };
    let mut prior = ScanManifest::default();
    prior
        .conventions
        .insert(REPO.to_string(), vec![before.clone()]);
    let ways = EarlierWays::of(Some(&prior), REPO, &there, &part).unwrap();
    let rows = earlier.rows.iter().cloned();
    let (mut about, mut kept): (Vec<_>, Vec<_>) = rows.partition(|f| f.path.is_empty());
    kept.retain(|f| unchanged.contains(&f.path));
    let mut fresh = rows_of(now);
    let rows = Rows {
        fresh: &mut fresh,
        kept: &mut kept,
        about_the_repo: &mut about,
    };
    let records = ways.join(Some(&the_rule(kind)), vec![now.clone()], rows);
    kept.append(&mut about);
    kept.append(&mut fresh);
    kept.sort_by(|a, b| a.path.cmp(&b.path));
    After {
        records,
        rows: kept,
    }
}

const FOUR: [&str; 4] = ["1", "2", "3", "4"];
const HAS_AN_ANSWER: [RuleKind; 2] = [RuleKind::DecisionWithFloor, RuleKind::DefaultWithExceptions];

/// Every wrong place is mended, and all of them do it one way now: that is the way, as a full
/// inspection says it.
#[test]
fn the_one_way_that_is_left_is_the_way() {
    let before = places(&[("b", &FOUR)]);
    for kind in HAS_AN_ANSWER.into_iter().chain([RuleKind::Decision]) {
        for (way, now) in [
            ("a", places(&[("a", &FOUR)])),
            ("c", places(&[("c", &FOUR)])),
        ] {
            let after = rescanned(kind, &before, &now);
            let said = format!("The codebase consistently follows \"way {way}\"");
            assert!(
                after.way().unwrap().detail.starts_with(&said),
                "{:?}",
                after.texts()
            );
            assert_eq!(after.record().standard.source, StandardSource::Observed);
        }
    }
}

/// Half of the wrong places are mended. A rule with a correct answer of its own goes by it, so nobody
/// has to choose, and the package is not held.
#[test]
fn a_rule_with_an_answer_of_its_own_goes_by_it() {
    let before = places(&[("b", &FOUR)]);
    let now = places(&[("a", &["1", "2"])]);
    for kind in HAS_AN_ANSWER {
        let after = rescanned(kind, &before, &now);
        let record = after.record();
        assert_eq!(record.standard.option_id.as_deref(), Some("a"));
        assert_eq!(record.standard.source, StandardSource::RuleDefault);
        assert!(conventions::split_rules_without_choice(&after.records).is_empty());
        assert!(after.way().is_none(), "{:?}", after.texts());
        let wrong = after
            .rows
            .iter()
            .filter(|f| conventions::is_wrong_way_row(f));
        let wrong: Vec<&str> = wrong.map(|f| f.path.as_str()).collect();
        assert_eq!(wrong, ["3", "4"], "{:?}", after.texts());
    }
    // Two ways are equally good here, so somebody has to choose.
    let after = rescanned(RuleKind::Decision, &before, &now);
    assert_eq!(after.record().standard.option_id, None);
    assert_eq!(
        conventions::split_rules_without_choice(&after.records).len(),
        1
    );

    let mut before = before;
    before.judged_option_id = Some("c".to_string());
    let after = rescanned(RuleKind::DefaultWithExceptions, &before, &now);
    let standard = &after.record().standard;
    assert_eq!(
        standard.option_id.as_deref(),
        Some("c"),
        "the project chose it"
    );
    assert_eq!(standard.source, StandardSource::EarlierChoice);
    assert_eq!(standard.differs_from_default.as_deref(), Some("way a"));
    let said = "This place uses \"way a\". The option your project chose earlier is \"way c\".";
    for path in ["1", "2"] {
        assert!(after.texts().contains(&(path, said)), "{:?}", after.texts());
    }
}

/// Most of the code followed C, so its places had no row. By the default of the rule they depart, also
/// those in the files that nobody read again. A place of A was a departure and is none any more.
#[test]
fn the_places_in_unchanged_files_depart_from_the_default() {
    let before = places(&[("c", &["1", "2", "3", "4", "5", "6"]), ("a", &["7"])]);
    let now = places(&[("a", &["1", "2", "3"])]);
    let mut unlisted = before.clone();
    unlisted.options[2].count = Some(8);
    unlisted.assessed_places = Some(9);
    let after = rescanned(RuleKind::DefaultWithExceptions, &before, &now);
    let said = "This place uses \"way c\". The rule's default is \"way a\".";
    assert_eq!(after.texts(), [("4", said), ("5", said), ("6", said)]);
    let departs = |f: &Finding| matches!(f.kind, Some(FindingKind::Deviation(_)));
    assert!(after.rows.iter().all(departs));
    assert_eq!(after.record().standard.departing_places, 3);

    let after = rescanned(RuleKind::DefaultWithExceptions, &unlisted, &now);
    assert_eq!(
        after.rows.len(),
        4,
        "the rest is a row: {:?}",
        after.texts()
    );
    assert!(after.rows[0]
        .detail
        .starts_with("2 more places followed \"way c\""));

    // A place that uses C is right where the rule describes a choice, so the ways are said.
    let after = rescanned(RuleKind::DecisionWithFloor, &before, &now);
    assert_eq!(after.rows.len(), 1, "{:?}", after.texts());
    assert!(is_no_single_way(&after.rows[0]));
    assert!(conventions::split_rules_without_choice(&after.records).is_empty());
}

/// The wrong places are mended in two rescans. The first leaves the rule's default or the project's
/// choice as the measure, and the second finds every place known and one way left: that is the way,
/// as if one rescan had seen all of it.
#[test]
fn mended_in_two_rescans_is_the_same_as_in_one() {
    let mut before = places(&[("b", &FOUR)]);
    let half = |way: &'static str, files: &'static [&'static str]| places(&[(way, files)]);
    for kind in HAS_AN_ANSWER.into_iter().chain([RuleKind::Decision]) {
        for way in ["a", "c"] {
            for chosen in ["a", "c"] {
                before.judged_option_id = Some(chosen.to_string());
                let first = rescanned(kind, &before, &half(way, &["1", "2"]));
                let second = rescanned_after(kind, &first, &half(way, &["3", "4"]));
                let once = rescanned(kind, &before, &half(way, &FOUR));
                // Any place of the way can stand for it.
                let says = |after: &After| after.way().unwrap().detail.clone();
                assert_eq!(says(&second), says(&once), "{kind:?}, {way}, {chosen}");
                let said = format!("The codebase consistently follows \"way {way}\"");
                assert!(says(&second).starts_with(&said), "{:?}", second.texts());
                assert_eq!(second.rows.len(), 1, "{:?}", second.texts());
                assert_eq!(second.record().standard.source, StandardSource::Observed);
            }
        }
    }
}

/// Two accepted ways are left after the second rescan. A rule that describes a choice has no single
/// way then, and the row does not say that most of the code followed the default before.
#[test]
fn a_mix_that_is_left_after_two_rescans_is_no_single_way() {
    let before = places(&[("b", &FOUR)]);
    let kind = RuleKind::DecisionWithFloor;
    for (first, second) in [("a", "c"), ("c", "a")] {
        let half = rescanned(kind, &before, &places(&[(first, &["1", "2"])]));
        assert!(half.way().is_none(), "{:?}", half.texts());
        let after = rescanned_after(kind, &half, &places(&[(second, &["3", "4"])]));
        assert_eq!(after.rows.len(), 1, "{:?}", after.texts());
        let row = after.way().unwrap();
        assert!(is_no_single_way(row), "{:?}", after.texts());
        assert_eq!(row.snippet, "way a (2 sites) / way c (2 sites)");
        let said = "The 4 places checked are split between the options, and no option holds two \
                    thirds of them.";
        assert!(row.detail.ends_with(said), "{}", row.detail);
        assert!(conventions::split_rules_without_choice(&after.records).is_empty());
    }
}

/// More places use C than an inspection lists. The last places of the default change to C, so C is the
/// one way in use, whoever was not listed: no place departs, and the sheet does not name the default.
#[test]
fn one_way_in_use_is_the_way_though_not_every_place_is_listed() {
    let (a, c) = (names("a", 7), names("c", 12));
    let mut before = places(&[("a", &of(&a)), ("c", &of(&c))]);
    listed(&mut before);
    before.standard.option_id = Some("a".to_string());
    before.standard.source = StandardSource::RuleDefault;
    assert_eq!(rows_of(&before).len(), 11, "ten places and the rest");
    let now = places(&[("c", &of(&a))]);
    for kind in HAS_AN_ANSWER {
        let after = rescanned(kind, &before, &now);
        assert_eq!(after.rows.len(), 1, "{:?}", after.texts());
        let said = &after.way().unwrap().detail;
        assert!(said.contains("consistently follows \"way c\""), "{said}");
        assert!(!said.contains("19"), "nobody counted them today: {said}");
        assert_eq!(after.record().standard.option_id.as_deref(), Some("c"));
    }
    // The places that nobody listed can still be of the default.
    let mut unlisted = before.clone();
    unlisted.options[0].count = Some(8);
    let after = rescanned(RuleKind::DefaultWithExceptions, &unlisted, &now);
    assert_eq!(after.record().standard.option_id.as_deref(), Some("a"));
    assert!(after.rows.len() > 10, "{:?}", after.texts());
}
