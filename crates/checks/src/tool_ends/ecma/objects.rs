//! What an object literal and a constant text hold.

use super::makers;
use std::collections::HashSet;

use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program, Value};
use crate::client_server::text::{plain, Reader};

/// Spreads followed into one another.
const MAX_COPIES: usize = 8;
/// A key no code writes. A known object that is shown as a whole has no such key.
const NO_KEY: &str = "\u{0}";

/// The keys under which an object that describes a tool holds the code that runs it.
pub(super) const CODE_KEYS: &[&str] = &[
    "handler",
    "execute",
    "run",
    "function",
    "func",
    "fn",
    "call",
    "callback",
    "invoke",
    "implementation",
    "handle",
];

/// The members of an object literal, each key once, and whether those are all.
pub(super) struct Members<'s> {
    pub(super) list: Vec<(&'s str, At)>,
    pub(super) whole: bool,
}

impl Members<'_> {
    pub(super) fn get(&self, key: &str) -> Option<At> {
        self.list.iter().find(|(k, _)| *k == key).map(|(_, at)| *at)
    }
}

/// The object literal an expression stands for.
pub(super) fn object(program: &Program<'_>, at: At) -> Option<At> {
    match program.value(at) {
        Value::Code(object) if program.kind(object) == "object" => Some(object),
        _ => None,
    }
}

/// The members of the object literal at `object`, spreads followed. A later one wins.
pub(super) fn members<'s>(program: &Program<'s>, object: At) -> Members<'s> {
    let mut found = Members {
        list: Vec::new(),
        // Code elsewhere may write to the object, or a spread may hide keys.
        whole: matches!(
            program.member_of(Value::Code(object), NO_KEY),
            Value::Absent
        ),
    };
    let mut seen = HashSet::new();
    add(program, object, MAX_COPIES, &mut found, &mut seen);
    found
}

fn add<'s>(
    program: &Program<'s>,
    object: At,
    left: usize,
    found: &mut Members<'s>,
    seen: &mut HashSet<&'s str>,
) {
    let (Some(module), Some(left)) = (program.module(object.file), left.checked_sub(1)) else {
        found.whole = false;
        return;
    };
    let tree = &module.tree;
    let here = |node| At {
        file: object.file,
        node,
    };
    let children: Vec<_> = tree.children(object.node).collect();
    // The members of one object stay in the order they are written; the last of a key wins.
    let mut own = Vec::new();
    for member in children.into_iter().rev() {
        let (key, value) = match tree.kind(member) {
            "pair" => match (tree.child(member, "key"), tree.child(member, "value")) {
                (Some(key), Some(value)) if !tree.is(key, "computed_property_name") => {
                    (plain_key(tree.text(key)), here(value))
                }
                _ => {
                    found.whole = false;
                    continue;
                }
            },
            "shorthand_property_identifier" => (tree.text(member), here(member)),
            "method_definition" => match tree.child(member, "name") {
                Some(name) => (plain_key(tree.text(name)), here(member)),
                None => continue,
            },
            "spread_element" => {
                let from = tree.children(member).next().map(here);
                let inner = from.and_then(|from| {
                    self::object(program, from).or_else(|| makers::given_back(program, from))
                });
                match inner {
                    Some(inner) => add(program, inner, left, found, seen),
                    None => found.whole = false,
                }
                continue;
            }
            _ => {
                found.whole = false;
                continue;
            }
        };
        if seen.insert(key) {
            own.push((key, value));
        }
    }
    own.reverse();
    found.list.extend(own);
}

/// What `is ? { a } : {}` and `is && { a }` may hold, when all of it is shown.
pub(super) fn either<'s>(program: &Program<'s>, at: At) -> Option<Vec<(&'s str, At)>> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let node = module.bare(at.node);
    let sides = match tree.kind(node) {
        "ternary_expression" => ["consequence", "alternative"].map(|side| tree.child(node, side)),
        "binary_expression" if tree.text(tree.child(node, "operator")?) == "&&" => {
            [tree.child(node, "right"), None]
        }
        _ => return None,
    };
    let sides = sides.into_iter().flatten().map(|node| {
        let side = members(program, object(program, At { node, ..at })?);
        side.whole.then_some(side.list)
    });
    Some(sides.collect::<Option<Vec<_>>>()?.concat())
}

/// Whether an expression holds none of the arguments' keys and nothing in their place: `{}`,
/// `undefined`, a text.
pub(super) fn says_nothing(program: &Program<'_>, at: At) -> bool {
    match program.value(at) {
        Value::Code(code) => matches!(
            program.kind(code),
            "string" | "object" | "null" | "undefined" | "array" | "number" | "false" | "true"
        ),
        Value::Global(path) => path == ["undefined"],
        Value::Absent => true,
        _ => false,
    }
}

/// The keys that the spreads of the object at `at` set on some ways.
pub(super) fn at_times<'s>(program: &Program<'s>, at: At) -> Vec<(&'s str, At)> {
    let Some(module) = program.module(at.file) else {
        return Vec::new();
    };
    let tree = &module.tree;
    let spreads = tree
        .children(at.node)
        .filter(|n| tree.is(*n, "spread_element"));
    let from = spreads.filter_map(|n| tree.children(n).next());
    from.filter_map(|node| either(program, At { node, ..at }))
        .flatten()
        .collect()
}

/// The pattern `{ a, b, ...rest }` that gives the name at `name` what is left over.
pub(super) fn pattern_of_rest(module: &Module<'_>, name: NodeId) -> Option<NodeId> {
    let tree = &module.tree;
    let key = module.key_of(tree.text(name), name)?;
    module.places_of(key).iter().find_map(|place| {
        let rest = tree.parent(*place);
        let pattern = tree.parent(rest);
        (tree.is(rest, "rest_pattern") && tree.is(pattern, "object_pattern")).then_some(pattern)
    })
}

/// The text an expression always is.
pub(super) fn constant(program: &Program<'_>, at: At) -> Option<String> {
    match Reader::new(program).read(at).as_slice() {
        [only] => plain(only),
        _ => None,
    }
}

/// The function an expression stands for.
pub(super) fn function(program: &Program<'_>, at: At) -> Option<At> {
    match program.value(at) {
        Value::Code(code) if is_function(program.kind(code)) => Some(code),
        _ => None,
    }
}

/// Whether an expression may stand for a function the code does not show. A text, a number or a
/// list never does.
pub(super) fn may_be_function(program: &Program<'_>, at: At) -> bool {
    match program.value(at) {
        Value::Code(code) => matches!(
            program.kind(code),
            "call_expression"
                | "new_expression"
                | "member_expression"
                | "subscript_expression"
                | "ternary_expression"
                | "binary_expression"
        ),
        Value::Global(path) => path != ["undefined"],
        Value::Absent => false,
        _ => true,
    }
}

/// The code an object holds beside a tool's description: the key, and the expression.
pub(super) fn code_of<'s>(program: &Program<'s>, members: &Members<'s>) -> Option<(&'s str, At)> {
    members
        .list
        .iter()
        .find(|(key, at)| {
            CODE_KEYS.contains(key)
                && (function(program, *at).is_some() || may_be_function(program, *at))
        })
        .copied()
}
