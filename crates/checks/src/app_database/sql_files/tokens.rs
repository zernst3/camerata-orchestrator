//! One SQL statement as tokens, and a cursor over them.

use std::ops::Range;

use camerata_api_types::app_database::Name;

use crate::supabase::sql_quotes::quoted_end;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::app_database) enum Token {
    /// A name or a word of the language without quotes, in lower case as PostgreSQL reads it. A
    /// number too.
    Word(String),
    /// A name in double quotes, or in the backticks of MySQL and SQLite, which keeps its case.
    Quoted(String),
    /// A text, with its quotes.
    Text,
    Sign(char),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::app_database) struct Spanned {
    pub(in crate::app_database) token: Token,
    /// Where it stands in the statement.
    pub(in crate::app_database) span: Range<usize>,
}

/// The tokens of a statement without comments, as [`crate::supabase::splitter`] gives it.
pub(in crate::app_database) fn tokens(text: &str) -> Vec<Spanned> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        let start = at;
        let token = if let Some(end) = quoted_end(bytes, at) {
            at = end;
            if c == '"' {
                let inside = text[start + 1..end].strip_suffix('"');
                let inside = inside.unwrap_or(&text[start + 1..end]);
                Token::Quoted(inside.replace("\"\"", "\""))
            } else {
                Token::Text
            }
        } else if let Some(inside) = in_backticks(&text[at..]) {
            at += inside.len() + 2;
            Token::Quoted(inside.to_string())
        } else if c.is_alphanumeric() || c == '_' {
            let is_part = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
            let rest = &text[at..];
            at += rest.find(|c| !is_part(c)).unwrap_or(rest.len());
            let word = &text[start..at];
            // The letter before a text belongs to the text: `E'\n'`.
            if matches!(word, "e" | "E" | "b" | "B" | "x" | "X" | "n" | "N")
                && bytes.get(at) == Some(&b'\'')
            {
                continue;
            }
            Token::Word(word.to_lowercase())
        } else {
            at += c.len_utf8();
            if c.is_whitespace() {
                continue;
            }
            Token::Sign(c)
        };
        out.push(Spanned {
            token,
            span: start..at,
        });
    }
    out
}

fn in_backticks(text: &str) -> Option<&str> {
    let (inside, _) = text.strip_prefix('`')?.split_once('`')?;
    Some(inside)
}

/// A place in a list of tokens.
#[derive(Debug, Clone, Copy)]
pub(in crate::app_database) struct Cursor<'t> {
    all: &'t [Spanned],
    at: usize,
}

impl<'t> Cursor<'t> {
    pub(in crate::app_database) fn new(all: &'t [Spanned]) -> Self {
        Cursor { all, at: 0 }
    }

    pub(in crate::app_database) fn rest(&self) -> &'t [Spanned] {
        &self.all[self.at.min(self.all.len())..]
    }

    pub(in crate::app_database) fn is_done(&self) -> bool {
        self.rest().is_empty()
    }

    fn peek(&self) -> Option<&'t Token> {
        self.rest().first().map(|s| &s.token)
    }

    /// Step over the words when they stand here, one after the other.
    pub(in crate::app_database) fn take(&mut self, words: &[&str]) -> bool {
        let rest = self.rest();
        let here = rest.len() >= words.len()
            && words
                .iter()
                .zip(rest)
                .all(|(word, s)| matches!(&s.token, Token::Word(w) if w == word));
        if here {
            self.at += words.len();
        }
        here
    }

    pub(in crate::app_database) fn take_one_of(&mut self, words: &[&str]) -> bool {
        words.iter().any(|word| self.take(&[word]))
    }

    pub(in crate::app_database) fn take_sign(&mut self, sign: char) -> bool {
        let here = self.peek() == Some(&Token::Sign(sign));
        if here {
            self.at += 1;
        }
        here
    }

    pub(in crate::app_database) fn name(&mut self) -> Option<String> {
        let name = match self.peek()? {
            Token::Word(name) | Token::Quoted(name) => name.clone(),
            Token::Text | Token::Sign(_) => return None,
        };
        self.at += 1;
        Some(name)
    }

    /// A name with or without its schema.
    pub(in crate::app_database) fn qualified(&mut self, schema: &str) -> Option<Name> {
        let first = self.name()?;
        if self.take_sign('.') {
            return Some(Name::new(first, self.name()?));
        }
        Some(Name::new(schema, first))
    }

    /// What stands in the brackets that open here.
    pub(in crate::app_database) fn group(&mut self) -> Option<&'t [Spanned]> {
        if self.peek() != Some(&Token::Sign('(')) {
            return None;
        }
        let rest = self.rest();
        let mut depth = 0usize;
        for (i, spanned) in rest.iter().enumerate() {
            match spanned.token {
                Token::Sign('(') => depth += 1,
                Token::Sign(')') => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                self.at += i + 1;
                return Some(&rest[1..i]);
            }
        }
        None
    }
}

/// The parts between the commas that stand in no bracket.
pub(in crate::app_database) fn listed(tokens: &[Spanned]) -> Vec<&[Spanned]> {
    let mut depth = 0i32;
    let parts = tokens.split(|s| {
        match s.token {
            Token::Sign('(' | '[') => depth += 1,
            Token::Sign(')' | ']') => depth -= 1,
            _ => {}
        }
        depth == 0 && s.token == Token::Sign(',')
    });
    parts.filter(|p| !p.is_empty()).collect()
}
