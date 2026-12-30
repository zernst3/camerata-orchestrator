//! A setting that the code itself sets, `os.environ["MAIL_TOKN"] = token`, and nobody reads, beside one
//! that the code reads.

use std::collections::BTreeSet;

use super::compare::is_file_beside;
use super::form::{Ends, Kind, Near, Set, SettingName};
use super::mentions::is_for_a_try;
use super::names::{is_other_order, near};

/// What only the code of the app sets, and nobody reads, names or tells about.
fn sets(ends: &Ends) -> impl Iterator<Item = &Set> {
    let read: BTreeSet<&SettingName> = ends.reads.iter().map(|r| &r.name).collect();
    let others = ends.sets.iter().chain(&ends.given);
    let others = others.filter(|s| s.kind != Kind::Code).map(|s| &s.name);
    let named: BTreeSet<&SettingName> = others.collect();
    let by_code = ends.sets.iter().filter(|s| s.kind == Kind::Code);
    by_code.filter(move |s| {
        let name = &s.name;
        !(read.contains(name)
            || named.contains(name)
            || ends.used.contains(name)
            || ends.used_beside.contains(name)
            || ends.used_by_tests.contains(name)
            || ends.on_pages.contains(name)
            || is_for_a_try(&s.place.file)
            || is_file_beside(&s.place.file))
    })
}

/// Their names.
pub(super) fn names(ends: &Ends) -> BTreeSet<&SettingName> {
    sets(ends).map(|s| &s.name).collect()
}

/// The place where the code sets another spelling of `name`, and whether that is sure. A program that
/// the code starts may have a setting of nearly the same name, so the wrong word has to be one that
/// stands nowhere else.
pub(super) fn another_spelling<'e>(
    ends: &'e Ends,
    (unit, name): (&str, &SettingName),
) -> Option<(&'e Set, bool)> {
    let mut found = sets(ends).filter(|s| s.unit == unit);
    let set = found.find(|s| {
        let other = s.name.as_str();
        near(name.as_str(), other) == Some(Near::Slip) || is_other_order(name.as_str(), other)
    })?;
    Some((set, ends.odd.contains(&set.name)))
}
