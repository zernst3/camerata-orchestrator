//! Lists of field names, each saying whether it is all of them.

use std::collections::BTreeSet;

use super::limits::MAX_FIELDS;

/// The names of some fields. `complete` is false when the code may hold more or other names than
/// it shows. Then an absent name proves nothing, and a name is one the code writes and no proof
/// that it arrives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fields {
    pub names: BTreeSet<String>,
    pub complete: bool,
}

impl Fields {
    /// No field, and that is all.
    pub fn none() -> Self {
        Fields {
            names: BTreeSet::new(),
            complete: true,
        }
    }

    /// The code does not show the fields.
    pub fn not_shown() -> Self {
        Fields {
            names: BTreeSet::new(),
            complete: false,
        }
    }

    /// Add one name. Past [`MAX_FIELDS`] the list says it may hold more.
    pub(crate) fn add(&mut self, name: &str) {
        if self.names.contains(name) {
            return;
        }
        if self.names.len() >= MAX_FIELDS {
            self.complete = false;
        } else {
            self.names.insert(name.to_string());
        }
    }

    /// The names of both lists; complete when both are.
    pub(crate) fn extend(&mut self, other: &Fields) {
        for name in &other.names {
            self.add(name);
        }
        self.complete &= other.complete;
    }
}

impl FromIterator<String> for Fields {
    fn from_iter<T: IntoIterator<Item = String>>(names: T) -> Self {
        let mut all = Fields::none();
        for name in names {
            all.add(&name);
        }
        all
    }
}
