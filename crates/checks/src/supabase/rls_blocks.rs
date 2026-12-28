//! What a `DO` block does to Row Level Security, policies and rights.
//!
//! The text of a block is read, never run. It protects a table only in two forms that are read to
//! the last word: a statement that names its table and surely runs ([`super::do_block`]), and a
//! block that is nothing but one plain loop over tables ([`super::rls_loops`]). What any other form
//! may switch on or write counts for nothing. What it may switch off is a question.

use super::do_block::{
    literals, may_pick, may_pick_from, one_line, quoted_texts, DoBlock, DoStatement, TABLE_COLUMNS,
};
use super::rls_loops::EachTable;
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
    /// It may switch Row Level Security on in a way that isn't read in full.
    pub(super) switch_not_read: bool,
    /// It may write a policy in a way that isn't read in full.
    pub(super) policy_not_read: bool,
    text: String,
}

impl Block {
    /// The block in `text`, a statement as the splitter gives it. `None` for any other statement.
    /// `schemas`: those of the tables that are known when it runs.
    pub(super) fn read(text: &str, schemas: &[String]) -> Option<Self> {
        let read = DoBlock::read(text)?;
        let mut steps = Vec::new();
        for statement in &read.statements {
            steps_of(statement, &read, schemas, &mut steps);
        }
        steps.extend(EachTable::read(&read).map(Step::EnableEach));
        let counts = |step: &Step| match step {
            Step::Plain { sure, .. } => *sure,
            Step::EnableEach(_) => true,
            _ => false,
        };
        let text = read.text;
        let not_read = !steps.iter().any(counts);
        // A loop that counts does so for the switch alone: which policies it writes isn't kept.
        let in_a_loop = steps.iter().any(|s| matches!(s, Step::EnableEach(_)));
        Some(Self {
            switch_not_read: not_read && text.contains("enable row level security"),
            policy_not_read: (not_read || in_a_loop) && text.contains("create policy"),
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

fn steps_of(statement: &DoStatement, block: &DoBlock, schemas: &[String], steps: &mut Vec<Step>) {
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
        if statement.surely_runs(&text) {
            steps.push(Step::Rights { text, line });
        }
    }
    let plain = statement.runs(STARTS);
    for text in &plain {
        let sure = statement.surely_runs(text);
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
pub(super) fn schema_before_the_gap(built: &str) -> Option<&str> {
    let name = built.split_once("alter table ")?.1.split_once(".%i")?.0;
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '_';
    (!name.is_empty() && name.chars().all(plain)).then_some(name)
}
