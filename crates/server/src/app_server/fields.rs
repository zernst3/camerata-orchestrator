//! The names both sides show, for a call and the address that answers it (#1776).
//!
//! A name is lacking only when the other side shows all of its names. What either side leaves
//! open is not compared, with the reason. One that the other side has at another level
//! (`data.items` for `items`) comes with that place.

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::app_server::{Call, Fields, OtherLevel, Route, Shown, What};

pub const SENDS_NOT_SHOWN: &str =
    "the code does not show all names the app sends, or the ones the server needs";
pub const READS_NOT_SHOWN: &str =
    "the code does not show the names the app reads, or all the ones the server answers with";
pub const INSIDE_NOT_SHOWN: &str = "the code does not show what is inside one of the names";

/// What comparing the names of one call gave.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Compared {
    /// The names one side lacks.
    pub lacking: Vec<Lacking>,
    /// Why some names were not compared. Empty when all were.
    pub left_out: Vec<&'static str>,
}

/// Names one side lacks, sorted.
#[derive(Debug, PartialEq, Eq)]
pub struct Lacking {
    pub what: What,
    pub names: Vec<String>,
    /// How the other side writes each of them, when only the spelling differs. Empty otherwise.
    pub other_spelling: Vec<String>,
    /// Which of the names the other side has at another level.
    pub other_level: Vec<OtherLevel>,
    /// Whether that is so because everything the other side has stands at another level.
    pub whole_moved: bool,
}

pub fn compare(call: &Call, route: &Route) -> Compared {
    let mut out = Compared::default();
    out.side(What::NotSent, &route.needs, &call.sends, SENDS_NOT_SHOWN);
    out.side(What::NotGiven, &call.reads, &route.gives, READS_NOT_SHOWN);
    out
}

impl Compared {
    fn side(
        &mut self,
        what: What,
        wanted: &Shown<Fields>,
        there: &Shown<Fields>,
        not_shown: &'static str,
    ) {
        // A side that wants no name is content with whatever there is.
        if matches!(wanted.get(), Some(wanted) if wanted.all && wanted.names.is_empty()) {
            return;
        }
        let (Some(wanted), Some(there)) = (wanted.get(), there.get()) else {
            self.left_out.push(not_shown);
            return;
        };
        // One that may want more than it shows is compared as far as it goes, and says so.
        if !wanted.all || !there.all {
            self.left_out.push(not_shown);
        }
        if !there.all {
            return;
        }
        // A serializer, a setting or a helper may change how a name is written, so a name in
        // another spelling is a question of its own.
        let (mut nowhere, mut spelled) = (Vec::new(), BTreeMap::new());
        let mut other_level: BTreeMap<&String, OtherLevel> = BTreeMap::new();
        let mut one_stands_here = false;
        for name in &wanted.names {
            match lacks(name, there) {
                Lacks::No => one_stands_here = true,
                Lacks::Name(outer) => {
                    if let Some(other) = in_another_spelling(&outer, there) {
                        spelled.insert(outer, other);
                    } else if let Some(found) = at_another_level(name, there) {
                        other_level.insert(name, found);
                    } else {
                        nowhere.push((outer, name));
                    }
                }
                Lacks::InsideNotShown => {
                    one_stands_here = true;
                    if !self.left_out.contains(&INSIDE_NOT_SHOWN) {
                        self.left_out.push(INSIDE_NOT_SHOWN);
                    }
                }
            }
        }
        // The one name of the other side may hold everything that is wanted, unless it is known to
        // be one of the names itself.
        let mut gone = Vec::new();
        for (outer, name) in nowhere {
            match may_hold_it(name, wanted, there) {
                Some(held)
                    if !other_level
                        .values()
                        .any(|l| l.at == held.at && !l.inside_not_shown) =>
                {
                    other_level.insert(name, held);
                }
                _ => gone.push((outer, name)),
            }
        }
        // A name inside one that is named goes with it.
        let outer: Vec<String> = other_level.keys().map(|n| format!("{n}.")).collect();
        other_level.retain(|name, _| !outer.iter().any(|outer| name.starts_with(outer)));
        let mut names: BTreeSet<String> = other_level.keys().map(|n| n.to_string()).collect();
        for (outer, name) in gone {
            // Names of the same group stand at another level, so the group is not what is missing.
            let of_group = |n: &&&String| n.starts_with(&format!("{outer}."));
            match other_level.keys().find(of_group) {
                None => names.insert(outer),
                Some(moved) if moved.starts_with(&format!("{name}.")) => false,
                Some(_) => names.insert(name.clone()),
            };
        }
        let (spelled, other_spelling): (Vec<_>, Vec<_>) = spelled.into_iter().unzip();
        let other_level: Vec<OtherLevel> = other_level.into_values().collect();
        // A name that stands where it is looked for shows that nothing was moved as a whole.
        let whole_moved = !one_stands_here
            && spelled.is_empty()
            && whole_moved(&names, &other_level, wanted, there);
        for (names, other_spelling, other_level, whole_moved) in [
            (
                names.into_iter().collect(),
                Vec::new(),
                other_level,
                whole_moved,
            ),
            (spelled, other_spelling, Vec::new(), false),
        ] {
            if !names.is_empty() {
                self.lacking.push(Lacking {
                    what,
                    names,
                    other_spelling,
                    other_level,
                    whole_moved,
                });
            }
        }
    }
}

/// The name of the other side that is `name` in another spelling: `due_date`, `dueDate`,
/// `DUE_DATE` and `due-date` are one name to whatever converts them.
fn in_another_spelling(name: &str, there: &Fields) -> Option<String> {
    let deep = name.split('.').count();
    there.names.iter().find_map(|other| {
        let own: Vec<&str> = other.split('.').take(deep).collect();
        let same = own.len() == deep
            && own
                .iter()
                .zip(name.split('.'))
                .all(|(a, b)| plain(a) == plain(b));
        same.then(|| own.join("."))
    })
}

/// One part of a name without what its spelling adds.
fn plain(part: &str) -> String {
    let letters = part.chars().filter(|c| c.is_alphanumeric());
    letters.flat_map(char::to_lowercase).collect()
}

/// Where `there` has `name` when it is not at the level that `wanted` looks at: further inside
/// (`items` stands at `data.items`), or without its first parts (`data.items` stands at `items`).
fn at_another_level(name: &str, there: &Fields) -> Option<OtherLevel> {
    fn parts(name: &str) -> Vec<String> {
        name.split('.').map(plain).collect()
    }
    let own = parts(name);
    let ends = |n: &str| -> Vec<usize> { n.match_indices('.').map(|(at, _)| at).collect() };
    let places: BTreeSet<&str> = there
        .names
        .iter()
        .flat_map(|n| ends(n).into_iter().chain([n.len()]).map(|end| &n[..end]))
        .collect();
    let of = |fits: &dyn Fn(&[String]) -> bool| -> Vec<String> {
        let found = places.iter().filter(|place| fits(&parts(place)));
        found.map(|place| place.to_string()).collect()
    };
    let deeper = of(&|place| place.len() > own.len() && place.ends_with(&own));
    let without = (1..own.len()).map(|n| of(&|place| *place == own[n..]));
    let at = [deeper]
        .into_iter()
        .chain(without)
        .find(|at| !at.is_empty())?;
    Some(OtherLevel {
        name: name.to_string(),
        at,
        inside_not_shown: false,
    })
}

/// The one name `there` has, when nothing shows what is inside it and `name` is nowhere else.
fn may_hold_it(name: &str, wanted: &Fields, there: &Fields) -> Option<OtherLevel> {
    match &there.names[..] {
        [one] if !one.contains('.') && !wanted.names.contains(one) => Some(OtherLevel {
            name: name.to_string(),
            at: vec![one.clone()],
            inside_not_shown: true,
        }),
        _ => None,
    }
}

/// The names that programs wrap a whole answer or request in.
const WRAPPERS: &[&str] = &["data", "result", "payload", "body"];

/// Whether the names `found` elsewhere are there because the whole answer or request moved. `id` at
/// `customer.id` is most often another record's number, so one like-named field shows nothing: the
/// part around it has to be a known wrapper, or it has to hold everything the other side has and
/// at least two names, and all that are `wanted` (`names` are the ones that differ).
fn whole_moved(
    names: &BTreeSet<String>,
    found: &[OtherLevel],
    wanted: &Fields,
    there: &Fields,
) -> bool {
    let mut moves = found.iter().map(|one| match &one.at[..] {
        [at] if !one.inside_not_shown => moved(&one.name, at),
        _ => None,
    });
    let Some(Some((outer, deeper))) = moves.next() else {
        return false;
    };
    if !moves.all(|other| other == Some((outer, deeper))) {
        return false;
    }
    let inside = |name: &str| name.starts_with(&format!("{outer}."));
    let missing = |name: &&String| !found.iter().any(|one| one.name == **name);
    let mut missing = names.iter().filter(missing);
    if outer
        .split('.')
        .all(|part| WRAPPERS.contains(&plain(part).as_str()))
    {
        // One of the group that is nowhere shows that the group is not simply one level higher.
        return deeper || !missing.any(|name| inside(name));
    }
    // A list's name around the names (`orders.total`) makes them those of one entry.
    deeper
        && found.len() > 1
        && missing.next().is_none()
        && wanted.all
        && !outer.ends_with(['s', 'S'])
        && there.names.iter().all(|name| name == outer || inside(name))
}

/// The part that stands around one of the two and not around the other, and whether it stands around
/// `at`.
fn moved<'a>(name: &'a str, at: &'a str) -> Option<(&'a str, bool)> {
    let parts = |n: &str| n.split('.').count();
    let (own, there) = (parts(name), parts(at));
    let long = if there > own { at } else { name };
    let (end, _) = long
        .match_indices('.')
        .nth(own.abs_diff(there).checked_sub(1)?)?;
    Some((&long[..end], there > own))
}

enum Lacks {
    No,
    /// The outermost name that is missing.
    Name(String),
    InsideNotShown,
}

fn lacks(name: &str, there: &Fields) -> Lacks {
    let inside = |outer: &str| {
        there.names.iter().any(|n| {
            n.strip_prefix(outer)
                .is_some_and(|rest| rest.starts_with('.'))
        })
    };
    let ends = name
        .match_indices('.')
        .map(|(at, _)| at)
        .chain([name.len()]);
    let mut outer: Option<&str> = None;
    for end in ends {
        let here = &name[..end];
        if outer.is_some_and(|outer| !inside(outer)) {
            return Lacks::InsideNotShown;
        }
        if !there.names.iter().any(|n| n == here) && !inside(here) {
            return Lacks::Name(here.to_string());
        }
        outer = Some(here);
    }
    Lacks::No
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(names: &[&str], all: bool) -> Shown<Fields> {
        Shown::Shown(Fields {
            names: names.iter().map(|n| n.to_string()).collect(),
            all,
        })
    }

    fn side(wanted: &Shown<Fields>, there: &Shown<Fields>) -> (Vec<String>, Vec<&'static str>) {
        let mut out = Compared::default();
        out.side(What::NotGiven, wanted, there, READS_NOT_SHOWN);
        let names = out.lacking.into_iter().flat_map(|l| l.names).collect();
        (names, out.left_out)
    }

    #[test]
    fn a_name_in_another_spelling_is_kept_apart_from_one_that_is_gone() {
        let wanted = fields(&["due_date", "total", "ship_to.zip"], true);
        let there = fields(&["dueDate", "id", "shipTo.zip"], true);
        let mut out = Compared::default();
        out.side(What::NotGiven, &wanted, &there, READS_NOT_SHOWN);
        let found: Vec<(Vec<&str>, Vec<&str>)> = out
            .lacking
            .iter()
            .map(|l| {
                (
                    l.names.iter().map(String::as_str).collect(),
                    l.other_spelling.iter().map(String::as_str).collect(),
                )
            })
            .collect();
        assert_eq!(
            found,
            [
                (vec!["total"], vec![]),
                (vec!["due_date", "ship_to"], vec!["dueDate", "shipTo"]),
            ]
        );
    }

    /// Whether the names that `side` finds elsewhere are certain to be the ones that are meant.
    fn certain(wanted: &[&str], there: &[&str]) -> bool {
        let mut out = Compared::default();
        let (wanted, there) = (fields(wanted, true), fields(there, true));
        out.side(What::NotGiven, &wanted, &there, READS_NOT_SHOWN);
        let [lacking] = &out.lacking[..] else {
            panic!("{:?}", out.lacking);
        };
        assert!(!lacking.other_level.is_empty(), "{lacking:?}");
        lacking.whole_moved
    }

    #[test]
    fn a_like_named_field_of_another_record_is_no_certain_place() {
        for (wanted, there) in [
            // The customer's number is not the order's.
            (
                &["id", "total"][..],
                &["total", "customer.id", "customer.name"][..],
            ),
            (&["customer.id", "customer.name"], &["id", "name"]),
            (&["owner.name"], &["name"]),
            (&["total"], &["orders.total"]),
            (&["id"], &["customer.id"]),
            (&["id", "total"], &["orders.id", "orders.total"]),
            // A name that stands where it is looked for: the answer was not moved.
            (&["data", "items"], &["data.items"]),
            (&["ok", "items"], &["ok", "data.items"]),
            // Something beside the part that would be the wrapper.
            (&["id", "name"], &["customer.id", "customer.name", "total"]),
            // One of them is nowhere.
            (&["id", "name", "zip"], &["customer.id", "customer.name"]),
            (&["data.items", "data.page"], &["items", "total"]),
            (&["total"], &["net.total", "tax.total"]),
            (&["items"], &["data"]),
        ] {
            assert!(!certain(wanted, there), "{wanted:?} {there:?}");
        }
    }

    #[test]
    fn an_answer_that_moved_as_a_whole_is_certain() {
        for (wanted, there) in [
            (&["items"][..], &["data.items", "data.total", "ok"][..]),
            (&["items", "page"], &["data.items", "data.total"]),
            (&["data.items"], &["items", "total"]),
            (&["result.data.id"], &["id"]),
            (&["id", "name"], &["payload.id", "payload.name"]),
            (&["id", "total"], &["order.id", "order.total", "order.paid"]),
        ] {
            assert!(certain(wanted, there), "{wanted:?} {there:?}");
        }
        // The app may read more than its code shows, so nobody knows that these are all.
        let mut out = Compared::default();
        let some = fields(&["id", "total"], false);
        let there = fields(&["order.id", "order.total"], true);
        out.side(What::NotGiven, &some, &there, READS_NOT_SHOWN);
        assert!(!out.lacking[0].whole_moved);
    }

    /// `items` is the place of one name already, so it does not hold the other.
    #[test]
    fn a_place_that_is_taken_is_not_listed_for_a_second_name() {
        let (names, places) = levels(&["data.items", "data.total"], &["items"]);
        assert_eq!(names, ["data.items", "data.total"]);
        assert_eq!(places, ["data.items at items"]);
    }

    /// What `side` finds: the names, and where the other side has them.
    fn levels(wanted: &[&str], there: &[&str]) -> (Vec<String>, Vec<String>) {
        let mut out = Compared::default();
        let (wanted, there) = (fields(wanted, true), fields(there, true));
        out.side(What::NotGiven, &wanted, &there, READS_NOT_SHOWN);
        let Some(lacking) = out.lacking.pop() else {
            return (Vec::new(), Vec::new());
        };
        assert!(out.lacking.is_empty(), "one question for one call");
        let places = lacking.other_level.iter().map(|l| {
            let hidden = if l.inside_not_shown { " (closed)" } else { "" };
            format!("{} at {}{hidden}", l.name, l.at.join(" or "))
        });
        (lacking.names, places.collect())
    }

    #[test]
    fn a_name_at_another_level_comes_with_its_place() {
        for (wanted, there, names, places) in [
            // The whole answer stands one level deeper, or the app looks one level too deep.
            (
                &["items", "items.id"][..],
                &["data.items.id", "data.total"][..],
                &["items"][..],
                &["items at data.items"][..],
            ),
            (
                &["data", "data.items"],
                &["items", "total"],
                &["data.items"],
                &["data.items at items"],
            ),
            (
                &["due_on"],
                &["data.dueOn", "ok"],
                &["due_on"],
                &["due_on at data.dueOn"],
            ),
            // Nothing says which of the two is meant.
            (
                &["total"],
                &["net.total", "tax.total"],
                &["total"],
                &["total at net.total or tax.total"],
            ),
            (
                &["items"],
                &["data"],
                &["items"],
                &["items at data (closed)"],
            ),
            // A name that is nowhere stays one that is gone, also beside others.
            (
                &["items", "page"],
                &["data.items", "data.total"],
                &["items", "page"],
                &["items at data.items"],
            ),
            (
                &["data.items", "data.page"],
                &["items", "total"],
                &["data.items", "data.page"],
                &["data.items at items"],
            ),
            (&["customer.name"], &["id", "total"], &["customer"], &[]),
            (&["id", "due_on"], &["id"], &["due_on"], &[]),
        ] {
            let found = levels(wanted, there);
            let (found, at): (Vec<&str>, Vec<&str>) = (
                found.0.iter().map(String::as_str).collect(),
                found.1.iter().map(String::as_str).collect(),
            );
            assert_eq!((&found[..], &at[..]), (names, places), "{wanted:?}");
        }
    }

    #[test]
    fn a_name_is_lacking_only_when_the_other_side_shows_them_all() {
        let wanted = fields(&["id", "due_on"], true);
        let (names, open) = side(&wanted, &fields(&["id", "total"], true));
        assert_eq!((names, open), (vec!["due_on".to_string()], vec![]));
        for there in [
            fields(&["id"], false),
            Shown::NotShown {
                not_shown: "a helper builds it".into(),
            },
        ] {
            let (names, open) = side(&wanted, &there);
            assert_eq!((names, open), (vec![], vec![READS_NOT_SHOWN]));
        }
    }

    #[test]
    fn a_side_that_may_want_more_is_compared_as_far_as_it_goes() {
        let (names, open) = side(&fields(&["due_on"], false), &fields(&["id"], true));
        assert_eq!(names, ["due_on"]);
        assert_eq!(open, [READS_NOT_SHOWN]);
    }

    #[test]
    fn a_side_that_wants_nothing_is_content() {
        let none = fields(&[], true);
        assert_eq!(side(&none, &fields(&["id"], false)), (vec![], vec![]));
        let hidden = Shown::NotShown {
            not_shown: "a helper builds it".into(),
        };
        assert_eq!(side(&none, &hidden), (vec![], vec![]));
    }

    #[test]
    fn an_inner_name_is_compared_only_when_the_inside_is_shown() {
        let wanted = fields(&["invoice.due_on"], true);
        let (names, open) = side(&wanted, &fields(&["invoice.id"], true));
        assert_eq!((names, open), (vec!["invoice.due_on".to_string()], vec![]));
        let (names, open) = side(&wanted, &fields(&["invoice"], true));
        assert_eq!((names, open), (vec![], vec![INSIDE_NOT_SHOWN]));
        // The outer name itself is missing: that is the one named.
        let (names, _) = side(&wanted, &fields(&["invoices.due_on"], true));
        assert_eq!(names, ["invoice"]);
    }
}
