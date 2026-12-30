//! Tables whose files are behind the database.
//!
//! Where somebody changes the database by hand, a column that no file makes may well be there. One
//! table is held to be such a one when its SQL files themselves name a column that they never make,
//! or, in an app that uses [`SEVERAL`] tables made by no file, when more than one place or name
//! points to it. A name that stands in one place beside a near one that others use is a mistake
//! there too, and so is one that the types of the live database lack.
//!
//! What a new row of such a table leaves out is told with it, not for certain.

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::app_database::{Difference, LiveName, Name, NotCompared, Place, What, Why};

use crate::message_ends::near::distance;

/// The tables of one repository, each with the columns that no file makes.
pub(super) type Behind = BTreeMap<(String, Name), BTreeSet<String>>;

/// What the pass knows beside the differences.
pub(super) struct Known<'k> {
    /// Whether the files describe the database at all.
    pub(super) is_described: bool,
    pub(super) in_sql: BTreeSet<&'k LiveName>,
    /// The columns that queries ask for and that are there.
    pub(super) there: &'k BTreeSet<(Name, String)>,
}

pub(super) fn tables(differences: &[Difference], known: &Known<'_>) -> Behind {
    let mut places: BTreeMap<(&str, &Name, &str), BTreeSet<&Place>> = BTreeMap::new();
    for one in differences {
        if let Some(name) = never_made(one) {
            let of = (one.repo.as_str(), &one.of, name);
            places.entry(of).or_default().insert(&one.place);
        }
    }
    // A name that no other one is near, asked at the same place: the whole row is of a newer table.
    let far: BTreeSet<(&str, &Name, &Place)> = (places.iter())
        .filter(|((_, of, name), _)| !has_a_near_one(of, name, known))
        .flat_map(|((repo, of, _), places)| places.iter().map(|place| (*repo, *of, *place)))
        .collect();
    let mut found = Behind::new();
    let mut signs = BTreeSet::new();
    for ((repo, of, name), places) in places {
        let is_in_sql = known
            .in_sql
            .iter()
            .any(|one| one.of == *of && one.part.as_deref() == Some(name));
        let is_with_others = places.iter().any(|place| far.contains(&(repo, of, *place)));
        if !is_in_sql && places.len() == 1 && has_a_near_one(of, name, known) && !is_with_others {
            continue;
        }
        let table = (repo.to_string(), of.clone());
        let names = found.entry(table.clone()).or_default();
        names.insert(name.to_string());
        let is_several = names.len() > 1 || places.len() > 1;
        if is_in_sql || (!known.is_described && is_several) {
            signs.insert(table);
        }
    }
    found.retain(|table, _| signs.contains(table));
    found
}

fn has_a_near_one(of: &Name, name: &str, known: &Known<'_>) -> bool {
    let mut there = known.there.iter().filter(|(table, _)| table == of);
    there.any(|(_, column)| distance(name, column).is_some())
}

/// The column that the difference says no file makes.
fn never_made(one: &Difference) -> Option<&str> {
    let is_one = one.what == What::Column
        && matches!(one.why, Why::NeverMade)
        && !one.by_model
        && !one.not_in_types
        && one.other_spelling.is_none();
    one.name.as_deref().filter(|_| is_one)
}

/// Whether a new row leaves out a column that it needs by the files. Where they are behind, the
/// database may need another one by now.
fn is_left_out(one: &Difference) -> bool {
    one.what == What::ColumnLeftOut && !one.by_model && matches!(one.why, Why::Needed)
}

/// Whether the difference is one that such a table explains.
pub(super) fn explains(behind: &Behind, one: &Difference) -> bool {
    let table = (one.repo.clone(), one.of.clone());
    if is_left_out(one) {
        return behind.contains_key(&table);
    }
    let name = never_made(one);
    name.is_some_and(|name| behind.get(&table).is_some_and(|names| names.contains(name)))
}

/// One open point for each table, at the first place that asks for one of its columns.
pub(super) fn said(behind: &Behind, differences: &[Difference]) -> Vec<NotCompared> {
    let mut all = Vec::new();
    for ((repo, of), names) in behind {
        let of_it = || {
            let own = differences
                .iter()
                .filter(|one| one.repo == *repo && one.of == *of);
            own.filter(|one| explains(behind, one))
        };
        let places: BTreeSet<&Place> = of_it().map(|one| &one.place).collect();
        let Some(first) = places.first() else {
            continue;
        };
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let left_out = of_it().filter(|one| is_left_out(one));
        let left_out: BTreeSet<&str> = left_out.filter_map(|one| one.name.as_deref()).collect();
        let left_out: Vec<&str> = left_out.into_iter().collect();
        let also = match left_out.is_empty() {
            true => String::new(),
            false => format!(
                ". New rows leave out {}, which the files need",
                left_out.join(", ")
            ),
        };
        all.push(NotCompared {
            repo: repo.clone(),
            place: (*first).clone(),
            name: Some(of.to_string()),
            reason: format!(
                "the schema files are behind the database for this table: no file makes {}, and \
                 more than one sign says that the database has it{also}",
                names.join(", ")
            ),
            more: places.len() - 1,
        });
    }
    all
}
