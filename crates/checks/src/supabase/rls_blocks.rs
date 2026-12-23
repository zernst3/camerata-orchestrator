//! What a `DO` block does to Row Level Security, policies and rights.
//!
//! The text of a block is read, never run. It protects a table only in two forms that are read to
//! the last word: a statement that names its table and surely runs ([`super::do_block`]), and a
//! block that is nothing but one plain loop over tables ([`EachTable`]). What any other form may
//! switch on or write counts for nothing. What it may switch off is a question.

use super::do_block::{
    literals, may_pick, may_pick_from, one_line, quoted_texts, DoBlock, DoStatement, TABLE_COLUMNS,
};
use super::sql_parse::{classify_statements, ParsedStmt};

/// One thing a block does, with the line in the block it stands on (0 for the first).
#[derive(Debug, Clone)]
pub(super) enum Step {
    /// A statement that names its table.
    Plain {
        stmt: ParsedStmt,
        sure: bool,
        line: usize,
    },
    /// Row Level Security is switched on for each of these tables.
    EnableEach(EachTable),
    /// A built text may switch it off for some tables.
    MayDisable(DoStatement),
    /// A `GRANT`, whatever decides whether it runs, or a `REVOKE` that surely runs.
    Rights { text: String, line: usize },
}

/// A `DO` block, read once and asked about each table.
#[derive(Debug, Clone)]
pub(super) struct Block {
    pub(super) steps: Vec<Step>,
    /// It may switch Row Level Security on or write a policy in a way that isn't read in full.
    pub(super) not_read: bool,
    text: String,
}

impl Block {
    /// The block in `text`, a statement as the splitter gives it. `None` for any other statement.
    /// `schemas`: those of the tables that are known when it runs.
    pub(super) fn read(text: &str, in_supabase: bool, schemas: &[String]) -> Option<Self> {
        let read = DoBlock::read(text)?;
        let mut steps = Vec::new();
        for statement in &read.statements {
            steps_of(statement, &read, in_supabase, schemas, &mut steps);
        }
        steps.extend(EachTable::read(&read.body).map(Step::EnableEach));
        let counts = |step: &Step| match step {
            Step::Plain { sure, .. } => *sure,
            Step::EnableEach(_) => true,
            _ => false,
        };
        let text = read.text;
        let protects = text.contains("enable row level security") || text.contains("create policy");
        Some(Self {
            not_read: protects && !steps.iter().any(counts),
            steps,
            text,
        })
    }

    /// Whether [`Step::MayDisable`] may be about `table`: nothing in its loop leaves it out.
    pub(super) fn may_reach(&self, statement: &DoStatement, schema: &str, table: &str) -> bool {
        let built = literals(&statement.text).join(" ").to_lowercase();
        let other_schema = schema_before_the_gap(&built).is_some_and(|s| s != schema);
        let header = statement.looped_over().unwrap_or_default();
        let picks = if header.contains("select") {
            may_pick_from(header, schema) && may_pick(header, TABLE_COLUMNS, table)
        } else {
            let named = quoted_texts(&self.text);
            named.iter().any(|text| {
                text == table || *text == format!("{schema}.{table}") || text.starts_with("select ")
            }) || self.text.contains("pg_tables")
        };
        picks && !other_schema
    }
}

fn steps_of(
    statement: &DoStatement,
    block: &DoBlock,
    in_supabase: bool,
    schemas: &[String],
    steps: &mut Vec<Step>,
) {
    const STARTS: &[&[&str]] = &[
        &["ALTER", "TABLE"],
        &["CREATE", "POLICY"],
        &["DROP", "POLICY"],
    ];
    let line = statement.line;
    for text in statement.grants(block, schemas) {
        steps.push(Step::Rights { text, line });
    }
    for text in statement.runs(&[&["REVOKE"]]) {
        if statement.surely_runs(&text, in_supabase) {
            steps.push(Step::Rights { text, line });
        }
    }
    let plain = statement.runs(STARTS);
    for text in &plain {
        let sure = statement.surely_runs(text, in_supabase);
        for stmt in classify_statements(text) {
            steps.push(Step::Plain { stmt, sure, line });
        }
    }
    let built = literals(&statement.text).join(" ").to_lowercase();
    let is_run = one_line(&statement.text).starts_with("execute ") || statement.text.contains(":=");
    if plain.is_empty() && is_run && built.contains("disable row level security") {
        steps.push(Step::MayDisable(statement.clone()));
    }
}

/// The schema in `alter table public.%i ...`, when it is written there.
fn schema_before_the_gap(built: &str) -> Option<&str> {
    let name = built.split_once("alter table ")?.1.split_once(".%i")?.0;
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '_';
    (!name.is_empty() && name.chars().all(plain)).then_some(name)
}

/// A block that holds one loop and nothing else:
///
/// ```sql
/// declare r record;
/// begin
///   for r in select tablename from pg_tables where schemaname = 'public' [and tablename in ('a')]
///   loop execute format('alter table public.%I enable row level security', r.tablename);
///   end loop;
/// end
/// ```
///
/// or the same with `foreach t in array array['a', 'b']`. Another word anywhere, and it is not
/// read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct EachTable {
    schema: String,
    /// `None`: every table that the schema has by then.
    names: Option<Vec<String>>,
}

impl EachTable {
    fn read(body: &str) -> Option<Self> {
        let words = words(body)?;
        let mut rest = Reader(&words);
        if rest.eat("declare") {
            while !rest.eat("begin") {
                rest.next()?;
                (rest.eat("record ;") || rest.eat("text ;")).then_some(())?;
            }
        } else {
            rest.need("begin")?;
        }
        let (mut filter, mut names) = (None, None);
        let value = if rest.eat("for") {
            let row = rest.next()?;
            rest.need("in select tablename from pg_tables where schemaname =")?;
            filter = Some(rest.text()?);
            if rest.eat("and tablename in (") {
                names = Some(rest.list(")")?);
            }
            format!("{row} . tablename")
        } else {
            rest.need("foreach")?;
            let name = rest.next()?;
            rest.need("in array array [")?;
            names = Some(rest.list("]")?);
            name.to_string()
        };
        rest.need("loop execute format (")?;
        let built = one_line(&rest.text()?);
        rest.need(",")?;
        rest.need(&value)?;
        rest.need(") ; end loop ; end")?;
        rest.eat(";");
        let schema = schema_before_the_gap(&built)?.to_string();
        let whole = format!("alter table {schema}.%i enable row level security");
        let is_whole = built.trim_end_matches(';').trim_end() == whole;
        let same = filter.is_none_or(|filter| filter == schema);
        (is_whole && same && rest.0.is_empty()).then_some(Self { schema, names })
    }

    pub(super) fn holds(&self, schema: &str, table: &str) -> bool {
        let named = |names: &Vec<String>| names.iter().any(|name| name == table);
        self.schema == schema && self.names.as_ref().is_none_or(named)
    }
}

/// `body` as words in lower case, single signs and quoted texts with their quotes, as they stand.
/// `None` when it holds another kind of quotes.
fn words(body: &str) -> Option<Vec<String>> {
    let mut found: Vec<String> = Vec::new();
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        let mut word = c.to_string();
        if c == '\'' {
            loop {
                let next = chars.next()?;
                word.push(next);
                if next == '\'' {
                    break;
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

    /// A quoted text, without its quotes.
    fn text(&mut self) -> Option<String> {
        let inside = self.next()?.strip_prefix('\'')?.strip_suffix('\'')?;
        Some(inside.to_string())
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
