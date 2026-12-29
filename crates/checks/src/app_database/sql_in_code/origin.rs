//! Which database a call with SQL goes to. An app often has two stores, and only one of them is
//! made by its migrations.

use crate::client_server::syntax::module::{Binding, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Program, Value};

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
    Elsewhere,
    NotShown,
}

/// How many names one lookup may follow.
const MOST_NAMES: usize = 8;

/// Where the call or the tagged text with this callee goes.
pub(super) fn goes(program: &Program<'_>, callee: At) -> Goes {
    let Some(module) = program.module(callee.file) else {
        return Goes::NotShown;
    };
    if module.tree.text(callee.node).contains('$') {
        // `prisma.$queryRaw`
        return Goes::ToTheDatabase;
    }
    match follow(program, callee, MOST_NAMES) {
        Goes::NotShown => by_imports(module),
        shown => shown,
    }
}

fn follow(program: &Program<'_>, at: At, left: usize) -> Goes {
    let (Some(module), Some(left)) = (program.module(at.file), left.checked_sub(1)) else {
        return Goes::NotShown;
    };
    let tree = &module.tree;
    let here = |node| At { node, ..at };
    let Some(first) = first_name(module, at.node) else {
        return Goes::NotShown;
    };
    match module.binding(tree.text(first), first) {
        Some(Binding::Import { specifier, .. }) => {
            let package = of_package(specifier);
            if package != Goes::NotShown {
                return package;
            }
            match program.value(here(first)) {
                Value::Code(value) if value.file != at.file => {
                    let shown = follow(program, value, left);
                    match (shown, program.module(value.file)) {
                        (Goes::NotShown, Some(module)) => by_imports(module),
                        _ => shown,
                    }
                }
                _ => Goes::NotShown,
            }
        }
        Some(Binding::Value(value)) if *value != at.node => follow(program, here(*value), left),
        Some(Binding::Taken { from, .. }) => follow(program, here(*from), left),
        _ => Goes::NotShown,
    }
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
fn by_imports(module: &Module<'_>) -> Goes {
    let all = module
        .imports()
        .into_iter()
        .map(|(name, _)| of_package(name));
    let mut shown: Vec<Goes> = all.filter(|goes| *goes != Goes::NotShown).collect();
    shown.dedup();
    match shown.as_slice() {
        [only] => *only,
        _ => Goes::NotShown,
    }
}
