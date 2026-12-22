//! What a repository writes about its request clients apart from the calls on them: the base
//! address of an instance, its defaults and what its interceptors and hooks change.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use super::fields;
use super::hooks::{self, Changes};
use super::library::{Joins, Library};
use super::request::{callee, client_behind, settled, slot_text, split};
use super::slot::{slot, Slot};
use crate::client_server::fields::Fields;
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::syntax::{At, FileId, Program, Value};
use crate::client_server::text::{Piece, Reader, Text};

/// A client: the library itself, or the instance one call made.
type ClientKey = (Library, Option<At>);

/// The settings of every client of the repository.
#[derive(Debug, Default)]
pub(crate) struct ClientSettings {
    /// `api.defaults.baseURL = x`.
    defaults: HashMap<ClientKey, Vec<At>>,
    /// What the other defaults written to a client change.
    defaulted: HashMap<ClientKey, Changes>,
    /// What the interceptors of a client change.
    intercepted: HashMap<ClientKey, Changes>,
    /// What [`Self::of_client`] found, once for each client: many calls share one.
    known: Mutex<HashMap<ClientKey, (Changes, Fields)>>,
}

impl ClientSettings {
    /// Read what one file writes about clients.
    pub(crate) fn read(program: &Program<'_>, file: FileId) -> Self {
        let mut found = ClientSettings::default();
        let Some(module) = program.module(file) else {
            return found;
        };
        let tree = &module.tree;
        for node in tree.subtree(tree.root()) {
            if !tree.is(node, "assignment_expression") {
                continue;
            }
            let (Some(left), Some(right)) = (tree.child(node, "left"), tree.child(node, "right"))
            else {
                continue;
            };
            let Some((client, key, last)) = default_written(program, At { file, node: left })
            else {
                continue;
            };
            if key == "baseURL" && last {
                let value = At { file, node: right };
                found.defaults.entry(client).or_default().push(value);
            } else {
                let changes = found.defaulted.entry(client).or_default();
                *changes = changes.and(Changes::of_key(key));
            }
        }
        for call in &module.calls {
            let call = At { file, node: *call };
            let Some((client, of_answer)) = intercepts(program, call) else {
                continue;
            };
            let Some(handler) = module.arguments(call.node).first().copied() else {
                continue;
            };
            let handler = program.value(At {
                file,
                node: handler,
            });
            let more = if of_answer {
                hooks::in_answer(program, &handler)
            } else {
                hooks::in_request(program, &handler, true)
            };
            let changes = found.intercepted.entry(client).or_default();
            *changes = changes.and(more);
        }
        found
    }

    pub(crate) fn merge(&mut self, other: ClientSettings) {
        for (key, values) in other.defaults {
            self.defaults.entry(key).or_default().extend(values);
        }
        for (mine, others) in [
            (&mut self.defaulted, other.defaulted),
            (&mut self.intercepted, other.intercepted),
        ] {
            for (key, more) in others {
                let changes = mine.entry(key).or_default();
                *changes = changes.and(more);
            }
        }
    }

    /// What a client changes about each of its requests and the names it adds to every query.
    pub(crate) fn of_client(
        &self,
        program: &Program<'_>,
        library: Library,
        made: Option<At>,
    ) -> (Changes, Fields) {
        // A lock that a panic left behind still holds whole answers.
        let known = || self.known.lock().unwrap_or_else(PoisonError::into_inner);
        let found = known().get(&(library, made)).cloned();
        found.unwrap_or_else(|| {
            let found = (
                self.changes_of(program, library, made),
                instance_query(program, library, made),
            );
            known().insert((library, made), found.clone());
            found
        })
    }

    /// An instance does not take over the
    /// interceptors of its library, but it starts with the library's defaults of that moment, and
    /// the moment is not shown.
    fn changes_of(&self, program: &Program<'_>, library: Library, made: Option<At>) -> Changes {
        let written = |from: &HashMap<ClientKey, Changes>, made| {
            from.get(&(library, made)).copied().unwrap_or_default()
        };
        let mut changes = written(&self.intercepted, made)
            .and(written(&self.defaulted, made))
            .and(written(&self.defaulted, None));
        for options in options_of(program, made) {
            changes = changes.and(hooks::in_options(program, library, options));
            let fills = |key: &&'static str| {
                !matches!(slot(program, options, key), Slot::Absent | Slot::Param(..))
            };
            changes.body |= library.body_keys().iter().any(fills);
        }
        changes
    }

    /// The base address a client adds.
    pub(crate) fn base_of<'s>(
        &self,
        program: &Program<'s>,
        library: Library,
        made: Option<At>,
        reader: &Reader<'_, 's>,
    ) -> Option<(Vec<Text<'s>>, Joins)> {
        if let Some(values) = self.defaults.get(&(library, made)) {
            let base = match values.as_slice() {
                [only] => reader.read(*only),
                _ => vec![vec![Piece::Open]],
            };
            return Some((base, Joins::With));
        }
        let made = made?;
        instance_base(program, library, made, reader).or_else(|| {
            // An instance starts with the library's defaults of that moment, and the moment is
            // not shown.
            self.defaults
                .contains_key(&(library, None))
                .then(|| (vec![vec![Piece::Open]], Joins::With))
        })
    }
}

/// The client whose `defaults` an assignment writes to, the first key below them and whether that
/// is the key written: `api.defaults.params.page = 1` writes below `params`.
fn default_written<'s>(program: &Program<'s>, target: At) -> Option<(ClientKey, &'s str, bool)> {
    let (mut object, mut key) = split(program, target)?;
    let mut last = true;
    for _ in 0..MAX_FOLLOW {
        let (owner, outer) = split(program, object)?;
        if outer == "defaults" {
            return client_behind(program, &program.value(owner)).map(|c| (c, key, last));
        }
        (object, key, last) = (owner, outer, false);
    }
    None
}

/// The client `api.interceptors.request.use(...)` belongs to, and whether it is about the answer.
fn intercepts(program: &Program<'_>, call: At) -> Option<(ClientKey, bool)> {
    let (list, _) = split(program, callee(program, call)?).filter(|(_, m)| *m == "use")?;
    let (interceptors, kind) = split(program, list)?;
    if !matches!(kind, "request" | "response") {
        return None;
    }
    let (owner, _) = split(program, interceptors).filter(|(_, m)| *m == "interceptors")?;
    client_behind(program, &program.value(owner)).map(|c| (c, kind == "response"))
}

/// The options an instance is made with, its own first and then those of the client it extends.
fn options_of(program: &Program<'_>, made: Option<At>) -> Vec<At> {
    let mut out = Vec::new();
    let Some(mut made) = made else {
        return out;
    };
    for _ in 0..MAX_FOLLOW {
        let Some(module) = program.module(made.file) else {
            break;
        };
        out.extend(module.arguments(made.node).first().map(|node| At {
            file: made.file,
            node: *node,
        }));
        let inner = callee(program, made)
            .and_then(|c| split(program, c))
            .map(|(object, _)| program.value(object));
        match inner {
            Some(Value::Code(inner))
                if inner != made && program.kind(inner) == "call_expression" =>
            {
                made = inner;
            }
            _ => break,
        }
    }
    out
}

/// The first of `keys` an instance is made with. What a caller gives to the function that makes
/// the instance is not followed.
pub(crate) fn instance_option<'s>(
    program: &Program<'s>,
    made: Option<At>,
    keys: &[&'static str],
) -> Slot<'s> {
    options_of(program, made)
        .into_iter()
        .flat_map(|options| keys.iter().map(move |key| (options, *key)))
        .map(|(options, key)| settled(program, slot(program, options, key)))
        .find(|found| !matches!(found, Slot::Absent))
        .map_or(Slot::Absent, |found| match found {
            Slot::Param(..) => Slot::Unknown,
            found => found,
        })
}

/// The names an instance puts into every query.
fn instance_query(program: &Program<'_>, library: Library, made: Option<At>) -> Fields {
    let mut query = Fields::none();
    for options in options_of(program, made) {
        for key in library.query_keys() {
            query.extend(&fields::sent(
                program,
                &settled(program, slot(program, options, key)),
            ));
        }
    }
    query
}

/// The base address in the options of the call that made a client.
fn instance_base<'s>(
    program: &Program<'s>,
    library: Library,
    made: At,
    reader: &Reader<'_, 's>,
) -> Option<(Vec<Text<'s>>, Joins)> {
    // `base.extend({ ... })` keeps the base of the client it extends.
    options_of(program, Some(made)).into_iter().find_map(|at| {
        library.bases().iter().find_map(|(key, joins)| {
            let slot = settled(program, slot(program, at, key));
            (!matches!(slot, Slot::Absent)).then(|| (slot_text(reader, &slot), *joins))
        })
    })
}
