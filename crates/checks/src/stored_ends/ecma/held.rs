//! The names of the code that hold a stored value: the state of a page that is filled from one key
//! and put under another one says that both keys mean the same thing.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use super::Finder;
use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, FileId};
use crate::stored_ends::form::Act;

/// Names followed into one another.
const MAX_HOPS: usize = 4;
/// Steps up from a value to the name that gets it.
const MAX_UP: usize = 24;
/// Calls that hand back what they get, in another form.
const SAME_VALUE: &[&str] = &[
    "Array.from",
    "Boolean",
    "JSON.parse",
    "JSON.stringify",
    "Math.max",
    "Math.min",
    "Math.round",
    "Number",
    "Number.parseFloat",
    "Number.parseInt",
    "React.useRef",
    "React.useState",
    "String",
    "parseFloat",
    "parseInt",
    "reactive",
    "ref",
    "shallowRef",
    "signal",
    "useRef",
    "useSignal",
    "useState",
    "writable",
    "$state",
];

/// What a file says about its names, read once.
#[derive(Default)]
pub(super) struct Names(RefCell<HashMap<FileId, Rc<Handed>>>);

/// Each name whose value goes on into other names of the file.
struct Handed {
    to: HashMap<String, Vec<String>>,
    setters: Setters,
}

/// The state that each setter sets: `setWidth` of `const [width, setWidth] = useState()`.
type Setters = HashMap<Id, String>;

impl Names {
    fn of(&self, file: FileId, module: &Module<'_>) -> Rc<Handed> {
        if let Some(known) = self.0.borrow().get(&file) {
            return Rc::clone(known);
        }
        let setters = setters(module);
        let to = handed_on(module, &setters);
        let read = Rc::new(Handed { to, setters });
        self.0.borrow_mut().insert(file, Rc::clone(&read));
        read
    }
}

impl Finder<'_, '_, '_> {
    /// The names that hold what is read, or written, at `at`.
    pub(super) fn held(&self, act: Act, at: At) -> BTreeSet<String> {
        let Some(module) = self.program.module(at.file) else {
            return BTreeSet::new();
        };
        let mut found = BTreeSet::new();
        if act == Act::Remove {
            return found;
        }
        let handed = self.names.of(at.file, module);
        let first = match act {
            Act::Read => goes_to(module, &handed.setters, at.node),
            _ => name_of_value(module, at.node),
        };
        let mut next: Vec<String> = first.into_iter().collect();
        for _ in 0..MAX_HOPS {
            let mut more = Vec::new();
            for name in next {
                more.extend(handed.to.get(&name).into_iter().flatten().cloned());
                found.insert(name);
            }
            more.retain(|name| !found.contains(name));
            next = more;
        }
        let path = self.program.path(at.file);
        found.into_iter().map(|n| format!("{path} {n}")).collect()
    }
}

fn handed_on(module: &Module<'_>, setters: &Setters) -> HashMap<String, Vec<String>> {
    let tree = &module.tree;
    let mut found: HashMap<String, Vec<String>> = HashMap::new();
    for node in tree.subtree(tree.root()) {
        if !matches!(tree.kind(node), "identifier" | "member_expression") {
            continue;
        }
        let Some(to) = goes_to(module, setters, node) else {
            continue;
        };
        if let Some(from) = name_of(module, node).filter(|from| *from != to) {
            found.entry(from).or_default().push(to);
        }
    }
    found
}

/// The name that gets the whole value at `node`, whatever form it takes on the way.
fn goes_to(module: &Module<'_>, setters: &Setters, node: NodeId) -> Option<String> {
    let tree = &module.tree;
    let mut node = node;
    for _ in 0..MAX_UP {
        let up = tree.parent(node);
        let is = |field: &str| tree.child(up, field) == Some(node);
        match tree.kind(up) {
            "parenthesized_expression"
            | "as_expression"
            | "satisfies_expression"
            | "non_null_expression"
            | "await_expression"
            | "return_statement" => {}
            "statement_block" if tree.is(node, "return_statement") => {}
            kind if is_function(kind) => {
                if !tree.is(tree.parent(up), "arguments") {
                    return None;
                }
            }
            "binary_expression" => {
                let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
                let is_value = matches!(operator, "??" | "||") || (operator == "&&" && is("right"));
                if !is_value {
                    return None;
                }
            }
            "ternary_expression" if !is("condition") => {}
            "arguments" => {
                let call = tree.parent(up);
                let callee = tree.child(call, "function")?;
                let called = tree.text(callee);
                let is_same = SAME_VALUE.contains(&called) || tree.is(node, "arrow_function");
                if !is_same {
                    return set_by(module, setters, callee);
                }
                node = call;
                continue;
            }
            "variable_declarator" => {
                let name = tree.child(up, "name")?;
                let name = match tree.kind(name) {
                    "array_pattern" => tree.children(name).next()?,
                    _ => name,
                };
                return name_of(module, name);
            }
            "assignment_expression" if is("right") => {
                return name_of(module, tree.child(up, "left")?);
            }
            _ => return None,
        }
        node = up;
    }
    None
}

fn set_by(module: &Module<'_>, setters: &Setters, callee: NodeId) -> Option<String> {
    let callee = module.bare(callee);
    if !module.tree.is(callee, "identifier") {
        return None;
    }
    setters.get(&id_of(module, callee)?).cloned()
}

fn setters(module: &Module<'_>) -> Setters {
    let tree = &module.tree;
    let patterns = tree
        .subtree(tree.root())
        .filter(|node| tree.is(*node, "array_pattern"));
    let mut found = Setters::new();
    for pattern in patterns {
        let mut names = tree.children(pattern);
        let (Some(state), Some(setter)) = (names.next(), names.next()) else {
            continue;
        };
        if let (Some(setter), Some(state)) = (id_of(module, setter), name_of(module, state)) {
            found.entry(setter).or_insert(state);
        }
    }
    found
}

/// The scope a name is declared in, with the name.
type Id = (NodeId, String);

fn id_of(module: &Module<'_>, name: NodeId) -> Option<Id> {
    let (scope, name) = module.key_of(module.tree.text(name), name)?;
    Some((scope, name.to_string()))
}

/// The name whose whole value is written: `String(width)`, `width.toString()`.
fn name_of_value(module: &Module<'_>, value: NodeId) -> Option<String> {
    let tree = &module.tree;
    let mut node = module.bare(value);
    for _ in 0..MAX_UP {
        if !tree.is(node, "call_expression") {
            return name_of(module, node);
        }
        let callee = module.bare(tree.child(node, "function")?);
        let method = tree.child(callee, "property").map(|p| tree.text(p));
        node = match method {
            Some("toString" | "toFixed" | "toISOString") => {
                module.bare(tree.child(callee, "object")?)
            }
            _ if SAME_VALUE.contains(&tree.text(callee)) => {
                let given = tree.child(node, "arguments")?;
                module.bare(tree.children(given).next()?)
            }
            _ => return None,
        };
    }
    None
}

/// A name of the file, a member of its class, or what a box holds: `width.current`.
fn name_of(module: &Module<'_>, node: NodeId) -> Option<String> {
    let tree = &module.tree;
    match tree.kind(node) {
        "identifier" => {
            let name = module.key_of(tree.text(node), node)?;
            Some(format!("{name:?}"))
        }
        "member_expression" => {
            let object = tree.child(node, "object")?;
            let property = tree.text(tree.child(node, "property")?);
            match (tree.kind(object), property) {
                ("this", _) => Some(format!("this.{property}")),
                (_, "value" | "current") => name_of(module, object),
                _ => None,
            }
        }
        _ => None,
    }
}
