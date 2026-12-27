//! The rows about one rule's ways after a rescan (#1839): whatever was counted before and now,
//! no two of them contradict each other.

use camerata_api_types::audit::{CensusPlace, ObservedOptionUsage, OptionCensus, StandardSource};

use super::*;
use crate::ai_audit::{no_convention_findings, RuleRecommendation};
use crate::conventions::followed_row;

const REPO: &str = "acme/app";
const RULE: &str = "ARCH-WAYS-1";

/// The record of a rule with the ways A and B, each with the files its places are in, as an
/// inspection of these files makes it.
fn counted(a: &[&str], b: &[&str]) -> RuleConvention {
    let option = |id: &str, files: &[&str]| OptionCensus {
        option_id: id.to_string(),
        label: format!("way {id}"),
        count: Some(files.len()),
        places: files
            .iter()
            .map(|path| CensusPlace {
                path: path.to_string(),
                line: 4,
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
    } else if rows.is_empty() {
        rows.extend(followed_row(c));
    }
    conventions::tag(&mut rows, &mut [c.clone()]);
    rows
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
        assert_eq!(
            after.texts(),
            [(
                "new",
                "This place uses \"way b\". Most of the code follows \"way a\"."
            )]
        );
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

    // Every file that did it the old way changed.
    let after = rescan(&before, Some(&now), &["5"], &["6", "7", "8"], true);
    let way = after.way().unwrap();
    assert!(is_no_single_way(way), "a full inspection decides: {way:?}");
    assert_eq!(way.snippet, "way b (4 sites)");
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
    assert!(!split.record().places_recorded);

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
        line: 4,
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
