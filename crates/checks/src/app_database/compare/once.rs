//! What stays open for one cause is one point, with every name it is about and the number of its
//! places.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use camerata_api_types::app_database::NotCompared;

use super::reasons;
use crate::app_database::models::NAMED_BY_A_MODEL;
use crate::app_database::sql_files::OTHER_KIND;

/// Whether the reason is one thing to look at, whatever tables it leaves open. They stand in one
/// point, and all of them are named in it.
fn is_of_all_tables(reason: &str) -> bool {
    let whole = [OTHER_KIND, NAMED_BY_A_MODEL];
    reason == reasons::NOT_DESCRIBED || whole.iter().any(|why| reason.contains(why))
}

/// The same name that stays open for the same reason stands here once, at its first place, with
/// how many other places have it.
pub(super) fn each_once(mut all: Vec<NotCompared>) -> Vec<NotCompared> {
    all.sort();
    all.dedup();
    let mut found: Vec<NotCompared> = Vec::with_capacity(all.len());
    let mut known: HashMap<(String, String, String), usize> = HashMap::new();
    let mut tables: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
    for one in all {
        let is_of_all = is_of_all_tables(&one.reason);
        let is_one_cause = one.reason == reasons::KEY_REMOVED
            || one.reason.starts_with(reasons::NOTHING_IN_SCHEMA);
        let name = match &one.name {
            Some(_) if is_one_cause || is_of_all => String::new(),
            Some(name) => name.clone(),
            // A repository without schema files is one open question too.
            None if one.reason == reasons::NO_SCHEMA => String::new(),
            // So is one function that many queries go through.
            None if one.reason.starts_with("it is handed to `") => String::new(),
            None => {
                found.push(one);
                continue;
            }
        };
        let of = one.name.clone().filter(|_| is_of_all);
        // `it may exist: ... (schema.ts line 22)`: the place is another one each time.
        let reason = match is_of_all && one.reason.contains(NAMED_BY_A_MODEL) {
            true => NAMED_BY_A_MODEL.to_string(),
            false => one.reason.clone(),
        };
        let at = match known.entry((one.repo.clone(), name, reason)) {
            Entry::Occupied(at) => {
                found[*at.get()].more += 1 + one.more;
                *at.get()
            }
            Entry::Vacant(at) => {
                found.push(one);
                *at.insert(found.len() - 1)
            }
        };
        if let Some(of) = of {
            tables.entry(at).or_default().insert(of);
        }
    }
    for (at, names) in tables {
        // `users.name, email` is one of them already.
        let has_lists = names.iter().any(|name| name.contains(", "));
        let between = if has_lists { "; " } else { ", " };
        found[at].name = Some(names.into_iter().collect::<Vec<_>>().join(between));
    }
    found
}
