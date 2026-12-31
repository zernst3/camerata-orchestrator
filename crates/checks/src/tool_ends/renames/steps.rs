//! The steps of one file: where a value is put under another key than it had.

use tree_sitter::Node;

use super::rules::Rule;
use super::Step;
use crate::client_server::Place;
use crate::extract::{ecma_walk, python};

/// Names followed for how a new name is made.
const MAX_NAMES: usize = 6;
/// Functions of packages and apps that rename every key.
const RENAMERS: &[&str] = &["mapKeys", "renameKeys", "rename_keys"];
/// Things whose names are no fields of a description: `made.files`, `reply.headers`.
const OTHER_THINGS: &[&str] = &[
    "files", "headers", "cookies", "env", "labels", "tags", "styles", "assets", "metrics",
];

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
        let list = reader.looks_up_a_name(node);
        let of_name = list.is_some();
        let step = if let Some(list) = list {
            Some((reader.text(node), Rule::By(list.to_string())))
        } else {
            reader.renames((node, &around))
        };
        let of_name = of_name || step.is_some() && reader.moves_a_tool((node, &around));
        let is_of_fields = |from| !is_of_other_things(from) && !reader.holds_flags(from);
        if let Some((from, rule)) = step.filter(|(from, _)| of_name || is_of_fields(from)) {
            let line = |row: usize| u32::try_from(row + 1).unwrap_or(u32::MAX);
            let function = reader.function_of(&around);
            found.push(Step {
                place: Place {
                    file: path.to_string(),
                    line: line(node.start_position().row),
                    end_line: line(node.end_position().row),
                },
                at: node.start_byte(),
                from: from.to_string(),
                of_name,
                rule,
                function: function.map(|(name, _)| name.to_string()),
                is_inner: function.is_some_and(|(_, is_inner)| is_inner),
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

/// Whether the values come from a part of something that holds no fields:
/// `Object.entries(made.files)`.
fn is_of_other_things(from: &str) -> bool {
    let path = from.trim_end_matches(".items()").trim_end_matches(')');
    let is_part = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let start = path.trim_end_matches(is_part).len();
    path[..start].ends_with('.') && OTHER_THINGS.contains(&&path[start..])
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

    /// Whether all that is put into what a loop goes through is a yes or a no:
    /// `toggles.set(name, true)`, `seen[name] = False`. Those are no fields.
    fn holds_flags(&self, from: &str) -> bool {
        let ways = [".entries()", ".items()"];
        let Some(name) = ways.iter().find_map(|way| from.strip_suffix(way)) else {
            return false;
        };
        let is_plain = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
        if name.is_empty() || !name.chars().all(is_plain) {
            return false;
        }
        let is_flag = |text: &str| matches!(text, "true" | "false" | "True" | "False");
        let lines = self.source.lines().map(str::trim);
        let mut puts = lines.filter_map(|line| {
            let rest = line.strip_prefix(name)?;
            match (rest.strip_prefix(".set("), rest.strip_prefix('[')) {
                (Some(given), _) => {
                    let given = given.trim_end_matches(';').strip_suffix(')')?;
                    Some(given.rsplit(',').next().unwrap_or_default().trim())
                }
                (_, Some(set)) => Some(set.split_once("] = ")?.1.trim_end_matches(';')),
                _ => None,
            }
        });
        // What is set over several lines, or in another way, is not a flag for certain.
        let sets = [".set(", "["].map(|way| self.source.matches(&format!("{name}{way}")).count());
        let known = puts.clone().count();
        known > 0 && known == sets.iter().sum::<usize>() && puts.all(is_flag)
    }

    /// Whether a value is put under a key that is not the one it had, and what it is taken from.
    fn renames(&self, at: At<'_, '_>) -> Option<(&'s str, Rule)> {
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
                (is_given && self.may_map(around)).then(is_moved)?
            }
            "call" | "call_expression" => {
                let callee = node.child_by_field_name("function");
                let callee = callee.map(|callee| self.text(callee)).unwrap_or_default();
                let given = node.child_by_field_name("arguments");
                let given = given.map(|given| self.text(given)).unwrap_or_default();
                RENAMERS
                    .contains(&callee.rsplit('.').next().unwrap_or(callee))
                    .then_some((given, Rule::Hidden))
            }
            _ => None,
        }
    }

    /// Whether the function around a place may make entries: `row(key, (m) => [a(m), b(m)])` does
    /// not, `.map(([key, value]) => [new(key), value])` does.
    fn may_map(&self, around: &[Node<'_>]) -> bool {
        let is_function = |node: &Node<'_>| {
            matches!(
                node.kind(),
                "arrow_function" | "function_expression" | "function_declaration"
            )
        };
        let mut up = around.iter().rev().skip_while(|node| !is_function(node));
        let (_, given, call) = (up.next(), up.next(), up.next());
        let call = call.filter(|_| given.is_some_and(|given| given.kind() == "arguments"));
        let Some(callee) = call.and_then(|call| call.child_by_field_name("function")) else {
            return true;
        };
        let name = self.text(callee).to_lowercase();
        let name = name.rsplit('.').next().unwrap_or(&name);
        ["map", "entries", "from", "pairs", "reduce", "transform"]
            .iter()
            .any(|word| name.contains(word))
    }

    /// Whether the values that get another name are whole tools and no fields: the code around
    /// reads `entry.inputSchema`.
    fn moves_a_tool(&self, at: At<'_, '_>) -> bool {
        let Some(whole) = at.1.get(1).or(at.1.first()) else {
            return false;
        };
        let around = self.text(*whole);
        self.entries(at).iter().any(|entry| {
            let parts = ["inputSchema", "input_schema", "execute", "handler"];
            let is_read = |part: &&str| {
                let value = entry.value;
                around.contains(&format!("{value}.{part}"))
                    || around.contains(&format!("{value}[\"{part}\"]"))
            };
            !entry.value.is_empty() && parts.iter().any(is_read)
        })
    }

    fn moved(
        &self,
        at: At<'_, '_>,
        key: Option<Node<'_>>,
        value: Option<Node<'_>>,
    ) -> Option<(&'s str, Rule)> {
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
            let old = old.filter(|old| !self.is_a_position(at.1, *old));
            if let Some(old) = old.filter(|old| self.plain(*old) != new) {
                let from = self.text(from?);
                return Some((from, self.rule(at, key, &self.plain(old), from)));
            }
            if part.kind() == "identifier" {
                let name = self.text(part);
                let of_entry = entries.iter().find(|entry| entry.value == name);
                // `by_name[value["name"]] = value` finds things by a name of their own.
                let of_entry = of_entry.filter(|entry| entry.key != new);
                if let Some(entry) = of_entry.filter(|_| !self.mentions(key, name)) {
                    return Some((entry.of, self.rule(at, key, entry.key, entry.of)));
                }
            }
            let mut cursor = part.walk();
            parts.extend(part.named_children(&mut cursor));
        }
        None
    }

    /// How the new name `key` comes from the `old` one. `from`: the object with the values.
    fn rule(&self, at: At<'_, '_>, key: Node<'_>, old: &str, from: &str) -> Rule {
        let mut key = key;
        for _ in 0..MAX_NAMES {
            let is_old = |node: Node<'_>| self.plain(node) == old;
            let part = |name| key.child_by_field_name(name);
            let mut cursor = key.walk();
            let parts: Vec<Node<'_>> = key.named_children(&mut cursor).collect();
            let next = match key.kind() {
                "parenthesized_expression" => parts.first().copied(),
                "identifier" => {
                    let name = self.text(key);
                    // `for old, new in NAMES.items()`: the list gives both.
                    let entries = self.entries(at);
                    let of_list = entries.iter().find(|entry| {
                        entry.of != from && (entry.key == name || entry.value == name)
                    });
                    if let Some(entry) = of_list {
                        return Rule::By(entry.of.to_string());
                    }
                    self.given_to(at.1, name)
                }
                // `"p_" + key`, and `NAMES[key] ?? key`.
                "binary_operator" | "binary_expression" | "boolean_operator" => {
                    let sign = part("operator").map_or("", |sign| self.text(sign));
                    match (sign, part("left"), part("right")) {
                        ("+", ..) if parts.iter().any(|one| is_old(*one)) => return Rule::Holds,
                        ("??" | "||" | "or", Some(left), Some(right)) if is_old(right) => {
                            Some(left)
                        }
                        _ => None,
                    }
                }
                "string" | "template_string" => {
                    let holds = parts.iter().any(|part| {
                        let mut cursor = part.walk();
                        let mut inner = part.named_children(&mut cursor);
                        inner.any(is_old)
                    });
                    if holds {
                        return Rule::Holds;
                    }
                    None
                }
                // `NAMES[key] if key in NAMES else key`
                "conditional_expression" | "ternary_expression" => {
                    let ways = match key.kind() {
                        "ternary_expression" => [part("consequence"), part("alternative")],
                        _ => [parts.first().copied(), parts.get(2).copied()],
                    };
                    let mut other = ways.into_iter().flatten().filter(|way| !is_old(*way));
                    other.next().filter(|_| other.next().is_none())
                }
                "subscript" if part("subscript").is_some_and(is_old) => {
                    return self.by(part("value"));
                }
                "subscript_expression" if part("index").is_some_and(is_old) => {
                    return self.by(part("object"));
                }
                "call" | "call_expression" => return self.called(key, old),
                _ => None,
            };
            match next {
                Some(next) => key = next,
                None => break,
            }
        }
        Rule::Hidden
    }

    fn by(&self, list: Option<Node<'_>>) -> Rule {
        list.map_or(Rule::Hidden, |list| Rule::By(self.text(list).to_string()))
    }

    /// `NAMES.get(key, key)`, `key.replace("our", "or")`, `key.removesuffix("_id")`
    fn called(&self, call: Node<'_>, old: &str) -> Rule {
        let part = |node: Node<'_>, names: [&str; 2]| -> Option<&'s str> {
            let found = names.iter().find_map(|name| node.child_by_field_name(name));
            found.map(|found| self.text(found))
        };
        let Some(callee) = call.child_by_field_name("function") else {
            return Rule::Hidden;
        };
        let method = part(callee, ["attribute", "property"]).unwrap_or_default();
        let on = part(callee, ["object", "object"]).unwrap_or_default();
        let given = call.child_by_field_name("arguments");
        let mut cursor = call.walk();
        let given: Vec<Node<'_>> = given
            .map(|all| all.named_children(&mut cursor).collect())
            .unwrap_or_default();
        let text = |node: &Node<'_>| {
            let is_text = node.kind() == "string" && self.is_written_out(*node);
            is_text.then(|| self.text(*node).trim_matches(['"', '\'']).to_string())
        };
        match (method, given.as_slice()) {
            ("get", [key, ..]) if self.plain(*key) == old => Rule::By(on.to_string()),
            ("replace" | "replaceAll", [from, to]) if on == old => match (text(from), text(to)) {
                (Some(from), Some(to)) => Rule::Swaps(from, to),
                _ => Rule::Hidden,
            },
            ("removesuffix" | "removeprefix", [cut]) if on == old && text(cut).is_some() => {
                Rule::Shown
            }
            _ => Rule::Hidden,
        }
    }

    /// What a name is given in the innermost of `around` that says it.
    fn given_to<'t>(&self, around: &[Node<'t>], name: &str) -> Option<Node<'t>> {
        around.iter().rev().find_map(|up| {
            let mut cursor = up.walk();
            let lines: Vec<Node<'t>> = up.named_children(&mut cursor).collect();
            lines.into_iter().rev().find_map(|line| {
                let made = match line.kind() {
                    "expression_statement" | "lexical_declaration" => line.named_child(0)?,
                    _ => return None,
                };
                let part = |field| made.child_by_field_name(field);
                let (to, given) = match made.kind() {
                    "assignment" | "assignment_expression" => (part("left")?, part("right")?),
                    "variable_declarator" => (part("name")?, part("value")?),
                    _ => return None,
                };
                (self.text(to) == name).then_some(given)
            })
        })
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

    /// Whether a name counts the items of a list: `files.forEach((file, at) => ..)`,
    /// `for at, file in enumerate(files)`, `for (let at = 0; ..)`.
    fn is_a_position(&self, around: &[Node<'_>], name: Node<'_>) -> bool {
        if name.kind() != "identifier" {
            return false;
        }
        let name = self.text(name);
        let is_it = |node: Option<Node<'_>>| node.is_some_and(|node| self.text(node) == name);
        around.iter().enumerate().any(|(at, up)| match up.kind() {
            "arrow_function" | "function_expression" => {
                let second = up
                    .child_by_field_name("parameters")
                    .and_then(|all| all.named_child(1));
                let second = second.map(|one| one.child_by_field_name("pattern").unwrap_or(one));
                let call = at.checked_sub(2).and_then(|call| around.get(call));
                let callee = call.and_then(|call| call.child_by_field_name("function"));
                let method = callee.and_then(|callee| callee.child_by_field_name("property"));
                let is_for_each = method.is_some_and(|method| {
                    matches!(self.text(method), "forEach" | "map" | "flatMap" | "filter")
                });
                is_for_each && is_it(second)
            }
            "for_statement" => {
                let over = up.child_by_field_name("right").map(|over| self.text(over));
                let is_counted = over.is_some_and(|over| {
                    over.starts_with("enumerate(") || over.starts_with("range(")
                });
                let left = up.child_by_field_name("left");
                let first = left.map(|left| match left.kind() {
                    "pattern_list" | "tuple_pattern" => left.named_child(0).unwrap_or(left),
                    _ => left,
                });
                let starts = up.child_by_field_name("initializer");
                let starts = starts.and_then(|line| line.named_child(0)).filter(|made| {
                    let value = made.child_by_field_name("value");
                    value.is_some_and(|value| value.kind() == "number")
                });
                is_counted && is_it(first)
                    || is_it(starts.and_then(|made| made.child_by_field_name("name")))
            }
            _ => false,
        })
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

    /// `tool["name"] = NAMES[tool["name"]]`: the list that the name of a tool is looked up in.
    fn looks_up_a_name(&self, node: Node<'_>) -> Option<&'s str> {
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
        while let Some(one) = open.pop() {
            let callee = one.child_by_field_name("function");
            let is_get = callee.is_some_and(|callee| self.text(callee).ends_with(".get"));
            let by = match one.kind() {
                "subscript" => one.child_by_field_name("subscript"),
                "subscript_expression" => one.child_by_field_name("index"),
                "call" | "call_expression" if is_get => one
                    .child_by_field_name("arguments")
                    .and_then(|all| all.named_child(0)),
                _ => None,
            };
            let is_by_name =
                |by: Node<'_>| !self.is_written_out(by) && self.text(by).contains("name");
            if by.is_some_and(is_by_name) {
                let part = |node: Node<'_>, names: [&str; 2]| {
                    let part = names.iter().find_map(|name| node.child_by_field_name(name));
                    part.map(|part| self.text(part)).unwrap_or_default()
                };
                return Some(match callee {
                    Some(callee) => part(callee, ["object", "object"]),
                    None => part(one, ["value", "object"]),
                });
            }
            let mut cursor = one.walk();
            open.extend(one.named_children(&mut cursor));
        }
        None
    }

    /// The name of the function that a node stands in, and whether another one is around that.
    fn function_of(&self, around: &[Node<'_>]) -> Option<(&'s str, bool)> {
        let is_function = |up: &Node<'_>| {
            matches!(
                up.kind(),
                "function_definition"
                    | "function_declaration"
                    | "method_definition"
                    | "arrow_function"
                    | "function_expression"
            )
        };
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
                return Some((self.text(name), ups.any(is_function)));
            }
        }
        None
    }
}
