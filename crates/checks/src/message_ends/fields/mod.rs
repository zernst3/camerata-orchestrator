//! What a message carries: the values a sender gives it, and what a receiver takes out of them.
//!
//! Both sides are read by themselves, by [`given`] and [`taken`] for JavaScript and TypeScript and
//! by `readers::python::fields` for Python. [`compare`] holds them against each other and sees no
//! library.

pub mod compare;
mod documents;
pub(super) mod given;
pub(super) mod got;
mod kept_rows;
pub(super) mod kinds;
mod left_alone;
mod onward;
mod prepared;
pub(super) mod rows;
mod sorted_out;
pub(super) mod switched;
pub(super) mod taken;
pub(super) mod way_out;
pub(super) mod words;

use std::collections::{BTreeMap, BTreeSet};

use crate::client_server::Place;

/// What an end has to do with the values of its message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Body {
    /// The code doesn't show it.
    #[default]
    NotShown,
    Given(Given),
    Taken(Taken),
}

/// The values that a sender gives with a message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Given {
    pub values: Vec<Shape>,
    /// Those that are given by name.
    pub named: BTreeMap<String, Shape>,
    /// What the values are called where they are given, `cols` of `emit("resize", cols)`. Empty
    /// for one without a name.
    pub said: Vec<String>,
    /// Whether it may give more than these.
    pub open: bool,
    /// The same message as each caller of the function around it gives it, or as each branch of
    /// `paid ? { total } : { why }` does. Empty when there is only one.
    pub either: Vec<Body>,
}

/// What one value is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shape {
    Fields(Fields),
    One(What),
    /// A list, and what each of its rows is.
    Rows(Box<Shape>),
    /// `true` or `false`, written out.
    Is(bool),
    /// `null`, `undefined`, `None`
    Nothing,
    /// What a function gets with a message, until the senders of that one are known.
    Got(got::Got),
    Unknown,
}

/// The fields of an object.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Fields {
    pub all: BTreeMap<String, Shape>,
    /// Whether it may have more than these.
    pub open: bool,
    /// Those that something on the way may put in.
    pub may: BTreeSet<String>,
    /// It has all the fields of these too, until the senders of those are known. A field of its
    /// own takes the place of theirs.
    pub(super) from: Vec<got::Got>,
}

/// A kind of value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum What {
    Text,
    Number,
    Truth,
    List,
    Function,
    /// An object. Only said of what a receiver needs.
    Fields,
    /// `slice` and `includes` are of both. Only said of what a receiver needs.
    TextOrList,
}

/// What a receiver takes out of a message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Taken {
    pub reads: Vec<Read>,
    /// The values, and the fields in them, that go on whole: more of them may be read there.
    pub goes_on: BTreeSet<Path>,
    /// The names of the parameters, for a message whose values are given by name.
    pub names: Vec<String>,
    /// Whether it takes values by any name.
    pub any_name: bool,
    /// The most values it takes. `None` when one too many does no harm.
    pub most: Option<usize>,
    /// Whether it answers with what it returns, so that it gets no function to call.
    pub answers_itself: bool,
    /// The fields without which it ends before it does anything: `if (!order.id) return;`.
    pub gives_up: BTreeSet<Path>,
}

/// A value by its place in the message, and the fields that lead to a part of it.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Path {
    pub value: usize,
    pub fields: Vec<String>,
}

/// One value or field that a receiver reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Read {
    pub path: Path,
    pub need: Need,
    /// What it has to be there.
    pub what: Option<What>,
    pub when: When,
    /// The fields of the message that have to be there and true, or not, for the code to get to it:
    /// `if (answer.ok)`. Only what is plain.
    pub under: Vec<(Path, bool)>,
    /// Whether it is read before the code looks which message it is.
    pub is_ahead: bool,
    pub place: Place,
}

/// What happens without the field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Need {
    /// The receiver puts it in itself.
    Set,
    /// The code asks whether it is there, or has something else for it.
    Asked,
    /// It goes on as nothing.
    Used,
    /// The code fails.
    Needed,
}

/// Whether every message gets to a place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum When {
    /// Something in the message itself decides.
    ByMessage,
    /// Something else decides.
    Sometimes,
    Always,
}

impl Shape {
    fn may_have_more(&mut self) {
        if let Shape::Fields(fields) = self {
            fields.open = true;
            fields.all.values_mut().for_each(Shape::may_have_more);
        }
        if let Shape::Rows(row) = self {
            row.may_have_more();
        }
        if let Shape::Got(_) = self {
            *self = Shape::Unknown;
        }
    }

    /// Code that isn't followed had it: it may have more fields, and others in them.
    pub(in crate::message_ends) fn may_be_changed(&mut self) {
        match self {
            Shape::Fields(fields) => {
                fields.open = true;
                let all = fields.all.values_mut();
                all.for_each(|shape| *shape = Shape::Unknown);
            }
            _ => *self = Shape::Unknown,
        }
    }

    /// The same for what may never be sent as it is.
    pub(in crate::message_ends) fn or_not_sent(mut self) -> Shape {
        self.may_have_more();
        match self {
            Shape::Fields(_) => self,
            _ => Shape::Unknown,
        }
    }
}

impl Given {
    /// Something on the way adds to it.
    pub(super) fn may_have_more(&mut self) {
        self.open = true;
        let all = self.values.iter_mut().chain(self.named.values_mut());
        all.for_each(Shape::may_have_more);
        self.each_way(&mut Given::may_have_more);
    }

    /// The same for each way in which the message is given.
    pub(super) fn each_way(&mut self, change: &mut dyn FnMut(&mut Given)) {
        for one in &mut self.either {
            if let Body::Given(given) = one {
                change(given);
            }
        }
    }

    pub(super) fn has_any(&self) -> bool {
        self.open || !self.values.is_empty() || !self.named.is_empty()
    }

    /// Every field of every value, also those further in.
    pub(super) fn fields(&self) -> impl Iterator<Item = Path> {
        fn add(shape: &Shape, path: &Path, found: &mut Vec<Path>) {
            if let Shape::Fields(fields) = shape {
                for (name, inner) in &fields.all {
                    let path = path.with(name);
                    add(inner, &path, found);
                    found.push(path);
                }
            }
        }
        let mut found = Vec::new();
        for (value, shape) in self.values.iter().enumerate() {
            add(shape, &Path::of(value), &mut found);
        }
        found.into_iter()
    }
}

impl Taken {
    /// Only what is taken out of the field `field` of the first value, as if that were the message.
    pub(super) fn inside(self, field: &str) -> Taken {
        let inner = |path: &Path| match path.fields.split_first() {
            _ if path.value != 0 => None,
            Some((first, rest)) if first == field => Some(Path {
                fields: rest.to_vec(),
                ..path.clone()
            }),
            None => Some(path.clone()),
            Some(_) => None,
        };
        let reads = self.reads.into_iter().filter_map(|read| {
            let path = inner(&read.path).filter(|_| !read.path.fields.is_empty())?;
            let under = read.under.iter();
            let under = under.filter_map(|(path, is)| Some((inner(path)?, *is)));
            Some(Read {
                path,
                under: under.filter(|(path, _)| !path.fields.is_empty()).collect(),
                ..read
            })
        });
        Taken {
            names: vec![String::new()],
            reads: reads.collect(),
            goes_on: self.goes_on.iter().filter_map(inner).collect(),
            ..Taken::default()
        }
    }
}

impl Path {
    pub(super) fn of(value: usize) -> Self {
        Path {
            value,
            fields: Vec::new(),
        }
    }

    pub(super) fn with(&self, field: &str) -> Self {
        let mut path = self.clone();
        path.fields.push(field.to_string());
        path
    }
}

impl Shape {
    /// What it is, when that is known.
    pub fn what(&self) -> Option<What> {
        match self {
            Shape::Fields(_) => Some(What::Fields),
            Shape::One(what) => Some(*what),
            Shape::Rows(_) => Some(What::List),
            Shape::Is(_) => Some(What::Truth),
            Shape::Nothing | Shape::Got(_) | Shape::Unknown => None,
        }
    }

    /// Either of two values: `paid ? { id, total } : { id }`. A field that one lacks may be there.
    pub(super) fn or(self, other: Shape) -> Shape {
        match (self, other) {
            (Shape::Fields(one), Shape::Fields(other)) => Shape::Fields(one.or(other)),
            (one, other) if one == other => one,
            (Shape::Rows(one), Shape::Rows(other)) => Shape::rows(one.beside(*other)),
            (Shape::Rows(_), Shape::One(What::List)) | (Shape::One(What::List), Shape::Rows(_)) => {
                Shape::One(What::List)
            }
            (Shape::Is(_), other) | (other, Shape::Is(_))
                if matches!(other, Shape::Is(_) | Shape::One(What::Truth)) =>
            {
                Shape::One(What::Truth)
            }
            _ => Shape::Unknown,
        }
    }
}

impl Fields {
    fn or(self, mut other: Fields) -> Fields {
        let mut all = BTreeMap::new();
        for (name, shape) in self.all {
            let shape = match other.all.remove(&name) {
                Some(second) => shape.or(second),
                None => Shape::Unknown,
            };
            all.insert(name, shape);
        }
        all.extend(other.all.into_keys().map(|name| (name, Shape::Unknown)));
        Fields {
            all,
            // `{ ...note }` or `{ id }`
            open: self.open || other.open || self.from != other.from,
            may: self.may.into_iter().chain(other.may).collect(),
            from: self.from,
        }
    }

    /// `{ ...other, name }`: what comes later counts.
    pub(super) fn spread(&mut self, other: Shape) {
        match other {
            Shape::Fields(other) => {
                self.open |= other.open;
                self.add_from(other.from);
                self.all.extend(other.all);
            }
            Shape::Nothing => {}
            Shape::Got(got) => self.add_from(vec![got]),
            Shape::One(_) | Shape::Rows(_) | Shape::Is(_) | Shape::Unknown => self.open = true,
        }
    }

    /// What was taken out of a message that isn't known yet isn't one of its fields any more.
    pub(super) fn is_gone(&mut self, key: &str) {
        if !self.from.is_empty() {
            self.may.insert(key.to_string());
        }
    }

    /// `{ at: 0, ...note }`: `at` may be that of the other one.
    fn add_from(&mut self, from: Vec<got::Got>) {
        if !from.is_empty() {
            let all = self.all.values_mut();
            all.for_each(|shape| *shape = Shape::Unknown);
        }
        self.from.extend(from);
    }
}
