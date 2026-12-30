//! Which database a call with SQL goes to. An app often has two stores, and only one of them is
//! made by its migrations.

use super::last_name;
use crate::app_database::sql_files::dialect::Dialect;
use crate::client_server::syntax::module::{Binding, Module, Param};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, FileId, Program, Value};

use crate::app_database::supabase_js::bare;

/// Packages that send SQL to the kind of database that migrations make.
pub(super) const DRIVERS: &[&str] = &[
    "@databases/pg",
    "@db/postgres",
    "@electric-sql/pglite",
    "@libsql/client",
    "@neondatabase/serverless",
    "@planetscale/database",
    "@prisma/client",
    "@prisma/extension-accelerate",
    "@vercel/postgres",
    "better-sqlite3",
    "bun:sqlite",
    "drizzle-orm",
    "knex",
    "kysely",
    "mariadb",
    "mysql",
    "mysql2",
    "node:sqlite",
    "pg",
    "pg-promise",
    "postgres",
    "sequelize",
    "slonik",
    "sqlite",
    "sqlite3",
    "typeorm",
];

/// Packages that send a query of the same look to something else.
pub(super) const OTHER_STORES: &[&str] = &[
    "@aws-sdk/client-athena",
    "@aws-sdk/client-redshift-data",
    "@azure/cosmos",
    "@clickhouse/client",
    "@clickhouse/client-web",
    "@databricks/sql",
    "@duckdb/duckdb-wasm",
    "@duckdb/node-api",
    "@elastic/elasticsearch",
    "@google-cloud/bigquery",
    "@google-cloud/spanner",
    "@jsforce/jsforce-node",
    "@questdb/nodejs-client",
    "clickhouse",
    "duckdb",
    "google-ads-api",
    "jsforce",
    "oracledb",
    "snowflake-sdk",
    "trino-client",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Goes {
    ToTheDatabase,
    /// Nothing shows the client, and the repository has clients for this database alone.
    ToTheOnlyOne,
    Elsewhere,
    NotShown,
}

/// What the code shows of the client of a query.
#[derive(Debug, Clone, Copy)]
pub(super) struct Trace {
    pub(super) goes: Goes,
    pub(super) dialect: Option<Dialect>,
    /// The call that makes the client.
    pub(super) made: Option<At>,
    /// Only the packages that the file of the query loads say it.
    pub(super) is_by_imports: bool,
}

impl Trace {
    const NOTHING: Trace = Trace {
        goes: Goes::NotShown,
        dialect: None,
        made: None,
        is_by_imports: false,
    };

    fn package(specifier: &str, made: Option<At>) -> Self {
        Trace {
            goes: of_package(specifier),
            dialect: dialect_of(specifier),
            made,
            is_by_imports: false,
        }
    }

    fn is_nothing(&self) -> bool {
        self.goes == Goes::NotShown
    }
}

/// The database that a package is for.
fn dialect_of(specifier: &str) -> Option<Dialect> {
    let has = |words: &[&str]| words.iter().any(|word| specifier.contains(word));
    if has(&["sqlite", "libsql", "/d1", "sql-js"]) {
        Some(Dialect::Sqlite)
    } else if has(&["mysql", "mariadb", "planetscale"]) {
        Some(Dialect::MySql)
    } else if has(&["postgres", "neon", "pglite", "slonik", "/pg"])
        || matches!(bare(specifier), "pg" | "pg-promise")
    {
        Some(Dialect::Postgres)
    } else {
        None
    }
}

/// How many names one lookup may follow.
const MOST_NAMES: usize = 8;

/// The client behind the call or the tagged text with this callee.
/// `by_imports`: what the packages that a file loads say, remembered for each file.
pub(super) fn trace(
    program: &Program<'_>,
    callee: At,
    by_imports: impl Fn(&Module<'_>) -> Trace,
) -> Trace {
    let Some(module) = program.module(callee.file) else {
        return Trace::NOTHING;
    };
    let found = match follow(program, callee, MOST_NAMES) {
        found if found.is_nothing() => Trace {
            is_by_imports: true,
            ..by_imports(module)
        },
        found => found,
    };
    let name = last_name(module, callee.node).unwrap_or_default();
    if name.starts_with('$') && found.goes != Goes::Elsewhere {
        // `prisma.$queryRaw`
        return Trace {
            goes: Goes::ToTheDatabase,
            is_by_imports: false,
            ..found
        };
    }
    if found.is_nothing() && name == "prepare" {
        return Trace {
            dialect: Some(Dialect::Sqlite),
            ..found
        };
    }
    found
}

/// The client that a call makes, when it is one of a package.
pub(super) fn made(program: &Program<'_>, call: At) -> Option<Trace> {
    let module = program.module(call.file)?;
    let first = first_name(module, call.node)?;
    let tree = &module.tree;
    let callee = tree.child(call.node, "function");
    let callee = callee.or_else(|| tree.child(call.node, "constructor"))?;
    let Some(Binding::Import { specifier, .. }) = module.binding(tree.text(first), first) else {
        return None;
    };
    // `new pg.Pool()` and `postgres(url)`, not `eq(a, b)` or `new Prisma.Decimal(1)`
    let name = tree.text(callee).rsplit('.').next().unwrap_or_default();
    let makes = MAKERS.contains(&name) || bare(specifier) == name;
    let found = Trace::package(specifier, Some(call));
    (makes && !found.is_nothing()).then_some(found)
}

/// Functions and classes of the packages that make a client.
const MAKERS: &[&str] = &[
    "Client",
    "Connection",
    "DataSource",
    "Database",
    "DatabaseSync",
    "Kysely",
    "PGlite",
    "Pool",
    "PrismaClient",
    "Sequelize",
    "connect",
    "createClient",
    "createConnection",
    "createPool",
    "drizzle",
    "knex",
    "neon",
    "open",
    "pgp",
    "postgres",
];

fn follow(program: &Program<'_>, at: At, left: usize) -> Trace {
    let (Some(module), Some(left)) = (program.module(at.file), left.checked_sub(1)) else {
        return Trace::NOTHING;
    };
    let tree = &module.tree;
    let here = |node| At { node, ..at };
    let Some(first) = first_name(module, at.node) else {
        return Trace::NOTHING;
    };
    match module.binding(tree.text(first), first) {
        Some(Binding::Import { specifier, .. }) => {
            let call = maker(module, at.node).map(here);
            let package = Trace::package(specifier, call);
            if !package.is_nothing() {
                return package;
            }
            match program.value(here(first)) {
                Value::Code(value) if value.file != at.file => {
                    let shown = follow(program, value, left);
                    match program.module(value.file) {
                        Some(module) if shown.is_nothing() => by_imports(module),
                        _ => shown,
                    }
                }
                _ => Trace::NOTHING,
            }
        }
        Some(Binding::Value(value)) if *value != at.node => follow(program, here(*value), left),
        Some(Binding::Taken { from, .. }) => follow(program, here(*from), left),
        Some(Binding::Param(param)) => by_type(program, at.file, param),
        _ => Trace::NOTHING,
    }
}

/// `(client: PoolClient, text: string) => client.query(text)`: the package that the type is from.
fn by_type(program: &Program<'_>, file: FileId, param: &Param<'_>) -> Trace {
    let typed = || {
        let module = program.module(file)?;
        let tree = &module.tree;
        let list = tree.child(param.function, "parameters")?;
        let one = tree.children(list).nth(param.index)?;
        let typed = tree.child(one, "type").filter(|_| param.path.is_empty())?;
        let name = tree.children(typed).next()?;
        let name = tree.is(name, "type_identifier").then_some(name)?;
        match module.binding(tree.text(name), name)? {
            Binding::Import { specifier, .. } => Some(Trace::package(specifier, None)),
            _ => None,
        }
    };
    typed().unwrap_or(Trace::NOTHING)
}

/// The call that makes the client: `new Pool(...)` of `(await new Pool(...).connect()).query`.
fn maker(module: &Module<'_>, node: NodeId) -> Option<NodeId> {
    let tree = &module.tree;
    let mut node = module.bare(node);
    let mut last = None;
    for _ in 0..40 {
        let next = match tree.kind(node) {
            "member_expression" | "subscript_expression" => tree.child(node, "object")?,
            "call_expression" => {
                last = Some(node);
                tree.child(node, "function")?
            }
            "new_expression" => {
                last = Some(node);
                tree.child(node, "constructor")?
            }
            "await_expression" => tree.children(node).next()?,
            _ => return last,
        };
        node = module.bare(next);
    }
    None
}

/// The name at the start: `pool` of `(await pool.connect()).query`.
fn first_name(module: &Module<'_>, node: NodeId) -> Option<NodeId> {
    let tree = &module.tree;
    let mut node = module.bare(node);
    for _ in 0..40 {
        node = match tree.kind(node) {
            "identifier" => return Some(node),
            "member_expression" | "subscript_expression" => tree.child(node, "object")?,
            "call_expression" => tree.child(node, "function")?,
            "new_expression" => tree.child(node, "constructor")?,
            "await_expression" => tree.children(node).next()?,
            _ => return None,
        };
        node = module.bare(node);
    }
    None
}

pub(super) fn of_package(specifier: &str) -> Goes {
    let name = bare(specifier);
    // `node:sqlite` has its registry in its name.
    let is_in = |list: &[&str]| list.contains(&name) || list.contains(&specifier);
    if is_in(OTHER_STORES) {
        Goes::Elsewhere
    } else if is_in(DRIVERS) || specifier.contains("/generated/prisma") {
        Goes::ToTheDatabase
    } else {
        Goes::NotShown
    }
}

/// What the packages of a file say when they all say the same.
pub(super) fn by_imports(module: &Module<'_>) -> Trace {
    let all = module.imports().into_iter();
    let all = all.map(|(name, _)| Trace::package(name, None));
    let shown: Vec<Trace> = all.filter(|found| !found.is_nothing()).collect();
    let Some(first) = shown.first() else {
        return Trace::NOTHING;
    };
    if shown.iter().any(|one| one.goes != first.goes) {
        return Trace::NOTHING;
    }
    let mut dialects = shown.iter().filter_map(|one| one.dialect);
    let dialect = dialects.next();
    Trace {
        dialect: dialect.filter(|first| dialects.all(|one| one == *first)),
        ..*first
    }
}
