//! What stands inside a stored value: what the readers of both sides share.

use std::cell::Cell;
use std::collections::BTreeSet;

use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::{At, Program};
use crate::client_server::text::{plain, Reader};
use crate::client_server::Place;
use crate::ends_shared::CallsByFunction;
use crate::stored_ends::form::Field;

/// Expressions followed into one another for one value.
pub(super) const MAX_DEPTH: usize = 16;
/// Expressions looked at for one value.
pub(super) const MAX_LOOKS: usize = 400;
/// Callers that are looked up for one value.
pub(super) const MAX_CALLERS: usize = 12;

pub(super) struct Values<'a, 'p, 's> {
    pub(super) program: &'p Program<'s>,
    pub(super) callers: &'a CallsByFunction,
    /// The key the value is kept under.
    pub(super) key: &'a str,
    /// The calls that gave the key.
    pub(super) calls: &'a [At],
    /// Expressions that may still be looked at.
    pub(super) looks: Cell<usize>,
}

impl<'s> Values<'_, '_, 's> {
    /// What is left of `left` for one more expression, or `None` when it has been enough.
    pub(super) fn step(&self, left: usize) -> Option<usize> {
        let looks = self.looks.get().checked_sub(1)?;
        self.looks.set(looks);
        left.checked_sub(1)
    }

    pub(super) fn module(&self, at: At) -> Option<&Module<'s>> {
        self.program.module(at.file)
    }

    pub(super) fn arguments(&self, call: At) -> Vec<At> {
        super::arguments(self.program, call)
    }

    /// The text of what a call calls: `JSON.parse`.
    pub(super) fn called(&self, call: At) -> &'s str {
        self.module(call)
            .and_then(|m| Some(m.tree.text(m.tree.child(call.node, "function")?)))
            .unwrap_or_default()
    }

    /// The call that `at` is the first argument of.
    pub(super) fn given_to(&self, at: At) -> Option<At> {
        let tree = &self.module(at)?.tree;
        let around = tree.parent(at.node);
        let is_first =
            tree.is(around, "arguments") && tree.children(around).next() == Some(at.node);
        is_first.then(|| At {
            node: tree.parent(around),
            ..at
        })
    }

    pub(super) fn callers(&self, function: At) -> &[At] {
        self.callers.of(self.program, function)
    }

    /// Whether an expression gives back what stands under this key.
    pub(super) fn is_loaded(&self, at: At, left: usize) -> bool {
        self.is_loaded_by(at, false, left)
    }

    /// `is_handed` says that the key was given to the function that `at` stands in.
    fn is_loaded_by(&self, at: At, is_handed: bool, left: usize) -> bool {
        let Some((left, module)) = self.step(left).zip(self.module(at)) else {
            return false;
        };
        let tree = &module.tree;
        let calls = tree
            .subtree(at.node)
            .filter(|n| tree.is(*n, "call_expression"));
        for node in calls {
            let call = At { node, ..at };
            let has_key = self.arguments(call).iter().any(|given| {
                let texts = Reader::new(self.program).read(*given);
                texts
                    .iter()
                    .any(|text| plain(text).as_deref() == Some(self.key))
            });
            let called = self.called(call);
            if called.ends_with(".getItem") || called.ends_with(".get") {
                if has_key || is_handed {
                    return true;
                }
                continue;
            }
            let returns = self.program.callee(call).map(|f| self.program.returns(f));
            let is_loaded = returns.is_some_and(|returns| {
                returns.iter().any(|at| {
                    let value = match self.program.value(*at) {
                        crate::client_server::syntax::Value::Code(code) => code,
                        _ => *at,
                    };
                    self.is_loaded_by(value, has_key, left)
                })
            });
            if is_loaded {
                return true;
            }
        }
        false
    }
}

pub(super) fn field(place: Place) -> Field {
    Field {
        place,
        copes: false,
        is_set: false,
        is_matched: false,
        beside: BTreeSet::new(),
    }
}
