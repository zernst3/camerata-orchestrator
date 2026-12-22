//! Rows about one call (a shell command, a log line, a redirect, a hash, a deserializer, a TLS
//! switch) against the texts of the security rules.
//!
//! Like the SQL reader, a row is dropped only on a shown reason: the command is a constant, the
//! logged value is a count, the switch stands in the branch for development.

use tree_sitter::Node;

use super::sql::{Scope, DEPTH};
use super::{ancestors, collect, first_line, last_line, last_part, named_children, words, Fit};

/// The calls (and `new X(...)`) whose lines hold `line` and whose full name `wanted` accepts.
fn calls_at<'a>(
    scope: &Scope<'a, '_>,
    line: usize,
    wanted: &dyn Fn(&str) -> bool,
) -> Vec<Node<'a>> {
    collect(scope.root, &|n| {
        matches!(n.kind(), "call" | "call_expression" | "new_expression")
            && first_line(n) <= line
            && line <= last_line(n)
            && wanted(call_name(scope, n))
    })
}

fn call_name<'s>(scope: &Scope<'_, 's>, call: Node) -> &'s str {
    call.child_by_field_name("function")
        .or_else(|| call.child_by_field_name("constructor"))
        .map_or("", |n| scope.file.text(n))
}

/// The value of a keyword argument (`shell=True`) of a Python call.
fn keyword<'a>(scope: &Scope<'a, '_>, call: Node<'a>, name: &str) -> Option<Node<'a>> {
    named_children(call.child_by_field_name("arguments")?)
        .into_iter()
        .find(|n| {
            n.kind() == "keyword_argument"
                && n.child_by_field_name("name")
                    .is_some_and(|k| scope.file.text(k) == name)
        })?
        .child_by_field_name("value")
}

/// The enclosing function's text. At the top level it is the statement's: the file holds other
/// code beside it.
fn around<'s>(scope: &Scope<'_, 's>, node: Node) -> &'s str {
    let function = ancestors(node).find(|n| {
        n.kind().contains("function") && !n.kind().ends_with("type")
            || n.kind() == "method_definition"
    });
    let statement = || {
        ancestors(node)
            .take_while(|n| n.parent().is_some())
            .last()
            .unwrap_or(node)
    };
    scope.file.text(function.unwrap_or_else(statement))
}

// ── SEC-NO-COMMAND-INJECTION-1 ───────────────────────────────────────────────

const COMMAND_OPEN: &str = "the file does not show where the value in the command comes from";

pub(super) fn command(scope: &Scope, line: usize) -> Fit {
    const RUNNERS: &[&str] = &[
        "exec",
        "execSync",
        "eval",
        "Function",
        "run",
        "call",
        "Popen",
        "popen",
        "check_output",
        "check_call",
        "getoutput",
        "getstatusoutput",
        "system",
        "spawn",
        "spawnSync",
    ];
    // Values in a build script come from the repository or the person who runs it.
    let in_script = scope
        .file
        .path
        .split('/')
        .rev()
        .skip(1)
        .any(|s| matches!(s, "scripts" | "script" | "bin" | "tools" | "build" | "ci"));
    let calls = calls_at(scope, line, &|name| RUNNERS.contains(&last_part(name)));
    Fit::heaviest(calls.into_iter().filter_map(|call| {
        let command = scope.call_values(call).into_iter().next()?;
        let open: Vec<Node> = scope
            .pieces(command)
            .into_iter()
            .filter(|p| !scope.is_safe(*p, DEPTH))
            .collect();
        Some(if open.is_empty() || is_quoted(scope, command, &open) {
            Fit::Correct("every part of the command is fixed, a number or quoted for the shell")
        } else if in_script {
            Fit::Unclear("a script; its values may come only from the person who runs it")
        } else if open
            .iter()
            .any(|p| scope.reads_outside(*p, scope.function_of(call)))
        {
            Fit::Fault
        } else {
            Fit::Unclear(COMMAND_OPEN)
        })
    }))
    .unwrap_or(Fit::Fault)
}

/// Every open piece goes through `shlex.quote`, and the fixed text sets no quotes of its own:
/// inside `'...'` the quoted value would step out again.
fn is_quoted<'a>(scope: &Scope<'a, '_>, command: Node<'a>, open: &[Node<'a>]) -> bool {
    let quotes = |n: Node<'a>| {
        matches!(n.kind(), "call" | "call_expression")
            && matches!(call_name(scope, n), "shlex.quote" | "pipes.quote")
    };
    let all_quoted = open.iter().all(|piece| {
        quotes(*piece)
            || (piece.kind() == "identifier"
                && scope
                    .values_of(scope.file.text(*piece))
                    .is_some_and(|v| !v.is_empty() && v.iter().all(|n| quotes(*n))))
    });
    let sets_quotes = collect(command, &|n| n.kind() == "string_content")
        .iter()
        .any(|n| scope.file.text(*n).contains(['\'', '"', '`']));
    all_quoted && !sets_quotes
}

// ── rows without a rule of their own ─────────────────────────────────────────

/// MD5 and SHA-1 are wrong for a password or a signature and fine for a cache key.
pub(super) fn weak_hash(scope: &Scope, line: usize) -> Fit {
    let calls = calls_at(scope, line, &|name| {
        matches!(last_part(name), "md5" | "sha1" | "createHash" | "new")
    });
    let Some(call) = calls.last().copied() else {
        return Fit::Fault;
    };
    if keyword(scope, call, "usedforsecurity").is_some_and(|v| scope.file.text(v) == "False") {
        return Fit::Correct("the call says that the hash protects nothing");
    }
    let statement = ancestors(call)
        .find(|n| n.kind().ends_with("statement") || n.kind().ends_with("declaration"))
        .unwrap_or(call);
    let said = words(scope.file.text(statement));
    let holds = |wanted: &[&str]| said.iter().any(|w| wanted.iter().any(|x| w.contains(x)));
    if holds(&[
        "passw",
        "pwd",
        "secret",
        "token",
        "signature",
        "hmac",
        "apikey",
    ]) {
        Fit::Fault
    } else if holds(&[
        "etag",
        "cache",
        "checksum",
        "fingerprint",
        "gravatar",
        "dedup",
        "filename",
    ]) {
        Fit::Correct("the hash names a cached or stored thing and protects nothing")
    } else {
        Fit::Unclear("what the hash protects is not shown")
    }
}

/// `open(path)` is how a file is read. Only a path from a request says something.
pub(super) fn file_path(scope: &Scope, line: usize) -> Fit {
    let calls = calls_at(scope, line, &|name| last_part(name) == "open");
    Fit::heaviest(calls.into_iter().filter_map(|call| {
        let path = scope.call_values(call).into_iter().next()?;
        Some(
            if !scope.is_safe(path, DEPTH) && scope.reads_outside(path, scope.function_of(call)) {
                Fit::Fault
            } else {
                Fit::Correct("the path does not come from a request")
            },
        )
    }))
    .unwrap_or(Fit::Fault)
}

// ── SEC-NO-SENSITIVE-DATA-IN-LOGS-1 ──────────────────────────────────────────

/// Kept as reported unless every name with a word like `token` in the call is shown to hold
/// something else.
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
    let Some(call) = calls.first().copied() else {
        return Fit::Fault;
    };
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
        ) && names_something_secret(scope.file.text(n))
    });
    if !names.is_empty() && names.iter().all(|n| shows_no_secret(scope, *n, args)) {
        return Fit::Correct("the logged names are counts, limits, lengths or yes-or-no answers and not the secret itself");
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

/// `total_tokens`, `hasSession`, `cookieConsent`, `len(password)`, `token[:4]`, `!!token`.
fn shows_no_secret(scope: &Scope, name: Node, args: Node) -> bool {
    if is_about_a_secret(scope.file.text(name)) {
        return true;
    }
    ancestors(name)
        .take_while(|n| n.id() != args.id())
        .any(|up| match up.kind() {
            // Only the value itself is measured or masked: in `f(token, len(token))` the first
            // one is not.
            "call" | "call_expression" => {
                let called = call_name(scope, up);
                matches!(
                    last_part(called).to_ascii_lowercase().as_str(),
                    "len" | "bool" | "boolean" | "type" | "redact" | "mask"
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
    let parts: Vec<String> = parts.iter().map(|p| p.to_ascii_lowercase()).collect();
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

// ── SEC-NO-OPEN-REDIRECT-1 ───────────────────────────────────────────────────

pub(super) fn redirect(scope: &Scope, line: usize) -> Fit {
    let calls = calls_at(scope, line, &|name| {
        let last = last_part(name).to_ascii_lowercase();
        last.contains("redirect") || matches!(last.as_str(), "assign" | "replace" | "push")
    });
    Fit::heaviest(calls.into_iter().filter_map(|call| {
        let target = scope
            .call_values(call)
            .into_iter()
            .find(|n| !matches!(n.kind(), "number" | "integer"))?;
        let checked = around(scope, call);
        Some(if stays_on_a_fixed_page(scope, target) {
            Fit::Correct("the target stays on a fixed page of the app")
        } else if [
            ".origin ===",
            ".origin !==",
            ".origin ==",
            "url_has_allowed_host_and_scheme(",
            ".includes(",
            " not in ",
        ]
        .iter()
        .any(|c| checked.contains(c))
        {
            Fit::Unclear("a check stands in the function; whether it holds back a foreign address is for a reader")
        } else {
            Fit::Fault
        })
    }))
    .unwrap_or(Fit::Fault)
}

/// The target begins with a fixed path (`/login?next=`) or a whole fixed host
/// (`https://app.example.com/`), so nothing behind it can lead to another site.
fn stays_on_a_fixed_page<'a>(scope: &Scope<'a, '_>, target: Node<'a>) -> bool {
    if scope.is_safe(target, DEPTH) {
        return true;
    }
    let mut first = target;
    while matches!(first.kind(), "binary_expression" | "binary_operator") {
        match first.child_by_field_name("left") {
            Some(left) => first = left,
            None => return false,
        }
    }
    if !matches!(first.kind(), "string" | "template_string") {
        return false;
    }
    // The first part of the text has to be fixed: `${next}/x` begins with the value.
    let Some(start) = named_children(first)
        .into_iter()
        .find(|n| n.kind() != "string_start")
        .filter(|n| matches!(n.kind(), "string_fragment" | "string_content"))
    else {
        return false;
    };
    let start = scope.file.text(start);
    let after_host = start
        .strip_prefix("https://")
        .and_then(|rest| rest.split_once('/'))
        .is_some_and(|(host, _)| !host.is_empty() && !host.contains(['{', '%', '@']));
    let path = start
        .strip_prefix('/')
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_'));
    after_host || path
}

// ── SEC-NO-UNSAFE-DESERIALIZATION-1 ──────────────────────────────────────────

const WRITER_OPEN: &str = "who can write the loaded data is not shown";

pub(super) fn deserialize(scope: &Scope, line: usize) -> Fit {
    if only_in_words(
        scope,
        line,
        &["load", "unserialize", "Formatter", "Serializer"],
    ) {
        return Fit::Correct("the call stands in a comment or a text");
    }
    let calls = calls_at(scope, line, &|name| {
        matches!(
            last_part(name),
            "load" | "loads" | "unsafe_load" | "restore" | "unserialize"
        )
    });
    Fit::heaviest(calls.into_iter().filter_map(|call| {
        let name = call_name(scope, call);
        let is_yaml = name.starts_with("yaml.");
        if !scope.python {
            // js-yaml: `load` can't make functions from version 4 on.
            return Some(if is_yaml {
                Fit::Unclear(
                    "js-yaml's load is safe from version 4 on; the version is not shown here",
                )
            } else {
                Fit::Fault
            });
        }
        let args = scope.call_values(call);
        let data = args.first().copied()?;
        if is_yaml && last_part(name) == "load" {
            let loader = keyword(scope, call, "Loader").or_else(|| args.get(1).copied());
            if loader.is_some_and(|l| {
                matches!(
                    last_part(scope.file.text(l)),
                    "SafeLoader" | "CSafeLoader" | "BaseLoader" | "CBaseLoader"
                )
            }) {
                return Some(Fit::Correct("the loader builds plain values only"));
            }
        }
        if comes_from_outside(scope, data, call) {
            return Some(Fit::Fault);
        }
        Some(if is_yaml && reads_repo_file(scope, data, call) {
            Fit::Correct("the file is a fixed one of the project")
        } else {
            Fit::Unclear(WRITER_OPEN)
        })
    }))
    .unwrap_or(Fit::Fault)
}

/// A request, a download, a queue or a cache that others share.
fn comes_from_outside<'a>(scope: &Scope<'a, '_>, data: Node<'a>, call: Node<'a>) -> bool {
    const SOURCES: &[&str] = &[
        "requests",
        "httpx",
        "urllib",
        "urlopen",
        "upload",
        "uploaded",
        "uploadfile",
        "cookie",
        "message",
        "payload",
        "socket",
        "recv",
        "b64decode",
        "redis",
        "consumer",
        "kafka",
        "sqs",
        "s3",
        "boto3",
    ];
    scope.reads_outside(data, scope.function_of(call))
        || words(around(scope, call))
            .iter()
            .any(|w| SOURCES.contains(&w.as_str()))
}

/// `yaml.load(open("config.yml"))` and `with open("config.yml") as f: yaml.load(f)`: a file named
/// in the code by a path inside the repository.
fn reads_repo_file<'a>(scope: &Scope<'a, '_>, data: Node<'a>, call: Node<'a>) -> bool {
    let is_repo_open = |n: Node<'a>| {
        n.kind() == "call"
            && call_name(scope, n) == "open"
            && scope.call_values(n).first().is_some_and(|p| {
                let path = scope.file.text(*p).trim_matches(['"', '\'']);
                p.kind() == "string"
                    && !path.starts_with(['/', '~', 'f'])
                    && !path.contains("..")
                    && !["upload", "tmp", "incoming"]
                        .iter()
                        .any(|w| path.contains(w))
                    && !path.contains(['{', ':'])
            })
    };
    if is_repo_open(data) {
        return true;
    }
    let name = scope.file.text(data);
    data.kind() == "identifier"
        && ancestors(call)
            .find(|n| {
                n.kind() == "with_statement"
                    && collect(*n, &|t| {
                        t.kind() == "as_pattern_target" && scope.file.text(t) == name
                    })
                    .len()
                        == 1
            })
            .is_some_and(|with| {
                collect(with, &|n| n.kind() == "as_pattern")
                    .into_iter()
                    .any(|p| {
                        let parts = named_children(p);
                        parts.first().is_some_and(|n| is_repo_open(*n))
                            && parts.last().is_some_and(|n| scope.file.text(*n) == name)
                    })
            })
}

/// Whether every one of `marks` on the line stands in a comment.
fn only_in_words(scope: &Scope, line: usize, marks: &[&str]) -> bool {
    let text = scope.file.line_text(line);
    let comments: Vec<Node> = collect(scope.root, &|n| {
        n.kind() == "comment" && first_line(n) <= line && line <= last_line(n)
    });
    if comments.is_empty() {
        return false;
    }
    let line_start: usize = scope
        .file
        .source
        .split_inclusive('\n')
        .take(line.saturating_sub(1))
        .map(str::len)
        .sum();
    marks.iter().all(|mark| {
        text.match_indices(mark).all(|(at, _)| {
            let at = line_start + at;
            comments
                .iter()
                .any(|c| c.start_byte() <= at && at < c.end_byte())
        })
    })
}

// ── SEC-NO-DISABLED-TLS-1 ────────────────────────────────────────────────────

pub(super) fn tls_off(scope: &Scope, line: usize) -> Fit {
    if only_in_words(
        scope,
        line,
        &[
            "verify",
            "rejectUnauthorized",
            "NODE_TLS_REJECT_UNAUTHORIZED",
        ],
    ) {
        return Fit::Correct("the setting stands in a comment or a text");
    }
    let switches: Vec<Node> = collect(scope.root, &|n| {
        let named = |field: &str, name: &str| {
            n.child_by_field_name(field)
                .is_some_and(|k| last_part(scope.file.text(k)).trim_matches(['"', '\'']) == name)
        };
        first_line(n) <= line
            && line <= last_line(n)
            && match n.kind() {
                "pair" => named("key", "rejectUnauthorized"),
                "keyword_argument" => named("name", "verify"),
                "assignment" => named("left", "verify"),
                "assignment_expression" => named("left", "NODE_TLS_REJECT_UNAUTHORIZED"),
                _ => false,
            }
    });
    Fit::heaviest(switches.into_iter().map(|switch| {
        if in_development_branch(scope, switch) || is_local_call(scope, switch) {
            return Fit::Correct("the check is off in development or for the own machine only");
        }
        if switch.kind() == "pair" && is_server_option(scope, switch) {
            return Fit::Correct(
                "the option belongs to a server that asks clients for certificates",
            );
        }
        if switch.kind() == "keyword_argument" && !is_http_call(scope, switch) {
            return Fit::Unclear("whether the call opens a connection is not shown");
        }
        let code = around(scope, switch);
        if [
            "getPeerCertificate",
            "getpeercert",
            "fingerprint",
            "checkServerIdentity",
        ]
        .iter()
        .any(|w| code.contains(w))
        {
            return Fit::Unclear(
                "the function reads the certificate itself; what it accepts is for a reader",
            );
        }
        Fit::Fault
    }))
    .unwrap_or(Fit::Fault)
}

/// `requestCert: true` beside it, or the options of a server: it is about the clients.
fn is_server_option(scope: &Scope, switch: Node) -> bool {
    let Some(options) = switch.parent() else {
        return false;
    };
    named_children(options).into_iter().any(|pair| {
        scope.file.text(pair).split_whitespace().collect::<String>() == "requestCert:true"
    }) || options
        .parent()
        .and_then(|args| args.parent())
        .is_some_and(|call| {
            matches!(call.kind(), "call_expression" | "new_expression")
                && matches!(
                    last_part(call_name(scope, call)),
                    "createServer" | "createSecureServer" | "Server"
                )
        })
}

fn is_http_call(scope: &Scope, switch: Node) -> bool {
    ancestors(switch)
        .find(|n| n.kind() == "call")
        .is_some_and(|call| {
            matches!(
                last_part(call_name(scope, call)),
                "get"
                    | "post"
                    | "put"
                    | "patch"
                    | "delete"
                    | "head"
                    | "options"
                    | "request"
                    | "stream"
                    | "send"
                    | "Client"
                    | "AsyncClient"
                    | "Session"
                    | "ClientSession"
                    | "TCPConnector"
                    | "Elasticsearch"
                    | "OpenSearch"
                    | "client"
                    | "resource"
            )
        })
}

/// The call names the developer's own machine in a fixed address.
fn is_local_call(scope: &Scope, switch: Node) -> bool {
    let Some(call) = ancestors(switch)
        .find(|n| matches!(n.kind(), "call" | "call_expression" | "new_expression"))
    else {
        return false;
    };
    // The address is the first argument or has a name; a header may hold a local one too.
    let first = call
        .child_by_field_name("arguments")
        .map(named_children)
        .unwrap_or_default()
        .into_iter()
        .next()
        .filter(|n| matches!(n.kind(), "string" | "template_string"));
    first
        .into_iter()
        .chain(
            ["url", "base_url", "host"]
                .iter()
                .filter_map(|k| keyword(scope, call, k)),
        )
        .any(|address| is_fixed_local_address(scope, address))
}

/// `"https://localhost:8443/x"`, with nothing joined where the host could still grow.
fn is_fixed_local_address(scope: &Scope, address: Node) -> bool {
    let parts = named_children(address);
    let Some(start) = parts
        .iter()
        .find(|n| n.kind() != "string_start")
        .filter(|n| matches!(n.kind(), "string_fragment" | "string_content"))
    else {
        return false;
    };
    let whole = !parts
        .iter()
        .any(|n| matches!(n.kind(), "interpolation" | "template_substitution"));
    let text = scope.file.text(*start);
    ["https://localhost", "https://127.0.0.1", "wss://localhost"]
        .iter()
        .filter_map(|p| text.strip_prefix(p))
        .any(|rest| {
            (rest.is_empty() && whole)
                || rest.starts_with('/')
                || (rest.starts_with(':') && (whole || rest.contains('/')))
        })
}

/// Whether `node` only runs outside production: it stands in the branch of a condition that
/// names development, or in the other branch of one that names production.
fn in_development_branch(scope: &Scope, node: Node) -> bool {
    let mut below = node;
    for up in ancestors(node) {
        let (test, then) = match up.kind() {
            "if_statement" | "ternary_expression" => (
                up.child_by_field_name("condition"),
                up.child_by_field_name("consequence"),
            ),
            // `NODE_ENV === 'development' && {...}`
            "binary_expression" if scope.field(up, "operator") == "&&" => (
                up.child_by_field_name("left"),
                up.child_by_field_name("right"),
            ),
            _ => (None, None),
        };
        if let (Some(test), Some(then)) = (test, then) {
            let text: String = scope
                .file
                .text(test)
                .split_whitespace()
                .collect::<String>()
                .replace('"', "'")
                .trim_matches(['(', ')'])
                .to_string();
            let in_then = then.id() == below.id();
            let is_env = text.starts_with("process.env.NODE_ENV")
                || text.starts_with("import.meta.env.MODE");
            // `a || b` and `a && b` say more than one thing.
            let one_test = !text.contains("||") && !text.contains("&&");
            let development = is_env
                && (text.ends_with("=='development'")
                    || text.ends_with("=='test'")
                    || text.ends_with("!='production'")
                    || text.ends_with("!=='production'"))
                && !text.ends_with("!=='development'")
                && !text.ends_with("!=='test'")
                || matches!(text.as_str(), "import.meta.env.DEV" | "__DEV__");
            let production = is_env && text.ends_with("=='production'") && !text.contains("!=")
                || text == "import.meta.env.PROD";
            if one_test
                && test.id() != below.id()
                && ((in_then && development) || (!in_then && production))
            {
                return true;
            }
        }
        // A function defined in the branch may be called elsewhere, but it exists only there.
        below = up;
    }
    false
}
