//! The text of a `DO` block: its code, its quoted texts and the statements in it, each with what
//! decides whether it runs. A block is read, never run.

use super::splitter::split_statements;
use super::sql_parse::match_kw_seq;
use super::sql_quotes::{code_chars, quoted_end, strip_sql_comments};

#[derive(Debug, Clone)]
pub(crate) struct DoBlock {
    /// The code as written, without its comments.
    pub(crate) body: String,
    /// The same in lower case on one line, with every quoted text.
    pub(super) text: String,
    pub(crate) statements: Vec<DoStatement>,
    /// `body` may not be what PostgreSQL reads, because of its comments. See [`comments_mislead`].
    pub(super) comments_mislead: bool,
}

/// One statement of a block.
#[derive(Debug, Clone)]
pub(crate) struct DoStatement {
    /// As written, without the `begin`, `if ... then` or `loop` in front of it.
    pub(crate) text: String,
    /// The line in the block it starts on, from 0.
    pub(super) line: usize,
    /// It stands in an `if`. What that asks is not read.
    conditional: bool,
    /// `for r in select ...` of every loop around it, in lower case.
    loops: Vec<String>,
    /// Something else decides whether it runs, or undoes it: an `else`, a `case`, a handler for
    /// errors, an `exit` or a `return` before it, or another path for a name without a schema.
    doubt: bool,
}

impl DoBlock {
    /// `None` for a statement that is no `DO` block.
    pub(crate) fn read(statement: &str) -> Option<Self> {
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
        let comments_mislead = comments_mislead(&body);
        let body = strip_sql_comments(&body);
        Some(Self {
            comments_mislead,
            text: one_line(&body),
            statements: Walk::default().through(&body),
            body,
        })
    }
}

/// Whether a text without its comments may differ from what PostgreSQL reads. A comment that opens
/// inside another one ends later there, so what follows may be no code at all. And a comment
/// between two halves of a word parts them, where [`strip_sql_comments`] joins them. A quoted text
/// that looks like either counts too.
fn comments_mislead(text: &str) -> bool {
    let in_word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let mut parts = text.split("/*").peekable();
    let mut before = parts.next().and_then(|code| code.chars().next_back());
    while let Some(part) = parts.next() {
        let Some((_, code)) = part.split_once("*/") else {
            // Nothing closes this comment before the next one opens.
            return parts.peek().is_some();
        };
        if in_word(before) && in_word(code.chars().next()) {
            return true;
        }
        before = code.chars().next_back().or(before);
    }
    false
}

impl DoStatement {
    /// The statements this one runs that start with one of `starts`: itself, or those in the one
    /// fixed text of an `EXECUTE`.
    pub(crate) fn runs(&self, starts: &[&[&str]]) -> Vec<String> {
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
    pub(super) fn surely_runs(&self, text: &str) -> bool {
        // `execute case when ... then '...' end` may run something else.
        let is_whole = self.text == text || one_line(&code_only(&self.text)) == "execute";
        is_whole && !self.doubt && self.loops.is_empty() && !self.conditional
    }

    pub(super) fn is_conditional(&self) -> bool {
        self.conditional
    }

    /// The query or list of the loop the statement stands in.
    pub(super) fn looped_over(&self) -> Option<&str> {
        self.loops.last().map(String::as_str)
    }
}

/// Whether a text that starts with `grant` names somebody after its last `to`.
fn ends_after_a_role(text: &str) -> bool {
    let named = text.rsplit_once(" to ").map(|(_, role)| role.trim());
    named.is_some_and(|role| !role.is_empty() && !role.ends_with(','))
}

/// The columns of the catalog that hold a schema, and those that hold the name of a table.
const SCHEMA_COLUMNS: &[&str] = &["nspname", "schemaname", "table_schema", "routine_schema"];
pub(super) const TABLE_COLUMNS: &[&str] = &["tablename", "table_name", "relname"];

/// Whether a loop over `header` may pick something from `schema`.
pub(super) fn may_pick_from(header: &str, schema: &str) -> bool {
    may_pick(header, SCHEMA_COLUMNS, schema)
}

/// Whether a loop over `header` may pick a row with `value` in one of `columns`: only `=` or `in`
/// with other texts rules that out.
pub(super) fn may_pick(header: &str, columns: &[&str], value: &str) -> bool {
    let quoted = format!("'{value}'");
    let mut filters = columns
        .iter()
        .flat_map(|column| header.split(column).skip(1))
        .map(str::trim_start)
        .filter(|rest| rest.starts_with('=') || rest.starts_with("in "));
    header.contains(" or ")
        || !filters.any(|rest| {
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
        "schema" => "schema",
        "sequence" | "type" | "database" | "language" | "domain" => return Vec::new(),
        _ => "all tables",
    };
    let name = object.rsplit(' ').next().unwrap_or_default();
    let fixed = name.split_once('.').map(|(schema, _)| schema);
    let fixed = fixed.filter(|schema| !schema.contains('%'));
    let picked = schemas.iter().filter(|schema| match fixed {
        Some(fixed) => fixed.trim_matches('"') == schema.as_str(),
        None => over.is_none_or(|header| may_pick_from(header, schema)),
    });
    let given = |schema: &String| match all {
        "schema" => format!("{rights} on schema \"{schema}\" to {to}"),
        _ => format!("{rights} on {all} in schema \"{schema}\" to {to}"),
    };
    picked.map(given).collect()
}

// ── What decides whether a statement runs ───────────────────────────────────────────────────

#[derive(Debug, Clone)]
enum Frame {
    Block,
    If,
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
    /// Blocks in which nothing surely stays: those with a handler.
    spoiled: Vec<usize>,
    /// An `exit`, a `return` or a `rollback` came before.
    ended: bool,
}

impl Walk {
    fn push(&mut self, frame: Frame) {
        self.count += 1;
        self.open.push((self.count, frame));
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
                conditional: false,
                loops: Vec::new(),
                doubt: self.ended,
            };
            for (_, frame) in &self.open {
                match frame {
                    Frame::Block => {}
                    Frame::If => statement.conditional = true,
                    Frame::Loop(header) => statement.loops.push(header.clone()),
                    Frame::Other => statement.doubt = true,
                }
            }
            found.push((self.open.iter().map(|(n, _)| *n).collect(), statement));
        }
        let other_path = found.iter().any(|(_, s)| {
            let text = s.text.to_ascii_lowercase();
            text.contains("search_path") && !text.starts_with("alter ")
        });
        let settled = found.into_iter().map(|(inside, mut statement)| {
            statement.doubt |= inside.iter().any(|n| self.spoiled.contains(n));
            statement.doubt |= other_path && !statement.text.contains('.');
            statement
        });
        settled.collect()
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
                    let Some((_, end)) = until("then") else {
                        self.ended = true;
                        return Some(at);
                    };
                    self.push(Frame::If);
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
                "exit" | "return" | "rollback" => {
                    // A `rollback` undoes what came before it, too.
                    if &rest[..length] == "rollback" {
                        self.spoiled
                            .extend(self.open.iter().map(|(number, _)| *number));
                    }
                    self.ended = true;
                    return None;
                }
                "continue" => return None,
                _ => return (!rest.is_empty()).then_some(at),
            }
        }
    }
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
