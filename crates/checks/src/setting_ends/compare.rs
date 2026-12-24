//! The comparison. It sees the form and nothing else.
//!
//! That nothing sets a name is no fault, because a host keeps settings outside the files. What the
//! files show by themselves is another spelling: the example names one that no file uses, and the
//! code reads the other. A package may read the first by itself, so a person decides.

use std::collections::{BTreeMap, BTreeSet};

use super::form::{
    Comparison, Ends, Kind, Near, Need, NotCompared, OtherName, Read, Set, SettingName, Why,
};
use super::names::near;
use crate::client_server::server::packages::within;
use crate::client_server::Place;

/// What comes out for one name of one package.
enum Outcome<'e> {
    Agree,
    /// A tool sets it by itself.
    Given,
    /// Nothing sets it, and the code can do without it.
    NotNeeded,
    Other(Near, &'e Set),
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
        match look.judge(unit, name, reads) {
            Outcome::Agree => found.agree += 1,
            Outcome::Given => found.given += 1,
            Outcome::NotNeeded => found.not_needed += 1,
            Outcome::NotStated => found.not_stated += 1,
            Outcome::Other(near, set) => found.other_names.push(OtherName {
                read: (*name).clone(),
                at,
                set: set.name.clone(),
                set_at: set.place.clone(),
                kind: set.kind,
                near,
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

/// Whether a tool sets the name everywhere the package reads it.
fn is_given(reads: &[&Read]) -> bool {
    reads.iter().all(|r| r.need == Need::Given)
}

struct Look<'e> {
    ends: &'e Ends,
    files_whole: bool,
    /// The names of the example files, each for its own package.
    examples: BTreeSet<(&'e str, &'e SettingName)>,
    set_by_code: BTreeSet<&'e SettingName>,
    /// What a compose file, `fly.toml` or a `Dockerfile` gives the app of a package.
    deployed: BTreeSet<(&'e str, &'e SettingName)>,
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
            deployed: of(Kind::Deployment)
                .map(|s| (s.unit.as_str(), &s.name))
                .collect(),
            unused: of(Kind::Example).filter(|s| !is_used(s)).collect(),
            unset: by_name
                .iter()
                .filter(|(key, reads)| !examples.contains(*key) && !is_given(reads))
                .map(|(key, _)| *key)
                .collect(),
            examples,
        }
    }

    fn judge(&self, unit: &str, name: &SettingName, reads: &[&Read]) -> Outcome<'e> {
        if self.examples.contains(&(unit, name)) || self.deployed.contains(&(unit, name)) {
            return Outcome::Agree;
        }
        if is_given(reads) {
            return Outcome::Given;
        }
        let by_code = self.set_by_code.contains(name);
        let Some((near, set, is_only)) = self.partner(unit, name) else {
            return if by_code {
                Outcome::Agree
            } else if reads.iter().all(|r| r.need != Need::Needed) {
                Outcome::NotNeeded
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
        let doubt = if !is_only {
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
            None => Outcome::Other(near, set),
        }
    }

    /// The unused name in the example of the package, or of one around it, that is like `name`, and
    /// whether it is the only possible pair: no other name of the one side fits the other, and
    /// the example is the package's own.
    fn partner(&self, unit: &str, name: &SettingName) -> Option<(Near, &'e Set, bool)> {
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
        Some((near, set, is_only))
    }
}
