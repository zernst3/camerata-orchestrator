//! `WeakTokenRandomnessChecker`: LEXICAL (comment-aware, not a bare regex) detection of
//! `SEC-NO-WEAK-TOKEN-RANDOMNESS-1` — a general-purpose PRNG (`Math.random`, Python's
//! `random.*`, C-family `rand()`, `new Random()`, Go's `math/rand`) OR another non-crypto,
//! low-entropy/guessable source (a wall-clock timestamp — `Date.now`, `performance.now`,
//! `new Date().getTime()`, Python's `time.time()` — or a process id — `os.getpid()`) feeding a
//! value whose surrounding NAME (the variable/field/function it flows into) marks it
//! security-relevant: a token, secret, password, nonce, session id, CSRF value, OTP, reset
//! code, API key, or a share-link / access identifier. See
//! the codebase-inspection hardening notes D2 and
//! `crates/rules/principles/universal/sec-no-weak-token-randomness-1.toml` (P3 already
//! grounded this rule id with CWE-330/338 + the OWASP Cryptographic Storage cheat sheet — this
//! checker emits under that SAME id rather than inventing a new one).
//!
//! # Why "look at the surrounding identifier," not just "PRNG call present"
//!
//! `Math.random()` itself is completely benign — the defect is specifically a non-crypto PRNG
//! feeding a value that FUNCTIONS AS A CREDENTIAL. A bare "PRNG call found" checker would flag
//! every animation-jitter, sampling, and shuffle call in the repo, drowning the real defect in
//! noise. Instead this checker recovers the identifier the PRNG's result is assigned to (an
//! `=`/`:` target on the same line), the call it's passed into (`generateShareToken(Math.random())`),
//! or the nearest enclosing function/method declaration (`function createShareToken() { return
//! Math.random()... }`) and classifies THAT name ([`credential`]). Non-security uses (UI jitter,
//! animation delay, array shuffling, sampling, backoff/retry, color generation) carry none of
//! the security vocabulary, or name a measure of a credential and not its value (`tokenCount`,
//! `passwordChangedAt`).
//!
//! # Accused or held for a person ([`verdict`])
//!
//! A name that says what the value is (a token, a session id, a one-time code), or a function
//! whose name says so, is a defect. A place is called correct only when every use of the value in
//! the file is read and harmless ([`uses`]): it is compared, waited for, kept as a date, or joined
//! with a secure value. A name alone is never such a reason. A count of a credential
//! (`maxTokens`) that nothing else in the file uses, and a name that holds only the letters of
//! such a word ([`wide`]), are held with an open question.
//!
//! # Severity
//!
//! Medium by default. High when the identifier reads as an UNAUTHENTICATED access credential on
//! its own, a share link or access token/key/id, because in that shape the weak output alone
//! grants access, with no other check in the path.
//!
//! # What this deliberately does NOT do
//!
//! No string-literal awareness (mirrors [`crate::ui_dates::UtcDatesChecker`]'s documented
//! discipline) and no cross-file identifier tracking — the context window is the current line,
//! a bounded lookback within the SAME file for the enclosing function name, and ONE forward hop
//! through a same-function intermediate local (see [`verdict`]): `const raw =
//! Math.random(); ...; const shareToken = 'x_' + raw;` still classifies even though neither the
//! PRNG line's own target nor the enclosing function name names a credential. A PRNG value
//! whose security-relevant name only surfaces two hops away, several functions away, or in a
//! different file, is a false negative by design (explicitly preferred over a false positive
//! per the plan) — completeness-over-precision widens the taint window, not removes its bound.

use crate::arch_checker::{
    ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_HIGH, SEVERITY_MEDIUM,
};
use uses::Correct;
use verdict::{Call, Verdict};

mod credential;
mod uses;
mod verdict;
mod wide;

pub const RULE_WEAK_TOKEN_RANDOMNESS: &str = "SEC-NO-WEAK-TOKEN-RANDOMNESS-1";

const RULE_IDS: &[&str] = &[RULE_WEAK_TOKEN_RANDOMNESS];

const INTEREST_GLOBS: &[&str] = &[
    "**/*.ts",
    "**/*.tsx",
    "**/*.js",
    "**/*.jsx",
    "**/*.py",
    "**/*.go",
    "**/*.rb",
    "**/*.java",
    "**/*.cs",
];

const SKIP_PATH_FRAGMENTS: &[&str] = &[
    "node_modules/",
    "/dist/",
    "/build/",
    "/.next/",
    ".min.js",
    "vendor/",
];

/// Non-crypto PRNG call shapes AND other low-entropy/guessable value sources this checker
/// recognizes. Every match is boundary-checked — the character immediately BEFORE the match
/// must not be an identifier character (letter/digit/`_`/`$`) — which is load-bearing for
/// short, generic needles like `rand(` that would otherwise match inside an unrelated longer
/// identifier (`errand(`, `grandTotal(`), and for `time.time(` which would otherwise match
/// inside Python's unrelated `datetime.time(` constructor; the longer, already-distinctive
/// needles (`Math.random(`, `random.random(`) don't strictly need it, but it costs nothing to
/// apply uniformly (see [`weak_calls`]).
///
/// The timestamp/pid entries (`Date.now(`, `performance.now(`, `new Date().getTime(`,
/// `time.time(`, `os.getpid(`) are not PRNGs at all — they're even MORE predictable, since
/// they're not random-shaped in the first place, just a coarse clock reading or a small
/// sequential id an attacker can often observe or narrow to a small window directly. They
/// belong in this same needle list because the vulnerable CLASS is "any easily-guessable, non-
/// cryptographic value used to build a token/secret/id," not "specifically calls a PRNG
/// function" — see [`entropy_source_kind`] for the wording split used in the finding message.
const PRNG_NEEDLES: &[&str] = &[
    "Math.random(",
    "random.random(",
    "random.randint(",
    "random.randrange(",
    "random.choice(",
    "random.getrandbits(",
    "random.sample(",
    "new Random(",
    "rand.Intn(",
    "rand.Int63(",
    "rand.Int31(",
    "rand.Float64(",
    "rand(",
    "Date.now(",
    "performance.now(",
    "new Date().getTime(",
    "time.time(",
    "os.getpid(",
];

pub struct WeakTokenRandomnessChecker;

impl ArchChecker for WeakTokenRandomnessChecker {
    fn rule_ids(&self) -> &'static [&'static str] {
        RULE_IDS
    }

    fn interest_globs(&self) -> &'static [&'static str] {
        INTEREST_GLOBS
    }

    fn check(&self, repo: &RepoView<'_>) -> Vec<ArchViolation> {
        repo.files
            .iter()
            .filter(|(path, _)| crate::arch_checker::matches_any_glob(INTEREST_GLOBS, path))
            .filter(|(path, _)| !SKIP_PATH_FRAGMENTS.iter().any(|frag| path.contains(frag)))
            .flat_map(|(path, content)| violations_in_file(path, content))
            .collect()
    }
}

/// Whether `path`'s language uses `#` line comments with no block-comment syntax (Python,
/// Ruby) rather than the `//` + `/* */` family (JS/TS, Go, Java, C#).
fn is_hash_comment_language(path: &str) -> bool {
    path.ends_with(".py") || path.ends_with(".rb")
}

fn violations_in_file(path: &str, content: &str) -> Vec<ArchViolation> {
    let hash_comments = is_hash_comment_language(path);
    let lines: Vec<&str> = content.lines().collect();

    // Comment-strip the whole file up front (not lazily inside the scan loop below) because the
    // forward-taint step needs RANDOM ACCESS to later lines' comment-stripped code, not just a
    // running cursor over the current line.
    let mut stripped: Vec<String> = Vec::with_capacity(lines.len());
    let mut in_block_comment = false;
    for raw_line in &lines {
        let (code, next_in_block) = strip_comments(raw_line, in_block_comment, hash_comments);
        in_block_comment = next_in_block;
        stripped.push(code);
    }

    (0..lines.len())
        .filter_map(|idx| {
            // One row for a line, for the worst of its weak calls.
            let mut rows = weak_calls(&stripped[idx])
                .into_iter()
                .filter_map(|(needle, at)| {
                    let call = Call {
                        lines: &lines,
                        stripped: &stripped,
                        idx,
                        needle,
                        at,
                    };
                    row_for(path, &call)
                })
                .collect::<Vec<_>>();
            let rank = |v: &ArchViolation| {
                (
                    v.grade == ViolationGrade::Defect,
                    v.severity == SEVERITY_HIGH,
                )
            };
            rows.sort_by_key(|v| std::cmp::Reverse(rank(v)));
            rows.into_iter().next()
        })
        .collect()
}

fn row_for(path: &str, call: &Call<'_>) -> Option<ArchViolation> {
    let Call {
        needle, at, idx, ..
    } = *call;
    let secure = is_secure_rand(&call.stripped[idx], at)
        || draws_from_a_secure_module(call.stripped, idx, needle);
    let verdict = if secure {
        Verdict::Correct(Correct::SecureSource)
    } else {
        verdict::judge(call)
    };
    let sounding = || wide::sounding_name(call.lines, call.stripped, idx, at);
    let (named, severity, grade, message) = match verdict {
        Verdict::Defect { name, severity } => {
            let message = message_for(needle, &name, severity);
            (name, severity, ViolationGrade::Defect, message)
        }
        Verdict::Open { name, severity } => {
            let message = held_message_for(needle, &name);
            (name, severity, ViolationGrade::Review, message)
        }
        Verdict::Correct(why) => {
            let name = sounding()?;
            let message = correct_message_for(needle, &name, why);
            (name, SEVERITY_MEDIUM, ViolationGrade::Review, message)
        }
        Verdict::Nothing => {
            let name = sounding()?;
            let message = held_message_for(needle, &name);
            (name, SEVERITY_MEDIUM, ViolationGrade::Review, message)
        }
    };
    Some(ArchViolation {
        grade,
        rule_id: RULE_WEAK_TOKEN_RANDOMNESS.to_string(),
        file: path.to_string(),
        line: idx + 1,
        object: Some(named),
        severity,
        message,
    })
}

/// Whether Python's `random` is a secure generator here: the file binds the name to a
/// `SystemRandom` at module level above the call and never imports the module or sets the name again after that.
fn draws_from_a_secure_module(stripped: &[String], idx: usize, needle: &str) -> bool {
    if !needle.starts_with("random.") {
        return false;
    }
    let is_secure = |line: &str| {
        line.strip_prefix("random")
            .map(str::trim_start)
            .and_then(|rest| rest.strip_prefix('='))
            .is_some_and(|value| {
                let value = value.trim();
                let of_module = ["secrets.", "random."];
                let bare = of_module.iter().find_map(|m| value.strip_prefix(m));
                bare.unwrap_or(value) == "SystemRandom()"
            })
    };
    stripped[..idx]
        .iter()
        .rposition(|line| is_secure(line))
        .is_some_and(|at| {
            !stripped[at + 1..].iter().any(|line| {
                find_word(line, "random").is_some_and(|word| {
                    let rest = line[word + "random".len()..].trim_start();
                    find_word(line, "import").is_some()
                        || (rest.starts_with('=') && !rest.starts_with("=="))
                })
            })
        })
}

/// Whether `text` contains `word` as a standalone identifier occurrence — the character
/// immediately before and after the match must not be an identifier character (letter/digit/
/// `_`/`$`) — mirroring [`weak_calls`]'s own boundary discipline so `raw` doesn't match
/// inside `rawToken` or `drawnValue`. Returns the BYTE offset of the first such occurrence.
fn find_word(text: &str, word: &str) -> Option<usize> {
    if word.is_empty() {
        return None;
    }
    let is_ident_char = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let mut start = 0;
    while let Some(rel) = text[start..].find(word) {
        let pos = start + rel;
        let before_ok = text[..pos]
            .chars()
            .next_back()
            .is_none_or(|c| !is_ident_char(c));
        let after_ok = text[pos + word.len()..]
            .chars()
            .next()
            .is_none_or(|c| !is_ident_char(c));
        if before_ok && after_ok {
            return Some(pos);
        }
        // Advance past this occurrence's start by at least one byte so we make forward
        // progress even when `word` is a single character (never zero-length here, guarded
        // above, but this keeps the step correct regardless of `word`'s length).
        start = pos + 1;
    }
    None
}

/// The clause describing WHY `needle`'s output is guessable, tailored to whether it's a PRNG
/// call (small/predictable internal state) or a bare clock/pid read (not random-shaped at all —
/// directly observable or narrow-window-guessable). Keeps [`message_for`] honest: calling
/// `Date.now()` "a pseudo-random number generator" would be inaccurate — it's not random in any
/// sense, which is arguably worse for a value used as a credential.
fn entropy_source_kind(needle: &str) -> &'static str {
    match needle {
        "Date.now(" | "performance.now(" | "new Date().getTime(" | "time.time(" => {
            "a wall-clock timestamp — not random at all, and often guessable to within a narrow \
             window from other observable signals (request timing, log timestamps, HTTP `Date` \
             headers)"
        }
        "os.getpid(" => {
            "the operating system's process id — a small, often sequential, externally \
             observable integer, not a source of unpredictability"
        }
        _ => {
            "a general-purpose pseudo-random number generator, designed for statistical \
             distribution rather than unpredictability"
        }
    }
}

fn held_message_for(needle: &str, identifier: &str) -> String {
    let call = needle.trim_end_matches('(');
    format!(
        "`{call}` is used around `{identifier}`, and this file does not show whether the value \
         grants access. It is correct for anything that opens nothing: a delay, a sample, a \
         number for tracing or a time that is only stored or compared. If the value alone opens \
         a session, an account or a link, someone can work it out: make it with a \
         cryptographically secure random source (crypto.randomBytes or crypto.randomUUID in \
         Node, Python's `secrets` module, SecureRandom on the JVM)."
    )
}

/// For a place the rule text calls correct, though a name near it sounds like access.
fn correct_message_for(needle: &str, identifier: &str, why: Correct) -> String {
    let call = needle.trim_end_matches('(');
    let reason = match why {
        Correct::SecureSource => {
            "the value comes from a cryptographically secure source, or holds enough random bytes \
             from one. This check does not judge its length"
        }
        Correct::InUse if verdict::reads_a_clock(needle) => {
            "the time is only compared or kept as a date in this file, and a time in use opens \
             nothing"
        }
        Correct::InUse => {
            "the random number is only compared or used as a delay in this file, and such a \
             number opens nothing"
        }
    };
    format!(
        "`{call}` is used near the name `{identifier}`. The rule text calls this correct because \
         {reason}. Confirm that nothing a visitor could guess becomes a session id, a token, a \
         password or a code here; such a value has to come from a secure random source."
    )
}

fn message_for(needle: &str, identifier: &str, severity: &'static str) -> String {
    let call = needle.trim_end_matches('(');
    let source_desc = entropy_source_kind(needle);
    let escalation = if severity == SEVERITY_HIGH {
        " This value alone grants access (an unauthenticated share link or access token) — \
         anyone who can predict or brute-force the generator's output space forges a valid \
         credential without ever touching the underlying account, so this is rated High rather \
         than Medium."
    } else {
        ""
    };
    format!(
        "`{call}` — {source_desc} — is used to build `{identifier}`, whose name marks it as a \
         security-relevant credential (a token, secret, password, session id, or similar access \
         value). Its output is either drawn from a small, often time-seeded internal state or is \
         itself directly observable, so an attacker who observes or brute-forces a handful of \
         outputs can forge a valid value without ever compromising the account it protects. \
         Replace this with a cryptographically secure random source (crypto.randomBytes/\
         crypto.randomUUID in Node, Python's `secrets` module, SecureRandom on the JVM, or the \
         platform's equivalent) with at least 128 bits of entropy.{escalation}"
    )
}

/// The weak calls in `code`: the matched needle and its BYTE offset, in the order they stand.
/// Each is boundary-checked (the char immediately before the match must not be an identifier
/// character), so `rand(` never fires inside a longer identifier like `errand(` or `grandTotal(`.
fn weak_calls(code: &str) -> Vec<(&'static str, usize)> {
    let is_ident_char = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let mut calls: Vec<_> = PRNG_NEEDLES
        .iter()
        .flat_map(|needle| code.match_indices(needle).map(move |(at, _)| (*needle, at)))
        .filter(|(_, at)| !code[..*at].chars().next_back().is_some_and(is_ident_char))
        .collect();
    calls.sort_by_key(|(_, at)| *at);
    calls
}

/// Whether the call at byte `at` is Ruby's `SecureRandom.rand(`, a secure source.
fn is_secure_rand(code: &str, at: usize) -> bool {
    code[..at].ends_with("SecureRandom.")
}

/// The identifier immediately before the nearest `=` (not `==`/`!=`/`<=`/`>=`/`=>`), compound-
/// assignment operator (`+=`/`-=`/`*=`/`/=`/`%=`/`&=`/`|=`/`^=`), or `:` scanning backward
/// through `before` — covers `const shareToken = `, `token = `, object-literal `resetCode: `,
/// AND the loop-accumulate idiom `token += CHARS[...]` (a token/secret built character-by-
/// character). The compound-assignment case is load-bearing for
/// [`SEC-NO-WEAK-TOKEN-RANDOMNESS-1`]'s "loop-accumulate" shape — `generateShareToken` building
/// its result via `token += randomChar()` inside a `for` loop is just as much a credential as
/// `token = Math.random()...` in one shot, and treating `+=` as a non-assignment (the original
/// gap) silently dropped the identifier `token` from the candidate list on every iteration-built
/// token, relying entirely on the enclosing function name instead — which misses the (very
/// common) case where the function itself has a generic name (`build`, `make`) and only the
/// accumulator variable is credential-named. Returns `None` when no such operator appears (a
/// bare expression statement, a function argument, a `return` with no local assignment).
fn assignment_target(before: &str) -> Option<String> {
    let chars: Vec<char> = before.chars().collect();
    let mut i = chars.len();
    while i > 0 {
        i -= 1;
        let c = chars[i];
        if c == '=' {
            let prev = if i > 0 { Some(chars[i - 1]) } else { None };
            let next = chars.get(i + 1).copied();
            if next == Some('=') || next == Some('>') {
                continue; // == or =>
            }
            if matches!(prev, Some('=') | Some('!') | Some('<') | Some('>')) {
                continue; // ==, !=, <=, >=
            }
            // Compound/accumulation assignment (`+=`, `-=`, `*=`, `/=`, `%=`, `&=`, `|=`, `^=`):
            // the operator character sits between the identifier and `=` and must be excluded
            // from the identifier scan, or `last_identifier` sees a trailing non-ident char and
            // returns `None` even though `token` is right there.
            let is_compound_op = matches!(
                prev,
                Some('+')
                    | Some('-')
                    | Some('*')
                    | Some('/')
                    | Some('%')
                    | Some('&')
                    | Some('|')
                    | Some('^')
            );
            let head_end = if is_compound_op { i - 1 } else { i };
            let head: String = chars[..head_end].iter().collect();
            return last_identifier(&head);
        }
        if c == ':' {
            // Skip `::` (Rust path separator / Ruby symbol-ish) — neither side is a plain
            // assignment target.
            let prev = if i > 0 { Some(chars[i - 1]) } else { None };
            let next = chars.get(i + 1).copied();
            if prev == Some(':') || next == Some(':') {
                continue;
            }
            // `c ? a : x` chooses a value; its target stands further left.
            let is_choice = chooses(&chars[..i]);
            if is_choice {
                continue;
            }
            let head: String = chars[..i].iter().collect();
            return last_identifier(&head);
        }
    }
    None
}

/// Whether a `:` after `chars` belongs to a `c ? a : b` and to no key or type.
fn chooses(chars: &[char]) -> bool {
    let mut depth = 0i32;
    for (i, c) in chars.iter().enumerate().rev() {
        match c {
            ')' | ']' | '}' => depth += 1,
            '(' | '[' | '{' if depth == 0 => return false,
            '(' | '[' | '{' => depth -= 1,
            '=' | ',' | ';' if depth == 0 => return false,
            '?' if depth == 0 => {
                let is_other = matches!(chars.get(i + 1), None | Some('.' | '?'))
                    || (i > 0 && chars[i - 1] == '?');
                if !is_other {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

/// The identifier immediately before the nearest UNMATCHED `(` scanning backward through
/// `before` — the innermost function call the PRNG expression is nested inside, e.g.
/// `generateShareToken(` in `generateShareToken(Math.random())`.
fn enclosing_call_name(before: &str) -> Option<String> {
    let chars: Vec<char> = before.chars().collect();
    let mut depth: i32 = 0;
    let mut i = chars.len();
    while i > 0 {
        i -= 1;
        match chars[i] {
            ')' => depth += 1,
            '(' => {
                if depth == 0 {
                    let head: String = chars[..i].iter().collect();
                    return last_identifier(&head);
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    None
}

/// The nearest enclosing function/method declaration's name, searching backward from
/// `from_line_idx` (exclusive) through up to 40 preceding lines of the SAME file. Recognizes
/// `function NAME(`, `async function NAME(`, `def NAME(`, and `const/let/var NAME = (` /
/// `= function` / `= async` (the arrow/anonymous-function assignment idiom). A bounded lookback
/// (not "scan to file start") keeps this cheap and keeps an unrelated same-named declaration
/// far above from ever being picked up.
fn enclosing_function_name(lines: &[&str], from_line_idx: usize) -> Option<String> {
    let bound = from_line_idx.saturating_sub(40);
    for idx in (bound..from_line_idx).rev() {
        if let Some(name) = declaration_name(lines[idx]) {
            return Some(name);
        }
    }
    None
}

fn declaration_name(line: &str) -> Option<String> {
    let trimmed = line.trim_start();
    // `export function NAME(` / `export async function NAME(` are the ordinary way a
    // module-level token/secret generator is declared in this codebase (and JS/TS generally) —
    // without these prefixes, every EXPORTED `generateShareToken`-style function was invisible
    // to the enclosing-function-name lookback, silently falling back to whatever same-line
    // context existed (often nothing, in the loop-accumulate shape with a generic local name).
    for kw in [
        "export default async function ",
        "export default function ",
        "export async function ",
        "export function ",
        "async function ",
        "function ",
        "def ",
    ] {
        if let Some(rest) = trimmed.strip_prefix(kw) {
            return leading_identifier(rest);
        }
    }
    for kw in ["export const ", "export let ", "const ", "let ", "var "] {
        if let Some(rest) = trimmed.strip_prefix(kw) {
            let eq_pos = rest.find('=')?;
            let name_part = rest[..eq_pos].trim();
            let after_eq = rest[eq_pos + 1..].trim_start();
            if after_eq.starts_with('(')
                || after_eq.starts_with("function")
                || after_eq.starts_with("async")
            {
                return leading_identifier(name_part);
            }
        }
    }
    None
}

fn leading_identifier(s: &str) -> Option<String> {
    let s = s.trim_start();
    let end = s
        .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
        .unwrap_or(s.len());
    if end == 0 {
        None
    } else {
        Some(s[..end].to_string())
    }
}

/// The trailing run of identifier characters (letter/digit/`_`/`$`) at the END of `text` —
/// recovers `shareToken` from `"  const shareToken"`, `token` from `"this.token"` / `"self.
/// password"`, and `resetCode` from `"{ resetCode"`. Returns `None` when `text` ends with no
/// identifier characters at all (whitespace-only, or a bare operator).
fn last_identifier(text: &str) -> Option<String> {
    let trimmed = text.trim_end();
    let ident_char = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let end = trimmed.len();
    let mut start = end;
    for (i, c) in trimmed.char_indices().rev() {
        if ident_char(c) {
            start = i;
        } else {
            break;
        }
    }
    if start == end {
        None
    } else {
        Some(trimmed[start..end].to_string())
    }
}

/// Strip a trailing line comment and any block-comment span from `line`. For `//`/`/* */`
/// languages (JS/TS, Go, Java, C#) this is byte-for-byte the same discipline as
/// [`crate::ui_dates::strip_comments`] (duplicated rather than shared — that helper is private
/// to its own module and this checker additionally needs the `#`-comment branch for Python/
/// Ruby, which have no block comments at all). Returns the stripped code plus whether the line
/// ENDS still inside an unterminated block comment, for the caller to carry into the next line.
fn strip_comments(line: &str, mut in_block_comment: bool, hash_comments: bool) -> (String, bool) {
    if hash_comments {
        // No block comments in this family; strip from the first unescaped `#` onward. Not
        // string-literal-aware (a `#` inside a string literal is a known, accepted limitation —
        // see the module doc), mirroring `ui_dates`'s own stance.
        let code = match line.find('#') {
            Some(pos) => &line[..pos],
            None => line,
        };
        return (code.to_string(), false);
    }

    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < chars.len() {
        if in_block_comment {
            if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                in_block_comment = false;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if chars[i] == '/' && chars.get(i + 1) == Some(&'/') {
            break;
        }
        if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
            in_block_comment = true;
            i += 2;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    (out, in_block_comment)
}

#[cfg(test)]
mod complete_shapes_tests;
#[cfg(test)]
mod correct_code_tests;
#[cfg(test)]
mod hostile_tests;
#[cfg(test)]
mod tests;
