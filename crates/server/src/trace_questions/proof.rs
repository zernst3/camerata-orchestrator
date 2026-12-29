//! Whether the code quoted as a check or a signature is one, and stands on the way of the value.
//! Code can't tell a good check from a bad one. It can tell that a login, a text, a test or a line
//! behind the send is none.

use std::ops::Range;
use std::sync::OnceLock;

use regex::Regex;

use super::answers::{Answer, Barrier, BarrierKind, Hop, Supplier};
use super::judge::{Judge, Row};
use super::origin::all_values;
use super::source::Source;
use super::suppliers::runs;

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
  | \.(?:test|includes|startsWith|endsWith|startswith|has|full_?match|equals)$ | ^(?:basename|includes)$";
/// Calls named like one of those that look at nothing.
const NO_CHECKS: &str = r"(?i)(?:^|\.)(?:JSON|Date|URL|url|qs|querystring|path|cookies?|yaml|csv|dayjs|marked)\.parse\w*$|body_?parser|checkout|allowed_?origins";
/// Calls that say who is there.
const LOGINS: &str =
    r"(?i)user|session|auth|log_?in|logged|signed_?in|admin|role|permission|member|account|tenant";
const SIGNATURES: &str = r"(?i)signature|signed|hmac|constructEvent|webhook|timingSafeEqual|compare_digest|secret|api_?key|token|signing|svix";

fn is_like(cell: &'static OnceLock<Option<Regex>>, look: &str, text: &str) -> bool {
    let look = cell.get_or_init(|| Regex::new(look).ok()).as_ref();
    look.is_some_and(|look| look.is_match(text))
}

/// Everything that is called in `code`: `pathSchema.parse`.
fn called(code: &str) -> Vec<String> {
    static CALL: OnceLock<Option<Regex>> = OnceLock::new();
    let look = r"([A-Za-z_$][\w$]*(?:\s*\??\.\s*[A-Za-z_$][\w$]*)*)\s*(?:<[^<>()]*>)?\(";
    let call = CALL.get_or_init(|| Regex::new(look).ok()).as_ref();
    let hits = call.into_iter().flat_map(|call| call.captures_iter(code));
    let names = hits.map(|hit| {
        hit[1]
            .split_whitespace()
            .collect::<String>()
            .replace('?', "")
    });
    names
        .filter(|name| {
            !matches!(
                name.as_str(),
                "if" | "while" | "for" | "switch" | "catch" | "return" | "function" | "await"
            )
        })
        .collect()
}

/// Whether two values are compared, and not only looked at for being there.
fn compares(code: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let look = r"[=!]==?\s*([\w$.\[\]'\x22]+)|[^=\-<>][<>]=?\s*([\w$.]+)";
    let look = FIND.get_or_init(|| Regex::new(look).ok()).as_ref();
    let mut hits = look.into_iter().flat_map(|look| look.captures_iter(code));
    hits.any(|hit| {
        let with = hit.get(1).or_else(|| hit.get(2)).map_or("", |m| m.as_str());
        !matches!(
            with,
            "null" | "undefined" | "None" | "true" | "false" | "''" | "\"\"" | "0"
        )
    })
}

/// Whether `code` (without texts and comments) looks at a value and may refuse it.
fn is_check(code: &str) -> Result<(), &'static str> {
    static CHECK: OnceLock<Option<Regex>> = OnceLock::new();
    static NONE: OnceLock<Option<Regex>> = OnceLock::new();
    static LOGIN: OnceLock<Option<Regex>> = OnceLock::new();
    let calls = called(code);
    let checks = |name: &&String| is_like(&CHECK, CHECKS, name) && !is_like(&NONE, NO_CHECKS, name);
    let last = |name: &str| name.rsplit('.').next().unwrap_or(name).to_string();
    let is_login = |name: &String| is_like(&LOGIN, LOGINS, &last(name));
    let has_condition = {
        let word = |w: &str| super::suppliers::has_word(code, w);
        word("if") || word("unless") || word("assert") || code.contains('?')
    };
    if calls.iter().filter(checks).any(|name| !is_login(name)) || has_condition && compares(code) {
        Ok(())
    } else if calls.iter().any(is_login) {
        Err("is a login, which says who is there and nothing about the value")
    } else {
        Err("has nothing in it that looks at a value and may refuse it")
    }
}

fn is_signature(code: &str, with_texts: &str) -> Result<(), &'static str> {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let calls = called(code);
    let is_named = |text: &str| is_like(&FIND, SIGNATURES, text);
    let is_one = calls.iter().any(|name| is_named(name)) || compares(code) && is_named(with_texts);
    // `verify(body, header, key)` says it by what it is given.
    let verifies = calls.iter().any(|name| {
        let name = name.to_ascii_lowercase();
        name.contains("verif") || name.contains("check") || name.contains("compare")
    });
    if is_one || verifies && is_named(with_texts) {
        Ok(())
    } else {
        Err("has nothing in it that compares a signature or a key")
    }
}

/// Whether the value `proof` looks at is one of `wanted`, or holds it: `body` for `body.path`.
fn is_about(proof: &[String], wanted: &std::collections::BTreeSet<String>) -> bool {
    proof.iter().any(|one| {
        wanted.iter().any(|value| {
            let rest = value.strip_prefix(one.as_str());
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
                || one
                    .strip_prefix(value.as_str())
                    .is_some_and(|rest| rest.starts_with('.'))
        })
    })
}

impl Judge<'_> {
    /// Whether what stands in between makes sure of the value of `supplier`: one good barrier is
    /// enough. The reasons why none is, when there is none.
    pub(super) fn checked(
        &self,
        answer: &Answer,
        supplier: &Supplier,
        rows: &[&Row],
    ) -> Result<(), Vec<String>> {
        let mut why = Vec::new();
        for barrier in &supplier.between {
            match self.counts(answer, supplier, barrier, rows) {
                Ok(()) => return Ok(()),
                Err(reason) => why.push(reason),
            }
        }
        Err(why)
    }

    pub(super) fn counts(
        &self,
        answer: &Answer,
        supplier: &Supplier,
        barrier: &Barrier,
        rows: &[&Row],
    ) -> Result<(), String> {
        let at = super::judge::shown(&barrier.at);
        let not = |why: &str| Err(format!("{at} {why}"));
        let path = &barrier.at.path;
        match barrier.kind {
            // Its own checks are in `columns`.
            BarrierKind::Column => return Ok(()),
            BarrierKind::Login => return not("is a login, which says nothing about the value"),
            BarrierKind::Other => return not("is neither a check nor a signature"),
            BarrierKind::Check | BarrierKind::Signature => {}
        }
        if !runs(path) || is_data(path) {
            return not("is a test, a document or a file with data, and checks nothing in the app");
        }
        let Some((source, proof)) = self.stands(&barrier.at) else {
            return not("is not found");
        };
        let bare = &source.bare[proof.clone()];
        let kind = if barrier.kind == BarrierKind::Check {
            is_check(bare)
        } else {
            is_signature(bare, &source.code[proof.clone()])
        };
        kind.or_else(|why| not(why))?;

        // In the file of the supplier, and in the one of the finding, it stands before the use.
        let mut uses = Vec::new();
        if let Some((_, used)) = self
            .stands(&supplier.at)
            .filter(|_| supplier.at.path == *path)
        {
            uses.push(used);
        } else {
            let own = rows.iter().filter(|row| row.path == *path);
            uses.extend(own.map(|row| source.line_range(row.line)));
            if uses.is_empty() {
                uses.extend(self.handed_on_in(&source, path, &answer.reached_by));
            }
        }
        if uses.is_empty() {
            return self
                .is_on_the_way(&source, &proof, path, supplier, answer, rows)
                .or_else(|why| not(why));
        }
        for used in uses {
            is_before(&source, &proof, &used).or_else(|why| not(why))?;
            let is_here = supplier.at.path == *path;
            if barrier.kind == BarrierKind::Check && is_here {
                let looks_at: Vec<String> =
                    super::origin::values(&source, &proof).into_iter().collect();
                // `values` leaves out what a call at the start is made on: `path.includes('..')`.
                let objects = called(bare)
                    .into_iter()
                    .filter_map(|name| name.rsplit_once('.').map(|(object, _)| object.to_string()));
                let looks_at: Vec<String> = looks_at.into_iter().chain(objects).collect();
                if !is_about(&looks_at, &all_values(&source, &used)) {
                    return not("looks at another value than the one that is sent");
                }
            }
        }
        Ok(())
    }

    /// The places in a file that hand the value on under a name of the way.
    fn handed_on_in(&self, source: &Source, path: &str, hops: &[Hop]) -> Vec<Range<usize>> {
        let places = hops.iter().filter_map(|hop| self.suppliers.of(hop).ok());
        let own = places.flatten().filter(|place| place.path == path);
        own.map(|place| source.line_range(place.line)).collect()
    }

    /// A check in a file that neither sends nor uses the value: it stands in the code that answers
    /// a name of the way, or in a function that the sender or the reported code calls before.
    fn is_on_the_way(
        &self,
        source: &Source,
        proof: &Range<usize>,
        path: &str,
        supplier: &Supplier,
        answer: &Answer,
        rows: &[&Row],
    ) -> Result<(), &'static str> {
        let around = source.around(proof.start);
        for hop in &answer.reached_by {
            if around
                .iter()
                .any(|f| f.name.as_deref() == Some(super::suppliers::last_name(&hop.name)))
            {
                return Ok(());
            }
            let line = source.line(proof.start);
            let mut regions = self.suppliers.regions(path, hop).into_iter();
            if regions.any(|(from, to)| (from..=to).contains(&line)) {
                return Ok(());
            }
        }
        let Some(name) = around.iter().rev().find_map(|f| f.name.as_deref()) else {
            return Err("stands in a file that is not on the way of the value");
        };
        let calls = |at: &str, lines: Range<usize>| {
            let Some(other) = self.source(at) else {
                return false;
            };
            let used = other.line_range(lines.start).start..other.line_range(lines.end).end;
            super::suppliers::has_word(&other.bare, name)
                && other.bare.match_indices(name).any(|(hit, _)| {
                    super::suppliers::has_word(&other.bare[hit..hit + name.len()], name)
                        && other.bare[hit + name.len()..].trim_start().starts_with('(')
                        && is_before(&other, &(hit..hit + name.len()), &used).is_ok()
                })
        };
        let lines = supplier.at.lines();
        let is_called = calls(&supplier.at.path, *lines.start()..*lines.end())
            || rows.iter().any(|row| calls(&row.path, row.line..row.line));
        if is_called {
            Ok(())
        } else {
            Err("stands in a file that is not on the way of the value")
        }
    }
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
    use super::{is_check, is_signature};

    #[test]
    fn a_check_looks_at_a_value_and_a_login_does_not() {
        for code in [
            "pathSchema.parse(input)",
            "if (!isOwnPath(req.body.path))",
            "if (path.includes(   ))",
            "if (amount > limit)",
            "z.object({ a: z.string() }).safeParse(body)",
            "const n = Number(x)",
            "validate(row)",
            "is_own_path(path)",
            "if (owner !== row.owner)",
        ] {
            assert!(is_check(code).is_ok(), "{code}");
        }
        for code in [
            "await requireUser(req)",
            "const user = await getUser()",
            "inngest.send(",
            "'   '",
            "if (!path)",
            "if (row !== null)",
            "JSON.parse(text)",
            "auth()",
            "checkSession(req)",
            "const user = await",
            "log(path)",
        ] {
            assert!(is_check(code).is_err(), "{code}");
        }
    }

    #[test]
    fn a_signature_compares_a_key() {
        for code in [
            "verifySignature(req.headers",
            "stripe.webhooks.constructEvent(body, sig, key)",
            "if (req.headers.key !== process.env.HOOK_SECRET)",
            "timingSafeEqual(a, b)",
        ] {
            assert!(is_signature(code, code).is_ok(), "{code}");
        }
        for code in [
            "const user = await",
            "const secret = env.SECRET",
            "log(body)",
        ] {
            assert!(is_signature(code, code).is_err(), "{code}");
        }
    }
}
