//! The text of a `DO` block: its code, its quoted texts and the statements in it. A block is read,
//! never run.

use super::splitter::{split_statements, SqlStatement};
use super::sql_parse::match_kw_seq;
use super::sql_quotes::{code_chars, quoted_end, strip_sql_comments};

#[derive(Debug, Clone)]
pub(super) struct DoBlock {
    /// The code in lower case on one line, with every quoted text blanked.
    pub(super) code: String,
    /// The same with its quoted texts.
    pub(super) text: String,
    /// The block split at its semicolons, with the line in the block each piece starts on.
    pub(super) pieces: Vec<SqlStatement>,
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
        let text = one_line(&body);
        Some(Self {
            code: code_only(&text),
            text,
            pieces: split_statements(&body),
        })
    }

    /// Whether a loop in the block may pick something from `schema`: a filter on the schema's name
    /// that leaves it out rules that out.
    pub(super) fn may_pick_from(&self, schema: &str) -> bool {
        let quoted = format!("'{schema}'");
        !["nspname", "schemaname", "table_schema", "routine_schema"]
            .iter()
            .flat_map(|column| self.text.split(column).skip(1))
            .map(str::trim_start)
            .filter(|rest| rest.starts_with('=') || rest.starts_with("in "))
            .any(|rest| {
                let ends = [" and ", " or ", " loop", " order by", ";"];
                let end = ends.iter().filter_map(|end| rest.find(end)).min();
                let term = &rest[..end.unwrap_or(rest.len())];
                term.contains('\'') && !term.contains(&quoted)
            })
    }

    /// The statements of a piece that starts with one of `starts`: written plainly, or as the one
    /// fixed text of an `EXECUTE`. `None` when the piece holds none of them.
    pub(super) fn statement_in(piece: &str, starts: &[&[&str]]) -> Option<String> {
        let chars: Vec<char> = piece.chars().collect();
        let upper: Vec<char> = code_only(piece).to_uppercase().chars().collect();
        let begins = |text: &[char], i: usize| {
            starts
                .iter()
                .any(|words| match_kw_seq(text, i, words).is_some())
        };
        // Blanking keeps the length in bytes, not in letters outside ASCII.
        if upper.len() == chars.len() {
            if let Some(at) = (0..upper.len()).find(|&i| begins(&upper, i)) {
                return Some(chars[at..].iter().collect());
            }
        }
        if !runs_text(piece) || piece.contains("||") {
            return None;
        }
        let literals = quoted_texts(piece);
        let [only] = literals.as_slice() else {
            return None;
        };
        let only = only.trim().trim_end_matches(';');
        let upper: Vec<char> = only.to_ascii_uppercase().chars().collect();
        (!only.contains('%') && begins(&upper, 0)).then(|| only.to_string())
    }
}

/// Whether a piece of a block runs a text it holds. A message does not.
pub(super) fn runs_text(piece: &str) -> bool {
    let code = code_only(piece);
    has_word(&code, "execute") && !has_word(&code, "raise")
}

/// Whether some `if` in the block asks for something that none of the words in `asks` stand for.
pub(super) fn is_conditional(code: &str, text: &str, asks: &[&str]) -> bool {
    let mut from = 0;
    while let Some(at) = code[from..].find("if ").map(|i| i + from) {
        from = at + 3;
        let inside_word = at > 0
            && code[..at]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || c == '_');
        // `alter table if exists` and `end if` are no conditions.
        let Some(then) = code[from..].find(" then") else {
            continue;
        };
        let condition = &code[from..from + then];
        if (inside_word && !code[..at].ends_with("els"))
            || condition.contains(';')
            || code[..at].trim_end().ends_with("end")
        {
            continue;
        }
        let whole = text.get(from..from + then).unwrap_or(condition);
        if !asks.iter().any(|w| whole.contains(w)) {
            return true;
        }
    }
    has_word(code, "case")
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
