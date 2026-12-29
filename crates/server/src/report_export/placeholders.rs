//! The `<token>` spans of an authored text, filled for the row it is printed for.
//!
//! A rule's text is written once for every place: "Enable row level security on `<table>`". The
//! detector gives the name when it saw one. When it did not, the reader still gets a text that
//! reads well by itself: a plain phrase in a sentence ("the affected table"), and inside a command
//! or an address a name to put in ("your_table"), with one sentence at the end that says so.
//! [`leftover`] finds what is still unfilled in a finished text; the release check names it.
//!
//! No em dashes, en dashes or serial commas (client text).

/// The tokens of the rule library, each with what stands for it in a sentence when the row holds no
/// value for it. Whatever else stands in angle brackets is the text's own: `<body>`, `<ul>`,
/// `Promise<string>`. A test holds the list to the library.
const PHRASES: &[(&str, &str)] = &[
    ("table", "the affected table"),
    ("function-name", "the affected function"),
    ("function", "the affected function"),
    ("bucket", "the affected bucket"),
    ("view", "the affected view"),
    ("matview", "the affected materialized view"),
    ("schema", "the affected schema"),
    ("policy", "the affected policy"),
    ("path", "the affected file"),
    ("file", "the affected file"),
    ("column", "the affected column"),
    ("columns", "the affected columns"),
    // SQL-FK-CASCADE-FINANCIAL-1, when the quoted SQL does not show them (see
    // `foreign_key_tables`).
    ("referencing-table", "the affected table"),
    ("referenced-table", "the routine table"),
    ("argument-types", "its argument types"),
    (
        "known-write-zone",
        "the time zone the values were written in",
    ),
    ("runtime", "the version in use"),
    ("action", "the privileged action"),
    ("privileged action", "the privileged action"),
    ("event", "the event"),
    ("topic", "the topic"),
    ("package", "the package"),
    ("story-id", "the story"),
    ("owner", "the owner"),
    ("repo", "the repository"),
    ("tag", "the tag"),
    ("name", "the new name"),
    // The secret-shaped floor rules' context facts (`onboard::audit::enrich_secret_context` /
    // `onboard::attach_secret_history_capture`). The first two are always there once the rule
    // fires; `history-status` needs a real local checkout, so this is its usual path without one.
    // A bare noun with no article: see `onboard::audit::classify_secret_kind`, and `<a:secret-kind>`
    // where the text wants the article chosen.
    ("secret-kind", "hardcoded credential"),
    (
        "gitignore-status",
        "not confirmed against this repo's `.gitignore`",
    ),
    (
        "history-status",
        "not checked against this repo's commit history",
    ),
];

/// The names inside a command that say something else than their token does.
const NAMES_IN_CODE: &[(&str, &str)] = &[
    ("known-write-zone", "your_time_zone"),
    ("function-name", "your_function"),
    ("matview", "your_materialized_view"),
];

/// What the reader is told once when a command holds a name to put in.
pub(crate) const PUT_IN_YOUR_NAMES: &str =
    "In the code above, put your own names where a name starts with your_.";

/// Whether `token` (without a leading `a:`) is a placeholder of the rule library.
pub(crate) fn is_placeholder_token(token: &str) -> bool {
    PHRASES.iter().any(|(t, _)| *t == token)
}

/// The phrase that stands for `token` in a sentence.
pub(crate) fn generic_placeholder_filler(token: &str) -> &'static str {
    PHRASES
        .iter()
        .find(|(t, _)| *t == token)
        .map_or("", |(_, phrase)| phrase)
}

/// The name that stands for `token` inside a command.
fn name_in_code(token: &str) -> String {
    match NAMES_IN_CODE.iter().find(|(t, _)| *t == token) {
        Some((_, name)) => (*name).to_string(),
        None => format!("your_{}", token.replace(['-', ' '], "_")),
    }
}

/// The end of the `<...>` span that starts at the beginning of `text`, and the token in it.
fn token_at(text: &str) -> Option<(usize, &str)> {
    let end = text.strip_prefix('<')?.find('>')? + 1;
    let raw = text[1..end].trim();
    let token = raw.strip_prefix("a:").map_or(raw, str::trim);
    is_placeholder_token(token).then_some((end + 1, token))
}

/// Whether the backticked `body` is nothing but tokens and the dots between them
/// (`<table>.<column>`): it stands for a thing in the sentence and is no code.
fn is_only_tokens(body: &str) -> bool {
    let mut rest = body;
    while let Some((end, _)) = token_at(rest) {
        rest = rest[end..].strip_prefix('.').unwrap_or(&rest[end..]);
        if rest.is_empty() {
            return true;
        }
    }
    false
}

/// Substitute every `<token>` of an authored text, so the same sentence names the object in THIS
/// code. A token's value is, in this order: `path` for `<path>` and `<file>`; the row's own
/// `captures`; a phrase or a name of this module. `<a:token>` puts the right article in front of
/// the value (see [`super::indefinite_article`]), which every value comes without.
///
/// EVERY token is replaced by construction: there is no way to leave one in the returned text. The
/// author's own words stay as they are: a `<` with no `>` after it, a span that is no token
/// ([`is_placeholder_token`]) and one right after a letter (`Promise<file>`).
pub(crate) fn instantiate_remediation(
    remediation: &str,
    path: &str,
    captures: &std::collections::BTreeMap<String, String>,
) -> String {
    let value = |token: &str| -> Option<String> {
        if matches!(token, "path" | "file") && !path.trim().is_empty() {
            return Some(path.to_string());
        }
        let value = captures.get(token)?.trim();
        (!value.is_empty()).then(|| value.to_string())
    };
    let mut out = String::with_capacity(remediation.len());
    let mut names_to_put_in = false;
    // Odd parts are the insides of code spans. A text with an unpaired backtick is prose.
    let paired = remediation.matches('`').count().is_multiple_of(2);
    for (i, part) in remediation.split('`').enumerate() {
        let in_code = paired && i % 2 == 1;
        if in_code && is_only_tokens(part) {
            let tokens: Vec<&str> = part
                .split('.')
                .map(|t| t.trim_matches(['<', '>']))
                .collect();
            let known: Vec<Option<String>> = tokens.iter().map(|t| value(t)).collect();
            if known.iter().any(Option::is_none) {
                out.push_str(&the_thing(&tokens, &known));
                continue;
            }
        }
        if in_code || (i > 0 && !paired) {
            out.push('`');
        }
        fill(part, in_code, &value, &mut names_to_put_in, &mut out);
        if in_code {
            out.push('`');
        }
    }
    if names_to_put_in {
        out = format!("{} {PUT_IN_YOUR_NAMES}", out.trim_end());
    }
    out
}

/// `part` of a text with its tokens filled.
fn fill(
    part: &str,
    in_code: bool,
    value: &impl Fn(&str) -> Option<String>,
    names_to_put_in: &mut bool,
    out: &mut String,
) {
    let mut rest = part;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let is_a_type = out.chars().next_back().is_some_and(char::is_alphanumeric);
        let Some((end, token)) = token_at(rest).filter(|_| !is_a_type) else {
            out.push('<');
            rest = &rest[1..];
            continue;
        };
        let wants_article = rest[1..].trim_start().starts_with("a:");
        // `docs/<story-id>/guide.md`: a piece of a path or a name, written without backticks.
        let glued =
            |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || "/_*'\"=".contains(c));
        let in_a_name =
            glued(out.chars().next_back()) || glued(rest[end..].chars().next()) || in_code;
        let filled = value(token).unwrap_or_else(|| {
            if in_a_name {
                *names_to_put_in = true;
                name_in_code(token)
            } else {
                generic_placeholder_filler(token).to_string()
            }
        });
        if wants_article {
            out.push_str(super::indefinite_article(&filled));
            out.push(' ');
        }
        out.push_str(&filled);
        rest = &rest[end..];
    }
    out.push_str(rest);
}

/// The words for a thing a code span names by tokens only (`<table>.<column>`), one of which has
/// no value: "the affected column of `orders`".
fn the_thing(tokens: &[&str], known: &[Option<String>]) -> String {
    let last = tokens.len() - 1;
    let own = match &known[last] {
        Some(name) => format!("`{name}`"),
        None => generic_placeholder_filler(tokens[last]).to_string(),
    };
    match known[..last].iter().rev().flatten().next() {
        Some(owner) => format!("{own} of `{owner}`"),
        None => own,
    }
}

/// What earlier versions of the engine printed for a token they had no phrase for. A saved text may
/// still hold it.
const OLD_FILLER: &str = "the affected resource";

/// Tokens that are also a plain word in a text about code or an element of a page: `<table>`,
/// `<path>` in a picture, `<name>` in a usage line.
const ORDINARY: &[&str] = &[
    "table", "path", "file", "view", "name", "tag", "event", "action", "function", "package",
];

/// The first unfilled piece of `text`, as the text writes it, with where it starts: a token of the
/// rule library in angle brackets or [`OLD_FILLER`]. The tokens a text about this code can mean as
/// they stand ([`ORDINARY`]) are not reported.
pub(crate) fn leftover(text: &str) -> Option<(usize, &str)> {
    let old = text.find(OLD_FILLER).map(|at| (at, OLD_FILLER));
    let token = text.match_indices('<').find_map(|(at, _)| {
        let (end, token) = token_at(&text[at..])?;
        let is_a_type = text[..at].ends_with(char::is_alphanumeric);
        (!is_a_type && !ORDINARY.contains(&token)).then(|| (at, &text[at..at + end]))
    });
    match (old, token) {
        (Some(a), Some(b)) => Some(if a.0 < b.0 { a } else { b }),
        (a, b) => a.or(b),
    }
}
