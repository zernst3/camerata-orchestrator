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
use super::near::{Near, Words};
use crate::client_server::Place;
use crate::ends_notes::listed;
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
}

/// Hold the two ends of every key against each other.
pub fn compare(ends: &StoredEnds) -> Compared {
    let keys = keys(ends);
    let mut comparison = Comparison {
        ends,
        words: Words::new(keys.iter().map(|k| k.key.as_str())),
        found: Compared {
            keys: keys.len(),
            both_ends: keys.iter().filter(|k| k.is_written && k.is_read).count(),
            not_counted: ends.not_counted.clone(),
            ..Compared::default()
        },
        keys: &keys,
    };
    comparison.names();
    comparison.insides();
    comparison.found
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
        let rest = loose
            .into_iter()
            .filter(|end| !done.contains(&(end.store, end.key.clone())));
        self.found.loose = rest.collect();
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
        if let Some((near, written)) = self.nearest(other, missing) {
            let is_other = near > Near::Order;
            let is_old = match is_removal {
                true => is_other || self.is_beside(other, &written),
                // Nothing reads the key it is put into: a copy that is kept for a bad day.
                false => moves && is_other,
            };
            return (!is_old).then_some((written, true, true));
        }
        if moves {
            return None;
        }
        // One that is written and read elsewhere: this reader looks under a wrong name, or it
        // still looks under an old one.
        let used = self
            .keys
            .iter()
            .filter(|key| family(key.store) && key.is_read);
        if let Some((near, written)) = self.nearest(other, used) {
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
        // Nothing but the place: the one key of a file that is only read, and the one that is only
        // written.
        let mut here = loose
            .iter()
            .filter(|end| family(end.store) && end.place.file == other.place.file);
        let (reads, writes): (Vec<_>, Vec<_>) = here
            .by_ref()
            .filter(|end| end.side != Side::Removed)
            .partition(|end| end.side == Side::Read);
        match (reads.as_slice(), writes.as_slice()) {
            ([_], [written]) if !self.ends.mentions.contains_key(&written.key) => {
                Some(((*written).clone(), !is_cookie(other.store), true))
            }
            _ => None,
        }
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

    /// Whether one function uses both keys: it looks under the old name after the new one.
    fn is_beside(&self, other: &LooseEnd, written: &LooseEnd) -> bool {
        let of = |end: &LooseEnd| -> BTreeSet<_> {
            let uses = self.uses(end.store, &end.key);
            uses.filter_map(|one| one.within.clone()).collect()
        };
        !of(other).is_disjoint(&of(written))
    }

    // --- What stands inside.

    fn insides(&mut self) {
        let mut by_key: BTreeMap<(Store, &str), Vec<&StoredUse>> = BTreeMap::new();
        for one in &self.ends.uses {
            by_key.entry((one.store, &one.key)).or_default().push(one);
        }
        for ((store, key), uses) in by_key {
            let of = |act| uses.iter().filter(move |one| one.act == act);
            let writes: Vec<&StoredUse> = of(Act::Write).copied().collect();
            let Some(first) = writes.first() else {
                continue;
            };
            let all = writes.iter().map(|one| one.inside.clone());
            let written = all.reduce(Inside::or).unwrap_or_default();
            let reads: Vec<&StoredUse> = of(Act::Read).copied().collect();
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
        let is_near = |one: &&&str| {
            Words::new([name, **one].into_iter())
                .near(name, one)
                .is_some()
        };
        let instead = match lost.as_slice() {
            [one] => Some(*one),
            _ => lost.iter().find(is_near).copied(),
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
        // The code does without it, and nothing that is written gets lost.
        match copes && instead.is_none() {
            true => self.found.without.push(difference),
            false => self.found.differences.push(difference),
        }
    }

    fn texts(&mut self, value: &Written<'_>, reads: &[&StoredUse]) {
        let writes = &value.inside.texts;
        if !value.inside.shows("") || writes.is_empty() || !value.inside.fields.is_empty() {
            return;
        }
        for one in reads {
            let compared = &one.inside.texts;
            if compared.is_empty() || !compared.is_disjoint(writes) {
                continue;
            }
            self.found.differences.push(Difference::Text {
                store: value.store,
                key: value.key.to_string(),
                compared: compared.iter().cloned().collect(),
                read: one.place.clone(),
                writes: writes.iter().cloned().collect(),
                written: value.place.clone(),
            });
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

fn name_of(store: Store) -> &'static str {
    match store {
        Store::Cookie => "a cookie",
        Store::Local => "local storage",
        Store::Session => "session storage",
    }
}

fn quoted(texts: &[String]) -> String {
    let texts: Vec<String> = texts.iter().map(|text| format!("`{text}`")).collect();
    texts.join(", ")
}

impl Difference {
    /// The difference as a sentence for the operator, with both places.
    pub fn line(&self) -> String {
        match self {
            Difference::Name {
                other,
                written,
                is_lost,
            } => {
                let done = match other.side {
                    Side::Removed => "removed from",
                    _ => "read from",
                };
                let start = format!(
                    "`{}` is {done} {} in {}, and nothing writes it",
                    other.key,
                    name_of(other.store),
                    spot(&other.place)
                );
                let there = format!(
                    "`{}` is written to {} in {}",
                    written.key,
                    name_of(written.store),
                    spot(&written.place)
                );
                match (is_lost, other.side) {
                    (true, Side::Removed) => format!("{start}. {there}, and nothing removes it."),
                    (true, _) => format!("{start}. {there}, and nothing reads it."),
                    (false, Side::Removed) => {
                        format!("{start}. {there}, and removed elsewhere.")
                    }
                    (false, _) => format!("{start}. {there}."),
                }
            }
            Difference::Field {
                store,
                key,
                field,
                read,
                written,
                instead,
            } => {
                let start = format!(
                    "`{key}` in {}: the code in {} reads `{field}` from it, and nothing writes that",
                    name_of(*store),
                    spot(read)
                );
                match instead {
                    Some(name) => format!(
                        "{start}. `{name}` is written in {}, and nothing reads it.",
                        spot(written)
                    ),
                    None => format!("{start}. The value is written in {}.", spot(written)),
                }
            }
            Difference::Text {
                store,
                key,
                compared,
                read,
                writes,
                written,
            } => format!(
                "`{key}` in {}: the code in {} compares it with {}, and only {} is written, in {}.",
                name_of(*store),
                spot(read),
                quoted(compared),
                quoted(writes),
                spot(written)
            ),
        }
    }
}

impl Compared {
    /// The lines for the operator: the numbers and what was not looked at, each difference, what
    /// nobody can tell, and each key with one end.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if self.keys > 0 {
            lines.push(self.coverage());
        }
        lines.extend(self.differences.iter().map(Difference::line));
        let held = self.held.iter();
        lines.extend(
            held.map(|one| format!("Likely a fault, for a person to check: {}", one.line())),
        );
        for one in &self.not_compared {
            lines.push(format!(
                "Can't tell whether both ends of `{}` ({}) say the same: {}.",
                one.key,
                spot(&one.place),
                one.reason
            ));
        }
        for one in &self.without {
            lines.push(format!("Worth knowing: {}", one.line()));
        }
        for end in &self.loose {
            let (key, store, place) = (&end.key, name_of(end.store), spot(&end.place));
            lines.push(match end.side {
                Side::Written => format!(
                    "`{key}` is written to {store} in {place}, and no file we read reads it."
                ),
                Side::Read => format!(
                    "`{key}` is read from {store} in {place}, and no file we read writes it."
                ),
                Side::Removed => format!(
                    "`{key}` is removed from {store} in {place}, and no file we read writes it."
                ),
            });
        }
        let mut reasons: Vec<(&str, Vec<String>)> = Vec::new();
        for one in &self.not_counted {
            let place = spot(&one.place);
            match reasons.iter_mut().find(|(reason, _)| *reason == one.reason) {
                Some((_, places)) => places.push(place),
                None => reasons.push((&one.reason, vec![place])),
            }
        }
        for (reason, places) in reasons {
            lines.push(format!("Not counted: {reason}, in {}.", listed(places)));
        }
        lines
    }

    /// The first line: how much was compared, and what was not.
    fn coverage(&self) -> String {
        let word = if self.keys == 1 { "key" } else { "keys" };
        let mut line = format!(
            "Stored data: {} {word}, {} with both ends.",
            self.keys, self.both_ends
        );
        let shown = self.with_fields - self.fields_not_shown.len();
        if self.with_fields > 0 {
            line.push_str(&format!(
                " The fields inside a value were compared for {shown} of the {} whose fields the code reads.",
                self.with_fields
            ));
        }
        if !self.fields_not_shown.is_empty() {
            let names = self.fields_not_shown.iter().map(|key| format!("`{key}`"));
            line.push_str(&format!(
                " Not compared, because the code does not show what is written: {}.",
                listed(names)
            ));
        }
        line
    }
}
