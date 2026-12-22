//! Which tables, collections, caches and buckets a call reads and writes: Supabase, Prisma,
//! Drizzle, Mongoose, MongoDB, Firestore, Redis, S3 and SQL in the code.

use camerata_api_types::system_map::{LinkKind, NotDeterminedReason, PartKind};

use super::code::{Code, Origin, Shown, HOLE};
use super::scan::{Definition, Scan, What};
use crate::client_server::syntax::{At, Value};
use crate::system_map::outside;
use crate::system_map::sql::SUPABASE;
use crate::system_map::sql_text::{self, Tables};

/// Packages that run a text of SQL.
const RUNS_SQL: &[&str] = &[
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
/// Packages that use a store and that no reader here follows whole. What they do is said.
const NOT_READ: &[&str] = &[
    "@aws-sdk/client-dynamodb",
    "@aws-sdk/lib-dynamodb",
    "@clickhouse/client",
    "@elastic/elasticsearch",
    "@google-cloud/bigquery",
    "@mikro-orm/core",
    "@pinecone-database/pinecone",
    "cassandra-driver",
    "knex",
    "kysely",
    "mssql",
    "neo4j-driver",
    "objection",
    "oracledb",
    "pg-promise",
    "sequelize",
    "tedious",
    "typeorm",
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
const REDIS: &[&str] = &["ioredis", "redis", "@upstash/redis", "@vercel/kv"];

const READS: &[&str] = &[
    "aggregate",
    "count",
    "countDocuments",
    "distinct",
    "estimatedDocumentCount",
    "exists",
    "find",
    "findAll",
    "findById",
    "findFirst",
    "findFirstOrThrow",
    "findMany",
    "findOne",
    "findUnique",
    "findUniqueOrThrow",
    "get",
    "getAll",
    "getAggregateFromServer",
    "getCountFromServer",
    "getDoc",
    "getDocs",
    "groupBy",
    "onSnapshot",
    "select",
    "stream",
    "watch",
];
const WRITES: &[&str] = &[
    "add",
    "addDoc",
    "bulkWrite",
    "create",
    "createMany",
    "createManyAndReturn",
    "delete",
    "deleteDoc",
    "deleteMany",
    "deleteOne",
    "findByIdAndDelete",
    "findByIdAndUpdate",
    "findOneAndDelete",
    "findOneAndReplace",
    "findOneAndUpdate",
    "insert",
    "insertMany",
    "insertOne",
    "replaceOne",
    "save",
    "set",
    "setDoc",
    "update",
    "updateDoc",
    "updateMany",
    "updateManyAndReturn",
    "updateOne",
    "upsert",
];
const BUCKET_READS: &[&str] = &[
    "createSignedUrl",
    "createSignedUrls",
    "download",
    "exists",
    "getPublicUrl",
    "info",
    "list",
];
const BUCKET_WRITES: &[&str] = &[
    "copy",
    "createSignedUploadUrl",
    "move",
    "remove",
    "update",
    "upload",
    "uploadToSignedUrl",
];

/// The package when it is one whose use of a store is not read whole.
pub(super) fn not_read(specifier: &str) -> Option<&'static str> {
    let is = |p: &str| {
        let rest = specifier.strip_prefix(p);
        rest.is_some_and(|r| r.is_empty() || r.starts_with('/'))
    };
    NOT_READ.iter().find(|p| is(p)).copied()
}

/// What the calls after a table do. A write that gives the row back is a write.
fn action(names: &[&str], reads: &[&str], writes: &[&str]) -> Option<LinkKind> {
    if names.iter().any(|n| writes.contains(n)) {
        Some(LinkKind::Writes)
    } else if names.iter().any(|n| reads.contains(n)) {
        Some(LinkKind::Reads)
    } else {
        None
    }
}

/// Whether `at` is a call to a store.
pub(super) fn call(scan: &mut Scan<'_, '_, '_>, at: At) -> bool {
    defined(scan, at)
        || sql(scan, at)
        || supabase(scan, at)
        || drizzle(scan, at)
        || builder(scan, at)
        || prisma(scan, at)
        || collection(scan, at)
        || redis(scan, at)
}

/// The names of the calls that follow `call`, also where a name it is given to is used.
fn followed<'s>(code: Code<'_, 's>, call: At) -> Vec<&'s str> {
    code.carried(call)
        .into_iter()
        .flat_map(|at| code.chain(at))
        .map(|step| step.name)
        .collect()
}

/// A store whose name is the text at `name`.
fn named(
    scan: &mut Scan<'_, '_, '_>,
    at: At,
    link: Option<LinkKind>,
    name: At,
    sure: bool,
    make: impl Fn(String) -> What,
    kind: &PartKind,
) {
    for shown in scan.code.texts(name) {
        match shown.whole() {
            Some(text) => scan.uses_if(at, link.clone(), make(text), sure),
            None => scan.not_shown(
                at,
                link.clone(),
                NotDeterminedReason::NameBuiltAtRunTime,
                kind.clone(),
                None,
            ),
        }
    }
}

// ─── Supabase ───────────────────────────────────────────────────────────────────────────

fn supabase(scan: &mut Scan<'_, '_, '_>, at: At) -> bool {
    let code = scan.code;
    let Some((object, method)) = code.method(at) else {
        return false;
    };
    if !matches!(method, "from" | "table" | "rpc") {
        return false;
    }
    let Some(name) = code.arguments(at).first().copied() else {
        return false;
    };
    let origin = code.origin(object);
    let is_supabase = origin
        .as_ref()
        .is_some_and(|o| o.specifier.contains("supabase"));
    let after = followed(code, at);
    let does = action(
        &after,
        &["select"],
        &["insert", "upsert", "update", "delete"],
    );
    if !is_supabase {
        // The client came from somewhere the code does not show. The library, the shape and the
        // name together are sign enough, and the link says it was put together.
        let is_package = |o: &Origin<'_>| {
            let listed = RUNS_SQL.contains(&o.specifier) || not_read(o.specifier).is_some();
            !listed && outside::by_js_package(o.specifier).is_none()
        };
        let is_open = origin.as_ref().is_none_or(is_package)
            && !matches!(code.program.value(object), Value::Global(_));
        let is_sign = method == "from" && does.is_some() && scan.known.has_supabase;
        if !is_open || !is_sign || code.texts(name).iter().any(|t| t.text().is_empty()) {
            return false;
        }
    }
    scan.out.companies.insert(SUPABASE);
    let is_storage = code.member(object).is_some_and(|(_, n)| n == "storage")
        || followed_from_storage(code, object);
    if method == "rpc" {
        for shown in code.texts(name) {
            let subject = shown.whole().map(|n| format!("{n}()"));
            scan.not_shown(
                at,
                LinkKind::Calls,
                NotDeterminedReason::ActionNotShown,
                PartKind::Store,
                subject,
            );
        }
        return true;
    }
    if is_storage {
        let does = action(&after, BUCKET_READS, BUCKET_WRITES);
        let make = |name| What::Bucket {
            system: SUPABASE,
            name,
        };
        named(scan, at, does, name, is_supabase, make, &PartKind::Bucket);
        return true;
    }
    let make = |name| What::Store {
        system: Some(SUPABASE),
        name,
    };
    named(
        scan,
        at,
        does.clone(),
        name,
        is_supabase,
        make,
        &PartKind::Store,
    );
    embedded(scan, at);
    true
}

/// `const files = supabase.storage`
fn followed_from_storage(code: Code<'_, '_>, object: At) -> bool {
    let Some(module) = code.program.module(object.file) else {
        return false;
    };
    let bare = code.bare(object);
    if code.kind(bare) != "identifier" {
        return false;
    }
    use crate::client_server::syntax::module::Binding;
    match module.binding(code.text(bare), bare.node) {
        Some(Binding::Value(node)) => code
            .member(At {
                file: object.file,
                node: *node,
            })
            .is_some_and(|(_, name)| name == "storage"),
        _ => false,
    }
}

/// `.select("id, buyer:customers!inner(name)")` reads `customers` as well.
fn embedded(scan: &mut Scan<'_, '_, '_>, at: At) {
    let code = scan.code;
    let selects = code
        .carried(at)
        .into_iter()
        .flat_map(|a| code.chain(a))
        .filter(|step| step.name == "select");
    let texts: Vec<Shown> = selects
        .filter_map(|step| code.arguments(step.call).first().copied())
        .flat_map(|first| code.texts(first))
        .collect();
    for text in texts {
        for name in embedded_names(text.text()) {
            // The name may be a column that leads to the table, so it is only taken when the app
            // has such a table.
            let what = What::Defined(name);
            scan.uses(at, LinkKind::Reads, what);
        }
    }
}

fn embedded_names(columns: &str) -> Vec<String> {
    const SUMS: &[&str] = &["count", "sum", "avg", "min", "max"];
    let mut out: Vec<String> = Vec::new();
    let mut word = String::new();
    for c in columns.chars() {
        match c {
            '(' => {
                let name = word.split('!').next().unwrap_or_default();
                let name = name.rsplit([':', '.']).next().unwrap_or_default();
                if !name.is_empty() && !SUMS.contains(&name) && !name.contains(HOLE) {
                    out.push(name.to_string());
                }
                word.clear();
            }
            ',' | ')' => word.clear(),
            c if c.is_whitespace() => {}
            c => word.push(c),
        }
    }
    out.sort();
    out.dedup();
    out
}

// ─── Prisma ─────────────────────────────────────────────────────────────────────────────

fn prisma(scan: &mut Scan<'_, '_, '_>, at: At) -> bool {
    let code = scan.code;
    let Some((model, method)) = code.method(at) else {
        return false;
    };
    let Some(does) = action(&[method], READS, WRITES) else {
        return false;
    };
    let Some((client, model)) = code.member(model) else {
        return false;
    };
    let is_model = scan.known.models.contains(model);
    let origin = code.origin(client);
    let is_prisma = origin
        .as_ref()
        .is_some_and(|o| o.direct.is_none() && o.specifier.to_lowercase().contains("prisma"));
    // A client from a place the code does not show, with the name of a model of the schema.
    let is_sign = is_model && origin.is_none();
    if !is_prisma && !is_sign {
        return false;
    }
    scan.uses_if(at, does, What::Model(model.to_string()), is_prisma);
    true
}

// ─── Drizzle and Mongoose: tables that the code defines ─────────────────────────────────

/// The table a call defines: `pgTable("orders", ...)` or `model("Order", schema)`.
fn definition(code: Code<'_, '_>, call: At) -> Option<(String, Option<&'static str>)> {
    if code.kind(call) != "call_expression" {
        return None;
    }
    let origin = code.origin(code.child(call, "function")?)?;
    let by = origin.direct.as_ref()?.last().copied()?;
    let system = match origin.specifier {
        "drizzle-orm/pg-core" => Some("Postgres"),
        "drizzle-orm/mysql-core" => Some("MySQL"),
        "drizzle-orm/sqlite-core" => Some("SQLite"),
        "mongoose" => Some("MongoDB"),
        _ => return None,
    };
    let defines = by.ends_with("Table") || (system == Some("MongoDB") && by == "model");
    let name = code.arguments(call).first().copied()?;
    let text = code.texts(name).into_iter().next()?.whole()?;
    defines.then_some((text, system))
}

fn defined(scan: &mut Scan<'_, '_, '_>, at: At) -> bool {
    let code = scan.code;
    let Some((table, system)) = definition(code, at) else {
        return false;
    };
    let name = code
        .around(at)
        .filter(|up| code.kind(*up) == "variable_declarator")
        .and_then(|up| code.child(up, "name"))
        .map(|n| code.text(n).to_string());
    scan.out.definitions.push(Definition {
        node: at.node,
        name,
        table,
        system,
    });
    true
}

fn drizzle(scan: &mut Scan<'_, '_, '_>, at: At) -> bool {
    let code = scan.code;
    let Some((object, method)) = code.method(at) else {
        return false;
    };
    let table_of = |at: At| match code.program.value(at) {
        Value::Code(call) => definition(code, call),
        _ => None,
    };
    // `Order.find()`: the object is the table.
    if let Some((name, system @ Some("MongoDB"))) = table_of(object) {
        let does = action(&[method], READS, WRITES);
        scan.uses(at, does, What::Store { system, name });
        return true;
    }
    let link = match method {
        "from" | "leftJoin" | "rightJoin" | "innerJoin" | "fullJoin" | "crossJoin" | "$count" => {
            LinkKind::Reads
        }
        "insert" | "update" | "delete" => LinkKind::Writes,
        // `db.query.orders.findMany()`
        "findMany" | "findFirst" => {
            let Some((query, table)) = code.member(object) else {
                return false;
            };
            let from = code.member(query);
            let Some((client, "query")) = from else {
                return false;
            };
            let is_drizzle = code
                .origin(client)
                .is_some_and(|o| o.specifier.starts_with("drizzle-orm"));
            if is_drizzle {
                scan.uses(at, LinkKind::Reads, What::Defined(table.to_string()));
            }
            return is_drizzle;
        }
        _ => return false,
    };
    let table = code.arguments(at).first().copied().and_then(table_of);
    let Some((name, system)) = table else {
        // Drizzle with a table the code puts together.
        return false;
    };
    scan.uses(at, link, What::Store { system, name });
    true
}

// ─── Builders of SQL that take the table as a text ──────────────────────────────────────

/// `knex("orders").where(...)`, `knex.from("orders")` and `db.selectFrom("orders")` of Kysely.
fn builder(scan: &mut Scan<'_, '_, '_>, at: At) -> bool {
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
            LinkKind::Reads
        }
        ("kysely", Some("insertInto" | "updateTable" | "deleteFrom" | "replaceInto")) => {
            LinkKind::Writes
        }
        ("knex", Some("join" | "innerJoin" | "leftJoin" | "rightJoin" | "fullOuterJoin")) => {
            LinkKind::Reads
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
            let writes =
                method == Some("into") || followed(code, at).iter().any(|name| DOES.contains(name));
            match writes {
                true => LinkKind::Writes,
                false => LinkKind::Reads,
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
    named(scan, at, Some(does), name, true, make, &PartKind::Store);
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

fn sql(scan: &mut Scan<'_, '_, '_>, at: At) -> bool {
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
    const STARTS: &[&str] = &["select ", "insert ", "update ", "delete ", "with "];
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
pub(super) fn run(scan: &mut Scan<'_, '_, '_>, at: At, text: At) {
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
pub(super) fn handed(code: Code<'_, '_>, at: At, index: usize) -> Vec<Tables> {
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

// ─── Collections ────────────────────────────────────────────────────────────────────────

fn system_of(origin: &Origin<'_>) -> Option<&'static str> {
    let is = |package: &str| {
        origin
            .specifier
            .strip_prefix(package)
            .is_some_and(|r| r.is_empty() || r.starts_with('/'))
    };
    if is("mongodb") || is("mongoose") {
        Some("MongoDB")
    } else if is("firebase") || is("firebase-admin") || is("@google-cloud/firestore") {
        Some("Firestore")
    } else {
        None
    }
}

fn collection(scan: &mut Scan<'_, '_, '_>, at: At) -> bool {
    let code = scan.code;
    let Some(function) = code.child(at, "function") else {
        return false;
    };
    let Some(origin) = code.origin(function) else {
        return false;
    };
    let Some(system) = system_of(&origin) else {
        return false;
    };
    if system == "Firestore" {
        scan.out.companies.insert("Firebase");
    }
    let arguments = code.arguments(at);
    let direct = origin.direct.as_ref().and_then(|p| p.last().copied());
    if origin.specifier == "firebase/firestore" {
        // `collection(db, "orders")` and `doc(db, "orders", id)`; everything else of the package
        // works on what these two give.
        let is_doc = direct == Some("doc");
        if !is_doc && !matches!(direct, Some("collection" | "collectionGroup")) {
            return true;
        }
        if arguments.len() < 2 {
            return true;
        }
        let mut segments: Vec<String> = Vec::new();
        for argument in &arguments[1..] {
            let text = code.texts(*argument).into_iter().next();
            let text = text.map_or(HOLE.to_string(), |t| t.text().to_string());
            segments.extend(
                text.split('/')
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
            );
            if text.is_empty() {
                segments.push(HOLE.to_string());
            }
        }
        // The first argument may be a document, whose own call names what lies above it.
        let last = segments.len().checked_sub(if is_doc { 2 } else { 1 });
        let name = last.and_then(|i| segments.get(i)).cloned();
        let Some(name) = name.filter(|n| !n.contains(HOLE)) else {
            let from_collection = is_doc && segments.len() < 2;
            if !from_collection {
                let reason = NotDeterminedReason::NameBuiltAtRunTime;
                scan.not_shown(at, None, reason, PartKind::Store, None);
            }
            return true;
        };
        let does = action(&modular(code, at), READS, WRITES);
        let system = Some(system);
        scan.uses(at, does, What::Store { system, name });
        return true;
    }
    if code.method(at).map(|(_, name)| name) != Some("collection") {
        // `.get()` and the others were read with the collection they follow.
        return system == "MongoDB" || in_collection(code, at);
    }
    let after = followed(code, at);
    if after.contains(&"collection") {
        return true;
    }
    if let Some(name) = arguments.first().copied() {
        let does = action(&after, READS, WRITES);
        let make = |name| What::Store {
            system: Some(system),
            name,
        };
        named(scan, at, does, name, true, make, &PartKind::Store);
    }
    true
}

fn in_collection(code: Code<'_, '_>, at: At) -> bool {
    let mut one = at;
    for _ in 0..24 {
        let Some((object, _)) = code.method(one) else {
            return false;
        };
        one = code.bare(object);
        if code
            .method(one)
            .is_some_and(|(_, name)| name == "collection")
        {
            return true;
        }
    }
    false
}

/// The functions that get what `at` gives: `getDocs(query(collection(...)))`.
fn modular<'s>(code: Code<'_, 's>, at: At) -> Vec<&'s str> {
    let mut out = Vec::new();
    let mut open = code.carried(at);
    let mut steps = 0;
    while let (Some(one), true) = (open.pop(), steps < 200) {
        steps += 1;
        let arguments = code.around(one).filter(|a| code.kind(*a) == "arguments");
        let Some(call) = arguments.and_then(|a| code.around(a)) else {
            continue;
        };
        let Some(function) = code.child(call, "function") else {
            continue;
        };
        let name = code.text(function);
        if matches!(name, "query" | "doc" | "withConverter") {
            open.extend(code.carried(call));
        } else {
            out.push(name);
        }
    }
    out
}

// ─── Redis and S3 ───────────────────────────────────────────────────────────────────────

fn redis(scan: &mut Scan<'_, '_, '_>, at: At) -> bool {
    const GETS: &[&str] = &[
        "exists",
        "get",
        "hexists",
        "hget",
        "hgetall",
        "hkeys",
        "hmget",
        "keys",
        "lindex",
        "llen",
        "lrange",
        "mget",
        "scan",
        "scard",
        "sismember",
        "smembers",
        "ttl",
        "type",
        "zcard",
        "zrange",
        "zrank",
        "zscore",
    ];
    const SETS: &[&str] = &[
        "append",
        "decr",
        "decrby",
        "del",
        "eval",
        "expire",
        "flushall",
        "flushdb",
        "getdel",
        "getset",
        "hdel",
        "hincrby",
        "hmset",
        "hset",
        "incr",
        "incrby",
        "lpop",
        "lpush",
        "ltrim",
        "mset",
        "pexpire",
        "rpop",
        "rpush",
        "sadd",
        "set",
        "setex",
        "setnx",
        "spop",
        "srem",
        "unlink",
        "zadd",
        "zincrby",
        "zrem",
        "zremrangebyscore",
    ];
    let code = scan.code;
    let Some((object, method)) = code.method(at) else {
        return false;
    };
    let Some(origin) = code.origin(object) else {
        return false;
    };
    if !REDIS.contains(&origin.specifier) {
        return false;
    }
    if let Some(company) = outside::by_js_package(origin.specifier) {
        scan.out.companies.insert(company);
    }
    let method = method.to_lowercase();
    if let Some(does) = action(&[method.as_str()], GETS, SETS) {
        let what = What::Store {
            system: Some("Redis"),
            name: "Redis".to_string(),
        };
        scan.uses(at, does, what);
    }
    true
}

const S3: &str = "@aws-sdk/client-s3";

/// Whether the call `at` is given a command for a bucket.
pub(super) fn sends_command(code: Code<'_, '_>, at: At) -> bool {
    code.arguments(at).into_iter().any(|argument| {
        let Value::Code(made) = code.program.value(argument) else {
            return false;
        };
        let class = code.child(made, "constructor").and_then(|c| code.origin(c));
        class.is_some_and(|c| c.specifier == S3)
    })
}

/// `new PutObjectCommand({ Bucket: "files" })`
pub(super) fn command(scan: &mut Scan<'_, '_, '_>, at: At) {
    let code = scan.code;
    let class = code.child(at, "constructor").and_then(|c| code.origin(c));
    let Some(Origin {
        specifier: S3,
        direct: Some(path),
    }) = class
    else {
        return;
    };
    let Some(name) = path.last().and_then(|n| n.strip_suffix("Command")) else {
        return;
    };
    scan.out.companies.insert("Amazon Web Services");
    let is = |starts: &[&str]| starts.iter().any(|s| name.starts_with(s));
    let does = if is(&["Get", "Head", "List"]) {
        LinkKind::Reads
    } else {
        LinkKind::Writes
    };
    let settings = code.arguments(at).first().copied();
    let bucket = settings.and_then(|s| code.field(s, "Bucket"));
    if bucket.is_none() && !name.starts_with("ListBuckets") {
        let reason = NotDeterminedReason::NameBuiltAtRunTime;
        scan.not_shown(at, does.clone(), reason, PartKind::Bucket, None);
    }
    if let Some(bucket) = bucket {
        let make = |name| What::Bucket {
            system: "Amazon S3",
            name,
        };
        named(scan, at, Some(does), bucket, true, make, &PartKind::Bucket);
    }
}
