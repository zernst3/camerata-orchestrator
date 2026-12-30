//! One word instead of another: the code reads `SHOP_DB_DATABASE`, and the file that starts the app
//! sets `SHOP_DB_NAME`. The words don't show that both are one. That each side has one name left over
//! does, when all their other settings of the kind have their other end.

use super::form::{Ends, Kind, Set, SettingName};

/// All words but the last, when they are two or more.
fn family(name: &SettingName) -> Option<&str> {
    let (family, _) = name.as_str().rsplit_once('_')?;
    family.contains('_').then_some(family)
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
    let mut beside = ends.sets.iter().filter(|s| s.place.file == set.place.file);
    let is_used_there = beside.any(|s| is_near_it(&s.name) && is_read(&s.name));
    let is_asked = ends.asked_by_tests.contains(&set.name) || ends.put_together.contains(&set.name);
    (is_one && is_used_there && !is_asked && set.unit == unit).then_some(set)
}
