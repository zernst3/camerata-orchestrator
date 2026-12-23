//! The text of a `DO` block: its code, its quoted texts and the statements in it, each with what
//! decides whether it runs. A block is read, never run.

use super::function_access::Stmt;
use super::splitter::split_statements;
use super::sql_parse::{match_kw_seq, parse_qualified_name};
use super::sql_quotes::{closing_paren, code_chars, quoted_end, strip_sql_comments};

#[derive(Debug, Clone)]
pub(super) struct DoBlock {
    /// The code in lower case on one line, with every quoted text.
    pub(super) text: String,
    pub(super) statements: Vec<DoStatement>,
}

/// One statement of a block.
#[derive(Debug, Clone)]
pub(super) struct DoStatement {
    /// As written, without the `begin`, `if ... then` or `loop` in front of it.
    pub(super) text: String,
    /// The line in the block it starts on, from 0.
    pub(super) line: usize,
    /// The conditions of every `if` around it, in lower case.
    conditions: Vec<String>,
    /// `for r in select ...` of every loop around it, in lower case.
    loops: Vec<String>,
    /// A `continue` in one of the loops leaves some of its rows out.
    skips: bool,
    /// Something else decides whether it runs, or undoes it: an `else`, a `case`, a handler for
    /// errors, an `exit`, or a `return` before it.
    doubt: bool,
}

/// What a statement is about, for the question whether a condition in front of it is always true.
#[derive(Debug, Default)]
struct Subject {
    /// The schema and name of the table or function, which exists when the block runs.
    name: Option<(String, String)>,
    /// The roles that a `REVOKE` names.
    roles: Vec<String>,
    /// The block stands in a Supabase project, whose databases all have the API's roles.
    in_supabase: bool,
}

impl Subject {
    /// `DROP FUNCTION f(uuid)`, `ALTER TABLE t ...` or `REVOKE ... ON [FUNCTION] f(uuid) FROM ...`.
    fn of(text: &str, in_supabase: bool) -> Self {
        let raw: Vec<char> = text.chars().collect();
        let upper: Vec<char> = raw.iter().map(|c| c.to_ascii_uppercase()).collect();
        let stmt = Stmt {
            raw: &raw,
            upper: &upper,
        };
        let after = |words: &[&str]| (0..raw.len()).find_map(|i| stmt.words(i, words));
        let revokes = stmt.words(0, &["REVOKE"]).is_some();
        let mut at = if revokes {
            after(&["ON"])
        } else {
            stmt.words(0, &["ALTER"])
                .or_else(|| stmt.words(0, &["DROP"]))
        };
        for words in [
            &["FUNCTION"][..],
            &["PROCEDURE"],
            &["ROUTINE"],
            &["TABLE"],
            &["IF", "EXISTS"],
            &["ONLY"],
        ] {
            at = at.map(|i| stmt.words(i, words).unwrap_or(i));
        }
        let from = after(&["FROM"]).filter(|_| revokes);
        Self {
            name: at
                .and_then(|i| parse_qualified_name(&raw, i))
                .map(|(name, _)| name),
            roles: from.map(|i| stmt.roles(i)).unwrap_or_default(),
            in_supabase,
        }
    }
}

/// How surely a statement built in a loop runs for the rows of its query.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Rows {
    /// It may not run at all, or stops after some rows.
    Unknown,
    /// A condition asks something about the row.
    Some,
    All,
}

impl DoBlock {
    /// `None` for a statement that is no `DO` block.
    pub(super) fn read(statement: &str) -> Option<Self> {
        let raw: Vec<char> = statement.chars().collect();
        let upper: Vec<char> = raw.iter().map(|c| c.to_ascii_uppercase()).collect();
        match_kw_seq(&upper, 0, &["DO"])?;
        let start = (0..raw.len()).find(|&i| matches!(raw[i], '\'' | '$'))?;
        let end = quoted_end(&raw, start)?;
        let inside: String = raw[start..end].iter().collect();
        let body = if raw[start] == '\'' {
            inside.trim_matches('\'').replace("''", "'")
        } else {
            let mark = inside[1..].find('$')? + 2;
            let end = inside.len().saturating_sub(mark).max(mark);
            inside.get(mark..end)?.to_string()
        };
        let body = strip_sql_comments(&body);
        Some(Self {
            text: one_line(&body),
            statements: Walk::default().through(&body),
        })
    }
}

impl DoStatement {
    /// The statements this one runs that start with one of `starts`: itself, or those in the one
    /// fixed text of an `EXECUTE`.
    pub(super) fn runs(&self, starts: &[&[&str]]) -> Vec<String> {
        let begins = |text: &str| {
            let upper: Vec<char> = text.to_ascii_uppercase().chars().collect();
            starts
                .iter()
                .any(|words| match_kw_seq(&upper, 0, words).is_some())
        };
        if begins(&self.text) {
            return vec![self.text.clone()];
        }
        let literals = literals(&self.text);
        let ([only], false) = (literals.as_slice(), self.text.contains("||")) else {
            return Vec::new();
        };
        if !self.is_execute() || only.contains('%') {
            return Vec::new();
        }
        let inside = split_statements(only).into_iter().map(|s| s.text);
        inside.filter(|text| begins(text)).collect()
    }

    fn is_execute(&self) -> bool {
        let code = one_line(&code_only(&self.text));
        code.starts_with("execute ") || code == "execute"
    }

    /// Every `GRANT` that this statement may run, whatever decides that: written plainly, as a text
    /// or built. A gap in a built one stands for each of `schemas` that its loop may pick from, and
    /// for each role outside that the block names.
    pub(super) fn grants(&self, block: &DoBlock, schemas: &[String]) -> Vec<String> {
        let mut found = Vec::new();
        let code = code_only(&self.text).to_ascii_lowercase();
        for (at, _) in code.match_indices("grant ") {
            let alone = at == 0 || !code.as_bytes()[at - 1].is_ascii_alphanumeric();
            let option = code[at..].starts_with("grant option") || code[..at].ends_with('_');
            if alone && !option {
                found.push(self.text[at..].to_string());
            }
        }
        for literal in literals(&self.text) {
            for statement in split_statements(&literal) {
                let text = one_line(&statement.text);
                if !text.starts_with("grant ") {
                    continue;
                }
                let whole = !text.contains('%') && ends_after_a_role(&text);
                if whole {
                    found.push(statement.text);
                } else {
                    found.extend(filled(&text, block, self.looped_over(), schemas));
                }
            }
        }
        found
    }

    /// Whether `text`, one of the statements that this one [runs](Self::runs), surely does, once.
    pub(super) fn surely_runs(&self, text: &str, in_supabase: bool) -> bool {
        let about = Subject::of(text, in_supabase);
        !self.doubt
            && self.loops.is_empty()
            && self.conditions.iter().all(|c| is_always_true(c, &about))
    }

    /// The query or list of the loop the statement stands in.
    pub(super) fn looped_over(&self) -> Option<&str> {
        self.loops.last().map(String::as_str)
    }

    /// For how many rows of [`Self::looped_over`] the statement runs.
    pub(super) fn rows(&self, in_supabase: bool) -> Rows {
        let Some(header) = self.looped_over() else {
            return Rows::Unknown;
        };
        let about = Subject {
            in_supabase,
            ..Subject::default()
        };
        let code = code_only(header);
        let stops = ["limit", "offset", "fetch", "tablesample"];
        let each = matches!(code.split(' ').next(), Some("for" | "foreach"));
        let row = row_name(header);
        if self.doubt || !each || stops.iter().any(|w| has_word(&code, w)) {
            return Rows::Unknown;
        }
        let open = self
            .conditions
            .iter()
            .filter(|c| !is_always_true(c, &about) && !asks_for_what_is_open(c, row));
        let mut some = self.skips || self.loops.len() > 1;
        for condition in open {
            if !asks_for_the_row(condition, row) {
                return Rows::Unknown;
            }
            some = true;
        }
        if some {
            Rows::Some
        } else {
            Rows::All
        }
    }
}

/// The name that a loop gives to each row.
fn row_name(header: &str) -> &str {
    header.split(' ').nth(1).unwrap_or_default()
}

/// Whether a condition asks for the row alone and not for the database it runs in.
fn asks_for_the_row(condition: &str, row: &str) -> bool {
    has_word(&code_only(condition), row) && !condition.contains("current_")
}

/// `not r.rowsecurity`: true for every table that still needs the statement.
fn asks_for_what_is_open(condition: &str, row: &str) -> bool {
    let column = condition
        .strip_prefix("not ")
        .and_then(|rest| rest.strip_prefix(row))
        .and_then(|rest| rest.strip_prefix('.'));
    matches!(column, Some("rowsecurity" | "relrowsecurity"))
}

/// Whether a text that starts with `grant` names somebody after its last `to`.
fn ends_after_a_role(text: &str) -> bool {
    let named = text.rsplit_once(" to ").map(|(_, role)| role.trim());
    named.is_some_and(|role| !role.is_empty() && !role.ends_with(','))
}

/// Whether a loop over `header` may pick something from `schema`: a filter on the schema's name that
/// leaves it out rules that out.
pub(super) fn may_pick_from(header: &str, schema: &str) -> bool {
    let quoted = format!("'{schema}'");
    header.contains(" or ")
        || !["nspname", "schemaname", "table_schema", "routine_schema"]
            .iter()
            .flat_map(|column| header.split(column).skip(1))
            .map(str::trim_start)
            .filter(|rest| rest.starts_with('=') || rest.starts_with("in "))
            .any(|rest| {
                let ends = [" and ", " order by"];
                let end = ends.iter().filter_map(|end| rest.find(end)).min();
                let term = &rest[..end.unwrap_or(rest.len())];
                term.contains('\'') && !term.contains(&quoted)
            })
}

/// The roles that stand for people outside.
const OUTSIDE: &[&str] = &["anon", "authenticated", "public"];

/// A built `GRANT` with its gaps filled: with everything they may stand for.
fn filled(text: &str, block: &DoBlock, over: Option<&str>, schemas: &[String]) -> Vec<String> {
    let (what, to) = match text.split_once(" to ") {
        Some((what, to)) => (what, to.trim()),
        None => (text.trim_end_matches(" to").trim(), ""),
    };
    let to = if to.is_empty() || to.contains('%') || to.ends_with(',') {
        let word = |role: &&&str| quoted_texts(&block.text).iter().any(|l| has_word(l, role));
        // `public` is a schema as well, so it counts only when nothing else does.
        let named: Vec<&str> = OUTSIDE[..2].iter().filter(word).copied().collect();
        if !named.is_empty() {
            named.join(", ")
        } else if block.text.contains("service_role") {
            return Vec::new();
        } else {
            OUTSIDE.join(", ")
        }
    } else {
        to.to_string()
    };
    let Some((rights, object)) = what.split_once(" on ") else {
        // One role made a member of another.
        return vec![format!("{what} to {to}")];
    };
    let object = object.trim();
    if !object.contains('%') && !object.is_empty() {
        return vec![format!("{rights} on {object} to {to}")];
    }
    let kind = object.split_whitespace().next().unwrap_or_default();
    let all = match kind {
        "function" | "routine" | "procedure" => "all functions",
        "schema" | "sequence" | "type" | "database" | "language" | "domain" => return Vec::new(),
        _ => "all tables",
    };
    let name = object.rsplit(' ').next().unwrap_or_default();
    let fixed = name.split_once('.').map(|(schema, _)| schema);
    let fixed = fixed.filter(|schema| !schema.contains('%'));
    let picked = schemas.iter().filter(|schema| match fixed {
        Some(fixed) => fixed.trim_matches('"') == schema.as_str(),
        None => over.is_none_or(|header| may_pick_from(header, schema)),
    });
    picked
        .map(|schema| format!("{rights} on {all} in schema \"{schema}\" to {to}"))
        .collect()
}

// ── What decides whether a statement runs ───────────────────────────────────────────────────

#[derive(Debug, Clone)]
enum Frame {
    Block,
    If(String),
    Loop(String),
    /// An `else` or a `case`.
    Other,
}

/// Goes through a block and remembers what is open.
#[derive(Default)]
struct Walk {
    /// The open parts with a number of their own.
    open: Vec<(usize, Frame)>,
    count: usize,
    /// Parts in which nothing surely stays: a block with a handler, a loop that is left early.
    spoiled: Vec<usize>,
    /// Loops that leave some of their rows out.
    skipping: Vec<usize>,
    /// A `return` or a `rollback` came before.
    ended: bool,
}

impl Walk {
    fn push(&mut self, frame: Frame) {
        self.count += 1;
        self.open.push((self.count, frame));
    }

    fn spoil(&mut self, which: fn(&Frame) -> bool) {
        let found = self.open.iter().filter(|(_, frame)| which(frame));
        self.spoiled.extend(found.map(|(number, _)| *number));
    }

    fn through(mut self, body: &str) -> Vec<DoStatement> {
        let mut found: Vec<(Vec<usize>, DoStatement)> = Vec::new();
        for piece in split_statements(body) {
            let Some(at) = self.enter(&piece.text) else {
                continue;
            };
            let mut statement = DoStatement {
                text: piece.text[at..].to_string(),
                line: piece.line - 1,
                conditions: Vec::new(),
                loops: Vec::new(),
                skips: false,
                doubt: self.ended,
            };
            for (_, frame) in &self.open {
                match frame {
                    Frame::Block => {}
                    Frame::If(condition) => statement.conditions.push(condition.clone()),
                    Frame::Loop(header) => statement.loops.push(header.clone()),
                    Frame::Other => statement.doubt = true,
                }
            }
            found.push((self.open.iter().map(|(n, _)| *n).collect(), statement));
        }
        let (spoiled, skipping) = (&self.spoiled, &self.skipping);
        let settled = found.into_iter().map(|(inside, mut statement)| {
            statement.doubt |= inside.iter().any(|n| spoiled.contains(n));
            statement.skips = inside.iter().any(|n| skipping.contains(n));
            statement
        });
        settled.collect()
    }

    /// `continue [when ...]`.
    fn leave_row_out(&mut self, when: &str) {
        let last = self
            .open
            .iter()
            .rposition(|(_, f)| matches!(f, Frame::Loop(_)));
        let Some(last) = last else {
            return;
        };
        let (number, Frame::Loop(header)) = &self.open[last] else {
            return;
        };
        let row = row_name(header);
        let mut asks = vec![when.strip_prefix("when ").unwrap_or_default()];
        for (_, frame) in &self.open[last..] {
            match frame {
                Frame::If(condition) => asks.push(condition),
                Frame::Other => asks.push(""),
                Frame::Block | Frame::Loop(_) => {}
            }
        }
        if asks.len() > 1 && when.is_empty() {
            asks.remove(0);
        }
        if asks.iter().all(|c| asks_for_the_row(c, row)) {
            self.skipping.push(*number);
        } else {
            self.spoiled.push(*number);
        }
    }

    /// Opens and closes what stands in front of the statement in `piece`, and gives the index at
    /// which that starts. `None` when there is none.
    fn enter(&mut self, piece: &str) -> Option<usize> {
        let code = code_only(piece).to_ascii_lowercase();
        let mut at = 0;
        loop {
            at += code[at..].len() - code[at..].trim_start().len();
            let rest = &code[at..];
            if rest.starts_with("<<") {
                at += rest.find(">>")? + 2;
                continue;
            }
            let length = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(rest.len());
            let after = at + length;
            // The text between here and `word`, and the index behind that.
            let until = |word: &str| {
                let end = after + find_word(&code[after..], word)?;
                Some((one_line(&piece[after..end]), end + word.len()))
            };
            match &rest[..length] {
                "declare" => {
                    let next = code[after..].trim_start();
                    if !next.starts_with("begin") {
                        return Some(after);
                    }
                    at = after;
                }
                "begin" => {
                    self.push(Frame::Block);
                    at = after;
                }
                "if" => {
                    let Some((condition, end)) = until("then") else {
                        self.ended = true;
                        return Some(at);
                    };
                    self.push(Frame::If(condition));
                    at = end;
                }
                word @ ("elsif" | "elseif" | "else") => {
                    self.open.pop();
                    self.push(Frame::Other);
                    at = if word == "else" {
                        after
                    } else {
                        until("then")?.1
                    };
                }
                "case" => {
                    self.push(Frame::Other);
                    at = until("then")?.1;
                }
                "when" => at = until("then")?.1,
                "for" | "foreach" | "while" => {
                    let Some((_, end)) = until("loop") else {
                        self.ended = true;
                        return Some(at);
                    };
                    self.push(Frame::Loop(one_line(&piece[at..end - "loop".len()])));
                    at = end;
                }
                "loop" => {
                    self.push(Frame::Loop(String::new()));
                    at = after;
                }
                "exception" => {
                    let block = self
                        .open
                        .iter()
                        .rposition(|(_, f)| matches!(f, Frame::Block));
                    self.spoiled.extend(block.map(|i| self.open[i].0));
                    at = after;
                }
                "end" => {
                    self.open.pop();
                    return None;
                }
                "exit" => {
                    self.spoil(|frame| matches!(frame, Frame::Loop(_)));
                    return None;
                }
                "continue" => {
                    self.leave_row_out(&one_line(&piece[after..]));
                    return None;
                }
                "return" => {
                    self.spoil(|frame| matches!(frame, Frame::Loop(_)));
                    self.ended = true;
                    return None;
                }
                "rollback" => {
                    self.spoil(|_| true);
                    self.ended = true;
                    return None;
                }
                _ => return (!rest.is_empty()).then_some(at),
            }
        }
    }
}

/// Whether a condition is true in every database on which the migrations ran: it asks for the very
/// table or function that the statement is about, or for a role that is surely there.
fn is_always_true(condition: &str, about: &Subject) -> bool {
    let mut condition = condition.trim();
    while closing_paren(condition.as_bytes(), 0) == Some(condition.len().saturating_sub(1)) {
        condition = condition[1..condition.len() - 1].trim();
    }
    let (schema, own) = about.name.as_ref().map_or(("", ""), |(s, n)| (s, n));
    let is_it = |name: &str| {
        let name = name.replace('"', "");
        !own.is_empty() && (name == own || name == format!("{schema}.{own}"))
    };
    let looked_up = ["to_regclass(", "to_regproc(", "to_regprocedure("];
    if let Some(rest) = looked_up.iter().find_map(|f| condition.strip_prefix(f)) {
        let Some((argument, after)) = rest.split_once(") is not null") else {
            return false;
        };
        let texts = quoted_texts(argument);
        let [only] = texts.as_slice() else {
            return false;
        };
        let plain = argument.starts_with('\'') && argument.ends_with('\'');
        return after.is_empty() && plain && is_it(only.split('(').next().unwrap_or_default());
    }
    let Some(query) = condition.strip_prefix("exists").map(str::trim_start) else {
        return false;
    };
    if closing_paren(query.as_bytes(), 0) != Some(query.len().saturating_sub(1)) {
        return false;
    }
    let query = &query[1..query.len() - 1];
    let Some((from, terms)) = query
        .split_once(" from ")
        .and_then(|(_, rest)| rest.split_once(" where "))
    else {
        return false;
    };
    let mut named = false;
    asks_the_catalog(from)
        && terms.split(" and ").all(|term| {
            let Some((column, value)) = term.split_once('=') else {
                return false;
            };
            let column = column.trim().rsplit('.').next().unwrap_or_default();
            let value = value.trim();
            let value = value.strip_suffix("::regnamespace").unwrap_or(value);
            let Some(value) = value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')) else {
                return false;
            };
            match column {
                "proname" | "routine_name" | "tablename" | "table_name" | "relname" => {
                    named = true;
                    !own.is_empty() && value == own
                }
                "rolname" => {
                    named = true;
                    let platform = ["anon", "authenticated", "service_role"];
                    let only = matches!(about.roles.as_slice(), [role] if role == value);
                    only || (about.in_supabase && platform.contains(&value))
                }
                "nspname" | "schemaname" | "table_schema" | "routine_schema" | "pronamespace"
                | "relnamespace" => value == schema,
                "relkind" => value == "r",
                "table_type" => value == "base table",
                _ => false,
            }
        })
        && named
}

/// Whether `from` names only tables of the catalog, joined without a condition of their own.
pub(super) fn asks_the_catalog(from: &str) -> bool {
    const TABLES: &[&str] = &[
        "pg_proc",
        "pg_tables",
        "pg_class",
        "pg_namespace",
        "pg_roles",
        "information_schema.tables",
        "information_schema.routines",
    ];
    !from.contains(['\'', '('])
        && from
            .split(" join ")
            .flat_map(|part| part.split(','))
            .all(|part| {
                let table = part.split_whitespace().next().unwrap_or_default();
                TABLES.contains(&table.strip_prefix("pg_catalog.").unwrap_or(table))
            })
}

/// The byte index of `word`, standing alone, in `code`.
fn find_word(code: &str, word: &str) -> Option<usize> {
    let in_name = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
    code.match_indices(word).map(|(at, _)| at).find(|&at| {
        !in_name(code[..at].chars().next_back()) && !in_name(code[at + word.len()..].chars().next())
    })
}

/// `text` in lower case, with one space for every run of white space.
pub(super) fn one_line(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

/// `text` with everything quoted blanked, byte for byte.
pub(super) fn code_only(text: &str) -> String {
    let mut out = vec![b' '; text.len()];
    for (i, c) in code_chars(text) {
        if !matches!(c, '\'' | '"' | '$') && c.is_ascii() {
            out[i] = if c.is_whitespace() { b' ' } else { c as u8 };
        }
    }
    String::from_utf8(out).unwrap_or_default()
}

/// Whether `word` stands in `code` as a word of its own.
pub(super) fn has_word(code: &str, word: &str) -> bool {
    code.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .any(|w| w.eq_ignore_ascii_case(word))
}

/// Every quoted text in `text`, `'...'` and `$$...$$`, without its quotes.
pub(super) fn literals(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut found = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let Some(end) = quoted_end(&chars, i) else {
            i += 1;
            continue;
        };
        let inside: String = chars[i..end].iter().collect();
        if chars[i] == '\'' {
            found.extend(quoted_texts(&inside));
        } else if chars[i] == '$' {
            let mark = inside[1..].find('$').map_or(0, |at| at + 2);
            let text = inside.get(mark..inside.len().saturating_sub(mark));
            found.extend(text.map(str::to_string));
        }
        i = end;
    }
    found
}

/// Every `'...'` in `text`, without its quotes.
pub(super) fn quoted_texts(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let quotes = code_chars(text).filter(|&(_, c)| c == '\'');
    quotes
        .filter_map(|(i, _)| {
            let end = quoted_end(bytes, i)?;
            let inside = text.get(i + 1..end.saturating_sub(1).max(i + 1))?;
            Some(inside.replace("''", "'"))
        })
        .collect()
}
