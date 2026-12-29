//! Whether the code quoted as a check or a signature is one, and stands on the way of the value.
//! Code can't tell a good check from a bad one. It can tell whether one looks at this value, runs
//! before the value is used and leaves the function when it finds a wrong one
//! ([`super::refusal`]). Everything else is no check: a login, a text, a test, a look at the type.

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::OnceLock;

use regex::Regex;

use super::answers::{Answer, Barrier, BarrierKind, Hop, Supplier};
use super::judge::{Judge, Row};
use super::made::{all_values, calls_in, root_of, As};
use super::origin::{covers, follow, Ends, Open};
use super::refusal::{self, Kind, Refusal, Thrower};
use super::source::{words, Source};
use super::suppliers::{last_name, runs};

/// Files that hold data and run nothing.
const DATA: &[&str] = &[
    ".json", ".jsonc", ".yaml", ".yml", ".toml", ".lock", ".env", ".xml", ".csv", ".ini", ".html",
    ".css", ".svg",
];

/// Whether a file holds data and runs nothing.
pub(super) fn is_data(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    DATA.iter().any(|end| path.ends_with(end))
}

/// Calls that look at a value and may refuse it.
const CHECKS: &str = r"(?x)
  (?i:valid|check|verif|assert|ensure|sanit|allow|escape|guard|refine|coerce|match|schema)\w*
  | (?:^|\.)(?:is|has|must|safe)_?[A-Z]\w* | (?:^|\.)(?:is|must)_\w+
  | (?i:parse|safeParse|parseAsync|safeParseAsync|parseInt|parseFloat|Number|int|float|UUID)$
  | \.(?:test|includes|startsWith|endsWith|startswith|endswith|has|full_?match|equals)$ | ^(?:basename|includes)$";
/// Calls named like one of those that look at nothing: they read a text, or make something.
const NO_CHECKS: &str = r"(?x)(?i:(?:^|\.)(?:JSON|Date|URL|url|qs|querystring|path|cookies?|yaml|csv|dayjs|marked)\.parse\w*$
  |body_?parser|checkout|allowed_?origins)|(?:^|\.)(?:create|generate|get|make|build|new|load|fetch|set|log)(?:[A-Z_]\w*)?$";
/// Calls that say who is there. A token does no more: what else the request holds is open.
const LOGINS: &str = r"(?i)user|session|auth|log_?in|logged|signed_?in|admin|role|permission|member|account|tenant|jwt|jose|id_?token|access_?token|bearer|claims|passport";
const SIGNATURES: &str = r"(?i)signature|hmac|constructEvent|webhook|timingSafeEqual|compare_digest|secret|api_?key|svix|signing";
/// Calls that give or make a signature and compare nothing.
const MAKES: &str = r"(?:^|\.)(?:create|generate|get|make|build|new|load|fetch|set|log|sign|issue|read)(?:[A-Z_]\w*)?$|(?i:(?:^|[._])(?:hmac|sha\d*)|(?:^|\.)digest)$";
/// Calls of packages that throw for a wrong signature.
const THROWS: &str = r"(?i)(?:^|\.)constructEvent(?:Async)?$|(?:webhooks?|svix|wh)\.verify$";

fn is_like(cell: &'static OnceLock<Option<Regex>>, look: &str, text: &str) -> bool {
    let look = cell.get_or_init(|| Regex::new(look).ok()).as_ref();
    look.is_some_and(|look| look.is_match(text))
}

/// Whether a call by these names looks at a value and may refuse it.
fn is_a_check(chain: &str) -> bool {
    static CHECK: OnceLock<Option<Regex>> = OnceLock::new();
    static NONE: OnceLock<Option<Regex>> = OnceLock::new();
    is_like(&CHECK, CHECKS, chain) && !is_like(&NONE, NO_CHECKS, chain) && !is_a_login(chain)
}

fn is_a_login(chain: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    is_like(&FIND, LOGINS, chain)
}

fn names_a_signature(text: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    is_like(&FIND, SIGNATURES, text)
}

/// Whether a call by these names compares a signature or a key.
fn is_a_signature(chain: &str) -> bool {
    static MADE: OnceLock<Option<Regex>> = OnceLock::new();
    names_a_signature(chain) && !is_like(&MADE, MAKES, chain) && !is_a_login(chain)
}

pub(super) fn reads_a_text(chain: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    is_like(&FIND, NO_CHECKS, chain)
}

/// Whether what a check looks at is one of the `wanted` values, or holds one.
fn is_about(looked: &BTreeSet<String>, wanted: &BTreeSet<String>) -> bool {
    // A request as a whole is no look at what stands in it.
    let is_whole = |one: &str| {
        matches!(
            one,
            "req"
                | "request"
                | "ctx"
                | "context"
                | "c"
                | "event"
                | "message"
                | "msg"
                | "job"
                | "this"
        )
    };
    looked.iter().any(|one| {
        let mut wanted = wanted.iter();
        wanted.any(|value| one == value || !is_whole(one) && covers(one, value))
    })
}

/// The last names of the values in the reported lines: `path` for `event.data.path`.
fn last_names<'v>(values: impl IntoIterator<Item = &'v String>) -> BTreeSet<&'v str> {
    let last = |value: &'v String| value.rsplit('.').next().unwrap_or(value);
    values.into_iter().map(last).collect()
}

impl Judge<'_> {
    /// Whether what stands in between makes sure of the value of `supplier`. The reasons why it
    /// does not, when it does not.
    pub(super) fn checked(
        &self,
        answer: &Answer,
        supplier: &Supplier,
        rows: &[&Row],
    ) -> Result<(), Vec<String>> {
        let mut why = Vec::new();
        let mut ends = Ends::default();
        for barrier in &supplier.between {
            match self.counts(answer, supplier, barrier, rows) {
                Ok(None) => return Ok(()),
                Ok(Some(refusal)) => {
                    ends.values.extend(refusal.about);
                    ends.calls.extend(refusal.gives);
                }
                Err(reason) => why.push(reason),
            }
        }
        if ends.values.is_empty() && ends.calls.is_empty() {
            return Err(why);
        }
        // Every part of the value has to be checked, or be one that the app builds.
        let left = self.not_from_the_app(answer, supplier, rows, ends);
        if left.is_empty() {
            return Ok(());
        }
        why.extend(left.into_iter().map(|open| {
            format!(
                "{}: what stands in `between` checks a part of the value and not all of it: {}",
                super::judge::shown(&supplier.at),
                open.why
            )
        }));
        Err(why)
    }

    /// The parts of what a supplier hands on that neither the app builds nor a check covers.
    pub(super) fn not_from_the_app(
        &self,
        answer: &Answer,
        supplier: &Supplier,
        rows: &[&Row],
        ends: Ends<'_>,
    ) -> Vec<Open> {
        let Some((source, quote)) = self.stands(&supplier.at) else {
            return Vec::new();
        };
        let functions = answer.reached_by.iter();
        let functions = functions.filter(|hop| hop.kind == super::answers::By::Function);
        let functions: Vec<String> = functions
            .map(|hop| last_name(&hop.name).to_string())
            .collect();
        let ends = Ends {
            functions: functions.iter().map(String::as_str).collect(),
            ..ends
        };
        let quote = source.whole(&quote);
        let own = follow(&source, &quote, As::Supplier, &ends);
        let whole = source.statement(quote.start);
        let whole = whole.start.min(quote.start)..whole.end.max(quote.end);
        // What the same call hands on under a name that the reported code uses belongs to it,
        // whether the quote has it or not.
        let used = self.used_names(rows);
        let beside = follow(&source, &whole, As::Supplier, &ends);
        let beside = beside.open.into_iter().filter(|open| {
            let is_used = open.key.as_ref().is_some_and(|key| used.contains(key));
            !quote.contains(&open.at) && is_used
        });
        own.open.into_iter().chain(beside).collect()
    }

    /// Every name in the values of the reported lines: `event`, `data` and `path`.
    fn used_names(&self, rows: &[&Row]) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        for row in rows {
            let Some(source) = self.source(&row.path) else {
                continue;
            };
            let used = all_values(&source, &source.used_at(row.line), As::Use);
            found.extend(used.iter().flat_map(|v| v.split('.')).map(str::to_string));
        }
        found
    }

    /// What a barrier makes sure of: the values it looks at in the file of the supplier, or, with
    /// `None`, whatever comes that way.
    pub(super) fn counts(
        &self,
        answer: &Answer,
        supplier: &Supplier,
        barrier: &Barrier,
        rows: &[&Row],
    ) -> Result<Option<Refusal>, String> {
        let at = super::judge::shown(&barrier.at);
        let said = |why: &str| format!("{at} {why}");
        let not = |why: &str| Err(said(why));
        let path = &barrier.at.path;
        let is_signature = match barrier.kind {
            // Its own checks are in `columns`.
            BarrierKind::Column => return Ok(None),
            BarrierKind::Login => return not("is a login, which says nothing about the value"),
            BarrierKind::Other => return not("is neither a check nor a signature"),
            BarrierKind::Check => false,
            BarrierKind::Signature => true,
        };
        if !runs(path) || is_data(path) {
            return not("is a test, a document or a file with data, and checks nothing in the app");
        }
        let Some((source, proof)) = self.stands(&barrier.at) else {
            return not("is not found");
        };
        let proof = source.whole(&proof);
        let kind_of = |chain: &str| {
            if is_signature {
                is_a_signature(chain)
            } else {
                is_a_check(chain)
            }
        };
        let is_one = if is_signature {
            names_a_signature(&source.code[proof.clone()])
        } else {
            true
        };
        let calls = calls_in(&source, &proof);
        if calls.iter().any(|call| is_a_login(&call.chain))
            && !calls.iter().any(|call| kind_of(&call.chain))
        {
            return not("is a login, which says who is there and nothing about the value");
        }
        if !is_one {
            return not("has nothing in it that compares a signature or a key");
        }
        let throws = |chain: &str| self.throws(chain, is_signature);
        let kind = Kind {
            counts: &kind_of,
            throws: &throws,
        };

        // In the file of the supplier, and in the one of the finding, it stands before the use.
        let is_here = supplier.at.path == *path;
        let mut uses = Vec::new();
        if let Some((_, used)) = self.stands(&supplier.at).filter(|_| is_here) {
            uses.push((source.whole(&used), As::Supplier));
        } else {
            let own = rows.iter().filter(|row| row.path == *path);
            uses.extend(own.map(|row| (source.used_at(row.line), As::Use)));
            if uses.is_empty() {
                let places = self.handed_on_in(path, &answer.reached_by).into_iter();
                uses.extend(places.map(|line| (source.used_at(line), As::Use)));
            }
        }
        if uses.is_empty() {
            return self
                .by_a_helper(&source, &proof, &kind, is_signature, (supplier, rows))
                .map_err(said);
        }
        let mut found = None;
        for (used, is) in uses {
            let one = refuses(&source, &proof, &used, &kind).map_err(said)?;
            if is_signature {
                continue;
            }
            if is_here {
                if one.gives.is_none() && !is_about(&one.about, &all_values(&source, &used, is)) {
                    return not(OTHER);
                }
                found = Some(one);
            } else if !is_all(&source, &used, &one, rows) {
                return not(OTHER);
            }
        }
        Ok(found)
    }

    /// The lines of a file that hand the value on under a name of the way.
    fn handed_on_in(&self, path: &str, hops: &[Hop]) -> Vec<usize> {
        let places = hops.iter().filter_map(|hop| self.suppliers.of(hop).ok());
        let own = places.flatten().filter(|place| place.path == path);
        own.map(|place| place.line).collect()
    }

    /// Whether the function called like this throws for a wrong value: every definition of the name
    /// in the repositories does, or it is one of a package that is known for it.
    fn throws(&self, chain: &str, is_signature: bool) -> Option<Thrower> {
        static FIND: OnceLock<Option<Regex>> = OnceLock::new();
        if is_signature && is_like(&FIND, THROWS, chain) {
            return Some(Thrower::default());
        }
        let name = last_name(chain);
        let all = self.suppliers.definitions(name);
        let mut found: Option<Thrower> = None;
        for one in &all {
            let source = self.source(&one.path)?;
            let own = source.functions.iter().filter(|f| {
                f.name.as_deref() == Some(name)
                    && (one.from..=one.to).contains(&source.line(f.range.start))
            });
            let thrower = refusal::thrower(&source, own.min_by_key(|f| f.range.start)?)?;
            found = Some(match found {
                None => thrower,
                Some(known) => Thrower {
                    is_async: known.is_async || thrower.is_async,
                    of: known.of.zip(thrower.of).map(|(a, b)| &a & &b),
                },
            });
        }
        found
    }

    /// A check in a file that neither sends nor uses the value: it stands in a function that the
    /// sender or the reported code calls before.
    fn by_a_helper(
        &self,
        source: &Source,
        proof: &Range<usize>,
        kind: &Kind<'_>,
        is_signature: bool,
        (supplier, rows): (&Supplier, &[&Row]),
    ) -> Result<Option<Refusal>, &'static str> {
        const AWAY: &str = "stands in a file that is not on the way of the value";
        let around = source.around(proof.start);
        let helper = around.iter().rev().find(|f| f.name.is_some()).ok_or(AWAY)?;
        let name = helper.name.as_deref().ok_or(AWAY)?;
        let own = refusal::of(source, proof, None, kind);
        // `return path.startsWith(ROOT)` leaves it to whoever calls it.
        let line = source.line_range(source.line(proof.start));
        let gives_back = words(&source.bare[line]).any(|word| word == "return");
        if !gives_back {
            own?;
        }
        let counts = |chain: &str| last_name(chain) == name;
        let kind = Kind {
            counts: &counts,
            throws: kind.throws,
        };
        let mut places: Vec<(&str, usize, As)> =
            vec![(&supplier.at.path, supplier.at.line, As::Supplier)];
        places.extend(
            rows.iter()
                .map(|row| (row.path.as_str(), row.line, As::Use)),
        );
        let mut why = AWAY;
        for (path, line, is) in places {
            let Some(other) = self.source(path) else {
                continue;
            };
            let used = match is {
                As::Supplier => match self.stands(&supplier.at) {
                    Some((_, quote)) => other.whole(&quote),
                    None => continue,
                },
                _ => other.used_at(line),
            };
            let all = calls_in(&other, &(0..other.bare.len())).into_iter();
            for call in all.filter(|call| counts(&call.chain)) {
                let call = call.start..call.close + 1;
                match refuses(&other, &call, &used, &kind) {
                    Err(not) => why = not,
                    Ok(_) if is_signature => return Ok(None),
                    Ok(one) if is == As::Supplier => {
                        if one.gives.is_some()
                            || is_about(&one.about, &all_values(&other, &used, is))
                        {
                            return Ok(Some(one));
                        }
                        why = OTHER;
                    }
                    Ok(one) if is_all(&other, &used, &one, rows) => return Ok(None),
                    Ok(_) => why = OTHER,
                }
            }
        }
        Err(why)
    }
}

const OTHER: &str = "looks at another value than the one that is handed on";

/// What the check in `proof` refuses before `used` runs.
fn refuses(
    source: &Source,
    proof: &Range<usize>,
    used: &Range<usize>,
    kind: &Kind<'_>,
) -> Result<Refusal, &'static str> {
    is_before(source, proof, used)?;
    let refusal = refusal::of(source, proof, Some(used), kind)?;
    if refusal::changes(source, &refusal.about, &(proof.end..used.start)) {
        return Err("looks at the value before it gets another one");
    }
    Ok(refusal)
}

/// Whether a check covers every value of the code at `used` that comes from elsewhere, or, when the
/// finding names some of them, those.
fn is_all(source: &Source, used: &Range<usize>, refusal: &Refusal, rows: &[&Row]) -> bool {
    let all = all_values(source, used, As::Use);
    if refusal.gives.is_none() && !is_about(&refusal.about, &all) {
        return false;
    }
    let ends = Ends {
        functions: Vec::new(),
        values: refusal.about.clone(),
        calls: refusal.gives.iter().cloned().collect(),
        through_calls: true,
    };
    let left = follow(source, used, As::Use, &ends).open;
    let said = |name: &str| {
        let mut rows = rows.iter();
        name.len() > 2 && rows.any(|row| words(&row.open).any(|word| word == name))
    };
    let named: BTreeSet<&str> = last_names(&all).into_iter().filter(|n| said(n)).collect();
    left.iter().all(|open| {
        let last = open.value.rsplit('.').next().unwrap_or(&open.value);
        !named.is_empty() && !named.contains(last) && !named.contains(root_of(&open.value))
    })
}

/// Whether `proof` runs before `used` whenever `used` runs: in the same call, or before it in the
/// same function and in no branch of its own.
fn is_before(
    source: &Source,
    proof: &Range<usize>,
    used: &Range<usize>,
) -> Result<(), &'static str> {
    let whole = source.statement(used.start);
    if whole.contains(&proof.start) && proof.end <= whole.end.max(used.end) {
        // The whole of a function may be one statement.
        let same = source.block(proof.start) == source.block(used.start);
        if same {
            return Ok(());
        }
    }
    if proof.start >= used.start {
        return Err("stands behind the place that sends or uses the value");
    }
    let function = source.around(proof.start).first().map(|f| f.range.clone());
    if function.is_none_or(|f| !f.contains(&used.start)) {
        return Err("stands in another function than the place that sends or uses the value");
    }
    // The block it stands in goes on to the use. `if (...) {` has its condition outside.
    let block = source.block(proof.start);
    if block.is_some_and(|b| b.close < used.start)
        || source.indent(proof.start) > source.indent(used.start)
            && block == source.block(used.start)
            && source.pairs.iter().all(|p| !p.is_block)
    {
        return Err("stands in a branch that the value need not take");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{is_a_check, is_a_signature};

    #[test]
    fn a_check_looks_at_a_value_and_a_login_does_not() {
        for call in [
            "pathSchema.parse",
            "isOwnPath",
            "path.includes",
            "schema.safeParse",
            "Number",
            "validate",
            "is_own_path",
        ] {
            assert!(is_a_check(call), "{call}");
        }
        for call in [
            "requireUser",
            "getUser",
            "inngest.send",
            "JSON.parse",
            "auth",
            "checkSession",
            "jwt.verify",
            "verifyIdToken",
            "getSchema",
            "log",
        ] {
            assert!(!is_a_check(call), "{call}");
        }
    }

    #[test]
    fn a_signature_is_compared_and_not_made() {
        for call in [
            "verifySignature",
            "stripe.webhooks.constructEvent",
            "timingSafeEqual",
            "hmac.compare_digest",
        ] {
            assert!(is_a_signature(call), "{call}");
        }
        for call in [
            "getUser",
            "createSignedUrl",
            "generateToken",
            "createHmac",
            "getSecret",
            "jwt.verify",
            "verifyIdToken",
            "log",
        ] {
            assert!(!is_a_signature(call), "{call}");
        }
    }
}
