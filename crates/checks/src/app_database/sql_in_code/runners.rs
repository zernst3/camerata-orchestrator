//! Which calls run SQL, and which value of theirs is the text.
//!
//! Some are known by name: `pool.query(...)`. A function of the app that hands its own parameter to
//! one of those runs SQL too, whatever it is called: `const rows = (text) => pool.query(text)`.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::clients::Clients;
use super::origin::Goes;
use super::{is_called_like_a_client, last_name, ONLY_SQL, RUNS, TAGS};
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program, Value};

/// A function that runs a function that runs SQL, and so on, so many times.
const MOST_ROUNDS: usize = 4;

/// How many changes of one text in a row are followed.
const MOST_CHANGES: usize = 4;

/// Where a function of the app takes the SQL.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Takes<'s> {
    index: usize,
    /// The key, when the parameter is an object.
    key: Option<&'s str>,
    goes: Goes,
    /// The call in it that gets the text.
    call: At,
}

/// A call that runs the SQL it is given.
pub(super) struct Run {
    pub(super) given: At,
    pub(super) is_tag: bool,
    pub(super) goes: Goes,
    /// Whether nothing but SQL is given there, so that a text that can't be told is one too.
    pub(super) is_sql: bool,
    /// The function of the app that is called.
    pub(super) through: Option<At>,
}

#[derive(Default)]
pub(super) struct Runners<'s> {
    clients: Clients,
    by_function: BTreeMap<At, Takes<'s>>,
    names: HashSet<&'s str>,
}

impl<'s> Runners<'s> {
    pub(super) fn of(program: &Program<'s>, clients: Clients) -> Self {
        let mut found = Runners {
            clients,
            ..Runners::default()
        };
        for _ in 0..MOST_ROUNDS {
            let before = found.by_function.len();
            let mut more = Vec::new();
            for (file, module) in program.files() {
                for call in &module.calls {
                    let call = At { file, node: *call };
                    more.extend(found.handed_on(program, module, call));
                }
            }
            for (function, takes) in more {
                found.names.extend(names_of(program, function));
                found.by_function.entry(function).or_insert(takes);
            }
            if found.by_function.len() == before {
                break;
            }
        }
        found
    }

    /// The function around the call, when the text of the call is a parameter of it.
    fn handed_on(
        &self,
        program: &Program<'s>,
        module: &Module<'s>,
        call: At,
    ) -> Option<(At, Takes<'s>)> {
        let run = self.run(program, module, call).filter(|run| !run.is_tag)?;
        let (function, index, key) = parameter(program, run.given)?;
        if self.by_function.contains_key(&function) {
            return None;
        }
        // `get(key)` of a store of its own takes no SQL. A name for SQL alone or a known package
        // shows that this one does.
        let is_shown = match run.goes {
            Goes::ToTheDatabase | Goes::Elsewhere => true,
            Goes::ToTheOnlyOne | Goes::NotShown => {
                run.is_sql && (run.through.is_some() || is_called_like_a_client(module, call.node))
            }
        };
        if !is_shown {
            return None;
        }
        let goes = run.goes;
        Some((
            function,
            Takes {
                index,
                key,
                goes,
                call,
            },
        ))
    }

    /// What the call runs. `None` when it runs no SQL.
    pub(super) fn run(&self, program: &Program<'s>, module: &Module<'s>, call: At) -> Option<Run> {
        let tree = &module.tree;
        let here = |node| At { node, ..call };
        let callee = tree.child(call.node, "function")?;
        let name = last_name(module, callee)?;
        let given = tree.child(call.node, "arguments")?;
        if tree.is(given, "template_string") {
            return TAGS.contains(&name).then(|| Run {
                given: here(given),
                is_tag: true,
                goes: self.clients.goes(program, here(callee)),
                is_sql: false,
                through: None,
            });
        }
        let is_known = RUNS.contains(&name);
        if self.names.contains(name) {
            let function = program.callee(call);
            let takes = function.and_then(|function| self.by_function.get(&function));
            if let Some(takes) = takes {
                let given = *module.arguments(call.node).get(takes.index)?;
                let given = match takes.key {
                    Some(key) => value_of(module, given, key)?,
                    None => given,
                };
                return Some(Run {
                    given: here(given),
                    is_tag: false,
                    goes: takes.goes,
                    is_sql: true,
                    through: function,
                });
            }
            // The object that has the function is handed in, and nothing shows which it is.
            if function.is_none() && !is_known {
                let first = *module.arguments(call.node).first()?;
                return Some(Run {
                    given: here(first),
                    is_tag: false,
                    goes: Goes::NotShown,
                    is_sql: false,
                    through: None,
                });
            }
        }
        if !is_known {
            return None;
        }
        let first = *module.arguments(call.node).first()?;
        let goes = self.clients.goes(program, here(callee));
        Some(Run {
            given: here(with_text(module, first)),
            is_tag: false,
            goes,
            is_sql: ONLY_SQL.contains(&name),
            through: None,
        })
    }

    /// The function of the app that the call hands its own parameter for, when callers of it are
    /// read by themselves.
    pub(super) fn is_inside(&self, program: &Program<'s>, given: At) -> Option<At> {
        let (function, ..) = parameter(program, given)?;
        self.by_function.contains_key(&function).then_some(function)
    }

    /// Each such function with the call in it that gets the text.
    pub(super) fn all(&self) -> impl Iterator<Item = (At, At)> + '_ {
        let all = self.by_function.iter();
        all.map(|(function, takes)| (*function, takes.call))
    }
}

/// The parameter that the text is: its function, its place and its key.
fn parameter<'s>(program: &Program<'s>, given: At) -> Option<(At, usize, Option<&'s str>)> {
    let module = program.module(given.file)?;
    let tree = &module.tree;
    let mut node = module.bare(given.node);
    if tree.is(node, "template_string") {
        // `` `${text} limit 1` ``
        let first = tree.children(node).next()?;
        let before = tree.between(tree.span(node).0 + 1, tree.span(first).0);
        if !tree.is(first, "template_substitution") || !before.trim().is_empty() {
            return None;
        }
        node = module.bare(tree.children(first).next()?);
    }
    // `text.replaceAll(...)`, also by a name: `const query = text.trim()`
    for _ in 0..MOST_CHANGES {
        let Value::Code(value) = program.value(At { node, ..given }) else {
            break;
        };
        node = (value.file == given.file)
            .then(|| changed(module, value.node))
            .flatten()?;
    }
    let Value::Param(file, param) = program.value(At { node, ..given }) else {
        return None;
    };
    let key = match param.path.as_slice() {
        [] => None,
        [only] => Some(*only),
        _ => return None,
    };
    let node = param.function;
    Some((At { file, node }, param.index, key))
}

/// The text that a call gives back in another spelling.
fn changed(module: &Module<'_>, call: NodeId) -> Option<NodeId> {
    const METHODS: &[&str] = &["replace", "replaceAll", "toString", "trim"];
    let tree = &module.tree;
    let callee = tree.child(module.bare(call), "function")?;
    let method = tree.child(callee, "property").map(|p| tree.text(p))?;
    let is_text = METHODS.contains(&method);
    let object = tree.child(callee, "object").filter(|_| is_text)?;
    Some(module.bare(object))
}

/// The names that a function goes by, in its own file and in others.
fn names_of<'s>(program: &Program<'s>, function: At) -> BTreeSet<&'s str> {
    let mut found = BTreeSet::new();
    let names = program.names_of(function).iter();
    found.extend(names.map(|(_, (_, name))| *name));
    let Some(module) = program.module(function.file) else {
        return found;
    };
    let tree = &module.tree;
    let up = tree.parent(function.node);
    let own = tree.child(function.node, "name").or_else(|| {
        let field = match tree.kind(up) {
            "variable_declarator" | "public_field_definition" | "field_definition" => "name",
            "pair" => "key",
            "assignment_expression" => "left",
            _ => return None,
        };
        tree.child(up, field)
    });
    let own = own.map(|name| plain_key(tree.text(name)));
    found.extend(own.and_then(|name| name.rsplit('.').next()));
    found
}

/// `query({ text: "...", values })`
fn with_text(module: &Module<'_>, given: NodeId) -> NodeId {
    let keys = ["text", "sql", "query"];
    let mut found = keys.iter().filter_map(|key| value_of(module, given, key));
    found.next().unwrap_or(given)
}

fn value_of(module: &Module<'_>, given: NodeId, key: &str) -> Option<NodeId> {
    let tree = &module.tree;
    let given = module.bare(given);
    if !tree.is(given, "object") {
        return None;
    }
    tree.children(given)
        .find_map(|member| match tree.kind(member) {
            "pair" => {
                let own = tree.child(member, "key").map(|k| plain_key(tree.text(k)));
                tree.child(member, "value").filter(|_| own == Some(key))
            }
            "shorthand_property_identifier" => (tree.text(member) == key).then_some(member),
            _ => None,
        })
}
