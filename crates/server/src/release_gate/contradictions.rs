//! Two statements of one package that can't both be read as true.
//!
//! * a convention "Followed consistently, no exceptions found" with places on the Departures sheet
//!   that depart from it, and a departure that counts more places than were checked,
//! * a line of "What is healthy" that praises a rule and says nothing of a rule on the same matter
//!   that reported a problem,
//! * a scorecard whose areas add up to another number than its total, with no word on why,
//! * a dependency Fix that names one version and shows another in its example,
//! * a first page and a README that say different things on who may share the package
//!   and rely on it.
//!
//! Each is read from the files of the package, never from the code that wrote them.

use std::collections::{BTreeMap, BTreeSet};

use super::archive::sheet_grid;
use super::counts_check::problem;
use super::plan_check::sheet;
use super::report::Problem;
use crate::report_export::neighbours::WithProblems;
use crate::report_export::AuditReportJson;
use crate::xlsx_export::vocabulary as v;

type Entries = BTreeMap<String, Vec<u8>>;

pub(super) fn contradictions(entries: &Entries, report: &AuditReportJson) -> Vec<Problem> {
    let Some(stem) = super::consistency::package_stem(entries) else {
        return Vec::new();
    };
    let name = camerata_api_types::package_paths::workbook_name(&stem);
    let Some(xlsx) = entries.get(&name) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for found in [
        conventions(xlsx),
        healthy_lines(xlsx, report),
        scorecard(xlsx),
        upgrades(xlsx, report),
    ] {
        match found {
            Ok(said) => out.extend(said.into_iter().map(|(at, what)| problem(&name, &at, what))),
            Err(e) => out.push(problem(&name, "statements that contradict each other", e)),
        }
    }
    out.extend(sharing(entries, report));
    out
}

/// The first page and the README give one answer to who may share the package and rely on it. The
/// names in it are the operator's, so the README is held to what the first page says and no name is
/// read.
fn sharing(entries: &Entries, report: &AuditReportJson) -> Option<Problem> {
    use camerata_api_types::package_paths::{Sharing, README_TXT};
    let one_line = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let readme = one_line(&String::from_utf8_lossy(entries.get(README_TXT)?));
    let note = one_line(&report.confidentiality.handling_note);
    let terms = Sharing::new("", "").terms();
    let begins = terms.split_once(". ").map_or("", |(first, _)| first);
    let what = "who may share the package and rely on it";
    let Some(at) = note.find(begins) else {
        let said = format!("it does not say {begins:?}");
        return Some(problem("PDF data, the first page", what, said));
    };
    let said = &note[at..];
    (!readme.contains(said)).then(|| {
        let missing = format!("it does not say {said:?}, as the first page does");
        problem(README_TXT, what, missing)
    })
}

type Said = Result<Vec<(String, String)>, String>;

/// The rows of `name` by the columns `wanted`, and by [`v::H_REPO`] when the sheet has one: a
/// package of one repo has none.
fn by_repo(xlsx: &[u8], name: &str, wanted: &[&str]) -> Result<Vec<(String, Vec<String>)>, String> {
    let mut with_repo = wanted.to_vec();
    with_repo.push(v::H_REPO);
    match sheet(xlsx, name, &with_repo) {
        Ok(rows) => Ok(rows
            .into_iter()
            .map(|mut row| (row.pop().unwrap_or_default(), row))
            .collect()),
        Err(_) => Ok(sheet(xlsx, name, wanted)?
            .into_iter()
            .map(|row| (String::new(), row))
            .collect()),
    }
}

fn conventions(xlsx: &[u8]) -> Said {
    let mut out = Vec::new();
    let mut departs = BTreeSet::new();
    let headers = [
        v::H_RULE_ID,
        v::H_CONVENTION_SOURCE,
        v::H_PLACES_DEPARTING,
        v::H_PLACES_CHECKED,
    ];
    for (repo, row) in by_repo(xlsx, v::DEPARTURES, &headers)? {
        let number = |cell: &str| cell.parse::<f64>().ok().map(|n| n as usize);
        // "7 of 7 places follow it. 1 place departs."
        if let Some((follow, checked)) = followed_of(&row[1]) {
            let departing = number(&row[2]).unwrap_or(0);
            if follow + departing > checked {
                out.push((
                    format!("sheet {:?}, {}", v::DEPARTURES, row[0]),
                    format!(
                        "{follow} of {checked} places are said to follow the convention and \
                         {departing} to depart from it"
                    ),
                ));
            }
        }
        departs.insert((repo, row[0].clone()));
    }
    for (repo, row) in by_repo(
        xlsx,
        v::YOUR_CONVENTIONS,
        &[v::H_RULE_ID, v::H_HOW_CONSISTENTLY],
    )? {
        let no_exception = [
            crate::xlsx_export::CONVENTION_STATUS_FOLLOWED,
            crate::xlsx_export::CONVENTION_STATUS_SET_BY_REVIEWER,
        ]
        .contains(&row[1].as_str());
        if no_exception && departs.contains(&(repo, row[0].clone())) {
            out.push((
                format!("sheet {:?}, {}", v::YOUR_CONVENTIONS, row[0]),
                format!(
                    "it reads {:?} and the {} sheet lists places that depart from it",
                    row[1],
                    v::DEPARTURES
                ),
            ));
        }
    }
    Ok(out)
}

/// The numbers of "N of M places follow it".
fn followed_of(note: &str) -> Option<(usize, usize)> {
    let (before, _) = note.split_once(" places follow it")?;
    let mut words = before.rsplit(' ');
    let checked = words.next()?.parse().ok()?;
    let follow = words.nth(1)?.parse().ok()?;
    Some((follow, checked))
}

fn healthy_lines(xlsx: &[u8], report: &AuditReportJson) -> Said {
    if report.whats_healthy.rules.is_empty() {
        return Ok(Vec::new());
    }
    let cells = sheet(xlsx, v::ALL_PROBLEMS, &[v::H_RULE_IDS])?;
    let with_problems: BTreeSet<&str> = cells
        .iter()
        .flat_map(|row| row[0].split([',', '\n', ' ']))
        .filter(|id| !id.is_empty())
        .collect();
    let titles = sheet(xlsx, v::RULES_CHECKED, &[v::H_RULE_ID, v::H_RULE])?;
    let found = WithProblems::of(
        titles
            .iter()
            .filter(|row| with_problems.contains(row[0].as_str()))
            .map(|row| (row[0].as_str(), row[1].as_str())),
    );
    Ok((report.whats_healthy.rules.iter())
        .flat_map(|rule| {
            let beside = found.beside(&rule.rule_id);
            beside
                .into_iter()
                .filter(|(id, _)| !rule.beside_line.contains(id))
                .map(|(id, _)| {
                    (
                        "PDF data, what is healthy".to_string(),
                        format!(
                            "{} is praised and {id}, a rule on the same matter, reported a \
                             problem that the line does not name",
                            rule.rule_id
                        ),
                    )
                })
                .collect::<Vec<_>>()
        })
        .collect())
}

fn scorecard(xlsx: &[u8]) -> Said {
    let grid = sheet_grid(xlsx, v::START_HERE)?;
    let first = |row: &Vec<String>| row.first().cloned().unwrap_or_default();
    let number = |row: &Vec<String>| {
        row.get(5)
            .and_then(|cell| cell.parse::<f64>().ok())
            .map_or(0, |n| n as usize)
    };
    let rows: Vec<&Vec<String>> = grid
        .iter()
        .skip_while(|row| first(row) != v::H_AREA)
        .skip(1)
        .collect();
    let Some(at) = rows.iter().position(|row| first(row) == "Total") else {
        return Ok(Vec::new());
    };
    let areas: usize = rows[..at].iter().map(|row| number(row)).sum();
    let total = number(rows[at]);
    let why = v::areas_add_up_line(areas, total);
    let said = rows.get(at + 1).is_some_and(|row| first(row) == why);
    Ok(if areas == total || !why.is_empty() && said {
        Vec::new()
    } else {
        vec![(
            format!("sheet {:?} scorecard", v::START_HERE),
            format!("the areas add up to {areas}, the total says {total} and no line says why"),
        )]
    })
}

/// The version a dependency Fix has in its name is the one version of its other texts. Only names
/// the engine wrote are read: a person may name an upgrade as they like.
fn upgrades(xlsx: &[u8], report: &AuditReportJson) -> Said {
    let named_by_the_engine: BTreeSet<&str> = report
        .sub_group_patterns
        .iter()
        .filter(|p| p.is_dependency && !p.named_by_a_person)
        .map(|p| p.group.as_str())
        .collect();
    let headers = [v::H_FIX_ID, v::H_FIX, v::H_WHAT_TO_DO, v::H_GENERAL_ADVICE];
    Ok(sheet(xlsx, v::FIX_PLAN, &headers)?
        .iter()
        .filter(|row| named_by_the_engine.contains(row[0].as_str()))
        .filter_map(|row| {
            // A Fix that moves several packages has a version for each.
            let mut named = versions(&row[1]);
            let version = named.pop_first().filter(|_| named.is_empty())?;
            let other = versions(&format!("{} {}", row[2], row[3]))
                .into_iter()
                .find(|other| *other != version)?;
            Some((
                format!("sheet {:?}, {}", v::FIX_PLAN, row[0]),
                format!("the fix is named {:?} and its text says {other}", row[1]),
            ))
        })
        .collect())
}

/// Every version a text says to go to: "to >= 4.18.0" and "to 4.18.0".
fn versions(text: &str) -> BTreeSet<String> {
    text.split(" to ")
        .skip(1)
        .filter_map(|rest| {
            rest.trim_start_matches(">=")
                .split_whitespace()
                .next()
                .map(|word| word.trim_end_matches(['.', ',', ';', ':', ')']))
                .filter(|word| word.starts_with(|c: char| c.is_ascii_digit()) && word.contains('.'))
                .map(str::to_string)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_and_numbers_are_read_from_the_words_of_the_package() {
        assert_eq!(
            Vec::from_iter(versions(
                "Upgrade qs from 6.0.1 to >= 6.2.0. Move it to 6.2.1."
            )),
            ["6.2.0", "6.2.1"]
        );
        assert!(versions("Move the 3 calls to 2 files.").is_empty());
        assert_eq!(
            followed_of("Observed in your code: 7 of 7 places follow it. 1 place departs."),
            Some((7, 7))
        );
        assert_eq!(followed_of("Observed in your code at 7 places."), None);
    }
}
