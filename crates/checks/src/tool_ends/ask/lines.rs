//! Whether the lines of an answer show what it says.

use std::collections::HashMap;

mod converted;
mod joins;
mod pick;
mod way;

use super::answer::{Field, Line};
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::extract::{ecma_walk, python};
use crate::tool_ends::compare::words;
use pick::{pick, Held, Pick};

pub(super) struct Files<'s> {
    sources: HashMap<&'s str, &'s str>,
    trees: HashMap<&'s str, Syntax<'s>>,
}

/// How the code of a tool is called when an object holds it.
const RUNS: &[&str] = &[
    "handler", "handle", "function", "func", "fn", "run", "execute", "call", "callback", "invoke",
    "ainvoke",
];

/// A call on a line.
struct Call<'s> {
    callee: &'s str,
    /// What it calls is looked up while the app runs.
    is_looked_up: bool,
    /// `[run]` of `tools[name].run(..)`.
    keys: Option<Vec<&'s str>>,
}

impl<'s> Files<'s> {
    pub(super) fn new(files: &'s [(String, String)]) -> Self {
        let mut trees = HashMap::new();
        for (path, source) in files {
            let parsed = match path.ends_with(".py") {
                true => python::parse(source),
                false => ecma_walk::parse_path(path, source),
            };
            let tree = parsed.map(|tree| Syntax::new(&tree, source, |_| false));
            trees.extend(tree.map(|tree| (path.as_str(), tree)));
        }
        Files {
            sources: files
                .iter()
                .map(|(p, s)| (p.as_str(), s.as_str()))
                .collect(),
            trees,
        }
    }

    fn text(&self, at: &Line) -> Option<&'s str> {
        let index = usize::try_from(at.line).ok()?.checked_sub(1)?;
        self.sources.get(at.file.as_str())?.lines().nth(index)
    }

    /// Whether the name of a field stands on its line.
    pub(super) fn has(&self, field: &Field) -> bool {
        self.text(&field.at)
            .is_some_and(|text| has_name(text, &field.name))
    }

    /// Whether the line of a field has its words in any spelling.
    pub(super) fn has_words(&self, field: &Field) -> bool {
        let is_part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '$');
        self.text(&field.at).is_some_and(|text| {
            let mut parts = text.split(|c: char| !is_part(c));
            parts.any(|part| words(part) == words(&field.name))
        })
    }

    /// Whether the code may take the field on its line. A line that only says which fields are
    /// allowed, or that names what the code hands on, does not show it: what the code takes may
    /// have another name.
    pub(super) fn reads(&self, field: &Field) -> bool {
        let Some(tree) = self.trees.get(field.at.file.as_str()) else {
            return self.has(field);
        };
        let is_name = |node: &NodeId| {
            tree.line(*node) == field.at.line
                && (tree.kind(*node).contains("identifier")
                    || matches!(tree.kind(*node), "string_fragment" | "string_content"))
                && tree.text(*node) == field.name
        };
        let mut names = tree.subtree(tree.root()).filter(is_name).peekable();
        self.has(field) && (names.peek().is_none() || names.any(|node| !is_only_named(tree, node)))
    }

    pub(super) fn has_text(&self, at: &Line, name: &str) -> bool {
        self.text(at).is_some_and(|text| has_name(text, name))
    }

    /// Whether `picked` leads from one of `names` to code, and `called` calls that code. `all` are
    /// the names of all tools. A branch for every other name shows it only for the `only_one` that
    /// is left.
    pub(super) fn run(
        &self,
        names: &[&str],
        all: &[&str],
        only_one: bool,
        picked: &Line,
        called: &Line,
    ) -> Result<(), String> {
        if self.is_loaded(names, picked, called) || self.is_heard(names, picked, called) {
            return Ok(());
        }
        let mut picks = self.picks(names, all, picked, called);
        if picks.is_empty() && only_one {
            picks.extend(self.rest(picked));
        }
        if picks.is_empty() {
            return Err("the picked line does not lead from the name to code".to_string());
        }
        let calls = self.calls(called);
        if calls.is_empty() {
            return Err("the called line calls nothing".to_string());
        }
        let belongs = |pick: &Pick| {
            let is_inside =
                picked.file == called.file && (pick.first..=pick.last).contains(&called.line);
            is_inside
                || calls.iter().any(|call| {
                    let is_code = pick
                        .code
                        .as_ref()
                        .is_some_and(|code| last(call.callee) == last(code));
                    let mut held = pick.held.iter();
                    is_code || (call.is_looked_up && held.any(|held| self.has_key(held, call)))
                })
        };
        if picks.iter().any(belongs) {
            Ok(())
        } else {
            Err("the called line does not belong to the picked one".to_string())
        }
    }

    /// Whether what stands under the name of a tool can be called this way: an object needs the
    /// key that is called.
    fn has_key(&self, held: &Held, call: &Call<'_>) -> bool {
        match (held, &call.keys) {
            (Held::Function, Some(keys)) => {
                matches!(keys.last(), Some(&("call" | "apply")))
            }
            (Held::Object(own), Some(keys)) => own.iter().any(|key| keys.contains(&key.as_str())),
            // The code was taken out of the object before.
            (Held::Object(own), None) => own.iter().any(|key| self.is_taken(key)),
            (Held::Named(name), _) => match self.object(name) {
                Some(object) => self.has_key(&object, call),
                None => true,
            },
            (Held::Function, None) | (Held::Other, _) => true,
        }
    }

    /// The object a name stands for.
    fn object(&self, name: &str) -> Option<Held> {
        self.trees.values().find_map(|tree| {
            tree.subtree(tree.root()).find_map(|node| {
                let (name_of, value) = match tree.kind(node) {
                    "variable_declarator" => ("name", "value"),
                    "assignment" => ("left", "right"),
                    _ => return None,
                };
                let is_it = tree.text(tree.child(node, name_of)?) == name;
                let value = tree.child(node, value).filter(|_| is_it)?;
                let held = pick::held(tree, value);
                matches!(held, Held::Object(_)).then_some(held)
            })
        })
    }

    /// Whether the app takes what an object has under `key`.
    fn is_taken(&self, key: &str) -> bool {
        self.trees.values().any(|tree| {
            tree.subtree(tree.root()).any(|node| match tree.kind(node) {
                "shorthand_property_identifier_pattern" => tree.text(node) == key,
                "pair_pattern" => tree.child(node, "key").is_some_and(|k| tree.text(k) == key),
                _ => key_of(tree, node) == Some(key),
            })
        })
    }

    /// Whether a text of the code stands for one of `names`: the name itself, the same words when
    /// no other tool has them, or a name that the calling file makes from it (`f"do_{name}"`).
    fn stands_for(&self, text: &str, names: &[&str], all: &[&str], called: &Line) -> bool {
        if names.contains(&text) {
            return true;
        }
        let same = |name: &&&str| words(name) == words(text);
        let mut others = all.iter().filter(|name| !names.contains(name));
        if names.iter().any(|name| same(&name)) {
            return !others.any(|name| same(&name));
        }
        let tree = self.trees.get(called.file.as_str());
        tree.is_some_and(|tree| names.iter().any(|name| joins::makes(tree, text, name)))
    }

    fn picks(&self, names: &[&str], all: &[&str], at: &Line, called: &Line) -> Vec<Pick> {
        let Some(tree) = self.trees.get(at.file.as_str()) else {
            return Vec::new();
        };
        let is_name = |node: &NodeId| {
            tree.line(*node) == at.line
                && (tree.kind(*node).contains("identifier")
                    || matches!(tree.kind(*node), "string_fragment" | "string_content"))
                && (self.stands_for(tree.text(*node), names, all, called)
                    || is_part_asked(tree, *node, names))
        };
        let found = tree.subtree(tree.root()).filter(is_name);
        found.filter_map(|node| pick(tree, node)).collect()
    }

    /// The code for every name that no branch before it took.
    fn rest(&self, at: &Line) -> Option<Pick> {
        let tree = self.trees.get(at.file.as_str())?;
        let is_branch = |kind| matches!(kind, "if_statement" | "elif_clause");
        let lines = |node| Pick {
            first: tree.line(node),
            last: tree.end_line(node),
            code: None,
            held: None,
        };
        let mut nodes = tree.subtree(tree.root());
        nodes.find_map(|node| {
            if tree.line(node) != at.line {
                return None;
            }
            let up = tree.parent(node);
            let is_rest = match tree.kind(node) {
                "else_clause" | "switch_default" => true,
                // `case _:`.
                "case_clause" => tree.text(node).starts_with("case _"),
                kind if is_branch(kind) => false,
                // What follows an `if` in the same block.
                _ => {
                    matches!(tree.kind(up), "statement_block" | "block")
                        && tree
                            .children(up)
                            .take_while(|n| *n != node)
                            .any(|n| is_branch(tree.kind(n)))
                }
            };
            is_rest.then(|| lines(node))
        })
    }

    /// The calls on a line. Code that only writes a message is no call.
    fn calls(&self, at: &Line) -> Vec<Call<'s>> {
        let Some(tree) = self.trees.get(at.file.as_str()) else {
            return Vec::new();
        };
        let calls = tree.subtree(tree.root()).filter(|node| {
            matches!(
                tree.kind(*node),
                "call" | "call_expression" | "new_expression"
            ) && tree.line(*node) <= at.line
                && at.line <= tree.end_line(*node)
        });
        let callee = |call| {
            let callee = tree
                .child(call, "function")
                .or_else(|| tree.child(call, "constructor"))?;
            // The call itself stands on this line, not only what it is given.
            let is_here = tree.line(callee) <= at.line && at.line <= tree.end_line(callee);
            let text = tree.text(callee);
            let is_message = ["console.", "logger.", "logging.", "log.", "print"]
                .iter()
                .any(|start| text.starts_with(start));
            let is_looked_up = match tree.kind(callee) {
                // A plain name may hold what was looked up, unless it is a function of this name.
                "identifier" => !tree.is(call, "new_expression") && !self.is_function(text),
                // `tool.run(..)`, and not `client.messages.create(..)`.
                "member_expression" | "attribute" => RUNS.contains(&last(text)),
                _ => !tree.is(call, "new_expression"),
            };
            (is_here && !is_message).then(|| Call {
                callee: text,
                is_looked_up,
                keys: keys_of(tree, callee),
            })
        };
        calls.filter_map(callee).collect()
    }

    fn is_function(&self, name: &str) -> bool {
        self.trees.values().any(|tree| {
            tree.subtree(tree.root()).any(|node| {
                matches!(
                    tree.kind(node),
                    "function_declaration" | "function_definition"
                ) && tree.child(node, "name").map(|n| tree.text(n)) == Some(name)
            })
        })
    }
}

/// Whether the name at `node` is that of a field in a class or a schema, or the key of a value.
fn is_only_named(tree: &Syntax<'_>, node: NodeId) -> bool {
    let mut inner = node;
    loop {
        let up = tree.parent(inner);
        if up == inner || is_function(tree, up) || tree.is(up, "function_definition") {
            return false;
        }
        match tree.kind(up) {
            // `events(day=..)`.
            "keyword_argument" if tree.field(inner) == "name" => return true,
            // `{ day: .. }`, and not `{ order_id: "order" }`, which gives a field its new name.
            "pair" => {
                let value = tree.child(up, "value");
                return is_key(tree, inner) && value.is_some_and(|v| !tree.is(v, "string"));
            }
            "property_signature" | "public_field_definition" | "field_definition" => return true,
            // `day: str` in a class.
            "assignment" => {
                return tree.child(up, "type").is_some()
                    && tree.is(
                        tree.parent(tree.parent(tree.parent(up))),
                        "class_definition",
                    );
            }
            _ => inner = up,
        }
    }
}

fn is_name(tree: &Syntax<'_>, node: NodeId) -> bool {
    matches!(
        tree.kind(node),
        "identifier" | "member_expression" | "attribute"
    )
}

fn is_function(tree: &Syntax<'_>, node: NodeId) -> bool {
    matches!(
        tree.kind(node),
        "arrow_function" | "function_expression" | "method_definition" | "lambda"
    )
}

/// Whether the value of an entry can run: no text, number or list of them.
fn holds_code(tree: &Syntax<'_>, value: NodeId) -> bool {
    is_function(tree, value)
        || is_name(tree, value)
        || matches!(
            tree.kind(value),
            "call" | "call_expression" | "new_expression" | "await"
        )
        || (matches!(
            tree.kind(value),
            "object" | "dictionary" | "array" | "tuple" | "list"
        ) && tree.subtree(value).any(|n| {
            n != value && (is_function(tree, n) || (is_name(tree, n) && !is_key(tree, n)))
        }))
}

fn is_key(tree: &Syntax<'_>, node: NodeId) -> bool {
    tree.field(node) == "key"
}

/// The last part of a callee: `run` of `self.tools.run`.
fn last(callee: &str) -> &str {
    callee.rsplit(['.', ' ']).next().unwrap_or(callee)
}

/// Whether `node` is a part of a name that the code asks for, and one of `names` has it:
/// `name.startsWith("refund")`.
fn is_part_asked(tree: &Syntax<'_>, node: NodeId, names: &[&str]) -> bool {
    let given = tree.parent(tree.parent(node));
    let callee = tree.child(tree.parent(given), "function");
    let has_part = |part: fn(&str, &str) -> bool| names.iter().any(|n| part(n, tree.text(node)));
    match callee.and_then(|callee| key_of(tree, callee)) {
        _ if tree.children(given).count() != 1 => false,
        Some("startsWith" | "startswith") => has_part(|name, part| name.starts_with(part)),
        Some("endsWith" | "endswith") => has_part(|name, part| name.ends_with(part)),
        _ => false,
    }
}

/// `run` of `tool.run`, and of `tool["run"]`.
fn key_of<'s>(tree: &Syntax<'s>, node: NodeId) -> Option<&'s str> {
    let key = match tree.kind(node) {
        "member_expression" => tree.child(node, "property"),
        "attribute" => tree.child(node, "attribute"),
        "subscript" | "subscript_expression" => ["index", "subscript"]
            .iter()
            .find_map(|field| tree.child(node, field))
            .filter(|key| tree.is(*key, "string")),
        _ => None,
    };
    key.map(|key| tree.text(key).trim_matches(['"', '\'']))
}

/// The keys by which a call gets to its code, the called one last. `None`: it calls no key that
/// stands in the code.
fn keys_of<'s>(tree: &Syntax<'s>, callee: NodeId) -> Option<Vec<&'s str>> {
    let mut found = vec![key_of(tree, callee)?];
    let mut object = tree.children(callee).next();
    while let Some((node, key)) = object.and_then(|node| Some((node, key_of(tree, node)?))) {
        found.insert(0, key);
        object = tree.children(node).next();
    }
    Some(found)
}

/// Whether `name` stands in a line as a word of its own.
fn has_name(line: &str, name: &str) -> bool {
    let is_part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$');
    !name.is_empty()
        && line.match_indices(name).any(|(at, _)| {
            !line[..at].ends_with(is_part) && !line[at + name.len()..].starts_with(is_part)
        })
}
