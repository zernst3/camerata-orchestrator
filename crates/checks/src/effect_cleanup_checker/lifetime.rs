//! What the tree shows about who else can stop the work, and about how long it lives. The rule
//! calls work correct that a ref, another effect or a handler stops, and leaves a listener on an
//! object that may go away with the component undecided.

use std::collections::HashSet;

use tree_sitter::Node;

use super::{called_name, declared_in, escapes_as, is_stop_call, subtree};
use crate::arch_checker::ViolationGrade;
use crate::extract::ecma_walk::{is_function_like, named_children, text};

/// Operators that end a stream by themselves.
const ENDING_OPERATORS: &[&str] = &[
    "take",
    "first",
    "last",
    "takeUntil",
    "takeWhile",
    "takeUntilDestroyed",
];

/// Browser objects that live as long as the page.
const PAGE_OBJECTS: &[&str] = &[
    "window",
    "document",
    "globalThis",
    "self",
    "navigator",
    "visualViewport",
    "screen",
    "history",
];

/// The receiver of a member call.
pub(super) fn receiver(call: Node<'_>) -> Option<Node<'_>> {
    call.child_by_field_name("function")?
        .child_by_field_name("object")
}

/// The name a chain of reads and calls starts from (`store` in `store.channel('a').on(f)`).
fn root(mut node: Node<'_>) -> Node<'_> {
    loop {
        let next = match node.kind() {
            "member_expression" | "subscript_expression" => node.child_by_field_name("object"),
            "call_expression" => node.child_by_field_name("function"),
            "non_null_expression" | "parenthesized_expression" => node.named_child(0),
            _ => None,
        };
        match next {
            Some(n) => node = n,
            None => return node,
        }
    }
}

/// A subscription that ends by itself (`source.pipe(take(1))`), or a browser push subscription,
/// which is meant to outlive the page.
pub(super) fn needs_no_stop(receiver: Node<'_>, source: &str) -> bool {
    text(receiver, source).ends_with("pushManager")
        || subtree(receiver).any(|n| {
            n.kind() == "call_expression"
                && called_name(n, source).is_some_and(|name| ENDING_OPERATORS.contains(&name))
        })
}

/// Whether the object a start is called on is itself kept for someone else to stop: a ref, or a
/// local name that the effect stores or passes on.
pub(super) fn receiver_is_handed_off(receiver: Node<'_>, body: Node<'_>, source: &str) -> bool {
    match receiver.kind() {
        "identifier" => {
            let name = text(receiver, source);
            declared_in(body, name, source)
                && subtree(body).any(|n| escapes_as(n, name, body, source))
        }
        "member_expression" => text(receiver, source).ends_with(".current"),
        _ => false,
    }
}

/// Whether the component stops, outside this effect, what `start` registers: the same listener
/// is removed, or the same named object is stopped.
pub(super) fn stopped_outside(start: Node<'_>, callback: Node<'_>, source: &str) -> bool {
    let mut owner = callback;
    let mut current = callback.parent();
    while let Some(n) = current {
        if is_function_like(n) {
            owner = n;
        }
        current = n.parent();
    }
    let is_listener = called_name(start, source) == Some("addEventListener");
    let first_args = |call: Node<'_>| -> Vec<String> {
        call.child_by_field_name("arguments")
            .map(named_children)
            .unwrap_or_default()
            .into_iter()
            .take(2)
            .map(|a| text(a, source).to_string())
            .collect()
    };
    let registered = first_args(start);
    let object = receiver(start)
        .filter(|r| r.kind() == "identifier")
        .map(|r| text(r, source));
    subtree(owner)
        .filter(|n| n.start_byte() < callback.start_byte() || n.end_byte() > callback.end_byte())
        .filter(|n| is_stop_call(*n, source))
        .any(|stop| {
            if is_listener {
                return called_name(stop, source) == Some("removeEventListener")
                    && registered.len() == 2
                    && first_args(stop) == registered;
            }
            object.is_some_and(|name| {
                receiver(stop).is_some_and(|r| text(root(r), source) == name)
                    || first_args(stop).iter().any(|a| a == name)
            })
        })
}

/// What the options of an `addEventListener` call say.
pub(super) enum Options {
    /// Nothing that stops the listener.
    Plain,
    /// `once: true`, or a signal that someone outside the effect may abort.
    Stops,
    /// A value whose content is not seen here.
    Unseen,
}

pub(super) fn listener_options(call: Node<'_>, body: Node<'_>, source: &str) -> Options {
    let args = call
        .child_by_field_name("arguments")
        .map(named_children)
        .unwrap_or_default();
    let Some(options) = args.get(2) else {
        return Options::Plain;
    };
    match options.kind() {
        "true" | "false" => return Options::Plain,
        "object" => {}
        _ => return Options::Unseen,
    }
    for member in named_children(*options) {
        let (key, value) = match member.kind() {
            "pair" => (
                member.child_by_field_name("key"),
                member.child_by_field_name("value"),
            ),
            "shorthand_property_identifier" => (Some(member), Some(member)),
            "spread_element" => return Options::Unseen,
            _ => continue,
        };
        let (Some(key), Some(value)) = (key, value) else {
            continue;
        };
        match text(key, source) {
            "once" if text(value, source) == "true" => return Options::Stops,
            "signal" if !controller_stays_here(value, body, source) => return Options::Stops,
            _ => {}
        }
    }
    Options::Plain
}

/// Whether a signal comes from a controller that the effect made and gave to nobody. The caller
/// has seen that the effect aborts nothing, so then nothing ever does.
fn controller_stays_here(signal: Node<'_>, body: Node<'_>, source: &str) -> bool {
    let mut name = text(root(signal), source).to_string();
    // `const c = new AbortController(); const s = c.signal;` is two steps.
    for _ in 0..3 {
        let declared = subtree(body).find_map(|n| {
            let pattern = n.child_by_field_name("name")?;
            let value = n.child_by_field_name("value")?;
            let binds = n.kind() == "variable_declarator"
                && subtree(pattern).any(|p| {
                    matches!(
                        p.kind(),
                        "identifier" | "shorthand_property_identifier_pattern"
                    ) && text(p, source) == name
                });
            binds.then_some(value)
        });
        let Some(value) = declared else {
            return false;
        };
        if value.kind() == "new_expression" {
            return value
                .child_by_field_name("constructor")
                .is_some_and(|c| text(c, source) == "AbortController")
                && !subtree(body).any(|n| escapes_as(n, &name, body, source));
        }
        name = text(root(value), source).to_string();
    }
    false
}

/// A listener on an object that lives longer than the component is a defect. For any other
/// object (an element, a prop) nothing here shows how long it lives.
pub(super) fn listener_grade(
    receiver: Option<Node<'_>>,
    body: Node<'_>,
    module_names: &HashSet<String>,
    source: &str,
) -> ViolationGrade {
    let Some(receiver) = receiver else {
        return ViolationGrade::Defect;
    };
    let outlives = |node: Node<'_>| {
        let start = root(node);
        let name = text(start, source);
        if start.kind() != "identifier" {
            return false;
        }
        let through_call = subtree(node)
            .any(|n| n.kind() == "call_expression" && called_name(n, source) != Some("matchMedia"));
        !through_call
            && (PAGE_OBJECTS.contains(&name)
                || name == "matchMedia"
                || (module_names.contains(name) && !text(node, source).contains(".current")))
    };
    let initial = subtree(body).find_map(|n| {
        let name = n.child_by_field_name("name")?;
        (n.kind() == "variable_declarator" && text(name, source) == text(receiver, source))
            .then(|| n.child_by_field_name("value"))
            .flatten()
    });
    if outlives(initial.unwrap_or(receiver)) {
        ViolationGrade::Defect
    } else {
        ViolationGrade::Review
    }
}

/// A `subscribe` call is a subscription when it gets a function, or nothing at all (a channel).
/// With any other argument it may be a request (`api.subscribe(email)`).
pub(super) fn subscribe_grade(call: Node<'_>, source: &str) -> ViolationGrade {
    let args = call
        .child_by_field_name("arguments")
        .map(named_children)
        .unwrap_or_default();
    let mut top = call;
    while let Some(parent) = top.parent() {
        top = parent;
    }
    let names_a_function = |name: &str| {
        subtree(top).any(|n| {
            let named = n
                .child_by_field_name("name")
                .is_some_and(|d| text(d, source) == name);
            named
                && match n.kind() {
                    "function_declaration" => true,
                    "variable_declarator" => n.child_by_field_name("value").is_some_and(|v| {
                        is_function_like(v) || text(v, source).contains("useCallback(")
                    }),
                    _ => false,
                }
        })
    };
    let takes_a_function = args.iter().any(|a| {
        is_function_like(*a) || (a.kind() == "identifier" && names_a_function(text(*a, source)))
    });
    if args.is_empty() || takes_a_function {
        ViolationGrade::Defect
    } else {
        ViolationGrade::Review
    }
}
