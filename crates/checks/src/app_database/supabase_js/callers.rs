//! The calls of a function: where a query goes that a function gives back.

use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId, Program};

/// The calls of one function.
#[derive(Debug, Default)]
pub(super) struct Callers {
    pub(super) known: Vec<At>,
    /// Calls by its name on something the code does not show.
    pub(super) not_followed: Vec<At>,
}

impl Callers {
    pub(super) fn of(program: &Program<'_>, function: At) -> Self {
        Self::by(program, function, true)
    }

    /// Only the calls by its own name, `clean(rows)`, and not the ones on an object. A method with a
    /// common name is called in too many places to look at each.
    pub(super) fn by_name(program: &Program<'_>, function: At) -> Self {
        Self::by(program, function, false)
    }

    fn by(program: &Program<'_>, function: At, with_members: bool) -> Self {
        let mut found = Callers::default();
        let Some(module) = program.module(function.file) else {
            return found;
        };
        let name = name_of(module, function.node);
        let mut take = |file: FileId, module: &Module<'_>, place: NodeId| {
            let Some(call) = call_of(module, place) else {
                return;
            };
            let call = At { file, node: call };
            let all = match program.callee(call) {
                Some(called) if called == function => &mut found.known,
                Some(_) => return,
                None => &mut found.not_followed,
            };
            if !all.contains(&call) {
                all.push(call);
            }
        };
        if let Some((key, at)) = name.and_then(|n| Some((module.key_of(n, function.node)?, n))) {
            for place in module.places_of(key) {
                debug_assert_eq!(module.tree.text(*place), at);
                take(function.file, module, *place);
            }
        }
        for (file, key) in program.names_of(function) {
            let module = program.module(*file);
            for place in module.into_iter().flat_map(|m| m.places_of(*key)) {
                module.into_iter().for_each(|m| take(*file, m, *place));
            }
        }
        // `orders.open()`, `this.open()`
        let member = name.filter(|_| with_members);
        for file in member.into_iter().flat_map(|n| program.files_with(n)) {
            let Some(module) = program.module(*file) else {
                continue;
            };
            for place in module.members_called(member.unwrap_or_default()) {
                take(*file, module, *place);
            }
        }
        found
    }
}

/// The call that runs what stands at `place`.
fn call_of(module: &Module<'_>, place: NodeId) -> Option<NodeId> {
    let tree = &module.tree;
    let call = tree.parent(place);
    (tree.is(call, "call_expression") && tree.field(place) == "function").then_some(call)
}

/// The name a function is declared, kept or given out under.
fn name_of<'s>(module: &Module<'s>, function: NodeId) -> Option<&'s str> {
    let tree = &module.tree;
    if let Some(name) = tree.child(function, "name") {
        return Some(tree.text(name));
    }
    let up = tree.parent(function);
    let name = match tree.kind(up) {
        "variable_declarator" | "public_field_definition" | "field_definition" => {
            tree.child(up, "name")
        }
        "pair" => tree.child(up, "key"),
        _ => None,
    };
    name.map(|name| plain_key(tree.text(name)))
}
