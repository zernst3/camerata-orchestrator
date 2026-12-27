//! The keys the code sets itself in the arguments of a tool call.

use std::borrow::Borrow;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use super::order::{Before, Reached};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::FileId;

/// Where code writes to what a name of a file holds.
pub(super) type Writes<Name, Write> = RefCell<HashMap<(FileId, Name), Rc<Vec<Write>>>>;

/// Who gives a field that the code reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum By {
    Model,
    /// The model, unless the code has set it itself, which it does only on some ways.
    Either,
}

/// The keys, each with whether the code sets it on every way that leads here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Added<K: Ord>(BTreeMap<K, bool>);

impl<K: Ord> Default for Added<K> {
    fn default() -> Self {
        Added(BTreeMap::new())
    }
}

impl<K: Ord + Clone> Added<K> {
    /// The code sets `key`. `always`: on every way.
    pub(super) fn set(&mut self, key: K, always: bool) {
        *self.0.entry(key).or_default() |= always;
    }

    pub(super) fn set_all(&mut self, keys: impl IntoIterator<Item = K>) {
        for key in keys {
            self.set(key, true);
        }
    }

    /// What two ways to the same place set: a key of either counts.
    pub(super) fn join(&mut self, other: Added<K>) {
        for (key, always) in other.0 {
            self.set(key, always);
        }
    }

    /// A write that stands before a place, as [`Before`] says.
    pub(super) fn write(&mut self, when: Before, keys: &Added<K>) {
        if when != Before::Never {
            for (key, always) in &keys.0 {
                self.set(key.clone(), *always && when == Before::Always);
            }
        }
    }

    /// What a name holds that is given several values, in their order. A key is there on every way
    /// when all of them have it.
    pub(super) fn of_values(values: &[(Before, Added<K>)]) -> Self {
        // One that is given on every way takes the place of those before it.
        let last = values.iter().rposition(|(when, _)| *when == Before::Always);
        let values = &values[last.unwrap_or(0)..];
        let given = || values.iter().filter(|(when, _)| *when != Before::Never);
        let mut all = Added::default();
        for (_, keys) in given() {
            for key in keys.0.keys() {
                let always = given().all(|(_, keys)| keys.0.get(key) == Some(&true));
                all.set(key.clone(), always);
            }
        }
        all
    }

    /// A key that each write sets only on some ways is there on every way when they do it between
    /// them: `if` and `else` that both set it, or of which one leaves. `values`: where the name
    /// gets a new value before the place, with the keys that has.
    pub(super) fn settle(
        &mut self,
        reached: &Reached<'_, '_>,
        values: &[(NodeId, Added<K>)],
        writes: &[(NodeId, &Added<K>)],
    ) {
        let open = self.0.iter_mut().filter(|(_, always)| !**always);
        for (key, always) in open {
            let sets = |keys: &Added<K>| keys.0.get(key) == Some(&true);
            let (with, without): (Vec<_>, Vec<_>) = values.iter().partition(|(_, k)| sets(k));
            let writes = writes.iter().filter(|(_, keys)| sets(keys));
            let with = with.iter().map(|(node, _)| *node);
            let nodes: Vec<NodeId> = with.chain(writes.map(|(node, _)| *node)).collect();
            // A value without the key takes away what stood before it.
            let undone: Vec<NodeId> = without.iter().map(|(node, _)| *node).collect();
            *always = !nodes.is_empty() && reached.after_one_of(&nodes, &undone);
        }
    }

    /// The same for a function that writes to what it is given: `is_always` says it of the places
    /// that set a key.
    pub(super) fn settle_by(
        &mut self,
        writes: &[(NodeId, &Added<K>)],
        is_always: impl Fn(&[NodeId]) -> bool,
    ) {
        for (key, always) in self.0.iter_mut().filter(|(_, always)| !**always) {
            let sets = writes.iter();
            let sets = sets.filter(|(_, keys)| keys.0.get(key) == Some(&true));
            let nodes: Vec<NodeId> = sets.map(|(node, _)| *node).collect();
            *always = is_always(&nodes);
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Who gives `key`. `None`: the code does.
    pub(super) fn by<Q: Ord + ?Sized>(&self, key: &Q) -> Option<By>
    where
        K: Borrow<Q>,
    {
        match self.0.get(key) {
            None => Some(By::Model),
            Some(false) => Some(By::Either),
            Some(true) => None,
        }
    }

    /// Whether the code sets `key` at all.
    pub(super) fn has<Q: Ord + ?Sized>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        self.0.contains_key(key)
    }
}
