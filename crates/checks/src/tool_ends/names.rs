//! The names of tools a piece of code can run for.

use std::collections::BTreeSet;

/// A set of names, or every name but a few. Where the code does not show a condition the set is
/// the larger one, so a name that is not in it does not get there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Names {
    /// Every name but the listed ones.
    all_but: bool,
    list: BTreeSet<String>,
}

impl Names {
    /// Whether code that runs for these names runs for most of `all` tools, such as code that
    /// notes each call down.
    pub(super) fn are_most_of(&self, all: usize) -> bool {
        self.listed()
            .is_none_or(|names| names.len() > 2 && names.len() * 2 > all)
    }

    /// Any name.
    pub(crate) fn all() -> Self {
        Names {
            all_but: true,
            list: BTreeSet::new(),
        }
    }

    /// No name: the code is never reached.
    pub(crate) fn none() -> Self {
        Self::only([])
    }

    pub(crate) fn only(names: impl IntoIterator<Item = String>) -> Self {
        Names {
            all_but: false,
            list: names.into_iter().collect(),
        }
    }

    pub(crate) fn has(&self, name: &str) -> bool {
        self.list.contains(name) != self.all_but
    }

    /// The names, when they are listed one by one.
    pub(crate) fn listed(&self) -> Option<&BTreeSet<String>> {
        (!self.all_but).then_some(&self.list)
    }

    /// What is left once some names were taken care of.
    pub(crate) fn is_rest(&self) -> bool {
        self.all_but && !self.list.is_empty()
    }

    pub(crate) fn not(&self) -> Self {
        Names {
            all_but: !self.all_but,
            list: self.list.clone(),
        }
    }

    pub(crate) fn and(&self, other: &Names) -> Self {
        crate::ends_stop::look();
        #[cfg(test)]
        crate::ends_shared::steps::add(self.list.len() + other.list.len());
        let (all_but, list) = match (self.all_but, other.all_but) {
            (false, false) => (
                false,
                self.list.intersection(&other.list).cloned().collect(),
            ),
            (false, true) => (false, self.list.difference(&other.list).cloned().collect()),
            (true, false) => (false, other.list.difference(&self.list).cloned().collect()),
            (true, true) => (true, self.list.union(&other.list).cloned().collect()),
        };
        Names { all_but, list }
    }

    pub(crate) fn or(&self, other: &Names) -> Self {
        self.not().and(&other.not()).not()
    }
}

/// What a condition says about the name: for which ones it can hold, and for which it can fail.
#[derive(Debug, Clone)]
pub(crate) struct Decides {
    pub(crate) holds: Names,
    pub(crate) fails: Names,
}

impl Decides {
    /// It says nothing about the name.
    pub(crate) fn nothing() -> Self {
        Decides {
            holds: Names::all(),
            fails: Names::all(),
        }
    }

    /// It holds for these names and for no other.
    pub(crate) fn is_one_of(names: impl IntoIterator<Item = String>) -> Self {
        let holds = Names::only(names);
        Decides {
            fails: holds.not(),
            holds,
        }
    }

    pub(crate) fn turned(self) -> Self {
        Decides {
            holds: self.fails,
            fails: self.holds,
        }
    }

    pub(crate) fn and(&self, other: &Decides) -> Self {
        Decides {
            holds: self.holds.and(&other.holds),
            fails: self.fails.or(&other.fails),
        }
    }

    pub(crate) fn or(&self, other: &Decides) -> Self {
        Decides {
            holds: self.holds.or(&other.holds),
            fails: self.fails.and(&other.fails),
        }
    }
}

/// Names of tools that must be asked for before a text counts as the name of one.
const ENOUGH: usize = 2;

/// Whether a value that is held against these texts is the name of a described tool: at least half
/// of them are such names.
pub(super) fn are_tools(texts: &BTreeSet<String>, described: &BTreeSet<&str>) -> bool {
    let known = texts
        .iter()
        .filter(|text| described.contains(text.as_str()));
    let known = known.count();
    known >= ENOUGH && known * 2 >= texts.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn only(names: &[&str]) -> Names {
        Names::only(names.iter().map(|n| (*n).to_string()))
    }

    #[test]
    fn sets_of_names_are_put_together() {
        let (a, ab, not_a) = (only(&["a"]), only(&["a", "b"]), only(&["a"]).not());
        assert_eq!(ab.and(&not_a), only(&["b"]));
        assert_eq!(not_a.and(&ab), only(&["b"]));
        assert_eq!(a.or(&not_a), Names::all());
        assert_eq!(not_a.and(&only(&["b"]).not()), ab.not());
        assert!(not_a.is_rest() && !Names::all().is_rest() && !a.is_rest());
        assert!(not_a.has("b") && !not_a.has("a") && !Names::none().has("a"));
    }

    #[test]
    fn a_condition_beside_one_that_says_nothing_can_still_fail() {
        let is_a = Decides::is_one_of(["a".to_string()]);
        let both = is_a.and(&Decides::nothing());
        assert_eq!((both.holds, both.fails), (only(&["a"]), Names::all()));
        let either = is_a.or(&Decides::nothing());
        assert_eq!(
            (either.holds, either.fails),
            (Names::all(), only(&["a"]).not())
        );
    }
}
