//! The comparison. It sees the form and nothing else.
//!
//! That nothing sets a name is no fault by itself, because a host keeps settings outside the files.
//! Two things the files show by themselves. The example names one spelling, which no file uses, and
//! the code reads another. Or the program can't start without a setting that the example leaves out.

use std::collections::{BTreeMap, BTreeSet};

use super::form::{
    Comparison, Ends, Kind, MayRead, Missing, Near, Need, NotCompared, NotRead, OtherName, Read,
    Set, SettingName, Why,
};
use super::images::lies_in;
use super::left_over::other_half;
use super::lone_reads;
use super::mentions::is_for_a_try;
use super::names::{has_slip_in_front, is_in_the_middle, is_other_order, is_plural, near};
use super::started::{is_of_a_tool, top};
use crate::client_server::server::packages::within;
use crate::client_server::Place;
use crate::extract::resolver::directory_of;

/// What comes out for one name of one package.
enum Outcome<'e> {
    Agree,
    /// A tool sets it by itself.
    Given,
    /// Nothing sets it, and the code can do without it.
    NotNeeded,
    Other(Near, &'e Set),
    /// The code can't do without it, and the example file, which should name it, doesn't.
    Missing(bool),
    LeftOut(Why),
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
        set_and_not_used: look.unused_examples(),
        only_written: look.only_written(),
        maybe_made: look.maybe_made(),
        only_beside: look.only_beside(),
        like_one_of_the_app: look.like_one_of_the_app(),
        odd_starts: ends.odd_starts.iter().map(|(_, at)| at.clone()).collect(),
        ..Comparison::default()
    };
    for ((unit, name), reads) in &by_name {
        let at: Vec<Place> = reads.iter().map(|r| r.place.clone()).collect();
        match look.judge(unit, name, reads) {
            Outcome::Agree => found.agree += 1,
            Outcome::Given => found.given += 1,
            Outcome::NotNeeded => {
                found.not_needed += 1;
                let place = reads.iter().map(|r| &r.place).find(|at| !is_beside(at));
                if ends.described.contains(*unit) {
                    found.with_own_value.extend(place.cloned());
                }
            }
            Outcome::NotStated => found.not_stated += 1,
            Outcome::Other(near, set) => found.other_names.push(OtherName {
                read: (*name).clone(),
                at,
                set: set.name.clone(),
                set_at: set.place.clone(),
                kind: set.kind,
                near,
                stops: reads
                    .iter()
                    .any(|r| r.need >= Need::Must && !is_beside(&r.place)),
                is_written: look.is_in_code(&set.name),
                is_of_a_tool: look.is_of_a_tool(&set.name),
                may_read: ends
                    .may_read
                    .get(&set.name)
                    .filter(|may| {
                        may.is_known
                            || !(is_slip_behind(near, name, &set.name)
                                || (is_as_long(name, &set.name) && look.is_own_word(&set.name)))
                    })
                    // A sentence is for a person, who takes the name from it.
                    .filter(|may| {
                        let is_turned = is_other_order(name.as_str(), set.name.as_str());
                        let is_half = near == Near::LeftOver;
                        may.by != MayRead::Page || !(near == Near::Slip || is_turned || is_half)
                    })
                    .filter(|_| !(near == Near::Similar && look.is_documented(name, set)))
                    // A package may read the right name, and nobody means the wrong one.
                    .filter(|_| {
                        let is_slip = is_slip_behind(near, name, &set.name)
                            || has_slip_in_front(name.as_str(), set.name.as_str());
                        !(is_slip && look.is_odd(name))
                    })
                    .filter(|_| lone_reads::meant(ends, name) != Some(&set.name))
                    .map(|may| may.by)
                    .or_else(|| look.reads_both(name, set, reads).then_some(MayRead::Code)),
            }),
            Outcome::Missing(to_start) => found.missing.push(Missing {
                name: (*name).clone(),
                at,
                to_start,
            }),
            Outcome::LeftOut(why) => found.left_out.push(NotCompared {
                name: (*name).clone(),
                why,
                at,
                similar: None,
                set_in: look.set_in(why, name),
            }),
            Outcome::Not(why, similar) => found.not_compared.push(NotCompared {
                name: (*name).clone(),
                why,
                at,
                similar: similar.cloned(),
                set_in: look.set_in(why, name),
            }),
        }
    }
    super::first_places::sort(&mut found);
    found
}

/// Whether both names have as many words.
fn is_as_long(one: &SettingName, other: &SettingName) -> bool {
    let words = |name: &SettingName| name.as_str().split('_').count();
    words(one) == words(other)
}

/// Whether a file that starts programs writes `MAIL__API_KEY`, a key in a section, as .NET reads it.
/// That may be for a program in a language that nobody reads here.
fn is_section(read: &SettingName, set: &Set) -> bool {
    matches!(set.kind, Kind::Started | Kind::Deployment)
        && set.name.as_str().contains("__")
        && !read.as_str().contains("__")
}

/// Whether the wrong letter stands behind the first word. A package whose own word begins both names
/// reads neither with a mistake in it; `MODAL_ID` beside `MODEL_ID` are the words of two.
fn is_slip_behind(near: Near, read: &SettingName, set: &SettingName) -> bool {
    let first = |name: &SettingName| name.as_str().split('_').next().map(str::to_string);
    let is_glued = || read.as_str().replace('_', "") == set.as_str().replace('_', "");
    near == Near::Slip && (first(read) == first(set) || is_glued())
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
    /// Which file names what.
    named_in: BTreeSet<(&'e str, &'e SettingName)>,
    set_by_code: BTreeSet<&'e SettingName>,
    /// What a compose file, `fly.toml` or a `Dockerfile` gives the app of a package.
    deployed: BTreeSet<(&'e str, &'e SettingName)>,
    /// What a file names or sets for the app and nothing uses.
    unused: Vec<&'e Set>,
    /// The same for lines that are commented out. None of them is taken for the other half of a pair.
    commented: Vec<&'e Set>,
    /// Names a package reads and its example does not have.
    unset: Vec<(&'e str, &'e SettingName)>,
    /// Pages of which half of the listed names, or more, are settings that the code uses.
    of_the_app: BTreeSet<&'e str>,
    /// The names on the pages.
    /// Packages whose example names nearly every setting the code uses.
    complete: BTreeSet<&'e str>,
}

/// Whether the code at a place sets settings whose names nobody sees.
fn sets_more(place: &NotRead) -> bool {
    place.why == Why::WritesNotShown && !is_beside(&place.place)
}

/// Folders of what a person or a build starts by hand: no part of the app that is set up.
const BESIDE_THE_APP: [&str; 19] = [
    "bench",
    "benchmarks",
    "ci",
    "demo",
    "docs",
    "e2e",
    "example",
    "examples",
    "getting-started",
    "getting_started",
    "hack",
    "release",
    "samples",
    "script",
    "scripts",
    "testing",
    "tools",
    "tutorial",
    "tutorials",
];

/// So many names in one file may be wrong by mistake.
const MOST_WRONG: usize = 6;

/// The first or the last word in the name of a script that somebody runs by hand: `e2e_orders.py`.
const BY_HAND: [&str; 10] = [
    "bench",
    "benchmark",
    "demo",
    "e2e",
    "example",
    "sample",
    "smoke",
    "snippet",
    "test",
    "tutorial",
];

fn is_beside(place: &Place) -> bool {
    is_file_beside(&place.file)
}

pub(super) fn is_file_beside(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    let stem = file.split('.').next().unwrap_or(file);
    let mut words = stem.split(['_', '-']);
    let ends = [words.next(), words.next_back()];
    let is_by_hand = ends.into_iter().flatten().any(|w| BY_HAND.contains(&w));
    let is_apart = is_folder_beside(directory_of(path));
    path.starts_with(".github/") || is_apart || is_by_hand
}

pub(super) fn is_folder_beside(folder: &str) -> bool {
    let is_named_so = |f: &str| f.ends_with("_examples") || f.ends_with("-examples");
    folder
        .split('/')
        .any(|f| BESIDE_THE_APP.contains(&f) || is_named_so(f))
}

/// Whether the name stands where a program is started or an image is built, among names for others.
fn starts_the_app(set: &Set) -> bool {
    matches!(
        set.kind,
        Kind::Started | Kind::StartedToo | Kind::Deployment
    )
}

/// Whether `longer` begins with a word that `name` doesn't have.
fn has_more_in_front(name: &SettingName, longer: &SettingName) -> bool {
    let (name, longer) = (name.as_str(), longer.as_str());
    let first = longer.split('_').next();
    longer.len() > name.len()
        && near(name, longer) == Some(Near::Similar)
        && !name.split('_').any(|word| Some(word) == first)
}

fn has_same_start(a: &SettingName, b: &SettingName) -> bool {
    a.as_str().split('_').next() == b.as_str().split('_').next()
}

/// Whether a page names the setting with two words more or less. A page tells of what was planned
/// too, and `MAIL_BOX` is no name for `MAIL_BOX_CACHE_DIR`.
fn is_far_on_a_page(near: Near, name: &SettingName, set: &Set) -> bool {
    let words = |name: &SettingName| name.as_str().split('_').count();
    near == Near::Similar
        && matches!(set.kind, Kind::Page | Kind::PageLine)
        && words(name).abs_diff(words(&set.name)) >= 2
}

/// `PIP_NO_CACHE_DIR` beside a setting `NO_CACHE_DIR` of the app.
fn is_for_a_tool(name: &SettingName, set: &Set) -> bool {
    starts_the_app(set) && has_more_in_front(name, &set.name) && is_of_a_tool(set.name.as_str())
}

impl<'e> Look<'e> {
    /// What an example names and nothing uses, not even code that puts the name together of parts
    /// that stand in the files.
    fn unused_examples(&self) -> Vec<Set> {
        let is_example = |s: &&&Set| match s.kind {
            Kind::Example | Kind::EnvFile => true,
            // A person takes the sign away, and nothing happens.
            Kind::ExampleComment => !self.ends.may_read.contains_key(&s.name),
            Kind::Page => {
                let is_told = self.ends.may_read.contains_key(&s.name);
                let is_of_the_app = self.of_the_app.contains(s.place.file.as_str());
                (is_of_the_app || !is_beside(&s.place)) && !is_told
            }
            // One or two names on a page of the app are no list, and still a person sets them.
            Kind::PageLine => {
                let is_told = self.ends.may_read.contains_key(&s.name);
                !is_told && !is_beside(&s.place)
            }
            // A package, or a program of the image, may read what it is given at the start.
            Kind::Started | Kind::StartedToo => {
                let may = self.ends.may_read.get(&s.name);
                may.is_none_or(|may| !may.is_known && self.is_own_word(&s.name))
            }
            _ => false,
        };
        let is_made = |name: &SettingName| {
            let ends = self.ends;
            ends.put_together.contains(name) && !ends.from_outside.contains(name)
        };
        let (mut found, others) = (Vec::new(), &mut Vec::new());
        for set in self.unused.iter().chain(&self.commented) {
            // Another line says who uses it.
            if self.is_of_a_tool(&set.name) {
                continue;
            }
            match is_example(&set) && !is_made(&set.name) {
                true => found.push((*set).clone()),
                false => others.push(*set),
            }
        }
        // One like a name that the code uses may be a mistake in the spelling, wherever it stands.
        let kinds = [Kind::Page, Kind::PageLine, Kind::Started, Kind::StartedToo];
        let may_be_wrong = others.iter().filter(|s| kinds.contains(&s.kind));
        let mut in_file: BTreeMap<&str, Vec<&Set>> = BTreeMap::new();
        for set in may_be_wrong.filter(|s| self.is_like_used(&s.name)) {
            let file = in_file.entry(set.place.file.as_str()).or_default();
            file.push(set);
        }
        // A file with many of them tells about settings that are read in a form nobody knows.
        for all in in_file.into_values() {
            let is_few = all.len() <= MOST_WRONG;
            let sure = all
                .into_iter()
                .filter(|s| is_few || self.is_slip_of_used(&s.name));
            found.extend(sure.cloned());
        }
        found.extend(self.given_and_like_used().cloned());
        // An example says what to set for the app. Such a name is no other spelling of anything.
        let of_the_system = self.ends.of_the_system.iter();
        let in_example = |s: &&Set| matches!(s.kind, Kind::Example | Kind::EnvFile);
        let is_known = |s: &&Set| self.ends.may_read.contains_key(&s.name);
        found.extend(
            of_the_system
                .filter(in_example)
                .filter(|s| !is_known(s))
                .cloned(),
        );
        found
    }

    /// What only code that puts names together may ask for.
    fn maybe_made(&self) -> Vec<Set> {
        let ends = self.ends;
        let is_made = |s: &&Set| {
            ends.put_together.contains(&s.name)
                && !ends.from_outside.contains(&s.name)
                && !ends.may_read.contains_key(&s.name)
                && !is_beside(&s.place)
        };
        let written = self.examples_in_files();
        let written = written.filter(|s| ends.only_written.contains(&s.name));
        let all = self.unused.iter().copied().chain(written);
        all.filter(is_made).cloned().collect()
    }

    /// What a program gets that nobody can place, when the code uses a name with one other letter. In
    /// another order the words may well be a name of that program.
    fn given_and_like_used(&self) -> impl Iterator<Item = &'e Set> + '_ {
        let given = self.given_and_unknown();
        given.filter(|s| self.is_slip_of_used(&s.name))
    }

    fn given_and_unknown(&self) -> impl Iterator<Item = &'e Set> + '_ {
        let ends = self.ends;
        let is_known = |name: &SettingName| {
            ends.may_read.contains_key(name)
                || ends.used.contains(name)
                || ends.reads.iter().any(|r| r.name == *name)
        };
        ends.given.iter().filter(move |s| !is_known(&s.name))
    }

    /// The same for a name with a word more, less or in another place. It may be a name of that
    /// program. When its file has the name of the app too, they are two.
    fn like_one_of_the_app(&self) -> Vec<Set> {
        let is_there = |file: &str, name: &SettingName| {
            let all = self.ends.given.iter().chain(&self.ends.sets);
            all.into_iter()
                .any(|s| s.place.file == file && s.name == *name)
        };
        let is_like = |s: &&Set| {
            let mut read = self.ends.reads.iter().map(|r| &r.name);
            read.any(|read| {
                let near = near(read.as_str(), s.name.as_str());
                near.is_some_and(|n| n <= Near::Similar) && !is_there(&s.place.file, read)
            })
        };
        self.given_and_unknown().filter(is_like).cloned().collect()
    }

    /// What an example names and the code only writes.
    fn only_written(&self) -> Vec<Set> {
        let ends = self.ends;
        let read: BTreeSet<&SettingName> = ends.reads.iter().map(|r| &r.name).collect();
        let is_open = |name: &SettingName| {
            ends.only_written.contains(name)
                && !read.contains(name)
                && !ends.put_together.contains(name)
                && !ends.may_read.contains_key(name)
        };
        let examples = self.examples_in_files();
        examples.filter(|s| is_open(&s.name)).cloned().collect()
    }

    /// What an example names, and only a tool, a workflow or an example beside the app uses.
    fn only_beside(&self) -> Vec<Set> {
        let ends = self.ends;
        let examples = self.examples_in_files();
        let is_open = |s: &&Set| {
            self.is_of_a_tool(&s.name)
                && !ends.put_together.contains(&s.name)
                && !ends.may_read.contains_key(&s.name)
        };
        examples.filter(is_open).cloned().collect()
    }

    fn is_of_a_tool(&self, name: &SettingName) -> bool {
        let mut reads = self
            .ends
            .reads
            .iter()
            .filter(|r| r.name == *name)
            .peekable();
        let is_read = reads.peek().is_some();
        !self.ends.used.contains(name)
            && (is_read || self.ends.used_beside.contains(name))
            && reads.all(|r| is_beside(&r.place))
    }

    /// Whether a name that only a tool uses is too far from `name` to be the same. It may well be
    /// the tool's own.
    fn is_only_for_a_tool(&self, name: &SettingName, set: &Set) -> bool {
        let is_turned = is_other_order(name.as_str(), set.name.as_str());
        let is_slip = near(name.as_str(), set.name.as_str()) == Some(Near::Slip);
        !(is_turned || is_slip) && self.is_of_a_tool(&set.name)
    }

    /// What the files say that show what to set.
    fn examples_in_files(&self) -> impl Iterator<Item = &'e Set> {
        let all = self.ends.sets.iter();
        all.filter(|s| matches!(s.kind, Kind::Example | Kind::EnvFile))
    }

    /// Whether a page tells to set the name of the example, and no page has the one of the code.
    fn is_documented(&self, name: &SettingName, set: &Set) -> bool {
        matches!(set.kind, Kind::Example | Kind::EnvFile)
            && self.ends.documented.contains(&set.name)
            && !self.ends.in_text.contains(name)
    }

    /// Whether the code asks for a name with a word in it that nobody means.
    fn is_odd(&self, name: &SettingName) -> bool {
        self.files_whole && self.ends.odd.contains(name)
    }

    /// Whether the code reads the name in the example as well, and can do without `name`. Then a word
    /// that stands only once may still be meant.
    fn reads_both(&self, name: &SettingName, set: &Set, reads: &[&Read]) -> bool {
        self.ends.odd.contains(name)
            && self.ends.reads.iter().any(|r| r.name == set.name)
            && reads.iter().all(|r| r.need < Need::Needed)
    }

    /// Whether the code reads the name, or has it as a word.
    fn is_in_code(&self, name: &SettingName) -> bool {
        self.ends.used.contains(name) || self.ends.reads.iter().any(|r| r.name == *name)
    }

    /// Whether the code uses another name that differs in one letter.
    fn is_slip_of_used(&self, name: &SettingName) -> bool {
        let read = self.ends.reads.iter().map(|r| &r.name);
        let mut used = read.chain(&self.ends.used);
        used.any(|used| near(used.as_str(), name.as_str()) == Some(Near::Slip))
    }

    /// Whether the code uses another name that is like `name`, and no package is known to read this
    /// one.
    fn is_like_used(&self, name: &SettingName) -> bool {
        let ends = self.ends;
        let may = ends.may_read.get(name);
        if may.is_some_and(|may| may.is_known && may.by != MayRead::Page) {
            return false;
        }
        let read = ends.reads.iter().map(|r| &r.name);
        ends.like_a_word.contains(name)
            || read
                .chain(&ends.used)
                .any(|used| near(used.as_str(), name.as_str()).is_some_and(|n| n <= Near::Similar))
    }

    fn new(
        ends: &'e Ends,
        by_name: &BTreeMap<(&'e str, &'e SettingName), Vec<&'e Read>>,
        files_whole: bool,
    ) -> Self {
        let of = |kind| ends.sets.iter().filter(move |s| s.kind == kind);
        let with_file = of(Kind::Example).chain(of(Kind::EnvFile));
        let with_file: BTreeSet<&str> = with_file.map(|s| s.unit.as_str()).collect();
        let examples: BTreeSet<(&str, &SettingName)> = of(Kind::Example)
            .chain(of(Kind::ExampleComment))
            .chain(of(Kind::EnvFile))
            .chain(of(Kind::Page).filter(|s| !with_file.contains(s.unit.as_str())))
            .map(|s| (s.unit.as_str(), &s.name))
            .collect();
        let read: BTreeSet<&SettingName> = ends.reads.iter().map(|r| &r.name).collect();
        let by_app = ends.reads.iter().filter(|r| !is_beside(&r.place));
        let by_app: BTreeSet<&SettingName> = by_app.map(|r| &r.name).collect();
        // `SHOP_MAIL__HOST` is a part of the setting `SHOP_MAIL`.
        let is_part = |name: &SettingName| {
            let mut ends_of = name.as_str().match_indices("__");
            ends_of.any(|(i, _)| {
                SettingName::read(&name.as_str()[..i]).is_some_and(|n| read.contains(&n))
            })
        };
        // `DB__PASSORD` is no part of `DB` when the code reads `DB__PASSWORD`.
        let is_part = |name: &SettingName| {
            let is_slip = |r: &&SettingName| near(r.as_str(), name.as_str()) == Some(Near::Slip);
            is_part(name) && !read.iter().any(is_slip)
        };
        let is_used =
            |s: &&Set| by_app.contains(&s.name) || ends.used.contains(&s.name) || is_part(&s.name);
        let mut listed: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
        for set in of(Kind::Page) {
            let (all, known) = listed.entry(set.place.file.as_str()).or_default();
            *all += 1;
            *known += usize::from(read.contains(&set.name));
        }
        let of_the_app = listed.iter().filter(|(_, (all, known))| known * 2 >= *all);
        // For each package: the settings the code uses as they are, and those the example names.
        let mut counts: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
        for ((unit, name), reads) in by_name {
            if reads
                .iter()
                .any(|r| r.need >= Need::Needed && !is_beside(&r.place))
            {
                let (all, named) = counts.entry(unit).or_default();
                *all += 1;
                *named += usize::from(examples.contains(&(*unit, *name)));
            }
        }
        // One in ten may be left out.
        let is_complete = |(all, named): (usize, usize)| named >= 8 && named * 10 >= all * 9;
        let complete = counts.into_iter().filter(|(_, c)| is_complete(*c));
        Look {
            complete: complete.map(|(unit, _)| unit).collect(),
            ends,
            files_whole,
            of_the_app: of_the_app.map(|(file, _)| *file).collect(),
            named_in: ends
                .sets
                .iter()
                .map(|s| (s.place.file.as_str(), &s.name))
                .collect(),
            set_by_code: of(Kind::Code).map(|s| &s.name).collect(),
            deployed: of(Kind::Deployment)
                .map(|s| (s.unit.as_str(), &s.name))
                .collect(),
            commented: of(Kind::ExampleComment).filter(|s| !is_used(s)).collect(),
            unused: ends
                .sets
                .iter()
                .filter(|s| !matches!(s.kind, Kind::Code | Kind::ExampleComment) && !is_used(s))
                .collect(),
            unset: by_name
                .iter()
                .filter(|(key, reads)| !examples.contains(*key) && !is_given(reads))
                .map(|(key, _)| *key)
                .collect(),
            examples,
        }
    }

    fn judge(&self, unit: &str, name: &SettingName, reads: &[&Read]) -> Outcome<'e> {
        let found = self.judge_files(unit, name, reads);
        if let Outcome::Other(Near::Slip, set) = found {
            let pair = (name.clone(), set.name.clone());
            if self.ends.two_words.contains(&pair) {
                return Outcome::Not(Why::SimilarName, Some(set));
            }
        }
        if !matches!(found, Outcome::Other(..) | Outcome::Given) {
            if let Some((near, set)) = self.meant(unit, name, reads) {
                return Outcome::Other(near, set);
            }
        }
        let is_quiet = matches!(
            found,
            Outcome::Agree | Outcome::Given | Outcome::NotNeeded | Outcome::NotStated
        );
        if !is_quiet {
            return found;
        }
        match super::set_by_code::another_spelling(self.ends, (unit, name)) {
            Some((set, true)) if self.files_whole && !self.ends.any_name => {
                Outcome::Other(Near::Slip, set)
            }
            Some((set, _)) => Outcome::Not(Why::SimilarName, Some(set)),
            None if self.is_lone(name, reads) && !matches!(found, Outcome::Given) => {
                Outcome::Not(Why::StandsOnce, None)
            }
            None => found,
        }
    }

    /// The name of the example that is surely meant by one that only code of the app has.
    fn meant(&self, unit: &str, name: &SettingName, reads: &[&Read]) -> Option<(Near, &'e Set)> {
        let ends = self.ends;
        let is_beside = reads.iter().all(|r| is_beside(&r.place));
        if is_beside || !self.files_whole || ends.any_name {
            return None;
        }
        let in_example = |right: &SettingName| {
            let mut examples = self.examples_in_files();
            examples.find(|s| s.unit == unit && s.name == *right)
        };
        if let Some(right) = lone_reads::meant(ends, name) {
            let near = near(name.as_str(), right.as_str());
            return Some((near.unwrap_or(Near::Spelling), in_example(right)?));
        }
        let mut pairs = ends.but_one_word.iter();
        let (_, right) = pairs.find(|(n, _)| n == name)?;
        Some((Near::LeftOver, in_example(right)?))
    }

    /// Whether one file of the app has the name, and other files have nearly the same one.
    fn is_lone(&self, name: &SettingName, reads: &[&Read]) -> bool {
        let mut lone = self.ends.lone.iter();
        lone.any(|(n, _)| n == name) && !reads.iter().all(|r| is_beside(&r.place))
    }

    /// What the files say that set settings.
    fn judge_files(&self, unit: &str, name: &SettingName, reads: &[&Read]) -> Outcome<'e> {
        if self.examples.contains(&(unit, name)) {
            return match self.beside(unit, name) {
                Some((Near::Slip, set)) if !is_section(name, set) => {
                    Outcome::Other(Near::Slip, set)
                }
                Some((near, set)) if self.is_proof(near, name, set, reads) => {
                    Outcome::Other(near, set)
                }
                Some((_, set)) if matches!(set.kind, Kind::Started | Kind::PageLine) => {
                    Outcome::Not(Why::SimilarName, Some(set))
                }
                // A list may well tell of another program.
                Some((_, set)) if set.kind == Kind::Page => Outcome::Agree,
                Some((_, set)) => Outcome::Not(Why::SetElsewhere, Some(set)),
                None => Outcome::Agree,
            };
        }
        if is_given(reads) {
            return Outcome::Given;
        }
        if self.is_named_in_parts(unit, name) {
            return Outcome::Agree;
        }
        let is_deployed = self.deployed.contains(&(unit, name));
        let by_code = self.set_by_code.contains(name);
        let need = reads.iter().map(|r| r.need).max();
        let need = need.unwrap_or(Need::CanDoWithout);
        // A setting the code can do without may well have a sister in the example.
        let partner = self.partner(unit, name);
        let partner = match partner {
            Some((Near::SameEnds, set, is_only)) if need < Need::Needed => {
                if is_only && !by_code && !is_deployed {
                    return Outcome::Not(Why::SimilarName, Some(set));
                }
                None
            }
            partner => partner,
        };
        let Some((near, set, is_only)) = partner else {
            if is_deployed {
                return Outcome::Agree;
            }
            let near = |set: &Set| near(name.as_str(), set.name.as_str());
            // What the code sets itself needs nobody else, unless it is a wrong letter.
            let like = self.like_a_written_one(unit, name);
            let like = like.filter(|set| !by_code || near(set) == Some(Near::Slip));
            if let Some(set) = like {
                let near = near(set);
                let is_turned = is_other_order(name.as_str(), set.name.as_str());
                let is_odd = self.is_odd(name);
                if let Some(near) = near.filter(|n| is_odd && (*n == Near::Slip || is_turned)) {
                    return Outcome::Other(near, set);
                }
                return Outcome::Not(Why::BothWritten, Some(set));
            }
            if by_code {
                return Outcome::Agree;
            }
            return self.without_partner(unit, name, reads);
        };
        // `MAIL_HOST` of the app is another one than `TRIAL_MAIL_HOST` of a tool beside it.
        let is_for_a_tool = near == Near::Similar && reads.iter().all(|r| is_beside(&r.place));
        // A program that is given nothing else of this code may be another one.
        let is_of_another = matches!(set.kind, Kind::Started | Kind::Deployment)
            && near > Near::Spelling
            && !self.is_start_of(name, set, reads);
        let is_doubtful = is_for_a_tool
            || is_of_another
            || is_far_on_a_page(near, name, set)
            || is_in_the_middle(name.as_str(), set.name.as_str())
            || (near >= Near::Similar && starts_the_app(set) && is_of_a_tool(set.name.as_str()))
            || self.has_foreign_start(name, set)
            || (near == Near::Similar && self.is_of_a_family(name, set));
        let doubt = if !is_only || is_doubtful || is_section(name, set) {
            Some(Why::SimilarName)
        } else if near == Near::Slip {
            // Whatever else sets the right name, the example has a mistake in it, and no part that is
            // not read asks for that one.
            None
        } else if self.has_value(name)
            && !is_plural(name.as_str(), set.name.as_str())
            && !is_other_order(name.as_str(), set.name.as_str())
            && !self.is_proof(near, name, set, reads)
        {
            Some(Why::SetElsewhere)
        } else if !self.files_whole {
            Some(Why::ListCutOff)
        } else if self.ends.any_name || self.may_be_made(name, &set.name) {
            Some(Why::NamesHidden)
        } else {
            None
        };
        match doubt {
            Some(why) => Outcome::Not(why, Some(set)),
            None => Outcome::Other(near, set),
        }
    }

    /// The name like `name` in a second file of the package that doesn't name `name` itself, while
    /// another file has it right. Only one letter is enough on a page or in a compose file, which
    /// name settings of others too.
    fn beside(&self, unit: &str, name: &SettingName) -> Option<(Near, &'e Set)> {
        let fits = self.unused.iter().filter_map(|set| {
            let near = near(name.as_str(), set.name.as_str())?;
            let is_started = set.kind == Kind::Started;
            // Nobody lists two settings that differ in one letter.
            let is_other_order = is_other_order(name.as_str(), set.name.as_str());
            let is_typo = near == Near::Slip && set.kind != Kind::Deployment;
            let is_example = matches!(
                set.kind,
                Kind::Started | Kind::Example | Kind::EnvFile | Kind::PageLine
            );
            let is_named_there = self.named_in.contains(&(set.place.file.as_str(), name));
            let is_listed = set.kind == Kind::Page && !is_named_there;
            let is_turned = is_other_order && set.kind != Kind::Deployment;
            let counts = near == Near::Slip
                || is_turned
                || ((is_example || is_listed) && near < Near::SameEnds);
            let is_beside = set.unit == unit
                && !is_for_a_tool(name, set)
                && !self.is_only_for_a_tool(name, set)
                && counts
                && !self.ends.asked_by_tests.contains(&set.name)
                && (set.kind != Kind::StartedToo || is_other_order)
                && (set.kind != Kind::PageLine
                    || near == Near::Slip
                    || is_other_order
                    || !self.ends.on_pages.contains(name))
                && (is_started || is_typo || !is_named_there);
            (is_beside && !self.is_handed_on(name, set)).then_some((near, *set))
        });
        let fits: Vec<(Near, &'e Set)> = fits.collect();
        let (first, set) = *fits.iter().min_by_key(|(near, _)| *near)?;
        // Another name that is read, or is unused, and fits as well leaves nothing to say.
        let is_other = |n: &SettingName| {
            n != name && near(n.as_str(), set.name.as_str()).is_some_and(|n| n <= first)
        };
        let mut fits = fits.iter().filter(|(near, _)| *near <= first);
        let is_only = fits.all(|(_, other)| other.name == set.name)
            && !self.ends.reads.iter().any(|r| is_other(&r.name));
        is_only.then_some((first, set))
    }

    /// Whether a file gives one of the two the value of the other, so that both are meant.
    fn is_handed_on(&self, name: &SettingName, set: &Set) -> bool {
        let all = &self.ends.handed_on;
        let (one, other) = (name.clone(), set.name.clone());
        all.contains(&(one.clone(), other.clone())) || all.contains(&(other, one))
    }

    /// The name in the example that is like `name` and that the code has too: it reads both, or it
    /// writes the other one in a list, a command or a test. Two settings that the code reads are
    /// one only when they differ in a letter.
    fn like_a_written_one(&self, unit: &str, name: &SettingName) -> Option<&'e Set> {
        let ends = self.ends;
        if ends.elsewhere.contains(name) || ends.on_pages.contains(name) {
            return None;
        }
        let is_like = |set: &&Set| {
            let most = match ends.reads.iter().any(|r| r.name == set.name) {
                true => Near::Slip,
                false => Near::Similar,
            };
            matches!(set.kind, Kind::Example | Kind::EnvFile)
                && set.unit == unit
                && ends.also.get(&set.name) != Some(name)
                && near(name.as_str(), set.name.as_str()).is_some_and(|n| n <= most)
        };
        ends.sets.iter().find(is_like)
    }

    /// Whether `set` gives a setting to the program that has `reads`: the file builds it, or gives it
    /// other settings of it.
    fn is_start_of(&self, name: &SettingName, set: &Set, reads: &[&Read]) -> bool {
        let place = &set.place;
        let is_started = |r: &&Read| {
            let at = (place.file.clone(), top(&r.place.file).to_string());
            self.ends.starts.contains(&at)
        };
        match self.is_own_start(place, reads) {
            Some(false) => false,
            Some(true) if has_same_start(name, &set.name) => true,
            _ => reads.iter().any(is_started),
        }
    }

    /// Whether the program that a line gives a setting to has the code that reads it. `None` when it
    /// isn't sure that the program is built here.
    fn is_own_start(&self, place: &Place, reads: &[&Read]) -> Option<bool> {
        let place = (place.file.clone(), place.line);
        let parts = self.ends.own_starts.get(&place)?;
        let has = |r: &&Read| parts.iter().any(|part| lies_in(&r.place.file, part));
        Some(reads.iter().any(has))
    }

    /// Whether the example has `name` right and `set`, on a page or where the app is started, is
    /// surely meant to be the same: the words stand in another order, or a word is missing or too
    /// many in a list that is known to be for this app.
    fn is_proof(&self, near: Near, name: &SettingName, set: &Set, reads: &[&Read]) -> bool {
        let (one, other) = (name.as_str(), set.name.as_str());
        let is_for_the_app = match set.kind {
            Kind::Started | Kind::StartedToo => self.is_own_start(&set.place, reads) == Some(true),
            Kind::Page => self.of_the_app.contains(set.place.file.as_str()),
            _ => false,
        };
        let is_alike = near == Near::Similar && has_same_start(name, &set.name);
        // `MAIL_TOKEN`, `MAIL_BOX` and `MAIL_CITY` in one place are for another program.
        let mut family = self.unused.iter().filter(|s| {
            s.place.file == set.place.file
                && s.name != set.name
                && has_same_start(&s.name, &set.name)
        });
        let is_alike = is_alike
            && !is_far_on_a_page(near, name, set)
            && !(starts_the_app(set) && is_of_a_tool(other));
        let is_one_more = is_alike && !is_plural(one, other) && family.next().is_none();
        let is_beside = reads.iter().all(|r| is_beside(&r.place));
        is_for_the_app
            && (is_other_order(one, other) || is_one_more)
            && self.files_whole
            && !is_beside
            && !is_section(name, set)
            && !self.ends.any_name
            && !self.may_be_made(name, &set.name)
    }

    /// Whether `RESULTS_SERVER_PATH` beside `RESULTS_PATH` in the code is one of several names for
    /// something else: `RESULTS_SERVER_USER` and `RESULTS_SERVER_PORT` stand in the same file.
    fn is_of_a_family(&self, name: &SettingName, set: &Set) -> bool {
        let (one, other) = (name.as_str(), set.name.as_str());
        let same = one.split('_').zip(other.split('_'));
        let same = same.take_while(|(a, b)| a == b).count();
        let words: Vec<&str> = other.split('_').collect();
        if same == 0 || words.len() <= one.split('_').count() || same + 1 >= words.len() {
            return false;
        }
        let (before, start) = (words[..same].join("_"), words[..=same].join("_"));
        // `CORS_ALLOW_HEADERS` beside `CORS_HEADERS` in the code has the same word too many.
        let has_its_own = |rest: &str| {
            let own = format!("{before}{rest}");
            self.ends.reads.iter().any(|r| r.name.as_str() == own)
        };
        let is_in = |n: &str| {
            let rest = n.strip_prefix(start.as_str());
            let rest = rest.filter(|rest| rest.is_empty() || rest.starts_with('_'));
            rest.is_some_and(|rest| !has_its_own(rest))
        };
        let others = self.unused.iter().filter(|s| {
            s.place.file == set.place.file && s.name != set.name && is_in(s.name.as_str())
        });
        others.count() >= 2
    }

    /// Whether what starts the app gives it `name` with a word in front that nothing shows to be one
    /// of the app: neither the project nor another setting has it.
    fn has_foreign_start(&self, name: &SettingName, set: &Set) -> bool {
        if !starts_the_app(set) || !has_more_in_front(name, &set.name) {
            return false;
        }
        let first = set.name.as_str().split('_').next().unwrap_or_default();
        let reads = self.ends.reads.iter().map(|r| &r.name);
        let examples = self.examples.iter().map(|(_, name)| *name);
        let mut own = reads.chain(examples).filter(|n| **n != set.name);
        let is_own = own.any(|n| n.as_str().split('_').next() == Some(first));
        let words: Vec<&str> = set.name.as_str().split('_').collect();
        let mut starts = (1..words.len()).map(|i| words[..i].concat().to_ascii_lowercase());
        !is_own
            && !starts.any(|start| {
                self.ends.projects.contains(&start)
                    || self
                        .ends
                        .projects
                        .iter()
                        .any(|p| start.len() >= 3 && p.starts_with(&start))
            })
    }

    /// Whether the example names parts of the setting: `DB__HOST` for `DB`.
    fn is_named_in_parts(&self, unit: &str, name: &SettingName) -> bool {
        let is_part = |n: &SettingName| {
            let rest = n.as_str().strip_prefix(name.as_str());
            rest.is_some_and(|rest| rest.starts_with("__"))
        };
        self.examples.iter().any(|(u, n)| *u == unit && is_part(n))
    }

    /// Whether code of the app sets the name, or a file gives it a value.
    fn has_value(&self, name: &SettingName) -> bool {
        let mut by_code = self.ends.sets.iter().filter(|s| s.kind == Kind::Code);
        self.ends.valued.contains(name)
            || by_code.any(|s| s.name == *name && !is_for_a_try(&s.place.file))
    }

    /// The place behind the doubt that something else sets the name.
    fn set_in(&self, why: Why, name: &SettingName) -> Option<Place> {
        if why != Why::SetElsewhere {
            return None;
        }
        let ends = self.ends;
        let valued = ends.set_in.get(name).filter(|_| ends.valued.contains(name));
        let known = ends.sets.iter().find(|s| s.name == *name);
        let known = known.map(|s| &s.place);
        valued.or(known).or_else(|| ends.set_in.get(name)).cloned()
    }

    /// Whether code that puts names together may ask for `other`, which the example names. It may
    /// not when the part it would need stands nowhere, and `other` is no longer than what is read:
    /// `MAIL_HOSTS` beside `MAIL_HOST`. A longer one may be made of what a person types in.
    fn may_be_made(&self, name: &SettingName, other: &SettingName) -> bool {
        self.ends.put_together.contains(other)
            && !(is_as_long(name, other) && self.ends.from_outside.contains(other))
    }

    /// Whether the code reads three settings or more that begin with the first word of `name`. Then
    /// it is a word of the app, although a package has it in its name too.
    fn is_own_word(&self, name: &SettingName) -> bool {
        let first = name.as_str().split('_').next();
        let own = self.ends.reads.iter().map(|r| r.name.as_str());
        let own: BTreeSet<&str> = own.filter(|n| n.split('_').next() == first).collect();
        own.len() >= 3
    }

    /// Nothing sets the name, and no example file names one like it.
    fn without_partner(&self, unit: &str, name: &SettingName, reads: &[&Read]) -> Outcome<'e> {
        let half = other_half((unit, name), &self.unused, &self.unset, self.ends);
        if let Some(set) = half {
            let stops = reads
                .iter()
                .any(|r| r.need >= Need::Must && !is_beside(&r.place));
            let is_sure = stops && self.files_whole && !self.ends.any_name;
            return match is_sure {
                true => Outcome::Other(Near::LeftOver, set),
                false => Outcome::Not(Why::SimilarName, Some(set)),
            };
        }
        let need = reads.iter().map(|r| r.need).max();
        let need = need.unwrap_or(Need::CanDoWithout);
        if need < Need::Needed {
            return Outcome::NotNeeded;
        }
        if self.ends.elsewhere.contains(name) {
            return match need {
                Need::Needed => Outcome::LeftOut(Why::SetElsewhere),
                _ => Outcome::Not(Why::SetElsewhere, None),
            };
        }
        if !self.ends.described.contains(unit) {
            return Outcome::NotStated;
        }
        if self.examples.iter().any(|(_, n)| *n == name) {
            return match need {
                Need::Needed => Outcome::LeftOut(Why::OnlyElsewhere),
                _ => Outcome::Not(Why::OnlyElsewhere, None),
            };
        }
        let has_example = self.examples.iter().any(|(u, _)| *u == unit);
        let stops = |r: &&&Read| !is_beside(&r.place) && r.need >= Need::Must;
        let stops: Vec<&&Read> = reads.iter().filter(stops).collect();
        if stops.is_empty() {
            return Outcome::LeftOut(Why::NothingSetsIt);
        }
        // A part that is loaded only when somebody wants it stops only then.
        let in_any_case = |r: &&&&Read| !self.ends.on_demand.contains(&r.place.file);
        let need = stops.iter().filter(in_any_case).map(|r| r.need).max();
        let to_start = need == Some(Need::ToStart);
        let is_sure = to_start || (need.is_some() && self.complete.contains(unit));
        // Who sets up the app reads the page.
        let ends = self.ends;
        let is_told = ends.on_pages.contains(name) || ends.told_in_code.contains(name);
        if !has_example || !is_sure || is_told {
            Outcome::Not(Why::StopsSomewhere, None)
        } else if !self.files_whole {
            Outcome::Not(Why::ListCutOff, None)
        } else if self.ends.not_read.iter().any(sets_more) {
            Outcome::Not(Why::WritesNotShown, None)
        } else {
            Outcome::Missing(to_start)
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
            // A page that names both means two settings.
            .filter(|s| match s.kind {
                _ if is_other_order(name.as_str(), s.name.as_str()) => {
                    !self.named_in.contains(&(s.place.file.as_str(), name))
                }
                _ if is_near(name, &s.name) == Some(Near::Slip) => s.kind != Kind::StartedToo,
                Kind::Page => !self.named_in.contains(&(s.place.file.as_str(), name)),
                Kind::PageLine => !self.ends.on_pages.contains(name),
                kind => kind != Kind::StartedToo,
            })
            .filter(|s| !self.ends.asked_by_tests.contains(&s.name) && !self.is_handed_on(name, s))
            // `PIP_NO_CACHE_DIR` is for `pip`, whatever the code calls its own setting.
            .filter(|s| !is_for_a_tool(name, s) && !self.is_only_for_a_tool(name, s))
        {
            if let Some(near) = is_near(name, &set.name) {
                fits.entry(&set.name).or_insert((near, set));
            }
        }
        let (near, set) = fits.values().min_by_key(|(near, _)| *near).copied()?;
        // One that is nearer than all others is the one.
        let fitting = fits.values().filter(|(n, _)| *n <= near).count();
        let others = self
            .unset
            .iter()
            .filter(|(u, n)| *u == unit && is_near(n, &set.name).is_some_and(|n| n <= near))
            .count();
        let is_only = fitting == 1 && others == 1 && set.unit == unit;
        Some((near, set, is_only))
    }
}
