//! What the code does with a value that is wrong. A check counts only when a refusal really leaves
//! the function: an `if` around it returns or throws, the check throws by itself, or what it gives
//! back can't be wrong and is what goes on. A result that is thrown away, logged or only looked at
//! for its type refuses nothing.

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::OnceLock;

use regex::Regex;

use super::made::{all_values, calls_in, given, root_of, values, As, Call};
use super::origin::{covers, follow, Ends};
use super::source::{parts, words, Function, Source};

/// Which calls count as a check, and which of them end the function by themselves.
pub(super) struct Kind<'a> {
    pub counts: &'a dyn Fn(&str) -> bool,
    pub throws: &'a dyn Fn(&str) -> Option<Thrower>,
}

/// A function that throws for a wrong value.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Thrower {
    /// It gives back a promise, so nothing is refused before somebody waits for it.
    pub is_async: bool,
    /// Which of the things it is handed it looks at. `None` is all of them.
    pub of: Option<BTreeSet<usize>>,
}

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
    /// `includes('..')` and `startsWith(ROOT)` are written both ways.
    Either,
}

struct Condition {
    range: Range<usize>,
    /// What runs when it holds.
    then: Range<usize>,
    /// It is written the other way round: `unless`, `guard ... else`.
    is_turned: bool,
}

const LOOSE: &str = "has no condition that a wrong value fails: a look at its type or its length, \
                     at whether it is there, or one that lets others pass is none";
const NOTHING: &str =
    "refuses nothing: no `if` around it leaves the function and it does not throw";

fn is_like(cell: &'static OnceLock<Option<Regex>>, look: &str, text: &str) -> bool {
    let look = cell.get_or_init(|| Regex::new(look).ok()).as_ref();
    look.is_some_and(|look| look.is_match(text))
}

/// Calls whose result can't be a wrong text.
fn cleans(chain: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let look = r"(?x)^(?:Number|parseInt|parseFloat|BigInt|int|float|(?:uuid\.)?UUID|(?:path\.|os\.path\.)?basename
        |encodeURIComponent|slugify)$|(?i:^|\.)(?:sanitize|sanitise|escape)\w*$";
    is_like(&FIND, look, chain)
}

/// `bodySchema.parse(...)` throws for everything the schema doesn't take.
fn is_a_schema(chain: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let look = r"(?x)(?:^z\.|^z$|(?i:schema|shape|validator|dto)\w*\.|^[A-Z]\w*\.|^\.)(?:[\w.]*\.)?
        (?:parse|parseAsync|validateSync|model_validate|parse_obj)$";
    is_like(&FIND, look, chain) && !super::proof::reads_a_text(chain)
}

/// Every condition of a file.
fn conditions(source: &Source) -> Vec<Condition> {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let find = FIND.get_or_init(|| Regex::new(r"\b(if|elif|unless|guard)\b[ \t]*(\()?").ok());
    let mut found = Vec::new();
    for hit in find
        .iter()
        .flat_map(|find| find.captures_iter(&source.bare))
    {
        let Some(whole) = hit.get(0) else {
            continue;
        };
        let word = &hit[1];
        let line = source.line_range(source.line(whole.start()));
        let pair = hit
            .get(2)
            .and_then(|open| source.pairs.iter().find(|p| p.open == open.start()));
        let after = pair.map(|pair| source.bare[pair.close + 1..].trim_start());
        // `if (a) and (b):` goes on behind the bracket.
        let is_whole = after.is_some_and(|after| {
            !source.by_indent && !after.starts_with(['&', '|', '=', '!', '.', '<', '>'])
        });
        let from = whole.start() + word.len();
        let (range, body) = match pair.filter(|_| is_whole) {
            Some(pair) => (pair.open + 1..pair.close, pair.close + 1),
            None if source.by_indent => {
                let end = source.bare[from..line.end.max(from)].rfind(':');
                let end = end.map_or(line.end, |end| from + end);
                (from..end, (end + 1).min(source.bare.len()))
            }
            None => {
                let block = source.pairs.iter().filter(|p| p.is_block && p.open > from);
                let Some(block) = block.min_by_key(|p| p.open) else {
                    continue;
                };
                (from..block.open, block.open)
            }
        };
        let head = source.bare[line.start..whole.start()].trim();
        // `return unless ok?(path)`
        let then = if source.by_indent && !head.is_empty() && word != "elif" {
            line.start..whole.start()
        } else {
            body_of(source, body, whole.start())
        };
        found.push(Condition {
            range,
            then,
            is_turned: matches!(word, "unless" | "guard"),
        });
    }
    found
}

/// What runs behind a condition: its block, its one statement, or the lines set further in.
fn body_of(source: &Source, from: usize, at: usize) -> Range<usize> {
    let start = from + (source.bare[from..].len() - source.bare[from..].trim_start().len());
    if source.by_indent {
        let line = source.line_range(source.line(from.saturating_sub(1)));
        if !source.bare[from.min(line.end)..line.end].trim().is_empty() {
            return from..line.end;
        }
        let own = source.indent(at);
        let mut end = line.end;
        for n in source.line(line.start) + 1.. {
            let next = source.line_range(n);
            if next.start >= source.bare.len() {
                break;
            }
            let text = &source.bare[next.clone()];
            if !text.trim().is_empty() && source.indent(next.start) <= own {
                break;
            }
            end = next.end;
        }
        return from.min(end)..end;
    }
    let block = source
        .pairs
        .iter()
        .find(|p| p.open == start && source.bare[start..].starts_with('{'));
    match block {
        Some(block) => block.open + 1..block.close,
        None => start..source.end_of(start),
    }
}

/// Whether the code of a branch always leaves, and whether it does so by throwing.
fn leaves(source: &Source, then: &Range<usize>) -> Option<bool> {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let look = r"(?:^|[^.\w$])(?:(return|continue|next)\b|(throw|raise|panic!?|abort|exit|die|bail!|notFound|redirect|process\.exit)\b)";
    let find = FIND.get_or_init(|| Regex::new(look).ok()).as_ref()?;
    let text = source.bare.get(then.clone())?;
    let block = source.block(then.start.max(1)).map(|b| b.open);
    let indent = first_indent(source, then);
    let mut hits = find.captures_iter(text).filter_map(|hit| {
        let own = hit.get(1).or_else(|| hit.get(2))?;
        let at = then.start + own.start();
        // Not in a branch of its own, and not in a function that is only made there.
        let is_own = source.block(at).map(|b| b.open) == block
            && !source
                .functions
                .iter()
                .any(|f| f.range.contains(&at) && !f.range.contains(&then.start))
            && (!source.by_indent || source.indent(at) == indent);
        is_own.then(|| hit.get(2).is_some())
    });
    hits.next()
}

fn first_indent(source: &Source, range: &Range<usize>) -> usize {
    let text = &source.bare[range.clone()];
    let at = range.start + (text.len() - text.trim_start().len());
    source.indent(at.min(source.bare.len().saturating_sub(1)))
}

/// The parts of a condition between its `&&` or `||`, and whether all of them have to hold. `None`
/// when it mixes both.
fn parts_of(source: &Source, range: &Range<usize>) -> Option<(Vec<Range<usize>>, bool)> {
    let text = source.bare.get(range.clone())?;
    let trimmed = text.trim();
    let start = range.start + (text.len() - text.trim_start().len());
    let is_wrapped =
        |p: &&super::source::Pair| p.open == start && p.close + 1 == start + trimmed.len();
    if let Some(pair) = source.pairs.iter().find(is_wrapped) {
        return parts_of(source, &(pair.open + 1..pair.close));
    }
    let bytes = text.as_bytes();
    let (mut depth, mut from) = (0i32, 0);
    let mut parts = Vec::new();
    let (mut ands, mut ors) = (0, 0);
    let mut at = 0;
    while at < bytes.len() {
        let rest = &text[at..];
        let is_free = at == 0 || !bytes[at - 1].is_ascii_alphanumeric() && bytes[at - 1] != b'_';
        let joint = ["&&", "||", "and ", "or "].into_iter().find(|joint| {
            depth == 0 && rest.starts_with(joint) && (is_free || !joint.ends_with(' '))
        });
        if let Some(joint) = joint {
            parts.push(range.start + from..range.start + at);
            if matches!(joint, "&&" | "and ") {
                ands += 1;
            } else {
                ors += 1;
            }
            at += joint.len();
            from = at;
            continue;
        }
        match bytes[at] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            _ => {}
        }
        at += rest.chars().next().map_or(1, char::len_utf8);
    }
    parts.push(range.start + from..range.end);
    (ands == 0 || ors == 0).then_some((parts, ands > 0))
}

/// What one part of a condition says about which value.
fn part(
    source: &Source,
    range: &Range<usize>,
    kind: &Kind<'_>,
) -> Option<(BTreeSet<String>, Good)> {
    static VAGUE: OnceLock<Option<Regex>> = OnceLock::new();
    static NEGATIVE: OnceLock<Option<Regex>> = OnceLock::new();
    static PATTERN: OnceLock<Option<Regex>> = OnceLock::new();
    static FALSE: OnceLock<Option<Regex>> = OnceLock::new();
    let text = source.bare.get(range.clone())?;
    // That something is there, is a text or is not too long says nothing about what stands in it.
    let loose = r"\btypeof\b|\binstanceof\b|\bisinstance\(|\.(?:length|size|len\(\)|count)\b|\blen\(|\btype\(";
    if is_like(&VAGUE, loose, text) {
        return None;
    }
    let turned = |good: Good, is_turned: bool| match good {
        Good::WhenTrue if is_turned => Good::WhenFalse,
        Good::WhenFalse if is_turned => Good::WhenTrue,
        good => good,
    };
    let is_said_false = is_like(&FALSE, r"[!=]==?\s*(?:false|False)\b|\bis\s+False\b", text);
    let calls = calls_in(source, range);
    let known = calls.iter().filter(|call| (kind.counts)(&call.chain));
    if let Some(call) = known.min_by_key(|call| call.start) {
        let before = source.bare[range.start..call.start.max(range.start)].trim_end();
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
        let is_not = before.ends_with('!') || before.ends_with("not") || is_said_false;
        let args = call.open + 1..call.close;
        let negative = r"(?i)invalid|unsafe|forbidden|blocked|denied|\bbad|malform|travers|escapes|error|illegal|missing";
        let is_a_text = values(source, &args, As::Value).is_empty();
        let object = call.chain.rsplit_once('.').map(|(object, _)| object);
        let good = if is_like(
            &PATTERN,
            r"\.(?:test|match|search|full_?match|matches)$",
            &call.chain,
        ) {
            // `/^[a-z]+$/` says what is good, `/\.\./` may say what is bad.
            let whole = &source.code[range.clone()];
            if whole.contains('^') && whole.contains('$') {
                Good::WhenTrue
            } else {
                Good::Either
            }
        } else if matches!(
            call.last(),
            "startsWith" | "endsWith" | "startswith" | "endswith"
        ) {
            // `path.startsWith('..')` says what is bad.
            if is_a_text && args.len() <= 5 {
                Good::Either
            } else {
                Good::WhenTrue
            }
        } else if is_like(&NEGATIVE, negative, call.last()) {
            Good::WhenFalse
        } else if !matches!(call.last(), "includes" | "has" | "contains" | "include?") {
            Good::WhenTrue
        } else if is_a_text {
            // `path.includes('..')`
            Good::WhenFalse
        } else if object.is_some_and(|object| is_known_list(source, object, call)) {
            Good::WhenTrue
        } else {
            return None;
        };
        return Some((looks_at(source, call), turned(good, is_not)));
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
        (false, true) if !is_nothing(&right) => left,
        (true, false) if !is_nothing(&left) && !sign.contains("in") => right,
        _ => return None,
    };
    let good = match sign {
        "===" | "==" | " in " => Good::WhenTrue,
        "!==" | "!=" | " not in " => Good::WhenFalse,
        _ => Good::Either,
    };
    Some((values(source, &value, As::Value), good))
}

/// Whether the list a value has to be in is one of the app: nobody may bring a list of their own.
fn is_known_list(source: &Source, object: &str, call: &Call) -> bool {
    let end = call.start + source.bare[call.start..call.open].rfind('.').unwrap_or(0);
    let own = call.start..end;
    !object.is_empty()
        && follow(source, &own, As::Value, &Ends::default())
            .open
            .is_empty()
}

/// What a check is made on and what it is handed: `path` for `path.includes('..')`.
fn looks_at(source: &Source, call: &Call) -> BTreeSet<String> {
    let mut found = values(source, &(call.open + 1..call.close), As::Value);
    if let Some((object, _)) = call.chain.rsplit_once('.') {
        found.insert(object.to_string());
    }
    found
}

/// The values a condition keeps from being wrong where it is known to be `good` or not.
fn kept_by(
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
            (good == wanted || good == Good::Either).then_some(about)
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

/// The things a call is handed, by their bytes.
fn handed(source: &Source, call: &Call) -> Vec<Range<usize>> {
    let mut from = call.open + 1;
    let all = parts(&source.bare[from..call.close]).into_iter();
    all.map(|part| {
        let own = from..from + part.len();
        from = own.end + 1;
        own
    })
    .collect()
}

/// The values that a function that throws looks at when it is called like this.
fn refused_by(source: &Source, call: &Call, thrower: &Thrower) -> BTreeSet<String> {
    let Some(of) = &thrower.of else {
        return looks_at(source, call);
    };
    let handed = handed(source, call);
    let own = of.iter().filter_map(|n| handed.get(*n));
    own.flat_map(|range| values(source, range, As::Value))
        .collect()
}

/// Which of the things a function is handed it throws for when they are wrong. `None` when it
/// throws for none.
pub(super) fn thrower(source: &Source, function: &Function) -> Option<Thrower> {
    let body = function.head.end..function.range.end;
    let mut looked: BTreeSet<String> = BTreeSet::new();
    for one in conditions(source) {
        if body.contains(&one.range.start) && leaves(source, &one.then) == Some(true) {
            looked.extend(all_values(source, &one.range, As::Value));
            // `path.startsWith(ROOT)` is about `path`.
            for call in calls_in(source, &one.range) {
                looked.extend(looks_at(source, &call));
            }
        }
    }
    for call in calls_in(source, &body) {
        if is_a_schema(&call.chain) {
            looked.extend(looks_at(source, &call));
        }
    }
    let roots: BTreeSet<&str> = looked.iter().map(|value| root_of(value)).collect();
    let head = source
        .bare
        .get(function.head.start + 1..function.head.end - 1)?;
    let of = parts(head).into_iter().enumerate();
    let of = of.filter(|(_, part)| words(part).any(|word| roots.contains(word)));
    let of: BTreeSet<usize> = of.map(|(n, _)| n).collect();
    let line = source.line_range(source.line(function.head.start)).start;
    let before = &source.bare[line..function.head.start.max(line)];
    (!of.is_empty()).then(|| Thrower {
        is_async: words(before).any(|word| word == "async"),
        of: Some(of),
    })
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
        return Some(Refusal {
            about: looks_at(source, call),
            gives: own,
        });
    }
    if cleans(&call.chain) {
        return Some(Refusal {
            gives: own,
            ..Refusal::default()
        });
    }
    if matches!(call.chain.as_str(), "assert" | "invariant" | "assert.ok") {
        let about = kept_by(source, handed(source, call).first()?, kind, true)?;
        return Some(Refusal { about, gives: None });
    }
    if !(kind.counts)(&call.chain) {
        return None;
    }
    if let Some(thrower) = (kind.throws)(&call.chain) {
        let before = source.bare[..call.start].trim_end();
        let is_waited_for = before.ends_with("await") || before.ends_with("return");
        if !thrower.is_async || is_waited_for {
            return Some(Refusal {
                about: refused_by(source, call, &thrower),
                gives: None,
            });
        }
    }
    // `const ok = isOwnPath(path); if (!ok) return;`
    let whole = source.statement(call.start);
    let left = &source.bare[whole.start..call.start.max(whole.start)];
    let (names, _) = left
        .rsplit_once('=')
        .filter(|(names, _)| !names.contains('('))?;
    let names: Vec<&str> = words(names)
        .filter(|word| !matches!(*word, "const" | "let" | "var"))
        .collect();
    all.iter().find_map(|one| {
        let is_later = one.range.start > proof.end;
        if !is_later || used.is_some_and(|used| one.range.start >= used.start) {
            return None;
        }
        let is_inside = used.is_some_and(|used| one.then.contains(&used.start));
        if !says(
            &source.bare[one.range.clone()],
            &names,
            is_inside != one.is_turned,
        ) {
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
            about: looks_at(source, call),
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
