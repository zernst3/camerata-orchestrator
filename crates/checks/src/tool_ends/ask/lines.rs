//! Whether the lines of an answer show what it says.

use std::collections::HashMap;

mod converted;
mod joins;

use super::answer::{Field, Line};
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::extract::{ecma_walk, python};
use crate::tool_ends::compare::words;

pub(super) struct Files<'s> {
    sources: HashMap<&'s str, &'s str>,
    trees: HashMap<&'s str, Syntax<'s>>,
}

/// How the code of a tool is called when an object holds it.
const RUNS: &[&str] = &[
    "handler", "handle", "function", "func", "fn", "run", "execute", "call", "callback", "invoke",
    "ainvoke",
];

/// What leads from a name to code.
struct Pick {
    /// The lines the code of this name stands on: a branch, or a function.
    first: u32,
    last: u32,
    /// The name of the function it leads to, when that stands elsewhere.
    code: Option<String>,
    /// It is an entry of a table: the call looks it up.
    is_entry: bool,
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

    /// Whether `picked` leads from one of `names` to code, and `called` calls that code. A branch
    /// for every other name shows it only for the `only_one` that is left.
    pub(super) fn run(
        &self,
        names: &[&str],
        only_one: bool,
        picked: &Line,
        called: &Line,
    ) -> Result<(), String> {
        if self.is_loaded(names, picked, called) || self.is_heard(names, picked, called) {
            return Ok(());
        }
        let mut picks = self.picks(names, picked);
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
                || calls.iter().any(|(callee, is_looked_up)| {
                    let is_code = pick
                        .code
                        .as_ref()
                        .is_some_and(|code| last(callee) == last(code));
                    is_code || (pick.is_entry && *is_looked_up)
                })
        };
        if picks.iter().any(belongs) {
            Ok(())
        } else {
            Err("the called line does not belong to the picked one".to_string())
        }
    }

    fn picks(&self, names: &[&str], at: &Line) -> Vec<Pick> {
        let Some(tree) = self.trees.get(at.file.as_str()) else {
            return Vec::new();
        };
        let is_name = |node: &NodeId| {
            tree.line(*node) == at.line
                && (tree.kind(*node).contains("identifier")
                    || matches!(tree.kind(*node), "string_fragment" | "string_content"))
                && names.iter().any(|name| belongs_to(tree.text(*node), name))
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
            is_entry: false,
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

    /// What each call on a line calls, and whether that is looked up while the app runs. Code
    /// that only writes a message is no call.
    fn calls(&self, at: &Line) -> Vec<(String, bool)> {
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
            (is_here && !is_message).then(|| (text.to_string(), is_looked_up))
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

/// What the name at `node` leads to.
fn pick(tree: &Syntax<'_>, node: NodeId) -> Option<Pick> {
    let lines = |node, code, is_entry| Pick {
        first: tree.line(node),
        last: tree.end_line(node),
        code,
        is_entry,
    };
    let mut inner = node;
    loop {
        let up = tree.parent(inner);
        if up == inner {
            return None;
        }
        let field = tree.field(inner);
        match tree.kind(up) {
            // A branch for the name.
            "if_statement"
            | "elif_clause"
            | "ternary_expression"
            | "conditional_expression"
            | "switch_case"
            | "case_clause" => {
                let is_asked = match tree.kind(up) {
                    "conditional_expression" => tree.children(up).nth(1) == Some(inner),
                    "case_clause" => !tree.is(inner, "block"),
                    "switch_case" => field == "value",
                    _ => field == "condition",
                };
                if !is_asked {
                    return None;
                }
                let condition = tree.text(inner);
                // `if (name !== "x") return;` leads to what stands after it, and
                // `case "x":` may run what the next one has.
                let goes_on = condition.contains("!=") || condition.contains("not in");
                let is_empty = tree.is(up, "switch_case") && tree.children(up).count() < 2;
                let around = if goes_on || is_empty {
                    tree.parent(up)
                } else {
                    up
                };
                return Some(lines(around, None, false));
            }
            "binary_expression" | "boolean_operator"
                if field == "left"
                    && tree
                        .child(up, "operator")
                        .is_some_and(|o| matches!(tree.text(o), "&&" | "and")) =>
            {
                return Some(lines(up, None, false));
            }
            // `name: code` in a table.
            "pair" => {
                let value = tree.child(up, "value")?;
                if field == "key" {
                    return holds_code(tree, value)
                        .then(|| lines(up, Some(tree.text(value).to_string()), true));
                }
                return holder(tree, up).map(|object| lines(object, None, true));
            }
            "shorthand_property_identifier" => return None,
            "object" if tree.is(inner, "shorthand_property_identifier") => {
                return Some(lines(inner, Some(tree.text(inner).to_string()), true));
            }
            // `handlers["x"] = code`.
            "assignment" | "assignment_expression" if field == "left" => {
                let value = tree.child(up, "right")?;
                return holds_code(tree, value)
                    .then(|| lines(up, Some(tree.text(value).to_string()), true));
            }
            // A function or a class found by its name.
            "function_definition"
            | "function_declaration"
            | "method_definition"
            | "class_definition"
            | "class_declaration"
                if field == "name" =>
            {
                return Some(lines(up, Some(tree.text(inner).to_string()), true));
            }
            "class_definition" | "class_declaration" => return Some(lines(up, None, true)),
            "variable_declarator" if field == "name" => {
                let value = tree.child(up, "value")?;
                return is_function(tree, value)
                    .then(|| lines(up, Some(tree.text(inner).to_string()), true));
            }
            // `@tool("x")` above a function.
            "decorator" => return Some(lines(tree.parent(up), None, true)),
            // `register("x", code)`, `["x", code]`.
            "arguments" | "argument_list" | "array" | "tuple" => {
                // A topic counts only with the call that sends it: see `is_heard`.
                let callee = tree.child(tree.parent(up), "function");
                if callee.is_some_and(|callee| tree.text(callee).ends_with(".on")) {
                    return None;
                }
                let mut others = tree.children(up).filter(|n| *n != inner);
                if let Some(code) = others.find(|n| is_function(tree, *n) || is_name(tree, *n)) {
                    let is_first = tree.children(up).next() == Some(inner);
                    let is_call = tree.kind(up).starts_with("argument");
                    if is_first && (is_function(tree, code) || is_call) {
                        return Some(lines(up, Some(tree.text(code).to_string()), true));
                    }
                }
            }
            _ => {}
        }
        inner = up;
    }
}

/// The object that holds the code of a tool: `{ name: "x", run: code }`, or
/// `{ definition: { name: "x" }, run: code }` when that is the only name in it.
fn holder(tree: &Syntax<'_>, name: NodeId) -> Option<NodeId> {
    let mut member = name;
    for _ in 0..3 {
        let object = tree.parent(member);
        let mut others = tree.children(object).filter(|n| *n != member);
        let is_code = |n: NodeId| match tree.child(n, "value") {
            Some(value) => is_function(tree, value),
            None => is_function(tree, n),
        };
        if others.any(is_code) {
            let mut others = tree.children(object).filter(|n| *n != member);
            let has_name = |n: NodeId| {
                let mut keys = tree.subtree(n).filter(|k| is_key(tree, *k));
                !is_code(n) && keys.any(|k| tree.text(k).trim_matches(['"', '\'']) == "name")
            };
            return (member == name || !others.any(has_name)).then_some(object);
        }
        member = tree.parent(object);
        if !tree.is(member, "pair") {
            return None;
        }
    }
    None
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

/// Whether a text of the code may stand for the tool `name`: the same words, or all of the words
/// of the one inside the other, as in `run_get_order` and in `refund` for `shop_refund`.
fn belongs_to(text: &str, name: &str) -> bool {
    let (text, name) = (words(text), words(name));
    let inside = |one: &[String], other: &[String]| {
        !one.is_empty() && other.windows(one.len()).any(|part| part == one)
    };
    inside(&name, &text) || inside(&text, &name)
}

/// Whether `name` stands in a line as a word of its own.
fn has_name(line: &str, name: &str) -> bool {
    let is_part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$');
    !name.is_empty()
        && line.match_indices(name).any(|(at, _)| {
            !line[..at].ends_with(is_part) && !line[at + name.len()..].starts_with(is_part)
        })
}
