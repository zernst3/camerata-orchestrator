//! What a reader says about cookies and browser storage. It names no library and no language.

use std::collections::{BTreeMap, BTreeSet};

use crate::client_server::Place;
use crate::model_calls::skipped;

/// Where a value is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Store {
    Cookie,
    /// `localStorage`.
    Local,
    /// `sessionStorage`.
    Session,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Act {
    Write,
    Read,
    Remove,
}

/// One place where the code uses a key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredUse {
    pub store: Store,
    pub act: Act,
    /// With `{}` for a part that is known only while the app runs: `cart:{}`.
    pub key: String,
    pub place: Place,
    /// Where the key is written down, and where it is handed on until it gets to `place`.
    pub(crate) named: Vec<Place>,
    /// The function that uses the key, or the one that hands it over: its file and first line.
    pub(crate) within: Option<(String, u32)>,
    /// The names of the code that hold the value.
    pub(crate) held: BTreeSet<String>,
    pub(crate) inside: Inside,
    /// The value goes on into another key of the store: an old key that is moved.
    pub(crate) moves: bool,
}

impl StoredUse {
    /// Whether both keys are made at one place of the code: by one function, or of one text.
    pub(crate) fn is_named_as(&self, other: &StoredUse) -> bool {
        self.named.iter().any(|place| other.named.contains(place))
    }
}

/// What stands inside a value, as one place writes or reads it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Inside {
    /// The fields that are written, or those that are read, each by the way to it: `items[].id`.
    pub(crate) fields: BTreeMap<String, Field>,
    /// The texts that are written, or those that the value is compared with.
    pub(crate) texts: BTreeSet<String>,
    /// The ways behind which there may be more. The empty one leads to the value itself.
    pub(crate) open: BTreeSet<String>,
}

/// One field of a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Field {
    pub(crate) place: Place,
    /// The code that reads it does without it: `settings.size ?? 12`.
    pub(crate) copes: bool,
    /// The code holds it against a value of its own: `saved.owner !== me`.
    pub(crate) is_matched: bool,
    /// The code that reads the value puts this field into it.
    pub(crate) is_set: bool,
    /// Fields that are read in its stead: `line.quantity ?? line.qty`.
    pub(crate) beside: BTreeSet<String>,
}

/// An item of a list, on the way to a field.
pub(crate) const ITEM: &str = "[]";

/// The way to `key` of what `way` leads to.
pub(crate) fn way_to(way: &str, key: &str) -> String {
    match (way, key) {
        ("", _) | (_, ITEM) => format!("{way}{key}"),
        _ => format!("{way}.{key}"),
    }
}

/// The way to what has the field at `way`, and the name of the field there.
pub(crate) fn last_of(way: &str) -> (&str, &str) {
    match (way.strip_suffix(ITEM), way.rsplit_once('.')) {
        (Some(list), _) => (list, ITEM),
        (None, Some((before, name))) => (before, name),
        (None, None) => ("", way),
    }
}

impl Inside {
    /// Nothing is known of the value.
    pub(crate) fn unknown() -> Self {
        Inside {
            open: BTreeSet::from([String::new()]),
            ..Inside::default()
        }
    }

    /// Whether everything of what `way` leads to is known.
    pub(crate) fn shows(&self, way: &str) -> bool {
        let mut way = way;
        loop {
            if self.open.contains(way) {
                return false;
            }
            if way.is_empty() {
                return true;
            }
            way = last_of(way).0;
        }
    }

    /// The names of the fields of what `way` leads to.
    pub(crate) fn names_of<'a>(&'a self, way: &'a str) -> impl Iterator<Item = &'a str> {
        let ways = self.fields.keys().map(|field| last_of(field));
        ways.filter(move |(before, name)| *before == way && *name != ITEM)
            .map(|(_, name)| name)
    }

    /// One value or the other.
    pub(crate) fn or(mut self, other: Inside) -> Inside {
        self.fields.extend(other.fields);
        self.texts.extend(other.texts);
        self.open.extend(other.open);
        self
    }

    /// The same as what `way` leads to.
    pub(crate) fn below(self, way: &str) -> Inside {
        let put = |inner: String| match inner.as_str() {
            "" => way.to_string(),
            inner if inner.starts_with(ITEM) || way.is_empty() => format!("{way}{inner}"),
            inner => format!("{way}.{inner}"),
        };
        Inside {
            fields: self.fields.into_iter().map(|(w, f)| (put(w), f)).collect(),
            texts: BTreeSet::new(),
            open: self.open.into_iter().map(put).collect(),
        }
    }
}

/// What a place that is not counted may hide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hides {
    /// Nothing of the keys that are compared: a cache on the server.
    Nothing,
    /// A use of a key in this store.
    Store(Store),
    /// A file whose text is known, and not all of what it does.
    File,
    /// A file that nobody saw.
    Everything,
}

impl Hides {
    /// What a file hides that nobody saw. A folder for tools, such as `.agents`, holds no code of
    /// the product, and test code is not read anyway.
    pub fn of_missing(path: &str) -> Self {
        let mut folders = path.split('/');
        let is_for_tools = folders.any(|name| name.starts_with('.') && name.len() > 1);
        match is_for_tools || skipped(path) {
            true => Hides::Nothing,
            false => Hides::Everything,
        }
    }
}

/// A place that may use keys the count does not know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotCounted {
    pub place: Place,
    pub reason: String,
    pub hides: Hides,
}

/// The cookies and the browser storage of one repository.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StoredEnds {
    pub uses: Vec<StoredUse>,
    pub not_counted: Vec<NotCounted>,
    /// Where the text of a key with one end stands besides the places that are read, by the key.
    pub(crate) mentions: BTreeMap<String, Place>,
}

impl StoredEnds {
    /// Add what another reader found in the same repository.
    pub(crate) fn add(&mut self, other: StoredEnds) {
        self.uses.extend(other.uses);
        self.not_counted.extend(other.not_counted);
    }
}
