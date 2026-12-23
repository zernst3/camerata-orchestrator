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
//! 3. A call to a function of this repository that raises an error for the wrong caller, or whose
//!    answer decides here in the same way. Such a function is held for a reviewer.
//!
//! [`Check::Perhaps`] is for what only a reader can judge: a helper that no file defines, a column
//! named like a secret in a comparison, the caller's id somewhere else in the body. Comments and the
//! texts of `RAISE` never count.

use std::collections::{BTreeMap, BTreeSet};

use super::caller_flow::{Caller, Flow};
use super::do_block::{code_only, has_word, one_line, quoted_texts};
use super::function_access::{input_parameters, split_at_commas, FunctionFacts, Reach, Unsure};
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

/// Parts of a function's name that may say so. Without its body nobody can tell.
const PERHAPS_CALLS: &[&str] = &[
    "member", "access", "allowed", "can_", "is_staff", "require", "assert", "ensure", "check_",
    "guard",
];

/// Parts of a name that may stand for a secret that only entitled people have.
const PERHAPS_SECRETS: &[&str] = &[
    "invite_code",
    "invitation_code",
    "access_code",
    "join_code",
    "share_code",
    "reset_code",
    "verification_code",
    "redeem_code",
    "coupon",
    "otp",
    "pin_hash",
    "passcode",
    "password",
    "api_key",
    "access_key",
    "share_key",
    "license_key",
    "key_hash",
    "code_hash",
    "nonce",
];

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

/// `body` with every quoted text blanked that stands between `raise` and the end of the statement.
fn without_messages(body: &str) -> String {
    let code = code_only(body);
    let mut out = body.to_string();
    let mut from = 0;
    while let Some(at) = find_word(&code, from, "raise") {
        let end = code[at..].find(';').map_or(code.len(), |i| at + i);
        // `code` is as long as `body`, and blank exactly where a text stands.
        out.replace_range(at..end, &code[at..end]);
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
    /// handed to a function.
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

    /// Whether the only writes are one narrow thing that a function made for visitors does: a new
    /// row in a table and in columns that say nothing about people, rights or money, or a counter
    /// of visits that goes up by one.
    pub(super) fn is_narrow_write(&self) -> bool {
        if self.runs_text() {
            return false;
        }
        let writes = self.writes();
        !writes.is_empty()
            && writes.iter().all(|(word, text)| match *word {
                "insert" => is_narrow_insert(text),
                "update" => is_counter(text),
                _ => false,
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

    /// Whether every query in the body asks for published rows alone. A column that is only shown, the
    /// drafts, or `or` beside it say nothing.
    pub(super) fn shows_published_rows(&self) -> bool {
        let text = one_line(&self.text);
        let mut filters = text.split(" where ");
        let queries = text.matches("select ").count();
        let first = filters.next();
        let filters: Vec<&str> = filters.collect();
        first.is_some() && queries == filters.len() && filters.iter().all(|f| asks_for_published(f))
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
        if let Some(name) = calls.iter().find(stops) {
            return Check::Elsewhere(format!(
                "it calls `{name}`, which raises an error for the wrong caller"
            ));
        }
        for name in calls.iter().filter(|name| callees.telling.contains(*name)) {
            let mut all = own.clone();
            all.push(format!("{name}("));
            if flow.caller(&all) == Caller::Decides && flow.compares(&all[own.len()..]) {
                return Check::Elsewhere(format!(
                    "it goes by the answer of `{name}`, which asks who the caller is"
                ));
            }
        }
        let mut with_email = own.clone();
        with_email.push("auth.email(".to_string());
        if flow.caller(&with_email) == Caller::Decides {
            return Check::Elsewhere("it asks for the caller's `auth.email()`".to_string());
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
        if flow.compares(&marks(&["request.headers", "current_setting("])) {
            return Check::Perhaps("It reads a setting of the request or the session");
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
        let unknown = |name: &&String| {
            (contains_any(name, PERHAPS_CALLS) || sounds_like_a_check(name))
                && !callees.known.contains(name.as_str())
        };
        if calls.iter().any(|name| unknown(&name)) {
            return Check::Perhaps(
                "It calls a function that may check the caller, and no file defines that one",
            );
        }
        if compares(&chars, PERHAPS_SECRETS, &self.params) {
            return Check::Perhaps(
                "It compares a code or key that may be known to entitled people only",
            );
        }
        Check::Missing
    }

    /// How a call to this function can be a check.
    fn role_as_helper(&self, facts: &FunctionFacts, callees: &Callees) -> Helper {
        let flow = self.flow();
        let mut asked = marks(IDENTITY);
        asked.push("auth.email(".to_string());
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
    /// The text calls it one, but the function does not show it by itself: what a reviewer has to
    /// look at.
    Elsewhere(String),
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
pub(super) fn correct_because(facts: &FunctionFacts, around: &Surroundings) -> Option<String> {
    if let Some(why) = &facts.side {
        return Some(why.clone());
    }
    if let Some(place) = &facts.invoker_by {
        return Some(format!(
            "the statement at {place} switches it to `SECURITY INVOKER`, so it runs with the \
             rights of its caller"
        ));
    }
    if around.hooks.contains(&facts.name) {
        return Some(
            "the API itself runs it before each request (`pgrst.db_pre_request`)".to_string(),
        );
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
        _ if facts.reach_unsure == Some(Unsure::Loop) => Some(
            "A `DO` block takes the right to call away from functions it picks at run time, so check \
             whether this one is among them.",
        ),
        _ if facts.reach_unsure == Some(Unsure::LooseFile) => Some(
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

/// What other statements say about a function or a table.
#[derive(Default)]
pub(super) struct Surroundings {
    /// The functions the API runs before each request.
    pub(super) hooks: BTreeSet<(String, String)>,
    /// The functions that access policies call, by name without schema.
    pub(super) in_policies: BTreeSet<String>,
    /// Tables whose read policies all ask who the caller is, by name without schema.
    pub(super) private_tables: BTreeSet<String>,
}

impl Surroundings {
    pub(super) fn read(files: &[(String, String)]) -> Self {
        let mut found = Self::default();
        let mut open_tables = BTreeSet::new();
        for (path, content) in files.iter().filter(|(path, _)| path.ends_with(".sql")) {
            let lower = content.to_ascii_lowercase();
            let about = ["policy", "db_pre_request"];
            if !about.iter().any(|word| lower.contains(word))
                || !super::replay_files::describes_the_database(path)
            {
                continue;
            }
            for stmt in split_statements(content) {
                let text = one_line(&stmt.text);
                if text.starts_with("alter ") && text.contains("pgrst.db_pre_request") {
                    let named = quoted_texts(&text);
                    found.hooks.extend(named.iter().map(|name| {
                        let (schema, own) = name.split_once('.').unwrap_or(("public", name));
                        (schema.to_string(), own.to_string())
                    }));
                }
                let Some(ParsedStmt::CreatePolicy { table, .. }) = classify_statement(&stmt.text)
                else {
                    continue;
                };
                let chars: Vec<char> = text.chars().collect();
                found.in_policies.extend(calls(&chars));
                let write_only = [" for insert", " for update", " for delete"];
                if write_only.iter().any(|w| text.contains(w)) {
                    continue;
                }
                if text.contains("auth.uid(") || text.contains("auth.jwt(") {
                    found.private_tables.insert(table);
                } else {
                    open_tables.insert(table);
                }
            }
        }
        found.private_tables.retain(|t| !open_tables.contains(t));
        found
    }
}

// ── Writes made for visitors ────────────────────────────────────────────────────────────────

/// Parts of a table's or a column's name that make a write more than a narrow thing: whose row it
/// is, what someone may do, and money.
const NOT_NARROW: &[&str] = &[
    "user_id",
    "owner",
    "author",
    "account",
    "org",
    "tenant",
    "team",
    "customer",
    "member",
    "created_by",
    "profile",
    "role",
    "admin",
    "permission",
    "plan",
    "tier",
    "subscription",
    "balance",
    "credit",
    "amount",
    "price",
    "payment",
    "invoice",
    "quota",
    "limit",
    "point",
    "reward",
    "stock",
    "quantity",
    "session",
    "key",
    "token",
    "secret",
    "verified",
    "approved",
    "users",
    "invit",
];

/// Parts of the name of a table that a visitor may write to: the cases that the rule names.
const FOR_VISITORS: &[&str] = &[
    "contact",
    "feedback",
    "newsletter",
    "waitlist",
    "waiting_list",
    "inquir",
    "enquir",
    "vote",
    "page_view",
];

/// Parts of a column's name that count how often something was seen.
const COUNTS_VISITS: &[&str] = &["view", "hit", "visit", "click", "download", "impression"];

/// `insert into contact_messages (email, message) ...` without `do update`.
fn is_narrow_insert(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let Some(into) = find_word(text, 0, "into") else {
        return false;
    };
    let Some(((_, table), after)) = parse_qualified_name(&chars, into + "into".len()) else {
        return false;
    };
    let open = skip_ws(&chars, after);
    let Some(close) = closing_paren(&chars, open) else {
        return false;
    };
    let columns: String = chars[open..close].iter().collect();
    // Without a list of columns nobody sees what goes in.
    let listed = !has_word(&columns, "select");
    listed
        && contains_any(&table, FOR_VISITORS)
        && !contains_any(&table, NOT_NARROW)
        && !contains_any(&columns, NOT_NARROW)
}

/// `update posts set views = views + 1 where ...`, with at most a time beside it.
fn is_counter(text: &str) -> bool {
    let end = text.find(';').unwrap_or(text.len());
    let text = &text[..end];
    let Some(set) = find_word(text, 0, "set") else {
        return false;
    };
    let to = find_word(text, set, "where").unwrap_or(text.len());
    let mut counts = false;
    for part in split_at_commas(&text[set + "set".len()..to]) {
        let compact: String = part.chars().filter(|c| !c.is_whitespace()).collect();
        let Some((column, value)) = compact.split_once('=') else {
            return false;
        };
        let by = value
            .strip_prefix(column)
            .or_else(|| value.strip_prefix(format!("coalesce({column},0)").as_str()))
            .and_then(|rest| rest.strip_prefix('+'));
        if by == Some("1")
            && contains_any(column, COUNTS_VISITS)
            && !contains_any(column, NOT_NARROW)
        {
            counts = true;
        } else if value != "now()" || !column.ends_with("_at") {
            return false;
        }
    }
    counts
}

/// `is_published`, `p.published = true`, `published_at <= now()` or `visibility = 'public'` as one of
/// the conditions that all have to hold.
fn asks_for_published(filter: &str) -> bool {
    let end = filter.find(';').unwrap_or(filter.len());
    let filter = &filter[..end];
    !has_word(&code_only(filter), "or")
        && filter.split(" and ").any(|term| {
            let term = term.trim().trim_matches(['(', ')']);
            let ends = [" order by ", " limit ", " group by "];
            let end = ends.iter().filter_map(|e| term.find(e)).min();
            let mut words = term[..end.unwrap_or(term.len())].splitn(2, ' ');
            let column = words.next().unwrap_or_default();
            let column = column.rsplit('.').next().unwrap_or_default();
            let asks = words.next().unwrap_or_default().trim();
            match column {
                "published" | "is_published" | "is_public" | "listed" | "is_listed" => {
                    matches!(asks, "" | "= true" | "is true")
                }
                "published_at" => {
                    matches!(asks, "is not null" | "<= now()" | "< now()")
                }
                "visibility" => matches!(asks, "= 'public'" | "= 'published'"),
                _ => false,
            }
        })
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
