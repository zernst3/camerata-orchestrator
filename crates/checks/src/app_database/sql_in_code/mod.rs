//! Queries that the code writes as SQL: `` prisma.$queryRaw`select ...` ``, `pool.query("...")`.
//!
//! Only a text that is given to something that runs it counts. What is put in while it runs is a
//! hole, and a name that touches one is not compared.

mod clients;
mod letters;
mod origin;
mod own_tables;
mod runners;
mod scopes;
mod statement;
mod texts;
mod words;

use std::collections::{BTreeSet, HashMap, HashSet};

use camerata_api_types::app_database::{
    Asks, Fields, Name, OneOf, Place, Query, RepoDatabase, Shown, SqlGoes, DEFAULT_SCHEMA,
};

use self::clients::Clients;
use self::letters::{Letters, OTHER_LETTERS};
use self::origin::Goes;
use self::own_tables::{columns_made, looked_for, Own};
use self::runners::Runners;
use self::statement::How;
use self::texts::Texts;
use super::aliases;
use super::compare::reasons::PUT_TOGETHER;
use super::models::drizzle::{makes_tables, tables_made};
use super::sql_files::is_of_another_store;
use super::tag_types::without_tag_types;
use super::{Reader, WORKSPACE};
use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{is_ecma, At, Program};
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

impl Reader for SqlInCode {
    fn read(&self, files: &[(String, String)]) -> RepoDatabase {
        let candidates: BTreeSet<&str> = files
            .iter()
            .filter(|(path, text)| is_ecma(path) && !skipped(path) && may_hold(text))
            .map(|(path, _)| path.as_str())
            .collect();
        if candidates.is_empty() {
            return RepoDatabase::default();
        }
        // The files that make a client show where a query goes.
        let shows: HashSet<&str> = files
            .iter()
            .filter(|(path, text)| {
                is_ecma(path)
                    && !skipped(path)
                    && (may_make_a_client(text)
                        || makes_tables(path, text)
                        || clients::holds_addresses(text))
            })
            .map(|(path, _)| path.as_str())
            .collect();
        let is_wanted = |path: &str| shows.contains(path) || candidates.contains(path);
        let read = files
            .iter()
            .filter(|(p, _)| is_wanted(p) || p.ends_with(".json") || p.ends_with(WORKSPACE));
        let mut settings = aliases::added(files);
        let is_new = |path: &str| settings.iter().any(|(own, _)| own == path);
        let mut read: Vec<(String, String)> = read
            .filter(|(path, _)| !is_new(path))
            .map(|(path, text)| {
                let plain = without_tag_types(text).unwrap_or_else(|| text.clone());
                (path.clone(), plain)
            })
            .collect();
        read.append(&mut settings);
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
        let runners = Runners::of(&program, Clients::of(&program, files));
        let tables = tables_made(&program);
        let mut pass = Pass {
            program: &program,
            tables: &tables,
            runners: &runners,
            own: &own,
            elsewhere: &elsewhere,
            letters: Letters::of(files),
            called: BTreeSet::new(),
            used: BTreeSet::new(),
            found: RepoDatabase::default(),
        };
        for path in candidates {
            pass.file(path);
        }
        pass.finish()
    }
}

/// Whether a text of the file begins like a statement, or the file gives something to a call that
/// takes only SQL.
fn may_hold(text: &str) -> bool {
    const STATEMENTS: [&str; 6] = ["select", "insert", "update", "delete", "with", "merge"];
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

/// The tables that the statements of a text ask, each with the columns that they name of it.
pub(super) fn asked_in(text: &str) -> Vec<(String, BTreeSet<String>)> {
    let how = How {
        rows: &BTreeSet::new(),
        is_part: false,
        quotes_texts: false,
    };
    let asked = statement::read(text, &how).asked.into_iter();
    asked
        .map(|one| {
            (
                one.table.name,
                one.reads.into_iter().chain(one.writes).collect(),
            )
        })
        .collect()
}

/// A database that ends with the program, as the ones that checks fill themselves.
const IN_MEMORY: &str = "new PGlite()";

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

/// How it calls new rows in a file that takes the rules of the tables away, as a test does.
const WITHOUT_RULES: &str = "new rows that SQL adds after the same file took `not null` away";

/// How it calls names in a query that no text shows.
const PARTS: &str = "names that are put into SQL queries while the app runs";

/// One pass over the files.
struct Pass<'p, 's> {
    program: &'p Program<'s>,
    runners: &'p Runners<'s>,
    tables: &'p HashMap<At, Name>,
    /// Tables that the code itself makes, and those of another kind of store.
    own: &'p Own,
    elsewhere: &'p Own,
    letters: Option<Letters>,
    /// The functions of the app that run SQL and that something calls.
    called: BTreeSet<At>,
    /// The tagged texts that were read as a part of another one.
    used: BTreeSet<At>,
    found: RepoDatabase,
}

/// One text that a call runs.
struct Given<'t> {
    at: At,
    place: Place,
    texts: &'t [String],
    goes: Goes,
    is_tag: bool,
    /// It goes into another text.
    is_part: bool,
    /// The whole text of the file, and the names that it gives to rows.
    file: &'t str,
    rows: &'t BTreeSet<String>,
}

impl<'s> Pass<'_, 's> {
    fn finish(mut self) -> RepoDatabase {
        // Nothing here calls the function, so all that is known is that it runs something.
        let all: Vec<(At, At)> = self.runners.all().collect();
        for (function, call) in all {
            if !self.called.contains(&function) {
                let place = self.place(call);
                self.found.leave_out(PUT_TOGETHER, &place);
            }
        }
        self.found
    }

    fn place(&self, at: At) -> Place {
        let (line, end_line) = lines(self.program, at);
        Place {
            path: self.program.path(at.file).to_string(),
            line,
            end_line,
        }
    }

    fn file(&mut self, path: &str) {
        let program = self.program;
        let Some(file) = program.file_at(path) else {
            return;
        };
        let Some(module) = program.module(file) else {
            return;
        };
        let tree = &module.tree;
        let whole = tree.text(tree.root());
        let texts = tree.subtree(tree.root());
        let texts = texts.filter(|n| tree.is(*n, "template_string"));
        let with_rows = texts.filter(|n| tree.text(*n).to_ascii_lowercase().contains(" as"));
        let rows: BTreeSet<String> = with_rows
            .filter_map(|node| Texts::of(program, self.tables, At { file, node }, true))
            .flat_map(|(texts, _)| texts)
            .flat_map(|text| statement::named_rows(&text))
            .collect();
        let mut all = Vec::new();
        for call in &module.calls {
            let call = At { file, node: *call };
            let Some(run) = self.runners.run(program, module, call) else {
                continue;
            };
            self.called.extend(run.through);
            if self.runners.is_inside(program, run.given).is_some() {
                continue;
            }
            let shown = Texts::of(program, self.tables, run.given, run.is_tag);
            let shown = shown.filter(|(texts, _)| !texts.iter().all(|t| statement::is_open(t)));
            let Some((mut texts, used)) = shown else {
                // `pool.query(text)`, where the text is a parameter. A tag in the brackets is read
                // by itself.
                let inside = tree.child(module.bare(run.given.node), "arguments");
                let is_tagged = inside.is_some_and(|given| tree.is(given, "template_string"));
                if run.is_sql && !is_tagged && may_be_a_text(module, run.given.node) {
                    let is_ours = match run.goes {
                        Goes::ToTheDatabase => true,
                        Goes::ToTheOnlyOne => is_called_like_a_client(module, call.node),
                        Goes::NotShown | Goes::Elsewhere => false,
                    };
                    let is_ours = is_ours || run.through.is_some();
                    let place = self.place(call);
                    if is_ours {
                        self.found.leave_out(PUT_TOGETHER, &place);
                    }
                }
                continue;
            };
            texts.retain(|text| statement::is_statement(text));
            if texts.is_empty() {
                continue;
            }
            self.used.extend(used);
            all.push((call, run, texts));
        }
        for (call, run, texts) in all {
            // It is read with the text that it stands in.
            if self.used.contains(&call) {
                continue;
            }
            let place = self.place(run.given);
            if run.goes == Goes::Elsewhere {
                self.found.leave_out(ANOTHER_KIND, &place);
                continue;
            }
            self.texts(&Given {
                at: call,
                place,
                texts: &texts,
                goes: run.goes,
                is_tag: run.is_tag,
                is_part: run.is_tag && is_inside_a_text(module, call.node),
                file: whole,
                rows: &rows,
            });
        }
    }

    /// The queries of the texts that one call may run. What more than one of them asks for counts
    /// once.
    fn texts(&mut self, given: &Given<'_>) {
        let mut queries: Vec<Query> = Vec::new();
        let (mut is_open, mut has_open_table) = (false, false);
        let mut wider = BTreeSet::new();
        for text in given.texts {
            has_open_table |= !given.is_part && statement::has_open_table(text);
            let (new, has_open_parts) = self.text(given, text);
            is_open |= has_open_parts;
            wider.extend(from_a_second_table(&new));
            for query in new {
                if !queries.contains(&query) {
                    queries.push(query);
                }
            }
        }
        for query in &mut queries {
            only_with_the_join(query, &wider);
        }
        if has_open_table {
            self.found.leave_out(PUT_TOGETHER, &given.place);
        } else if is_open {
            self.found.leave_out(PARTS, &given.place);
        }
        self.found.queries.extend(queries);
    }

    fn text(&mut self, given: &Given<'_>, written: &str) -> (Vec<Query>, bool) {
        let letters = self.letters.as_ref();
        let kept = letters.map(|letters| letters.kept(written));
        let kept = kept.as_deref().unwrap_or(written);
        let how = How {
            rows: given.rows,
            is_part: given.is_part,
            quotes_texts: letters.is_some(),
        };
        let read = statement::read(kept, &how);
        let looked_for = looked_for(given.file);
        let has_no_rules = given.file.to_ascii_lowercase().contains("drop not null");
        // A piece may stand in a statement that is put together far from it.
        let module = self.program.module(given.at.file);
        let is_run = module.is_some_and(|module| is_run(module, given.at.node));
        let is_a_piece = given.is_part || (given.is_tag && !is_run);
        let mut one_of = read.one_of;
        let mut queries: Vec<Query> = Vec::new();
        for asked in read.asked {
            let table = &asked.table;
            let differ = letters.is_some_and(|letters| letters.differ(written, &table.name));
            if KEEPS_THE_LIST.contains(&table.name.as_str()) {
                self.found.leave_out(OF_A_TOOL, &given.place);
                continue;
            }
            if self.elsewhere.makes(Some(&table.schema), &table.name) {
                self.found.leave_out(ANOTHER_KIND, &given.place);
                continue;
            }
            let goes = if self.own.makes(Some(&table.schema), &table.name) {
                SqlGoes::ToItsOwnTable
            } else if looked_for.contains(&own_name(table)) {
                SqlGoes::ToATableItLooksFor
            } else if is_a_piece && self.own.names_rows(&table.name) {
                SqlGoes::ToRowsOfAStatement
            } else if is_a_piece && !is_run && given.goes == Goes::ToTheDatabase {
                SqlGoes::ToTheOnlyOne
            } else if given.file.contains(IN_MEMORY) {
                SqlGoes::NotShown
            } else {
                match given.goes {
                    Goes::ToTheDatabase => SqlGoes::ToTheDatabase,
                    Goes::ToTheOnlyOne => SqlGoes::ToTheOnlyOne,
                    Goes::Elsewhere | Goes::NotShown => SqlGoes::NotShown,
                }
            };
            let made_here = match goes {
                SqlGoes::ToItsOwnTable => columns_made(given.file, &table.name),
                _ => BTreeSet::new(),
            };
            one_of.retain(|ask| !(ask.of.contains(table) && made_here.contains(&ask.name)));
            if has_no_rules && asked.adds_rows {
                self.found.leave_out(WITHOUT_RULES, &given.place);
            }
            let fields = |names: BTreeSet<String>| Fields {
                names: names.difference(&made_here).cloned().collect(),
                all: true,
            };
            queries.push(Query {
                database: None,
                place: given.place.clone(),
                does: vec![asked.does],
                asks: Asks::Table {
                    table: Shown::Shown(asked.table),
                    reads: fields(asked.reads),
                    writes: fields(asked.writes),
                    adds_rows: asked.adds_rows && !has_no_rules && goes != SqlGoes::ToItsOwnTable,
                    rows_may_hold_more: false,
                    related: Vec::new(),
                },
                one_of: Vec::new(),
                all_columns: false,
                open: differ
                    .then(|| OTHER_LETTERS.to_string())
                    .into_iter()
                    .collect(),
                conflict: asked.conflict.into_iter().collect(),
                sometimes: Vec::new(),
                in_some: Vec::new(),
                total: None,
                perhaps: None,
                instead_of: Vec::new(),
                sql: Some(goes),
            });
        }
        // They stand with the first of their tables.
        for ask in one_of {
            let is_it = |query: &&mut Query| match &query.asks {
                Asks::Table {
                    table: Shown::Shown(table),
                    ..
                } => ask.of.contains(table),
                _ => false,
            };
            if let Some(query) = queries.iter_mut().find(is_it) {
                query.one_of.push(OneOf {
                    name: ask.name,
                    tables: ask.of,
                    may_be_another: ask.is_open,
                });
            }
        }
        // The statement around a piece may give the rows that it names.
        if let Some(first) = queries.first_mut().filter(|_| !is_a_piece) {
            first.open.extend(read.open);
        }
        (queries, read.has_open_parts)
    }
}

/// The names without a table that may come from more than one, each with every table it may be from.
fn from_a_second_table(queries: &[Query]) -> Vec<(Name, String)> {
    let all = queries.iter().flat_map(|query| &query.one_of);
    let wide = all.filter(|one| one.tables.len() > 1 || one.may_be_another);
    wide.flat_map(|one| {
        let of = one.tables.iter().cloned();
        of.map(|table| (table, one.name.clone()))
    })
    .collect()
}

/// `select country from events ${isJoined ? "join sessions ..." : ""}`: the text without the join
/// has one table for the name, and nothing shows that it runs with the name.
fn only_with_the_join(query: &mut Query, wider: &BTreeSet<(Name, String)>) {
    let Asks::Table {
        table: Shown::Shown(table),
        reads,
        adds_rows: false,
        ..
    } = &query.asks
    else {
        return;
    };
    let names = reads.names.iter();
    let sometimes = names.filter(|name| wider.contains(&(table.clone(), name.to_string())));
    query.sometimes.extend(sometimes.cloned());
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

/// `db.query(text)`, and not `tool.execute(input)`.
fn is_called_like_a_client(module: &Module<'_>, call: NodeId) -> bool {
    let callee = module.tree.child(call, "function");
    callee.is_some_and(|callee| is_like_a_client(module, callee))
}

/// Whether the object of a callee has the name of a client, or of the package that makes one.
fn is_like_a_client(module: &Module<'_>, callee: NodeId) -> bool {
    const WORDS: &[&str] = &[
        "client",
        "conn",
        "connection",
        "database",
        "db",
        "knex",
        "pg",
        "pool",
        "prisma",
        "sql",
        "trx",
        "tx",
    ];
    let tree = &module.tree;
    let Some(object) = tree.child(module.bare(callee), "object") else {
        // `rawQuery(text)`
        let name = last_name(module, callee).unwrap_or_default();
        let name = name.to_ascii_lowercase();
        return ["query", "raw", "sql"]
            .iter()
            .any(|word| name.contains(word));
    };
    let name = last_name(module, object);
    let name = name.unwrap_or_default().to_ascii_lowercase();
    WORDS
        .iter()
        .any(|word| name.starts_with(word) || name.ends_with(word))
}

/// Whether SQL may stand there: no function, and no object without a key for a text.
fn may_be_a_text(module: &Module<'_>, given: NodeId) -> bool {
    let tree = &module.tree;
    let given = module.bare(given);
    let up = tree.parent(tree.parent(given));
    let callee = tree.child(up, "function");
    // `Prisma.raw("desc")` is a part that something else runs.
    let is_a_part =
        callee.and_then(|c| last_name(module, c)) == Some("raw") && tree.is(given, "string");
    !is_a_part
        && !is_function(tree.kind(given))
        && !matches!(
            tree.kind(given),
            "object" | "number" | "undefined" | "null" | "array"
        )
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
