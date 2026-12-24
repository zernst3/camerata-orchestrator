//! Two more ways from the name of a tool to its code: a file with the tool's name, and an event
//! bus.

use super::converted::{function_around, name_of};
use super::{is_function, last, Files};
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::tool_ends::ask::answer::Line;

/// How far a topic is followed through the functions that hand it on.
const MAX_HOPS: usize = 3;

/// A text of the app, in part made from a value: `tool:${name}`.
struct Made {
    before: String,
    /// `None`: all of it stands in the code.
    after: Option<String>,
}

impl Made {
    fn is(&self, text: &str, name: &str) -> bool {
        match &self.after {
            Some(after) => format!("{}{name}{after}", self.before) == text,
            None => self.before == text,
        }
    }
}

impl Files<'_> {
    /// Whether `picked` is the code in a file that has the tool's name, and `called` calls what
    /// `import(name)` loaded from there.
    pub(super) fn is_loaded(&self, names: &[&str], picked: &Line, called: &Line) -> bool {
        let trees = (
            self.trees.get(picked.file.as_str()),
            self.trees.get(called.file.as_str()),
        );
        let (Some(code), Some(tree)) = trees else {
            return false;
        };
        let loads = |call: &NodeId| {
            let is_import = tree
                .child(*call, "function")
                .is_some_and(|f| tree.is(f, "import"));
            let given = tree.child(*call, "arguments");
            let path = given.and_then(|given| tree.children(given).next());
            let path = path.filter(|_| is_import).and_then(|path| made(tree, path));
            path.is_some_and(|path| {
                let file = |name: &&str| {
                    let after = path.after.as_deref()?;
                    beside(&called.file, &format!("{}{name}{after}", path.before))
                };
                names.iter().filter_map(file).any(|file| {
                    let bare = picked.file.rsplit_once('.').map(|(bare, _)| bare);
                    picked.file == file || bare == Some(file.as_str())
                })
            })
        };
        let mut imports = tree.subtree(tree.root()).filter(loads);
        imports.any(|import| {
            let scope = function_around(tree, import).unwrap_or(tree.root());
            let calls = tree.subtree(scope).filter(|n| {
                tree.is(*n, "call_expression")
                    && *n != import
                    && (tree.line(*n)..=tree.end_line(*n)).contains(&called.line)
            });
            let mut taken = calls.filter_map(|call| taken(tree, import, call));
            taken.any(|name| is_exported(code, picked.line, name))
        })
    }

    /// Whether `picked` listens on a bus for this tool, and `called` sends what it listens for.
    pub(super) fn is_heard(&self, names: &[&str], picked: &Line, called: &Line) -> bool {
        let sides = (
            self.trees.get(picked.file.as_str()),
            self.trees.get(called.file.as_str()),
        );
        let (Some(listens), Some(sends)) = sides else {
            return false;
        };
        bus_calls(listens, picked.line, "on").any(|(bus, topic)| {
            let Some(Made {
                before: topic,
                after: None,
            }) = made(listens, topic)
            else {
                return false;
            };
            bus_calls(sends, called.line, "emit").any(|(other, sent)| {
                let topics = self.topics(sends, sent, MAX_HOPS);
                bus == other
                    && topics.iter().any(|sent| {
                        // A topic that stands in the code is for this tool when it has its name.
                        let has_name = |name: &&&str| topic.contains(**name);
                        let mut names = names.iter().filter(has_name);
                        names.any(|name| sent.is(&topic, name))
                    })
            })
        })
    }

    /// What a topic may be: a parameter is what the calls of its function give.
    fn topics(&self, tree: &Syntax<'_>, node: NodeId, hops: usize) -> Vec<Made> {
        if let Some(made) = made(tree, node) {
            return vec![made];
        }
        let as_it_is = || {
            vec![Made {
                before: String::new(),
                after: Some(String::new()),
            }]
        };
        if !tree.is(node, "identifier") {
            return as_it_is();
        }
        let mut inner = node;
        while let Some(function) = function_around(tree, inner) {
            let Some(place) = parameter(tree, function, tree.text(node)) else {
                inner = function;
                continue;
            };
            let Some(name) = name_of(tree, function).filter(|_| hops > 0) else {
                return Vec::new();
            };
            let mut found = Vec::new();
            for tree in self.trees.values() {
                let calls = tree.subtree(tree.root()).filter(|n| {
                    let callee = tree.child(*n, "function");
                    tree.is(*n, "call_expression")
                        && callee.is_some_and(|c| last(tree.text(c)) == name)
                });
                let given = calls.filter_map(|call| {
                    let given = tree.child(call, "arguments")?;
                    tree.children(given).nth(place)
                });
                for given in given.collect::<Vec<_>>() {
                    found.extend(self.topics(tree, given, hops - 1));
                }
            }
            return found;
        }
        // A name that is no parameter: `for (const { name } of calls)`, or one written before.
        let written = tree.subtree(tree.root()).find(|n| {
            let name = tree.child(*n, "name");
            tree.is(*n, "variable_declarator")
                && name.is_some_and(|name| tree.text(name) == tree.text(node))
        });
        match written.and_then(|n| tree.child(n, "value")) {
            Some(value) if hops > 0 => self.topics(tree, value, hops - 1),
            _ => as_it_is(),
        }
    }
}

/// `bus` and the topic of each `bus.on(topic, ..)` that starts on a line.
fn bus_calls<'a, 's>(
    tree: &'a Syntax<'s>,
    line: u32,
    method: &'a str,
) -> impl Iterator<Item = (&'s str, NodeId)> + 'a {
    let all = tree
        .subtree(tree.root())
        .filter(move |n| tree.is(*n, "call_expression") && tree.line(*n) == line);
    all.filter_map(move |call| {
        let (bus, name) = tree.text(tree.child(call, "function")?).rsplit_once('.')?;
        let topic = tree.children(tree.child(call, "arguments")?).next()?;
        (name == method).then(|| (last(bus), topic))
    })
}

/// Whether the code makes `text` from the name of a tool and some words of its own.
pub(super) fn makes(tree: &Syntax<'_>, text: &str, name: &str) -> bool {
    let mut all = tree.subtree(tree.root()).filter_map(|n| made(tree, n));
    all.any(|made| made.after.is_some() && made.is(text, name))
}

/// A text with at most one value in it.
fn made(tree: &Syntax<'_>, node: NodeId) -> Option<Made> {
    let text = |node| tree.text(node).trim_matches(['"', '\'']).to_string();
    match tree.kind(node) {
        // `f"do_{name}"`.
        "string" if tree.children(node).any(|n| tree.is(n, "interpolation")) => {
            let mut parts = [String::new(), String::new()];
            let mut values = 0;
            for part in tree.children(node) {
                match tree.kind(part) {
                    "interpolation" => values += 1,
                    "string_content" => parts[values.min(1)].push_str(tree.text(part)),
                    _ => {}
                }
            }
            let [before, after] = parts;
            (values == 1).then_some(Made {
                before,
                after: Some(after),
            })
        }
        "string" => Some(Made {
            before: text(node),
            after: None,
        }),
        "template_string" => {
            let mut values = tree
                .children(node)
                .filter(|n| tree.is(*n, "template_substitution"));
            let value = values.next();
            let all = tree.text(node).trim_matches('`');
            let Some(value) = value else {
                return Some(Made {
                    before: all.to_string(),
                    after: None,
                });
            };
            let (before, after) = all.split_once(tree.text(value))?;
            values.next().is_none().then(|| Made {
                before: before.to_string(),
                after: Some(after.to_string()),
            })
        }
        // `"tool:" + name`.
        "binary_expression" | "binary_operator" => {
            let left = tree.child(node, "left")?;
            let right = tree.child(node, "right")?;
            (tree.is(left, "string") && !tree.is(right, "string")).then(|| Made {
                before: text(left),
                after: Some(String::new()),
            })
        }
        _ => None,
    }
}

pub(super) fn parameter(tree: &Syntax<'_>, function: NodeId, name: &str) -> Option<usize> {
    if let Some(only) = tree.child(function, "parameter") {
        return (tree.text(only) == name).then_some(0);
    }
    let all = tree.child(function, "parameters")?;
    tree.children(all).position(|n| {
        // With its type in TypeScript.
        let named = tree.child(n, "pattern").or_else(|| tree.child(n, "name"));
        // `args: dict` in Python has no name of its own.
        let first = || {
            tree.children(n)
                .next()
                .filter(|_| tree.is(n, "typed_parameter"))
        };
        tree.text(named.or_else(first).unwrap_or(n)) == name
    })
}

/// `path` as it is written in `file`, from the root of the repository.
fn beside(file: &str, path: &str) -> Option<String> {
    let mut parts: Vec<&str> = file.split('/').collect();
    parts.pop();
    if !path.starts_with('.') {
        return None;
    }
    for part in path.split('/') {
        match part {
            "." | "" => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// The name of what `call` calls in the file that `import` loads: `run` of
/// `const { run } = await import(..); run(..)`, `default` of `module.default(..)`.
fn taken<'s>(tree: &Syntax<'s>, import: NodeId, call: NodeId) -> Option<&'s str> {
    let callee = tree.child(call, "function")?;
    if tree.is(callee, "member_expression") {
        let object = tree.child(callee, "object")?;
        let name = tree.child(callee, "property")?;
        let is_here = tree.subtree(object).any(|n| n == import);
        let is_held = held(tree, import).is_some_and(|h| tree.text(h) == tree.text(object));
        return (is_here || is_held).then(|| tree.text(name));
    }
    let names = held(tree, import).filter(|h| tree.is(*h, "object_pattern"))?;
    tree.children(names).find_map(|n| {
        let (name, held) = match tree.kind(n) {
            // `{ default: run }`.
            "pair_pattern" => (tree.child(n, "key")?, tree.child(n, "value")?),
            _ => (n, n),
        };
        (tree.text(held) == tree.text(callee)).then(|| tree.text(name))
    })
}

/// What the loaded file is held in.
fn held(tree: &Syntax<'_>, import: NodeId) -> Option<NodeId> {
    let mut up = tree.parent(import);
    if tree.is(up, "await_expression") {
        up = tree.parent(up);
    }
    tree.child(up, "name")
        .filter(|_| tree.is(up, "variable_declarator"))
}

/// Whether the function on `line` is what the file gives under `name`.
fn is_exported(tree: &Syntax<'_>, line: u32, name: &str) -> bool {
    let mut all = tree
        .subtree(tree.root())
        .filter(|n| tree.is(*n, "export_statement") && tree.line(*n) == line);
    all.any(|export| {
        let is_default = tree.text(export).starts_with("export default");
        let mut inside = tree
            .subtree(export)
            .filter(|n| is_function(tree, *n) || tree.is(*n, "function_declaration"));
        inside.next().is_some_and(|function| match name {
            "default" => is_default,
            _ => !is_default && name_of(tree, function) == Some(name),
        })
    })
}
