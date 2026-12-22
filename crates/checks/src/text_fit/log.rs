//! Log lines against the text of SEC-NO-SENSITIVE-DATA-IN-LOGS-1.

use tree_sitter::Node;

use super::calls::{call_name, calls_at, in_development_branch};
use super::sql::Scope;
use super::{ancestors, collect, last_part, Fit};

/// Kept as reported unless EVERY value in the call is shown to hold no secret. A value that is
/// measured, compared or cut is; one that only has the name of a count is for a reader.
pub(super) fn log_line(scope: &Scope, line: usize) -> Fit {
    let calls = calls_at(scope, line, &|name| {
        matches!(
            last_part(name),
            "print"
                | "log"
                | "debug"
                | "info"
                | "warn"
                | "warning"
                | "error"
                | "exception"
                | "critical"
                | "trace"
                | "fatal"
                | "write"
        )
    });
    Fit::heaviest(calls.into_iter().map(|call| logged(scope, call))).unwrap_or(Fit::Fault)
}

fn logged(scope: &Scope, call: Node) -> Fit {
    let Some(args) = call.child_by_field_name("arguments") else {
        return Fit::Fault;
    };
    if in_development_branch(scope, call) {
        return Fit::Correct("the line runs in development only");
    }
    let names: Vec<Node> = collect(args, &|n| {
        matches!(
            n.kind(),
            "identifier" | "property_identifier" | "shorthand_property_identifier"
        ) || n.kind() == "string"
            && n.parent()
                .is_some_and(|p| matches!(p.kind(), "subscript" | "subscript_expression"))
    });
    let mut by_name = false;
    let mut open = false;
    let mut found = false;
    for name in names {
        let text = scope.file.text(name);
        // What a function returns is logged like any other value: its name is read, too.
        if is_key(name) || is_measured(scope, name, args) {
            found |= names_something_secret(text);
            continue;
        }
        if names_something_secret(text) {
            found = true;
            if is_about_a_secret(text) {
                by_name = true;
            } else {
                open = true;
            }
        } else if may_hold_a_secret(text) {
            open = true;
        } else if !is_holder(name) {
            by_name = true;
        }
    }
    if found && !open {
        return if by_name {
            Fit::Unclear("by their names the logged values are counts, limits or yes-or-no answers; what they hold is not shown")
        } else {
            Fit::Correct("every logged value is measured, compared or cut to a few characters")
        };
    }
    if scope.file.source.trim_start().starts_with("'use client'")
        || scope.file.source.trim_start().starts_with("\"use client\"")
    {
        return Fit::Unclear(
            "a line in the user's own browser; whether a tool collects it is not shown",
        );
    }
    Fit::Fault
}

/// `key` in `key=x` and in `{ key: x }`.
fn is_key(name: Node) -> bool {
    name.parent().is_some_and(|parent| {
        let field = match parent.kind() {
            "keyword_argument" => "name",
            "pair" => "key",
            _ => return false,
        };
        parent.child_by_field_name(field).map(|f| f.id()) == Some(name.id())
    })
}

/// `usage` in `usage.total_tokens`: the field says what is logged.
fn is_holder(name: Node) -> bool {
    name.parent().is_some_and(|p| {
        matches!(p.kind(), "attribute" | "member_expression")
            && p.child_by_field_name("object").map(|o| o.id()) == Some(name.id())
    })
}

/// Names of things that carry whatever was sent or set up.
fn may_hold_a_secret(name: &str) -> bool {
    const HOLDERS: &[&str] = &[
        "req",
        "request",
        "body",
        "headers",
        "header",
        "params",
        "query",
        "env",
        "environ",
        "config",
        "settings",
        "payload",
        "data",
        "form",
        "event",
        "ctx",
        "context",
        "auth",
        "login",
        "credentials",
        "credential",
        "user",
        "account",
        "args",
        "kwargs",
        "props",
        "response",
        "pin",
        "otp",
        "code",
        "key",
    ];
    name_parts(name)
        .iter()
        .any(|p| HOLDERS.contains(&p.as_str()))
}

fn names_something_secret(name: &str) -> bool {
    let plain = plain_name(name);
    [
        "password",
        "passwd",
        "secret",
        "apikey",
        "privatekey",
        "accesstoken",
        "authorization",
        "session",
        "cookie",
        "token",
        "ssn",
        "socialsecurity",
        "creditcard",
        "cardnumber",
        "cvv",
    ]
    .iter()
    .any(|w| plain.contains(w))
}

fn plain_name(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase()
}

/// `len(password)`, `token[:4]`, `!!token`, `token is not None`.
fn is_measured(scope: &Scope, name: Node, args: Node) -> bool {
    ancestors(name)
        .take_while(|n| n.id() != args.id())
        .any(|up| match up.kind() {
            // Only the value itself is measured or masked: in `f(token, len(token))` the first
            // one is not.
            "call" | "call_expression" => {
                let called = call_name(scope, up);
                matches!(
                    last_part(called).to_ascii_lowercase().as_str(),
                    "len" | "bool" | "boolean" | "type"
                ) || is_short_cut(scope, up)
            }
            "unary_expression" | "not_operator" => {
                let text = scope.file.text(up);
                text.starts_with('!') || text.starts_with("not ") || text.starts_with("typeof")
            }
            "member_expression" => scope.field(up, "property") == "length",
            "subscript" => is_short_slice(scope, up),
            "comparison_operator" => true,
            "binary_expression" => matches!(
                scope.field(up, "operator"),
                "===" | "!==" | "==" | "!=" | "<" | ">" | "<=" | ">="
            ),
            _ => false,
        })
}

/// `maxTokens` and `max_tokens` as `max`, `tokens`.
fn name_parts(name: &str) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    for word in name.split('_') {
        let mut current = String::new();
        for c in word.chars() {
            if c.is_ascii_uppercase() && current.chars().any(|p| p.is_ascii_lowercase()) {
                parts.push(std::mem::take(&mut current));
            }
            current.push(c);
        }
        parts.push(current);
    }
    parts.retain(|p| !p.is_empty());
    parts.iter().map(|p| p.to_ascii_lowercase()).collect()
}

/// A name that counts, limits, names or answers yes or no.
fn is_about_a_secret(name: &str) -> bool {
    const FIRST: &[&str] = &[
        "has",
        "is",
        "max",
        "min",
        "num",
        "total",
        "n",
        "count",
        "needs",
        "should",
        "missing",
        "used",
        "remaining",
        "input",
        "output",
        "prompt",
        "completion",
    ];
    const LAST: &[&str] = &[
        "count", "counts", "limit", "budget", "usage", "consent", "sent", "id", "ids", "expires",
        "expiry", "expired", "ttl", "length", "len", "valid", "enabled", "type", "name", "at",
        "size", "status", "found", "missing", "error",
    ];
    let parts = name_parts(name);
    let (Some(first), Some(last)) = (parts.first(), parts.last()) else {
        return false;
    };
    if parts.len() < 2 {
        return false;
    }
    // `session_id` opens the session: an id only names a key or a token.
    let session = parts.iter().any(|p| p == "session" || p == "cookie");
    // `input_tokens` is a count; `input_token` and `prompt_password` are not.
    let counts = parts.iter().any(|p| p == "tokens");
    let first_says = match first.as_str() {
        "input" | "output" | "prompt" | "completion" | "used" | "remaining" | "total" | "n"
        | "num" | "max" | "min" | "count" => counts || last == "sessions" || last == "cookies",
        other => FIRST.contains(&other),
    };
    let last_says = match last.as_str() {
        "id" | "ids" => !session,
        other => LAST.contains(&other),
    };
    first_says || last_says
}

/// `token.slice(0, 4)`, `token.slice(-4)`, `token.substring(0, 6)`.
fn is_short_cut<'a>(scope: &Scope<'a, '_>, call: Node<'a>) -> bool {
    if !matches!(
        last_part(call_name(scope, call)),
        "slice" | "substring" | "substr"
    ) {
        return false;
    }
    let numbers: Option<Vec<i64>> = scope
        .call_values(call)
        .iter()
        .map(|n| scope.file.text(*n).replace(' ', "").parse().ok())
        .collect();
    match numbers.as_deref() {
        Some([last]) => (-8..0).contains(last),
        Some([0, to]) => (1..=8).contains(to),
        _ => false,
    }
}

/// `token[:4]`, `token[-4:]`.
fn is_short_slice(scope: &Scope, subscript: Node) -> bool {
    let text = scope.file.text(subscript);
    let Some(inside) = text
        .rsplit_once('[')
        .and_then(|(_, rest)| rest.strip_suffix(']'))
    else {
        return false;
    };
    let small = |s: &str| {
        s.trim()
            .parse::<i64>()
            .is_ok_and(|n| (1..=8).contains(&n.abs()))
    };
    match inside.split_once(':') {
        Some((from, to)) if from.trim().is_empty() => small(to) && !to.trim().starts_with('-'),
        Some((from, to)) if to.trim().is_empty() => small(from) && from.trim().starts_with('-'),
        _ => false,
    }
}
