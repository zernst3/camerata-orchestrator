//! The steps of one file: where a value is put under another key than it had.

use tree_sitter::Node;

use super::Step;
use crate::client_server::Place;
use crate::extract::{ecma_walk, python};

/// Functions of packages and apps that rename every key.
const RENAMERS: &[&str] = &["mapKeys", "renameKeys", "rename_keys"];

/// A cheap look before a file is parsed.
pub(super) fn may_have_steps(source: &str) -> bool {
    let may_be = [
        "] =", "]=", ".items()", "ntries(", "name\": ", "name: ", "]: ",
    ];
    may_be.iter().any(|sign| source.contains(sign))
        || RENAMERS.iter().any(|name| source.contains(name))
}

/// All steps of a file, in the order of the code.
pub(super) fn steps(path: &str, source: &str) -> Vec<Step> {
    let tree = if path.ends_with(".py") {
        python::parse(source)
    } else {
        ecma_walk::parse_path(path, source)
    };
    let Some(tree) = tree else {
        return Vec::new();
    };
    let reader = Reader { source };
    let mut found = Vec::new();
    // `parent` of a node starts at the root each time, so the way down is kept.
    let mut around: Vec<Node<'_>> = Vec::new();
    let mut open = vec![(0, tree.root_node())];
    while let Some((depth, node)) = open.pop() {
        around.truncate(depth);
        let of_name = reader.looks_up_a_name(node);
        let from = if of_name {
            Some(reader.text(node))
        } else {
            reader.renames((node, &around))
        };
        if let Some(from) = from {
            let line = |row: usize| u32::try_from(row + 1).unwrap_or(u32::MAX);
            found.push(Step {
                place: Place {
                    file: path.to_string(),
                    line: line(node.start_position().row),
                    end_line: line(node.end_position().row),
                },
                at: node.start_byte(),
                from: from.to_string(),
                of_name,
                function: reader.function_of(&around).map(str::to_string),
            });
        }
        around.push(node);
        let mut cursor = node.walk();
        let children = node.named_children(&mut cursor);
        open.extend(children.map(|child| (depth + 1, child)));
    }
    found.sort_by_key(|step| step.at);
    found
}

/// A node and all that it stands in, the outermost first.
type At<'n, 't> = (Node<'t>, &'n [Node<'t>]);

struct Reader<'s> {
    source: &'s str,
}

/// The entry a loop is at.
struct Entry<'s> {
    key: &'s str,
    value: &'s str,
    /// What the loop goes through.
    of: &'s str,
}

impl<'s> Reader<'s> {
    fn text(&self, node: Node<'_>) -> &'s str {
        self.source.get(node.byte_range()).unwrap_or_default()
    }

    /// Whether a value is put under a key that is not the one it had, and what it is taken from.
    fn renames(&self, at: At<'_, '_>) -> Option<&'s str> {
        let (node, around) = at;
        match node.kind() {
            // `props[new] = props.pop(old)`
            "assignment" | "assignment_expression" => {
                let left = node.child_by_field_name("left");
                let key = left.and_then(|left| match left.kind() {
                    "subscript" => left.child_by_field_name("subscript"),
                    "subscript_expression" => left.child_by_field_name("index"),
                    _ => None,
                });
                let value = node.child_by_field_name("right");
                self.moved(at, key, value)
            }
            // `{new(key): value for key, value in props.items()}`
            "dictionary_comprehension" => {
                let pair = node.child_by_field_name("body");
                let part = |name| pair.and_then(|pair| pair.child_by_field_name(name));
                self.moved(at, part("key"), part("value"))
            }
            // `dict((new(key), value) for key, value in props.items())`
            "tuple" if node.named_child_count() == 2 => {
                let made = around.iter().rev().skip(1).take(2);
                let is_dict = made
                    .into_iter()
                    .any(|call| call.kind() == "call" && self.text(*call).starts_with("dict("));
                let is_moved = || self.moved(at, node.named_child(0), node.named_child(1));
                is_dict.then(is_moved)?
            }
            // `{ ...all, [new(key)]: value }`
            "pair" => {
                let key = node.child_by_field_name("key");
                let key = key.filter(|key| key.kind() == "computed_property_name");
                let key = key.and_then(|key| key.named_child(0));
                self.moved(at, Some(key?), node.child_by_field_name("value"))
            }
            // `.map(([key, value]) => [new(key), value])`
            "array" if node.named_child_count() == 2 => {
                let given = around.last().map_or("", |up| up.kind());
                let is_given = matches!(
                    given,
                    "arrow_function" | "return_statement" | "parenthesized_expression" | "array"
                );
                let is_moved = || self.moved(at, node.named_child(0), node.named_child(1));
                is_given.then(is_moved)?
            }
            "call" | "call_expression" => {
                let callee = node.child_by_field_name("function");
                let callee = callee.map(|callee| self.text(callee)).unwrap_or_default();
                let given = node.child_by_field_name("arguments");
                let given = given.map(|given| self.text(given)).unwrap_or_default();
                RENAMERS
                    .contains(&callee.rsplit('.').next().unwrap_or(callee))
                    .then_some(given)
            }
            _ => None,
        }
    }

    fn moved(
        &self,
        at: At<'_, '_>,
        key: Option<Node<'_>>,
        value: Option<Node<'_>>,
    ) -> Option<&'s str> {
        let (key, value) = (key?, value?);
        if self.is_written_out(key) {
            return None;
        }
        let new = self.plain(key);
        let entries = self.entries(at);
        let mut parts = vec![value];
        while let Some(part) = parts.pop() {
            // `props.pop(old)`, `props[old]`
            let popped = part
                .child_by_field_name("function")
                .filter(|_| part.kind() == "call")
                .filter(|f| {
                    let name = f.child_by_field_name("attribute");
                    name.is_some_and(|name| self.text(name) == "pop")
                });
            let (old, from) = match part.kind() {
                "call" => {
                    let given = part
                        .child_by_field_name("arguments")
                        .filter(|_| popped.is_some());
                    let object = popped.and_then(|f| f.child_by_field_name("object"));
                    (given.and_then(|all| all.named_child(0)), object)
                }
                "subscript" => (
                    part.child_by_field_name("subscript"),
                    part.child_by_field_name("value"),
                ),
                "subscript_expression" => (
                    part.child_by_field_name("index"),
                    part.child_by_field_name("object"),
                ),
                _ => (None, None),
            };
            let old = old.filter(|old| popped.is_some() || !self.is_written_out(*old));
            if old.is_some_and(|old| self.plain(old) != new) {
                return from.map(|from| self.text(from));
            }
            if part.kind() == "identifier" {
                let name = self.text(part);
                let of_entry = entries.iter().find(|entry| entry.value == name);
                // `by_name[value["name"]] = value` finds things by a name of their own.
                let of_entry = of_entry.filter(|entry| entry.key != new);
                if let Some(entry) = of_entry.filter(|_| !self.mentions(key, name)) {
                    return Some(entry.of);
                }
            }
            let mut cursor = part.walk();
            parts.extend(part.named_children(&mut cursor));
        }
        None
    }

    /// The entries of objects that the loops around a node go through.
    fn entries(&self, (node, around): At<'_, '_>) -> Vec<Entry<'s>> {
        let mut found = Vec::new();
        let ups: Vec<Node<'_>> = std::iter::once(node)
            .chain(around.iter().rev().copied())
            .collect();
        for (at, up) in ups.iter().copied().enumerate() {
            let mut cursor = up.walk();
            match up.kind() {
                "for_statement" | "for_in_statement" => found.extend(self.entry(up)),
                "dictionary_comprehension" | "generator_expression" | "list_comprehension" => {
                    let clauses = up.named_children(&mut cursor);
                    let clauses = clauses.filter(|one| one.kind() == "for_in_clause");
                    found.extend(clauses.filter_map(|clause| self.entry(clause)));
                }
                "arrow_function" | "function_expression" => {
                    let all = up.child_by_field_name("parameters");
                    let mut cursor = up.walk();
                    let all: Vec<Node<'_>> = all
                        .map(|all| all.named_children(&mut cursor).collect())
                        .unwrap_or_default();
                    // `Object.entries(props).map(([key, value]) => ..)`
                    let call = ups.get(at + 2).filter(|up| up.kind() == "call_expression");
                    let of = call.map(|call| self.text(*call)).unwrap_or_default();
                    let of = of.split("=>").next().unwrap_or(of);
                    found.extend(all.into_iter().filter_map(|one| {
                        self.two(one.child_by_field_name("pattern").unwrap_or(one), of)
                    }));
                }
                _ => {}
            }
        }
        found
    }

    /// `for key, value in props.items()`, `for (const [key, value] of Object.entries(props))`
    fn entry(&self, of: Node<'_>) -> Option<Entry<'s>> {
        let over = self.text(of.child_by_field_name("right")?);
        let is_entries = over.contains(".items(") || over.contains("ntries");
        is_entries.then(|| self.two(of.child_by_field_name("left")?, over))?
    }

    fn two(&self, pattern: Node<'_>, of: &'s str) -> Option<Entry<'s>> {
        let is_pair = matches!(
            pattern.kind(),
            "pattern_list" | "tuple_pattern" | "array_pattern"
        );
        let (one, other) = (pattern.named_child(0)?, pattern.named_child(1)?);
        (is_pair && pattern.named_child_count() == 2).then(|| Entry {
            key: self.text(one),
            value: self.text(other),
            of,
        })
    }

    fn mentions(&self, node: Node<'_>, name: &str) -> bool {
        let mut open = vec![node];
        while let Some(node) = open.pop() {
            if node.kind() == "identifier" && self.text(node) == name {
                return true;
            }
            let mut cursor = node.walk();
            open.extend(node.named_children(&mut cursor));
        }
        false
    }

    /// `"harbour"`: a name that stands in the code itself. [`super::written`] finds it.
    fn is_written_out(&self, node: Node<'_>) -> bool {
        let mut cursor = node.walk();
        match node.kind() {
            "string" | "template_string" => !node
                .named_children(&mut cursor)
                .any(|part| matches!(part.kind(), "interpolation" | "template_substitution")),
            "number" | "integer" | "float" | "slice" | "unary_operator" => true,
            _ => false,
        }
    }

    fn plain(&self, node: Node<'_>) -> String {
        self.text(node).split_whitespace().collect()
    }

    /// `tool["name"] = NAMES[tool["name"]]`: the name of a tool is looked up in a list.
    fn looks_up_a_name(&self, node: Node<'_>) -> bool {
        let is_name = |node: Node<'_>| self.text(node).trim_matches(['"', '\'']) == "name";
        let value = match node.kind() {
            "assignment" | "assignment_expression" => {
                let left = node.child_by_field_name("left");
                let last = left.and_then(|left| match left.kind() {
                    "subscript" => left.child_by_field_name("subscript"),
                    "subscript_expression" => left.child_by_field_name("index"),
                    "attribute" => left.child_by_field_name("attribute"),
                    "member_expression" => left.child_by_field_name("property"),
                    _ => None,
                });
                last.filter(|last| is_name(*last))
                    .and_then(|_| node.child_by_field_name("right"))
            }
            "pair" => {
                let key = node.child_by_field_name("key");
                key.filter(|key| is_name(*key))
                    .and_then(|_| node.child_by_field_name("value"))
            }
            _ => None,
        };
        let mut open: Vec<Node<'_>> = value.into_iter().collect();
        while let Some(part) = open.pop() {
            let callee = part.child_by_field_name("function");
            let is_get = callee.is_some_and(|callee| self.text(callee).ends_with(".get"));
            let by = match part.kind() {
                "subscript" => part.child_by_field_name("subscript"),
                "subscript_expression" => part.child_by_field_name("index"),
                "call" | "call_expression" if is_get => part
                    .child_by_field_name("arguments")
                    .and_then(|all| all.named_child(0)),
                _ => None,
            };
            let is_by_name =
                |by: Node<'_>| !self.is_written_out(by) && self.text(by).contains("name");
            if by.is_some_and(is_by_name) {
                return true;
            }
            let mut cursor = part.walk();
            open.extend(part.named_children(&mut cursor));
        }
        false
    }

    /// The name of the function that a node stands in.
    fn function_of(&self, around: &[Node<'_>]) -> Option<&'s str> {
        let mut ups = around.iter().rev().peekable();
        while let Some(up) = ups.next() {
            let holds_name = match up.kind() {
                "function_definition" | "function_declaration" | "method_definition" => Some(up),
                "arrow_function" | "function_expression" => {
                    let held = ups.peek().copied();
                    held.filter(|held| held.kind() == "variable_declarator")
                }
                _ => None,
            };
            if let Some(name) = holds_name.and_then(|up| up.child_by_field_name("name")) {
                return Some(self.text(name));
            }
        }
        None
    }
}
