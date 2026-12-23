//! What the body of a database function does and whether anything in it checks the caller: the half
//! that `SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1` (writes) and
//! `SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1` (reads) share.
//!
//! # What counts as a check
//!
//! 1. An identity accessor: `auth.uid()`, `auth.jwt()`, `auth.role()`, `auth.email()` or the claims
//!    of the request, when it decides what happens ([`super::caller_flow`]). Written into a log it is
//!    none.
//! 2. An `if` that compares something named like a secret, a token or a signature and then raises an
//!    error or ends the function. These two alone make a function quiet.
//!
//! Another function never counts as the check: whom it refuses, and whether that fits what happens
//! here, is not read. A call of one that is named like a check ([`ROLE_CALLS`], [`SECRETS`]) is a
//! question for a reader ([`Check::Perhaps`]), and so is a comparison with something named like a
//! secret and the caller's id somewhere else in the body. Comments and the text of a `RAISE` never
//! count.

use std::collections::{BTreeMap, BTreeSet};

use super::caller_flow::{Caller, Flow};
use super::do_block::{code_only, has_word, one_line};
use super::function_access::{input_parameters, FunctionFacts, Reach};
use super::splitter::{split_statements, SqlStatement};
use super::sql_parse::{
    classify_statement, first_dollar_quote_start, match_kw_seq, parse_qualified_name, skip_ws,
    ParsedStmt,
};
use super::sql_quotes::{closing_paren, quoted_end, strip_sql_comments};

/// Write-statement keywords. `MERGE` is PG15+.
const WRITES: &[&str] = &["insert", "update", "delete", "truncate", "merge"];

/// Calls that hand a text to PostgreSQL to run, beside `EXECUTE`.
const RUNS_TEXT: &[&str] = &["dblink", "query_to_xml", "cron"];

const IDENTITY: &[&str] = &["auth.uid(", "auth.jwt(", "auth.role(", "request.jwt"];

/// Parts of a function's name that say it checks a role or a right.
const ROLE_CALLS: &[&str] = &["role", "owner", "permission", "authoriz", "admin", "verify"];

/// Parts of a name that stand for a shared secret.
const SECRETS: &[&str] = &["secret", "token", "signature"];

/// A function as the two rules read it.
pub(super) struct Routine {
    /// The names of its input parameters, in lower case.
    pub(super) params: Vec<String>,
    /// The body in lower case, without comments and without the texts of `RAISE`.
    text: String,
    /// The same with every quoted text blanked.
    pub(super) code: String,
}

/// `CREATE FUNCTION` or `CREATE PROCEDURE` with a dollar-quoted body, `None` for anything else.
pub(super) fn parse_routine(stmt: &SqlStatement, _file: &str) -> Option<Routine> {
    let raw: Vec<char> = stmt.text.chars().collect();
    let upper: Vec<char> = raw.iter().map(|c| c.to_ascii_uppercase()).collect();
    let word = |i: usize, words: &[&str]| {
        match_kw_seq(&upper, skip_ws(&upper, i), words).map(|j| skip_ws(&upper, j))
    };
    let i = word(0, &["CREATE"])?;
    let i = word(i, &["OR", "REPLACE"]).unwrap_or(i);
    let i = word(i, &["FUNCTION"]).or_else(|| word(i, &["PROCEDURE"]))?;
    let (_, after) = parse_qualified_name(&raw, i)?;
    let open = skip_ws(&raw, after);
    let (params, after) = match closing_paren(&raw, open) {
        Some(close) => {
            let list: String = raw[open + 1..close].iter().collect();
            let names = input_parameters(&list).into_iter().filter_map(|p| p.name);
            (names.collect(), close + 1)
        }
        None => (Vec::new(), open),
    };
    let start = first_dollar_quote_start(&raw, after)?;
    let quoted: String = raw[start..quoted_end(&raw, start)?].iter().collect();
    let mark = quoted[1..].find('$')? + 2;
    let inside = quoted.get(mark..quoted.len().checked_sub(mark)?)?;
    let text = without_messages(&strip_sql_comments(inside).to_lowercase());
    Some(Routine {
        params,
        code: code_only(&text),
        text,
    })
}

const RAISE_LEVELS: [&str; 6] = ["debug", "log", "info", "notice", "warning", "exception"];

/// `body` with the message of every `raise` blanked: the one text that comes first. A value behind it
/// can be a call that does something.
fn without_messages(body: &str) -> String {
    let code = code_only(body);
    let mut out = body.to_string();
    let mut from = 0;
    while let Some(at) = find_word(&code, from, "raise") {
        let end = code[at..].find(';').map_or(code.len(), |i| at + i);
        let text = body[at..end].find(['\'', '$']).map(|i| at + i);
        // Behind anything else than the level it is no message: `raise exception using message = f('…')`.
        let text = text.filter(|&i| {
            let mut before = body[at..i].split_whitespace().skip(1);
            before.all(|word| RAISE_LEVELS.contains(&word) || word == "e")
        });
        if let Some((start, end)) = text.and_then(|i| Some((i, quoted_end(body.as_bytes(), i)?))) {
            // `code` is as long as `body`, and blank exactly where a text stands.
            let end = end.min(body.len());
            out.replace_range(start..end, &code[start..end]);
        }
        from = end;
    }
    out
}

/// The byte index of `word`, standing alone, in `code` from `from`.
fn find_word(code: &str, from: usize, word: &str) -> Option<usize> {
    let bytes = code.as_bytes();
    let in_name = |i: usize| bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_';
    code.get(from..)?
        .match_indices(word)
        .map(|(i, _)| i + from)
        .find(|&i| {
            let end = i + word.len();
            (i == 0 || !in_name(i - 1)) && (end == bytes.len() || !in_name(end))
        })
}

impl Routine {
    /// Whether the function hands a text to PostgreSQL to run.
    fn runs_text(&self) -> bool {
        has_word(&self.code, "execute") || RUNS_TEXT.iter().any(|name| self.code.contains(name))
    }

    /// The code, and with it the quoted texts when the function runs some of them.
    fn runs(&self) -> &str {
        if self.runs_text() {
            &self.text
        } else {
            &self.code
        }
    }

    /// The write statements in the body: the keyword and the text from there on. `select ... for
    /// update` locks a row and writes nothing.
    fn writes(&self) -> Vec<(&'static str, &str)> {
        let text = self.runs();
        let mut found = Vec::new();
        for word in WRITES {
            let mut from = 0;
            while let Some(at) = find_word(text, from, word) {
                from = at + word.len();
                let before = text[..at].trim_end();
                let locks = *word == "update"
                    && (ends_with_word(before, "for") || ends_with_word(before, "key"));
                if !locks {
                    found.push((*word, &text[at..]));
                }
            }
        }
        found
    }

    pub(super) fn is_mutating(&self) -> bool {
        !self.writes().is_empty()
    }

    /// Whether a word for a write stands in a text that is no message: one that is compared or
    /// handed to a function, which may run it.
    pub(super) fn names_a_write(&self) -> bool {
        WRITES.iter().any(|word| {
            let mut from = 0;
            while let Some(at) = find_word(&self.text, from, word) {
                from = at + word.len();
                let before = self.text[..at].trim_end();
                if !(ends_with_word(before, "for") || ends_with_word(before, "key")) {
                    return true;
                }
            }
            false
        })
    }

    /// The other side of every comparison with one of the function's own parameters.
    pub(super) fn filters(&self) -> Vec<String> {
        let code: Vec<char> = self.code.chars().collect();
        let mut found = Vec::new();
        for i in (0..code.len()).filter(|&i| code[i] == '=') {
            let more = (i > 0 && matches!(code[i - 1], ':' | '<' | '>' | '=' | '!'))
                || code.get(i + 1) == Some(&'=');
            if more {
                continue;
            }
            let (left, right) = (ident_before(&code, i), ident_after(&code, i + 1));
            let param = |side: &Option<String>| {
                side.as_ref().is_some_and(|name| self.params.contains(name))
            };
            if param(&right) {
                found.push(left.unwrap_or_default());
            } else if param(&left) {
                found.push(right.unwrap_or_default());
            }
        }
        found
    }

    /// The tables the body reads, without their schema.
    pub(super) fn tables_read(&self) -> BTreeSet<String> {
        let chars: Vec<char> = self.code.chars().collect();
        let mut found = BTreeSet::new();
        for word in ["from", "join"] {
            let mut from = 0;
            while let Some(at) = find_word(&self.code, from, word) {
                from = at + word.len();
                if let Some(((_, table), _)) = parse_qualified_name(&chars, from) {
                    found.insert(table);
                }
            }
        }
        found
    }

    /// Whether something the body runs or compares holds one of `words`, as a word of its own.
    pub(super) fn holds_word(&self, words: &[&str]) -> bool {
        words.iter().any(|word| has_word(&self.text, word))
    }

    /// The body as [`Flow`] reads it.
    fn flow(&self) -> Flow<'_> {
        Flow::of(&self.text, &self.code, &self.params)
    }

    /// Rule by rule, see the module's text.
    pub(super) fn check(&self, callees: &Callees) -> Check {
        let flow = self.flow();
        let own = marks(IDENTITY);
        let direct = flow.caller(&own);
        if direct == Caller::Decides {
            return Check::Found;
        }
        let secret = |text: &str| {
            // An empty text is no secret.
            let mut text = text.to_string();
            for sign in ["=", "<>", "!="] {
                text = text.replace(&format!("{sign} ''"), " ");
            }
            let text: Vec<char> = text.chars().collect();
            compares(&text, SECRETS, &self.params)
        };
        if flow.stops_when(secret) {
            return Check::Found;
        }
        let chars: Vec<char> = self.runs().chars().collect();
        let calls = calls(&chars);
        let stops = |name: &&String| {
            callees.stopping.contains(*name) && flow.always_runs(&format!("{name}("))
        };
        let tells = |name: &&String| {
            let mut all = own.clone();
            all.push(format!("{name}("));
            callees.telling.contains(*name)
                && flow.caller(&all) == Caller::Decides
                && flow.compares(&all[own.len()..])
        };
        let named = |name: &&String| sounds_like_a_check(name);
        if calls
            .iter()
            .filter(named)
            .any(|name| stops(&name) || tells(&name))
        {
            return Check::Perhaps(
                "It calls a function that is named like a check and asks who the caller is, but \
                 whom that one refuses is not read",
            );
        }
        if direct == Caller::Named {
            return Check::Perhaps(
                "It names the caller, but nothing in it shows that this decides which rows it \
                 touches",
            );
        }
        if compares(&chars, SECRETS, &self.params) {
            return Check::Perhaps(
                "It compares something named like a secret, which is a check when only entitled \
                 people have it",
            );
        }
        // `is_admin()` that only answers true, or that takes the user id from its caller.
        let hollow = |name: &&String| {
            sounds_like_a_check(name)
                && callees.known.contains(*name)
                && !callees.stopping.contains(*name)
                && !callees.telling.contains(*name)
                && flow.compares(&[format!("{name}(")])
        };
        if calls.iter().any(|name| hollow(&name)) {
            return Check::Perhaps(
                "It calls a function that is named like a check, but the body of that one shows \
                 none",
            );
        }
        let unknown =
            |name: &&String| sounds_like_a_check(name) && !callees.known.contains(name.as_str());
        if calls.iter().any(|name| unknown(&name)) {
            return Check::Perhaps(
                "It calls a function that may check the caller, and no file defines that one",
            );
        }
        Check::Missing
    }

    /// How a call to this function can be a check.
    fn role_as_helper(&self, facts: &FunctionFacts, callees: &Callees) -> Helper {
        let flow = self.flow();
        let mut asked = marks(IDENTITY);
        asked.extend(callees.telling.iter().map(|name| format!("{name}(")));
        let calls_one = || {
            let mut all = callees.stopping.iter();
            all.any(|name| flow.always_runs(&format!("{name}(")))
        };
        if flow.stops_the_caller(&asked) || calls_one() {
            Helper::Stops
        } else if facts.returns_nothing || self.is_mutating() {
            Helper::None
        } else if flow.compares(&asked)
            || (!facts.returns_boolean && self.params.is_empty() && flow.names(&asked))
        {
            Helper::Tells
        } else {
            Helper::None
        }
    }
}

/// What a call to a function does for the check of the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Helper {
    None,
    /// It raises an error for the wrong caller.
    Stops,
    /// Its answer depends on who the caller is.
    Tells,
}

fn marks(words: &[&str]) -> Vec<String> {
    words.iter().map(ToString::to_string).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Check {
    Found,
    /// What may be one, for a finding's text.
    Perhaps(&'static str),
    Missing,
}

/// The functions of the repository by name, and how a call to one can be a check. A name two of them
/// share (an overload, another database) counts only when each of them does the same.
#[derive(Default)]
pub(super) struct Callees {
    known: BTreeSet<String>,
    stopping: BTreeSet<String>,
    telling: BTreeSet<String>,
}

impl Callees {
    pub(super) fn of(functions: &[(Routine, FunctionFacts)]) -> Self {
        let functions = functions.iter().filter(|(_, facts)| facts.side.is_none());
        let mut found = Self::default();
        // A few rounds for a helper that calls a helper.
        for _ in 0..3 {
            let mut helpers: BTreeMap<&str, Helper> = BTreeMap::new();
            for (routine, facts) in functions.clone() {
                let own = routine.role_as_helper(facts, &found);
                let all = helpers.entry(&facts.name.1).or_insert(own);
                if *all != own {
                    *all = Helper::None;
                }
            }
            let with = |helper: Helper| {
                let all = helpers.iter().filter(move |(_, own)| **own == helper);
                all.map(|(name, _)| (*name).to_string()).collect()
            };
            found = Self {
                known: helpers.keys().map(ToString::to_string).collect(),
                stopping: with(Helper::Stops),
                telling: with(Helper::Tells),
            };
        }
        found
    }
}

/// Why the rules' texts call the function correct although its own body shows no check, `None` when
/// they do not. Such a function is held for a reviewer.
pub(super) fn correct_because(facts: &FunctionFacts) -> Option<String> {
    if let Some(why) = &facts.side {
        return Some(why.clone());
    }
    if let Some(place) = &facts.invoker_by {
        return Some(format!(
            "the statement at {place} switches it to `SECURITY INVOKER`, so it runs with the \
             rights of its caller"
        ));
    }
    facts.closed_by.clone()
}

/// The sentence of a finding that holds correct code for a reviewer.
pub(super) fn held(why: &str) -> String {
    format!("The rule text calls this correct because {why}. Check that this is so.")
}

/// Whether the function counts at all: with its owner's rights and for people outside, or held for
/// one of the reasons above.
pub(super) fn is_in_reach(facts: &FunctionFacts) -> bool {
    (facts.definer || facts.invoker_by.is_some())
        && (facts.reach != Reach::No || facts.closed_by.is_some())
}

/// Why nobody can tell from the files that people outside can call the function, `None` when they
/// show it.
pub(super) fn doubt_about_reach(facts: &FunctionFacts) -> Option<&'static str> {
    match facts.reach {
        _ if facts.reach_unsure => Some(
            "A `.sql` file outside the migrations takes the right to call it away, so check that this \
             file runs against the production database.",
        ),
        // The sentence about who can call it already says what to check.
        Reach::PlatformDefault | Reach::GrantedSchemaUnknown => Some(""),
        Reach::Granted if !facts.data_api => Some(
            "Nothing in the files shows an API on top of the database. When only the app's own \
             server connects to it, this is no fault.",
        ),
        _ => None,
    }
}

/// The tables whose read policies all ask who the caller is, by name without schema.
pub(super) fn private_tables(files: &[(String, String)]) -> BTreeSet<String> {
    let mut private = BTreeSet::new();
    let mut open = BTreeSet::new();
    for (path, content) in files.iter().filter(|(path, _)| path.ends_with(".sql")) {
        if !content.to_ascii_lowercase().contains("policy")
            || !super::replay_files::describes_the_database(path)
        {
            continue;
        }
        for stmt in split_statements(content) {
            let Some(ParsedStmt::CreatePolicy { table, .. }) = classify_statement(&stmt.text)
            else {
                continue;
            };
            let text = one_line(&stmt.text);
            let write_only = [" for insert", " for update", " for delete"];
            if write_only.iter().any(|w| text.contains(w)) {
                continue;
            }
            if text.contains("auth.uid(") || text.contains("auth.jwt(") {
                private.insert(table);
            } else {
                open.insert(table);
            }
        }
    }
    private.retain(|t| !open.contains(t));
    private
}

/// `has_role`, `verify_signature`: what stands for a check when nobody can see its body.
fn sounds_like_a_check(name: &str) -> bool {
    contains_any(name, ROLE_CALLS) || contains_any(name, SECRETS)
}

// ── Calls and comparisons ───────────────────────────────────────────────────────────────────

fn contains_any(name: &str, parts: &[&str]) -> bool {
    parts.iter().any(|part| name.contains(part))
}

fn ends_with_word(text: &str, word: &str) -> bool {
    text.strip_suffix(word)
        .is_some_and(|rest| !rest.ends_with(|c: char| c.is_alphanumeric() || c == '_'))
}

/// The names of all function calls, without their schema. `insert into user_roles (user_id)` names
/// a table and its columns.
fn calls(text: &[char]) -> Vec<String> {
    let mut found = Vec::new();
    let mut i = 0;
    let mut previous = String::new();
    while i < text.len() {
        if !(text[i].is_alphabetic() || text[i] == '_') {
            i += 1;
            continue;
        }
        let start = i;
        while i < text.len() && (text[i].is_alphanumeric() || matches!(text[i], '_' | '.')) {
            i += 1;
        }
        let name: String = text[start..i].iter().collect();
        if text.get(skip_ws(text, i)) == Some(&'(') && previous != "into" {
            found.push(name.rsplit('.').next().unwrap_or(&name).to_string());
        }
        previous = name;
    }
    found
}

/// Whether a comparison (`<>`, `!=`, `is distinct from` or a `=` that guards something) has a name
/// with one of `parts` on a side. The id of a token is no secret, and two parameters are both the
/// caller's.
fn compares(text: &[char], parts: &[&str], params: &[String]) -> bool {
    let sides = |at: usize, length: usize| {
        let sides = [ident_before(text, at), ident_after(text, at + length)];
        let mut names = sides.iter().flatten();
        let sent = sides.iter().flatten().filter(|n| params.contains(n));
        sent.count() < 2 && names.any(|n| contains_any(n, parts) && !n.ends_with("_id"))
    };
    (0..text.len()).any(|i| match (text[i], text.get(i + 1)) {
        ('<', Some('>')) | ('!', Some('=')) => sides(i, 2),
        // `:=` assigns, and an order is no check of identity.
        ('=', _) if i > 0 && matches!(text[i - 1], ':' | '<' | '>' | '!') => false,
        ('=', _) => is_guard_context(text, i) && sides(i, 1),
        _ => false,
    })
}

/// Words that open a condition. The nearest of these and [`ASSIGNS`] before a `=` decides what it
/// is: `update users set api_token = null where id = p_id` holds one of each.
const GUARDS: &[&str] = &["where", "if", "when", "elsif", "and", "or"];
const ASSIGNS: &[&str] = &["set", "values", "insert"];

fn is_guard_context(text: &[char], at: usize) -> bool {
    let mut end = at;
    while end > 0 {
        let c = text[end - 1];
        if c == ';' {
            return false;
        }
        if !(c.is_alphanumeric() || c == '_') {
            end -= 1;
            continue;
        }
        let mut start = end;
        while start > 0 && (text[start - 1].is_alphanumeric() || text[start - 1] == '_') {
            start -= 1;
        }
        let word: String = text[start..end].iter().collect();
        if GUARDS.contains(&word.as_str()) {
            return true;
        }
        if ASSIGNS.contains(&word.as_str()) {
            return false;
        }
        end = start;
    }
    false
}

/// The name right before `at`.
fn ident_before(text: &[char], at: usize) -> Option<String> {
    let end = (0..at).rev().find(|&i| !text[i].is_whitespace())? + 1;
    let length = text[..end]
        .iter()
        .rev()
        .take_while(|c| c.is_alphanumeric() || **c == '_')
        .count();
    (length > 0).then(|| text[end - length..end].iter().collect())
}

/// The name right after `at`, without the alias or the function's name in front of it.
fn ident_after(text: &[char], at: usize) -> Option<String> {
    let start = skip_ws(text, at);
    let name: String = text[start.min(text.len())..]
        .iter()
        .take_while(|c| c.is_alphanumeric() || matches!(**c, '_' | '.'))
        .collect();
    let last = name.rsplit('.').next()?;
    (!last.is_empty()).then(|| last.to_string())
}
