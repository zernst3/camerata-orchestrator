//! One word instead of another: the code reads `SHOP_DB_DATABASE`, and the file that starts the app
//! sets `SHOP_DB_NAME`. The words don't show that both are one. That each side has one name left over
//! does, when all their other settings of the kind have their other end.

use std::collections::BTreeSet;

use super::form::{Ends, Kind, Set, SettingName};
use super::names::near;

/// All words but the last.
fn family(name: &SettingName) -> Option<&str> {
    Some(name.as_str().rsplit_once('_')?.0)
}

/// The only name of the family of `name` that files set for the app and nobody reads, when `name` is
/// the only one that the code reads and nobody sets.
pub(super) fn other_half<'e>(
    (unit, name): (&str, &SettingName),
    unused: &[&'e Set],
    unset: &[(&str, &SettingName)],
    ends: &Ends,
) -> Option<&'e Set> {
    let own = family(name)?;
    let is_of_it = |other: &SettingName| family(other) == Some(own);
    // A longer name of the family belongs to it too: `SHOP_DB_POOL_SIZE`.
    let is_near_it = |other: &SettingName| {
        let rest = other.as_str().strip_prefix(own);
        rest.is_some_and(|rest| rest.starts_with('_'))
    };
    // A program may get all it needs from a compose file, without an example.
    let is_set = |n: &SettingName| ends.sets.iter().any(|s| s.name == *n);
    let mut open = unset
        .iter()
        .filter(|(u, n)| *u == unit && is_near_it(n) && !is_set(n))
        .map(|(_, n)| *n);
    if open.next() != Some(name) || open.next().is_some() {
        return None;
    }
    let is_sure_place = |set: &Set| match set.kind {
        Kind::Example | Kind::EnvFile => true,
        Kind::Started => {
            let line = (set.place.file.clone(), set.place.line);
            let has = ends.own_starts.get(&line);
            has.is_some_and(|has| !has.is_empty())
        }
        _ => false,
    };
    let left: Vec<&'e Set> = unused
        .iter()
        .copied()
        .filter(|s| is_near_it(&s.name))
        .collect();
    let set = *left.iter().find(|s| is_sure_place(s))?;
    let is_one = left.iter().all(|s| s.name == set.name) && is_of_it(&set.name);
    // The file gives the app other settings of the same family, and the app reads them.
    let is_read = |n: &SettingName| ends.reads.iter().any(|r| r.name == *n);
    let beside = ends.sets.iter().filter(|s| s.place.file == set.place.file);
    let beside: BTreeSet<&SettingName> = beside.map(|s| &s.name).filter(|n| is_read(n)).collect();
    let first = |n: &SettingName| n.as_str().split('_').next().map(str::to_string);
    let of_the_app = beside.iter().filter(|n| first(n) == first(name)).count();
    let is_used_there = own.contains('_') && beside.iter().any(|n| is_near_it(n));
    let is_used_there = is_used_there || of_the_app >= 2;
    let is_asked = ends.asked_by_tests.contains(&set.name) || ends.put_together.contains(&set.name);
    // `SHOP_SENDER` is like `SHOP_MAIL_SENDER`, and so no other half of `SHOP_URL`.
    let mut others = ends.reads.iter().map(|r| &r.name).filter(|n| *n != name);
    let is_of_another = others.any(|n| near(n.as_str(), set.name.as_str()).is_some());
    let is_free = !is_asked && !is_of_another;
    (is_one && is_used_there && is_free && set.unit == unit).then_some(set)
}
