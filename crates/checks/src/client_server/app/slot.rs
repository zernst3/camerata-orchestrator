//! One key of an options object, such as the `method` of `fetch(url, { method: "POST" })`.

use super::kept::is_changed;
use crate::client_server::limits::MAX_VALUE_STEPS;
use crate::client_server::syntax::{plain_key, At, Program, Value};
use crate::client_server::text::{given, Given, ParamRef};

/// Where the value of a key is.
#[derive(Debug, Clone)]
pub(crate) enum Slot<'s> {
    /// The key is not given.
    Absent,
    Code(At),
    /// It comes in through a parameter; the second part is what holds when it does not.
    Param(ParamRef<'s>, Box<Slot<'s>>),
    /// The request always has this value, whatever the code around it says.
    Fixed(&'static str),
    Unknown,
}

/// What `key` is in the options at `options`. Later members win, spreads included.
pub(crate) fn slot<'s>(program: &Program<'s>, options: At, key: &'s str) -> Slot<'s> {
    let mut steps = MAX_VALUE_STEPS;
    slot_in(program, options, key, &mut steps)
}

/// [`slot`] for settings that were handed to the library they are for. What is written on the
/// spot belongs to it from then on, and no other code has it.
pub(crate) fn setting<'s>(program: &Program<'s>, options: At, key: &'s str) -> Slot<'s> {
    let bare = program.module(options.file).map(|m| At {
        file: options.file,
        node: m.bare(options.node),
    });
    match bare.filter(|at| program.kind(*at) == "object") {
        Some(object) => in_object(program, object, key, &mut { MAX_VALUE_STEPS }),
        None => slot(program, options, key),
    }
}

fn slot_in<'s>(program: &Program<'s>, options: At, key: &'s str, steps: &mut usize) -> Slot<'s> {
    if is_changed(program, options, Some(key)) {
        return Slot::Unknown;
    }
    match program.value(options) {
        Value::Code(object) if program.kind(object) == "object" => {
            in_object(program, object, key, steps)
        }
        Value::Param(file, param) => {
            let mut param = ParamRef::new(file, &param);
            param.path.push(key);
            param.default = None;
            Slot::Param(param, Box::new(Slot::Absent))
        }
        Value::Absent => Slot::Absent,
        _ => Slot::Unknown,
    }
}

fn in_object<'s>(program: &Program<'s>, object: At, key: &'s str, steps: &mut usize) -> Slot<'s> {
    let Some(module) = program.module(object.file) else {
        return Slot::Unknown;
    };
    let tree = &module.tree;
    let here = |node| At {
        file: object.file,
        node,
    };
    // The parameters whose value wins when they are given, the first one first.
    let mut before: Vec<ParamRef<'s>> = Vec::new();
    let members: Vec<_> = tree.children(object.node).collect();
    let mut found = Slot::Absent;
    for member in members.into_iter().rev() {
        let Some(left) = steps.checked_sub(1) else {
            return Slot::Unknown;
        };
        *steps = left;
        match tree.kind(member) {
            "pair" => {
                let name = tree.child(member, "key");
                if name.is_some_and(|n| tree.is(n, "computed_property_name")) {
                    return Slot::Unknown;
                }
                if name.is_some_and(|n| plain_key(tree.text(n)) == key) {
                    found = tree
                        .child(member, "value")
                        .map_or(Slot::Unknown, |v| Slot::Code(here(v)));
                    break;
                }
            }
            "shorthand_property_identifier" if tree.text(member) == key => {
                found = Slot::Code(here(member));
                break;
            }
            "method_definition"
                if tree
                    .child(member, "name")
                    .is_some_and(|n| tree.text(n) == key) =>
            {
                found = Slot::Code(here(member));
                break;
            }
            "spread_element" => {
                let Some(from) = tree.children(member).next() else {
                    return Slot::Unknown;
                };
                match spread(program, here(from), key, steps) {
                    Slot::Absent => {}
                    Slot::Param(param, rest) if matches!(*rest, Slot::Absent) => before.push(param),
                    other => {
                        found = other;
                        break;
                    }
                }
            }
            // Another key. A member of a kind that is not known may be this one.
            "shorthand_property_identifier" | "method_definition" => {}
            _ => return Slot::Unknown,
        }
    }
    before
        .into_iter()
        .rev()
        .fold(found, |rest, param| Slot::Param(param, Box::new(rest)))
}

fn spread<'s>(program: &Program<'s>, from: At, key: &'s str, steps: &mut usize) -> Slot<'s> {
    let found = slot_in(program, from, key, steps);
    if !matches!(found, Slot::Unknown) {
        return found;
    }
    // `...(signal ? { signal } : {})`: an object written on the spot that never names the key
    // cannot set it.
    let Some(module) = program.module(from.file) else {
        return Slot::Unknown;
    };
    let node = module.bare(from.node);
    let written = matches!(
        module.tree.kind(node),
        "ternary_expression" | "binary_expression"
    );
    let shows_all = written
        && !module.tree.subtree(node).any(|n| {
            matches!(
                module.tree.kind(n),
                "spread_element" | "computed_property_name"
            ) || (matches!(
                module.tree.kind(n),
                "property_identifier" | "shorthand_property_identifier" | "string"
            ) && plain_key(module.tree.text(n)) == key)
        })
        && results_are_objects(program, from);
    if shows_all {
        Slot::Absent
    } else {
        Slot::Unknown
    }
}

/// Whether what `a ? x : y` or `a && x` gives is an object written on the spot.
fn results_are_objects(program: &Program<'_>, at: At) -> bool {
    let Some(module) = program.module(at.file) else {
        return false;
    };
    let tree = &module.tree;
    let node = module.bare(at.node);
    let sides: Vec<_> = match tree.kind(node) {
        "ternary_expression" => ["consequence", "alternative"]
            .into_iter()
            .filter_map(|f| tree.child(node, f))
            .collect(),
        _ => tree.child(node, "right").into_iter().collect(),
    };
    !sides.is_empty()
        && sides.into_iter().all(|s| {
            matches!(
                tree.kind(module.bare(s)),
                "object" | "undefined" | "null" | "false"
            )
        })
}

impl<'s> Slot<'s> {
    /// The slot, or `other` where it is not given.
    pub(crate) fn or(self, other: Slot<'s>) -> Slot<'s> {
        match self {
            Slot::Absent => other,
            Slot::Param(param, rest) => Slot::Param(param, Box::new(rest.or(other))),
            found => found,
        }
    }

    /// The slot as a caller of `function` fills it.
    pub(crate) fn filled(self, program: &Program<'s>, function: At, arguments: &[At]) -> Slot<'s> {
        match self {
            Slot::Param(param, rest) if param.function == function => {
                let rest = rest.filled(program, function, arguments);
                let default = param.default;
                let filled = match param.path.split_last() {
                    None => match given(program, &param, arguments) {
                        Given::Code(at) => Slot::Code(at),
                        Given::Param(p) => Slot::Param(p, Box::new(Slot::Absent)),
                        Given::Nothing => Slot::Absent,
                        Given::Unknown => Slot::Unknown,
                    },
                    // The last key is looked up in the options as written, so what the caller
                    // spreads into them counts.
                    Some((key, outer)) => {
                        let mut holder = param.clone();
                        holder.path = outer.to_vec();
                        match given(program, &holder, arguments) {
                            Given::Code(at) => slot(program, at, key),
                            Given::Param(mut p) => {
                                p.path.push(key);
                                Slot::Param(p, Box::new(Slot::Absent))
                            }
                            Given::Nothing => Slot::Absent,
                            Given::Unknown => Slot::Unknown,
                        }
                    }
                };
                let filled = match (filled, default) {
                    (Slot::Absent, Some(default)) => Slot::Code(default),
                    (filled, _) => filled,
                };
                match filled {
                    Slot::Absent => rest,
                    Slot::Param(p, inner) if matches!(*inner, Slot::Absent) => {
                        Slot::Param(p, Box::new(rest))
                    }
                    other => other,
                }
            }
            Slot::Param(param, rest) => {
                Slot::Param(param, Box::new(rest.filled(program, function, arguments)))
            }
            other => other,
        }
    }

    /// The parameter the slot still waits for.
    pub(crate) fn waits_for(&self) -> Option<&ParamRef<'s>> {
        match self {
            Slot::Param(param, _) => Some(param),
            _ => None,
        }
    }
}
