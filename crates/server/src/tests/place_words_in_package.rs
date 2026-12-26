//! What the workbook says of places that belong to two rows (#1801): a Fix never shares more
//! places than it has, and a place that departs itself is not called "also affected".

use super::client_package::{finding, inspected, released, ClientPackage};
use crate::onboard::MergedLocation;
use crate::xlsx_export::vocabulary as v;
use camerata_api_types::audit::{DeviationKind, FindingKind};

const REPO: &str = "acme/app";

/// The number in "2 places with Fix ...", once for each line of the cell.
fn shared(cell: &str) -> Vec<usize> {
    cell.lines()
        .map(|line| {
            let n = line.split(' ').next().unwrap();
            n.parse().unwrap_or_else(|_| panic!("a number in {line:?}"))
        })
        .collect()
}

fn fix_plan(package: &ClientPackage) -> Vec<(usize, Vec<usize>)> {
    let places = package.column(v::FIX_PLAN, v::H_PLACES);
    let shares = package.column(v::FIX_PLAN, v::H_SHARES_PLACES_WITH);
    places
        .iter()
        .zip(&shares)
        .map(|(places, shares)| (places.parse().unwrap(), shared(shares)))
        .collect()
}

/// Two rules that each have the whole file, lines of it and a place of their own elsewhere, so
/// neither list holds the other one.
#[test]
fn a_fix_never_shares_more_places_than_it_has() {
    let rows = vec![
        finding(REPO, "SYN-A-1", "src/a.ts", 0, "low"),
        finding(REPO, "SYN-A-1", "src/a.ts", 3, "low"),
        finding(REPO, "SYN-A-1", "src/b.ts", 1, "low"),
        finding(REPO, "SYN-B-1", "src/a.ts", 0, "low"),
        finding(REPO, "SYN-B-1", "src/a.ts", 7, "low"),
        finding(REPO, "SYN-B-1", "src/a.ts", 8, "low"),
        finding(REPO, "SYN-B-1", "src/c.ts", 1, "low"),
    ];
    let mut plan = fix_plan(&released(inspected(REPO, rows), None));
    plan.sort();
    assert_eq!(
        plan,
        [(3, vec![2]), (4, vec![3])],
        "each Fix says how many of its own places the other holds"
    );
}

/// One whole-file place against two lines of the file and one elsewhere.
#[test]
fn a_whole_file_fix_shares_its_one_place_and_the_other_fix_its_two_lines() {
    let rows = vec![
        finding(REPO, "SYN-A-1", "src/a.ts", 0, "low"),
        finding(REPO, "SYN-B-1", "src/a.ts", 3, "medium"),
        finding(REPO, "SYN-B-1", "src/a.ts", 6, "medium"),
        finding(REPO, "SYN-B-1", "src/b.ts", 3, "medium"),
    ];
    let mut plan = fix_plan(&released(inspected(REPO, rows), None));
    plan.sort();
    assert_eq!(plan, [(1, vec![1]), (3, vec![2])]);
}

fn departure(line: usize) -> crate::onboard::Finding {
    crate::onboard::Finding {
        kind: Some(FindingKind::Deviation(DeviationKind {
            deviating_sites: 2,
            assessed_sites: Some(47),
            convention_option_id: None,
            convention_label: "URI-versioned endpoints".to_string(),
            standard_source: None,
            differs_from_default: None,
            following_sites: None,
        })),
        ..finding(REPO, "SYN-WAY-1", "src/api/users.rs", line, "low")
    }
}

/// A departure at line 4 with `consequences` merged into it.
fn departure_with(consequences: &[usize]) -> crate::onboard::Finding {
    let mut row = departure(4);
    row.also_locations = consequences
        .iter()
        .map(|line| {
            MergedLocation::site(
                REPO.to_string(),
                "src/api/users.rs".to_string(),
                *line,
                "SYN-WAY-1".to_string(),
                "router.get(\"/users\")".to_string(),
                true,
            )
        })
        .collect();
    row
}

#[test]
fn a_place_that_departs_itself_is_not_called_also_affected() {
    let rows = vec![departure_with(&[31, 40]), departure(31)];
    let package = released(inspected(REPO, rows), None);
    let cells = package.column(v::DEPARTURES, v::H_WHERE);
    let mut places: Vec<&str> = cells[0].lines().collect();
    places.sort_unstable();
    assert_eq!(
        places,
        [
            "src/api/users.rs:31",
            "src/api/users.rs:4",
            // Nothing names line 40 itself: the label stays.
            "src/api/users.rs:40 (also affected)",
        ]
    );
}
