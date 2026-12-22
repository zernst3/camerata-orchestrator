//! Double negatives in conditional expressions: `!notReady ? a : b`, whose condition negates a
//! name that is itself a negation. It says the same as `notReady ? b : a`.
//!
//! STYLE-NEEDLESS-COMPLEXITY-1 calls a single negated condition correct (`!user ? <Login /> :
//! <Dashboard />`), on one line or several, so `!` in front of any other name is never reported.
//! Only a one-line conditional is read, whose test is `!` applied to a name, a member access or a
//! call; whose branches are not conditionals and not both boolean literals; and which is not
//! itself a branch of a conditional chain. A name the file does not declare itself (a member, a
//! destructured prop, an import) may belong to a library: it is held for review, and the ones
//! known from the platform or imported from a package are left alone.

use tree_sitter::{Node, Tree};

use super::RULE_NEEDLESS_COMPLEXITY;
use crate::arch_checker::{ArchViolation, ViolationGrade, SEVERITY_MEDIUM};
use crate::clone_rules::split_words;
use crate::extract::ecma_walk::{descendants, import_bindings, is_binding_position, line, text};

/// A conditional shown in a message is at most this long; a longer one is described instead.
const MAX_SHOWN: usize = 100;

/// Words that may stand before the negation in a name: `isNotReady`, `has_no_orders`.
const LEADING_AUXILIARIES: &[&str] = &[
    "is", "are", "was", "were", "has", "have", "had", "should", "can", "could", "does", "do",
    "did", "will", "must", "be",
];

/// Words that make a name a negation when they come first.
const NEGATIONS: &[&str] = &[
    "not", "no", "never", "without", "cannot", "cant", "isnt", "arent", "hasnt", "doesnt", "dont",
    "wont",
];

/// Negative names of the HTML platform, of common component libraries and of frameworks (`noWrap`
/// in MUI, `notFound` in Next.js). The project didn't choose them.
const PLATFORM_NAMES: &[&str] = &[
    "noValidate",
    "formNoValidate",
    "noModule",
    "noResize",
    "noShade",
    "noHref",
    "noWrap",
    "noSsr",
    "noStore",
    "noCache",
    "noEmit",
    "notFound",
    "isNotFound",
];

/// Whether the name is itself a negation: `notReady`, `isNotReady`, `hasNoOrders`. A name with a
/// negative prefix or meaning (`disabled`, `isInvalid`, `hidden`) is not one.
fn is_negation(name: &str) -> bool {
    let words = split_words(name);
    let rest = match words.first() {
        Some(first) if LEADING_AUXILIARIES.contains(&first.as_str()) => &words[1..],
        _ => &words[..],
    };
    // `noOfItems` is a number of items.
    rest.len() > 1 && NEGATIONS.contains(&rest[0].as_str()) && rest[1] != "of"
}

/// Who chose the name the condition negates.
enum Owner {
    /// The file declares it: a variable, a function or a parameter of its own.
    File,
    /// A package it is imported from.
    Package,
    /// A member, a destructured value, an import from another file or a global.
    Unknown,
}

fn owner(callee_or_name: Node<'_>, name: &str, source: &str, tree: &Tree) -> Owner {
    if callee_or_name.kind() != "identifier" {
        return Owner::Unknown;
    }
    if let Some(import) = import_bindings(tree, source).get(name) {
        let local = ["./", "../", "@/", "~/", "#"]
            .iter()
            .any(|p| import.specifier.starts_with(p));
        return if local {
            Owner::Unknown
        } else {
            Owner::Package
        };
    }
    let declared = descendants(tree.root_node())
        .into_iter()
        .any(|n| n.kind() == "identifier" && text(n, source) == name && is_binding_position(n));
    if declared {
        Owner::File
    } else {
        Owner::Unknown
    }
}

pub(super) fn check(path: &str, source: &str, tree: &Tree) -> Vec<ArchViolation> {
    descendants(tree.root_node())
        .into_iter()
        .filter(|n| n.kind() == "ternary_expression")
        .filter_map(|n| double_negative(path, source, tree, n))
        .collect()
}

fn double_negative(path: &str, source: &str, tree: &Tree, node: Node<'_>) -> Option<ArchViolation> {
    let condition = node.child_by_field_name("condition")?;
    let consequence = node.child_by_field_name("consequence")?;
    let alternative = node.child_by_field_name("alternative")?;
    if condition.kind() != "unary_expression"
        || condition
            .child_by_field_name("operator")
            .is_none_or(|o| text(o, source) != "!")
    {
        return None;
    }
    let operand = condition.child_by_field_name("argument")?;
    let named = match operand.kind() {
        "call_expression" => operand.child_by_field_name("function")?,
        _ => operand,
    };
    let name = match named.kind() {
        "identifier" => text(named, source),
        "member_expression" => text(named.child_by_field_name("property")?, source),
        _ => return None,
    };
    if !is_negation(name) || PLATFORM_NAMES.contains(&name) {
        return None;
    }
    if [consequence, alternative]
        .iter()
        .any(|b| unparenthesized(*b).kind() == "ternary_expression")
        || (is_bool(consequence) && is_bool(alternative))
        || in_chain(node)
        || node.start_position().row != node.end_position().row
    {
        return None;
    }

    let whole = text(node, source);
    let swapped = format!(
        "{} ? {} : {}",
        text(operand, source),
        text(alternative, source),
        text(consequence, source)
    );
    let grade = match owner(named, name, source, tree) {
        Owner::File => ViolationGrade::Defect,
        Owner::Package => return None,
        Owner::Unknown => ViolationGrade::Review,
    };
    let example = if whole.len() <= MAX_SHOWN && swapped.len() <= MAX_SHOWN {
        format!("`{whole}` is `{swapped}` with a double negative in its condition")
    } else {
        format!(
            "This conditional on `!{}` has a double negative in its condition",
            text(operand, source)
        )
    };
    let message = format!(
        "{example}: `{name}` is already a negation. A reader has to undo both to see which branch \
         runs. The code behaves the same either way. Give the value a positive name, or drop the \
         `!` and swap the two branches."
    );
    Some(ArchViolation {
        grade,
        rule_id: RULE_NEEDLESS_COMPLEXITY.to_string(),
        file: path.to_string(),
        line: line(node),
        object: Some(text(operand, source).to_string()),
        message,
        // The corpus rule's `max_severity = "low"` clamps this at report time; the checker
        // contract forbids emitting `low` directly.
        severity: SEVERITY_MEDIUM,
    })
}

/// The expression inside any number of parentheses.
fn unparenthesized(node: Node<'_>) -> Node<'_> {
    let mut current = node;
    while current.kind() == "parenthesized_expression" {
        match current.named_child(0) {
            Some(inner) => current = inner,
            None => break,
        }
    }
    current
}

fn is_bool(node: Node<'_>) -> bool {
    matches!(node.kind(), "true" | "false")
}

/// Whether the conditional is a branch of another conditional (through parentheses).
fn in_chain(node: Node<'_>) -> bool {
    let mut current = node;
    while let Some(parent) = current.parent() {
        match parent.kind() {
            "parenthesized_expression" => current = parent,
            "ternary_expression" => return true,
            _ => return false,
        }
    }
    false
}
