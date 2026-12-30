//! Which keys an expression may be, with what the callers give for the parameters in it.

use std::cell::Cell;

use super::inside::{Values, MAX_LOOKS};
use super::looked_at::Got;
use super::{arguments, name_of, shown, store, Finder, MAX_CALLERS, MAX_KEYS};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::At;
use crate::client_server::text::{ParamRef, Piece, Reader, Text};
use crate::client_server::Place;
use crate::stored_ends::form::{Act, Hides, Inside, Store, StoredUse};

/// One text a key may be.
#[derive(Clone)]
pub(super) struct Key<'s> {
    pub(super) text: Text<'s>,
    /// The calls that gave a part of it, the innermost one first.
    calls: Vec<At>,
    /// The texts of the code that it is made of.
    seen: Vec<At>,
}

/// What is done with a key, and the value beside it.
#[derive(Clone, Copy)]
pub(super) struct Done {
    pub(super) store: Store,
    pub(super) act: Act,
    /// The call or the member that does it.
    pub(super) at: NodeId,
    /// What is written.
    pub(super) value: Option<NodeId>,
}

impl<'s> Finder<'_, '_, 's> {
    pub(super) fn used(&mut self, done: Done, key: NodeId) {
        let keys = self.keys(key);
        self.used_as(done, keys, key);
    }

    pub(super) fn used_as(&mut self, done: Done, keys: Vec<Key<'s>>, node: NodeId) {
        let mut found: Vec<(String, Key<'s>)> = Vec::new();
        for key in keys {
            let text = shown(&key.text);
            let is_open = text.replace("{}", "").is_empty();
            // A key that is not shown is named once, wherever it comes from.
            let is_known = |(known, one): &(String, Key<'_>)| {
                *known == text && (is_open || one.calls == key.calls)
            };
            if !found.iter().any(is_known) {
                found.push((text, key));
            }
        }
        for (text, key) in found {
            if text.replace("{}", "").is_empty() {
                let name = name_of(done.store);
                let reason = format!("a key of {name} that the code does not show");
                self.not_counted(node, reason, Hides::Store(done.store));
                continue;
            }
            let got = self.inside(done, &text, &key.calls);
            self.push(done, text, &key, node, got);
        }
    }

    /// A key that stands in the code as it is, such as the member of an object.
    pub(super) fn plain(&mut self, done: Done, key: String, node: NodeId) {
        let one = Key {
            text: vec![Piece::Text(key.clone())],
            calls: Vec::new(),
            seen: Vec::new(),
        };
        self.used_as(done, vec![one], node);
    }

    fn inside(&self, done: Done, text: &str, calls: &[At]) -> Got {
        let values = Values {
            program: self.program,
            callers: self.callers,
            key: text,
            calls,
            looks: Cell::new(MAX_LOOKS),
        };
        let nothing = Got {
            inside: Inside::unknown(),
            moves: false,
            at: self.here(done.at),
        };
        match (done.act, done.value) {
            (Act::Write, Some(value)) => Got {
                inside: values.written(self.here(value), calls),
                moves: false,
                at: values.given_as(self.here(value), calls),
            },
            (Act::Read, None) => values.read(self.here(done.at), calls),
            _ => nothing,
        }
    }

    fn push(&mut self, done: Done, text: String, key: &Key<'s>, node: NodeId, got: Got) {
        let program = self.program;
        let mut named: Vec<Place> = vec![Place::of(program, self.here(node))];
        for at in key.calls.iter().chain(&key.seen) {
            named.push(Place::of(program, *at));
        }
        named.sort();
        named.dedup();
        let last = key.calls.last().copied().unwrap_or(self.here(node));
        let within = program.module(last.file).and_then(|module| {
            let function = module.function_of(last.node)?;
            Some((
                program.path(last.file).to_string(),
                module.tree.line(function),
            ))
        });
        self.ends.uses.push(StoredUse {
            store: done.store,
            act: done.act,
            key: text,
            // Where the name is given. A helper that all keys go through says nothing about one.
            place: Place::of(program, last),
            named,
            within,
            held: self.held(done.act, got.at),
            inside: got.inside,
            moves: got.moves,
        });
    }

    /// The keys an expression may be.
    pub(super) fn keys(&self, node: NodeId) -> Vec<Key<'s>> {
        let reader = Reader::new(self.program);
        let texts = reader.read(self.here(node));
        let seen = reader.into_seen();
        let keys = texts.into_iter().map(|text| Key {
            text,
            calls: Vec::new(),
            seen: seen.clone(),
        });
        self.followed(keys.collect())
    }

    fn followed(&self, mut keys: Vec<Key<'s>>) -> Vec<Key<'s>> {
        for _ in 0..MAX_CALLERS {
            let mut is_done = true;
            let mut next = Vec::new();
            for key in keys {
                let function = key.text.iter().find_map(|piece| match piece {
                    Piece::Param(param) => Some(param.function),
                    _ => None,
                });
                let calls = function.map_or(&[][..], |f| self.callers(f));
                let Some(function) = function.filter(|_| !calls.is_empty()) else {
                    next.push(key);
                    continue;
                };
                is_done = false;
                for call in calls {
                    next.extend(self.filled(&key, function, *call));
                }
            }
            keys = next;
            if is_done || keys.len() > MAX_KEYS {
                break;
            }
        }
        // `undefined` is no key.
        keys.retain(|key| key.text.as_slice() != [Piece::Nothing]);
        keys
    }

    /// `key` with what `call` gives for the parameters of `function`.
    fn filled(&self, key: &Key<'s>, function: At, call: At) -> Vec<Key<'s>> {
        let given = arguments(self.program, call);
        let reader = Reader::new(self.program);
        let texts = reader.filled(std::slice::from_ref(&key.text), function, &given);
        let more = reader.into_seen();
        let one = |text| {
            let mut key = Key {
                text,
                ..key.clone()
            };
            key.calls.push(call);
            key.seen.extend(&more);
            key
        };
        texts.into_iter().map(one).collect()
    }

    /// `store.getItem(key)` in a function that gets the store: each caller gives a store and its
    /// key together.
    pub(super) fn on_a_param(&mut self, param: &ParamRef<'s>, done: Done, key: NodeId) {
        let program = self.program;
        for call in self.callers(param.function).to_vec() {
            let given = arguments(program, call);
            let store = given.get(param.index).and_then(|at| store(program, *at));
            let Some(store) = store else {
                continue;
            };
            let own = Reader::new(program);
            let texts = own.read(self.here(key));
            let seen = own.into_seen();
            let each = texts.into_iter().flat_map(|text| {
                let one = Key {
                    text,
                    calls: Vec::new(),
                    seen: seen.clone(),
                };
                self.filled(&one, param.function, call)
            });
            let keys = self.followed(each.collect());
            self.used_as(Done { store, ..done }, keys, key);
        }
    }

    pub(super) fn callers(&self, function: At) -> &[At] {
        self.callers.of(self.program, function)
    }
}
