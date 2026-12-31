//! Holds what the receivers take against what the senders give.

use std::collections::{BTreeMap, BTreeSet};

use super::rows::EACH;
use super::{Body, Fields, Given, Need, Path, Read, Shape, Taken, What, When};
use crate::client_server::Place;
use crate::message_ends::near;

/// What is wrong with a part of a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Wrong {
    /// The receiver reads it, and nobody gives it.
    NotGiven,
    /// The receiver can't do without it, and some of the senders leave it out.
    LeftOut,
    /// It is given as another kind of value than the receiver takes.
    OtherKind(What, What),
    /// The receiver takes fewer values than are given, and fails with more.
    TooMany,
    /// A value is given by a name that the receiver doesn't take, and it fails with it.
    NotTaken,
    /// The sender waits for an answer, and the receiver takes no function to give it with.
    NotAnswered,
}

/// One part of a message that is not right.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub wrong: Wrong,
    /// The value and the field in words: `order.id` of the first value.
    pub path: Path,
    /// The name of the parameter that gets the value.
    pub name: Option<String>,
    /// Where the receiver reads it.
    pub read: Place,
    /// A field that is given, that nobody reads, and that may be this one under another name.
    pub instead: Option<String>,
    /// The senders it is about, by their position in the list that was given.
    pub senders: Vec<usize>,
}

/// Why nobody can tell about a part of a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Unclear {
    /// The receiver asks for it, and nobody gives it.
    OnlyAsked,
    /// One sender leaves it out, and the receiver goes on without it.
    SomeLeaveOut,
    /// The receiver hands on a value, and nobody gives one.
    NoValue,
    /// Another sender may give it.
    MayBeGiven,
    /// Another receiver of the same name takes it as it is given, and only one of them runs.
    OneOfSeveral,
    /// One of several answers doesn't have it, and nothing shows that the code looks which it is.
    OtherAnswer,
    /// Nothing that is sent under the name fits, and one side may belong to something else.
    NotProven,
}

impl Unclear {
    pub fn words(self) -> &'static str {
        match self {
            Unclear::OnlyAsked | Unclear::SomeLeaveOut | Unclear::NoValue => {
                "a field is read that a sender leaves out, and the code goes on without it"
            }
            Unclear::OneOfSeveral => {
                "it is defined more than once, and only one of these fits what is given"
            }
            Unclear::OtherAnswer => {
                "a field is read that one of several answers leaves out, and nothing shows a look at which answer it is"
            }
            Unclear::NotProven => {
                "what is sent doesn't fit what is read, and the code does not show that both belong to one connection"
            }
            Unclear::MayBeGiven => "the code does not show whether a field that is read is sent",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub parts: Vec<Part>,
    pub unclear: Vec<(Unclear, Path, Place)>,
}

/// What one sender has at a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum There {
    Is(What),
    Nothing,
    /// It is there, and the code doesn't show what it is.
    Something,
    /// Nobody can tell whether it is there.
    Unknown,
    Missing,
    /// The code never gets to the read with what this one gives: `if (answer.ok)`.
    NeverRead,
    /// What it should be a field of is something else.
    NotIn(What),
}

/// What every list has.
pub(super) const OF_LISTS: &[&str] = &[
    "append",
    "at",
    "concat",
    "copy",
    "copyWithin",
    "count",
    "data",
    "entries",
    "every",
    "extend",
    "fill",
    "filter",
    "find",
    "findIndex",
    "findLast",
    "findLastIndex",
    "flat",
    "flatMap",
    "forEach",
    "includes",
    "index",
    "indexOf",
    "insert",
    "items",
    "iterator",
    "join",
    "keys",
    "lastIndexOf",
    "length",
    "map",
    "pop",
    "push",
    "reduce",
    "reduceRight",
    "remove",
    "reverse",
    "shift",
    "size",
    "slice",
    "some",
    "sort",
    "splice",
    "toReversed",
    "toSorted",
    "toSpliced",
    "toString",
    "unshift",
    "values",
    "with",
];

/// Holds one receiver against its senders. `all_known` says that there are no others.
pub fn hold(taken: &Taken, senders: &[&Body], all_known: bool) -> Found {
    let given: Vec<Option<Given>> = senders
        .iter()
        .map(|body| match body {
            Body::Given(given) => Some(without_answer(given, taken)),
            _ => None,
        })
        .collect();
    let mut found = Found::default();
    let mut all: BTreeMap<&Path, Vec<&Read>> = BTreeMap::new();
    for read in &taken.reads {
        all.entry(&read.path).or_default().push(read);
    }
    let mut settled: BTreeSet<&Path> = BTreeSet::new();
    // The senders that leave out an object. Nothing more is said of the fields in it.
    let mut without: Vec<(&Path, Vec<usize>)> = Vec::new();
    for (path, reads) in &all {
        // What is said of an object holds for its fields.
        let is_in =
            |outer: &&&Path| outer.value == path.value && path.fields.starts_with(&outer.fields);
        if settled.iter().any(|outer| is_in(&outer)) {
            continue;
        }
        let has_no_outer = |sender: usize| {
            let mut all = without.iter();
            all.any(|(outer, senders)| is_in(&outer) && senders.contains(&sender))
        };
        let there: Vec<There> = given
            .iter()
            .enumerate()
            .map(|(sender, given)| match given {
                _ if has_no_outer(sender) => There::NeverRead,
                Some(given) if reads.iter().all(|read| is_never_read(given, taken, read)) => {
                    There::NeverRead
                }
                Some(given) => at(given, taken, path),
                None => There::Unknown,
            })
            .collect();
        let missing = there.iter().enumerate();
        let missing = missing.filter(|(_, there)| **there == There::Missing);
        let missing: Vec<usize> = missing.map(|(sender, _)| sender).collect();
        let is_there = |there: &There| matches!(there, There::Is(_) | There::Something);
        // When the message itself decides, its other kinds have other fields.
        let is_of_all = reads.iter().all(|read| read.when != When::ByMessage);
        let some_have_it = is_of_all && !missing.is_empty() && there.iter().any(is_there);
        let of = Of {
            taken,
            given: &given,
            there,
            all_known: all_known && !given.is_empty(),
        };
        let is_settled = of.look(path, reads, &mut found);
        if some_have_it {
            without.push((path, missing));
        } else if is_settled {
            settled.insert(path);
        }
    }
    count(taken, &given, &mut found);
    unknown_names(taken, &given, &mut found);
    found
}

/// Whether nobody can tell from a message whether it has what is read.
pub(in crate::message_ends) fn is_open_at(body: &Body, taken: &Taken, path: &Path) -> bool {
    match body {
        Body::Given(given) => at(&without_answer(given, taken), taken, path) == There::Unknown,
        _ => true,
    }
}

/// Whether a message may be for this receiver, when one of them doesn't show its name. Not when
/// the receiver fails on every message without something that this one doesn't give, and not when
/// this one has nothing of all that the receiver reads of every message.
pub(in crate::message_ends) fn may_be_for(taken: &Taken, given: &Given) -> bool {
    if !given.either.is_empty() {
        return given.either.iter().any(|one| match one {
            Body::Given(given) => may_be_for(taken, given),
            _ => true,
        });
    }
    let is_sure = |read: &&Read| {
        read.need == Need::Needed
            && read.when == When::Always
            && read.under.is_empty()
            && !read.path.fields.is_empty()
    };
    let mut needed = taken.reads.iter().filter(is_sure);
    if needed.any(|read| at(given, taken, &read.path) == There::Missing) {
        return false;
    }
    // Of all that is read of every message and that it gives, more has to fit than not.
    let mut fields: BTreeSet<&Path> = BTreeSet::new();
    for read in &taken.reads {
        let is_used = matches!(read.need, Need::Needed | Need::Used) && read.when == When::Always;
        if read.path.fields.is_empty() {
            // `show(d)`. With `d.total` it is needed only for its field.
            if read.need == Need::Used && read.what.is_none() {
                return true;
            }
        } else if is_used && read.under.is_empty() {
            fields.insert(&read.path);
        }
    }
    let there = fields.iter().map(|path| at(given, taken, path));
    let there: Vec<There> = there.collect();
    if there.contains(&There::Unknown) {
        return true;
    }
    let missing = there.iter().filter(|there| **there == There::Missing);
    let missing = missing.count();
    let is_read = |value: usize, field: &String| {
        let mut reads = taken.reads.iter().filter(|read| read.path.value == value);
        reads.any(|read| read.path.fields.first() == Some(field))
    };
    let mut others = 0;
    for (value, shape) in given.values.iter().enumerate() {
        if let Shape::Fields(fields) = shape {
            let of_it = fields.all.keys();
            others += of_it.filter(|field| !is_read(value, field)).count();
        }
    }
    // With no other field it may be one that this message leaves out.
    missing == 0 || others == 0 || missing + others <= there.len() - missing
}

/// The function that waits for an answer is no value for a receiver that answers by returning.
fn without_answer(given: &Given, taken: &Taken) -> Given {
    let mut given = given.clone();
    if taken.answers_itself && given.values.last() == Some(&Shape::One(What::Function)) {
        given.values.pop();
    }
    given
}

fn at(given: &Given, taken: &Taken, path: &Path) -> There {
    let named = taken.names.get(path.value).and_then(|n| given.named.get(n));
    let Some(mut shape) = given.values.get(path.value).or(named) else {
        return match given.open {
            true => There::Unknown,
            false => There::Missing,
        };
    };
    for field in &path.fields {
        shape = match shape {
            Shape::Fields(_) if field == EACH => return There::NotIn(What::Fields),
            Shape::Fields(Fields { all, open, may, .. }) => match all.get(field) {
                Some(shape) => shape,
                None if *open || may.contains(field) => return There::Unknown,
                None => return There::Missing,
            },
            Shape::Rows(row) if field == EACH => row,
            Shape::One(What::List) if field == EACH => return There::Unknown,
            Shape::Rows(_) => return There::NotIn(What::List),
            Shape::One(what) => return There::NotIn(*what),
            Shape::Is(_) => return There::NotIn(What::Truth),
            Shape::Nothing | Shape::Got(_) | Shape::Unknown => return There::Unknown,
        };
    }
    match shape {
        Shape::Nothing => There::Nothing,
        shape => shape.what().map_or(There::Something, There::Is),
    }
}

/// Whether what the sender gives leads away from this read.
fn is_never_read(given: &Given, taken: &Taken, read: &Read) -> bool {
    read.under.iter().any(|(path, is_true)| {
        let Some(shape) = value_at(given, path) else {
            return *is_true && at(given, taken, path) == There::Missing;
        };
        // `done(error)` beside `done(null, order)`: alone it says that it failed.
        let is_alone =
            path.fields.is_empty() && !given.open && given.values.len() == path.value + 1;
        if is_alone && !is_true && !matches!(shape, Shape::Is(_) | Shape::Nothing) {
            return true;
        }
        match shape {
            Shape::Is(is) => is != is_true,
            Shape::Nothing => *is_true,
            Shape::Fields(_) | Shape::Rows(_) | Shape::One(What::List | What::Function) => !is_true,
            Shape::One(_) | Shape::Got(_) | Shape::Unknown => false,
        }
    })
}

pub(in crate::message_ends) fn value_at<'g>(given: &'g Given, path: &Path) -> Option<&'g Shape> {
    let mut shape = given.values.get(path.value)?;
    for field in &path.fields {
        shape = shape.inside(field)?;
    }
    Some(shape)
}

struct Of<'a> {
    taken: &'a Taken,
    given: &'a [Option<Given>],
    there: Vec<There>,
    all_known: bool,
}

impl Of<'_> {
    fn those(&self, is_it: impl Fn(There) -> bool) -> Vec<usize> {
        let all = self.there.iter().enumerate();
        all.filter(|(_, there)| is_it(**there))
            .map(|(at, _)| at)
            .collect()
    }

    /// Whether something was said of the path, so that nothing more is of its fields.
    fn look(&self, path: &Path, reads: &[&Read], found: &mut Found) -> bool {
        let is_asked = reads.iter().any(|read| read.need <= Need::Asked);
        // The place that needs it most.
        let most = reads.iter().max_by_key(|read| (read.need, read.when));
        let Some(most) = most else {
            return false;
        };
        if most.need == Need::Set {
            return true;
        }
        // A row is there when its list is. Only what it is can be wrong.
        if path.is_a_row() {
            let wrong = self.other_kind(path, reads);
            return wrong.is_some_and(|(wrong, senders)| {
                found.parts.push(Part {
                    wrong,
                    path: path.clone(),
                    name: self.taken.names.get(path.value).cloned(),
                    read: most.place.clone(),
                    instead: None,
                    senders,
                });
                true
            });
        }
        let missing = self.those(|there| there == There::Missing);
        // A sender that leaves it out and gives something like it that nobody reads.
        let misnamed = missing.iter().copied();
        let misnamed: Vec<(usize, String)> = misnamed
            .filter_map(|sender| Some((sender, self.instead(path, sender)?)))
            .collect();
        let mut say = |wrong: Wrong, senders: Vec<usize>| {
            let mut instead = misnamed.iter().filter(|(at, _)| senders.contains(at));
            found.parts.push(Part {
                wrong,
                path: path.clone(),
                name: self.taken.names.get(path.value).cloned(),
                read: most.place.clone(),
                instead: instead.next().map(|(_, name)| name.clone()),
                senders,
            });
            true
        };
        let unknown = self.those(|there| there == There::Unknown);
        let never = self.those(|there| there == There::NeverRead);
        if never.len() == self.there.len() && !never.is_empty() {
            return false;
        }
        let has = self.there.len() - missing.len() - unknown.len() - never.len();
        if missing.is_empty() {
            if has == 0 && !is_asked && !path.fields.is_empty() {
                let place = most.place.clone();
                found
                    .unclear
                    .push((Unclear::MayBeGiven, path.clone(), place));
                return true;
            }
            return self
                .other_kind(path, reads)
                .is_some_and(|(wrong, senders)| say(wrong, senders));
        }
        // Of the senders that are known none gives it.
        let none = has == 0 && unknown.is_empty();
        let nobody = none && self.all_known;
        if nobody && path.fields.is_empty() && self.is_one_left_out_before(path.value) {
            return say(Wrong::NotGiven, missing);
        }
        // It does nothing with a message that has no such field, none has it, and each gives
        // something that nobody reads: it comes under another name.
        let gives_another = |sender: &usize| !self.not_read_beside(path, *sender).is_empty();
        if nobody && self.taken.gives_up.contains(path) && missing.iter().all(gives_another) {
            return say(Wrong::NotGiven, missing);
        }
        if is_asked {
            if !misnamed.is_empty() {
                let senders = misnamed.iter().map(|(at, _)| *at).collect();
                return say(
                    if nobody {
                        Wrong::NotGiven
                    } else {
                        Wrong::LeftOut
                    },
                    senders,
                );
            }
            let why = match self.all_known {
                true => Unclear::OnlyAsked,
                false => Unclear::MayBeGiven,
            };
            if none && !path.fields.is_empty() {
                found.unclear.push((why, path.clone(), most.place.clone()));
            }
            return true;
        }
        if nobody && path.fields.is_empty() && most.need == Need::Used {
            let place = most.place.clone();
            found.unclear.push((Unclear::NoValue, path.clone(), place));
            return true;
        }
        if nobody {
            // One that never leads here may give it.
            let elsewhere = never.iter().any(|at| {
                let given = self.given[*at].as_ref();
                given.is_some_and(|given| value_at(given, path).is_some())
            });
            let wrong = if elsewhere {
                Wrong::LeftOut
            } else {
                Wrong::NotGiven
            };
            return say(wrong, missing);
        }
        // One that isn't known may give it, but these get here too.
        let gets_here = none && !path.fields.is_empty() && most.when != When::ByMessage;
        if gets_here
            || !misnamed.is_empty()
            || (most.need == Need::Needed && most.when == When::Always)
        {
            return say(Wrong::LeftOut, missing);
        }
        let why = match has {
            0 => Unclear::MayBeGiven,
            _ => Unclear::SomeLeaveOut,
        };
        // Another kind of this message has it, unless none does.
        if most.when != When::ByMessage || has == 0 {
            found.unclear.push((why, path.clone(), most.place.clone()));
        }
        true
    }

    /// `emit("resize", cols, rows)` for `(id, cols, rows) => ...`: the names say that it isn't the
    /// last value that is missing. Then all behind it come at the wrong place.
    fn is_one_left_out_before(&self, last: usize) -> bool {
        let names = &self.taken.names;
        let is_it = |given: &Option<Given>| {
            given.as_ref().is_some_and(|given| {
                let is_short = given.said.len() == last && names.len() == last + 1;
                let is_said = given.said.iter().all(|name| !name.is_empty());
                let same = given.said.iter().zip(names).take_while(|(a, b)| a == b);
                let left_out = same.count();
                let is_before = left_out < last;
                is_short && is_said && is_before && given.said[left_out..] == names[left_out + 1..]
            })
        };
        // `if (typeof id === "number")`: it sorts them out itself.
        let mut reads = self.taken.reads.iter();
        let sorts_out = reads.any(|read| {
            read.need <= Need::Asked && read.path.fields.is_empty() && read.path.value < last
        });
        !sorts_out && !self.given.is_empty() && self.given.iter().all(is_it)
    }

    /// A value of another kind than the receiver takes.
    fn other_kind(&self, path: &Path, reads: &[&Read]) -> Option<(Wrong, Vec<usize>)> {
        let needs = reads
            .iter()
            .filter(|read| read.when == When::Always && read.need > Need::Asked);
        let mut needs: BTreeSet<What> = needs.filter_map(|read| read.what).collect();
        if needs.contains(&What::Text) || needs.contains(&What::List) {
            needs.remove(&What::TextOrList);
        }
        let mut needs = needs.into_iter();
        let (Some(need), None) = (needs.next(), needs.next()) else {
            return None;
        };
        let is_either = |what| need == What::TextOrList && matches!(what, What::Text | What::List);
        let is_other =
            |there: There| matches!(there, There::Is(what) if what != need && !is_either(what));
        let others = self.those(is_other);
        let There::Is(given) = *self.there.get(*others.first()?)? else {
            return None;
        };
        if need == What::Fields && self.may_be_plain(path) {
            return None;
        }
        // A list and a function have fields of their own.
        let has_it = match given {
            What::List => self.may_be_of_a_list(path),
            given => given == What::Function,
        };
        (!(need == What::Fields && has_it)).then_some((Wrong::OtherKind(given, need), others))
    }

    /// Whether every list may have one of the fields that are read: `rows.length`, `rows[0]`.
    fn may_be_of_a_list(&self, path: &Path) -> bool {
        let depth = path.fields.len();
        let of_it = |read: &&Read| {
            read.path.value == path.value && read.path.fields.starts_with(&path.fields)
        };
        let mut fields = self.taken.reads.iter().filter(of_it);
        let mut fields = fields
            .by_ref()
            .filter_map(|read| read.path.fields.get(depth));
        let mut is_any = false;
        let has_one = fields.any(|field| {
            is_any = true;
            field == EACH
                || OF_LISTS.contains(&field.as_str())
                || field.starts_with(|c: char| c.is_ascii_digit())
        });
        has_one || !is_any
    }

    /// `show(e.message || e)`: a text has no such field, that breaks nothing in JavaScript, and
    /// then the text itself is used. Every field has to be asked for.
    fn may_be_plain(&self, path: &Path) -> bool {
        let all = &self.taken.reads;
        let is_python = |read: &Read| read.place.file.ends_with(".py");
        let of_it = |read: &&Read| read.path == *path;
        let is_used_whole = all
            .iter()
            .filter(of_it)
            .any(|read| read.need == Need::Used && read.what.is_none());
        let depth = path.fields.len();
        let fields = all.iter().filter(|read| {
            read.path.value == path.value
                && read.path.fields.len() > depth
                && read.path.fields.starts_with(&path.fields)
        });
        let fields: BTreeSet<&String> = fields.map(|read| &read.path.fields[depth]).collect();
        let is_asked = |field: &&String| {
            let of = path.with(field);
            all.iter()
                .any(|read| read.path == of && read.need <= Need::Asked)
        };
        is_used_whole
            && !fields.is_empty()
            && fields.iter().all(is_asked)
            && !all.iter().filter(of_it).any(is_python)
    }

    /// A field beside it that `sender` gives and that is not read here, when it looks like this
    /// one.
    fn instead(&self, path: &Path, sender: usize) -> Option<String> {
        let field = path.fields.last()?;
        let mut others = self.not_read_beside(path, sender).into_iter();
        others.find(|name| is_alike(name, field)).cloned()
    }

    /// The fields beside it that `sender` gives and that are not read here.
    fn not_read_beside(&self, path: &Path, sender: usize) -> Vec<&String> {
        self.beside(path, sender).unwrap_or_default()
    }

    fn beside(&self, path: &Path, sender: usize) -> Option<Vec<&String>> {
        let (_, outer) = path.fields.split_last()?;
        let outer = Path {
            value: path.value,
            fields: outer.to_vec(),
        };
        let is_read = |name: &str| {
            let of = outer.with(name);
            self.taken.reads.iter().any(|read| read.path == of)
        };
        let given = self.given[sender].as_ref()?;
        let named = self.taken.names.get(path.value);
        let named = named.and_then(|n| given.named.get(n));
        let mut shape = given.values.get(path.value).or(named)?;
        for field in &outer.fields {
            shape = shape.inside(field)?;
        }
        let Shape::Fields(fields) = shape else {
            return None;
        };
        let names = fields.all.keys();
        Some(names.filter(|name| !is_read(name)).collect())
    }
}

/// `orderId` and `order_id`, `user` and `username`.
fn is_alike(one: &str, other: &str) -> bool {
    let plain = |name: &str| -> String {
        let letters = name.chars().filter(|c| c.is_alphanumeric());
        letters.flat_map(char::to_lowercase).collect()
    };
    let (one, other) = (plain(one), plain(other));
    let shorter = one.len().min(other.len());
    one == other
        || (shorter >= 4 && (one.contains(&other) || other.contains(&one)))
        || (shorter >= 5 && near::distance(&one, &other).is_some_and(|d| d <= 2))
}

/// Values that are given by a name the receiver doesn't have. When it misses another one, that
/// is the name that is meant.
fn unknown_names(taken: &Taken, given: &[Option<Given>], found: &mut Found) {
    if taken.any_name {
        return;
    }
    for (sender, given) in given.iter().enumerate() {
        let names = given.iter().flat_map(|given| given.named.keys());
        let unknown: Vec<&String> = names.filter(|n| !taken.names.contains(n)).collect();
        for name in unknown {
            let mut missing = found.parts.iter_mut().filter(|part| {
                matches!(part.wrong, Wrong::NotGiven | Wrong::LeftOut)
                    && part.path.fields.is_empty()
                    && part.senders.contains(&sender)
            });
            if let Some(part) = missing.next() {
                part.instead.get_or_insert_with(|| name.clone());
                continue;
            }
            found.parts.push(Part {
                wrong: Wrong::NotTaken,
                path: Path::of(taken.names.len()),
                name: Some(name.clone()),
                read: place_of(taken),
                instead: None,
                senders: vec![sender],
            });
        }
    }
}

fn place_of(taken: &Taken) -> Place {
    let place = taken.reads.first().map(|read| read.place.clone());
    place.unwrap_or(Place {
        file: String::new(),
        line: 0,
        end_line: 0,
    })
}

/// Values that the receiver has no place for.
fn count(taken: &Taken, given: &[Option<Given>], found: &mut Found) {
    let place = place_of(taken);
    let over = |is_it: &dyn Fn(&Given) -> bool| -> Vec<usize> {
        let all = given.iter().enumerate();
        all.filter(|(_, given)| given.as_ref().is_some_and(is_it))
            .map(|(at, _)| at)
            .collect()
    };
    let mut say = |wrong: Wrong, value: usize, senders: Vec<usize>| {
        if !senders.is_empty() {
            found.parts.push(Part {
                wrong,
                path: Path::of(value),
                name: None,
                read: place.clone(),
                instead: None,
                senders,
            });
        }
    };
    if let Some(most) = taken.most {
        say(
            Wrong::TooMany,
            most,
            over(&|given| given.values.len() > most),
        );
    }
    if !taken.answers_itself {
        let takes = taken.names.len();
        let waits = |given: &Given| {
            given.values.len() > takes && given.values.last() == Some(&Shape::One(What::Function))
        };
        let goes_on = taken.goes_on.iter().any(|path| path.value >= takes);
        if !goes_on {
            say(Wrong::NotAnswered, takes, over(&waits));
        }
    }
}
