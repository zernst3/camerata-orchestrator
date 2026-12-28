//! The one loop over tables that counts as switching Row Level Security on: a `DO` block that holds
//! it and nothing else.
//!
//! ```sql
//! declare r record;
//! begin
//!   for r in select tablename from pg_tables where schemaname = 'public' [and tablename in ('a')]
//!   loop execute format('alter table public.%I enable row level security', r.tablename);
//!   end loop;
//! end
//! ```
//!
//! It may be written in these other ways, and in no more:
//!
//! - `foreach t in array array['a', 'b']`, with `t` as the value,
//! - brackets around the whole `select`,
//! - `for t in select ...` with `t` as the value, when `t` is declared as `text` or `name`,
//! - more statements in the loop, when each is an `execute format(...)` of one `drop policy if
//!   exists` or one `create policy`. When one of them fails, the whole migration does, so the
//!   switch ran as well or nothing did.
//!
//! Another word anywhere (a condition, a `continue`, a handler for errors, a second loop, another
//! filter), and the loop is not read. Then it protects no table.

use super::do_block::{one_line, DoBlock};
use super::rls_blocks::schema_before_the_gap;
use super::splitter::split_statements_strict;

/// The tables for which such a loop switches Row Level Security on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct EachTable {
    schema: String,
    /// `None`: every table that the schema has by then.
    names: Option<Vec<String>>,
}

/// How the variable of the loop is declared.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Record,
    /// `text` or `name`.
    Text,
}

impl EachTable {
    pub(super) fn read(block: &DoBlock) -> Option<Self> {
        if block.comments_mislead {
            return None;
        }
        let words = words(&block.body)?;
        let mut rest = Reader(&words);
        let declared = rest.declared()?;
        let kind = |name: &str| declared.iter().find(|(n, _)| *n == name).map(|(_, k)| *k);
        let (mut filter, mut names) = (None, None);
        let value = if rest.eat("for") {
            let row = rest.next()?;
            rest.need("in")?;
            let in_brackets = rest.eat("(");
            rest.need("select tablename from pg_tables where schemaname =")?;
            filter = Some(rest.text()?);
            if rest.eat("and tablename in (") {
                names = Some(rest.list(")")?);
            }
            if in_brackets {
                rest.need(")")?;
            }
            match kind(row)? {
                Kind::Record => format!("{row} . tablename"),
                Kind::Text => row.to_string(),
            }
        } else {
            rest.need("foreach")?;
            let name = rest.next()?;
            rest.need("in array array [")?;
            names = Some(rest.list("]")?);
            (kind(name)? == Kind::Text).then(|| name.to_string())?
        };
        rest.need("loop")?;
        let mut schema = None;
        while !rest.eat("end loop ;") {
            let built = rest.built(&value)?;
            if writes_a_policy(&built) {
                continue;
            }
            // One statement switches it on, and its only gap is the table.
            let switched = switches_on(&built.text)?;
            let once = schema.replace(switched).is_none();
            (once && built.values == [value.clone()]).then_some(())?;
        }
        rest.need("end")?;
        rest.eat(";");
        let schema = schema?;
        let same = filter.is_none_or(|filter| filter == schema);
        (same && rest.0.is_empty()).then_some(Self { schema, names })
    }

    pub(super) fn holds(&self, schema: &str, table: &str) -> bool {
        let named = |names: &Vec<String>| names.iter().any(|name| name == table);
        self.schema == schema && self.names.as_ref().is_none_or(named)
    }
}

/// The schema in `alter table <schema>.%I enable row level security`, when `text` is exactly that.
fn switches_on(text: &str) -> Option<String> {
    let built = one_line(text);
    let schema = schema_before_the_gap(&built)?.to_string();
    let whole = format!("alter table {schema}.%i enable row level security");
    (built.trim_end_matches(';').trim_end() == whole).then_some(schema)
}

/// Whether `built` is one `drop policy if exists` or one `create policy`. Each gap puts its value in
/// quotes and [`Reader::built`] takes only plain values, so none of them can add a statement.
fn writes_a_policy(built: &Built) -> bool {
    let Ok(statements) = split_statements_strict(&built.text) else {
        return false;
    };
    let [only] = statements.as_slice() else {
        return false;
    };
    let text = one_line(&only.text);
    let starts = ["drop policy if exists ", "create policy "];
    starts.iter().any(|start| text.starts_with(start)) && gaps_are_quoted(&built.text)
}

/// Whether every gap of a text for `format` is `%I` or `%L`, with or without a number (`%1$I`).
fn gaps_are_quoted(text: &str) -> bool {
    let mut rest = text;
    while let Some((_, after)) = rest.split_once('%') {
        let numbered = after
            .split_once('$')
            .filter(|(number, _)| !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()));
        let gap = numbered.map_or(after, |(_, gap)| gap);
        let mut chars = gap.chars();
        match chars.next() {
            Some('I' | 'L') => {}
            Some('%') if numbered.is_none() => {}
            _ => return false,
        }
        rest = chars.as_str();
    }
    true
}

/// The text and the values of one `execute format(...)`.
struct Built {
    text: String,
    values: Vec<String>,
}

/// `body` as words in lower case, single signs and quoted texts with their quotes, as they stand.
/// `None` when it holds another kind of quotes or a backslash.
fn words(body: &str) -> Option<Vec<String>> {
    let mut found: Vec<String> = Vec::new();
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        let mut word = c.to_string();
        if c == '\'' {
            loop {
                let next = chars.next()?;
                word.push(next);
                if next == '\\' {
                    return None;
                }
                // `''` is a quote inside the text.
                if next == '\'' {
                    match chars.next_if_eq(&'\'') {
                        Some(second) => word.push(second),
                        None => break,
                    }
                }
            }
        } else if c.is_alphanumeric() || c == '_' {
            while let Some(next) = chars.next_if(|c| c.is_alphanumeric() || *c == '_') {
                word.push(next);
            }
            word.make_ascii_lowercase();
        } else if matches!(c, '"' | '$' | '\\') {
            return None;
        }
        if !c.is_whitespace() {
            found.push(word);
        }
    }
    Some(found)
}

/// The words of a block that are not read yet.
struct Reader<'a>(&'a [String]);

impl<'a> Reader<'a> {
    /// Goes on behind `words`, when they come next.
    fn eat(&mut self, words: &str) -> bool {
        let count = words.split(' ').count();
        let comes = self.0.len() >= count && words.split(' ').zip(self.0).all(|(a, b)| a == b);
        if comes {
            self.0 = &self.0[count..];
        }
        comes
    }

    fn need(&mut self, words: &str) -> Option<()> {
        self.eat(words).then_some(())
    }

    fn next(&mut self) -> Option<&'a str> {
        let (first, rest) = self.0.split_first()?;
        self.0 = rest;
        Some(first)
    }

    /// The variables of the block, up to its `begin`. `None` when one of them would stand for a
    /// column of the query, or when a name comes twice.
    fn declared(&mut self) -> Option<Vec<(&'a str, Kind)>> {
        let mut found: Vec<(&str, Kind)> = Vec::new();
        if self.eat("declare") {
            while !self.eat("begin") {
                let name = self.next()?;
                let kind = if self.eat("record ;") {
                    Kind::Record
                } else {
                    (self.eat("text ;") || self.eat("name ;")).then_some(Kind::Text)?
                };
                let hides = matches!(name, "tablename" | "schemaname");
                let twice = found.iter().any(|(known, _)| *known == name);
                (!hides && !twice).then_some(())?;
                found.push((name, kind));
            }
        } else {
            self.need("begin")?;
        }
        Some(found)
    }

    /// `execute format('text', value, ...);`, where each value is made of `value` and quoted texts,
    /// joined with `||`. A quoted text among them holds only letters, digits, `_` and spaces.
    fn built(&mut self, value: &str) -> Option<Built> {
        self.need("execute format (")?;
        let text = self.text()?;
        let mut values = Vec::new();
        while self.eat(",") {
            let mut parts = Vec::new();
            loop {
                if self.eat(value) {
                    parts.push(value.to_string());
                } else {
                    // In `"old %I"` or `'%L'` the gap stands in quotes already, so a quote in the
                    // value would end them.
                    let fixed = self.text()?;
                    let plain = |c: char| c.is_alphanumeric() || matches!(c, '_' | ' ');
                    fixed.chars().all(plain).then_some(())?;
                    parts.push("a text".to_string());
                }
                if !self.eat("| |") {
                    break;
                }
            }
            values.push(parts.join(" || "));
        }
        self.need(") ;")?;
        Some(Built { text, values })
    }

    /// A quoted text, without its quotes.
    fn text(&mut self) -> Option<String> {
        let inside = self.next()?.strip_prefix('\'')?.strip_suffix('\'')?;
        Some(inside.replace("''", "'"))
    }

    /// `'a', 'b'` and the sign that ends the list.
    fn list(&mut self, end: &str) -> Option<Vec<String>> {
        let mut found = vec![self.text()?];
        while !self.eat(end) {
            self.need(",")?;
            found.push(self.text()?);
        }
        Some(found)
    }
}
