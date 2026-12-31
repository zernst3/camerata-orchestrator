//! What the code reads inside the value of a field: `for row in args["rows"]: row["name"]`.

use std::collections::{BTreeSet, HashSet, VecDeque};

use super::flow::operator;
use super::roles::operands;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::At;
use crate::extract::python_program::{Bound, PythonProgram, Value};
use crate::tool_ends::form::{About, Need, ValueKind};
use crate::tool_ends::inside::Inside;

/// Names between the field and what is read inside it.
const MAX_STEPS: usize = 6;
/// Classes that other ones are made from.
const MAX_CLASSES: usize = 20;

/// One name that is read inside the value.
pub(super) struct Inner {
    pub(super) name: String,
    pub(super) of_items: bool,
    pub(super) need: Need,
    pub(super) at: At,
}

/// What is read inside the value that stands at `at`.
pub(super) fn read_inside<'s>(
    program: &PythonProgram<'s>,
    tree: &Syntax<'s>,
    at: At,
) -> Vec<Inner> {
    let mut look = Look {
        program,
        tree,
        at,
        found: Vec::new(),
    };
    look.value(at.node, false, MAX_STEPS);
    let mut found = look.found;
    if found.is_empty() {
        return found;
    }
    let around = program.function_of(at).map_or(tree.root(), |f| f.node);
    // Code that writes a name there gives it itself, and code that asks for it can do without it.
    let is_named = |node: NodeId, name: &str| {
        let key = tree
            .child(node, "subscript")
            .or_else(|| tree.child(node, "attribute"));
        key.is_some_and(|key| tree.text(key).trim_matches(['"', '\'']) == name)
    };
    let is_set = |name: &str| {
        tree.subtree(around).any(|node| {
            tree.is(node, "assignment")
                && tree
                    .child(node, "left")
                    .is_some_and(|left| is_named(left, name))
        })
    };
    let is_asked = |name: &str| {
        tree.subtree(around).any(|node| {
            tree.is(node, "comparison_operator")
                && matches!(operator(tree, node).as_str(), "in" | "not in")
                && operands(tree, node)
                    .first()
                    .is_some_and(|key| tree.text(*key).trim_matches(['"', '\'']) == name)
        })
    };
    found.retain(|one| !is_set(&one.name));
    for one in &mut found {
        if is_asked(&one.name) || is_caught(tree, one.at.node, around) {
            one.need = Need::Copes;
        }
    }
    found
}

/// Whether a `try` stands around the place, so that a missing name may be meant.
fn is_caught(tree: &Syntax<'_>, node: NodeId, around: NodeId) -> bool {
    let mut node = node;
    while node != around && node != tree.root() {
        let up = tree.parent(node);
        if tree.is(up, "try_statement") && tree.field(node) == "body" {
            return true;
        }
        node = up;
    }
    false
}

struct Look<'a, 't, 's> {
    program: &'a PythonProgram<'s>,
    tree: &'t Syntax<'s>,
    at: At,
    found: Vec<Inner>,
}

impl Look<'_, '_, '_> {
    fn read(&mut self, name: &str, of_items: bool, need: Need, node: NodeId) {
        self.found.push(Inner {
            name: name.to_string(),
            of_items,
            need,
            at: At { node, ..self.at },
        });
    }

    /// The value at `node`, or one item of it.
    fn value(&mut self, node: NodeId, is_item: bool, left: usize) {
        let Some(left) = left.checked_sub(1) else {
            return;
        };
        let tree = self.tree;
        let mut node = node;
        while tree.is(tree.parent(node), "parenthesized_expression") {
            node = tree.parent(node);
        }
        let up = tree.parent(node);
        let field = tree.field(node);
        match tree.kind(up) {
            "subscript" if field == "value" => {
                let Some(index) = tree.child(up, "subscript") else {
                    return;
                };
                match self.program.text(At {
                    node: index,
                    ..self.at
                }) {
                    Some(name) => self.read(&name, is_item, Need::Needed, up),
                    None if tree.is(index, "integer") && !is_item => self.value(up, true, left),
                    None => {}
                }
            }
            "attribute" if field == "object" => {
                let name = tree.child(up, "attribute").map_or("", |a| tree.text(a));
                let call = tree.parent(up);
                if !(tree.is(call, "call") && tree.field(up) == "function") {
                    self.read(name, is_item, Need::Needed, up);
                    return;
                }
                if !matches!(name, "get" | "pop") {
                    return;
                }
                let given = self.program.arguments(At {
                    node: call,
                    ..self.at
                });
                let key = given.first().and_then(|key| {
                    self.program.text(At {
                        node: key.value,
                        ..self.at
                    })
                });
                let need = match name == "pop" && given.len() == 1 {
                    true => Need::Needed,
                    false => Need::Copes,
                };
                if let Some(key) = key {
                    self.read(&key, is_item, need, call);
                }
            }
            "for_statement" | "for_in_clause" if field == "right" && !is_item => {
                if let Some(name) = tree.child(up, "left") {
                    self.name(name, left);
                }
            }
            // `for index, row in enumerate(rows)`.
            "argument_list" if !is_item => {
                let call = tree.parent(up);
                let is_it = tree.child(call, "function").map(|f| tree.text(f)) == Some("enumerate");
                let around = tree.parent(call);
                let is_loop = matches!(tree.kind(around), "for_statement" | "for_in_clause")
                    && tree.field(call) == "right";
                let names = tree.child(around, "left").filter(|_| is_it && is_loop);
                if let Some(name) = names.and_then(|names| tree.children(names).nth(1)) {
                    self.name(name, left);
                }
            }
            "assignment" if field == "right" && is_item => {
                if let Some(name) = tree.child(up, "left") {
                    self.name(name, left);
                }
            }
            _ => {}
        }
    }

    /// The name that gets one item.
    fn name(&mut self, node: NodeId, left: usize) {
        let at = At { node, ..self.at };
        let is_name = self.tree.is(node, "identifier");
        let Some(name) = self.program.name_at(at).filter(|_| is_name) else {
            return;
        };
        // Another value under the same name says nothing of this one.
        if !matches!(
            self.program.bound(self.at.file, name),
            [Bound::Value(_) | Bound::Other(_)]
        ) {
            return;
        }
        let places = self.program.places(self.at.file, name);
        let places: Vec<NodeId> = places.filter(|place| *place != node).collect();
        for place in places {
            self.value(place, true, left);
        }
    }
}

/// What a field says whose type is written at `kind`, when that is a class with fields:
/// `Row`, `list[Row]`.
pub(super) fn with_fields(program: &PythonProgram<'_>, kind: At, mut about: About) -> About {
    let Some(tree) = program.tree(kind.file) else {
        return about;
    };
    let words = ["Optional", "None", "list", "List", "Sequence", "Annotated"];
    let mut names = tree
        .subtree(kind.node)
        .filter(|node| tree.is(*node, "identifier") && !words.contains(&tree.text(*node)));
    let (Some(only), None) = (names.next(), names.next()) else {
        return about;
    };
    let around = tree.text(kind.node).replace(tree.text(only), "");
    let around = around.replace([' ', '\n'], "");
    let around = around.trim_end_matches("|None");
    let is_list = match around {
        "" | "Optional[]" => false,
        "list[]" | "List[]" | "Sequence[]" | "Optional[list[]]" | "Optional[List[]]" => true,
        _ => return about,
    };
    if is_list != (about.kind == Some(ValueKind::List)) {
        return about;
    }
    let names = names_of(program, At { node: only, ..kind });
    about.inside = names.and_then(Inside::object).map(|inside| Inside {
        of_items: is_list,
        ..inside
    });
    about
}

/// Every name a class with typed fields has: its fields, its methods and those of the classes it
/// is made from. `None`: not all of it is shown.
fn names_of(program: &PythonProgram<'_>, at: At) -> Option<BTreeSet<String>> {
    let Value::Code(class) = program.value(at) else {
        return None;
    };
    let mut names = BTreeSet::new();
    let mut open = VecDeque::from([class]);
    let mut seen = HashSet::new();
    let mut has_fields = false;
    while let Some(class) = open.pop_front() {
        if !seen.insert(class) {
            continue;
        }
        let tree = program.tree(class.file)?;
        if !tree.is(class.node, "class_definition") || seen.len() > MAX_CLASSES {
            return None;
        }
        for line in tree.children(tree.child(class.node, "body")?) {
            let line = match tree.kind(line) {
                "expression_statement" => tree.children(line).next()?,
                "decorated_definition" => tree.child(line, "definition")?,
                _ => line,
            };
            let name = match tree.kind(line) {
                "assignment" => {
                    has_fields |= tree.child(line, "type").is_some();
                    tree.child(line, "left")
                }
                "function_definition" | "class_definition" => tree.child(line, "name"),
                _ => None,
            };
            let name = name.map_or("", |name| tree.text(name));
            let takes_more = matches!(name, "__getattr__" | "__getattribute__" | "__getitem__")
                || (matches!(name, "model_config" | "Config") && tree.text(line).contains("allow"));
            if takes_more || tree.text(line).contains("alias") {
                return None;
            }
            names.insert(name.to_string());
        }
        for base in tree
            .child(class.node, "superclasses")
            .into_iter()
            .flat_map(|bases| tree.children(bases))
        {
            match program.value(At {
                node: base,
                ..class
            }) {
                Value::Code(base) => open.push_back(base),
                Value::Outside(name)
                    if matches!(name.rsplit('.').next(), Some("BaseModel" | "TypedDict")) =>
                {
                    let of_all = [
                        "model_dump",
                        "model_fields",
                        "model_dump_json",
                        "model_fields_set",
                    ];
                    names.extend(of_all.map(str::to_string));
                }
                _ => return None,
            }
        }
    }
    has_fields.then_some(names)
}
