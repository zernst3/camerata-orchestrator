//! Both ends of a stored value held against each other: a key that is read under another name than
//! it is written under, and what stands inside a value.
//!
//! A key that is only written, or only read, is no fault by itself: another program may be the
//! other end, a person sets it to look for a fault, or the code still looks under an old name. It
//! is one when the other end stands there under a name like it.

use std::collections::{BTreeMap, BTreeSet};

use super::count::{keys, Ends, LooseEnd, Side};
use super::form::{last_of, way_to, ITEM};
use super::form::{Act, Field, Hides, Inside, NotCounted, Store, StoredEnds, StoredUse};
use super::near::{are_variants, may_be_two, meets, Near, Words};
use crate::client_server::Place;
use crate::ends_shared::spot;

/// What does not fit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Difference {
    /// A key that is read or removed and that nothing writes, beside one that is written.
    Name {
        other: LooseEnd,
        written: LooseEnd,
        /// Nothing reads (or removes) what is written.
        is_lost: bool,
    },
    /// A field that is read and that nothing writes.
    Field {
        store: Store,
        key: String,
        field: String,
        read: Place,
        /// The value, or a field that is written and that nothing reads.
        written: Place,
        instead: Option<String>,
    },
    /// A value that is compared with texts of which none is written.
    Text {
        store: Store,
        key: String,
        compared: Vec<String>,
        read: Place,
        writes: Vec<String>,
        written: Place,
    },
}

/// Something that could not be compared, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotCompared {
    pub key: String,
    pub place: Place,
    pub reason: String,
}

/// The result.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Compared {
    /// Keys, each store by itself.
    pub keys: usize,
    /// Keys that the code writes and reads.
    pub both_ends: usize,
    pub differences: Vec<Difference>,
    /// Two keys with one end each that nothing but their place holds together. A person decides.
    pub held: Vec<Difference>,
    /// Fields that nothing writes and that the code does without.
    pub without: Vec<Difference>,
    /// "Can't tell".
    pub not_compared: Vec<NotCompared>,
    /// Keys with one end that nothing speaks against.
    pub loose: Vec<LooseEnd>,
    /// Keys whose fields are read, and those of them whose writing side does not show its fields.
    pub with_fields: usize,
    pub fields_not_shown: Vec<String>,
    pub not_counted: Vec<NotCounted>,
    /// Keys whose other end is only a key with a part that is not shown, and that key.
    pub by_a_gap: Vec<(String, String)>,
}

/// Hold the two ends of every key against each other.
pub fn compare(ends: &StoredEnds) -> Compared {
    let keys = keys(ends);
    let mut comparison = Comparison {
        ends,
        words: Words::new(keys.iter().map(|k| k.key.as_str())),
        found: Compared {
            keys: keys.len(),
            both_ends: keys
                .iter()
                .filter(|k| k.is_written && k.is_read && k.fits.is_none())
                .count(),
            not_counted: ends.not_counted.clone(),
            by_a_gap: by_a_gap(&keys),
            ..Compared::default()
        },
        keys: &keys,
    };
    comparison.names();
    comparison.insides();
    comparison.found
}

/// The keys that have both ends only because something may stand in the gap of another key.
fn by_a_gap(keys: &[Ends]) -> Vec<(String, String)> {
    let fits = keys.iter().filter_map(|k| Some((k, k.fits.as_ref()?)));
    fits.map(|(k, (gap, _))| (k.key.clone(), gap.clone()))
        .collect()
}

struct Comparison<'a> {
    ends: &'a StoredEnds,
    keys: &'a [Ends],
    words: Words,
    found: Compared,
}

fn is_cookie(store: Store) -> bool {
    store == Store::Cookie
}

impl Comparison<'_> {
    fn uses<'k>(&'k self, store: Store, key: &'k str) -> impl Iterator<Item = &'k StoredUse> {
        let mine = move |one: &&StoredUse| one.store == store && one.key == key;
        self.ends.uses.iter().filter(mine)
    }

    // --- The names of the keys.

    fn names(&mut self) {
        let loose: Vec<LooseEnd> = self.keys.iter().filter_map(Ends::loose).collect();
        let mut done: BTreeSet<(Store, String)> = BTreeSet::new();
        for other in loose.iter().filter(|end| end.side != Side::Written) {
            crate::ends_stop::look();
            let Some((written, is_sure, is_lost)) = self.other_name(other, &loose) else {
                continue;
            };
            done.insert((other.store, other.key.clone()));
            done.insert((written.store, written.key.clone()));
            if let Some((place, reason)) = self.may_be_written(&other.key) {
                self.found.not_compared.push(NotCompared {
                    key: other.key.clone(),
                    place: other.place.clone(),
                    reason: format!(
                        "`{}` is written in {}, and {reason} in {}",
                        written.key,
                        spot(&written.place),
                        spot(&place)
                    ),
                });
                continue;
            }
            let difference = Difference::Name {
                other: other.clone(),
                written,
                is_lost,
            };
            match is_sure {
                true => self.found.differences.push(difference),
                false => self.found.held.push(difference),
            }
        }
        self.only_by_a_gap(&loose, &mut done);
        let rest = loose
            .into_iter()
            .filter(|end| !done.contains(&(end.store, end.key.clone())));
        self.found.loose = rest.collect();
    }

    /// Two keys alike of which one is read and the other one written, where a key with a gap may
    /// become either: `quiz_collapsed` and `quiz_side_collapsed` beside `quiz_{}`.
    fn only_by_a_gap(&mut self, loose: &[LooseEnd], done: &mut BTreeSet<(Store, String)>) {
        let fitting: Vec<LooseEnd> = self.keys.iter().filter_map(Ends::fitting).collect();
        let all = || loose.iter().chain(&fitting);
        for other in all().filter(|end| end.side == Side::Read) {
            crate::ends_stop::look();
            let writes = all().filter(|end| {
                end.side == Side::Written
                    && is_cookie(end.store) == is_cookie(other.store)
                    && !done.contains(&(end.store, end.key.clone()))
            });
            let mut alike = writes.filter(|end| {
                self.words
                    .near(&other.key, &end.key)
                    .is_some_and(|n| n > Near::OtherStore)
            });
            let (Some(written), None) = (alike.next(), alike.next()) else {
                continue;
            };
            let gap = [other, written].into_iter().find_map(|end| {
                let mut keys = self.keys.iter();
                let key = keys.find(|key| key.store == end.store && key.key == end.key)?;
                key.fits.clone()
            });
            let Some((gap, place)) = gap else {
                continue;
            };
            if self.is_beside(other, written) {
                continue;
            }
            self.found.not_compared.push(NotCompared {
                key: other.key.clone(),
                place: other.place.clone(),
                reason: format!(
                    "`{}` is written in {}, and `{gap}` in {} may become either of them",
                    written.key,
                    spot(&written.place),
                    spot(&place)
                ),
            });
            done.insert((other.store, other.key.clone()));
            done.insert((written.store, written.key.clone()));
        }
    }

    /// What may write a key that is only read here.
    fn may_be_written(&self, key: &str) -> Option<(Place, String)> {
        if let Some(place) = self.ends.mentions.get(key) {
            let reason = "it is not known what is done with the key";
            return Some((place.clone(), reason.to_string()));
        }
        let mut hidden = self.ends.not_counted.iter();
        let one = hidden.find(|one| one.hides == Hides::Everything)?;
        Some((one.place.clone(), one.reason.clone()))
    }

    /// The key that is meant by one that is read or removed and never written, whether that is
    /// sure, and whether the other end of it is missing too.
    fn other_name(&self, other: &LooseEnd, loose: &[LooseEnd]) -> Option<(LooseEnd, bool, bool)> {
        // An old key that is put into a new one.
        let moves = self.uses(other.store, &other.key).any(|one| one.moves);
        let family = |store: Store| is_cookie(store) == is_cookie(other.store);
        let is_removal = other.side == Side::Removed;
        // Those whose own other end is missing.
        let missing = self.keys.iter().filter(|key| {
            family(key.store)
                && match is_removal {
                    true => !key.is_removed,
                    false => !key.is_read,
                }
        });
        // One that is written and read elsewhere: this reader looks under a wrong name, or it
        // still looks under an old one.
        let used = self
            .keys
            .iter()
            .filter(|key| family(key.store) && key.is_read);
        let used = self.nearest(other, used);
        let is_nearest = |near: Near| used.as_ref().is_none_or(|(of_used, _)| near <= *of_used);
        let missing = self.nearest(other, missing);
        if let Some((near, written)) = missing.filter(|(near, _)| is_nearest(*near)) {
            let is_other = near > Near::Order;
            // One word more, or another ending, makes another key as easily as a wrong one: only what
            // is stored tells them apart.
            let may_be_two =
                matches!(near, Near::Part | Near::OneWord) && may_be_two(&other.key, &written.key);
            let is_sure = match may_be_two && !is_removal {
                true => self.holds_the_same(other, &written)?,
                false => true,
            };
            let is_old = match is_removal {
                true => is_other || self.is_beside(other, &written),
                // Nothing reads the key it is put into: a copy that is kept for a bad day.
                // A state of the page that both have in common is none.
                false => moves && is_other && self.is_in_one_function(other, &written),
            };
            return (!is_old).then_some((written, is_sure, true));
        }
        if moves {
            return None;
        }
        if let Some((near, written)) = used {
            let is_removed = self
                .uses(other.store, &other.key)
                .any(|one| one.act == Act::Remove);
            let is_old = near > Near::Order
                || (is_removed && !is_removal)
                || self.is_beside(other, &written);
            // What is removed under two names may be an old one.
            return (!is_old).then_some((written, !is_removal, false));
        }
        if is_removal {
            return None;
        }
        if let Some(written) = self.only_pair(other, loose) {
            let is_sure = match may_be_two(&other.key, &written.key) {
                true => self.holds_the_same(other, &written)?,
                false => true,
            };
            return Some((written, is_sure, true));
        }
        // Nothing but the place: the one key of a file that is only read, and the one that is only
        // written. The place alone proves nothing.
        let mut here = loose
            .iter()
            .filter(|end| family(end.store) && end.place.file == other.place.file);
        let (reads, writes): (Vec<_>, Vec<_>) = here
            .by_ref()
            .filter(|end| end.side != Side::Removed)
            .partition(|end| end.side == Side::Read);
        match (reads.as_slice(), writes.as_slice()) {
            ([_], [written]) if !self.ends.mentions.contains_key(&written.key) => {
                let is_sure = self.holds_the_same(other, written)?;
                let mut reads = self.uses(other.store, &other.key);
                if !is_sure && reads.any(|one| !one.inside.texts.is_empty()) {
                    return None;
                }
                Some(((*written).clone(), is_sure, true))
            }
            _ => self.by_shape(other, loose),
        }
    }

    /// `visit.{}` is the only key with a gap that is read and not written, and `session.{}` the
    /// only one that is written and not read. A person sees whether the same thing is meant.
    fn by_shape(&self, other: &LooseEnd, loose: &[LooseEnd]) -> Option<(LooseEnd, bool, bool)> {
        let shape = |key: &str| -> String {
            let key = key.replace("{}", "\0");
            key.split(|c: char| c.is_alphanumeric())
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join("a")
        };
        if !other.key.contains("{}") || self.uses(other.store, &other.key).any(|one| one.moves) {
            return None;
        }
        let mut alike = loose.iter().filter(|end| {
            end.side != Side::Removed
                && is_cookie(end.store) == is_cookie(other.store)
                && shape(&end.key) == shape(&other.key)
        });
        let (Some(one), Some(two), None) = (alike.next(), alike.next(), alike.next()) else {
            return None;
        };
        let written = [one, two].into_iter().find(|e| e.side == Side::Written)?;
        let is_pair = [one, two].iter().any(|end| end.key == other.key)
            && !self.is_beside(other, written)
            && !self.ends.mentions.contains_key(&written.key);
        is_pair.then(|| (written.clone(), false, true))
    }

    /// The key that is only written and that differs from `other` in the ending of a word or in a
    /// word more, however common the words they share are. No third key may fit either of them.
    fn only_pair(&self, other: &LooseEnd, loose: &[LooseEnd]) -> Option<LooseEnd> {
        let fit = |one: &LooseEnd, side: Side| -> Vec<&LooseEnd> {
            let ends = loose.iter().filter(|end| {
                end.side == side
                    && end.store == one.store
                    && are_variants(&one.key, &end.key)
                    && !self.ends.mentions.contains_key(&end.key)
            });
            ends.collect()
        };
        let written = fit(other, Side::Written);
        let [written] = written.as_slice() else {
            return None;
        };
        let is_only = fit(written, Side::Read).len() == 1 && !self.is_beside(other, written);
        is_only.then(|| (*written).clone())
    }

    /// Whether what is read from one key is what is written under the other one. `None`: it is not.
    fn holds_the_same(&self, other: &LooseEnd, written: &LooseEnd) -> Option<bool> {
        let all = |end: &LooseEnd, act: Act| {
            let uses = self.uses(end.store, &end.key).filter(|one| one.act == act);
            uses.map(|one| one.inside.clone())
                .reduce(Inside::or)
                .unwrap_or_default()
        };
        let (read, put) = (all(other, Act::Read), all(written, Act::Write));
        if read.fields.keys().any(|way| put.fields.contains_key(way)) {
            return Some(true);
        }
        // One state of the page is filled from the one key and put under the other one.
        let held = |end: &LooseEnd, act: Act| -> BTreeSet<String> {
            let uses = self.uses(end.store, &end.key).filter(|one| one.act == act);
            uses.flat_map(|one| one.held.clone()).collect()
        };
        if !held(other, Act::Read).is_disjoint(&held(written, Act::Write)) {
            return Some(true);
        }
        if !read.texts.is_empty() {
            // `=== "1"` of a flag that a person sets, beside the time of the last visit.
            let is_same = !read.texts.is_disjoint(&put.texts);
            return (is_same || !put.shows("")).then_some(is_same);
        }
        let is_other = !read.fields.is_empty() && !put.fields.is_empty() && put.shows("");
        (!is_other).then_some(false)
    }

    /// The one key that is written and that is likest to `other`.
    fn nearest<'k>(
        &self,
        other: &LooseEnd,
        keys: impl Iterator<Item = &'k Ends>,
    ) -> Option<(Near, LooseEnd)> {
        let mut found: Vec<(Near, LooseEnd)> = Vec::new();
        for key in keys {
            crate::ends_stop::look();
            #[cfg(test)]
            crate::ends_shared::steps::add(1);
            let Some(place) = &key.written else {
                continue;
            };
            if let Some(near) = self.words.near(&other.key, &key.key) {
                let written = LooseEnd {
                    store: key.store,
                    key: key.key.clone(),
                    side: Side::Written,
                    place: place.clone(),
                };
                found.push((near, written));
            }
        }
        let best = found.iter().map(|(near, _)| *near).min()?;
        found.retain(|(near, _)| *near == best);
        // One of several may be meant, or none.
        (found.len() == 1).then(|| found.remove(0))
    }

    /// Whether one function uses both keys: it looks under the old name after the new one, or
    /// removes the old one where it writes the new one. A function that reads the one key and
    /// writes the other one does neither.
    fn is_beside(&self, other: &LooseEnd, written: &LooseEnd) -> bool {
        let is_removal = other.side == Side::Removed;
        let within = self.within(written, |act| is_removal || act != Act::Write);
        !self.within(other, |_| true).is_disjoint(&within)
    }

    fn is_in_one_function(&self, other: &LooseEnd, written: &LooseEnd) -> bool {
        let any = |_| true;
        !self
            .within(other, any)
            .is_disjoint(&self.within(written, any))
    }

    /// The functions that do something with a key.
    fn within(&self, end: &LooseEnd, is_meant: impl Fn(Act) -> bool) -> BTreeSet<&(String, u32)> {
        let uses = self.ends.uses.iter();
        let mine = uses.filter(|one| one.store == end.store && one.key == end.key);
        mine.filter(|one| is_meant(one.act))
            .filter_map(|one| one.within.as_ref())
            .collect()
    }

    // --- What stands inside.

    fn insides(&mut self) {
        let mut by_key: BTreeMap<(Store, &str), Vec<&StoredUse>> = BTreeMap::new();
        for one in &self.ends.uses {
            by_key.entry((one.store, &one.key)).or_default().push(one);
        }
        let mut with_gap: Vec<(Store, &str)> = by_key.keys().copied().collect();
        with_gap.retain(|(_, key)| key.contains("{}"));
        for (at, uses) in &by_key {
            let (store, key) = *at;
            let of = |act| uses.iter().copied().filter(move |one| one.act == act);
            // `ui.{}` of `save(user.id)` is written by the function that writes `ui.a`.
            let others = |act: Act| -> Vec<&StoredUse> {
                let all: Vec<(Store, &str)> = match key.contains("{}") {
                    true => by_key.keys().copied().collect(),
                    false => with_gap.clone(),
                };
                let all = all
                    .into_iter()
                    .filter(|(of, other)| *of == store && *other != key && meets(key, other));
                let all = all.flat_map(|other| by_key.get(&other).into_iter().flatten().copied());
                all.filter(|one| one.act == act).collect()
            };
            let mut writes: Vec<&StoredUse> = of(Act::Write).collect();
            let reads: Vec<&StoredUse> = of(Act::Read).collect();
            if reads.is_empty() {
                continue;
            }
            let more = others(Act::Write);
            let is_one = |one: &&StoredUse| reads.iter().any(|read| read.is_named_as(one));
            if writes.is_empty() && !more.iter().any(is_one) {
                // What stands in the gap is not known, so neither is what is read.
                if !more.is_empty() && reads.iter().any(|one| !one.inside.fields.is_empty()) {
                    self.found.with_fields += 1;
                    self.found.fields_not_shown.push(key.to_string());
                }
                continue;
            }
            writes.extend(more);
            let Some(first) = writes.first() else {
                continue;
            };
            let all = writes.iter().map(|one| one.inside.clone());
            let written = all.reduce(Inside::or).unwrap_or_default();
            let value = Written {
                store,
                key,
                place: &first.place,
                inside: written,
            };
            self.fields(&value, &reads);
            self.texts(&value, &reads);
        }
    }

    fn fields(&mut self, value: &Written<'_>, reads: &[&StoredUse]) {
        let mut places: BTreeMap<&str, Vec<&Field>> = BTreeMap::new();
        for (way, field) in reads.iter().flat_map(|one| &one.inside.fields) {
            places.entry(way).or_default().push(field);
        }
        if places.is_empty() {
            return;
        }
        self.found.with_fields += 1;
        let written = &value.inside;
        let mut is_shown = true;
        for (way, places) in &places {
            let (of, name) = last_of(way);
            if written.fields.contains_key(*way) || places.iter().any(|field| field.is_set) {
                continue;
            }
            // Of a way that is missing only the first part is named.
            let owner = of.trim_end_matches(ITEM);
            if !owner.is_empty() && !written.fields.contains_key(owner) {
                continue;
            }
            if !written.shows(of) || written.names_of(of).next().is_none() {
                is_shown = false;
                continue;
            }
            self.field(value, reads, (of, name), places);
        }
        if !is_shown {
            self.found.fields_not_shown.push(value.key.to_string());
        }
    }

    /// A field `name` of what `of` leads to is read, and nothing writes it.
    fn field(
        &mut self,
        value: &Written<'_>,
        reads: &[&StoredUse],
        (of, name): (&str, &str),
        places: &[&Field],
    ) {
        let written = &value.inside;
        let is_read = |name: &str| {
            let way = way_to(of, name);
            reads.iter().any(|one| one.inside.fields.contains_key(&way))
        };
        // Written, and nothing reads it.
        let is_all_read = reads.iter().all(|one| one.inside.shows(of));
        let lost: Vec<&str> = written
            .names_of(of)
            .filter(|name| is_all_read && !is_read(name))
            .collect();
        let is_near = |one: &&str| {
            are_variants(name, one)
                || Words::new([name, *one].into_iter())
                    .near(name, one)
                    .is_some()
        };
        let instead = match lost.as_slice() {
            [one] => Some(*one),
            _ => lost.iter().copied().find(is_near),
        };
        let Some(first) = places.first() else {
            return;
        };
        let mut beside = places.iter().flat_map(|field| &field.beside);
        if beside.any(|name| written.fields.contains_key(&way_to(of, name))) {
            return;
        }
        let copes = places.iter().any(|field| field.copes);
        let place = instead.and_then(|name| written.fields.get(&way_to(of, name)));
        let difference = Difference::Field {
            store: value.store,
            key: value.key.to_string(),
            field: way_to(of, name),
            read: first.place.clone(),
            written: place.map_or(value.place, |field| &field.place).clone(),
            instead: instead.map(|name| way_to(of, name)),
        };
        // `ui.a` and `ui.{}` of one function: its fault is named once.
        let is_named = |known: &Difference| match (known, &difference) {
            (
                Difference::Field { field, read, .. },
                Difference::Field {
                    field: this,
                    read: at,
                    ..
                },
            ) => field == this && read == at,
            _ => false,
        };
        if self
            .found
            .differences
            .iter()
            .chain(&self.found.without)
            .any(is_named)
        {
            return;
        }
        // The code does without it. A field beside it that nobody reads, such as a version, is no
        // proof, unless the two names are alike or nothing of the value is read.
        let is_matched = places.iter().any(|field| field.is_matched);
        let is_all_lost = lost.len() == written.names_of(of).count();
        let is_meant = instead.is_some_and(|name| is_near(&name) || is_matched || is_all_lost);
        match copes && !is_meant {
            true => self.found.without.push(difference),
            false => self.found.differences.push(difference),
        }
    }

    fn texts(&mut self, value: &Written<'_>, reads: &[&StoredUse]) {
        let writes = &value.inside.texts;
        if !value.inside.shows("") || writes.is_empty() || !value.inside.fields.is_empty() {
            return;
        }
        // Beside a place that knows what is written, a text may be one of an older version.
        let is_known = reads
            .iter()
            .any(|one| one.inside.texts.is_empty() || !one.inside.texts.is_disjoint(writes));
        for one in reads {
            let compared = &one.inside.texts;
            if compared.is_empty() || !compared.is_disjoint(writes) {
                continue;
            }
            let difference = Difference::Text {
                store: value.store,
                key: value.key.to_string(),
                compared: compared.iter().cloned().collect(),
                read: one.place.clone(),
                writes: writes.iter().cloned().collect(),
                written: value.place.clone(),
            };
            match is_known {
                true => self.found.without.push(difference),
                false => self.found.differences.push(difference),
            }
        }
    }
}

/// What every place that writes a key puts under it.
struct Written<'a> {
    store: Store,
    key: &'a str,
    place: &'a Place,
    inside: Inside,
}
