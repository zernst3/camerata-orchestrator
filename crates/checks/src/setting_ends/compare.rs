//! The comparison. It sees the form and nothing else.

use std::collections::{BTreeMap, BTreeSet};

use super::form::{
    Comparison, Ends, Example, Hides, Kind, Missing, Need, NotCompared, OtherName, Quiet, Read,
    Set, SettingName, Side, Why,
};
use super::names::{a_library_reads, are_nearly_one, is_given};
use crate::client_server::server::packages::within;
use crate::client_server::Place;

/// What comes out for one name.
enum Outcome {
    Agree,
    Quiet(Quiet),
    Missing(Place),
    Other(Set),
    Not(Why),
}

/// Hold the names the code reads against the names the files set. `files_whole` is false when the
/// list of files was cut off.
pub fn compare(ends: &Ends, files_whole: bool) -> Comparison {
    let mut by_name: BTreeMap<&SettingName, Vec<&Read>> = BTreeMap::new();
    for read in &ends.reads {
        by_name.entry(&read.name).or_default().push(read);
    }
    let look = Look::new(ends, &by_name, files_whole);
    let mut found = Comparison {
        names: by_name.len(),
        not_read: ends.not_read.clone(),
        ..Comparison::default()
    };
    for (name, reads) in &by_name {
        let outcome = look.judge(name, reads);
        // The places in the app, where the setting is needed.
        let at = || -> Vec<Place> {
            let needs = |r: &&&Read| r.side == Side::App && !r.given;
            reads
                .iter()
                .filter(needs)
                .map(|r| r.place.clone())
                .collect()
        };
        match outcome {
            Outcome::Agree => found.agree += 1,
            Outcome::Quiet(why) => *found.quiet.entry(why).or_default() += 1,
            Outcome::Missing(example) => found.missing.push(Missing {
                name: (*name).clone(),
                at: at(),
                example,
            }),
            Outcome::Other(set) => found.other_names.push(OtherName {
                read: (*name).clone(),
                at: at(),
                set: set.name,
                set_at: set.place,
                kind: set.kind,
            }),
            Outcome::Not(why) => found.not_compared.push(NotCompared {
                name: (*name).clone(),
                why,
                at: at(),
            }),
        }
    }
    let in_examples: BTreeSet<&SettingName> = ends
        .sets
        .iter()
        .filter(|s| s.kind == Kind::Example)
        .map(|s| &s.name)
        .collect();
    found.set_and_not_read = in_examples
        .iter()
        .filter(|n| !by_name.contains_key(**n))
        .count();
    found
}

/// Whether an example file stands for the code of a package: it lies in the same one or in one
/// above it.
fn stands_for(example_unit: &str, unit: &str) -> bool {
    within(unit, example_unit) || unit == example_unit
}

/// What the app needs from `reads`, without the places where the platform gives it.
fn need_of(reads: &[&Read]) -> Option<Need> {
    let own = || {
        reads
            .iter()
            .filter(|r| r.side == Side::App && !r.given)
            .map(|r| r.need)
    };
    // One place that can do without shows that the setting may be missing.
    if own().any(|n| n == Need::Optional) {
        return Some(Need::Optional);
    }
    own().min()
}

struct Look<'e> {
    ends: &'e Ends,
    files_whole: bool,
    set: BTreeSet<&'e SettingName>,
    /// Packages whose needed names stand for the most part in the examples.
    kept: BTreeSet<&'e str>,
    /// Needed names that no file sets.
    unset: BTreeSet<&'e SettingName>,
}

impl<'e> Look<'e> {
    fn new(
        ends: &'e Ends,
        by_name: &BTreeMap<&'e SettingName, Vec<&'e Read>>,
        files_whole: bool,
    ) -> Self {
        let set: BTreeSet<&SettingName> = ends.sets.iter().map(|s| &s.name).collect();
        let mut unset = BTreeSet::new();
        // For each package: the names it needs, and how many of them are set.
        let mut units: BTreeMap<&str, (BTreeSet<&SettingName>, usize)> = BTreeMap::new();
        for (name, reads) in by_name {
            if need_of(reads) != Some(Need::Needed) {
                continue;
            }
            let is_set = set.contains(name);
            if !is_set {
                unset.insert(*name);
            }
            for read in reads.iter().filter(|r| r.side == Side::App && !r.given) {
                let (names, count) = units.entry(&read.unit).or_default();
                if names.insert(name) && is_set {
                    *count += 1;
                }
            }
        }
        let kept = units
            .into_iter()
            .filter(|(_, (names, set))| set * 2 >= names.len())
            .map(|(unit, _)| unit)
            .collect();
        Look {
            ends,
            files_whole,
            set,
            kept,
            unset,
        }
    }

    fn judge(&self, name: &SettingName, reads: &[&Read]) -> Outcome {
        if self.set.contains(name) {
            return Outcome::Agree;
        }
        let need = need_of(reads);
        if need.is_none() {
            let is_script = reads.iter().any(|r| r.side == Side::Script && !r.given);
            return Outcome::Quiet(if is_script {
                Quiet::OnlyScripts
            } else {
                Quiet::Platform
            });
        }
        if need == Some(Need::Optional) {
            return Outcome::Quiet(Quiet::Optional);
        }
        if need == Some(Need::NotShown) {
            return Outcome::Not(Why::NeedNotShown);
        }
        let partner = self.partner(name, reads);
        if partner.is_none() && self.ends.mentioned.contains(name) {
            return Outcome::Quiet(Quiet::MentionedElsewhere);
        }
        if !self.files_whole {
            return Outcome::Not(Why::ListCutOff);
        }
        if self.hides(Hides::Set) || (partner.is_some() && self.hides(Hides::Read)) {
            return Outcome::Not(Why::NamesHidden);
        }
        if let Some(set) = partner {
            return Outcome::Other(set.clone());
        }
        let units: Vec<(&str, &Example)> = reads
            .iter()
            .filter(|r| r.side == Side::App && !r.given)
            .filter_map(|r| Some((r.unit.as_str(), self.example_for(&r.unit)?)))
            .collect();
        if units.is_empty() {
            return Outcome::Not(Why::NoExample);
        }
        match units.iter().find(|(unit, _)| self.kept.contains(unit)) {
            Some((_, example)) => Outcome::Missing(example.place.clone()),
            None => Outcome::Not(Why::ExampleNotKept),
        }
    }

    fn hides(&self, what: Hides) -> bool {
        self.ends.not_read.iter().any(|n| n.hides == what)
    }

    /// The nearest example file that stands for the package.
    fn example_for(&self, unit: &str) -> Option<&'e Example> {
        self.ends
            .examples
            .iter()
            .filter(|e| stands_for(&e.unit, unit))
            .min_by_key(|e| (usize::MAX - e.unit.len(), e.place.file.len()))
    }

    /// The one name a file sets that was probably meant to be `name`.
    fn partner(&self, name: &SettingName, reads: &[&Read]) -> Option<&'e Set> {
        let mut found: BTreeMap<&SettingName, &Set> = BTreeMap::new();
        let is_read = |set: &Set| self.ends.reads.iter().any(|r| r.name == set.name);
        for set in &self.ends.sets {
            let near = are_nearly_one(name.as_str(), set.name.as_str())
                && reads.iter().any(|r| stands_for(&set.unit, &r.unit))
                && !a_library_reads(set.name.as_str())
                && !is_given(set.name.as_str(), "", false)
                && !self.ends.used.contains(&set.name)
                && !is_read(set);
            if near {
                found.entry(&set.name).or_insert(set);
            }
        }
        let (Some((_, only)), 1) = (found.first_key_value(), found.len()) else {
            return None;
        };
        // Another needed name that fits as well leaves open which one was meant.
        let others = self
            .unset
            .iter()
            .filter(|n| are_nearly_one(n.as_str(), only.name.as_str()))
            .count();
        (others == 1).then_some(*only)
    }
}
