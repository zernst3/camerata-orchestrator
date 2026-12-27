//! What a reader says about cookies and browser storage. It names no library and no language.

use crate::client_server::Place;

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
}

/// A place that may use keys the count does not know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotCounted {
    pub place: Place,
    pub reason: String,
}

/// The cookies and the browser storage of one repository.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StoredEnds {
    pub uses: Vec<StoredUse>,
    pub not_counted: Vec<NotCounted>,
}

impl StoredEnds {
    /// Add what another reader found in the same repository.
    pub(crate) fn add(&mut self, other: StoredEnds) {
        self.uses.extend(other.uses);
        self.not_counted.extend(other.not_counted);
    }
}
