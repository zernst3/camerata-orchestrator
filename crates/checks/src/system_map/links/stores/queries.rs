//! SQL in the code and the query builders that write it: Knex, Kysely, the clients of the
//! databases and the raw queries of Prisma.

use std::collections::BTreeSet;

use super::*;

/// Packages that run a text of SQL.
pub(super) const RUNS_SQL: &[&str] = &[
    "pg",
    "postgres",
    "mysql",
    "mysql2",
    "sqlite",
    "sqlite3",
    "better-sqlite3",
    "@libsql/client",
    "@neondatabase/serverless",
    "@vercel/postgres",
    "@planetscale/database",
    "drizzle-orm",
    "slonik",
];
const SQL_METHODS: &[&str] = &[
    "query", "execute", "exec", "prepare", "run", "all", "get", "one", "many", "any", "batch",
    "unsafe", "values", "raw",
];
const PRISMA_SQL: &[&str] = &[
    "$queryRaw",
    "$executeRaw",
    "$queryRawUnsafe",
    "$executeRawUnsafe",
];

// ─── Builders of SQL that take the table as a text ──────────────────────────────────────

/// `knex("orders").where(...)`, `knex.from("orders")` and `db.selectFrom("orders")` of Kysely.
pub(super) fn builder(scan: &mut Scan<'_, '_, '_>, at: At) -> bool {
    let code = scan.code;
    let Some(function) = code.child(at, "function") else {
        return false;
    };
    let Some(origin) = code.origin(function) else {
        return false;
    };
    let method = code.method(at).map(|(_, name)| name);
    let does = match (origin.specifier, method) {
        ("kysely", Some("selectFrom" | "innerJoin" | "leftJoin" | "rightJoin" | "fullJoin")) => {
            vec![Some(LinkKind::Reads)]
        }
        ("kysely", Some("insertInto" | "updateTable" | "deleteFrom" | "replaceInto")) => {
            vec![Some(LinkKind::Writes)]
        }
        ("knex", Some("join" | "innerJoin" | "leftJoin" | "rightJoin" | "fullOuterJoin")) => {
            vec![Some(LinkKind::Reads)]
        }
        // A query that does not write reads: `knex("orders").where({ id })`.
        ("knex", None | Some("from" | "into" | "table")) => {
            const DOES: &[&str] = &[
                "decrement",
                "del",
                "delete",
                "increment",
                "insert",
                "truncate",
                "update",
                "upsert",
            ];
            if method == Some("into") {
                vec![Some(LinkKind::Writes)]
            } else {
                let mut chains = followed(code, at);
                // `const orders = knex("orders")` does nothing where it stands.
                if chains.len() > 1 && chains[0].is_empty() {
                    chains.remove(0);
                }
                let one = |c: &Vec<&str>| match c.iter().any(|name| DOES.contains(name)) {
                    true => LinkKind::Writes,
                    false => LinkKind::Reads,
                };
                let all: BTreeSet<LinkKind> = chains.iter().map(one).collect();
                all.into_iter().map(Some).collect()
            }
        }
        // What stands on a table was read with the table.
        ("knex" | "kysely", Some(_)) => return on_a_table(code, at),
        _ => return false,
    };
    // `knex(settings)` makes the client.
    if origin.direct.is_some() {
        return true;
    }
    let Some(name) = code.arguments(at).first().copied() else {
        return false;
    };
    let make = |name: String| What::Store {
        system: None,
        // `orders as o` and `shop.orders`
        name: name.split(' ').next().unwrap_or_default().to_string(),
    };
    named(scan, at, &does, name, true, make, &PartKind::Store);
    true
}

/// Whether the call `at` follows one that names its table.
fn on_a_table(code: Code<'_, '_>, at: At) -> bool {
    let mut on = code.method(at).map(|(object, _)| code.bare(object));
    for _ in 0..24 {
        let Some(call) = on else { return false };
        if code.kind(call) != "call_expression" {
            return false;
        }
        match code.method(call) {
            Some((_, "selectFrom" | "insertInto" | "updateTable" | "deleteFrom" | "from")) => {
                return true;
            }
            Some((object, _)) => on = Some(code.bare(object)),
            None => return true,
        }
    }
    false
}

// ─── SQL in the code ────────────────────────────────────────────────────────────────────

pub(super) fn sql(scan: &mut Scan<'_, '_, '_>, at: At) -> bool {
    let code = scan.code;
    let Some(function) = code.child(at, "function") else {
        return false;
    };
    let method = code.member(function).map(|(_, name)| name);
    let template = code
        .child(at, "arguments")
        .filter(|a| code.kind(*a) == "template_string");
    let is_method = method.is_some_and(|m| SQL_METHODS.contains(&m) || PRISMA_SQL.contains(&m));
    if template.is_none() && !is_method {
        return false;
    }
    let Some(origin) = code.origin(function) else {
        return is_method && sql_of_nowhere(scan, at, method);
    };
    let is_prisma = method.is_some_and(|m| PRISMA_SQL.contains(&m))
        && origin.specifier.to_lowercase().contains("prisma");
    let package = crate::model_calls::normalize_specifier(origin.specifier);
    let listed = RUNS_SQL.iter().any(|p| {
        package
            .strip_prefix(p)
            .is_some_and(|r| r.is_empty() || r.starts_with('/'))
    });
    if !listed && !is_prisma {
        // A package that is not in the table may still be the database client of the app.
        return outside::by_js_package(origin.specifier).is_none()
            && sql_of_nowhere(scan, at, method);
    }
    // `db.insert(orders).values({ ... })` of Drizzle holds a row and no SQL.
    if package.starts_with("drizzle-orm") && method == Some("values") {
        return false;
    }
    let text = match template {
        // `` sql`...` `` of Drizzle is only a piece until it is run.
        Some(_) if package.starts_with("drizzle-orm") => return true,
        Some(template) => template,
        None => {
            let Some(first) = code.arguments(at).first().copied() else {
                return true;
            };
            let field = code
                .field(first, "text")
                .or_else(|| code.field(first, "sql"));
            field.unwrap_or(first)
        }
    };
    run(scan, at, text);
    true
}

/// `db.query("select ...")` on a client whose package the code does not show. The text is the sign,
/// so a table is only taken when the app has it, and one that it does not have is said.
fn sql_of_nowhere(scan: &mut Scan<'_, '_, '_>, at: At, method: Option<&str>) -> bool {
    const STARTS: &[&str] = &[
        "select ",
        "insert ",
        "update ",
        "delete ",
        "with ",
        "merge ",
        "copy ",
        "truncate ",
    ];
    let code = scan.code;
    if !matches!(
        method,
        Some("query" | "execute" | "exec" | "prepare" | "run" | "all" | "raw")
    ) {
        return false;
    }
    let Some(first) = code.arguments(at).first().copied() else {
        return false;
    };
    let mut found = false;
    for shown in texts_of_sql(code, first) {
        let words = shown
            .text()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let words = words.to_lowercase();
        if !STARTS.iter().any(|s| words.starts_with(s)) {
            continue;
        }
        let tables = sql_text::tables(shown.text());
        if tables.open {
            found = true;
            let reason = NotDeterminedReason::NameBuiltAtRunTime;
            scan.not_shown(at, None, reason, PartKind::Store, None);
        }
        for (link, names) in [
            (LinkKind::Reads, tables.reads),
            (LinkKind::Writes, tables.writes),
        ] {
            for name in names {
                found = true;
                scan.uses_if(at, link.clone(), What::Defined(name), false);
            }
        }
    }
    found
}

/// The tables of the text at `text`, which the call `at` runs.
fn run(scan: &mut Scan<'_, '_, '_>, at: At, text: At) {
    let code = scan.code;
    if let Some(from) = code.parameter(text) {
        // `query(text, params)`: the text stands where this function is called.
        scan.out.runs_sql.push(from);
        return;
    }
    for shown in texts_of_sql(code, text) {
        let mut tables = sql_text::tables(shown.text());
        // A text that begins with a hole, or is one, may be any query.
        let start = shown.text().trim_start();
        tables.open |= tables.is_empty() && (start.is_empty() || start.starts_with(HOLE));
        let function = tables.is_empty().then(|| sql_text::runs_function(start));
        if let Some(name) = function.flatten() {
            let reason = NotDeterminedReason::ActionNotShown;
            scan.not_shown(at, None, reason, PartKind::Store, Some(name));
        }
        scan.sql(at, tables, None);
    }
}

fn texts_of_sql(code: Code<'_, '_>, text: At) -> Vec<Shown> {
    let tagged = match code.program.value(text) {
        Value::Code(call) if code.kind(call) == "call_expression" => code
            .child(call, "arguments")
            .filter(|a| code.kind(*a) == "template_string"),
        _ => None,
    };
    code.texts(tagged.unwrap_or(text))
}

/// The tables of the text a function that runs SQL is handed by the call `at`.
pub(in crate::system_map::links) fn handed(
    code: Code<'_, '_>,
    at: At,
    index: usize,
) -> Vec<Tables> {
    let Some(text) = code.arguments(at).get(index).copied() else {
        return Vec::new();
    };
    let read = |shown: Shown| {
        let mut tables = sql_text::tables(shown.text());
        let start = shown.text().trim_start();
        tables.open |= tables.is_empty() && (start.is_empty() || start.starts_with(HOLE));
        tables
    };
    texts_of_sql(code, text).into_iter().map(read).collect()
}
