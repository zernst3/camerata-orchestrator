//! Whether a weak random or time value becomes something that grants access: a defect, a case
//! held for a person, or nothing.

use super::credential::{makes_a_value, only_uses_a_value, read_name, Name, OpenKind};
use super::{
    assignment_target, declaration_name, enclosing_call_name, enclosing_function_name, find_word,
};
use crate::arch_checker::{ViolationGrade, SEVERITY_HIGH, SEVERITY_MEDIUM};

/// How many lines after the call its value is followed through.
const LINES_AHEAD: usize = 40;

/// Sources of secure randomness. A value that holds one is unpredictable, whatever else it holds.
const SECURE_SOURCES: &[&str] = &[
    "randomBytes(",
    "randomUUID(",
    "getRandomValues(",
    "randomInt(",
    "secrets.token_",
    "secrets.choice(",
    "os.urandom(",
    "uuid4(",
    "nanoid(",
    "SystemRandom(",
    "SecureRandom.",
];

/// Calls that wait: what they are given is a delay.
const WAITS: &[&str] = &[
    "sleep",
    "settimeout",
    "setinterval",
    "delay",
    "wait",
    "waitfor",
    "backoff",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Verdict {
    pub(super) severity: &'static str,
    pub(super) grade: ViolationGrade,
}

/// Where a name comes from, seen from the call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum From {
    /// The value is assigned to it.
    Target,
    /// The value is an argument of the call of that name.
    Call,
    /// The value is made inside the function of that name.
    Function,
}

/// What the code does with the value on one line.
struct Use<'a> {
    code: &'a str,
    /// The source reads a clock.
    is_time: bool,
    /// The value becomes text or a hash there, as an identifier does and a time in use does not.
    becomes_text: bool,
    /// The value picks one of a list of things that already exist.
    picks: bool,
}

/// The name that makes the weak call at byte `at` of line `idx` matter, with the verdict.
pub(super) fn judge(
    lines: &[&str],
    stripped: &[String],
    idx: usize,
    needle: &str,
    at: usize,
) -> Option<(String, Verdict)> {
    let code = stripped[idx].as_str();
    let is_time = reads_a_clock(needle);
    let before = &code[..at];
    if adds_secure_randomness(code, at) {
        return None;
    }
    let here = Use {
        code,
        is_time,
        becomes_text: becomes_text(code, before, is_time),
        picks: picks_an_existing_item(code, needle),
    };
    if is_time && !here.becomes_text && is_compared(before, &code[at + needle.len()..]) {
        return None;
    }
    let target = assignment_target(before);
    let call = enclosing_call_name(before);
    let function = enclosing_function_name(lines, idx);
    let is_measure = target
        .as_deref()
        .is_some_and(|t| read_name(t) == Name::Measure);

    let mut found: Vec<(String, Verdict)> = Vec::new();
    let mut add = |name: &Option<String>, from: From, seen: &Use<'_>| {
        if let Some(name) = name {
            if let Some(verdict) = verdict_for(name, from, seen) {
                found.push((name.clone(), verdict));
            }
        }
    };
    add(&target, From::Target, &here);
    if !is_measure || here.becomes_text {
        add(&call, From::Call, &here);
    }
    if found.is_empty() {
        let ahead = target
            .as_deref()
            .map(|name| uses_ahead(stripped, idx, name))
            .unwrap_or_default();
        for line in &ahead {
            let before = &line.code[..line.at];
            let seen = Use {
                code: line.code,
                is_time,
                becomes_text: becomes_text(line.code, before, is_time),
                picks: false,
            };
            if adds_secure_randomness(line.code, line.at) {
                continue;
            }
            let compared = is_compared(before, &line.code[line.end..]);
            if is_time && !seen.becomes_text && compared {
                continue;
            }
            for (name, from) in [
                (assignment_target(before), From::Target),
                (enclosing_call_name(before), From::Call),
            ] {
                if let Some(name) = name {
                    if let Some(verdict) = verdict_for(&name, from, &seen) {
                        found.push((name, verdict));
                    }
                }
            }
        }
        let only_waits = is_wait(call.as_deref())
            || (!ahead.is_empty()
                && ahead
                    .iter()
                    .all(|l| is_wait(enclosing_call_name(&l.code[..l.at]).as_deref())));
        if found.is_empty() && !is_measure && !only_waits {
            let made_into_text = here.becomes_text
                || ahead
                    .iter()
                    .any(|l| becomes_text(l.code, &l.code[..l.at], is_time));
            found.extend(function.as_ref().and_then(|name| {
                let verdict =
                    in_function(name, &here, made_into_text, before, signs(stripped, idx))?;
                Some((name.clone(), verdict))
            }));
        }
    }
    // A defect before a held case, a value that opens something alone before the rest.
    let rank = |v: &Verdict| {
        (
            v.grade == ViolationGrade::Defect,
            v.severity == SEVERITY_HIGH,
        )
    };
    let best = found.iter().map(|(_, v)| rank(v)).max()?;
    let (name, mut verdict) = found.into_iter().find(|(_, v)| rank(v) == best)?;
    // A `token` built inside `generateShareToken` is that share token.
    if let (ViolationGrade::Defect, Some(function)) = (verdict.grade, function) {
        let alone = read_name(&function) == Name::Credential { alone: true };
        if verdict.severity != SEVERITY_HIGH && alone && makes_a_value(&function) {
            verdict.severity = SEVERITY_HIGH;
            return Some((function, verdict));
        }
    }
    Some((name, verdict))
}

fn verdict_for(name: &str, from: From, seen: &Use<'_>) -> Option<Verdict> {
    let (severity, certain) = match read_name(name) {
        Name::Other => return None,
        Name::Measure if seen.becomes_text && from == From::Target => (SEVERITY_MEDIUM, false),
        Name::Measure => return None,
        Name::Open(OpenKind::Tokens | OpenKind::Nonce) if seen.is_time && !seen.becomes_text => {
            return None; // a rate limit's refill, a nonce that only has to be unique
        }
        Name::Open(_) => (SEVERITY_MEDIUM, false),
        Name::Credential { alone: true } => (SEVERITY_HIGH, true),
        Name::Credential { alone: false } => (SEVERITY_MEDIUM, true),
    };
    let certain = certain
        && !seen.picks
        && match from {
            From::Target => !(seen.is_time && !seen.becomes_text && is_passed_on(seen.code, name)),
            // A time handed to a call that is not a maker's says nothing (`touchToken(now)`).
            From::Call if seen.is_time && !seen.becomes_text => {
                if !makes_a_value(name) {
                    return None;
                }
                false
            }
            From::Call | From::Function => !only_uses_a_value(name),
        };
    Some(Verdict {
        severity,
        grade: if certain {
            ViolationGrade::Defect
        } else {
            ViolationGrade::Review
        },
    })
}

/// The verdict when only the enclosing function's name speaks of a credential.
fn in_function(
    name: &str,
    here: &Use<'_>,
    made_into_text: bool,
    before: &str,
    signs: bool,
) -> Option<Verdict> {
    let returned = before.trim_start().starts_with("return");
    let directly = before
        .trim()
        .strip_prefix("return")
        .is_some_and(|rest| !rest.contains([':', '{']));
    if here.is_time && !made_into_text && !directly {
        return None; // a time that is stored, compared or put into a payload
    }
    let seen = Use {
        code: here.code,
        is_time: false,
        becomes_text: true,
        picks: here.picks,
    };
    let mut verdict = verdict_for(name, From::Function, &seen)?;
    let makes = makes_a_value(name) || (!here.is_time && returned);
    if !makes || (here.is_time && signs) {
        verdict.grade = ViolationGrade::Review;
    }
    Some(verdict)
}

pub(super) struct Ahead<'a> {
    pub(super) code: &'a str,
    pub(super) at: usize,
    end: usize,
}

/// The lines after `from` in the same function that use `name`. Lexical, not AST: a line that
/// declares a function ends the search, so an unrelated sibling that uses the same short local
/// name is not read.
pub(super) fn uses_ahead<'a>(stripped: &'a [String], from: usize, name: &str) -> Vec<Ahead<'a>> {
    let end = (from + 1 + LINES_AHEAD).min(stripped.len());
    stripped[from + 1..end]
        .iter()
        .take_while(|line| declaration_name(line).is_none())
        .filter_map(|line| {
            let at = find_word(line, name)?;
            Some(Ahead {
                code: line,
                at,
                end: at + name.len(),
            })
        })
        .collect()
}

pub(super) fn reads_a_clock(needle: &str) -> bool {
    matches!(
        needle,
        "Date.now(" | "performance.now(" | "new Date().getTime(" | "time.time("
    )
}

fn is_wait(call: Option<&str>) -> bool {
    call.is_some_and(|c| WAITS.contains(&c.to_lowercase().replace('_', "").as_str()))
}

/// Whether the value at byte `at` is joined with secure random data. Not when the secure source is
/// only one of two ways (`crypto.randomUUID?.() ?? Math.random()`), is cut short, stands in quotes
/// or belongs to another statement or field of the same line.
pub(super) fn adds_secure_randomness(code: &str, at: usize) -> bool {
    let bare = without_quoted_text(own_part(code, at));
    let is_a_choice = ["?", "||", " or ", " else ", " if "]
        .iter()
        .any(|w| bare.contains(w));
    let is_cut = ["slice(", "substring(", "substr(", ".length", "[:", "["]
        .iter()
        .any(|w| bare.contains(w));
    !is_a_choice && !is_cut && SECURE_SOURCES.iter().any(|s| bare.contains(s))
}

/// The statement, or the field of an object literal, that holds byte `at` of a line.
fn own_part(code: &str, at: usize) -> &str {
    let mut open: Vec<(char, usize)> = Vec::new();
    for (i, c) in code[..at].char_indices() {
        match c {
            '(' | '[' => open.push((c, i)),
            '{' if !code[..i].ends_with('$') => open.push((c, i)),
            '{' => open.push(('$', i)),
            ')' | ']' | '}' => drop(open.pop()),
            _ => {}
        }
    }
    let from = open
        .iter()
        .rposition(|(c, _)| *c == '{')
        .map_or(0, |o| open[o].1 + 1);
    let mut start = from;
    let mut depth = 0i32;
    for (i, c) in code[from..].char_indices().map(|(i, c)| (from + i, c)) {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' if depth == 0 => return &code[start..i.max(at)],
            ')' | ']' | '}' => depth -= 1,
            ',' | ';' if depth == 0 && i < at => start = i + 1,
            ',' | ';' if depth == 0 => return &code[start..i],
            _ => {}
        }
    }
    &code[start..]
}

/// `code` without what stands in single or double quotes.
fn without_quoted_text(code: &str) -> String {
    let mut out = String::new();
    let mut quote = None;
    for c in code.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None => out.push(c),
        }
    }
    out
}

/// Whether the line turns the value into text or a hash. A clock in a signed token or a log line
/// is a time in use, whatever the line also builds.
pub(super) fn becomes_text(code: &str, before: &str, is_time: bool) -> bool {
    let lower = code.to_lowercase();
    let logs = ["console.", "logger.", "logging.", "log.", "print("]
        .iter()
        .any(|w| lower.trim_start().starts_with(w));
    if is_time && (logs || signs_on(&lower)) {
        return false;
    }
    let made = [
        ".tostring(",
        "str(",
        "string(",
        "md5",
        "sha1",
        "sha256",
        "sha512",
        "digest",
        "hash(",
        "btoa(",
        "base64",
        "b64",
        "hex(",
        ".encode(",
        "format(",
        ".join(",
        "tofixed(",
        "to_s",
        "itoa(",
        "sprintf(",
    ]
    .iter()
    .any(|w| lower.contains(w));
    let in_template = before.contains("${") || before.contains("f\"") || before.contains("f'");
    let joined = ["'", "\"", "`"].iter().any(|q| {
        lower.contains(&format!("{q} +"))
            || lower.contains(&format!("+ {q}"))
            || lower.contains(&format!("{q}+"))
            || lower.contains(&format!("+{q}"))
    });
    made || in_template || joined || lower.contains("+=")
}

fn signs_on(lower: &str) -> bool {
    ["jwt", "hmac", ".sign(", "sign("]
        .iter()
        .any(|w| lower.contains(w))
}

/// Whether the function around line `idx` signs what it returns.
fn signs(stripped: &[String], idx: usize) -> bool {
    let end = (idx + 1 + LINES_AHEAD).min(stripped.len());
    std::iter::once(&stripped[idx])
        .chain(
            stripped[idx + 1..end]
                .iter()
                .take_while(|line| declaration_name(line).is_none()),
        )
        .any(|line| signs_on(&line.to_lowercase()))
}

/// Whether the value is one side of a comparison.
fn is_compared(before: &str, after: &str) -> bool {
    let before = before.trim_end();
    let after = after.trim_start_matches([')', ' ']);
    before.ends_with(['<', '>'])
        || before.ends_with("<=")
        || before.ends_with(">=")
        || after.starts_with(['<', '>'])
}

/// Whether the value goes into a call whose result is what `name` holds (`token = load(now)`).
/// A call that only rounds or converts is not one.
fn is_passed_on(code: &str, name: &str) -> bool {
    const PLAIN: &[&str] = &[
        "floor", "round", "ceil", "trunc", "Number", "int", "parseInt", "BigInt", "abs",
    ];
    find_word(code, name)
        .map(|at| &code[at + name.len()..])
        .and_then(|rest| {
            let source = ["Date.now(", "performance.now(", "new Date()", "time.time("]
                .iter()
                .filter_map(|s| rest.find(s))
                .min()?;
            enclosing_call_name(&rest[..source])
        })
        .is_some_and(|call| !PLAIN.contains(&call.as_str()))
}

/// Whether the call picks one of several things that exist already (`random.choice(vocabulary)`,
/// `items[Math.floor(Math.random() * items.length)]`) and does not draw characters for new text.
fn picks_an_existing_item(code: &str, needle: &str) -> bool {
    let from = match needle {
        "random.choice(" | "random.sample(" => code.split_once(needle).map(|(_, rest)| rest),
        "Math.random(" => code
            .split_once("[Math.floor(Math.random()")
            .map(|(list, _)| list),
        _ => None,
    };
    let Some(from) = from else {
        return false;
    };
    let from = match needle {
        "Math.random(" => from
            .rsplit(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '$' | '.')))
            .next()
            .unwrap_or_default(),
        _ => from,
    };
    let lower = from.to_lowercase();
    let draws_characters = from.trim_start().is_empty()
        || from.trim_start().starts_with(['"', '\'', '`'])
        || [
            "char", "alpha", "letter", "digit", "symbol", "ascii", "hex", "string", "pool",
        ]
        .iter()
        .any(|w| lower.contains(w));
    let repeats = code.contains("+=") || code.contains("join") || code.contains(" for ");
    !draws_characters && !repeats
}
