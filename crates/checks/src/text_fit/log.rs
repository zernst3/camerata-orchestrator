//! Log lines against the text of SEC-NO-SENSITIVE-DATA-IN-LOGS-1.

use tree_sitter::Node;

use super::calls::{call_name, calls_at, in_development_branch};
use super::sql::Scope;
use super::{ancestors, collect, last_part, Fit};

/// Kept as reported unless EVERY value in the call is known: measured or compared, or by its
/// name a count, an id or a few characters of one key, which is for a reader. A name that says
/// nothing (`dump`, `rows`) keeps the row.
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
            "identifier" | "property_identifier" | "shorthand_property_identifier" | "this"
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
        } else if names_something_secret(text) {
            found = true;
            if is_about_a_secret(text) || is_start_of_a_key(scope, name) {
                by_name = true;
            } else {
                open = true;
            }
        } else if part_taken(name).is_some_and(|part| {
            let part = scope.file.text(part);
            says_what_it_is(part) || is_about_a_secret(part)
        }) {
            // `user` in `user.id`: the part is what is logged, and it is judged itself.
        } else if may_hold_a_secret(text) {
            open = true;
        } else if says_what_it_is(text) {
            by_name = true;
        } else if !only_writes_out(scope, name) {
            open = true;
        }
    }
    if found && !open {
        return if by_name {
            Fit::Unclear("by their names the logged values are counts, ids, yes-or-no answers or the start of a key; what they hold is not shown")
        } else {
            Fit::Correct("every logged value is measured or compared")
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

/// `total_tokens` in `usage.total_tokens`, asked of `usage`.
fn part_taken(name: Node) -> Option<Node> {
    let holder = name
        .parent()
        .filter(|p| matches!(p.kind(), "attribute" | "member_expression"))?;
    (holder.child_by_field_name("object").map(|o| o.id()) == Some(name.id()))
        .then(|| {
            holder
                .child_by_field_name("property")
                .or_else(|| holder.child_by_field_name("attribute"))
        })
        .flatten()
}

/// `slice` in `apiKey.slice(-4)`, `str` in `str(count)`: what goes through it is judged itself.
fn only_writes_out(scope: &Scope, name: Node) -> bool {
    const WRITERS: &[&str] = &[
        "String",
        "int",
        "round",
        "slice",
        "str",
        "substring",
        "toFixed",
        "toLocaleString",
        "toString",
    ];
    let function = name
        .parent()
        .filter(|p| p.kind() == "member_expression")
        .unwrap_or(name);
    WRITERS.contains(&scope.file.text(name))
        && function.parent().is_some_and(|call| {
            call.child_by_field_name("function").map(|f| f.id()) == Some(function.id())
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

/// `len(password)`, `!!token`, `token is not None`.
fn is_measured(scope: &Scope, name: Node, args: Node) -> bool {
    ancestors(name)
        .take_while(|n| n.id() != args.id())
        .any(|up| match up.kind() {
            // Only the value itself is measured or masked: in `f(token, len(token))` the first
            // one is not.
            "call" | "call_expression" => {
                let called = call_name(scope, up);
                matches!(called, "len" | "bool" | "Boolean" | "type")
                    && !scope.is_declared_here(called)
            }
            "unary_expression" | "not_operator" => {
                let text = scope.file.text(up);
                text.starts_with('!') || text.starts_with("not ") || text.starts_with("typeof")
            }
            "member_expression" => scope.field(up, "property") == "length",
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

/// Last words of a name that counts, limits, names or answers yes or no.
const LAST: &[&str] = &[
    "count", "counts", "limit", "budget", "usage", "consent", "sent", "id", "ids", "expires",
    "expiry", "expired", "ttl", "length", "len", "valid", "enabled", "type", "name", "at", "size",
    "status", "found", "missing", "error",
];

/// `user.id`, `status`: nothing is secret in the name, and its last word says what it is.
fn says_what_it_is(name: &str) -> bool {
    name_parts(name)
        .last()
        .is_some_and(|last| LAST.contains(&last.as_str()))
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

/// `apiKey.slice(-4)`, `api_key[:4]`: at most four characters of what is one key or token by its
/// name. Of a password, a card's code or a list the same cut shows too much.
fn is_start_of_a_key(scope: &Scope, name: Node) -> bool {
    let is_key = name_parts(scope.file.text(name))
        .last()
        .is_some_and(|last| matches!(last.as_str(), "key" | "token"));
    let Some(cut) = ancestors(name).find(|n| !matches!(n.kind(), "member_expression")) else {
        return false;
    };
    let text: String = scope.file.text(cut).split_whitespace().collect();
    let whole = match name.parent() {
        // `user.apiKey.slice(...)`
        Some(p) if p.child_by_field_name("property").map(|n| n.id()) == Some(name.id()) => p,
        _ => name,
    };
    let rest = text.strip_prefix(scope.file.text(whole)).unwrap_or("");
    is_key
        && ["1", "2", "3", "4"].iter().any(|n| {
            rest == format!(".slice(0,{n})")
                || rest == format!(".slice(-{n})")
                || rest == format!(".substring(0,{n})")
                || rest == format!("[:{n}]")
                || rest == format!("[-{n}:]")
        })
}
