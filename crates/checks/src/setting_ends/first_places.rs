//! Which places a line names first. On a large app a line ends with "and 49 more", and a name that has
//! something like it on the other side may stand among those. The others are nothing to look at.

use super::form::Comparison;
use super::names::near;

/// Whether two names may be one: they are like each other, or all their words but one are the same.
fn is_related(one: &str, other: &str) -> bool {
    crate::ends_stop::look();
    let is_but_one = || {
        let (a, b) = (one.split('_'), other.split('_'));
        let is_as_long = a.clone().count() == b.clone().count() && a.clone().count() >= 3;
        is_as_long && a.zip(b).filter(|(a, b)| a != b).count() == 1
    };
    near(one, other).is_some() || is_but_one()
}

/// Put the names that may be the other half of one on the other side in front.
pub(super) fn sort(found: &mut Comparison) {
    let set = found.set_and_not_used.iter().chain(&found.only_written);
    let set: Vec<String> = set.map(|s| s.name.as_str().to_string()).collect();
    let read: Vec<String> = found
        .left_out
        .iter()
        .chain(&found.not_compared)
        .map(|n| &n.name)
        .chain(found.missing.iter().map(|m| &m.name))
        .map(|name| name.as_str().to_string())
        .collect();
    let has_one = |all: &[String], name: &str| all.iter().any(|other| is_related(other, name));
    let is_alone = |name: &str| !has_one(&read, name);
    found
        .set_and_not_used
        .sort_by_cached_key(|s| is_alone(s.name.as_str()));
    found
        .only_written
        .sort_by_cached_key(|s| is_alone(s.name.as_str()));
    found
        .left_out
        .sort_by_cached_key(|n| !has_one(&set, n.name.as_str()));
}
