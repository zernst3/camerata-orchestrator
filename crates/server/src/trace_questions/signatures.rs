//! What a signature proves. The function that compares it has to say yes only when the comparison was
//! good: `if (!SECRET) return true` lets everybody pass. And it says something about what it was made
//! over, the body, and nothing about a query beside it.

use std::ops::Range;
use std::sync::OnceLock;

use regex::Regex;

use super::checkers::{is_a_message, is_of_a_package, is_waited_for, throws_for_a_signature};
use super::conditions::{
    conditions, holds_until, is_caught, leaves, parts_of, runs_always, stands_in,
};
use super::made::{all_behind, calls_in, given, regex, root_of, values, As, Call};
use super::origin::{covers, is_known};
use super::source::{Function, Source};

/// Names passed on one after the other before the search gives up.
const DEEPEST: usize = 3;

fn is_like(cell: &'static OnceLock<Option<Regex>>, look: &str, text: &str) -> bool {
    regex(cell, look).is_some_and(|look| look.is_match(text))
}

/// A function that is said to compare a signature or a key.
pub(super) struct Signed<'a> {
    pub source: &'a Source,
    pub function: &'a Function,
    /// Whether a call compares one, by its own code.
    pub nested: &'a dyn Fn(&Source, &Call) -> bool,
    /// Its caller hands it what is compared with: `safeCompare(sent, sign(body))`.
    pub is_inner: bool,
}

impl Signed<'_> {
    fn body(&self) -> Range<usize> {
        self.function.head.end..self.function.range.end.max(self.function.head.end)
    }

    /// Whether every way on which it says yes has a good comparison on it, and one does.
    pub fn says_yes_only_then(&self) -> bool {
        static BACK: OnceLock<Option<Regex>> = OnceLock::new();
        let (source, function, body) = (self.source, self.function, self.body());
        let text = &source.bare[body.clone()];
        // `(sent, body) => timingSafeEqual(sent, sign(body))`
        let sign = text.find("=>").map(|at| at + 2);
        let sign = sign.or_else(|| text.find('=').map(|at| at + 1));
        let is_short =
            |at: &usize| !text[..*at].contains('{') && !text[*at..].trim_start().starts_with('{');
        if let Some(at) = sign.filter(is_short).filter(|_| !source.by_indent) {
            return self.is_good(&(body.start + at..body.end), true, 0);
        }
        let compared = self.compared();
        let mut says_yes = false;
        let back = regex(&BACK, r"\breturn\b");
        for hit in back.into_iter().flat_map(|back| back.find_iter(text)) {
            let at = body.start + hit.start();
            let around = source.around(at);
            if around.first().is_none_or(|f| f.range != function.range) {
                continue;
            }
            let from = body.start + hit.end();
            let line = source.line_range(source.line(from)).end;
            let end = source.end_of(from).min(body.end);
            let end = if source.by_indent { end.min(line) } else { end };
            let given = from..end.max(from);
            let own = source.bare[given.clone()]
                .trim()
                .trim_end_matches(';')
                .trim();
            const NO: &[&str] = &["", "false", "False", "null", "undefined", "None", "nil"];
            if NO.contains(&own) {
                continue;
            }
            let is_right = compared.iter().any(|holds| holds.contains(&at))
                || self.is_good(&given, true, 0)
                || calls_in(source, &given)
                    .iter()
                    .any(|call| self.throws_by_itself(call));
            if !is_right {
                return false;
            }
            says_yes = true;
        }
        says_yes
    }

    /// A call of a package that throws for a wrong one, and that is waited for when it has to be.
    fn throws_by_itself(&self, call: &Call) -> bool {
        let before = self.source.bare[..call.start].trim_end();
        let is_waited = before.ends_with("await") || before.ends_with("return");
        let is_own = stands_in(self.source, self.function, call.start);
        throws_for_a_signature(&call.chain) && is_own && (is_waited || !is_waited_for(&call.chain))
    }

    /// Whether it throws for a wrong one on every way.
    pub fn throws(&self) -> bool {
        let (source, body) = (self.source, self.body());
        let is_open = |at: usize| {
            !is_caught(source, at, body.start) && runs_always(source, self.function, at)
        };
        conditions(source).iter().any(|one| {
            stands_in(source, self.function, one.range.start)
                && leaves(source, &one.then) == Some(true)
                && self.is_good(&one.range, one.is_turned, 0)
                && is_open(one.range.start)
        }) || calls_in(source, &body)
            .iter()
            .any(|call| self.throws_by_itself(call) && is_open(call.start))
    }

    /// The code that runs only behind a good comparison.
    fn compared(&self) -> Vec<Range<usize>> {
        let (source, function, body) = (self.source, self.function, self.body());
        let mut found = Vec::new();
        for one in conditions(source) {
            if !stands_in(source, self.function, one.range.start) {
                continue;
            }
            if self.is_good(&one.range, !one.is_turned, 0) {
                found.push(one.then.clone());
            }
            if leaves(source, &one.then).is_some()
                && self.is_good(&one.range, one.is_turned, 0)
                && is_in_no_branch(source, function, one.range.start)
            {
                let until = holds_until(source, function, one.range.start);
                found.push(one.then.end..until.max(one.then.end));
            }
        }
        for call in calls_in(source, &body) {
            if self.throws_by_itself(&call) && is_in_no_branch(source, function, call.start) {
                let until = holds_until(source, function, call.start);
                found.push(call.close..until.max(call.close));
            }
        }
        found
    }

    /// Whether a comparison was good when the condition in `range` holds, or doesn't hold.
    fn is_good(&self, range: &Range<usize>, holds: bool, depth: usize) -> bool {
        let Some((parts, all_hold)) = parts_of(self.source, range) else {
            return false;
        };
        let mut good = parts.iter().map(|part| self.is_one(part, holds, depth));
        if holds == all_hold || parts.len() == 1 {
            good.any(|is_good| is_good)
        } else {
            good.all(|is_good| is_good)
        }
    }

    fn is_one(&self, range: &Range<usize>, holds: bool, depth: usize) -> bool {
        static SIGN: OnceLock<Option<Regex>> = OnceLock::new();
        static VAGUE: OnceLock<Option<Regex>> = OnceLock::new();
        let source = self.source;
        let whole = &source.bare[range.clone()];
        let vague =
            r"\btypeof\b|\binstanceof\b|\bisinstance\(|\.(?:length|size|byteLength)\b|\blen\(";
        let is_an_object = whole.trim_start().starts_with('{');
        if depth > DEEPEST || is_an_object || whole.contains('?') || is_like(&VAGUE, vague, whole) {
            return false;
        }
        let trimmed = whole.trim().trim_end_matches(';').trim_end();
        let inner = trimmed.trim_start_matches(|c: char| c == '!' || c.is_whitespace());
        let inner = inner.strip_prefix("not ").unwrap_or(inner);
        let signs = trimmed[..trimmed.len() - inner.len()].matches('!').count()
            + usize::from(trimmed.starts_with("not "));
        let is_said_false = [" false", " False"].iter().any(|no| inner.ends_with(no));
        let holds = holds != ((signs + usize::from(is_said_false)) % 2 == 1);
        // `const ok = timingSafeEqual(a, b); if (!ok) ...`
        let is_name = |text: &str| {
            !text.is_empty()
                && text
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '_' | '$'))
        };
        if is_name(inner) {
            let all = given(source, inner, &self.function.range);
            return matches!(all.as_slice(), [one] if self.is_good(&one.right, holds, depth + 1));
        }
        let is_compared = |call: &Call| {
            let before = source.bare[..call.start].trim_end();
            if is_waited_for(&call.chain) && !before.ends_with("await") {
                return false;
            }
            is_of_a_package(&call.chain, true)
                && (self.is_inner || !is_an_equal(&call.chain) || is_ours(source, call))
                || (self.nested)(source, call)
        };
        let calls = calls_in(source, range);
        if calls.iter().any(is_compared) {
            return holds;
        }
        // `own !== sent`: both come from somewhere, and one of them is a signature or a key.
        let sign = regex(&SIGN, r"([!=])==?").and_then(|look| look.captures(whole));
        let Some(sign) = sign else {
            return false;
        };
        let at = range.start + sign.get(0).map_or(0, |hit| hit.start());
        let end = range.start + sign.get(0).map_or(0, |hit| hit.end());
        let sides = [range.start..at, end..range.end];
        let code = |side: &Range<usize>| {
            let own = values(source, side, As::Value);
            let more = own.iter().flat_map(|value| {
                let all = given(source, root_of(value), &self.function.range).into_iter();
                all.map(|one| source.code[one.right].to_string())
            });
            let more: Vec<String> = more.collect();
            format!("{} {}", &source.code[side.clone()], more.join(" "))
        };
        let is_empty = |side: &Range<usize>| {
            let has_a_value =
                !values(source, side, As::Value).is_empty() || !calls_in(source, side).is_empty();
            !has_a_value
        };
        let is_of_one = |side: &Range<usize>| self.is_inner || is_made_with_a_secret(&code(side));
        // One side is what was sent: it goes back to something the function is handed.
        let is_handed = |side: &Range<usize>| {
            let own = values(source, side, As::Value);
            let all = all_behind(source, own, &self.function.range);
            let mut all = all.iter().map(|value| root_of(value));
            all.any(|root| self.function.params.iter().any(|p| p == root))
        };
        !sides.iter().any(is_empty)
            && sides.iter().any(is_of_one)
            && sides.iter().any(is_handed)
            && holds == (&sign[1] == "=")
    }
}

fn is_in_no_branch(source: &Source, function: &Function, at: usize) -> bool {
    let all = conditions(source);
    let mut own = all
        .iter()
        .filter(|one| function.range.contains(&one.range.start));
    let blocks = source.pairs.iter().filter(|p| p.is_block);
    let mut around = blocks.filter(|p| function.head.end <= p.open && p.open < at && at < p.close);
    !own.any(|one| one.then.contains(&at))
        && !around.any(|p| {
            let before = source.bare[..p.open].trim_end();
            before.ends_with("else")
                || before.ends_with("catch")
                || before.ends_with(')')
                    && source.bare[source.line_range(source.line(p.open)).start..p.open]
                        .contains("catch")
        })
}

/// Calls that compare two texts and know nothing of a secret.
pub(super) fn is_an_equal(chain: &str) -> bool {
    !throws_for_a_signature(chain) && !chain.to_ascii_lowercase().ends_with("verify")
}

/// Whether some code makes a signature or names a secret of the app. A hash alone is none: anybody
/// can make one.
fn is_made_with_a_secret(code: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let look = r"(?i:hmac|\bsign\w*\()|\bcompute\w*\(|\b[A-Z0-9_]*(?:SECRET|KEY|TOKEN)[A-Z0-9_]*\b|(?i:config|settings|env)\b[\w.]*(?i:secret|key|token)";
    is_like(&FIND, look, code)
}

/// Whether one of the things a call compares is a signature or a key of the app, by its own code or
/// that of the names in it.
pub(super) fn is_ours(source: &Source, call: &Call) -> bool {
    let inside = call.open + 1..call.close;
    let range = source.around(call.start);
    let range = range
        .last()
        .map_or(0..source.bare.len(), |f| f.range.clone());
    let all = all_behind(source, values(source, &inside, As::Value), &range);
    let behind = all
        .iter()
        .flat_map(|value| given(source, root_of(value), &range));
    is_made_with_a_secret(&source.code[inside])
        || behind
            .into_iter()
            .any(|one| is_made_with_a_secret(&source.code[one.right]))
}

/// Whether the secret of a signature comes with the request: whoever sends it makes the signature.
pub(super) fn is_with_a_sent_secret(source: &Source, proof: &Range<usize>) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let range = source.around(proof.start);
    let range = range
        .last()
        .map_or(0..source.bare.len(), |f| f.range.clone());
    let all = all_behind(source, values(source, proof, As::Value), &range);
    all.iter().any(|value| {
        let last = value.rsplit('.').next().unwrap_or(value);
        let is_sent = ["req.", "request.", "body.", "query.", "params.", "headers."]
            .iter()
            .any(|of| value.starts_with(of));
        is_sent && is_like(&FIND, r"(?i:secret|^key$|_key$|apikey)|Key$", last)
    })
}

/// Whether a comparison is made over a message, so that it says nothing about the rest of a request.
/// A shared key says who sends all of it.
pub(super) fn is_over_a_message(source: &Source, proof: &Range<usize>) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let look = r"(?i)hmac|createHash|sha\d|signature|webhook|constructEvent|\bsign\(";
    if is_like(&FIND, look, &source.code[proof.clone()]) {
        return true;
    }
    let range = source.around(proof.start);
    let range = range
        .last()
        .map_or(0..source.bare.len(), |f| f.range.clone());
    let own = values(source, proof, As::Value);
    own.iter().any(|value| {
        let all = given(source, root_of(value), &range).into_iter();
        let mut all = all.map(|one| &source.code[one.right]);
        all.any(|code| is_like(&FIND, look, code))
    })
}

/// The first value in `used` that does not come out of the body the signature in `proof` was made
/// over, or out of what it gave back.
pub(super) fn not_signed(
    source: &Source,
    proof: &Range<usize>,
    used: &Range<usize>,
    is: As,
) -> Option<String> {
    let around = source.around(used.start);
    let range = around
        .last()
        .map_or(0..used.end, |f| f.range.start..used.end);
    let messages = all_behind(source, values(source, proof, As::Value), &range);
    let messages: Vec<&String> = messages.iter().filter(|one| is_of_the_body(one)).collect();
    // A signature over `body.id` says nothing about `body.path`.
    let is_in_it = |value: &str| {
        let mut all = messages.iter();
        messages.is_empty() || all.any(|one| is_the_whole_body(one) || covers(one, value))
    };
    let mut left: Vec<String> = values(source, used, is).into_iter().collect();
    let mut seen = std::collections::BTreeSet::new();
    while let Some(value) = left.pop() {
        if !seen.insert(value.clone()) {
            continue;
        }
        if seen.len() > 50 {
            return Some(value);
        }
        let root = root_of(&value);
        let is_param = around.iter().any(|f| f.params.iter().any(|p| p == root));
        let all = given(source, root, &range);
        // Where a name begins, the name itself has to say what it is.
        let is_an_end = is_param || all.is_empty();
        let is_right =
            || is_of_the_body(&value) && is_in_it(&value) || is_known(source, &value, used.start);
        if is_an_end && !is_right() {
            return Some(value);
        }
        for one in all {
            let is_from_it = one.right.start < proof.end && proof.start < one.right.end;
            if !is_from_it {
                left.extend(values(source, &one.right, As::Value));
            }
        }
    }
    None
}

/// The parts of a value behind the request it is read from: `body` and `path` of `req.body.path`.
fn behind_the_request(value: &str) -> Vec<&str> {
    const REQUEST: &[&str] = &[
        "req", "request", "event", "ctx", "context", "c", "r", "this",
    ];
    let parts = value.split('.');
    parts.skip_while(|part| REQUEST.contains(part)).collect()
}

/// `req.body.path`, `rawBody` and `event.data.path`, and neither `req.query.path` nor `req`.
fn is_of_the_body(value: &str) -> bool {
    let parts = behind_the_request(value);
    let first = parts.first();
    first.is_some_and(|first| *first == "json" || is_a_message(first))
}

fn is_the_whole_body(value: &str) -> bool {
    behind_the_request(value).len() == 1
}

/// The constants in the code of `range`: `KINDS` for `KINDS.includes(path)`, and not a setting such as
/// `process.env.KINDS`.
pub(super) fn constants(source: &Source, range: &Range<usize>) -> Vec<String> {
    let all = values(source, range, As::Value).into_iter();
    let all = all.map(|value| root_of(&value).to_string());
    all.filter(|name| super::origin::is_loud(name)).collect()
}

#[cfg(test)]
mod tests {
    use super::is_of_the_body;

    #[test]
    fn a_signature_says_nothing_about_what_stands_beside_the_body() {
        for value in [
            "req.body.path",
            "rawBody",
            "body.path",
            "payload.a",
            "event.data.path",
        ] {
            assert!(is_of_the_body(value), "{value}");
        }
        for value in [
            "req.query.path",
            "request.headers",
            "req",
            "event",
            "params.path",
            "path",
        ] {
            assert!(!is_of_the_body(value), "{value}");
        }
    }
}
