//! Row Level Security and policies that no plain statement shows: `DO` blocks, loops over many
//! tables and event triggers for new tables.
//!
//! The text of a block is read, never run. What it does to one table is [`Reach::Sure`],
//! [`Reach::Unsure`] when a condition or a filter decides it, or [`Reach::No`]. A name in a comment
//! or in a message counts for nothing.

use super::do_block::{
    asks_the_catalog, code_only, has_word, literals, one_line, quoted_texts, DoBlock, DoStatement,
    Rows,
};
use super::sql_parse::{classify_statements, first_dollar_quote_start, ParsedStmt};
use super::sql_quotes::strip_sql_comments;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reach {
    No,
    Unsure,
    Sure,
}

/// One thing a block does, with the line in the block it stands on (0 for the first).
#[derive(Debug, Clone)]
pub(super) enum Step {
    /// A statement that names its table.
    Plain {
        stmt: ParsedStmt,
        sure: bool,
        line: usize,
    },
    /// A statement built for a list of tables.
    Built {
        does: Does,
        schema: Option<String>,
        /// The query or list of its loop, in lower case.
        header: String,
        rows: Rows,
        line: usize,
    },
    /// A `GRANT`, whatever decides whether it runs, or a `REVOKE` that surely runs.
    Rights { text: String, line: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Does {
    Enable,
    Disable,
    AddPolicy,
}

/// A `DO` block, read once and asked about each table.
#[derive(Debug, Clone)]
pub(super) struct Block {
    pub(super) steps: Vec<Step>,
    read: DoBlock,
}

/// Words that leave tables out.
const LEAVES_OUT: &[&str] = &[
    " not in",
    "<>",
    "!=",
    " not like",
    "!~",
    " except ",
    "<> all",
];

impl Block {
    /// The block in `text`, a statement as the splitter gives it. `None` for any other statement.
    /// `schemas`: those of the tables that are known when it runs.
    pub(super) fn read(text: &str, in_supabase: bool, schemas: &[String]) -> Option<Self> {
        let mut block = Self {
            steps: Vec::new(),
            read: DoBlock::read(text)?,
        };
        for statement in block.read.statements.clone() {
            block.read_statement(&statement, in_supabase, schemas);
        }
        Some(block)
    }

    fn read_statement(&mut self, statement: &DoStatement, in_supabase: bool, schemas: &[String]) {
        // `execute 'alter table public.notes enable row level security'` names its table itself.
        const STARTS: &[&[&str]] = &[
            &["ALTER", "TABLE"],
            &["CREATE", "POLICY"],
            &["DROP", "POLICY"],
        ];
        let line = statement.line;
        for text in statement.grants(&self.read, schemas) {
            self.steps.push(Step::Rights { text, line });
        }
        for text in statement.runs(&[&["REVOKE"]]) {
            if statement.surely_runs(&text, in_supabase) {
                self.steps.push(Step::Rights { text, line });
            }
        }
        let plain = statement.runs(STARTS);
        for text in &plain {
            let sure = statement.surely_runs(text, in_supabase);
            for stmt in classify_statements(text) {
                self.steps.push(Step::Plain { stmt, sure, line });
            }
        }
        if plain.is_empty() {
            self.read_built(statement, in_supabase);
        }
    }

    fn read_built(&mut self, statement: &DoStatement, in_supabase: bool) {
        let code = one_line(&code_only(&statement.text));
        // `sql := format(...)` counts when the block runs `sql`.
        let runs_later = code.split_once(":=").is_some_and(|(name, _)| {
            let run = format!("execute {}", name.trim());
            let mut all = self.read.statements.iter();
            all.any(|s| one_line(&s.text) == run)
        });
        if !code.starts_with("execute") && !runs_later {
            return;
        }
        let whole = literals(&statement.text).join(" ").to_lowercase();
        let (does, before_name) = if whole.contains("enable row level security") {
            (Does::Enable, "alter table")
        } else if whole.contains("disable row level security") {
            (Does::Disable, "alter table")
        } else if whole.contains("create policy") {
            (Does::AddPolicy, " on")
        } else {
            return;
        };
        self.steps.push(Step::Built {
            does,
            schema: schema_before_a_gap(&whole, before_name),
            header: statement.looped_over().unwrap_or_default().to_string(),
            rows: statement.rows(in_supabase),
            line: statement.line,
        });
    }

    /// Whether a statement built for the rows of `header` reaches `table`, which exists when the
    /// block runs.
    pub(super) fn reaches(
        &self,
        header: &str,
        built_for: Option<&str>,
        schema: &str,
        table: &str,
    ) -> Reach {
        if built_for.is_some_and(|s| s != schema) {
            return Reach::No;
        }
        let code = code_only(header);
        let sure = if LEAVES_OUT.iter().any(|w| code.contains(w)) {
            Reach::Unsure
        } else {
            Reach::Sure
        };
        let query = code.contains("select") || code.contains(" from ");
        if query && code.contains(" from ") {
            return catalog_reaches(header, &code, schema, table, sure);
        }
        // A list in the loop itself, or in the variable that it goes through.
        let list = if header.contains('\'') {
            header.to_string()
        } else {
            let name = header.rsplit(' ').next().unwrap_or_default();
            let mut set = self.read.statements.iter().map(|s| one_line(&s.text));
            let set = set.by_ref().filter(|text| {
                let code = code_only(text);
                text.split(' ').next() == Some(name)
                    && (code.contains('=') || has_word(&code, "default"))
            });
            match set.collect::<Vec<_>>().as_slice() {
                [only] if !name.is_empty() => only.clone(),
                _ => return Reach::Unsure,
            }
        };
        let full = format!("{schema}.{table}");
        if quoted_texts(&list)
            .iter()
            .any(|l| *l == table || *l == full)
        {
            sure
        } else {
            Reach::No
        }
    }
}

/// What `for r in select ... from pg_tables where ...` gives for a table.
fn catalog_reaches(header: &str, code: &str, schema: &str, table: &str, sure: Reach) -> Reach {
    let query = code.find(" from ").and_then(|from| {
        let from = from + " from ".len();
        let filter = code[from..].find(" where ")? + from;
        let end = [" order by ", " group by "]
            .iter()
            .filter_map(|word| code[filter..].find(word))
            .min();
        let end = end.map_or(code.len(), |at| at + filter);
        Some((
            &header[from..filter],
            &header[filter + " where ".len()..end],
        ))
    });
    let Some((from, filter)) = query else {
        return Reach::Unsure;
    };
    if !asks_the_catalog(from) || has_word(code, "or") || code.matches("select").count() > 1 {
        return Reach::Unsure;
    }
    let mut in_schema = false;
    let mut answer = sure;
    for term in filter.split(" and ") {
        let term = term.trim().trim_matches(['(', ')']).trim();
        let (negated, term) = match term.strip_prefix("not ") {
            Some(rest) => (true, rest),
            None => (false, term),
        };
        let term = term.split_once('.').map_or(term, |(alias, rest)| {
            let is_alias = alias.chars().all(|c| c.is_alphanumeric() || c == '_');
            if is_alias {
                rest
            } else {
                term
            }
        });
        let word: String = term
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        let rest = term[word.len()..].trim();
        let list = rest.starts_with('=') || rest.starts_with("in");
        let holds = |value: &str| rest.contains(&format!("'{value}'"));
        let value = match word.as_str() {
            "schemaname" | "table_schema" | "nspname" => Some(schema),
            "tablename" | "table_name" | "relname" => Some(table),
            _ => None,
        };
        if value.is_some_and(|value| !negated && leaves_out(rest, value)) {
            return Reach::No;
        }
        match word.as_str() {
            "rowsecurity" | "relrowsecurity"
                if negated == rest.is_empty()
                    && matches!(rest, "" | "= false" | "is false" | "= 'f'") => {}
            _ if negated => answer = Reach::Unsure,
            "relnamespace" if rest.ends_with(".oid") => {}
            "oid" if rest.ends_with(".relnamespace") => {}
            _ if list && !rest.contains('\'') => answer = Reach::Unsure,
            "schemaname" | "table_schema" | "nspname" | "relnamespace" if list => {
                if !holds(schema) {
                    return Reach::No;
                }
                in_schema = true;
            }
            "tablename" | "table_name" | "relname" if list => {
                if !holds(table) {
                    return Reach::No;
                }
            }
            "table_type" if holds("base table") => {}
            "relkind" if holds("r") => {}
            _ => answer = Reach::Unsure,
        }
    }
    if in_schema {
        answer
    } else {
        Reach::Unsure
    }
}

/// Whether a filter on a name, `not in ('notes')`, `<> 'notes'` or `like 'x%'`, surely is false for
/// `value`.
fn leaves_out(filter: &str, value: &str) -> bool {
    let quoted = quoted_texts(filter);
    let Some(first) = quoted.first() else {
        return false;
    };
    let named = quoted.iter().any(|text| text == value);
    if filter.starts_with("not in") || filter.starts_with("<>") || filter.starts_with("!=") {
        return named;
    }
    // `\_` in a pattern is a plain sign.
    if quoted.len() > 1 || first.contains('\\') {
        return false;
    }
    (filter.starts_with("like") && !is_like(value, first))
        || (filter.starts_with("not like") && is_like(value, first))
}

fn is_like(value: &str, pattern: &str) -> bool {
    let mut signs = pattern.chars();
    match signs.next() {
        None => value.is_empty(),
        Some('%') => (0..=value.len())
            .filter(|at| value.is_char_boundary(*at))
            .any(|at| is_like(&value[at..], signs.as_str())),
        Some(sign) => {
            let mut rest = value.chars();
            rest.next().is_some_and(|c| sign == '_' || sign == c)
                && is_like(rest.as_str(), signs.as_str())
        }
    }
}

/// The schema in `alter table public.%I ...`, `None` when a gap stands for it too. A name without a
/// schema is taken from the search path, which is `public` for a migration.
fn schema_before_a_gap(template: &str, before_name: &str) -> Option<String> {
    let at = template.find(before_name)? + before_name.len();
    let mut rest = template[at..].trim_start();
    for word in ["if exists ", "only "] {
        rest = rest.strip_prefix(word).unwrap_or(rest).trim_start();
    }
    let name: String = rest
        .chars()
        .take_while(|c| !c.is_whitespace())
        .filter(|c| *c != '"')
        .collect();
    match name.split_once('.') {
        Some((schema, _)) if !schema.contains('%') => Some(schema.to_string()),
        Some(_) => None,
        // `%s` and a joined text can hold the schema as well.
        None if name.starts_with("%i") => Some("public".to_string()),
        None => None,
    }
}

/// What a function that an event trigger calls does for a table made in some schema.
#[derive(Debug, Clone)]
pub(super) struct AutoEnable {
    text: String,
}

impl AutoEnable {
    /// From the text of `CREATE FUNCTION`: `None` unless it returns `event_trigger` and switches
    /// Row Level Security on.
    pub(super) fn read(statement: &str) -> Option<Self> {
        let raw: Vec<char> = statement.chars().collect();
        let body = first_dollar_quote_start(&raw, 0)?;
        let head: String = raw[..body].iter().collect();
        let body: String = raw[body..].iter().collect();
        let text = one_line(&strip_sql_comments(&body));
        let inside = text.trim_matches('$');
        let runs = has_word(inside, "execute") && has_word(inside, "pg_event_trigger_ddl_commands");
        let enables = quoted_texts(inside)
            .iter()
            .any(|l| l.contains("alter table") && l.contains("enable row level security"));
        (has_word(&head, "event_trigger") && runs && enables).then(|| Self {
            text: inside.to_string(),
        })
    }

    /// Whether a condition or filter asks for more than the kind of command, object and schema.
    fn asks_something_else(&self) -> bool {
        const ASKS: &[&str] = &[
            "schema_name",
            "command_tag",
            "object_type",
            "object_identity",
        ];
        let code = code_only(&self.text);
        let mut conditions: Vec<&str> = Vec::new();
        for (word, end) in [("if ", " then"), (" where ", " loop"), ("when ", " then")] {
            for part in code.split(word).skip(1) {
                conditions.extend(part.split_once(end).map(|(condition, _)| condition));
            }
        }
        let mut terms = conditions
            .iter()
            .flat_map(|c| c.split(" and "))
            .flat_map(|c| c.split(" or "));
        let odd = ["limit", "exit", "return", "continue", "rollback"];
        terms.any(|term| {
            let words = term.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
            let handler = term.trim() == "others";
            !handler && !words.into_iter().any(|word| ASKS.contains(&word))
        }) || odd.iter().any(|word| has_word(&code, word))
    }

    pub(super) fn reaches(&self, schema: &str) -> Reach {
        let quoted = format!("'{schema}'");
        let mut positive = false;
        let mut listed = false;
        let mut unsure = false;
        if self.asks_something_else() {
            return Reach::No;
        }
        let parts: Vec<&str> = self.text.split("schema_name").collect();
        for part in &parts[1..] {
            let rest = part.trim_start();
            let until = [" and ", " or ", " then", " loop", ";"];
            let end = until.iter().filter_map(|w| rest.find(w)).min();
            let term = &rest[..end.unwrap_or(rest.len())];
            let holds = term.contains(&quoted);
            if term.starts_with("not in") || term.starts_with("<>") || term.starts_with("!=") {
                if holds {
                    return Reach::No;
                }
            } else if term.starts_with("in") || term.starts_with('=') {
                positive = true;
                listed |= holds;
            } else if !term.starts_with("is not null") && !term.starts_with("not like 'pg") {
                unsure = true;
            }
        }
        if self.text.contains("object_identity like") || self.text.contains("object_identity ~") {
            unsure |= !self
                .text
                .contains(&format!("object_identity like '{schema}.%'"));
        }
        if positive && !listed {
            Reach::No
        } else if unsure {
            Reach::Unsure
        } else {
            Reach::Sure
        }
    }
}
