//! Whether a weak random or time value becomes something that grants access: a defect, a case
//! held for a person, or a place that is correct for a reason the line shows.

use super::credential::{
    is_a_plain_token, is_for_another_use, makes_a_value, read_name, words, Name, OpenKind,
};
use super::{
    assignment_target, declaration_name, enclosing_call_name, enclosing_function_name, find_word,
};
use crate::arch_checker::{SEVERITY_HIGH, SEVERITY_MEDIUM};

/// How many lines after the call its value is followed through.
const LINES_AHEAD: usize = 40;

/// The fewest random bytes that make a value unguessable by themselves.
const ENOUGH_BYTES: u32 = 8;

/// Secure sources whose number of random bytes stands in the brackets; none there is enough.
const SECURE_BYTES: &[&str] = &[
    "randombytes(",
    "secrets.token_hex(",
    "secrets.token_urlsafe(",
    "secrets.token_bytes(",
    "os.urandom(",
    "nanoid(",
];

/// Secure sources of one full length.
const SECURE_IDS: &[&str] = &["randomuuid(", "uuid4("];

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

/// What shows that a session id opens a session: the file sets it as a cookie or a header, keeps
/// it in a store of sessions or signs somebody in.
const SIGN_IN_MARKS: &[&str] = &[
    "account",
    "authenticate",
    "authorization",
    "cookie",
    "log_in",
    "login",
    "password",
    "req.session",
    "request.session",
    "sessions.set",
    "sessions[",
    "setheader",
    "sign_in",
    "signin",
];

/// What shows that a nonce guards something: a content policy or a sign-in with another service.
const NONCE_MARKS: &[&str] = &[
    "authorize",
    "content-security-policy",
    "id_token",
    "nonce-",
    "nonce=",
    "oauth",
    "script-src",
];

const LINK_MARKS: &[&str] = &["invit", "login", "magic", "share", "signin"];

/// What a weak call turned out to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Verdict {
    /// The value around `name` grants access.
    Defect {
        name: String,
        severity: &'static str,
    },
    /// The file leaves open whether it does.
    Open {
        name: String,
        severity: &'static str,
    },
    /// It does not, and the line shows why.
    Correct(Correct),
    /// No name here speaks of access.
    Nothing,
}

/// Why the rule text calls a place correct. Never a guess from a name alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Correct {
    SecureSource,
    /// The time is one side of a comparison, or is kept as it is under the name of a date.
    TimeInUse,
    /// The number is one side of a comparison or the argument of a call that waits.
    NumberInUse,
}

impl Correct {
    pub(super) fn reason(self) -> &'static str {
        match self {
            Self::SecureSource => {
                "the value comes from a cryptographically secure source, or holds enough random \
                 bytes from one. This check does not judge its length"
            }
            Self::TimeInUse => {
                "the time is only compared or kept as a date here, and a time in use \
                 opens nothing"
            }
            Self::NumberInUse => {
                "the random number is only compared or used as a delay here, and such a number \
                 opens nothing"
            }
        }
    }
}

/// What the code does with the value on one line.
struct Use<'a> {
    file: &'a str,
    code: &'a str,
    before: &'a str,
    /// The source reads a clock.
    is_time: bool,
    /// The value becomes text or a hash there, as an identifier does and a time in use does not.
    becomes_text: bool,
}

/// The file and the place of one weak call.
pub(super) struct Call<'a> {
    pub(super) lines: &'a [&'a str],
    pub(super) stripped: &'a [String],
    /// The whole file without comments, in lowercase.
    pub(super) lower: &'a str,
    pub(super) idx: usize,
    pub(super) needle: &'static str,
    pub(super) at: usize,
}

pub(super) fn judge(call: &Call<'_>) -> Verdict {
    let code = call.stripped[call.idx].as_str();
    let is_time = reads_a_clock(call.needle);
    let before = &code[..call.at];
    if adds_secure_randomness(code, call.at) {
        return Verdict::Correct(Correct::SecureSource);
    }
    let in_use = if is_time {
        Correct::TimeInUse
    } else {
        Correct::NumberInUse
    };
    let here = Use {
        file: call.lower,
        code,
        before,
        is_time,
        becomes_text: becomes_text(code, before, is_time),
    };
    let after = &code[call.at + call.needle.len()..];
    if is_compared(before, after) || (!here.becomes_text && is_a_delay(before)) {
        return Verdict::Correct(in_use);
    }
    let target = assignment_target(before);
    let ahead = target
        .as_deref()
        .map(|name| uses_ahead(call.stripped, call.idx, name))
        .unwrap_or_default();

    let mut found = names_at(&here, call.needle);
    for line in &ahead {
        let before = &line.code[..line.at];
        if adds_secure_randomness(line.code, line.at) || is_compared(before, &line.code[line.end..])
        {
            continue;
        }
        let seen = Use {
            file: call.lower,
            code: line.code,
            before,
            is_time,
            becomes_text: becomes_text(line.code, before, is_time),
        };
        found.extend(names_at(&seen, ""));
    }
    let function = enclosing_function_name(call.lines, call.idx);
    if !found.iter().any(|v| matches!(v, Verdict::Defect { .. })) {
        let seen: Vec<&Ahead<'_>> = ahead
            .iter()
            .filter(|l| !adds_secure_randomness(l.code, l.at))
            .collect();
        if !ahead.is_empty() && seen.is_empty() {
            return Verdict::Correct(Correct::SecureSource);
        }
        let as_text = |l: &Ahead<'_>| becomes_text(l.code, &l.code[..l.at], is_time);
        let only_waits = !seen.is_empty()
            && seen
                .iter()
                .all(|l| is_a_delay(&l.code[..l.at]) && !as_text(l));
        if only_waits {
            return Verdict::Correct(in_use);
        }
        let stays_a_date = seen.iter().all(|l| {
            let before = &l.code[..l.at];
            is_compared(before, &l.code[l.end..]) || (!as_text(l) && is_kept_as_a_date(before))
        });
        let used_on_the_line = target
            .as_deref()
            .is_some_and(|name| find_word(&code[call.at..], name).is_some());
        let stays_a_date = stays_a_date && !used_on_the_line;
        if is_time && !here.becomes_text && is_kept_as_a_date(before) && stays_a_date {
            return Verdict::Correct(Correct::TimeInUse);
        }
        if let Some(name) = &function {
            let place = InFunction {
                target: target.as_deref(),
                ends_as_text: here.becomes_text || seen.iter().any(|l| as_text(l)),
                is_returned: seen.iter().any(|l| l.code[..l.at].trim() == "return"),
                signs: is_time && signs(call.stripped, call.idx),
            };
            found.push(in_function(name, &here, &place, call.needle));
        }
    }
    worst(found, function.as_deref())
}

/// A defect before an open case, a value that opens something alone before the rest.
fn worst(found: Vec<Verdict>, function: Option<&str>) -> Verdict {
    let rank = |v: &Verdict| match v {
        Verdict::Defect { severity, .. } => 3 + u8::from(*severity == SEVERITY_HIGH),
        Verdict::Open { severity, .. } => 1 + u8::from(*severity == SEVERITY_HIGH),
        _ => 0,
    };
    let best = found.iter().map(rank).max().unwrap_or(0);
    let first = found.into_iter().find(|v| rank(v) == best);
    match (first, function) {
        // A `token` built inside `generateShareToken` is that share token.
        (Some(Verdict::Defect { severity, .. }), Some(function))
            if severity != SEVERITY_HIGH
                && read_name(function) == (Name::Credential { alone: true }) =>
        {
            Verdict::Defect {
                name: function.to_string(),
                severity: SEVERITY_HIGH,
            }
        }
        (Some(verdict), _) => verdict,
        (None, _) => Verdict::Nothing,
    }
}

/// What the name that the value is given on this line, and the call that takes it, make of it.
fn names_at(seen: &Use<'_>, needle: &str) -> Vec<Verdict> {
    let target = assignment_target(seen.before).map(|name| for_target(name, seen, needle));
    let call = enclosing_call_name(seen.before).map(|name| for_call(name, seen));
    target.into_iter().chain(call).collect()
}

fn for_target(name: String, seen: &Use<'_>, needle: &str) -> Verdict {
    let plain_time = seen.is_time && !seen.becomes_text;
    let is_open = match read_name(&name) {
        Name::Other => return Verdict::Nothing,
        Name::Credential { .. } => {
            (plain_time && is_passed_on(seen.before))
                || picks_one_that_exists(seen.code, needle, &name)
        }
        Name::Open(kind) => !is_shown_to_open(kind, seen),
        // A random text is no count and no date, whatever its name says.
        Name::Measure => seen.is_time || !seen.becomes_text,
    };
    verdict(name, is_open)
}

fn for_call(name: String, seen: &Use<'_>) -> Verdict {
    let plain_time = seen.is_time && !seen.becomes_text;
    let is_open = match read_name(&name) {
        Name::Other => return Verdict::Nothing,
        Name::Credential { .. } => plain_time,
        Name::Open(kind) => !is_shown_to_open(kind, seen),
        Name::Measure => true,
    };
    verdict(name, is_open)
}

fn verdict(name: String, is_open: bool) -> Verdict {
    let severity = if read_name(&name) == (Name::Credential { alone: true }) {
        SEVERITY_HIGH
    } else {
        SEVERITY_MEDIUM
    };
    if is_open {
        Verdict::Open { name, severity }
    } else {
        Verdict::Defect { name, severity }
    }
}

/// Whether the file shows that a value whose name leaves it open grants access.
fn is_shown_to_open(kind: OpenKind, seen: &Use<'_>) -> bool {
    let has = |marks: &[&str]| marks.iter().any(|mark| seen.file.contains(mark));
    match kind {
        OpenKind::Session => has(SIGN_IN_MARKS) || seen.code.to_lowercase().contains("user"),
        OpenKind::Nonce => has(NONCE_MARKS),
        OpenKind::Link => has(LINK_MARKS),
        // Pieces of text and a rate limit are not made from random text.
        OpenKind::Tokens => !seen.is_time && seen.becomes_text,
    }
}

/// How a value stands in a function whose name alone speaks of access.
struct InFunction<'a> {
    target: Option<&'a str>,
    ends_as_text: bool,
    /// A later line returns the value as it is.
    is_returned: bool,
    signs: bool,
}

fn in_function(name: &str, here: &Use<'_>, place: &InFunction<'_>, needle: &str) -> Verdict {
    let makes = makes_a_value(name);
    let is_neutral = !place.is_returned
        && place
            .target
            .is_some_and(|target| is_for_another_use(target) || (!makes && is_plain_id(target)));
    let is_returned = place.is_returned
        || here
            .before
            .trim()
            .strip_prefix("return")
            .is_some_and(|rest| !rest.contains([':', '{']));
    let is_open = match read_name(name) {
        Name::Other => return Verdict::Nothing,
        Name::Measure => here.is_time || !here.becomes_text || is_neutral,
        Name::Open(kind) => is_neutral || !(makes || is_shown_to_open(kind, here)),
        Name::Credential { .. } if here.is_time => {
            place.signs || !makes || !(place.ends_as_text || is_returned)
        }
        Name::Credential { .. } => is_neutral || picks_one_that_exists(here.code, needle, name),
    };
    verdict(name.to_string(), is_open)
}

fn is_plain_id(name: &str) -> bool {
    words(name).last().is_some_and(|word| word == "id")
}

/// Whether the value is assigned as it is to a name that dates something.
fn is_kept_as_a_date(before: &str) -> bool {
    !is_passed_on(before)
        && assignment_target(before)
            .is_some_and(|name| read_name(&name) == Name::Measure || is_date_name(&name))
}

fn is_date_name(name: &str) -> bool {
    matches!(
        words(name).last().map(String::as_str),
        Some("at" | "exp" | "expires" | "expiry" | "iat" | "now" | "timestamp")
    ) && !name.eq_ignore_ascii_case("now")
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

/// Whether the value is what a call that waits is given, with no code between.
fn is_a_delay(before: &str) -> bool {
    let waits = enclosing_call_name(before)
        .is_some_and(|c| WAITS.contains(&c.to_lowercase().replace('_', "").as_str()));
    let argument = before.rsplit(['(', ',']).next().unwrap_or_default();
    // What follows the delay in `setTimeout(f, 0, x)` is given to `f`.
    let is_third = before.matches(',').count() > 1;
    waits && !is_third && !argument.contains(['=', '{', '['])
}

/// Whether the value at byte `at` is joined with enough secure random data. Not when the secure
/// source is only one of two ways (`crypto.randomUUID?.() ?? Math.random()`), is cut short, stands
/// in quotes or belongs to another statement or field of the same line.
fn adds_secure_randomness(code: &str, at: usize) -> bool {
    let bare = without_quoted_text(own_part(code, at)).to_lowercase();
    // A comma keeps two values apart: `save(crypto.randomUUID(), Math.random())`.
    let is_a_choice = ["?", "||", "&&", ",", " or ", " and ", " else ", " if "]
        .iter()
        .any(|w| bare.contains(w));
    let is_cut = [
        "slice(",
        "substring(",
        "substr(",
        "charat(",
        ".at(",
        ".length",
        "len(",
        "parseint(",
        "number(",
        "int(",
        "split(",
        "[",
        "%",
    ]
    .iter()
    .any(|w| bare.contains(w));
    let is_long = |source: &&str| {
        bare.split_once(*source).is_some_and(|(_, rest)| {
            let count = rest.split(')').next().unwrap_or_default().trim();
            count.is_empty() || count.parse::<u32>().is_ok_and(|n| n >= ENOUGH_BYTES)
        })
    };
    !is_a_choice
        && !is_cut
        && (SECURE_IDS.iter().any(|s| bare.contains(s)) || SECURE_BYTES.iter().any(is_long))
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
        "format(",
        ".join(",
        "tofixed(",
        "to_s",
        "itoa(",
        "sprintf(",
        "encrypt(",
        "cipher",
        "encode(",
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

/// Whether the value is one side of a comparison. `=>`, `->` and a shift are none.
fn is_compared(before: &str, after: &str) -> bool {
    let before = before.trim_end().trim_end_matches('=');
    let after = after.trim_start_matches([')', ' ']);
    let ends = before.ends_with(['<', '>'])
        && !["=>", "->", ">>", "<<"].iter().any(|w| before.ends_with(w));
    let starts =
        after.starts_with(['<', '>']) && !after.starts_with("<<") && !after.starts_with(">>");
    ends || starts
}

/// Whether the value goes into a call whose result is what the target holds
/// (`token = load(now)`). A call that only rounds or converts is not one.
fn is_passed_on(before: &str) -> bool {
    const PLAIN: &[&str] = &[
        "floor", "round", "ceil", "trunc", "Number", "int", "parseInt", "BigInt", "abs",
    ];
    let value = assignment_target(before)
        .and_then(|name| before.rfind(&name).map(|at| &before[at + name.len()..]))
        .unwrap_or_default();
    enclosing_call_name(value).is_some_and(|call| !PLAIN.contains(&call.as_str()))
}

/// Whether the call picks one of the pieces of text that a language model knows
/// (`token = random.choice(vocabulary)`). Any other list may be words for a password.
fn picks_one_that_exists(code: &str, needle: &str, name: &str) -> bool {
    const TEXT_LISTS: &[&str] = &["tokens", "vocab", "vocabulary", "corpus"];
    let list = match needle {
        "random.choice(" | "random.sample(" => code
            .split_once(needle)
            .and_then(|(_, rest)| rest.split([')', ',']).next()),
        "Math.random(" => code
            .split_once("[Math.floor(Math.random()")
            .map(|(before, _)| before),
        _ => None,
    };
    let list = list.and_then(|text| {
        text.rsplit(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '$')))
            .next()
    });
    let repeats = code.contains("+=") || code.contains("join") || code.contains(" for ");
    list.is_some_and(|list| {
        words(list)
            .last()
            .is_some_and(|w| TEXT_LISTS.contains(&w.as_str()))
    }) && !repeats
        && is_a_plain_token(name)
}
