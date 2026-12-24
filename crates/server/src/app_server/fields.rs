//! The names both sides show, for a call and the address that answers it (#1776).
//!
//! A name is lacking only when the other side shows all of its names. What either side leaves
//! open is not compared, with the reason.

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::app_server::{Call, Fields, Route, Shown, What};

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
        let (mut names, mut spelled) = (BTreeSet::new(), BTreeMap::new());
        for name in &wanted.names {
            match lacks(name, there) {
                Lacks::No => {}
                Lacks::Name(name) => match in_another_spelling(&name, there) {
                    Some(other) => {
                        spelled.insert(name, other);
                    }
                    None => {
                        names.insert(name);
                    }
                },
                Lacks::InsideNotShown => {
                    if !self.left_out.contains(&INSIDE_NOT_SHOWN) {
                        self.left_out.push(INSIDE_NOT_SHOWN);
                    }
                }
            }
        }
        let (spelled, other_spelling): (Vec<_>, Vec<_>) = spelled.into_iter().unzip();
        for (names, other_spelling) in [
            (names.into_iter().collect(), Vec::new()),
            (spelled, other_spelling),
        ] {
            if !names.is_empty() {
                self.lacking.push(Lacking {
                    what,
                    names,
                    other_spelling,
                });
            }
        }
    }
}

/// The name of the other side that is `name` in another spelling: `due_date`, `dueDate`,
/// `DUE_DATE` and `due-date` are one name to whatever converts them.
fn in_another_spelling(name: &str, there: &Fields) -> Option<String> {
    let plain = |part: &str| -> String {
        let letters = part.chars().filter(|c| c.is_alphanumeric());
        letters.flat_map(char::to_lowercase).collect()
    };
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
