//! `if not data.get("id"): return` at the start of a function: without the field it does nothing.
//! The same as `fields/way_out.rs` for Python.

use super::callers::In;
use super::look::is_log;
use super::*;
use crate::message_ends::fields::way_out::tells_what_is_wrong;

impl<'t> Walk<'t> {
    /// Whether the function around `asked`, a place that asks for a field of its message, ends
    /// without having done anything when the field isn't there.
    pub(super) fn is_a_way_out(&self, asked: In<'t>) -> bool {
        self.ends_without(asked).unwrap_or(false)
    }

    fn ends_without(&self, (at, asked): In<'t>) -> Option<bool> {
        let file = &self.files[at];
        // `data.get("id")` is asked for at `data.get`.
        let asked = match asked.kind() {
            "attribute" => file.up(asked).filter(|up| up.kind() == "call")?,
            _ => asked,
        };
        let up = file.up(asked)?;
        // `id = data.get("id")`
        let named = (up.kind() == "assignment" && up.child_by_field_name("right") == Some(asked))
            .then(|| up.child_by_field_name("left"))
            .flatten()
            .filter(|left| left.kind() == "identifier");
        let Some(named) = named else {
            let way_out = file.condition_around(asked)?;
            return file.is_at_the_start(way_out);
        };
        let body = file.up(file.up(up)?)?;
        let is_it =
            |node: &Node<'t>| node.kind() == "identifier" && file.text(*node) == file.text(named);
        let ifs = named_children(body).into_iter();
        let ifs =
            ifs.filter(|line| line.kind() == "if_statement" && line.start_byte() > up.start_byte());
        let mut asks = ifs
            .filter_map(|line| line.child_by_field_name("condition"))
            .flat_map(descendants)
            .filter(is_it);
        let way_out = asks.find_map(|node| file.condition_around(node))?;
        file.is_at_the_start(way_out)
    }
}

impl<'t> File<'t> {
    /// The `if` whose condition is true when `asked` is missing, and which then only leaves.
    fn condition_around(&self, asked: Node<'t>) -> Option<Node<'t>> {
        let mut is_true = false;
        let mut node = asked;
        if asked.kind() == "comparison_operator" {
            // `"id" not in data`
            is_true = self.text(asked).contains(" not in ");
            is_true.then_some(())?;
        }
        loop {
            let up = self.up(node)?;
            match up.kind() {
                "parenthesized_expression" => {}
                "not_operator" => is_true = !is_true,
                "comparison_operator" if !is_true => {
                    let text = self.text(up).strip_prefix(self.text(node))?;
                    matches!(text.trim(), "is None" | "== None").then_some(())?;
                    is_true = true;
                }
                "boolean_operator" if is_true => {
                    let operator = up.child_by_field_name("operator");
                    (operator.map(|o| self.text(o)) == Some("or")).then_some(())?;
                }
                "if_statement" => {
                    let is_condition = up.child_by_field_name("condition") == Some(node);
                    return (is_condition && is_true && self.only_leaves(up)).then_some(up);
                }
                _ => return None,
            }
            node = up;
        }
    }

    /// Whether nothing is done with the message before `way_out`, and something behind it.
    fn is_at_the_start(&self, way_out: Node<'t>) -> Option<bool> {
        let body = self.up(way_out)?;
        let function = self.up(body)?;
        (function.kind() == "function_definition").then_some(())?;
        let mut names: HashSet<&str> = HashSet::new();
        let parameters = function.child_by_field_name("parameters")?;
        names.extend(self.names_in(parameters));
        let lines = named_children(body);
        let at = lines.iter().position(|line| *line == way_out)?;
        for line in &lines[..at] {
            self.does_nothing(*line, &names).then_some(())?;
            let made = named_children(*line).into_iter();
            let made = made.filter_map(|made| made.child_by_field_name("left"));
            names.extend(made.flat_map(|left| self.names_in(left)));
        }
        let mut rest = lines[at + 1..].iter();
        Some(rest.any(|line| !self.does_nothing(*line, &names)))
    }

    /// An `if` without another way, whose lines only leave.
    fn only_leaves(&self, asks: Node<'t>) -> bool {
        let parts = named_children(asks);
        let has_another = parts
            .iter()
            .any(|part| matches!(part.kind(), "elif_clause" | "else_clause"));
        let lines = asks.child_by_field_name("consequence");
        let lines = lines.map(named_children).unwrap_or_default();
        let Some((last, before)) = lines.split_last() else {
            return false;
        };
        let leaves = match last.kind() {
            "raise_statement" => true,
            "return_statement" => named_children(*last)
                .into_iter()
                .all(|given| is_plain(given) || self.tells(given)),
            _ => false,
        };
        let is_quiet = |line: &Node<'t>| {
            line.kind() == "expression_statement"
                && named_children(*line)
                    .into_iter()
                    .all(|what| self.tells(what))
        };
        !has_another && leaves && before.iter().all(is_quiet)
    }

    /// `emit("failed", {"error": "no id"})`, `{"error": "no id"}`
    fn tells(&self, node: Node<'t>) -> bool {
        let node = match (node.kind(), named_children(node).as_slice()) {
            ("await", [inner]) => *inner,
            _ => node,
        };
        match node.kind() {
            "call" => {
                let called = node.child_by_field_name("function");
                let called = called.map_or("", |f| self.text(f));
                let given = node.child_by_field_name("arguments");
                is_log(called)
                    || called == "print"
                    || tells_what_is_wrong(given.map_or("", |given| self.text(given)))
            }
            "dictionary" | "tuple" | "expression_list" => {
                let has_a_call = descendants(node).iter().any(|node| node.kind() == "call");
                !has_a_call && tells_what_is_wrong(self.text(node))
            }
            _ => false,
        }
    }

    fn does_nothing(&self, line: Node<'t>, names: &HashSet<&str>) -> bool {
        let gets_it = |node: Node<'t>| {
            descendants(node).into_iter().any(|call| {
                let called = call.child_by_field_name("function");
                let called = called.filter(|_| call.kind() == "call");
                called.is_some_and(|called| {
                    let method = called.child_by_field_name("attribute");
                    let is_read = method.is_some_and(|m| self.text(m) == "get")
                        || matches!(self.text(called), "isinstance" | "json.loads" | "len");
                    !is_read && self.names_in(call).any(|name| names.contains(name))
                })
            })
        };
        match line.kind() {
            "comment" | "pass_statement" | "global_statement" => true,
            "expression_statement" => named_children(line).into_iter().all(|what| {
                let called = what.child_by_field_name("function");
                let called = called.map_or("", |f| self.text(f));
                match what.kind() {
                    "string" => true,
                    "call" => is_log(called) || called == "print",
                    "assignment" => {
                        let left = what.child_by_field_name("left");
                        left.is_some_and(|left| left.kind() == "identifier") && !gets_it(what)
                    }
                    _ => false,
                }
            }),
            "if_statement" => {
                let condition = line.child_by_field_name("condition");
                condition.is_some_and(|condition| !gets_it(condition)) && self.only_leaves(line)
            }
            "return_statement" => named_children(line).into_iter().all(is_plain),
            _ => false,
        }
    }

    fn names_in(&self, node: Node<'t>) -> impl Iterator<Item = &'t str> + use<'_, 't> {
        let all = descendants(node).into_iter();
        let all = all.filter(|node| node.kind() == "identifier");
        all.map(|node| self.text(node))
    }
}

fn is_plain(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        "none" | "true" | "false" | "string" | "integer" | "float"
    )
}
