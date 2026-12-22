//! What one part of a condition says about who the caller is, and how a rule limits a field in a
//! way that `Cond::pins_field` does not model. OWNERSHIP and ADMIN-CLAIMS use it to tell the code
//! their texts call correct from the fault. A part that every caller passes limits nobody.

use super::rules_model::Cond;

/// How a part of a condition limits the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Limit {
    /// Not at all, or in a way that everyone can pass.
    Nobody,
    /// Maybe: the code does not show how many pass.
    Unclear,
    /// By a claim that only a server sets, or by a fixed address.
    Claim,
    /// By what the stored document holds for this caller.
    Stored,
    /// By another stored document.
    Lookup,
}

/// Claims that Firebase sets for every account, so they say nothing about a right.
const COMMON_CLAIMS: &[&str] = &[
    "aud",
    "auth_time",
    "email_verified",
    "exp",
    "firebase",
    "iat",
    "iss",
    "name",
    "phone_number",
    "picture",
    "sub",
    "user_id",
];

/// `text` with every quoted string emptied.
fn without_strings(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut quote = None;
    let mut escaped = false;
    for c in text.chars() {
        match quote {
            Some(_) if escaped => escaped = false,
            Some(_) if c == '\\' => escaped = true,
            Some(open) if c == open => {
                quote = None;
                out.push(c);
            }
            Some(_) => {}
            None => {
                if c == '\'' || c == '"' {
                    quote = Some(c);
                }
                out.push(c);
            }
        }
    }
    out
}

fn ident(text: &str) -> &str {
    let end = text
        .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .unwrap_or(text.len());
    &text[..end]
}

/// How `atom`, one part of a condition with no alternatives, limits the caller.
pub(crate) fn limit_of(atom: &str) -> Limit {
    let atom = without_strings(atom);
    // What the caller sends decides nothing, and a refusal of a few lets everyone else pass.
    if atom.contains("request.resource.data") || atom.starts_with('!') || atom.contains('?') {
        return Limit::Nobody;
    }
    let not_null = atom.ends_with("!=null");
    if atom.contains("!=") && !not_null {
        return Limit::Nobody;
    }
    let by_caller = atom.contains("request.auth.uid");
    if by_caller && atom.contains("exists(") {
        return Limit::Unclear;
    }
    let stored = if atom.contains("get(/") {
        Limit::Lookup
    } else {
        Limit::Stored
    };
    if by_caller && (stored == Limit::Lookup || atom.contains("resource.data")) {
        return if not_null { Limit::Unclear } else { stored };
    }
    if atom.contains("request.auth.token[") {
        return Limit::Unclear;
    }
    let Some((_, claim)) = atom.split_once("request.auth.token.") else {
        return Limit::Nobody;
    };
    let name = ident(claim);
    let rest = &claim[name.len()..];
    if COMMON_CLAIMS.contains(&name) || (name == "email" && not_null) {
        Limit::Nobody
    } else if not_null
        || rest.starts_with('(')
        || rest.contains("matches(")
        || rest.contains(" is ")
    {
        Limit::Unclear
    } else {
        Limit::Claim
    }
}

/// The parts of a condition that all have to hold; `None` when it has alternatives or was not read
/// in full, so that no single part is sure to decide.
pub(crate) fn parts(cond: &Cond) -> Option<Vec<String>> {
    if cond.has_disjunction() {
        return None;
    }
    cond.atoms()
}

/// `request.auth.uid` compared with people who are named in the rules.
pub(crate) fn is_fixed_person(atom: &str) -> bool {
    let quoted = |item: &str| {
        let item = item.trim();
        item.len() > 2 && without_strings(item).len() == 2 && item.starts_with(['\'', '"'])
    };
    if let Some(id) = atom
        .strip_prefix("request.auth.uid==")
        .or_else(|| atom.strip_suffix("==request.auth.uid"))
    {
        return quoted(id);
    }
    atom.strip_prefix("request.auth.uid in")
        .and_then(|rest| rest.trim_start().strip_prefix('[')?.strip_suffix(']'))
        .is_some_and(|list| list.split(',').all(quoted))
}

/// Whether `atom` compares the incoming `field` with something, in a form that is not modelled. A
/// check of its type or that it is there leaves the value to the caller.
pub(crate) fn may_limit_field(atom: &str, field: &str) -> bool {
    if atom.contains(" is ") || atom.ends_with("!=null") {
        return false;
    }
    let direct = format!("request.resource.data.{field}");
    let named = atom.match_indices(direct.as_str()).any(|(at, _)| {
        let next = atom[at + direct.len()..].chars().next();
        !next.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
    });
    named
        || ['\'', '"'].iter().any(|q| {
            [
                format!("request.resource.data[{q}{field}{q}]"),
                format!("request.resource.data.get({q}{field}{q},"),
                format!("request.resource.data.get([{q}{field}{q}],"),
            ]
            .iter()
            .any(|form| atom.contains(form.as_str()))
        })
}
