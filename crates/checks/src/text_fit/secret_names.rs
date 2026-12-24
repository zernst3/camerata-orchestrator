//! Ruff S105, S106 and S107 against the text of SEC-NO-HARDCODED-SECRETS-1.
//!
//! Those checks look at names only: any text beside a name with `password`, `token` or `secret`
//! in it. The text of the rule calls labels, form field names, addresses, module paths,
//! references and placeholders correct. Only the value can show that: a name that speaks of a
//! label or of a public key leaves the row to a reader, and a value with the look of a real secret
//! always keeps its row.

use tree_sitter::Node;

use super::{collect, first_line, last_line, last_part, words, FileText, Fit};

/// One text the file gives to a credential name.
struct Pair {
    name: String,
    value: String,
}

pub(super) fn fit(file: &FileText, line: usize) -> Fit {
    let Some(tree) = &file.tree else {
        return Fit::Fault;
    };
    let pairs = pairs_on(file, tree.root_node(), line);
    let judged = judge_line(file.line_text(line), &pairs);
    if file.is_test() && !matches!(judged, Fit::Correct(_)) && !pairs.is_empty() {
        // The text calls an invented value correct; nothing here shows that it is one.
        return Fit::Unclear("a value in a test; whether it is a working key is not shown");
    }
    judged
}

/// The fit of a row of the gateway's secret search, which already asks for a long value. Only
/// what is public by design, a reference or a label is left out here; everything the reader of
/// names can't place keeps its row.
pub(super) fn floor_fit(file: &FileText, line: usize) -> Fit {
    let Some(tree) = &file.tree else {
        return Fit::Fault;
    };
    let mut pairs = pairs_on(file, tree.root_node(), line);
    let text = file.line_text(line);
    let header = text.contains("-----BEGIN") && text.contains("PRIVATE KEY");
    // An AWS key id and a PEM header are found here, too. What they are worth is said by the rule
    // that is about them; everything else on the line is judged as usual.
    let key_ids: Vec<&str> = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|run| run.len() == 20 && (run.starts_with("AKIA") || run.starts_with("ASIA")))
        .collect();
    let own_rule = if header {
        super::files::private_key(file)
    } else if !key_ids.is_empty() {
        super::files::vendor_token(file, line)
    } else {
        return judge_line(text, &pairs);
    };
    pairs.retain(|p| !p.value.starts_with("-----BEGIN") && !key_ids.contains(&p.value.as_str()));
    let rest = key_ids
        .iter()
        .fold(text.to_string(), |rest, id| rest.replace(id, " "));
    if pairs.is_empty() && !holds_another_value(&rest) {
        own_rule
    } else {
        own_rule.or_worse(judge_line(&rest, &pairs))
    }
}

/// The heaviest pair decides, unless something else on the line could be the value the check
/// means: an argument of a call, a part of a template.
fn judge_line(line: &str, pairs: &[Pair]) -> Fit {
    let mut rest = line.to_string();
    for pair in pairs {
        if !pair.value.is_empty() {
            rest = rest.replace(&pair.value, " ");
        }
    }
    if holds_another_value(&rest) {
        return Fit::Fault;
    }
    Fit::heaviest(pairs.iter().map(judge)).unwrap_or(Fit::Fault)
}

fn holds_another_value(rest: &str) -> bool {
    looks_issued(rest)
        || rest
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|run| run.len() >= 24)
}

/// Every `name = "value"`, `name="value"`, `"name": "value"`, `x["name"] = "value"` and
/// `name == "value"` on the line whose name holds a credential word.
fn pairs_on(file: &FileText, root: Node, line: usize) -> Vec<Pair> {
    let texts = collect(root, &|n| {
        matches!(n.kind(), "string" | "concatenated_string")
            && first_line(n) <= line
            && line <= last_line(n)
    });
    let mut pairs = Vec::new();
    for text in texts {
        let mut top = text;
        while let Some(up) = top
            .parent()
            .filter(|p| matches!(p.kind(), "parenthesized_expression" | "concatenated_string"))
        {
            top = up;
        }
        let Some(parent) = top.parent() else { continue };
        let named_by = |field: &str| {
            parent
                .child_by_field_name(field)
                .filter(|n| n.id() != top.id())
        };
        let names: Vec<Node> = match parent.kind() {
            "assignment" | "assignment_expression" => named_by("left").into_iter().collect(),
            "variable_declarator" => named_by("name").into_iter().collect(),
            "keyword_argument" | "default_parameter" | "typed_default_parameter" => {
                named_by("name").into_iter().collect()
            }
            "pair" => named_by("key").into_iter().collect(),
            "public_field_definition" | "field_definition" => named_by("name")
                .or_else(|| named_by("property"))
                .into_iter()
                .collect(),
            "comparison_operator" => super::named_children(parent)
                .into_iter()
                .filter(|n| n.id() != top.id())
                .collect(),
            _ => continue,
        };
        let value = content(file, text);
        for name in names {
            let own = name
                .child_by_field_name("subscript")
                .or_else(|| name.child_by_field_name("index"))
                .unwrap_or(name);
            let name = if own.kind() == "string" {
                content(file, own)
            } else {
                last_part(file.text(own)).to_string()
            };
            if names_a_credential(&name) {
                pairs.push(Pair {
                    name,
                    value: value.clone(),
                });
            }
        }
    }
    pairs
}

/// The text between the quotes.
fn content(file: &FileText, string: Node) -> String {
    collect(string, &|n| {
        matches!(
            n.kind(),
            "string_content" | "string_fragment" | "escape_sequence"
        )
    })
    .into_iter()
    .map(|n| file.text(n))
    .collect()
}

fn names_a_credential(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [
        "pass",
        "pwd",
        "token",
        "secret",
        "key",
        "credential",
        "auth",
        "client",
    ]
    .iter()
    .any(|w| name.contains(w))
}

fn judge(pair: &Pair) -> Fit {
    let value = pair.value.trim();
    if value.len() <= 3 && !value.chars().any(char::is_alphanumeric) {
        // Empty, or punctuation only (a parser's token).
        return Fit::Correct("the value is empty or punctuation");
    }
    if is_public_by_design(value) {
        return Fit::Correct("the value is public by design");
    }
    if has_public_name(&pair.name, value) {
        return Fit::Unclear("the name says that the value is public; the value does not show it");
    }
    if looks_issued(value) || carries_a_login(value) {
        return Fit::Fault;
    }
    if is_reference(value) || is_placeholder(value) {
        return Fit::Correct("the value is a reference or a blank to fill in");
    }
    if names_something_else(&pair.name) && is_label(value) {
        return if is_public_page(value) {
            Fit::Correct("the value is the address of a public page")
        } else {
            Fit::Unclear("the name and the value read like a label")
        };
    }
    if value.eq_ignore_ascii_case("changeme") || value.starts_with("django-insecure-") {
        return Fit::Unclear(
            "a value for development; whether the live app replaces it is not shown",
        );
    }
    if is_compound_label(value) && !names_the_secret_itself(&pair.name) {
        return Fit::Unclear("the value reads like a label and not like a secret");
    }
    Fit::Fault
}

/// A value made to be seen, known by the mark its vendor gives it. The value is that one key and
/// nothing beside it.
fn is_public_by_design(value: &str) -> bool {
    let is_one = value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
    is_one
        && (["pk_live_", "pk_test_", "phc_", "sb_publishable_"]
            .iter()
            .any(|m| value.starts_with(m))
            || value.ends_with(".apps.googleusercontent.com"))
        || is_sentry_address(value)
}

/// `https://<public key>@o1.ingest.sentry.io/2`: the key only sends events in. The older form
/// with a second key behind a colon holds a secret.
fn is_sentry_address(value: &str) -> bool {
    value
        .strip_prefix("https://")
        .and_then(|rest| rest.split_once('@'))
        .and_then(|(key, rest)| Some((key, rest.split_once('/')?)))
        .is_some_and(|(key, (host, project))| {
            key.chars().all(|c| c.is_ascii_alphanumeric())
                && host.ends_with(".sentry.io")
                && project.chars().all(|c| c.is_ascii_digit())
        })
}

/// An address of which every part is known: a host, and a path of the usual words. In any other
/// path a word could be the key that opens it.
fn is_public_page(value: &str) -> bool {
    const USUAL: &[&str] = &[
        "api",
        "auth",
        "authorize",
        "connect",
        "graphql",
        "login",
        "oauth",
        "oauth2",
        "openid",
        "token",
        "userinfo",
        "v1",
        "v2",
        "v3",
    ];
    let Some((scheme, rest)) = value.split_once("://") else {
        return false;
    };
    let mut parts = rest.split('/');
    let host = parts.next().unwrap_or("");
    scheme.chars().all(|c| c.is_ascii_alphanumeric())
        && !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
        && parts.all(|p| p.is_empty() || USUAL.contains(&p))
}

/// An OAuth client id, a captcha site key, a publishable key by its name. The name has to END in
/// it and to say nothing of a secret, and a value with a vendor's mark for a secret is none.
fn has_public_name(name: &str, value: &str) -> bool {
    const PUBLIC_NAMES: &[&str] = &[
        "clientid",
        "sitekey",
        "publishablekey",
        "publickey",
        "anonkey",
        "projecttoken",
    ];
    // A signed token says itself what it is for: only a reader of its role can call it public.
    const SECRET_MARKS: &[&str] = &[
        "sk_",
        "sk-",
        "rk_",
        "sb_secret",
        "whsec_",
        "gh",
        "xox",
        "AKIA",
        "eyJ",
    ];
    let plain = plain(name);
    PUBLIC_NAMES.iter().any(|n| plain.ends_with(n))
        && !["secret", "password", "private"]
            .iter()
            .any(|w| plain.contains(w))
        && !SECRET_MARKS.iter().any(|m| value.starts_with(m))
}

fn plain(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase()
}

/// `jwtSecret`, `DB_PASSWORD`, `SECRET_KEY`: what stands there is the secret, whatever it reads
/// like.
fn names_the_secret_itself(name: &str) -> bool {
    let plain = plain(name);
    [
        "secret",
        "password",
        "passwd",
        "pwd",
        "secretkey",
        "signingkey",
        "jwtkey",
    ]
    .iter()
    .any(|w| plain.ends_with(w))
}

/// A long run of letters and digits mixed, the way a generated key or token looks.
fn looks_issued(value: &str) -> bool {
    value
        .split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '+' | '=')))
        .any(|run| {
            let digits = run.chars().filter(char::is_ascii_digit).count();
            let both_cases = run.chars().any(|c| c.is_ascii_uppercase())
                && run.chars().any(|c| c.is_ascii_lowercase());
            (run.len() >= 12 && digits >= 2 && digits < run.len() && (both_cases || digits >= 4))
                || run.len() >= 32
        })
}

/// `https://user:password@host`, `https://host/x?token=abc`.
fn carries_a_login(value: &str) -> bool {
    let Some((_, rest)) = value.split_once("://") else {
        return false;
    };
    let is_filled = |v: &str| !v.is_empty() && !v.starts_with(['{', '<', '$', '%']);
    let host = rest.split(['/', '?']).next().unwrap_or("");
    let login = host
        .rsplit_once('@')
        .and_then(|(user, _)| user.split_once(':'))
        .is_some_and(|(_, password)| is_filled(password));
    let in_query = rest.split(['?', '&']).skip(1).any(|part| {
        part.split_once('=')
            .is_some_and(|(name, v)| names_a_credential(name) && is_filled(v))
    });
    login || in_query
}

/// A place where the secret is kept: a manager's entry, a mounted file, an environment variable.
fn is_reference(value: &str) -> bool {
    const KEPT_IN: &[&str] = &[
        "arn:aws:secretsmanager:",
        "arn:aws:ssm:",
        "op://",
        "secret://",
        "keyvault:",
        "/run/secrets/",
        "/var/run/secrets/",
    ];
    let variable = value.strip_prefix("${").and_then(|v| v.strip_suffix('}'));
    let is_path = value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '-' | '_' | ':'));
    is_path && KEPT_IN.iter().any(|p| value.starts_with(p))
        || (is_path && value.starts_with("projects/") && value.contains("/secrets/"))
        || variable.is_some_and(|v| {
            v.starts_with(|c: char| c.is_ascii_uppercase())
                && v.chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        })
}

/// The name says that the value is about a secret and is not one: `TOKEN_URL`,
/// `PASSWORD_MIN_LENGTH`, `password_field`, `token_type`.
fn names_something_else(name: &str) -> bool {
    const ABOUT: &[&str] = &[
        "url",
        "uri",
        "endpoint",
        "path",
        "file",
        "filename",
        "dir",
        "route",
        "view",
        "template",
        "type",
        "kind",
        "field",
        "fieldname",
        "header",
        "headers",
        "name",
        "param",
        "parameter",
        "label",
        "title",
        "text",
        "message",
        "msg",
        "help",
        "hint",
        "error",
        "prefix",
        "suffix",
        "format",
        "pattern",
        "regex",
        "re",
        "length",
        "len",
        "min",
        "max",
        "scheme",
        "algorithm",
        "algo",
        "method",
        "backend",
        "class",
        "hasher",
        "validator",
        "cookie",
        "scope",
        "audience",
        "issuer",
        "env",
        "var",
        "variable",
        "placeholder",
        "column",
        "attr",
        "attribute",
        "policy",
        "status",
        "action",
        "event",
        "subject",
        "input",
        "selector",
        "prompt",
        "location",
        "source",
        "mode",
    ];
    // `tokenUrl` ends in the word `Url`, `TOKEN_URL` in `URL`.
    let snake = name.rsplit(['_', '-']).next().unwrap_or(name);
    let camel = snake
        .rfind(|c: char| c.is_ascii_uppercase())
        .filter(|_| snake.chars().any(|c| c.is_ascii_lowercase()))
        .map_or(snake, |at| &snake[at..]);
    // A name of one word (`key`, `type`) says nothing about a secret.
    camel.len() < name.len() && ABOUT.contains(&camel.to_ascii_lowercase().as_str())
}

/// Words, an address, a path or a pattern: nothing with the look of a chosen password. One long
/// word may be several without their blanks.
fn is_label(value: &str) -> bool {
    if value.len() >= 12 && value.chars().all(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    let digits = value.chars().filter(char::is_ascii_digit).count();
    let is_address = value.contains("://") || value.starts_with('/');
    let odd = value.contains(['!', '@', '#', '~', '&']);
    (digits <= 2 || is_address) && (!odd || value.contains(' '))
}

/// Words joined by `_`, `-` or `.`, one of them a credential word: `csrf_token`,
/// `X-Auth-Token`, `app.auth.password`. A single word (`secret`) is not one: it may be the
/// password itself.
fn is_compound_label(value: &str) -> bool {
    let parts: Vec<&str> = value.split(['_', '.', '-', ':', '/', ' ']).collect();
    parts.len() >= 2
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphabetic()))
        && names_a_credential(value)
}

/// A blank to fill in: `your-api-key-here`, `<token>`, `sk_live_...`, `****`. Every word of it is
/// one that names what belongs there; `your-company-rocks` could be the real one.
pub(super) fn is_placeholder(value: &str) -> bool {
    const BLANK_WORDS: &[&str] = &[
        "your", "my", "the", "a", "insert", "enter", "replace", "with", "me", "here", "api",
        "access", "app", "auth", "client", "service", "role", "jwt", "db", "database", "project",
        "key", "token", "secret", "password", "id", "url", "name", "user", "username", "value",
    ];
    let lower = value.to_ascii_lowercase();
    let is_blank = |text: &str| {
        text.chars()
            .all(|c| c.is_ascii_alphabetic() || matches!(c, '-' | '_' | ' '))
            && !words(text).is_empty()
            && text
                .split(['-', '_', ' '])
                .all(|w| BLANK_WORDS.contains(&w))
    };
    let framed = [('<', '>'), ('[', ']')].iter().any(|(open, close)| {
        lower
            .strip_prefix(*open)
            .and_then(|v| v.strip_suffix(*close))
            .is_some_and(is_blank)
    });
    let starts = ["your", "insert", "enter", "replace"]
        .iter()
        .any(|w| lower.starts_with(w))
        && lower.contains(['-', '_', ' ']);
    framed
        || (starts && is_blank(&lower))
        || lower.strip_suffix("...").is_some_and(|start| {
            start.is_empty() || start.len() <= 12 && start.ends_with(['_', '-'])
        })
        || (lower.len() >= 3 && lower.chars().all(|c| matches!(c, 'x' | '*' | '-' | '.')))
        || matches!(lower.as_str(), "placeholder" | "todo" | "none" | "null")
}
