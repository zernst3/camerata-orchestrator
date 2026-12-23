//! Whether a component keeps a branch for the absence of an optional prop.
//!
//! STYLE-NEEDLESS-COMPLEXITY-1 reports an optional prop every caller supplies only when the
//! component also has a branch that never runs because of it. A plain default (`size ?? 'md'`)
//! is correct, and so is a prop that is only passed on.

use tree_sitter::Node;

use crate::extract::ecma_walk::{
    descendants, has_jsx, is_binding_position, line, named_children, text, unquote,
};

/// The branches of one component for the absence of one prop.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Branches {
    /// The line of a test that only absence answers: `x === undefined`, `x == null`,
    /// `x ?? <None />`.
    pub(super) explicit: Option<usize>,
    /// The line of a test of the value: `!x`, `x ? a : b`, `x && y`. It is a branch for the
    /// absence only when no caller passes a falsy value.
    pub(super) truthiness: Option<usize>,
}

/// Attributes every HTML element takes: a component that wraps one offers them as they are.
const HTML_PASS_THROUGH: &[&str] = &["className", "style", "id", "key", "ref"];

/// The branches of `function` (whose one parameter is `pattern`) for the absence of `member`, or
/// `None` when it has none, names the prop in a way this check does not follow, gives it a
/// default, or takes it as an attribute of the HTML element it wraps.
pub(super) fn branches(
    function: Node<'_>,
    pattern: Node<'_>,
    member: &str,
    source: &str,
) -> Option<Branches> {
    if HTML_PASS_THROUGH.contains(&member) {
        return None;
    }
    let body = function.child_by_field_name("body")?;
    let nodes = descendants(body);
    let is_html_attribute = nodes.iter().any(|n| {
        n.kind() == "jsx_attribute"
            && named_children(*n)
                .first()
                .is_some_and(|name| text(*name, source) == member)
            && n.parent()
                .and_then(|e| e.child_by_field_name("name"))
                .is_some_and(|tag| text(tag, source).starts_with(|c: char| c.is_ascii_lowercase()))
    });
    if is_html_attribute {
        return None;
    }

    // The names the prop goes by: `props` and what is destructured from it, or the binding in
    // the parameter itself.
    let mut locals: Vec<&str> = Vec::new();
    let props = match pattern.kind() {
        "identifier" => Some(text(pattern, source)),
        "object_pattern" => {
            locals.extend(binding_in(pattern, member, source)?);
            None
        }
        _ => return None,
    };
    let mut destructured: Vec<usize> = Vec::new();
    if let Some(props) = props {
        for node in &nodes {
            if node.kind() != "variable_declarator"
                || node
                    .child_by_field_name("value")
                    .is_none_or(|v| text(v, source) != props)
            {
                continue;
            }
            let Some(name) = node.child_by_field_name("name") else {
                continue;
            };
            if name.kind() == "object_pattern" {
                locals.extend(binding_in(name, member, source)?);
                destructured.push(name.id());
            }
        }
    }
    // A second binding of a name in the body hides the prop somewhere: not followed.
    let hidden = nodes.iter().any(|n| {
        is_binding_position(*n)
            && (locals.contains(&text(*n, source)) || Some(text(*n, source)) == props)
            && !enclosing_pattern(*n).is_some_and(|p| destructured.contains(&p.id()))
    });
    if hidden {
        return None;
    }

    let mut out = Branches::default();
    for node in nodes {
        let is_reference = match node.kind() {
            "identifier" => locals.contains(&text(node, source)) && !is_binding_position(node),
            "member_expression" => {
                props.is_some_and(|p| {
                    node.child_by_field_name("object")
                        .is_some_and(|o| text(o, source) == p)
                }) && node
                    .child_by_field_name("property")
                    .is_some_and(|m| text(m, source) == member)
            }
            _ => false,
        };
        if !is_reference {
            continue;
        }
        match test_of(node, source) {
            Some(Test::Explicit) => out.explicit = out.explicit.or(Some(line(node))),
            Some(Test::Truthiness) => out.truthiness = out.truthiness.or(Some(line(node))),
            None => {}
        }
    }
    (out.explicit.is_some() || out.truthiness.is_some()).then_some(out)
}

/// The local name an object pattern gives `member` (none when it is not taken out by name), or
/// `None` when the pattern gives it a default or destructures it further.
fn binding_in<'s>(pattern: Node<'_>, member: &str, source: &'s str) -> Option<Option<&'s str>> {
    for part in named_children(pattern) {
        match part.kind() {
            "shorthand_property_identifier_pattern" if text(part, source) == member => {
                return Some(Some(text(part, source)));
            }
            "object_assignment_pattern"
                if part
                    .child_by_field_name("left")
                    .is_some_and(|l| text(l, source) == member) =>
            {
                return None;
            }
            "pair_pattern"
                if part
                    .child_by_field_name("key")
                    .is_some_and(|k| unquote(text(k, source)) == member) =>
            {
                let value = part.child_by_field_name("value")?;
                return (value.kind() == "identifier").then(|| Some(text(value, source)));
            }
            _ => {}
        }
    }
    Some(None)
}

fn enclosing_pattern(node: Node<'_>) -> Option<Node<'_>> {
    let mut current = node.parent();
    while let Some(n) = current {
        if n.kind() == "object_pattern" {
            return Some(n);
        }
        if !matches!(n.kind(), "pair_pattern" | "object_assignment_pattern") {
            return None;
        }
        current = n.parent();
    }
    None
}

enum Test {
    Explicit,
    Truthiness,
}

/// How the expression around a reference to the prop asks whether it is there.
fn test_of(reference: Node<'_>, source: &str) -> Option<Test> {
    let mut node = reference;
    loop {
        let parent = node.parent()?;
        let is = |field: &str| {
            parent
                .child_by_field_name(field)
                .is_some_and(|f| f.id() == node.id())
        };
        let operator = || {
            parent
                .child_by_field_name("operator")
                .map_or("", |o| text(o, source))
        };
        match parent.kind() {
            "parenthesized_expression" => node = parent,
            "unary_expression" if operator() == "!" => return Some(Test::Truthiness),
            "unary_expression" if operator() == "typeof" => node = parent,
            "ternary_expression" | "if_statement" => {
                return is("condition").then_some(Test::Truthiness)
            }
            "binary_expression" => {
                let other = if is("left") {
                    parent.child_by_field_name("right")?
                } else {
                    parent.child_by_field_name("left")?
                };
                let other_text = unquote(text(other, source));
                return match operator() {
                    "==" | "!=" if matches!(other_text, "undefined" | "null") => {
                        Some(Test::Explicit)
                    }
                    "===" | "!==" if other_text == "undefined" => Some(Test::Explicit),
                    // A plain default (`x ?? 'md'`, `x || DEFAULT`) is correct; markup is a
                    // branch of its own.
                    "??" if is("left") && has_jsx(other) => Some(Test::Explicit),
                    "||" if is("left") && has_jsx(other) => Some(Test::Truthiness),
                    "&&" if is("left") => Some(Test::Truthiness),
                    "&&" | "||" => {
                        node = parent;
                        continue;
                    }
                    _ => None,
                };
            }
            _ => return None,
        }
    }
}
