//! Rows about one call (a shell command, a redirect, a hash, a deserializer, a TLS
//! switch) against the texts of the security rules.
//!
//! Like the SQL reader, code is called correct only on a reason that the file shows whole: every
//! part of the command is a constant, the switch stands in
//! the branch for development. A word in a name or a folder is no reason.

use tree_sitter::Node;

use super::sql::{Scope, DEPTH};
use super::{ancestors, collect, first_line, last_line, last_part, named_children, words, Fit};

/// The calls (and `new X(...)`) whose lines hold `line` and whose full name `wanted` accepts.
pub(super) fn calls_at<'a>(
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

pub(super) fn call_name<'s>(scope: &Scope<'_, 's>, call: Node) -> &'s str {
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

/// The text of the functions around `node`. At the top level it is the statement's: the file
/// holds other code beside it.
fn around<'a, 's>(scope: &Scope<'a, 's>, node: Node<'a>) -> &'s str {
    scope.code_around(node).unwrap_or_else(|| {
        let statement = ancestors(node)
            .take_while(|n| n.parent().is_some())
            .last()
            .unwrap_or(node);
        scope.file.text(statement)
    })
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
    ];
    let calls = calls_at(scope, line, &|name| RUNNERS.contains(&last_part(name)));
    Fit::heaviest(calls.into_iter().map(|call| {
        let Some(read) = parts_read(scope, call) else {
            return Fit::Fault;
        };
        let open: Vec<Node> = read
            .iter()
            .flat_map(|c| scope.pieces(*c))
            .filter(|p| !scope.is_safe(*p, DEPTH) && !is_own_place(scope, *p))
            .collect();
        if open.is_empty() {
            Fit::Correct("every part of the command and its options is fixed or a number")
        } else if is_quoted_for_a_tool(scope, call, &open) {
            Fit::Correct("every open part is one quoted argument of a program that runs none")
        } else if open.iter().any(|p| scope.reads_outside(*p, call)) {
            let only_argv = scope.code_around(call).is_none()
                && open
                    .iter()
                    .all(|p| scope.file.text(*p).starts_with("sys.argv"));
            if only_argv {
                Fit::Unclear("a value of the command line; who runs the script is not shown")
            } else {
                Fit::Fault
            }
        } else {
            Fit::Unclear(COMMAND_OPEN)
        }
    }))
    .unwrap_or(Fit::Fault)
}

/// Options that change neither what runs nor what it reads.
const QUIET_OPTIONS: &[&str] = &[
    "capture_output",
    "check",
    "encoding",
    "errors",
    "maxBuffer",
    "stderr",
    "stdio",
    "stdout",
    "text",
    "timeout",
    "universal_newlines",
    "windowsHide",
];

/// Every argument and option of a call that could decide what runs or what it reads: all but
/// the quiet options and a callback. `None` when they can't be told apart.
fn parts_read<'a>(scope: &Scope<'a, '_>, call: Node<'a>) -> Option<Vec<Node<'a>>> {
    let mut parts = Vec::new();
    for arg in named_children(call.child_by_field_name("arguments")?) {
        match arg.kind() {
            "comment" => {}
            "arrow_function" | "function_expression" if !parts.is_empty() => {}
            "keyword_argument" => {
                if !QUIET_OPTIONS.contains(&scope.field(arg, "name")) {
                    parts.push(arg.child_by_field_name("value")?);
                }
            }
            "object" => {
                for option in named_children(arg) {
                    match option.kind() {
                        "comment" => {}
                        "pair" if QUIET_OPTIONS.contains(&scope.field(option, "key")) => {}
                        "pair" => parts.push(option.child_by_field_name("value")?),
                        // `{ env }`, `{ ...options }`
                        _ => parts.push(option),
                    }
                }
            }
            kind if kind.ends_with("_splat") => return None,
            _ => parts.push(arg),
        }
    }
    (!parts.is_empty()).then_some(parts)
}

/// The environment and the folder that the running program has itself.
fn is_own_place(scope: &Scope, node: Node) -> bool {
    match scope.file.text(node) {
        "process.cwd()" | "__dirname" | "os.getcwd()" => true,
        "process.env" => !scope.is_written_anywhere("process"),
        "os.environ" => !scope.is_written_anywhere("os"),
        _ => false,
    }
}

/// Programs that only read or write the files they are given. None of them has an option that
/// runs something, so an argument stays an argument.
const TOOLS: &[&str] = &[
    "cat",
    "cp",
    "du",
    "ffprobe",
    "grep",
    "head",
    "ls",
    "mkdir",
    "mv",
    "pdfinfo",
    "pdftoppm",
    "pdftotext",
    "rm",
    "stat",
    "tail",
    "touch",
    "wc",
];

fn is_tool(program: &str) -> bool {
    let name = program
        .strip_prefix("/usr/bin/")
        .or_else(|| program.strip_prefix("/bin/"))
        .unwrap_or(program);
    TOOLS.contains(&name)
}

/// `f"grep {shlex.quote(q)} a.txt"`: a known program as the first word, plain fixed text without
/// marks of the shell, and every open part quoted by the platform's own function.
fn is_quoted_for_a_tool<'a>(scope: &Scope<'a, '_>, call: Node<'a>, open: &[Node<'a>]) -> bool {
    if !scope.python || !scope.is_from_module("shlex", "shlex", false) {
        return false;
    }
    let quotes = |n: Node<'a>| n.kind() == "call" && call_name(scope, n) == "shlex.quote";
    let all_quoted = open.iter().all(|piece| {
        quotes(*piece)
            || (piece.kind() == "identifier"
                && scope
                    .values_of(scope.file.text(*piece))
                    .is_some_and(|v| !v.is_empty() && v.iter().all(|n| quotes(*n))))
    });
    let Some(command) = scope.call_values(call).first().copied() else {
        return false;
    };
    // The texts written in the command itself, not those inside a call in it.
    let texts: Vec<Node> = collect(command, &|n| n.kind() == "string_content")
        .into_iter()
        .filter(|n| {
            !ancestors(*n)
                .take_while(|up| up.id() != call.id())
                .any(|up| up.kind() == "call")
        })
        .collect();
    let Some(first) = texts.first() else {
        return false;
    };
    // Nothing stands before the program.
    let quote = scope
        .file
        .source
        .get(command.start_byte()..first.start_byte());
    let program = scope
        .file
        .text(*first)
        .split_once(' ')
        .map_or("", |(program, _)| program);
    all_quoted
        && quote.is_some_and(|q| q.chars().all(|c| matches!(c, '"' | '\'' | 'f' | 'r')))
        && is_tool(program)
        && texts.iter().all(|n| {
            scope
                .file
                .text(*n)
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || " _./-=:,".contains(c))
        })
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
    // The hash may be stored or compared a few lines further down.
    let said = around(scope, call).to_ascii_lowercase();
    let secret = [
        "passw",
        "pwd",
        "secret",
        "token",
        "signature",
        "hmac",
        "apikey",
        "api_key",
        "credential",
        "session",
        "login",
    ]
    .iter()
    .any(|w| said.contains(w))
        || words(&said).iter().any(|w| {
            w.split('_').any(|p| {
                matches!(
                    p,
                    "pin" | "pw" | "otp" | "passcode" | "ssn" | "auth" | "sign"
                )
            })
        });
    if secret {
        Fit::Fault
    } else {
        // `usedforsecurity=False` is what the author says, not what the hash is used for.
        Fit::Unclear("what the hash protects is not shown")
    }
}

/// `open(path)` is how a file is read. Only a path from a request says something.
pub(super) fn file_path(scope: &Scope, line: usize) -> Fit {
    let calls = calls_at(scope, line, &|name| last_part(name) == "open");
    Fit::heaviest(calls.into_iter().filter_map(|call| {
        let path = scope.call_values(call).into_iter().next()?;
        Some(if scope.is_safe(path, DEPTH) {
            Fit::Correct("the path is fixed in the code")
        } else if scope.reads_outside(path, call) {
            Fit::Fault
        } else {
            Fit::Unclear("the file does not show where the path comes from")
        })
    }))
    .unwrap_or(Fit::Fault)
}

// ── SEC-NO-OPEN-REDIRECT-1 ───────────────────────────────────────────────────

pub(super) fn redirect(scope: &Scope, line: usize) -> Fit {
    let calls = calls_at(scope, line, &|name| {
        let last = last_part(name).to_ascii_lowercase();
        last.contains("redirect") || matches!(last.as_str(), "assign" | "replace" | "push")
    });
    Fit::heaviest(calls.into_iter().filter_map(|call| {
        // `redirect(status, target)` and `redirect(target, status)`: every argument has to be
        // harmless, whichever is the target.
        let values = scope.call_values(call);
        if values.is_empty() {
            return None;
        }
        Some(if values.iter().all(|v| stays_on_a_fixed_page(scope, *v)) {
            Fit::Correct("the target stays on a fixed page of the app")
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
        if scope.field(first, "operator") != "+" {
            return false;
        }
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
        &[
            "load",
            "unserialize",
            "Formatter",
            "Serializer",
            "pickle",
            "shelve",
            "marshal",
            "decode",
        ],
    ) {
        return Fit::Correct("the call stands in a comment or a text");
    }
    let calls = calls_at(scope, line, &|name| {
        matches!(
            last_part(name),
            "load" | "loads" | "unsafe_load" | "restore" | "unserialize"
        )
    });
    Fit::heaviest(calls.into_iter().map(|call| {
        let name = call_name(scope, call);
        let is_yaml = name.starts_with("yaml.");
        if !scope.python {
            // js-yaml: `load` can't make functions from version 4 on.
            return if is_yaml {
                Fit::Unclear(
                    "js-yaml's load is safe from version 4 on; the version is not shown here",
                )
            } else {
                Fit::Fault
            };
        }
        let args = scope.call_values(call);
        // `pickle.Unpickler(stream).load()` got its data before.
        let Some(data) = args.first().copied() else {
            return if scope.reads_outside(call, call) {
                Fit::Fault
            } else {
                Fit::Unclear(WRITER_OPEN)
            };
        };
        if is_yaml && last_part(name) == "load" {
            let loader = keyword(scope, call, "Loader").or_else(|| args.get(1).copied());
            if loader.is_some_and(|l| is_safe_loader(scope, l))
                && !["add_constructor", "add_multi_constructor"]
                    .iter()
                    .any(|w| scope.file.source.contains(w))
            {
                return Fit::Correct("the loader builds plain values only");
            }
        }
        let loader = args.iter().skip(1).any(|a| {
            let name = scope.file.text(*a);
            name == "SafeLoader"
                && scope.is_only_imported(name)
                && !scope.is_from_module(name, "yaml", true)
                && !scope.file.source.contains(" as SafeLoader")
        });
        if loader {
            Fit::Unclear("another file's loader of that name; what it builds is not shown")
        } else if comes_from_outside(scope, data, call) {
            Fit::Fault
        } else {
            Fit::Unclear(WRITER_OPEN)
        }
    }))
    .unwrap_or(Fit::Fault)
}

/// `yaml.SafeLoader`, or `SafeLoader` imported from yaml, where the file gives neither name to
/// anything else.
fn is_safe_loader(scope: &Scope, loader: Node) -> bool {
    const SAFE: &[&str] = &["SafeLoader", "CSafeLoader", "BaseLoader", "CBaseLoader"];
    let text = scope.file.text(loader);
    scope.is_from_module("yaml", "yaml", false)
        && match text.strip_prefix("yaml.") {
            Some(name) => SAFE.contains(&name),
            None => SAFE.contains(&text) && scope.is_from_module(text, "yaml", true),
        }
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
    scope.reads_outside(data, call)
        || words(around(scope, call))
            .iter()
            .any(|w| SOURCES.contains(&w.as_str()))
}

/// Whether one of `marks` stands in a comment on the line and none in its code.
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
    let places: Vec<usize> = marks
        .iter()
        .flat_map(|mark| text.match_indices(mark))
        .map(|(at, _)| line_start + at)
        .collect();
    !places.is_empty()
        && places.iter().all(|at| {
            comments
                .iter()
                .any(|c| c.start_byte() <= *at && *at < c.end_byte())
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
            "CERT_",
            "check_hostname",
            "ssl",
            "SSL",
            "nsecure",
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
        if ["getPeerCertificate(", "getpeercert(", "assert_fingerprint"]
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

/// The options of a server, written in the call or under a name that only servers get: the
/// switch is about the clients. `requestCert` alone does not say so, a client can carry it too.
fn is_server_option(scope: &Scope, switch: Node) -> bool {
    const SERVERS: &[&str] = &[
        "createServer",
        "createSecureServer",
        "https.Server",
        "tls.Server",
    ];
    let makes_server = |args: Node| {
        args.kind() == "arguments"
            && args.parent().is_some_and(|call| {
                let name = call_name(scope, call);
                SERVERS.contains(&name) || SERVERS[..2].contains(&last_part(name))
            })
    };
    let Some(options) = switch.parent().filter(|o| o.kind() == "object") else {
        return false;
    };
    let Some(holder) = options.parent() else {
        return false;
    };
    if holder.kind() != "variable_declarator" {
        return makes_server(holder);
    }
    let name = scope.field(holder, "name");
    let uses: Vec<Node> = collect(scope.root, &|n| {
        matches!(
            n.kind(),
            "identifier" | "shorthand_property_identifier" | "export_specifier"
        ) && scope.file.text(n) == name
            && n.parent().map(|p| p.id()) != Some(holder.id())
    });
    !uses.is_empty() && uses.iter().all(|n| n.parent().is_some_and(makes_server))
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
    // Another option can name another host.
    const SAME_HOST: &[&str] = &[
        "rejectUnauthorized",
        "verify",
        "method",
        "headers",
        "body",
        "data",
        "json",
        "params",
        "timeout",
        "url",
        "base_url",
        "host",
    ];
    let connects = matches!(
        last_part(call_name(scope, call)),
        "get" | "post" | "put" | "patch" | "delete" | "request" | "fetch" | "connect" | "WebSocket"
    ) || scope.python && is_http_call(scope, switch);
    let options = named_children(call)
        .into_iter()
        .filter(|n| matches!(n.kind(), "arguments" | "argument_list"))
        .flat_map(named_children)
        .flat_map(|n| match n.kind() {
            "object" => named_children(n),
            "keyword_argument" => vec![n],
            _ => Vec::new(),
        });
    let only_known = options.into_iter().all(|o| {
        let name = match o.kind() {
            "pair" => scope.field(o, "key"),
            "keyword_argument" => scope.field(o, "name"),
            _ => "",
        };
        // In JavaScript the address is the first argument, and `host` goes before it.
        SAME_HOST.contains(&name) && (scope.python || !matches!(name, "url" | "base_url" | "host"))
    });
    if !connects || !only_known {
        return false;
    }
    // The address is the first argument or has a name; a header may hold a local one too.
    let first = call
        .child_by_field_name("arguments")
        .map(named_children)
        .unwrap_or_default()
        .into_iter()
        .next()
        .filter(|n| matches!(n.kind(), "string" | "template_string"));
    let addresses: Vec<Node> = first
        .into_iter()
        .chain(
            ["url", "base_url", "host"]
                .iter()
                .filter_map(|k| keyword(scope, call, k)),
        )
        .collect();
    !addresses.is_empty()
        && addresses
            .iter()
            .all(|address| is_fixed_local_address(scope, *address))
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
pub(super) fn in_development_branch(scope: &Scope, node: Node) -> bool {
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
            let is_one_of = |values: &[&str], signs: &[&str]| {
                ["process.env.NODE_ENV", "import.meta.env.MODE"]
                    .iter()
                    .filter_map(|name| text.strip_prefix(name))
                    .any(|rest| {
                        signs
                            .iter()
                            .filter_map(|sign| rest.strip_prefix(sign))
                            .any(|value| values.contains(&value))
                    })
            };
            let development = is_one_of(&["'development'", "'test'"], &["===", "=="])
                || is_one_of(&["'production'"], &["!==", "!="])
                || matches!(text.as_str(), "import.meta.env.DEV" | "__DEV__");
            let production =
                is_one_of(&["'production'"], &["===", "=="]) || text == "import.meta.env.PROD";
            if test.id() != below.id() && ((in_then && development) || (!in_then && production)) {
                return true;
            }
        }
        // A function defined in the branch may be called elsewhere, but it exists only there.
        below = up;
    }
    false
}
