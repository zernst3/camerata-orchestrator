//! Queries that the code writes as SQL: `` prisma.$queryRaw`select ...` ``, `pool.query("...")`.
//!
//! Only a text that is given to something that runs it counts. What is put in while it runs is a
//! hole, and a name that touches one is not compared.

mod letters;
mod origin;
mod own_tables;
mod statement;

use std::collections::{BTreeSet, HashSet};

use camerata_api_types::app_database::{
    Asks, Fields, Name, Place, Query, RepoDatabase, Shown, SqlGoes, DEFAULT_SCHEMA,
};

use self::letters::{Letters, OTHER_LETTERS};
use self::origin::Goes;
use self::own_tables::{columns_made, looked_for, Own};
use self::statement::HOLE;
use super::compare::reasons::PUT_TOGETHER;
use super::sql_files::is_of_another_store;
use super::tag_types::without_tag_types;
use super::Reader;
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{is_ecma, At, Program, Value};
use crate::model_calls::skipped;

pub(super) struct SqlInCode;

/// The last name of a function that runs the SQL it is given.
const RUNS: &[&str] = &[
    "$executeRaw",
    "$executeRawUnsafe",
    "$queryRaw",
    "$queryRawUnsafe",
    "all",
    "any",
    "exec",
    "execute",
    "executeRaw",
    "get",
    "many",
    "manyOrNone",
    "none",
    "one",
    "oneOrNone",
    "prepare",
    "query",
    "queryArray",
    "queryObject",
    "queryOne",
    "raw",
    "rawQuery",
    "run",
    "sql",
    "unsafe",
];

/// Those of them that take nothing but SQL.
const ONLY_SQL: &[&str] = &[
    "$executeRawUnsafe",
    "$queryRawUnsafe",
    "queryArray",
    "queryObject",
    "query",
    "execute",
    "raw",
    "unsafe",
];

/// The last name of a tag before a text of SQL.
const TAGS: &[&str] = &[
    "$executeRaw",
    "$queryRaw",
    "SQL",
    "executeRaw",
    "one",
    "any",
    "many",
    "query",
    "queryRaw",
    "raw",
    "sql",
    "tx",
    "unsafe",
];

/// Pieces of one text that is put together.
const MOST_PIECES: usize = 200;

impl Reader for SqlInCode {
    fn read(&self, files: &[(String, String)]) -> RepoDatabase {
        let mut found = RepoDatabase::default();
        let candidates: BTreeSet<&str> = files
            .iter()
            .filter(|(path, text)| is_ecma(path) && !skipped(path) && may_hold(text))
            .map(|(path, _)| path.as_str())
            .collect();
        if candidates.is_empty() {
            return found;
        }
        // The files that make a client show where a query goes.
        let shows: HashSet<&str> = files
            .iter()
            .filter(|(path, text)| is_ecma(path) && !skipped(path) && may_make_a_client(text))
            .map(|(path, _)| path.as_str())
            .collect();
        let is_wanted = |path: &str| shows.contains(path) || candidates.contains(path);
        let read = files
            .iter()
            .filter(|(p, _)| is_wanted(p) || p.ends_with(".json"));
        let read: Vec<(String, String)> = read
            .map(|(path, text)| {
                let plain = without_tag_types(text).unwrap_or_else(|| text.clone());
                (path.clone(), plain)
            })
            .collect();
        let (program, _) = Program::read(&read, is_wanted);
        let mut own = Own::default();
        for (_, text) in files.iter().filter(|(p, _)| is_ecma(p) && !skipped(p)) {
            own.add(text);
        }
        // Files that make the tables of another kind of store tell which tables those are.
        let mut elsewhere = Own::default();
        for (path, text) in files.iter().filter(|(path, _)| path.ends_with(".sql")) {
            if is_of_another_store(path, text) {
                elsewhere.add_tables(text);
            }
        }
        let letters = Letters::of(files);
        for path in candidates {
            let own = [&own, &elsewhere];
            of_file(&program, path, own, letters.as_ref(), &mut found);
        }
        found
    }
}

/// Whether a text of the file begins like a statement, or the file gives something to a call that
/// takes only SQL.
fn may_hold(text: &str) -> bool {
    const STATEMENTS: [&str; 5] = ["select", "insert", "update", "delete", "with"];
    let begins = |(at, _): (usize, char)| {
        let start = text[at + 1..].trim_start_matches(|c: char| c.is_whitespace() || c == '(');
        STATEMENTS.iter().any(|word| {
            let is_it = start.get(..word.len());
            is_it.is_some_and(|w| w.eq_ignore_ascii_case(word))
                && start[word.len()..].starts_with(|c: char| c.is_whitespace() || c == '\\')
        })
    };
    let calls = |name: &&str| {
        let mut all = text.match_indices(*name);
        all.any(|(at, _)| {
            text[..at].ends_with(['.', '$']) && text[at + name.len()..].starts_with(['(', '`', '<'])
        })
    };
    ONLY_SQL.iter().any(calls)
        || text
            .char_indices()
            .filter(|(_, c)| matches!(c, '`' | '"' | '\''))
            .any(begins)
}

/// Whether the file loads a package that sends SQL. One that only builds queries, like `eq` of
/// `drizzle-orm`, makes no client.
fn may_make_a_client(text: &str) -> bool {
    let mut lines = text.lines();
    lines.any(|line| {
        let loads = ["import", "require", "from"]
            .iter()
            .any(|w| line.contains(w));
        let mut parts = line.split(['"', '\'']).skip(1).step_by(2);
        loads
            && parts.any(|part| match origin::of_package(part) {
                Goes::NotShown => false,
                _ => !part.starts_with("drizzle-orm") || text.contains("drizzle("),
            })
    })
}

/// The tables that a tool for migrations makes for itself, and how the coverage line calls them.
const KEEPS_THE_LIST: &[&str] = &[
    "__drizzle_migrations",
    "_prisma_migrations",
    "knex_migrations",
    "pgmigrations",
    "schema_migrations",
];
const OF_A_TOOL: &str = "queries on the table where a tool keeps the list of the migrations";

/// How the coverage line calls what is not read of SQL in the code.
const ANOTHER_KIND: &str = "SQL queries to a store of another kind";

fn of_file(
    program: &Program<'_>,
    path: &str,
    [own, elsewhere]: [&Own; 2],
    letters: Option<&Letters>,
    found: &mut RepoDatabase,
) {
    let Some(file) = program.file_at(path) else {
        return;
    };
    let Some(module) = program.module(file) else {
        return;
    };
    let tree = &module.tree;
    let texts = tree.subtree(tree.root());
    let texts = texts.filter(|n| tree.is(*n, "template_string"));
    let with_rows = texts.filter(|n| tree.text(*n).to_ascii_lowercase().contains(" as"));
    let rows: BTreeSet<String> = with_rows
        .filter_map(|node| text(program, At { file, node }, &mut MOST_PIECES.clone()))
        .flat_map(|text| statement::named_rows(&text))
        .collect();
    let looked_for = looked_for(tree.text(tree.root()));
    for call in &module.calls {
        let Some(callee) = tree.child(*call, "function") else {
            continue;
        };
        let is_tag = tree
            .child(*call, "arguments")
            .is_some_and(|a| tree.is(a, "template_string"));
        let names = if is_tag { TAGS } else { RUNS };
        if !last_name(module, callee).is_some_and(|name| names.contains(&name)) {
            continue;
        }
        let given = match is_tag {
            true => tree.child(*call, "arguments"),
            false => module
                .arguments(*call)
                .first()
                .map(|n| with_text(module, *n)),
        };
        let here = |node| At { file, node };
        let place = |at: At| Place {
            path: program.path(at.file).to_string(),
            line: lines(program, at).0,
            end_line: lines(program, at).1,
        };
        let Some(given) = given.and_then(|node| shown(program, here(node))) else {
            // `pool.query(text)`, where the text is a parameter. A tag in the brackets is read by
            // itself.
            let is_plain = given
                .is_some_and(|node| matches!(tree.kind(node), "identifier" | "member_expression"));
            let is_sql = is_plain
                && last_name(module, callee).is_some_and(|name| ONLY_SQL.contains(&name))
                && origin::goes(program, here(callee)) == Goes::ToTheDatabase;
            if is_sql {
                found.leave_out(PUT_TOGETHER, &place(here(*call)));
            }
            continue;
        };
        let Some(written) = text(program, given, &mut MOST_PIECES.clone()) else {
            continue;
        };
        if !statement::is_statement(&written) {
            continue;
        }
        let goes = match origin::goes(program, At { file, node: callee }) {
            Goes::Elsewhere => {
                found.leave_out(ANOTHER_KIND, &place(given));
                continue;
            }
            Goes::ToTheDatabase => SqlGoes::ToTheDatabase,
            Goes::NotShown => SqlGoes::NotShown,
        };
        let is_part = is_tag && is_inside_a_text(module, *call);
        let place = place(given);
        // A piece may stand in a statement that is put together far from it.
        let goes = match is_tag && !is_run(module, *call) {
            true => SqlGoes::NotShown,
            false => goes,
        };
        if !is_part && statement::has_open_table(&written) {
            found.leave_out(PUT_TOGETHER, &place);
        }
        let kept = letters.map(|letters| letters.kept(&written));
        let kept = kept.as_ref().unwrap_or(&written);
        for asked in statement::read(kept, &rows, is_part) {
            let table = &asked.table;
            let differ = letters.is_some_and(|letters| letters.differ(&written, &table.name));
            if KEEPS_THE_LIST.contains(&table.name.as_str()) {
                found.leave_out(OF_A_TOOL, &place);
                continue;
            }
            if elsewhere.makes(Some(&table.schema), &table.name) {
                found.leave_out(ANOTHER_KIND, &place);
                continue;
            }
            let is_a_piece = is_part || (is_tag && !is_run(module, *call));
            let goes = if own.makes(Some(&table.schema), &table.name) {
                SqlGoes::ToItsOwnTable
            } else if looked_for.contains(&own_name(table)) {
                SqlGoes::ToATableItLooksFor
            } else if is_a_piece && own.names_rows(&table.name) {
                SqlGoes::ToRowsOfAStatement
            } else {
                goes
            };
            let made_here = match goes {
                SqlGoes::ToItsOwnTable => columns_made(tree.text(tree.root()), &table.name),
                _ => BTreeSet::new(),
            };
            let fields = |names: BTreeSet<String>| Fields {
                names: names.difference(&made_here).cloned().collect(),
                all: true,
            };
            found.queries.push(Query {
                database: None,
                place: place.clone(),
                does: vec![asked.does],
                asks: Asks::Table {
                    table: Shown::Shown(asked.table),
                    reads: fields(asked.reads),
                    writes: fields(asked.writes),
                    adds_rows: false,
                    rows_may_hold_more: false,
                    related: Vec::new(),
                },
                all_columns: false,
                open: differ
                    .then(|| OTHER_LETTERS.to_string())
                    .into_iter()
                    .collect(),
                sql: Some(goes),
            });
        }
    }
}

/// The name with its schema, unless that is the usual one.
fn own_name(table: &Name) -> String {
    match table.schema.as_str() {
        DEFAULT_SCHEMA => table.name.clone(),
        schema => format!("{schema}.{}", table.name),
    }
}

fn lines(program: &Program<'_>, at: At) -> (usize, usize) {
    program.module(at.file).map_or((1, 1), |m| {
        (
            m.tree.line(at.node) as usize,
            m.tree.end_line(at.node) as usize,
        )
    })
}

/// `query` of `db.query`, `sql` of `sql<Row>`.
fn last_name<'s>(module: &Module<'s>, callee: NodeId) -> Option<&'s str> {
    let tree = &module.tree;
    let callee = module.bare(callee);
    match tree.kind(callee) {
        "identifier" => Some(tree.text(callee)),
        "member_expression" => tree.child(callee, "property").map(|p| tree.text(p)),
        _ => None,
    }
}

/// `query({ text: "...", values })`
fn with_text(module: &Module<'_>, given: NodeId) -> NodeId {
    let tree = &module.tree;
    if !tree.is(given, "object") {
        return given;
    }
    let mut pairs = tree.children(given).filter(|m| tree.is(*m, "pair"));
    let is_text = |pair: &NodeId| {
        let key = tree.child(*pair, "key").map(|k| tree.text(k));
        matches!(key, Some("text" | "sql" | "query"))
    };
    let value = pairs.find(is_text).and_then(|p| tree.child(p, "value"));
    value.unwrap_or(given)
}

/// The text itself, also when a name stands for it.
fn shown(program: &Program<'_>, at: At) -> Option<At> {
    let module = program.module(at.file)?;
    let at = At {
        node: module.bare(at.node),
        ..at
    };
    let is_text = |at: &At| {
        matches!(
            program.kind(*at),
            "string" | "template_string" | "binary_expression" | "call_expression"
        )
    };
    if program.kind(at) != "call_expression" && is_text(&at) {
        return Some(at);
    }
    match program.value(at) {
        Value::Code(value) if is_text(&value) => Some(value),
        _ => None,
    }
}

/// The SQL with [`HOLE`] for everything that is put in. `None` for no text at all.
fn text(program: &Program<'_>, at: At, left: &mut usize) -> Option<String> {
    *left = left.checked_sub(1)?;
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let node = module.bare(at.node);
    match tree.kind(node) {
        "string" => {
            let inside = tree.text(node);
            let inside = inside.get(1..inside.len().saturating_sub(1))?;
            Some(unescaped(inside))
        }
        "template_string" => {
            let whole = tree.text(node);
            let (start, _) = tree.span(node);
            let mut out = String::new();
            let mut from = 1;
            for hole in tree.children(node) {
                if !tree.is(hole, "template_substitution") {
                    continue;
                }
                let (open, close) = tree.span(hole);
                out.push_str(whole.get(from..open - start)?);
                out.push_str(HOLE);
                from = close - start;
            }
            out.push_str(whole.get(from..whole.len().saturating_sub(1))?);
            Some(without_marks(&unescaped(&out)))
        }
        "binary_expression" => {
            let here = |node| At { node, ..at };
            let side = |name: &str| tree.child(node, name).map(here);
            let mut of = |side: Option<At>| {
                let text = side.and_then(|at| text(program, at, left));
                text.unwrap_or_else(|| HOLE.to_string())
            };
            let first = of(side("left"));
            Some(first + &of(side("right")))
        }
        _ => None,
    }
}

/// `\n` as a line, any other escaped sign as itself.
fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n' | 't' | 'r') => out.push('\n'),
                Some(other) => out.push(other),
                None => {}
            },
            c => out.push(c),
        }
    }
    out
}

/// `{{websiteId::uuid}}`, the way some helpers write a value, as a hole.
fn without_marks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("{{") {
        let Some((_, after)) = after.split_once("}}") else {
            break;
        };
        out.push_str(before);
        out.push_str(HOLE);
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Whether a tagged text is run where it stands: `` await db.$queryRaw`...` ``,
/// `` db.execute(sql`...`) ``.
fn is_run(module: &Module<'_>, call: NodeId) -> bool {
    let tree = &module.tree;
    let callee = tree.child(call, "function");
    let tag = callee
        .and_then(|c| last_name(module, c))
        .unwrap_or_default();
    let up = tree.parent(call);
    let outer = tree.parent(up);
    let runs = tree.is(up, "arguments") && {
        let of = tree
            .child(outer, "function")
            .and_then(|c| last_name(module, c));
        of.is_some_and(|name| RUNS.contains(&name))
    };
    tag.starts_with('$') || tree.is(up, "await_expression") || runs
}

/// Whether the text goes into another one: `` sql`... ${sql`...`}` ``.
fn is_inside_a_text(module: &Module<'_>, node: NodeId) -> bool {
    let tree = &module.tree;
    let mut at = node;
    while at != tree.root() {
        at = tree.parent(at);
        if tree.is(at, "template_string") {
            return true;
        }
        if tree.is(at, "statement_block") || tree.is(at, "program") {
            return false;
        }
    }
    false
}

#[cfg(test)]
mod tests;
