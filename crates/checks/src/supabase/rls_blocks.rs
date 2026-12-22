//! Row Level Security and policies that no plain statement shows: `DO` blocks, loops over many
//! tables and event triggers for new tables.
//!
//! The text of a block is read, never run. What it does to one table is [`Reach::Sure`],
//! [`Reach::Unsure`] when a condition or a filter decides it, or [`Reach::No`]. A name in a comment
//! or in a message counts for nothing.

use super::splitter::split_statements;
use super::sql_parse::{
    classify_statements, contains_kw_seq, first_dollar_quote_start, match_kw_seq, ParsedStmt,
};
use super::sql_quotes::{code_chars, quoted_end, strip_sql_comments};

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
        line: usize,
    },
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
    /// The code in lower case, with every quoted text blanked.
    code: String,
    /// The code in lower case, with its quoted texts.
    text: String,
    literals: Vec<String>,
    /// A condition that does not ask the catalog decides what runs.
    conditional: bool,
}

/// Words that show that a condition asks which tables exist, and nothing about the environment.
const CATALOG: &[&str] = &[
    "pg_tables",
    "pg_class",
    "pg_policies",
    "pg_policy",
    "information_schema",
    "to_regclass",
    "rowsecurity",
];

/// Words that leave tables out.
const LEAVES_OUT: &[&str] = &[
    " not in",
    "<>",
    "!=",
    " not like",
    "!~",
    " continue",
    " except ",
    "<> all",
];

impl Block {
    /// The block in `text`, a statement as the splitter gives it. `None` for any other statement
    /// and for a block that says nothing about Row Level Security or policies.
    pub(super) fn read(text: &str) -> Option<Self> {
        let raw: Vec<char> = text.chars().collect();
        let upper: Vec<char> = raw.iter().map(|c| c.to_ascii_uppercase()).collect();
        match_kw_seq(&upper, 0, &["DO"])?;
        let start = (0..raw.len()).find(|&i| matches!(raw[i], '\'' | '$'))?;
        let end = quoted_end(&raw, start)?;
        let inside: String = raw[start..end].iter().collect();
        let body = if raw[start] == '\'' {
            inside.trim_matches('\'').replace("''", "'")
        } else {
            let mark = inside[1..].find('$')? + 2;
            inside
                .get(mark..inside.len().saturating_sub(mark).max(mark))?
                .to_string()
        };
        let body = strip_sql_comments(&body);
        let lower = one_line(&body);
        if !lower.contains("row level security") && !lower.contains("create policy") {
            return None;
        }
        let code = code_only(&lower);
        let mut block = Self {
            steps: Vec::new(),
            conditional: is_conditional(&code, &lower),
            literals: Vec::new(),
            text: lower,
            code,
        };
        let runs_text = has_word(&block.code, "execute");
        for piece in split_statements(&body) {
            block.read_piece(&piece.text, piece.line - 1, runs_text);
        }
        Some(block)
    }

    fn read_piece(&mut self, piece: &str, line: usize, runs_text: bool) {
        let chars: Vec<char> = piece.chars().collect();
        let upper: Vec<char> = code_only(piece).to_uppercase().chars().collect();
        // Blanking keeps the length in bytes, not in letters outside ASCII.
        let same_length = upper.len() == chars.len();
        let starts = [["ALTER", "TABLE"], ["CREATE", "POLICY"], ["DROP", "POLICY"]];
        let found = (0..upper.len()).find(|&i| {
            starts
                .iter()
                .any(|words| match_kw_seq(&upper, i, words).is_some())
        });
        if let Some(at) = found.filter(|_| same_length) {
            let rest: String = chars[at..].iter().collect();
            for stmt in classify_statements(&rest) {
                self.steps.push(Step::Plain {
                    stmt,
                    sure: !self.conditional,
                    line,
                });
            }
            return;
        }
        let literals = quoted_texts(piece);
        let says = contains_kw_seq(&upper, &["RAISE"]);
        if !runs_text || says {
            return;
        }
        let whole = literals.join(" ").to_lowercase();
        let does = if whole.contains("enable row level security") {
            Some((Does::Enable, "alter table"))
        } else if whole.contains("disable row level security") {
            Some((Does::Disable, "alter table"))
        } else if whole.contains("create policy") {
            Some((Does::AddPolicy, " on"))
        } else {
            None
        };
        let Some((does, before_name)) = does else {
            self.literals.extend(literals);
            return;
        };
        // `execute 'alter table public.notes enable row level security'` names its table itself.
        if literals.len() == 1 && !literals[0].contains('%') && !piece.contains("||") {
            for stmt in classify_statements(literals[0].trim_end_matches(';')) {
                self.steps.push(Step::Plain {
                    stmt,
                    sure: !self.conditional,
                    line,
                });
            }
            return;
        }
        let schema = schema_before_a_gap(&whole, before_name);
        self.literals.extend(
            literals
                .into_iter()
                .filter(|l| !l.contains('%') && !l.to_lowercase().contains("table ")),
        );
        self.steps.push(Step::Built { does, schema, line });
    }

    /// Whether a built statement reaches `table`, which exists when the block runs.
    pub(super) fn reaches(&self, built_for: Option<&str>, schema: &str, table: &str) -> Reach {
        if built_for.is_some_and(|s| s != schema) {
            return Reach::No;
        }
        let doubt = self.conditional || LEAVES_OUT.iter().any(|w| self.code.contains(w));
        let sure = if doubt { Reach::Unsure } else { Reach::Sure };
        let full = format!("{schema}.{table}");
        let named = |l: &String| l.eq_ignore_ascii_case(table) || l.eq_ignore_ascii_case(&full);
        if self.literals.iter().any(named) {
            return sure;
        }
        let asks_catalog = CATALOG[..2].iter().any(|w| self.code.contains(w))
            || self.code.contains("information_schema.tables");
        if !asks_catalog {
            // A fixed list without the table, or names from somewhere no file shows.
            let fixed = !self.code.contains("select") && !self.code.contains(" from ");
            return if fixed { Reach::No } else { Reach::Unsure };
        }
        self.catalog_reaches(schema, sure)
    }

    /// What `select ... from pg_tables where ...` gives for a table no literal names.
    fn catalog_reaches(&self, schema: &str, sure: Reach) -> Reach {
        let Some((filter, code)) = self.filter() else {
            return Reach::Unsure;
        };
        if has_word(&code, "or") {
            return Reach::Unsure;
        }
        let mut in_schema = false;
        let mut answer = sure;
        for term in filter.split(" and ") {
            let term = term.trim().trim_matches(['(', ')']).trim();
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
            let rest = term[word.len()..].trim_start();
            let list = rest.starts_with('=') || rest.starts_with("in");
            match word.as_str() {
                _ if list && !rest.contains('\'') => answer = Reach::Unsure,
                "schemaname" | "table_schema" | "nspname" if list => {
                    if !rest.contains(&format!("'{schema}'")) {
                        return Reach::No;
                    }
                    in_schema = true;
                }
                // A list of tables that does not hold this one.
                "tablename" | "table_name" | "relname" if list => return Reach::No,
                "table_type" | "relkind" | "rowsecurity" | "relrowsecurity" | "oid"
                | "relnamespace" => {}
                "not" if rest.contains("rowsecurity") => {}
                _ => answer = Reach::Unsure,
            }
        }
        if in_schema {
            answer
        } else {
            Reach::Unsure
        }
    }

    /// The filter of the query a loop runs over, as text and as code alone.
    fn filter(&self) -> Option<(&str, String)> {
        let from = self.code.find(" where ")? + " where ".len();
        let ends = [" loop", " order by", ";", " group by"];
        let length = ends
            .iter()
            .filter_map(|end| self.code[from..].find(end))
            .min()?;
        let filter = self.text.get(from..from + length)?;
        Some((filter, self.code[from..from + length].to_string()))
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

/// Whether some `if` in the block asks for something other than the catalog.
fn is_conditional(code: &str, text: &str) -> bool {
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
        if !CATALOG.iter().any(|w| whole.contains(w)) {
            return true;
        }
    }
    has_word(code, "case")
}

/// `text` in lower case, with one space for every run of white space.
fn one_line(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

/// `text` with everything quoted blanked, byte for byte.
fn code_only(text: &str) -> String {
    let mut out = vec![b' '; text.len()];
    for (i, c) in code_chars(text) {
        if !matches!(c, '\'' | '"' | '$') && c.is_ascii() {
            out[i] = if c.is_whitespace() { b' ' } else { c as u8 };
        }
    }
    String::from_utf8(out).unwrap_or_default()
}

fn has_word(code: &str, word: &str) -> bool {
    code.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .any(|w| w.eq_ignore_ascii_case(word))
}

/// Every `'...'` in `text`, without its quotes.
fn quoted_texts(text: &str) -> Vec<String> {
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

    pub(super) fn reaches(&self, schema: &str) -> Reach {
        let quoted = format!("'{schema}'");
        let mut positive = false;
        let mut listed = false;
        let mut unsure = has_word(&self.text, "current_setting")
            || has_word(&self.text, "current_user")
            || has_word(&self.text, "session_user");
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
