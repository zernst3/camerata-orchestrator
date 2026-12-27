//! What is known of the names that get to each place of the code, the same for both languages.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::names::Names;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::At;

/// The names of a place, and the piece of code they are the rest for.
#[derive(Debug, Clone)]
pub(super) struct Within {
    pub(super) names: Names,
    /// Where the innermost code starts and ends that runs once other names were asked for.
    pub(super) rest: Option<(usize, usize)>,
}

impl Within {
    /// Any name gets there.
    pub(super) fn all() -> Self {
        Within {
            names: Names::all(),
            rest: None,
        }
    }

    /// Only these names get to the code between two places.
    pub(super) fn only(names: Names, span: (usize, usize)) -> Self {
        Within {
            rest: names.is_rest().then_some(span),
            names,
        }
    }

    /// The same inside of `around`.
    pub(super) fn inside(&self, around: &Within) -> Self {
        Within {
            names: self.names.and(&around.names),
            rest: self.rest.or(around.rest),
        }
    }
}

/// What is known of each place, worked out once.
type Known<T> = RefCell<HashMap<At, Rc<T>>>;

/// What gets to a place, kept so that a file with many tools is not gone through for each of them.
#[derive(Default)]
pub(super) struct Kept {
    /// What lies around a place inside its function.
    pub(super) around: Known<Within>,
    /// What the statements of a block let through to each one after them.
    pub(super) before: Known<HashMap<NodeId, Rc<Within>>>,
    /// Each case of a `switch` or a `match`, each branch after the first of an `if`.
    pub(super) cases: Known<Vec<(NodeId, Names)>>,
    pub(super) names: Known<Names>,
    /// The names a function is called for.
    pub(super) called: Known<Names>,
    /// The names that get past a statement.
    pub(super) past: Known<Names>,
}

impl Kept {
    pub(super) fn clear(&self) {
        self.around.borrow_mut().clear();
        self.before.borrow_mut().clear();
        self.cases.borrow_mut().clear();
        self.names.borrow_mut().clear();
        self.called.borrow_mut().clear();
        self.past.borrow_mut().clear();
    }
}

/// What is kept for `at`, worked out when it is not there yet.
pub(super) fn kept<T>(known: &Known<T>, at: At, make: impl FnOnce() -> T) -> Rc<T> {
    if let Some(known) = known.borrow().get(&at) {
        return Rc::clone(known);
    }
    let made = Rc::new(make());
    known.borrow_mut().insert(at, Rc::clone(&made));
    made
}
