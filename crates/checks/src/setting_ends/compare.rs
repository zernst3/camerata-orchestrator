//! The comparison. It sees the form and nothing else.
//!
//! That nothing sets a name is no fault, because a host keeps settings outside the files. What the
//! files show by themselves is another spelling: the example names one that no file uses, and the
//! code reads the other. A package may read the first by itself, so a person decides.

use std::collections::{BTreeMap, BTreeSet};

use super::form::{Comparison, Ends, Kind, NotCompared, OtherName, Read, Set, SettingName, Why};
use super::names::{near, Near};
use crate::client_server::server::packages::within;
use crate::client_server::Place;

/// What comes out for one name of one package.
enum Outcome<'e> {
    Agree,
    Other(&'e Set),
    Not(Why, Option<&'e Set>),
    /// No file would name the settings of the package, so nothing follows from that.
    NotStated,
}

/// Hold the names the code reads against the names the files set. `files_whole` is false when the
/// list of files was cut off.
pub fn compare(ends: &Ends, files_whole: bool) -> Comparison {
    let mut by_name: BTreeMap<(&str, &SettingName), Vec<&Read>> = BTreeMap::new();
    for read in &ends.reads {
        by_name
            .entry((&read.unit, &read.name))
            .or_default()
            .push(read);
    }
    let look = Look::new(ends, &by_name, files_whole);
    let mut found = Comparison {
        names: by_name.len(),
        not_read: ends.not_read.clone(),
        set_and_not_used: look.unused.iter().map(|s| (*s).clone()).collect(),
        ..Comparison::default()
    };
    for ((unit, name), reads) in &by_name {
        let at: Vec<Place> = reads.iter().map(|r| r.place.clone()).collect();
        match look.judge(unit, name) {
            Outcome::Agree => found.agree += 1,
            Outcome::NotStated => found.not_stated += 1,
            Outcome::Other(set) => found.other_names.push(OtherName {
                read: (*name).clone(),
                at,
                set: set.name.clone(),
                set_at: set.place.clone(),
                kind: set.kind,
            }),
            Outcome::Not(why, similar) => found.not_compared.push(NotCompared {
                name: (*name).clone(),
                why,
                at,
                similar: similar.cloned(),
            }),
        }
    }
    found
}

struct Look<'e> {
    ends: &'e Ends,
    files_whole: bool,
    /// The names of the example files, each for its own package.
    examples: BTreeSet<(&'e str, &'e SettingName)>,
    set_by_code: BTreeSet<&'e SettingName>,
    /// What an example names and nothing uses.
    unused: Vec<&'e Set>,
    /// Names a package reads and its example does not have.
    unset: Vec<(&'e str, &'e SettingName)>,
}

impl<'e> Look<'e> {
    fn new(
        ends: &'e Ends,
        by_name: &BTreeMap<(&'e str, &'e SettingName), Vec<&'e Read>>,
        files_whole: bool,
    ) -> Self {
        let of = |kind| ends.sets.iter().filter(move |s| s.kind == kind);
        let examples: BTreeSet<(&str, &SettingName)> = of(Kind::Example)
            .chain(of(Kind::ExampleComment))
            .map(|s| (s.unit.as_str(), &s.name))
            .collect();
        let read: BTreeSet<&SettingName> = ends.reads.iter().map(|r| &r.name).collect();
        let is_used = |s: &&Set| read.contains(&s.name) || ends.used.contains(&s.name);
        Look {
            ends,
            files_whole,
            set_by_code: of(Kind::Code).map(|s| &s.name).collect(),
            unused: of(Kind::Example).filter(|s| !is_used(s)).collect(),
            unset: by_name
                .keys()
                .filter(|key| !examples.contains(*key))
                .copied()
                .collect(),
            examples,
        }
    }

    fn judge(&self, unit: &str, name: &SettingName) -> Outcome<'e> {
        if self.examples.contains(&(unit, name)) {
            return Outcome::Agree;
        }
        let by_code = self.set_by_code.contains(name);
        let Some((near, set)) = self.partner(unit, name) else {
            return if by_code {
                Outcome::Agree
            } else if self.ends.elsewhere.contains(name) {
                Outcome::Not(Why::SetElsewhere, None)
            } else if !self.ends.described.contains(unit) {
                Outcome::NotStated
            } else if self.examples.iter().any(|(_, n)| *n == name) {
                Outcome::Not(Why::OnlyElsewhere, None)
            } else {
                Outcome::Not(Why::NothingSetsIt, None)
            };
        };
        let doubt = if near == Near::Similar {
            Some(Why::SimilarName)
        } else if !self.files_whole {
            Some(Why::ListCutOff)
        } else if by_code || self.ends.elsewhere.contains(name) {
            Some(Why::SetElsewhere)
        } else if !self.ends.not_read.is_empty() {
            Some(Why::NamesHidden)
        } else {
            None
        };
        match doubt {
            Some(why) => Outcome::Not(why, Some(set)),
            None => Outcome::Other(set),
        }
    }

    /// The unused name in the example of the package, or of one around it, that is like `name`.
    /// Where more than one pair fits, or the example is not the package's own, it is no more than
    /// similar.
    fn partner(&self, unit: &str, name: &SettingName) -> Option<(Near, &'e Set)> {
        let is_near = |a: &SettingName, b: &SettingName| near(a.as_str(), b.as_str());
        let mut fits: BTreeMap<&SettingName, (Near, &'e Set)> = BTreeMap::new();
        for set in self
            .unused
            .iter()
            .filter(|s| within(unit, &s.unit) || s.unit == unit)
        {
            if let Some(near) = is_near(name, &set.name) {
                fits.entry(&set.name).or_insert((near, set));
            }
        }
        let (near, set) = fits.values().min_by_key(|(near, _)| *near).copied()?;
        let others = self
            .unset
            .iter()
            .filter(|(u, n)| *u == unit && is_near(n, &set.name).is_some())
            .count();
        let is_only = fits.len() == 1 && others == 1 && set.unit == unit;
        Some((if is_only { near } else { Near::Similar }, set))
    }
}
