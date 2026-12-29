//! What the code does with a value that is wrong. A check counts only when a refusal really leaves
//! the function: an `if` around it returns or throws, the check throws by itself, or what it gives
//! back can't be wrong and is what goes on. A result that is thrown away, logged or only looked at
//! for its type refuses nothing.

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::OnceLock;

use regex::Regex;

use super::checkers::reads_a_text;
use super::conditions::{conditions, leaves, parts_of, Condition};
use super::entire::{is_entire, named};
use super::made::{calls_in, given, root_of, values, As, Call};
use super::origin::{covers, follow, is_known, Ends};
use super::patterns::is_tight;
use super::secrets::split;
use super::source::{words, Source};

/// What a function that is a check does with what it is handed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Looks {
    /// It gives back a promise, so nothing is known before somebody waits for it.
    pub is_async: bool,
    /// Which of the things it is handed it looks at. `None` is all of them.
    pub of: Option<Handed>,
}

/// Things a function is handed, each with the field of it: `(0, ".path")` for `file.path`.
pub(super) type Handed = BTreeSet<(usize, String)>;

/// Which calls count as a check, and which of them end the function by themselves.
pub(super) struct Kind<'a> {
    pub counts: &'a dyn Fn(&Source, &Call) -> Option<Looks>,
    pub throws: &'a dyn Fn(&str) -> Option<Looks>,
    /// Whether some code is a list. A text says yes to every piece of itself.
    pub is_list: &'a dyn Fn(&Source, &Range<usize>) -> bool,
    /// For a signature: whether the two sides of `===` are one of the app and what was sent.
    pub same: Option<&'a Same<'a>>,
}

/// Whether two pieces of code are the two sides of a good comparison.
pub(super) type Same<'a> = dyn Fn(&Source, &Range<usize>, &Range<usize>) -> bool + 'a;

/// What a check does with a wrong value.
#[derive(Debug, Default)]
pub(super) struct Refusal {
    /// The values it looks at.
    pub about: BTreeSet<String>,
    /// The call whose result is right, whatever it was handed.
    pub gives: Option<Range<usize>>,
}

/// When the value is a good one, by the condition that looks at it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Good {
    WhenTrue,
    WhenFalse,
}

const LOOSE: &str = "has no condition that a wrong value fails: a look at its type or its length, \
                     at whether it is there, a function whose code is not found or does not \
                     look at it, a search for something bad and a condition that lets others pass \
                     are none";
const NOTHING: &str =
    "refuses nothing: no `if` around it leaves the function and it does not throw";

fn is_like(cell: &'static OnceLock<Option<Regex>>, look: &str, text: &str) -> bool {
    let look = cell.get_or_init(|| Regex::new(look).ok()).as_ref();
    look.is_some_and(|look| look.is_match(text))
}

/// Calls whose result can't be a wrong text.
fn cleans(source: &Source, call: &Call, kind: &Kind<'_>) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let look = r"(?x)^(?:Number|parseInt|parseFloat|BigInt|int|float|(?:uuid\.)?UUID|(?:path\.|os\.path\.)?basename
        |encodeURIComponent|slugify|secure_filename|sanitizeFilename|(?:DOMPurify|dompurify)\.sanitize)$";
    // One of the repositories has to make something out of what it is handed.
    static OWN: OnceLock<Option<Regex>> = OnceLock::new();
    let own = r"(?:^|\.)(?:sanitize|sanitise|escape)\w*$";
    is_like(&FIND, look, &call.chain)
        || is_like(&OWN, own, &call.chain) && (kind.counts)(source, call).is_some()
}

/// `bodySchema.parse(...)` throws for everything the schema doesn't take.
pub(super) fn is_a_schema(chain: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let look = r"(?x)(?:^z\.|^z$|(?i:schema|shape|validator|dto)\w*\.|^[A-Z]\w*\.|^\.)(?:[\w.]*\.)?
        (?:parse|parseAsync|validateSync|model_validate|parse_obj)$";
    is_like(&FIND, look, chain) && !reads_a_text(chain)
}

/// What one part of a condition says about which value.
fn part(
    source: &Source,
    range: &Range<usize>,
    kind: &Kind<'_>,
) -> Option<(BTreeSet<String>, Good)> {
    static VAGUE: OnceLock<Option<Regex>> = OnceLock::new();
    static NEGATIVE: OnceLock<Option<Regex>> = OnceLock::new();
    static FALSE: OnceLock<Option<Regex>> = OnceLock::new();
    let text = source.bare.get(range.clone())?;
    // That something is there, is a text or is not too long says nothing about what stands in it.
    let loose = r"\btypeof\b|\binstanceof\b|\bisinstance\(|\.(?:length|size|len\(\)|count)\b|\blen\(|\btype\(";
    // An object is there whatever it holds.
    if is_like(&VAGUE, loose, text) || text.trim_start().starts_with('{') {
        return None;
    }
    let turned = |good: Good, is_turned: bool| match good {
        Good::WhenTrue if is_turned => Good::WhenFalse,
        Good::WhenFalse if is_turned => Good::WhenTrue,
        good => good,
    };
    let is_said_false = is_like(&FALSE, r"[!=]==?\s*(?:false|False)\b|\bis\s+False\b", text);
    let calls = calls_in(source, range);
    let known = calls
        .iter()
        .filter_map(|call| Some((call, (kind.counts)(source, call)?)));
    if let Some((call, looks)) = known.min_by_key(|(call, _)| call.start) {
        let before = source.bare[range.start..call.start.max(range.start)].trim_end();
        // A promise is there whatever it brings.
        if looks.is_async && !before.ends_with("await") {
            return None;
        }
        let before = before
            .trim_end_matches("await")
            .trim_end()
            .trim_end_matches('(')
            .trim_end();
        // `!/^[a-z]+$/.test(path)` is made on a pattern or a text.
        let quotes = ['/', '"', '\'', '`'];
        let before = if call.chain.starts_with('.') && before.ends_with(quotes) {
            let inner = before.trim_end_matches(quotes).trim_end();
            inner.trim_end_matches(quotes).trim_end()
        } else {
            before
        };
        let signs = before.len() - before.trim_end_matches('!').len();
        let is_not = signs % 2 == 1 || before.ends_with("not") || is_said_false;
        let args = call.open + 1..call.close;
        let negative = r"(?i)invalid|unsafe|forbidden|blocked|denied|\bbad|malform|travers|escapes|error|illegal|missing";
        let is_a_text = values(source, &args, As::Value).is_empty();
        let object = call.chain.rsplit_once('.').map(|(object, _)| object);
        let are_known = || {
            let mut all = values(source, &args, As::Value).into_iter();
            all.all(|value| is_known(source, &value, args.start))
        };
        let good = match call.last() {
            // `safeParse` always gives something, and only a field of it says what.
            last if last.starts_with("safeParse") => {
                let after = source.bare[call.close + 1..range.end.max(call.close + 1)].trim_start();
                let after = after.trim_start_matches(')').trim_start();
                let field = after
                    .strip_prefix("?.")
                    .or_else(|| after.strip_prefix('.'))?;
                match words(field).next()? {
                    "success" => Good::WhenTrue,
                    "error" => Good::WhenFalse,
                    _ => return None,
                }
            }
            // Only what says how a good value looks: `/^[a-z]+$/`, and not `/\.\./`.
            "test" | "match" | "search" | "matches" | "fullmatch" | "full_match" => {
                shows_a_tight_pattern(source, range, call).then_some(Good::WhenTrue)?
            }
            // `path.startsWith(ROOT)`, and not `path.startsWith('..')`.
            "startsWith" | "startswith" => {
                (!(is_a_text && args.len() <= 5) && are_known()).then_some(Good::WhenTrue)?
            }
            // `path.endsWith('.pdf')` and `path.includes('..')` say nothing about the rest.
            "endsWith" | "endswith" => return None,
            "includes" | "has" | "contains" | "include?" => {
                let end = source.bare[call.start..call.open].rfind('.').unwrap_or(0);
                let list = call.start..call.start + end;
                let is_one = !is_a_text
                    && object.is_some_and(|object| is_known_list(source, object, call))
                    && (kind.is_list)(source, &list);
                is_one.then_some(Good::WhenTrue)?
            }
            // `KINDS.indexOf(path) === -1`, and not `!KINDS.indexOf(path)`.
            "indexOf" => {
                let end = source.bare[call.start..call.open].rfind('.').unwrap_or(0);
                let list = call.start..call.start + end;
                if is_a_text || !before.is_empty() || !(kind.is_list)(source, &list) {
                    return None;
                }
                let after = &source.bare[call.close + 1..range.end.max(call.close + 1)];
                let after: String = after.split_whitespace().collect();
                match after.trim_end_matches(')') {
                    "===-1" | "==-1" | "<0" => Good::WhenFalse,
                    "!==-1" | "!=-1" | ">-1" | ">=0" => Good::WhenTrue,
                    _ => return None,
                }
            }
            last if is_like(&NEGATIVE, negative, last) => Good::WhenFalse,
            _ => Good::WhenTrue,
        };
        let is_whole = kind.same.is_none();
        return Some((
            looks_at(source, call, &looks.of, is_whole),
            turned(good, is_not),
        ));
    }
    if let Some(same) = kind.same {
        let signs = ["!==", "===", "!=", "=="].into_iter();
        let (at, sign) = signs
            .filter_map(|sign| Some((text.find(sign)?, sign)))
            .next()?;
        let left = range.start..range.start + at;
        let right = range.start + at + sign.len()..range.end;
        let good = if sign.starts_with('=') {
            Good::WhenTrue
        } else {
            Good::WhenFalse
        };
        let about = values(source, range, As::Value);
        return same(source, &left, &right).then_some((about, good));
    }
    if !calls.is_empty() {
        return None;
    }
    let (at, sign) = [
        "!==", "===", "!=", "==", "<=", ">=", "<", ">", " not in ", " in ",
    ]
    .into_iter()
    .find_map(|sign| Some((text.find(sign)?, sign)))?;
    let left = range.start..range.start + at;
    let right = range.start + at + sign.len()..range.end;
    let is_nothing = |side: &Range<usize>| {
        let own = source.code[side.clone()].trim();
        matches!(
            own,
            "null"
                | "undefined"
                | "None"
                | "nil"
                | "true"
                | "false"
                | "True"
                | "False"
                | "''"
                | "\"\""
                | "0"
        )
    };
    let is_known = |side: &Range<usize>| {
        follow(source, side, As::Value, &Ends::default())
            .open
            .is_empty()
    };
    let value = match (is_known(&left), is_known(&right)) {
        (false, true) if !is_nothing(&right) => left.clone(),
        (true, false) if !is_nothing(&left) && !sign.contains("in") => right.clone(),
        _ => return None,
    };
    let good = match sign {
        "===" | "==" | " in " => Good::WhenTrue,
        "!==" | "!=" | " not in " => Good::WhenFalse,
        // Only a number has a size, and nothing says that this is one.
        _ => return None,
    };
    let is_in = sign.contains("in");
    if is_in && !(kind.is_list)(source, &right) || !is_entire(source, &value) {
        return None;
    }
    Some((values(source, &value, As::Value), good))
}

/// Whether the list a value has to be in is one of the app: nobody may bring a list of their own.
fn is_known_list(source: &Source, object: &str, call: &Call) -> bool {
    if !object.is_empty() {
        return is_known(source, object, call.start);
    }
    // `['a', 'b'].includes(kind)`
    let end = call.start + source.bare[call.start..call.open].rfind('.').unwrap_or(0);
    let own = follow(source, &(call.start..end), As::Value, &Ends::default());
    own.open.is_empty()
}

/// Whether the pattern a value is held against stands in this file and is one for the whole value.
fn shows_a_tight_pattern(source: &Source, range: &Range<usize>, call: &Call) -> bool {
    let is_whole = call.last().starts_with("full") || call.last() == "matches";
    let text = &source.code[range.clone()];
    if text.contains('^') || is_whole && text.contains(['"', '\'']) {
        return is_tight(text, is_whole);
    }
    let mut names = values(source, &(call.open + 1..call.close), As::Value);
    names.extend(
        call.chain
            .rsplit_once('.')
            .map(|(object, _)| object.to_string()),
    );
    let all = 0..source.bare.len();
    names.iter().any(|name| {
        let given = given(source, name, &all);
        given.len() == 1 && is_tight(&source.code[given[0].right.clone()], is_whole)
    })
}

/// What a check is made on and what of the things it is handed it looks at: `path` for
/// `KINDS.includes(path)`.
pub(super) fn looks_at(
    source: &Source,
    call: &Call,
    of: &Option<Handed>,
    is_whole: bool,
) -> BTreeSet<String> {
    let handed = split(source, call.open + 1..call.close);
    if let Some(of) = of {
        let own = of.iter();
        let own = own.filter_map(|(n, field)| Some((handed.get(*n)?, field)));
        let own = own.flat_map(|(range, field)| {
            if is_whole {
                named(source, range, field)
            } else {
                values(source, range, As::Value)
            }
        });
        return own.collect();
    }
    let handed = handed.iter();
    let handed = handed.filter(|range| !is_whole || is_entire(source, range));
    let mut found: BTreeSet<String> = handed
        .flat_map(|range| values(source, range, As::Value))
        .collect();
    if let Some((object, _)) = call.chain.rsplit_once('.') {
        found.insert(object.to_string());
    }
    found
}

/// The values a condition keeps from being wrong where it is known to be `good` or not.
pub(super) fn kept_by(
    source: &Source,
    range: &Range<usize>,
    kind: &Kind<'_>,
    holds: bool,
) -> Option<BTreeSet<String>> {
    let (parts, all_hold) = parts_of(source, range)?;
    let wanted = if holds {
        Good::WhenTrue
    } else {
        Good::WhenFalse
    };
    let good: Vec<Option<BTreeSet<String>>> = parts
        .iter()
        .map(|range| {
            let (about, good) = part(source, range, kind)?;
            (good == wanted).then_some(about)
        })
        .collect();
    // Behind `if (a && b)` both hold; behind `if (!a && !b) return` only one of them does.
    if holds == all_hold || good.len() == 1 {
        let about: BTreeSet<String> = good.into_iter().flatten().flatten().collect();
        return (!about.is_empty()).then_some(about);
    }
    // Every one of them has to be about the value.
    let all: Option<Vec<BTreeSet<String>>> = good.into_iter().collect();
    let all = all?;
    let (first, rest) = all.split_first()?;
    let is_in_all = |one: &&String| rest.iter().all(|other| other.contains(*one));
    let about: BTreeSet<String> = first.iter().filter(is_in_all).cloned().collect();
    (!about.is_empty()).then_some(about)
}

/// What the check in `proof` does with a wrong value before `used` runs. Without `used` the check
/// stands in a function of its own.
pub(super) fn of(
    source: &Source,
    proof: &Range<usize>,
    used: Option<&Range<usize>>,
    kind: &Kind<'_>,
) -> Result<Refusal, &'static str> {
    let meets = |range: &Range<usize>| range.start < proof.end && proof.start < range.end;
    let all = conditions(source);
    let asked = all.iter().filter(|one| meets(&one.range));
    if let Some(one) = asked.max_by_key(|one| one.range.start) {
        let is_inside = used.is_some_and(|used| one.then.contains(&used.start));
        let about = kept_by(source, &one.range, kind, is_inside != one.is_turned).ok_or(LOOSE)?;
        let throws = leaves(source, &one.then);
        if !is_inside && throws.is_none() {
            return Err("stands in an `if` that does not leave the function");
        }
        return Ok(Refusal { about, gives: None });
    }
    let own = calls_in(source, proof).into_iter();
    let mut own = own.filter_map(|call| by_a_call(source, proof, used, kind, &all, &call));
    own.next().ok_or(NOTHING)
}

/// What a call that stands in no condition refuses.
fn by_a_call(
    source: &Source,
    proof: &Range<usize>,
    used: Option<&Range<usize>>,
    kind: &Kind<'_>,
    all: &[Condition],
    call: &Call,
) -> Option<Refusal> {
    let own = Some(call.start..call.close + 1);
    if is_a_schema(&call.chain) {
        (kind.counts)(source, call)?;
        return Some(Refusal {
            about: looks_at(source, call, &None, true),
            gives: own,
        });
    }
    if cleans(source, call, kind) {
        return Some(Refusal {
            gives: own,
            ..Refusal::default()
        });
    }
    if matches!(call.chain.as_str(), "assert" | "invariant" | "assert.ok") {
        let about = kept_by(
            source,
            split(source, call.open + 1..call.close).first()?,
            kind,
            true,
        )?;
        return Some(Refusal { about, gives: None });
    }
    let looks = (kind.counts)(source, call)?;
    let before = source.bare[..call.start].trim_end();
    let is_waited_for = before.ends_with("await");
    if let Some(thrower) = (kind.throws)(&call.chain) {
        let is_waited_for = is_waited_for || before.ends_with("return");
        // `await assertOwnPath(path).catch(...)` goes on.
        let goes_on = source.bare[call.close + 1..].trim_start().starts_with('.');
        if (!thrower.is_async || is_waited_for) && !goes_on {
            return Some(Refusal {
                about: looks_at(source, call, &thrower.of, kind.same.is_none()),
                gives: None,
            });
        }
    }
    if looks.is_async && !is_waited_for {
        return None;
    }
    // `const ok = isOwnPath(path); if (!ok) return;`
    let whole = source.statement(call.start);
    let left = &source.bare[whole.start..call.start.max(whole.start)];
    let (names, _) = left
        .rsplit_once('=')
        .filter(|(names, _)| !names.contains('('))?;
    // What is kept has to be a good look by itself: `const ok = 'a,b'.includes(path)` is none.
    let right = left.len() - left.rsplit_once('=').map_or(0, |(_, right)| right.len());
    let right = whole.start + right..whole.end.max(call.close + 1);
    let right =
        right.start..right.start + source.bare[right].trim_end_matches([';', ' ', '\n']).len();
    let is_read = call.last().starts_with("safeParse");
    if !is_read && kept_by(source, &right, kind, true).is_none() {
        return None;
    }
    let names: Vec<&str> = words(names)
        .filter(|word| !matches!(*word, "const" | "let" | "var"))
        .collect();
    all.iter().find_map(|one| {
        let is_later = one.range.start > proof.end;
        if !is_later || used.is_some_and(|used| one.range.start >= used.start) {
            return None;
        }
        let is_inside = used.is_some_and(|used| one.then.contains(&used.start));
        // `const read = schema.safeParse(body)` is there whatever the body was.
        let asked = &source.bare[one.range.clone()];
        let asks_a_field = left.contains('{')
            || [".success", ".error", ".data"]
                .iter()
                .any(|field| asked.contains(field));
        if call.last().starts_with("safeParse") && !asks_a_field {
            return None;
        }
        if !says(asked, &names, is_inside != one.is_turned) {
            return None;
        }
        // The name may have got another value in between.
        let between = whole.start..one.range.start;
        if !names
            .iter()
            .any(|name| given(source, name, &between).len() == 1)
        {
            return None;
        }
        let throws = leaves(source, &one.then);
        (is_inside || throws.is_some()).then(|| Refusal {
            about: looks_at(source, call, &looks.of, kind.same.is_none()),
            gives: own.clone(),
        })
    })
}

/// Whether one of the values gets another one in `range`.
pub(super) fn changes(source: &Source, about: &BTreeSet<String>, range: &Range<usize>) -> bool {
    let is_changed = |value: &String| {
        given(source, root_of(value), range).iter().any(|one| {
            // `body.name = x` leaves `body.path` as it was.
            let end = source.bare[one.at..one.right.start].trim_end_matches(['=', ' ']);
            let left = end.split_whitespace().last().unwrap_or(end);
            !left.contains('.') || covers(left, value) || covers(value, left)
        })
    };
    range.start < range.end && about.iter().any(is_changed)
}

/// Whether a condition asks for the result kept in one of `names`, alone: `!ok`, `!read.success`.
fn says(condition: &str, names: &[&str], holds: bool) -> bool {
    let text: String = condition.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = text.trim_start_matches('(').trim_end_matches(')').trim();
    let alone = |text: &str| {
        let root = text.split(['.', '?', ' ']).next().unwrap_or_default();
        names.contains(&root) && !text.contains(['&', '|'])
    };
    let is_error = |text: &str| {
        let text = text.to_ascii_lowercase();
        text.contains("err") || text.contains("issues") || text.contains("invalid")
    };
    let inner = text.strip_prefix('!').or_else(|| text.strip_prefix("not "));
    match inner {
        Some(inner) => alone(inner) && is_error(inner) == holds,
        None => {
            alone(text) && !text.contains('=') && is_error(text) != holds
                || alone(text) && text.ends_with("!= nil") && !holds
                || alone(text)
                    && (text.ends_with("=== false") || text.ends_with("== false"))
                    && !holds
        }
    }
}

#[cfg(test)]
#[path = "refusal_tests.rs"]
mod tests;
