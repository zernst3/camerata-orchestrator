//! The rows about one rule's ways after a rescan (#1839): whatever was counted before and now,
//! no two of them contradict each other.

use camerata_api_types::audit::{CensusPlace, ObservedOptionUsage, OptionCensus, StandardSource};

use super::*;
use crate::ai_audit::{no_convention_findings, RuleRecommendation};
use crate::conventions::followed_row;

#[path = "one_way/compared_tests.rs"]
mod compared_tests;
#[path = "one_way/departures_tests.rs"]
mod departures_tests;
#[path = "one_way/wrong_ways_tests.rs"]
mod wrong_ways_tests;

const REPO: &str = "acme/app";
const RULE: &str = "ARCH-WAYS-1";

/// The record of a rule with the ways A and B, each with the files its places are in, as an
/// inspection of these files makes it. A line does it one way only.
fn counted(a: &[&str], b: &[&str]) -> RuleConvention {
    let option = |id: &str, files: &[&str]| OptionCensus {
        option_id: id.to_string(),
        label: format!("way {id}"),
        count: Some(files.len()),
        places: files
            .iter()
            .map(|path| CensusPlace {
                path: path.to_string(),
                line: if id == "a" { 4 } else { 14 },
                text: format!("{id}();"),
                checked: true,
                ..CensusPlace::default()
            })
            .collect(),
        ..OptionCensus::default()
    };
    let mut c = RuleConvention {
        repo: REPO.to_string(),
        rule_id: RULE.to_string(),
        assessed_places: Some(a.len() + b.len()),
        places_recorded: true,
        options: vec![option("a", a), option("b", b)],
        ..RuleConvention::default()
    };
    let all = a.len() + b.len();
    c.observed_option_id = [("a", a.len()), ("b", b.len())]
        .into_iter()
        .find(|(_, n)| n * 3 >= all * 2)
        .map(|(id, _)| id.to_string());
    if c.observed_option_id.is_some() {
        c.standard.option_id.clone_from(&c.observed_option_id);
        c.standard.source = StandardSource::Observed;
    }
    c
}

/// The rows an inspection writes from `c`.
fn rows_of(c: &RuleConvention) -> Vec<Finding> {
    let mut rows = conventions::departure_rows(c, &[]);
    if c.standard.option_id.is_none() {
        let observed_options = c
            .options
            .iter()
            .map(|o| ObservedOptionUsage {
                option_id: o.option_id.clone(),
                label: o.label.clone(),
                sites: o.count,
            })
            .collect();
        let split = RuleRecommendation {
            rule_id: RULE.to_string(),
            applicable: true,
            no_convention: true,
            observed_options,
            ..RuleRecommendation::default()
        };
        rows.extend(no_convention_findings(REPO, &[split]));
    } else if let Some(row) = the_app_is_wrong(c) {
        rows = vec![row];
    } else if rows.is_empty() {
        rows.extend(followed_row(c));
    }
    conventions::tag(&mut rows, &mut [c.clone()]);
    rows
}

/// The one row for the whole app, when its way is one that is always wrong.
fn the_app_is_wrong(c: &RuleConvention) -> Option<Finding> {
    let way = c.standard.option_id.as_ref();
    let o = c.options.iter().find(|o| Some(&o.option_id) == way)?;
    let view = crate::onboard::RuleOptionView {
        id: o.option_id.clone(),
        label: o.label.clone(),
        directive: String::new(),
        why: String::new(),
        violates: true,
    };
    let (count, places) = (o.count?, c.assessed_places?);
    let said = format!(
        "{count} of the {places} places checked follow \"{}\".",
        o.label
    );
    let at = o.places.first().map(|p| format!("{}:{}", p.path, p.line));
    let views = std::slice::from_ref(&view);
    crate::ai_audit::wrong_way_of_the_app(REPO, RULE, views, &view, &said, at.as_deref())
        .filter(|_| o.violates)
}

struct After {
    records: Vec<RuleConvention>,
    rows: Vec<Finding>,
}

impl After {
    fn texts(&self) -> Vec<(&str, &str)> {
        let rows = self.rows.iter();
        rows.map(|f| (f.path.as_str(), f.detail.as_str())).collect()
    }

    fn record(&self) -> &RuleConvention {
        assert_eq!(self.records.len(), 1, "{:?}", self.records);
        &self.records[0]
    }

    /// The row about the way, which there is at most one of.
    fn way(&self) -> Option<&Finding> {
        let mut ways = self.rows.iter().filter(|f| conventions::is_info_kind(f));
        let way = ways.next();
        assert!(ways.next().is_none(), "{:?}", self.texts());
        way
    }
}

fn files(paths: &[&str]) -> Vec<(String, String)> {
    let file = |p: &&str| (p.to_string(), "code".to_string());
    paths.iter().map(file).collect()
}

/// Rescan: the inspection wrote `before`, the files `unchanged` stay, and `now` is what came of
/// `changed`. `recorded` is whether the counts were saved with the inspection.
fn rescan(
    before: &RuleConvention,
    now: Option<&RuleConvention>,
    unchanged: &[&str],
    changed: &[&str],
    recorded: bool,
) -> After {
    let mut prior = ScanManifest::default();
    if recorded {
        prior
            .conventions
            .insert(REPO.to_string(), vec![before.clone()]);
    }
    let (about, of_files): (Vec<_>, Vec<_>) =
        rows_of(before).into_iter().partition(|f| f.path.is_empty());
    let kept = of_files
        .into_iter()
        .filter(|f| unchanged.contains(&f.path.as_str()))
        .collect();
    after(&prior, now, unchanged, changed, kept, about)
}

fn after(
    prior: &ScanManifest,
    now: Option<&RuleConvention>,
    unchanged: &[&str],
    changed: &[&str],
    mut kept: Vec<Finding>,
    mut about: Vec<Finding>,
) -> After {
    let part = Partition {
        changed: files(changed),
        unchanged_count: unchanged.len(),
        ..Partition::default()
    };
    let there = files(&[unchanged, changed].concat());
    let ways = EarlierWays::of(Some(prior), REPO, &there, &part).unwrap();
    let mut fresh = now.map(rows_of).unwrap_or_default();
    let records = ways.join(
        None,
        now.cloned().into_iter().collect(),
        Rows {
            fresh: &mut fresh,
            kept: &mut kept,
            about_the_repo: &mut about,
        },
    );
    kept.append(&mut about);
    kept.append(&mut fresh);
    After {
        records,
        rows: kept,
    }
}

/// Point 1 of the issue: the changed file follows A twice and B once, so it says that most of the
/// code follows A. The repository has no single way.
#[test]
fn a_departure_in_a_changed_file_does_not_claim_a_way_for_a_repository_without_one() {
    let before = counted(&["1", "2"], &["3", "4"]);
    let now = counted(&["new", "new"], &["new"]);
    for recorded in [true, false] {
        let after = rescan(
            &before,
            Some(&now),
            &["1", "2", "3", "4"],
            &["new"],
            recorded,
        );
        assert!(is_no_single_way(after.way().unwrap()));
        let place = after.rows.iter().find(|f| f.path == "new").unwrap();
        assert_eq!(
            place.detail,
            "This place uses \"way b\". The code has no single way for this."
        );
        assert!(place.kind.is_none(), "it departs from nothing");
        let said = after.texts();
        assert!(
            !said.iter().any(|(_, t)| t.contains("Most of the code")
                || t.contains("instead of per-site violations")),
            "{said:?}"
        );
        assert_eq!(after.record().standard.option_id, None);
        assert_eq!(after.record().assessed_places, recorded.then_some(7));
    }
}

/// Point 2: a changed file that does it another way is a departure from the way of the
/// repository, and nothing says beside it that the code follows its way consistently.
#[test]
fn another_way_in_a_changed_file_departs_from_the_way_of_the_repository() {
    let before = counted(&["1", "2", "3", "4"], &[]);
    let now = counted(&[], &["new"]);
    assert!(rows_of(&before)[0].detail.contains("consistently follows"));
    for recorded in [true, false] {
        let after = rescan(
            &before,
            Some(&now),
            &["1", "2", "3", "4"],
            &["new"],
            recorded,
        );
        // Without a record nobody knows which places were in a file that changed.
        let way = if recorded {
            "Most of the code follows \"way a\"."
        } else {
            "Most of the code followed \"way a\" in the earlier inspection."
        };
        let said = format!("This place uses \"way b\". {way}");
        assert_eq!(after.texts(), [("new", said.as_str())]);
        let kind = after.rows[0].kind.clone();
        let Some(FindingKind::Deviation(kind)) = kind else {
            panic!("a departure: {kind:?}");
        };
        assert_eq!(kind.convention_label, "way a");
        assert_eq!(kind.deviating_sites, 1);
        let way = &after.record().standard;
        assert_eq!(way.option_id.as_deref(), Some("a"));
        assert_eq!((way.conforming_places, way.departing_places), (4, 1));
    }
}

/// The files read again are split, the repository is not.
#[test]
fn no_single_way_in_a_few_files_is_not_said_of_the_repository() {
    let before = counted(&["1", "2", "3", "4"], &[]);
    let now = counted(&["new"], &["new"]);
    let after = rescan(&before, Some(&now), &["1", "2", "3", "4"], &["new"], true);
    let place = "This place uses \"way b\". Most of the code follows \"way a\".";
    assert_eq!(after.texts(), [("new", place)]);
    // The next rescan rests on the way of the whole repository again.
    assert_eq!(after.record().standard.option_id.as_deref(), Some("a"));
    assert_eq!(after.record().assessed_places, Some(6));
}

#[test]
fn the_same_way_is_said_once_with_all_its_places() {
    let before = counted(&["1", "2"], &[]);
    let now = counted(&["new"], &[]);
    let after = rescan(&before, Some(&now), &["1", "2"], &["new"], true);
    let way = after.way().unwrap();
    assert_eq!((after.rows.len(), way.path.as_str()), (1, "1"));
    assert!(way.detail.contains("consistently follows \"way a\""));
    let Some(FindingKind::ConventionObserved(kind)) = &way.kind else {
        panic!("{way:?}");
    };
    assert_eq!((kind.checked_places, kind.other_places), (Some(3), 0));
    // The file with the line that stood for the way changed; the way holds in the others.
    let after = rescan(&before, Some(&now), &["2"], &["1", "new"], true);
    assert_eq!(after.rows.len(), 1);
    assert_eq!(after.record().assessed_places, Some(2));
}

/// Two thirds is what makes a way the way of the code. Below it there is none, and a rescan does
/// not make the other way the new one.
#[test]
fn a_way_that_lost_its_majority_becomes_no_single_way() {
    let before = counted(&["1", "2", "3", "4"], &["5"]);
    let now = counted(&[], &["6", "7", "8"]);
    let unchanged = ["1", "2", "3", "4", "5"];
    let after = rescan(&before, Some(&now), &unchanged, &["6", "7", "8"], true);
    let way = after.way().unwrap();
    assert!(is_no_single_way(way), "{way:?}");
    assert_eq!(way.snippet, "way a (4 sites) / way b (4 sites)");
    assert!(way.detail.contains("Most of the code followed \"way a\""));
    let kept = after.rows.iter().find(|f| f.path == "5").unwrap();
    assert!(kept.detail.contains("no single way"), "{}", kept.detail);
    assert!(kept.kind.is_none());
    assert_eq!(after.record().standard.option_id, None);
    assert!(after.record().finder_rows.is_empty());

    // Every file that did it the old way changed, so B is left and every place of it is known.
    let after = rescan(&before, Some(&now), &["5"], &["6", "7", "8"], true);
    let way = after.way().unwrap();
    let said = "The codebase consistently follows \"way b\"";
    assert!(way.detail.starts_with(said), "{:?}", after.texts());
    assert_eq!(after.rows.len(), 1, "{:?}", after.texts());
    assert_eq!(after.record().standard.option_id.as_deref(), Some("b"));

    // A place of B that nobody listed is of B too or gone. One of A can still be there.
    for (unlisted, is_left) in [(1, true), (0, false)] {
        let mut before = before.clone();
        *before.options[unlisted].count.as_mut().unwrap() += 1;
        let after = rescan(&before, Some(&now), &["5"], &["6", "7", "8"], true);
        let way = after.way().unwrap();
        assert_eq!(is_no_single_way(way), !is_left, "{:?}", after.texts());
        if is_left {
            assert!(way.detail.starts_with(said));
            assert!(!way.detail.contains("earlier"), "{}", way.detail);
        }
    }
}

/// A place that only counts is taken off with its file, so a fixed place is not counted on.
#[test]
fn a_changed_or_deleted_file_takes_its_places_along() {
    let before = counted(&["1", "2", "3", "4"], &["5"]);
    assert_eq!(rows_of(&before).len(), 1, "the departure");
    // File 5 is deleted and no file is read again.
    let after = rescan(&before, None, &["1", "2", "3", "4"], &[], true);
    assert_eq!(after.record().assessed_places, Some(4));
    let way = after.way().expect("the way is known, and nothing departs");
    assert!(way.detail.contains("consistently follows \"way a\""));
    // Every file with a place is gone.
    let after = rescan(&before, None, &["other"], &[], true);
    assert!(after.rows.is_empty() && after.records.is_empty());
}

/// A rule that has no file among those read again says so in a row of its own. That is no problem.
#[test]
fn no_file_to_read_again_changes_nothing_about_the_way() {
    let way = counted(&["1", "2"], &[]);
    let mut prior = ScanManifest::default();
    prior
        .conventions
        .insert(REPO.to_string(), vec![way.clone()]);
    let kept = rows_of(&way);
    let part = Partition {
        changed: files(&["new.sql"]),
        unchanged_count: 2,
        ..Partition::default()
    };
    let there = files(&["1", "2", "new.sql"]);
    let ways = EarlierWays::of(Some(&prior), REPO, &there, &part).unwrap();
    let nothing = (RULE.to_string(), "no javascript files matched".to_string());
    let mut fresh = crate::ai_audit::not_assessed_findings(REPO, &[nothing]);
    let mut now = kept.clone();
    let rows = Rows {
        fresh: &mut fresh,
        kept: &mut now,
        about_the_repo: &mut Vec::new(),
    };
    assert_eq!(
        ways.join(None, Vec::new(), rows)[0].assessed_places,
        Some(2)
    );
    assert_eq!(now, kept);
}

/// The unlisted rest of two parts reads the same and is not the same.
#[test]
fn the_rest_of_the_changed_files_is_a_row_of_its_own() {
    let mut before = counted(&["1", "2", "3", "4", "5", "6", "7", "8"], &[]);
    before.options[1].count = Some(2);
    before.assessed_places = Some(10);
    let mut now = counted(&["9", "9", "9", "9"], &[]);
    now.options[1].count = Some(2);
    now.assessed_places = Some(6);
    let unchanged = ["1", "2", "3", "4", "5", "6", "7", "8"];
    let after = rescan(&before, Some(&now), &unchanged, &["9"], true);
    let snippets: HashSet<&str> = after.rows.iter().map(|f| f.snippet.as_str()).collect();
    assert_eq!((after.rows.len(), snippets.len()), (2, 2), "{snippets:?}");
    assert_eq!(after.record().standard.departing_places, 4);
}

/// A problem of the rule that is about no way: the package does not say "zero violations" beside
/// it, whichever of the two was there first.
#[test]
fn nothing_is_followed_consistently_beside_a_problem_of_the_rule() {
    let problem = |path: &str| Finding {
        repo: REPO.to_string(),
        path: path.to_string(),
        rule_id: RULE.to_string(),
        detail: "A problem: It is one.".to_string(),
        ..Finding::default()
    };
    let way = counted(&["1", "2"], &[]);
    let mut prior = ScanManifest::default();
    prior.conventions.insert(REPO.to_string(), Vec::new());
    let kept = vec![problem("other")];
    let after = after(&prior, Some(&way), &["other"], &["1", "2"], kept, vec![]);
    assert_eq!(after.texts(), [("other", "A problem: It is one.")]);
    assert_eq!(after.record().assessed_places, Some(2), "the counts stay");
}

/// Nobody recorded what the other files do, so the rows speak of the files that were read.
#[test]
fn an_older_inspection_without_counts_is_not_spoken_for() {
    let now = counted(&["new", "new"], &["new"]);
    let nothing = ScanManifest::default();
    let split = after(&nothing, Some(&now), &["1"], &["new"], vec![], vec![]);
    let said = split.texts();
    assert!(
        said[0].1.contains("Most of the code read again follows"),
        "{said:?}"
    );
    assert!(split.record().read_again_only);

    let now = counted(&["new"], &[]);
    let one = after(&nothing, Some(&now), &["1"], &["new"], vec![], vec![]);
    let said = one.way().unwrap();
    let start = "The code read again consistently follows \"way a\"";
    assert!(said.detail.starts_with(start), "{}", said.detail);

    // Recorded, and the rule had no place: these are all there are.
    let mut nowhere = ScanManifest::default();
    nowhere.conventions.insert(REPO.to_string(), Vec::new());
    let all = after(&nowhere, Some(&now), &["1"], &["new"], vec![], vec![]);
    assert_eq!(all.rows, rows_of(&now));
}

/// A rule with a default: it stays the measure, whatever a few files do.
#[test]
fn a_default_stays_the_measure() {
    let mut before = counted(&["1", "2"], &["3", "4"]);
    before.default_option_id = Some("a".to_string());
    before.standard.option_id = Some("a".to_string());
    before.standard.source = StandardSource::RuleDefault;
    let now = counted(&[], &["new"]);
    let after = rescan(&before, Some(&now), &["1", "2", "3", "4"], &["new"], true);
    assert_eq!(after.rows.len(), 3);
    for (path, said) in after.texts() {
        let place = "This place uses \"way b\". The rule's default is \"way a\".";
        assert_eq!(said, place, "{path}");
    }
    assert_eq!(after.record().standard.departing_places, 3);
}

/// A problem of the reviewer under the rule was capped as a deviation. When the way it departed from
/// is lost it is no deviation, and it has the severity the reviewer gave it.
#[test]
fn a_kept_problem_loses_the_cap_for_a_deviation_with_the_way_it_departed_from() {
    use crate::ai_audit::agent_finder::reply::FINDER_PROBLEM_CAPTURE;
    let before = counted(&["a1", "a2", "a3"], &["b1"]);
    let mut problem = Finding {
        repo: REPO.to_string(),
        rule_id: RULE.to_string(),
        path: "b1".to_string(),
        line: 14,
        severity: "high".to_string(),
        snippet: "b();".to_string(),
        detail: "Totals: The total is wrong.".to_string(),
        ..Finding::default()
    };
    problem
        .captures
        .insert(FINDER_PROBLEM_CAPTURE.to_string(), "1".to_string());
    let mut kept = vec![problem];
    conventions::tag(&mut kept, &mut [before.clone()]);
    crate::severity_bounds::apply_scan_severity_bounds(&mut kept, None);
    assert!(matches!(kept[0].kind, Some(FindingKind::Deviation(_))));
    assert_eq!(kept[0].severity, "medium");

    let mut prior = ScanManifest::default();
    prior
        .conventions
        .insert(REPO.to_string(), vec![before.clone()]);
    for (now, severity) in [
        (counted(&["a1"], &[]), "medium"),
        (counted(&[], &["a1", "b2", "b3"]), "high"),
    ] {
        let unchanged = ["a2", "a3", "b1"];
        let changed = ["a1", "b2", "b3"];
        let after = after(
            &prior,
            Some(&now),
            &unchanged,
            &changed,
            kept.clone(),
            Vec::new(),
        );
        let row = after.rows.iter().find(|f| f.path == "b1").unwrap();
        assert_eq!(row.severity, severity);
    }
}

/// An inspection lists the first ten places of a way.
fn listed(c: &mut RuleConvention) {
    for o in &mut c.options {
        o.places.truncate(10);
    }
}

fn names(way: &str, n: usize) -> Vec<String> {
    (1..=n).map(|i| format!("{way}{i}")).collect()
}

fn of(names: &[String]) -> Vec<&str> {
    names.iter().map(String::as_str).collect()
}

/// The next rescan of what `earlier` left, as an inspection that saved it.
fn next(
    earlier: &After,
    now: Option<&RuleConvention>,
    unchanged: &[&str],
    changed: &[&str],
) -> After {
    let mut prior = ScanManifest::default();
    let recorded = earlier.records.iter().any(|c| c.places_recorded);
    if recorded {
        prior
            .conventions
            .insert(REPO.to_string(), earlier.records.clone());
    }
    let (about, of_files): (Vec<_>, Vec<_>) = earlier
        .rows
        .iter()
        .cloned()
        .partition(|f| f.path.is_empty());
    let kept = of_files
        .into_iter()
        .filter(|f| unchanged.contains(&f.path.as_str()))
        .collect();
    after(&prior, now, unchanged, changed, kept, about)
}

fn a_problem(path: &str) -> Finding {
    Finding {
        repo: REPO.to_string(),
        path: path.to_string(),
        line: 1,
        rule_id: RULE.to_string(),
        detail: "A problem: It is one.".to_string(),
        ..Finding::default()
    }
}

/// The review of #1839, point 2: the earlier inspection saved no counts, and the reviewer names no
/// way for the changed file.
#[test]
fn zero_violations_is_not_said_beside_a_new_problem_of_an_older_inspection() {
    let nothing = ScanManifest::default();
    let there = files(&["1", "2", "changed"]);
    let part = Partition {
        changed: files(&["changed"]),
        unchanged_count: 2,
        ..Partition::default()
    };
    let ways = EarlierWays::of(Some(&nothing), REPO, &there, &part).unwrap();
    let mut kept = rows_of(&counted(&["1", "2"], &[]));
    assert!(kept[0].detail.contains("Zero violations"));
    let mut fresh = vec![a_problem("changed")];
    let rows = Rows {
        fresh: &mut fresh,
        kept: &mut kept,
        about_the_repo: &mut Vec::new(),
    };
    assert!(ways.join(None, Vec::new(), rows).is_empty());
    assert!(kept.is_empty(), "{kept:?}");
    assert_eq!(fresh, [a_problem("changed")]);

    // No single way stays, and does not say that no place is listed.
    let mut kept = rows_of(&counted(&["1"], &["2"]));
    let rows = Rows {
        fresh: &mut fresh,
        kept: &mut kept,
        about_the_repo: &mut Vec::new(),
    };
    ways.join(None, Vec::new(), rows);
    assert_eq!(kept.len(), 1);
    let said = &kept[0].detail;
    assert!(!said.contains("instead of per-site violations"), "{said}");
}

/// Point 3: what a rescan knows of an older inspection stays what it knows of the files it read.
#[test]
fn a_second_rescan_of_an_older_inspection_speaks_of_the_files_read_again_too() {
    let nothing = ScanManifest::default();
    let one = counted(&["a1", "a2"], &["b1"]);
    let changed = ["a1", "a2", "b1"];
    let first = after(&nothing, Some(&one), &["old"], &changed, vec![], vec![]);
    let place = "This place uses \"way b\". Most of the code read again follows \"way a\".";
    assert_eq!(first.texts(), [("b1", place)]);

    // Two of A and seven of B are known now.
    let six = names("c", 6);
    let unchanged = ["old", "a1", "a2", "b1"];
    let two = counted(&[], &of(&six));
    let second = next(&first, Some(&two), &unchanged, &of(&six));
    for (path, said) in second.texts() {
        assert!(!said.contains("Most of the code follows"), "{path}: {said}");
        assert!(!said.contains("the codebase is"), "{path}: {said}");
    }
    let way = second.way().unwrap();
    assert!(is_no_single_way(way));
    assert!(
        way.detail.contains("the code read again is inconsistent"),
        "{}",
        way.detail
    );
    assert_eq!(way.snippet, "way a (2 sites) / way b (7 sites)");
    assert!(second.record().read_again_only);

    // Two more of A: they and the one place of B are told alike.
    let two = counted(&["d1", "d2"], &["d3"]);
    let second = next(&first, Some(&two), &unchanged, &["d1", "d2", "d3"]);
    let said = second.texts();
    assert_eq!(said, [("b1", place), ("d3", place)]);
    // And a third time, with nothing but A.
    let more = counted(&["b1", "d3"], &[]);
    let unchanged = ["old", "a1", "a2", "d1", "d2"];
    let third = next(&second, Some(&more), &unchanged, &["b1", "d3"]);
    let way = third.way().unwrap();
    let start = "The code read again consistently follows \"way a\"";
    assert!(way.detail.starts_with(start), "{}", way.detail);
    assert_eq!(third.record().assessed_places, Some(6));
}

/// Point 3 where no review recorded any counts.
#[test]
fn two_parts_of_the_code_with_a_way_of_their_own_are_no_single_way() {
    let nothing = ScanManifest::default();
    let rows = |c: &RuleConvention| {
        let mut rows = rows_of(c);
        for f in &mut rows {
            if let Some(FindingKind::ConventionObserved(k)) = &mut f.kind {
                k.checked_places = None;
            }
        }
        rows
    };
    let rescan = |mut fresh: Vec<Finding>, mut kept: Vec<Finding>, changed: &str| {
        let there = files(&["old", "a1", changed]);
        let part = Partition {
            changed: files(&[changed]),
            unchanged_count: 2,
            ..Partition::default()
        };
        let ways = EarlierWays::of(Some(&nothing), REPO, &there, &part).unwrap();
        let mut about: Vec<Finding> = Vec::new();
        let rows = Rows {
            fresh: &mut fresh,
            kept: &mut kept,
            about_the_repo: &mut about,
        };
        ways.join(None, Vec::new(), rows);
        kept.append(&mut about);
        kept.append(&mut fresh);
        kept
    };
    let first = rescan(rows(&counted(&["a1"], &[])), Vec::new(), "a1");
    assert!(first[0].detail.starts_with("The code read again"));
    let second = rescan(rows(&counted(&[], &["b1"])), first.clone(), "b1");
    assert_eq!(second.len(), 1, "{second:?}");
    assert!(is_no_single_way(&second[0]));
    assert!(second[0].detail.contains("the code read again is"));
    assert_eq!(second[0].snippet, "way a / way b", "nobody counted them");
    let second = rescan(rows(&counted(&["a2"], &[])), first, "a2");
    assert_eq!(second.len(), 1, "{second:?}");
    assert!(second[0].detail.starts_with("The code read again consist"));
}

/// Point 4: 20 files follow A and ten of them are listed. The ten others change to B, which nobody
/// can tell from the counts.
#[test]
fn a_count_that_can_be_too_high_is_the_earlier_inspections() {
    let a = names("a", 20);
    let mut before = counted(&of(&a), &[]);
    listed(&mut before);
    let now = counted(&[], &of(&a[10..]));
    let after = rescan(&before, Some(&now), &of(&a[..10]), &of(&a[10..]), true);
    assert_eq!(after.rows.len(), 10);
    for f in &after.rows {
        assert_eq!(
            f.detail,
            "This place uses \"way b\". Most of the code followed \"way a\" in the earlier \
             inspection."
        );
        let Some(FindingKind::Deviation(kind)) = &f.kind else {
            panic!("{f:?}");
        };
        let numbers = (
            kind.deviating_sites,
            kind.assessed_sites,
            kind.following_sites,
        );
        assert_eq!(numbers, (10, None, None), "no n of m");
    }
    assert!(after.record().counted_earlier);
    // It stays so, also when a file is only added.
    let unchanged = of(&a);
    let next = next(&after, Some(&counted(&["new"], &[])), &unchanged, &["new"]);
    assert_eq!(next.rows.len(), 10);
    let said = next.texts();
    assert!(
        said.iter().all(|(_, t)| t.contains(" followed ")),
        "{said:?}"
    );
}

/// Point 4: 40 files follow A and 13 B. All 13 are mended, in two rescans.
#[test]
fn places_that_nobody_listed_were_counted_earlier() {
    let (a, b) = (names("a", 40), names("b", 13));
    let mut before = counted(&of(&a), &of(&b));
    listed(&mut before);
    let rest = "3 more places follow \"way b\". This inspection did not record where.";
    assert!(rows_of(&before).iter().any(|f| f.snippet == rest));
    let unchanged = [of(&a), of(&b[6..])].concat();
    let first = rescan(
        &before,
        Some(&counted(&of(&b[..6]), &[])),
        &unchanged,
        &of(&b[..6]),
        true,
    );
    let unchanged = [of(&a), of(&b[..6])].concat();
    let mended = counted(&of(&b[6..]), &[]);
    let second = next(&first, Some(&mended), &unchanged, &of(&b[6..]));
    assert_eq!(second.rows.len(), 1, "{:?}", second.texts());
    let row = &second.rows[0];
    assert_eq!(
        row.detail,
        "3 more places followed \"way b\" in the earlier inspection. This rescan did not look for \
         them. Most of the code follows \"way a\"."
    );
    assert_eq!(row.snippet, rest, "a decision hangs on it");
    // A reviewer's standard and a loaded report read the record, and say the same.
    let made = conventions::departure_rows(second.record(), &[]);
    assert_eq!(made[0].detail, row.detail);
    assert_eq!(made[0].snippet, row.snippet);
}

/// Point 4, where the other way is no departure: it has no row, only a count.
#[test]
fn the_row_about_a_way_gives_no_old_count() {
    let (a, d) = (names("a", 40), names("d", 13));
    let mut before = counted(&of(&a), &of(&d));
    before.default_option_id = Some("b".to_string());
    listed(&mut before);
    let mut said = rows_of(&before);
    assert_eq!(said.len(), 1);
    let numbers = " 40 of the 53 places checked follow \"way a\".";
    said[0].detail.push_str(numbers);
    let mut prior = ScanManifest::default();
    prior
        .conventions
        .insert(REPO.to_string(), vec![before.clone()]);
    let changed = of(&d[..2]);
    let unchanged = [of(&a), of(&d[2..])].concat();
    let now = counted(&changed, &[]);
    let after = after(&prior, Some(&now), &unchanged, &changed, said, vec![]);
    let way = after.way().unwrap();
    assert_eq!(
        way.detail,
        format!(
            "The codebase mostly followed \"way a\" for {RULE} in the earlier inspection. 11 places \
             followed the rule's default instead in the earlier inspection, which is not counted as \
             a departure."
        )
    );
    let Some(FindingKind::ConventionObserved(kind)) = &way.kind else {
        panic!("{way:?}");
    };
    assert_eq!(kind.checked_places, None);
    // Loading the saved report changes nothing.
    let mut loaded = after.rows.clone();
    conventions::complete_observed_rows(&mut loaded, &after.records);
    assert_eq!(loaded, after.rows);
}

/// Point 5: one way is left.
#[test]
fn no_single_way_goes_when_every_place_is_known_and_does_it_one_way() {
    let before = counted(&["1", "2"], &["3", "4"]);
    let now = counted(&["3", "4"], &[]);
    let after = rescan(&before, Some(&now), &["1", "2"], &["3", "4"], true);
    let way = after.way().unwrap();
    let start = "The codebase consistently follows \"way a\"";
    assert!(way.detail.starts_with(start), "{}", way.detail);
    assert_eq!(after.rows.len(), 1);
    assert_eq!(after.record().observed_option_id.as_deref(), Some("a"));
    // The same by a commit that only deletes them.
    let after = rescan(&before, None, &["1", "2"], &[], true);
    assert!(after.way().unwrap().detail.starts_with(start));
    // All four are deleted.
    let after = rescan(&before, None, &["other"], &[], true);
    assert!(after.rows.is_empty(), "{:?}", after.texts());
    // One of the two with B is mended: which way it is stays open, and the counts are dated.
    let now = counted(&["3"], &[]);
    let after = rescan(&before, Some(&now), &["1", "2", "4"], &["3"], true);
    let way = after.way().unwrap();
    assert!(is_no_single_way(way));
    assert_eq!(way.snippet, "way a (2 sites) / way b (2 sites)");
    let end = "Counted in an earlier inspection.";
    assert!(way.detail.ends_with(end), "{}", way.detail);
    // A way that is always wrong is not called the way of the code.
    let mut wrong = before.clone();
    wrong.options[0].violates = true;
    let after = rescan(&wrong, None, &["1", "2"], &[], true);
    assert!(is_no_single_way(after.way().unwrap()));
}

/// Point 5: the text names the inspection the counts are from, once.
#[test]
fn no_single_way_that_stays_names_its_inspection() {
    let before = counted(&["1", "2"], &["3", "4"]);
    let mut prior = ScanManifest::default();
    prior
        .conventions
        .insert(REPO.to_string(), vec![before.clone()]);
    let mut about = rows_of(&before);
    crate::scan_cache::mark_carried(&mut about, Some("0123456789abcdef"));
    let now = counted(&["3"], &[]);
    let unchanged = ["1", "2", "4"];
    let first = after(&prior, Some(&now), &unchanged, &["3"], vec![], about);
    let end = "Counted in the inspection of commit 0123456.";
    let said = &first.way().unwrap().detail;
    assert!(said.ends_with(end), "{said}");
    let again = next(&first, Some(&now), &unchanged, &["3"]);
    assert_eq!(again.way().unwrap().detail.matches("Counted in").count(), 1);
}

/// A problem that stands under another rule and was cited to this one too. Its place uses the way of
/// the code, so it has no row of its own under this rule, and still it speaks against "zero
/// violations", in a file read again and in one that was not.
#[test]
fn zero_violations_is_not_said_beside_a_problem_that_stands_under_another_rule() {
    use crate::ai_audit::agent_finder::reply::{FINDER_PROBLEM_CAPTURE, FINDER_RULES_CAPTURE};
    let mut elsewhere = a_problem("changed");
    elsewhere.rule_id = "ARCH-OTHER-1".to_string();
    elsewhere.captures = [
        (FINDER_PROBLEM_CAPTURE, "1"),
        (FINDER_RULES_CAPTURE, "ARCH-WAYS-1,ARCH-OTHER-1"),
    ]
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .into();
    let mut before = counted(&["1", "2"], &[]);
    before.judged_option_id = Some("a".to_string());
    let there = files(&["1", "2", "changed"]);
    for (recorded, is_kept) in [(true, false), (true, true), (false, false)] {
        let mut prior = ScanManifest::default();
        if recorded {
            prior
                .conventions
                .insert(REPO.to_string(), vec![before.clone()]);
        }
        let part = Partition {
            changed: files(&["changed"]),
            unchanged_count: 2,
            ..Partition::default()
        };
        let ways = EarlierWays::of(Some(&prior), REPO, &there, &part).unwrap();
        let mut kept = rows_of(&before);
        let mut fresh = Vec::new();
        if is_kept {
            kept.push(elsewhere.clone());
        } else {
            fresh.push(elsewhere.clone());
        }
        let rows = Rows {
            fresh: &mut fresh,
            kept: &mut kept,
            about_the_repo: &mut Vec::new(),
        };
        ways.join(None, Vec::new(), rows);
        kept.append(&mut fresh);
        assert_eq!(kept.len(), 1, "{recorded} {is_kept}: {kept:?}");
        assert_eq!(kept[0].detail, elsewhere.detail);
    }
}

/// `now` after an inspection that found the way A in four files.
fn after_four_of_a(corpus: Option<&RuleSet>, before: RuleConvention, now: RuleConvention) -> After {
    let mut prior = ScanManifest::default();
    let mut kept = rows_of(&before);
    prior.conventions.insert(REPO.to_string(), vec![before]);
    let part = Partition {
        changed: files(&["new"]),
        unchanged_count: 4,
        ..Partition::default()
    };
    let there = files(&["1", "2", "3", "4", "new"]);
    let ways = EarlierWays::of(Some(&prior), REPO, &there, &part).unwrap();
    let mut fresh = rows_of(&now);
    let rows = Rows {
        fresh: &mut fresh,
        kept: &mut kept,
        about_the_repo: &mut Vec::new(),
    };
    let records = ways.join(corpus, vec![now], rows);
    kept.append(&mut fresh);
    After {
        records,
        rows: kept,
    }
}

/// A place that nobody could find in its file and that departs from the way of the repository is a
/// question for a person. The files read again have that other way as their own, so their review
/// asked nothing.
#[test]
fn a_place_that_could_not_be_checked_is_still_held_for_a_decision() {
    let mut now = counted(&[], &["new", "new", "new"]);
    now.options[1].places[2].checked = false;
    now.options[1].places[2].line = 9;
    let held = |f: &&Finding| f.needs_review && f.path == "new" && f.line == 9;
    assert_eq!(rows_of(&now).iter().filter(held).count(), 0);
    let mut before = counted(&["1", "2", "3", "4"], &[]);
    before.options[0].count = Some(8);
    before.assessed_places = Some(8);
    let after = after_four_of_a(None, before, now);
    let held: Vec<_> = after.rows.iter().filter(held).collect();
    assert_eq!(held.len(), 1, "{:?}", after.texts());
    assert_eq!(held[0].rule_id, crate::ai_audit::OPEN_QUESTION_RULE);
    assert!(held[0].detail.contains("It needs a decision."));
}

/// Two accepted ways of a choice, and the standard is only the rule's default: a place that uses the
/// other one is no departure, as in a full inspection.
#[test]
fn a_place_that_only_differs_from_the_default_of_a_choice_has_no_row() {
    let option = |id: &str| camerata_rules::RuleOption {
        id: id.to_string(),
        label: format!("way {id}"),
        directive: format!("Do it the {id} way."),
        why: "w".to_string(),
        remediation: None,
        finding_headline: None,
        finding_detail: None,
        escalation: None,
        effort: None,
        violates: false,
    };
    let mut before = counted(&["1", "2", "3", "4"], &[]);
    before.standard.source = StandardSource::RuleDefault;
    before.default_option_id = Some("a".to_string());
    for (kind, rows) in [
        (camerata_rules::RuleKind::Decision, 0),
        (camerata_rules::RuleKind::Defect, 1),
    ] {
        let mut rule = camerata_rules::bare_rule(RULE, "universal");
        rule.options = vec![option("a"), option("b")];
        rule.kind = Some(kind);
        let mut corpus = RuleSet::default();
        corpus.push(rule);
        let now = counted(&[], &["new"]);
        let after = after_four_of_a(Some(&corpus), before.clone(), now);
        let places = after.rows.iter().filter(|f| f.path == "new");
        assert_eq!(places.count(), rows, "{kind:?}: {:?}", after.texts());
    }
}

/// "No single way" that was there stays as the inspection left it, with its proposal.
#[test]
fn no_single_way_is_not_made_again() {
    use camerata_api_types::audit::{Proposal, ProposalBasis};
    let mut before = counted(&["1", "2"], &["3", "4"]);
    before.standard.proposal = Some(Proposal {
        option_id: "b".to_string(),
        basis: ProposalBasis::EarlierChoice,
    });
    let unchanged = ["1", "2", "3", "4"];
    let now = counted(&["new"], &["new"]);
    let after = rescan(&before, Some(&now), &unchanged, &["new"], true);
    let way = after.way().unwrap();
    assert_eq!(way.snippet, "way a (2 sites) / way b (2 sites)");
    let proposal = &after.record().standard.proposal;
    assert_eq!(proposal, &before.standard.proposal);
}

/// The first counts of a rule have no single way, beside a problem of the rule: both stay.
#[test]
fn a_first_no_single_way_stays_beside_a_problem() {
    let now = counted(&["new"], &["new"]);
    let part = Partition {
        changed: files(&["new"]),
        unchanged_count: 1,
        ..Partition::default()
    };
    let nothing = ScanManifest::default();
    let there = files(&["old", "new"]);
    let ways = EarlierWays::of(Some(&nothing), REPO, &there, &part).unwrap();
    let mut fresh = rows_of(&now);
    fresh.push(a_problem("new"));
    let rows = Rows {
        fresh: &mut fresh,
        kept: &mut Vec::new(),
        about_the_repo: &mut Vec::new(),
    };
    ways.join(None, vec![now], rows);
    assert_eq!(fresh.len(), 2, "{fresh:?}");
    assert!(fresh.iter().any(is_no_single_way));
}

/// Exactly two thirds of the places follow the way: that is enough, as in a full inspection.
#[test]
fn two_thirds_are_enough_for_a_way() {
    let before = counted(&["1", "2", "3", "4"], &[]);
    let unchanged = ["1", "2", "3", "4"];
    for (others, way) in [(2, Some("a")), (3, None)] {
        let now = counted(&[], &vec!["new"; others]);
        let after = rescan(&before, Some(&now), &unchanged, &["new"], true);
        let standard = &after.record().standard.option_id;
        assert_eq!(standard.as_deref(), way, "{others} others");
    }
}

/// Without a record the row about the way says how many places do it another way, not which. That is
/// a number and no way of the rule.
#[test]
fn places_without_a_named_way_are_no_way_of_their_own() {
    let before = counted(&["1", "2", "3", "4"], &[]);
    let mut kept = rows_of(&before);
    let Some(FindingKind::ConventionObserved(kind)) = &mut kept[0].kind else {
        panic!("{kept:?}");
    };
    (kind.checked_places, kind.other_places) = (Some(5), 1);
    let nothing = ScanManifest::default();
    let now = counted(&["new"], &[]);
    let unchanged = ["1", "2", "3", "4"];
    let after = after(&nothing, Some(&now), &unchanged, &["new"], kept, vec![]);
    let options = &after.record().options;
    let ids: Vec<_> = options.iter().map(|o| o.option_id.as_str()).collect();
    assert_eq!(ids, ["a", "b"]);
    assert_eq!(after.record().assessed_places, Some(6), "it is counted");
}
